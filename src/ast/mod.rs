//! Pipeline definitions, as a bundle's `pipeline.json` holds them, and the
//! running pipelines they start: [`Pipe`] initializes a definition's
//! commands, and [`PipelineHandle`] streams inputs through them.

use std::any::Any;
use std::collections::HashSet;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{collections::HashMap, fmt::Display, sync::Arc};

use crate::modules::{
    CommandRunner, Envelope, InputId, PipelineEvent, PipelineValueRx, PipelineValueTx, Tap, TapFn,
};
use futures_util::Stream;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::{
    modules::{Context, PipelineValue},
    ts::MODULES,
};

mod asset_args;

// [spec:drt:def:pipeline.definition.command]
/// A reference to a command's output, or to the pipeline's entry, by id.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ref {
    /// The id of the command referred to, a key of
    /// [`PipelineDefinition::commands`], or `#/entry` for the entry.
    pub r#ref: String,
}

impl Ref {
    /// Looks up the command this refers to in `defn`. `None` for the entry,
    /// and for an id `defn` has no command for.
    pub fn resolve<'a>(&self, defn: &'a PipelineDefinition) -> Option<&'a Command> {
        defn.commands.get(&self.r#ref)
    }
}

// [spec:drt:def:pipeline.definition+1]
/// What a pipeline takes as its input.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    /// What the pipeline takes: [`PipelineHandle::forward`] fails an input
    /// of any other type.
    pub value_type: ValueType,
}

// [spec:drt:def:pipeline.definition+1]
// [spec:drt:req:pipeline.entry-type]
/// The type of value a pipeline's entry takes, named in `pipeline.json` as
/// `string`, `bytes` or `json`. A `pipeline.json` that names another type
/// fails to load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValueType {
    /// Text, a [`PipelineValue::String`].
    String,
    /// Raw bytes, a [`PipelineValue::Bytes`].
    Bytes,
    /// A JSON value, a [`PipelineValue::Json`].
    Json,
}

impl ValueType {
    // [spec:drt:req:pipeline.entry-type]
    /// The type's name in `pipeline.json`.
    pub fn as_str(self) -> &'static str {
        match self {
            ValueType::String => "string",
            ValueType::Bytes => "bytes",
            ValueType::Json => "json",
        }
    }

    // [spec:drt:req:pipeline.entry-type]
    /// The name of `value`'s type, as an entry names it: `audio` for
    /// [`PipelineValue::Audio`], which no entry takes.
    fn name_of(value: &PipelineValue) -> &'static str {
        match value {
            PipelineValue::String(_) => "string",
            PipelineValue::Bytes(_) => "bytes",
            PipelineValue::Json(_) => "json",
            PipelineValue::Audio(_) => "audio",
        }
    }
}

// [spec:drt:def:pipeline.definition+1]
/// One pipeline of a bundle: its entry, its commands, and the command whose
/// output is the pipeline's.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineDefinition {
    /// What the pipeline takes.
    pub entry: Entry,
    /// The command whose output is the pipeline's.
    pub output: Ref,
    /// Every command of the pipeline, by id. The ids also key the
    /// configuration [`Bundle::create`](crate::bundle::Bundle::create)
    /// takes.
    pub commands: IndexMap<String, Command>,
    // [spec:drt:def:pipeline.definition.dev]
    /// Whether this is a development pipeline: one from a pipeline.ts
    /// function whose name ends in `_dev`, which may use `@` paths relative
    /// to the pipeline.ts and is left out of bundles.
    #[serde(default)]
    pub dev: bool,
}

// [spec:drt:def:pipeline.definition.bundle]
/// The pipelines of a bundle, as its `pipeline.json` holds them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineBundle {
    /// The format version of `pipeline.json`, `1` so far.
    pub version: u32,
    /// The name of the pipeline loaded when none is named.
    pub default: String,
    /// Every pipeline, by name.
    pub pipelines: IndexMap<String, PipelineDefinition>,
}

impl PipelineBundle {
    // [spec:drt:req:pipeline.definition.legacy]
    // [spec:drt:req:pipeline.definition.version-check]
    /// Reads the JSON of a `pipeline.json`. JSON with no `version` key is
    /// the older form, a single [`PipelineDefinition`], which becomes the
    /// only pipeline, named `default`. Fails if the JSON has neither shape,
    /// or if its `version` is anything but `1`, naming the version found.
    pub fn from_json(json: serde_json::Value) -> Result<Self, serde_json::Error> {
        if let Some(version) = json.get("version") {
            if version.as_u64() != Some(1) {
                return Err(serde::de::Error::custom(format!(
                    "pipeline.json has version {version}, but only version 1 can be read"
                )));
            }
            serde_json::from_value(json)
        } else {
            let pipeline: PipelineDefinition = serde_json::from_value(json)?;
            Ok(PipelineBundle {
                version: 1,
                default: "default".to_string(),
                pipelines: {
                    let mut map = IndexMap::new();
                    map.insert("default".to_string(), pipeline);
                    map
                },
            })
        }
    }

    // [spec:drt:req:pipeline.definition.lookup]
    /// Looks up the pipeline `name`, or the [`default`](Self::default) one
    /// when `name` is `None`. `None` if there is no such pipeline.
    pub fn get_pipeline(&self, name: Option<&str>) -> Option<&PipelineDefinition> {
        let name = name.unwrap_or(&self.default);
        self.pipelines.get(name)
    }

    // [spec:drt:req:pipeline.definition.lookup]
    /// Lists the names of the pipelines.
    pub fn list_pipelines(&self) -> Vec<&str> {
        self.pipelines.keys().map(|s| s.as_str()).collect()
    }

    // [spec:drt:req:pipeline.definition.assets]
    /// Lists the asset paths the pipelines name, as
    /// [`PipelineDefinition::assets`] does, leaving out development
    /// pipelines.
    pub fn assets(&self) -> Vec<PathBuf> {
        self.pipelines
            .values()
            .filter(|p| !p.dev)
            .flat_map(|p| p.assets())
            .collect()
    }
}

impl PipelineDefinition {
    // [spec:drt:req:pipeline.definition.assets]
    // [spec:drt:req:pipeline.assets-map]
    /// Lists the paths the commands take as arguments: the values of every
    /// argument whose type mentions `path` (`path`, `[path]`, `{path}`), as
    /// written, unresolved. A path named twice is listed twice. An argument
    /// whose value is not a string, or a list or map of nothing but strings,
    /// gives none.
    pub fn assets(&self) -> Vec<PathBuf> {
        self.commands
            .values()
            .flat_map(|cmd| {
                cmd.args
                    .values()
                    .filter(|&x| {
                        // Strictly speaking, this is a hack and should be parsed properly
                        x.r#type.contains("path")
                    })
                    .cloned()
                    .filter_map(|x| x.value)
                    .flat_map(|x| {
                        if let Some(v) = x.try_as_map_path() {
                            v.into_iter().map(|(_, v)| v).collect::<Vec<_>>()
                        } else if let Some(v) = x.try_as_array_path() {
                            v
                        } else if let Some(v) = x.try_as_path() {
                            vec![v]
                        } else {
                            vec![]
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    }
}

// [spec:drt:def:pipeline.definition.command]
/// What a command takes as its input.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum InputValue {
    /// One command's output, or the entry.
    Single(Ref),
    /// Several, joined. A pipeline cannot start with such a command yet.
    Multiple(Vec<Ref>),
}

// [spec:drt:def:pipeline.definition.command]
/// One step of a pipeline: a command of a runtime module, run on its input.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Command {
    /// The runtime module the command belongs to, such as `hfst`.
    pub module: String,
    /// The command's name in its module, such as `tokenize`.
    pub command: String,
    /// The command's arguments, by name.
    #[serde(default)]
    pub args: HashMap<String, Arg>,
    /// What the command runs on.
    pub input: InputValue,
    /// The type of value the command gives, such as `string` or `json`.
    pub returns: String,
    /// The format of the command's output, for tools that show it, such as
    /// `cg3` for a CG-3 stream or `audio` for speech. When the JSON leaves it
    /// out, a [`Bundle`] fills it in from the command's module for the
    /// pipeline it loads.
    ///
    /// [`Bundle`]: crate::bundle::Bundle
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// The colours [`Command::as_str`] and [`Value::as_str`] write a command in,
/// each as the ANSI escape that starts it.
#[derive(Clone, Debug)]
pub struct CommandColors {
    /// What lies behind the text. The runtime never writes it: it is for
    /// whoever prints the command to set first.
    pub background: String,
    /// Everything that has no colour of its own.
    pub foreground: String,
    /// The command's module.
    pub module: String,
    /// The command's name.
    pub command: String,
    /// An argument's type.
    pub type_ann: String,
    /// A string.
    pub string: String,
    /// A number.
    pub number: String,
    /// A boolean.
    pub boolean: String,
    /// The type of value the command gives.
    pub returns: String,
}

impl Command {
    /// Formats the command as
    /// `module::command(name = <type>value, …) -> returns`, the arguments in
    /// no fixed order. With `colors`, the text is coloured, and ends without
    /// resetting the colour.
    pub fn as_str(&self, colors: Option<&CommandColors>) -> String {
        let mut result = String::new();

        // Module and command
        if let Some(colors) = colors {
            // Use foreground reset instead of full reset to preserve background
            result.push_str(&colors.module);
            result.push_str(&self.module);
            result.push_str(&colors.foreground);
            result.push_str("::");
            result.push_str(&colors.command);
            result.push_str(&self.command);
            result.push_str(&colors.foreground);
            result.push('(');
        } else {
            result.push_str(&format!("{}::{}(", self.module, self.command));
        }

        // Args
        let mut args = self.args.iter();
        if let Some((k, v)) = args.next() {
            let value = v.value.as_ref().unwrap_or_else(|| &Value::Null);
            let value_str = value.as_str(colors);

            if let Some(colors) = colors {
                result.push_str(k);
                result.push_str(" = ");
                result.push_str(&colors.type_ann);
                result.push('<');
                result.push_str(&v.r#type);
                result.push('>');
                result.push_str(&colors.foreground);
                result.push_str(&value_str);
            } else {
                result.push_str(&format!("{} = <{}>{}", k, v.r#type, value_str));
            }
        }
        for (k, v) in args {
            let value = v.value.as_ref().unwrap_or_else(|| &Value::Null);
            let value_str = value.as_str(colors);

            if let Some(colors) = colors {
                result.push_str(", ");
                result.push_str(k);
                result.push_str(" = ");
                result.push_str(&colors.type_ann);
                result.push('<');
                result.push_str(&v.r#type);
                result.push('>');
                result.push_str(&colors.foreground);
                result.push_str(&value_str);
            } else {
                result.push_str(&format!(", {} = <{}>{}", k, v.r#type, value_str));
            }
        }

        // Returns
        if let Some(colors) = colors {
            result.push_str(") ");
            result.push_str(&colors.returns);
            result.push_str("-> ");
            result.push_str(&self.returns);
            // No final reset - caller handles line termination
        } else {
            result.push_str(&format!(") -> {}", self.returns));
        }

        result
    }
}

impl Display for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str(None))
    }
}

// [spec:drt:def:pipeline.definition.arg+1]
/// The value of a command's argument, as the pipeline's JSON gives it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    /// A whole number that fits in an `isize`.
    Int(isize),
    /// Any other number.
    Float(f64),
    /// A boolean.
    Bool(bool),
    /// A string, which is also how a path is given.
    String(String),
    /// A list.
    Array(Vec<Value>),
    /// An object, by key.
    Map(IndexMap<String, Value>),
    /// `null`.
    #[default]
    Null,
}

impl Value {
    /// Formats the value as JSON-like text, strings quoted and `null` as
    /// `␀`. With `colors`, the text is coloured.
    pub fn as_str(&self, colors: Option<&CommandColors>) -> String {
        match self {
            Value::Int(x) => {
                if let Some(colors) = colors {
                    format!("{}{}{}", colors.number, x, colors.foreground)
                } else {
                    format!("{}", x)
                }
            }
            Value::Float(x) => {
                if let Some(colors) = colors {
                    format!("{}{}{}", colors.number, x, colors.foreground)
                } else {
                    format!("{}", x)
                }
            }
            Value::Bool(x) => {
                if let Some(colors) = colors {
                    format!("{}{}{}", colors.boolean, x, colors.foreground)
                } else {
                    format!("{}", x)
                }
            }
            Value::String(x) => {
                if let Some(colors) = colors {
                    format!("{}{:?}{}", colors.string, x, colors.foreground)
                } else {
                    format!("{:?}", x)
                }
            }
            Value::Array(x) => {
                let mut result = String::new();
                result.push('[');
                for (i, val) in x.iter().enumerate() {
                    if i > 0 {
                        result.push_str(", ");
                    }
                    result.push_str(&val.as_str(colors));
                }
                result.push(']');
                result
            }
            Value::Map(x) => {
                let mut result = String::new();
                result.push('{');
                for (i, (k, v)) in x.iter().enumerate() {
                    if i > 0 {
                        result.push_str(", ");
                    }
                    result.push_str(&format!("{}: {}", k, v.as_str(colors)));
                }
                result.push('}');
                result
            }
            Value::Null => {
                if let Some(colors) = colors {
                    format!("\x1b[90m␀{}", colors.foreground)
                } else {
                    "␀".to_string()
                }
            }
        }
    }
}

impl Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str(None))
    }
}

impl Value {
    /// Reads the value as a number, if it is an [`Int`](Value::Int).
    pub fn try_as_int(&self) -> Option<isize> {
        match self {
            Value::Int(x) => Some(*x),
            _ => None,
        }
    }

    /// Reads the value as a boolean, if it is a [`Bool`](Value::Bool).
    pub fn try_as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(x) => Some(*x),
            _ => None,
        }
    }

    /// Reads the value as a string, if it is a [`String`](Value::String).
    pub fn try_as_string(&self) -> Option<String> {
        match self {
            Value::String(x) => Some(x.clone()),
            _ => None,
        }
    }

    /// Reads the value as a path, if it is a [`String`](Value::String). The
    /// path is as written, not resolved against the bundle.
    pub fn try_as_path(&self) -> Option<PathBuf> {
        match self {
            Value::String(x) => Some(PathBuf::from(x)),
            _ => None,
        }
    }

    /// Reads the value as a list of strings, if it is an
    /// [`Array`](Value::Array) of nothing but strings.
    pub fn try_as_array_string(&self) -> Option<Vec<String>> {
        match self {
            Value::Array(x) => Some(
                x.iter()
                    .map(|x| x.try_as_string())
                    .collect::<Option<Vec<_>>>()?,
            ),
            _ => None,
        }
    }

    /// Reads the value as a list of paths, if it is an
    /// [`Array`](Value::Array) of nothing but strings. The paths are as
    /// written.
    pub fn try_as_array_path(&self) -> Option<Vec<PathBuf>> {
        match self {
            Value::Array(x) => Some(
                x.iter()
                    .map(|x| x.try_as_path())
                    .collect::<Option<Vec<_>>>()?,
            ),
            _ => None,
        }
    }

    // [spec:drt:req:pipeline.assets-map]
    /// Reads the value as paths by key, if it is a [`Map`](Value::Map) of
    /// nothing but strings. The paths are as written.
    pub fn try_as_map_path(&self) -> Option<IndexMap<String, PathBuf>> {
        match self {
            Value::Map(x) => x
                .iter()
                .map(|(k, v)| Some((k.clone(), v.try_as_path()?)))
                .collect(),
            _ => None,
        }
    }

    // [spec:drt:req:pipeline.assets-map]
    /// Reads the value as strings by key, if it is a [`Map`](Value::Map) of
    /// nothing but strings.
    pub fn try_as_map_string(&self) -> Option<IndexMap<String, String>> {
        match self {
            Value::Map(x) => x
                .iter()
                .map(|(k, v)| Some((k.clone(), v.try_as_string()?)))
                .collect(),
            _ => None,
        }
    }

    /// Converts the value to JSON. Every value has a JSON form, so this
    /// never fails.
    pub fn try_as_json(&self) -> Result<serde_json::Value, serde_json::Error> {
        match self {
            Value::Bool(x) => Ok(serde_json::Value::Bool(*x)),
            Value::Int(x) => Ok(serde_json::Value::Number(serde_json::Number::from(*x))),
            Value::Float(x) => serde_json::to_value(x),
            Value::String(x) => Ok(serde_json::Value::String(x.clone())),
            Value::Array(x) => Ok(serde_json::Value::Array(
                x.iter()
                    .map(|x| x.try_as_json())
                    .collect::<Result<Vec<_>, _>>()?,
            )),
            Value::Map(x) => Ok(serde_json::Value::Object(
                x.iter()
                    .map(|(k, v)| Ok((k.clone(), v.try_as_json()?)))
                    .collect::<Result<serde_json::Map<String, serde_json::Value>, _>>()?,
            )),
            Value::Null => Ok(serde_json::Value::Null),
        }
    }
}

// [spec:drt:def:pipeline.definition.arg+1]
/// An argument of a command: the value, and the type the runtime reads it
/// as.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Arg {
    /// The type the runtime reads the value as, such as `string`, `int`, or
    /// `path`, a file of the bundle's assets.
    pub r#type: String,
    /// Not written by the TypeScript API, and not read by the runtime.
    pub value_type: Option<String>,
    /// The value, or `None` when the JSON gives none or `null`.
    pub value: Option<Value>,
}

/// A pipeline with its commands initialized, their models loaded, ready for
/// [`create_stream`](Self::create_stream) to start. A
/// [`Bundle`](crate::bundle::Bundle) holds one.
pub struct Pipe {
    _context: Arc<Context>,
    modules: IndexMap<String, Arc<dyn CommandRunner + Send + Sync>>,
    pub(crate) defn: Arc<PipelineDefinition>,
}

/// An error from initializing a pipeline's commands or starting it.
#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    // Transparent, not `"{0}"`: these wrappers add no information, and anything
    // but `transparent` makes the inner error a *source*, so miette prints the
    // same message once per layer it passed through.
    /// A command's module or command was not found, a command failed to
    /// initialize, or the commands could not be joined up.
    #[error(transparent)]
    #[diagnostic(transparent)]
    Command(#[from] crate::modules::Error),
}

// [spec:drt:req:pipeline.handle.in-flight+1]
/// The most inputs a [`PipelineHandle`] has in flight. A further
/// [`forward`](PipelineHandle::forward) waits until the stream of one of them
/// ends or is dropped.
///
/// Nothing between the stages is lost, however many inputs are in flight:
/// this bounds what the streams of the inputs hold for callers that have not
/// read them yet.
pub const MAX_INPUTS_IN_FLIGHT: usize = 16;

// [spec:drt:req:pipeline.handle.in-flight+1]
/// The events each channel between stages holds, and the most a stage reads
/// ahead of its work.
pub const CHANNEL_CAPACITY: usize = 256;

/// The stream of each input in flight, by its id, which the handle's router
/// sends the input's events to.
type Routes = Arc<std::sync::Mutex<HashMap<InputId, mpsc::UnboundedSender<PipelineEvent>>>>;

// [spec:drt:def:pipeline.handle+1]
/// A running pipeline, from
/// [`Bundle::create`](crate::bundle::Bundle::create): a task per command,
/// joined by channels, that [`forward`](Self::forward) runs inputs through,
/// and a router that gives each input's events to its stream. Dropping it
/// stops the tasks.
pub struct PipelineHandle {
    handles: Vec<JoinHandle<Result<(), crate::modules::Error>>>,
    /// What the pipeline's entry takes.
    entry: ValueType,
    input: PipelineValueTx,
    /// The inputs whose streams have not ended, for the router and `cancel`.
    routes: Routes,
    /// The inputs given up by dropping their streams, for a task to send
    /// their Cancels into the entry: a drop cannot wait for room.
    cancels: mpsc::UnboundedSender<InputId>,
    next_input: AtomicU64,
    /// The last input `forward_latest` was given. Any before it that has not
    /// gone in yet never will.
    latest: AtomicU64,
    /// Held while an input goes into the entry, and while Cancels do, so that
    /// no input's Cancel gets there before the input.
    entering: tokio::sync::Mutex<()>,
    /// One permit per input in flight, given out in the order `forward` asks.
    slots: Arc<tokio::sync::Semaphore>,
}

// [spec:drt:sem:pipeline.handle.drop]
impl Drop for PipelineHandle {
    fn drop(&mut self) {
        for consumer in &self.input.consumers {
            let _ = consumer.try_send(Envelope::close());
        }
        for handle in self.handles.iter() {
            handle.abort();
        }
        self.handles.clear();
        self.routes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

type PipelineStream =
    Pin<Box<dyn Stream<Item = Result<PipelineValue, crate::modules::Error>> + Send + 'static>>;

// [spec:drt:req:pipeline.handle.drop-stream]
// [spec:drt:req:pipeline.handle.routing]
/// An input whose stream has not ended. Dropped before it ends, which is
/// how a caller that stops reading gives the input up, it cancels the input.
/// Dropped at all, it takes the input's stream off the routes.
struct InFlight {
    id: InputId,
    routes: Routes,
    cancels: mpsc::UnboundedSender<InputId>,
    ended: bool,
    _slot: tokio::sync::OwnedSemaphorePermit,
}

// [spec:drt:req:pipeline.handle.drop-stream]
impl Drop for InFlight {
    fn drop(&mut self) {
        self.routes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.id);
        if !self.ended {
            tracing::debug!("pipeline: input {} given up, cancelling it", self.id);
            let _ = self.cancels.send(self.id);
        }
    }
}

// [spec:drt:req:pipeline.handle.routing]
/// The handle's router: gives each event out of the pipeline's last stage
/// to the stream of its input, never waiting, so that a stream nobody reads
/// holds up no other. A Close goes to every stream. When the last stage
/// ends, so does every stream.
async fn route(mut output: PipelineValueRx, routes: Routes) -> Result<(), crate::modules::Error> {
    while let Some(Envelope { input, event }) = output.recv().await {
        let mut streams = routes.lock().unwrap_or_else(PoisonError::into_inner);
        if let PipelineEvent::Close = event {
            for (_, stream) in streams.drain() {
                let _ = stream.send(PipelineEvent::Close);
            }
            return Ok(());
        }
        if let Some(stream) = streams.get(&input) {
            let _ = stream.send(event);
        }
    }
    routes
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    Ok(())
}

// [spec:drt:req:pipeline.handle.drop-stream]
/// Sends a Cancel into the entry for each input whose stream was dropped,
/// waiting for room as `forward` does.
async fn send_cancels(
    mut cancels: mpsc::UnboundedReceiver<InputId>,
    input: PipelineValueTx,
) -> Result<(), crate::modules::Error> {
    while let Some(id) = cancels.recv().await {
        let event = PipelineEvent::Cancel;
        input.send(Envelope { input: id, event }).await?;
    }
    Ok(())
}

impl PipelineHandle {
    // [spec:drt:req:pipeline.handle.forward+2]
    // [spec:drt:req:pipeline.handle.in-flight+1]
    // [spec:drt:req:pipeline.handle.lossless]
    // [spec:drt:req:pipeline.handle.routing]
    // [spec:drt:req:pipeline.entry-type]
    /// Runs `input` through the pipeline, and streams the values it gives.
    /// Inputs may overlap: each stream has its own input's values, and the
    /// stages take the inputs in the order they were given. Dropping the
    /// stream before it ends cancels its input. With
    /// [`MAX_INPUTS_IN_FLIGHT`] inputs in flight, this waits for one of them
    /// to end first, and it waits for room in the channels into the
    /// pipeline's first stages. An input that is not of the [`ValueType`]
    /// the pipeline's entry takes is not run: its stream gives an error
    /// naming both types, and ends.
    pub async fn forward(&self, input: PipelineValue) -> PipelineStream {
        if let Some(refused) = self.refuse(&input) {
            return refused;
        }
        let id = self.next_input.fetch_add(1, Ordering::Relaxed);
        self.enter(id, input).await
    }

    // [spec:drt:req:pipeline.handle.latest]
    /// Runs `input` as [`forward`](Self::forward) does, in place of every
    /// input given before it: those whose streams have not ended are
    /// cancelled, and one that was still waiting to go in never does, its
    /// stream ending with no value. Whichever of several calls at once is
    /// given last is the one that runs. This is for an input that makes the
    /// ones before it worthless, such as the word being typed.
    pub async fn forward_latest(&self, input: PipelineValue) -> PipelineStream {
        if let Some(refused) = self.refuse(&input) {
            return refused;
        }
        let id = self.next_input.fetch_add(1, Ordering::Relaxed);
        self.latest.fetch_max(id, Ordering::Relaxed);
        self.cancel_before(id).await;
        self.enter(id, input).await
    }

    // [spec:drt:req:pipeline.entry-type]
    /// The stream of an input that is not of the type the entry takes, if
    /// `input` is one: an error that names both types.
    fn refuse(&self, input: &PipelineValue) -> Option<PipelineStream> {
        let given = ValueType::name_of(input);
        if given == self.entry.as_str() {
            return None;
        }
        let error = crate::modules::Error::msg(format!(
            "the pipeline takes {}, but was given {given}",
            self.entry.as_str()
        ));
        Some(Box::pin(futures_util::stream::once(
            async move { Err(error) },
        )))
    }

    // [spec:drt:req:pipeline.handle.forward+2]
    // [spec:drt:req:pipeline.handle.in-flight+1]
    // [spec:drt:req:pipeline.handle.latest]
    /// Sends `input`, whose id is `id`, into the entry once there is a slot
    /// for it, unless a later one has taken its place, and gives its stream.
    async fn enter(&self, id: InputId, input: PipelineValue) -> PipelineStream {
        let slot = Arc::clone(&self.slots)
            .acquire_owned()
            .await
            .expect("the handle never closes its semaphore");
        let entering = self.entering.lock().await;
        if id < self.latest.load(Ordering::Relaxed) {
            tracing::debug!("pipeline: a later input took the place of input {id}");
            return Box::pin(futures_util::stream::empty());
        }
        // Routed before the input goes in, so no value of it is missed.
        let (stream, mut events) = mpsc::unbounded_channel();
        self.routes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, stream);
        let mut flight = InFlight {
            id,
            routes: Arc::clone(&self.routes),
            cancels: self.cancels.clone(),
            ended: false,
            _slot: slot,
        };
        let value = PipelineEvent::Value(input);
        let sent = match self
            .input
            .send(Envelope {
                input: id,
                event: value,
            })
            .await
        {
            Ok(()) => {
                let event = PipelineEvent::Finish;
                self.input.send(Envelope { input: id, event }).await
            }
            Err(e) => Err(e),
        };
        drop(entering);
        if sent.is_err() {
            flight.ended = true;
        }

        Box::pin(async_stream::stream! {
            // The whole guard moves in, so it lives as long as the stream;
            // the block would otherwise take only the flag it assigns.
            let mut flight = flight;
            if let Err(e) = sent {
                tracing::error!("pipeline: failed to send input {id}: {e}");
                yield Err(e);
                return;
            }
            tracing::debug!("pipeline: waiting for the output of input {id}");
            loop {
                match events.recv().await {
                    Some(PipelineEvent::Value(value)) => {
                        tracing::debug!("pipeline: received output of input {id}");
                        yield Ok(value)
                    }
                    Some(PipelineEvent::Error(e)) => {
                        tracing::error!("pipeline: input {id} failed: {e:?}");
                        flight.ended = true;
                        yield Err(e);
                        break;
                    }
                    Some(PipelineEvent::Finish | PipelineEvent::Cancel | PipelineEvent::Close) => {
                        tracing::debug!("pipeline: input {id} ended");
                        flight.ended = true;
                        break;
                    }
                    None => {
                        tracing::error!("pipeline: the output closed before input {id} ended");
                        flight.ended = true;
                        yield Err(crate::modules::Error::msg("the pipeline stopped"));
                        break;
                    }
                }
            }
        })
    }

    // [spec:drt:req:pipeline.handle.cancel]
    /// Cancels every input whose stream has not ended: each stage drops the
    /// work in flight for them, and their streams end. The pipeline stays
    /// alive for the next input; drop the handle to end it. Infallible: a
    /// send error means the pipeline is already dead, which is fine.
    pub async fn cancel(&self) {
        self.cancel_before(InputId::MAX).await;
    }

    // [spec:drt:req:pipeline.handle.cancel]
    /// Cancels every input before `id` whose stream has not ended.
    async fn cancel_before(&self, id: InputId) {
        let _entering = self.entering.lock().await;
        let in_flight: Vec<InputId> = self
            .routes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .copied()
            .filter(|input| *input < id)
            .collect();
        for id in in_flight {
            let event = PipelineEvent::Cancel;
            let _ = self.input.send(Envelope { input: id, event }).await;
        }
    }
}

impl Pipe {
    // [spec:drt:req:bundle.load+1]
    // [spec:drt:req:bundle.assets.confined+1]
    /// Initializes every command of `defn`, loading its models through
    /// `context`. Fails if a command's module or command is not in this
    /// build, if an argument gives a path that is no asset of the bundle's,
    /// or if a command fails to initialize.
    #[inline]
    pub async fn new(context: Arc<Context>, defn: Arc<PipelineDefinition>) -> Result<Self, Error> {
        let mut cache: IndexMap<String, Arc<dyn CommandRunner + Send + Sync>> = IndexMap::new();

        for (key, command) in defn.commands.iter() {
            if cache.contains_key(&**key) {
                continue;
            }

            let module =
                MODULES
                    .get(&command.module)
                    .ok_or(Error::Command(crate::modules::Error::msg(format!(
                        "Module {} not found",
                        command.module
                    ))))?;
            let subcommand =
                module
                    .get(&command.command)
                    .ok_or(Error::Command(crate::modules::Error::msg(format!(
                        "Module {}, command {} not found",
                        command.module, command.command
                    ))))?;
            asset_args::check(command, context.dev)
                .map_err(|e| Error::Command(e.in_command(key)))?;
            tracing::info!(
                "Initializing command: {key} ({}.{})",
                command.module,
                command.command
            );
            let cmd = (subcommand.init)(context.clone(), command.args.clone())
                .await
                .map_err(|e| Error::Command(e.in_command(key)))?;
            tracing::info!("Initialized command: {key}");

            cache.insert(key.clone(), cmd);
        }

        Ok(Self {
            _context: context,
            defn,
            modules: cache,
        })
    }

    // [spec:drt:req:bundle.pipelines]
    /// Finds the initialized command with the id `key`, if it is a `T`, or
    /// with no `key` the first command that is a `T`, in the order of the
    /// pipeline's [`commands`](PipelineDefinition::commands). Gives its id
    /// along with it.
    pub fn command<'a, T: CommandRunner>(
        &'a self,
        key: Option<&'a str>,
    ) -> Option<(&'a str, &'a T)> {
        if let Some(key) = key {
            return self
                .modules
                .get(key)
                .map(|x| &**x as &(dyn Any + Send + Sync))
                .and_then(|x| x.downcast_ref::<T>().map(|y| (key, y)));
        }

        self.modules
            .iter()
            .map(|(id, x)| (id, &**x as &(dyn Any + Send + Sync)))
            .find_map(|(id, x)| x.downcast_ref::<T>().map(|y| (id.as_str(), y)))
    }

    // [spec:drt:req:pipeline.handle.wiring+1]
    // [spec:drt:req:pipeline.handle.lossless]
    // [spec:drt:req:pipeline.handle.routing]
    // [spec:drt:req:pipeline.config]
    // [spec:drt:req:pipeline.config.tap]
    // [spec:drt:req:pipeline.multiple-inputs]
    // [spec:drt:req:pipeline.output-entry+2]
    /// Starts the pipeline: spawns a Tokio task per command from the entry
    /// to the output command, each reading a bounded channel of its own, and
    /// a router that gives each input's events to its stream; and gives the
    /// handle that feeds them. The commands are shared with every other
    /// handle started from this `Pipe`. A pipeline whose output is its entry
    /// starts no command, and gives each input of its entry's type back
    /// unchanged.
    ///
    /// `config` is a JSON object whose keys are command ids, each giving
    /// that command's configuration; a command it leaves out gets `null`.
    /// `tap`, when given, is called with each value a command gives, its id,
    /// and the [`Command`], before the value goes on; a tap that returns
    /// [`TapOutput::Stop`](crate::modules::TapOutput::Stop) drops that value
    /// and the rest the command gives for that input. Commands that stream
    /// their values themselves, such as `debug::trickle`, do not call it.
    ///
    /// Fails if a command's input never becomes available, such as one that
    /// refers to an id the pipeline has no command for, or if it reaches a
    /// command with several inputs, which it cannot join up yet.
    pub async fn create_stream(
        &self,
        config: Arc<serde_json::Value>,
        tap: Option<Arc<TapFn>>,
    ) -> Result<PipelineHandle, Error> {
        let output_ref = &*self.defn.output.r#ref;
        let wired = self.wire()?;

        // Every channel is made before any task starts, so nothing is sent
        // before the stage that is to read it has a channel. Each command
        // reads a channel of its own, and the router one more, fed by the
        // command or entry they take.
        let mut feeds: HashMap<&str, Vec<mpsc::Sender<Envelope>>> = HashMap::new();
        let mut inboxes: HashMap<&str, PipelineValueRx> = HashMap::new();
        for &(key, input) in &wired {
            let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
            feeds.entry(input).or_default().push(tx);
            inboxes.insert(key, rx);
        }
        let (tx, output) = mpsc::channel(CHANNEL_CAPACITY);
        feeds.entry(output_ref).or_default().push(tx);

        let mut handles = Vec::new();
        for &(key, _) in &wired {
            let command = &self.defn.commands[key];
            let cmd = Arc::clone(&self.modules[key]);
            let tap = tap.clone().map(|x| Tap {
                key: key.to_string().into(),
                command: Arc::new(command.clone()),
                tap: x,
            });
            let cmd_config = config
                .as_object()
                .and_then(|obj| obj.get(key))
                .map(|v| Arc::new(v.clone()))
                .unwrap_or_else(|| Arc::new(serde_json::Value::Null));
            let consumers = feeds.remove(key).unwrap_or_default();
            let inbox = inboxes
                .remove(key)
                .expect("each wired command has a channel");
            handles.push(cmd.forward_stream(inbox, PipelineValueTx { consumers }, tap, cmd_config));
        }

        let input = PipelineValueTx {
            consumers: feeds.remove("#/entry").unwrap_or_default(),
        };
        let routes = Routes::default();
        handles.push(tokio::spawn(route(output, Arc::clone(&routes))));
        let (cancels, cancelled) = mpsc::unbounded_channel();
        handles.push(tokio::spawn(send_cancels(cancelled, input.clone())));

        Ok(PipelineHandle {
            handles,
            entry: self.defn.entry.value_type,
            input,
            routes,
            cancels,
            next_input: AtomicU64::new(1),
            latest: AtomicU64::new(0),
            entering: tokio::sync::Mutex::new(()),
            slots: Arc::new(tokio::sync::Semaphore::new(MAX_INPUTS_IN_FLIGHT)),
        })
    }

    // [spec:drt:req:pipeline.handle.wiring+1]
    // [spec:drt:req:pipeline.multiple-inputs]
    /// The commands to start, in the order they are wired, each with the id
    /// of the command it takes, or `#/entry`. In passes over the commands it
    /// wires each whose input is wired, until the output is.
    fn wire(&self) -> Result<Vec<(&str, &str)>, Error> {
        let output_ref = &*self.defn.output.r#ref;
        let mut wired: Vec<(&str, &str)> = Vec::new();
        let mut available: HashSet<&str> = HashSet::from(["#/entry"]);

        tracing::debug!(
            "create_stream: output_ref={output_ref}, commands={:?}",
            self.defn.commands.keys().collect::<Vec<_>>()
        );

        let mut iteration = 0u32;
        while !available.contains(output_ref) {
            let prev_len = available.len();

            for (key, command) in self.defn.commands.iter() {
                if available.contains(&**key) {
                    continue;
                }
                let input = match &command.input {
                    InputValue::Single(x) if available.contains(&*x.r#ref) => &*x.r#ref,
                    InputValue::Single(_) => continue,
                    InputValue::Multiple(x) => {
                        if !x.iter().all(|x| available.contains(&*x.r#ref)) {
                            continue;
                        }
                        return Err(Error::Command(
                            crate::modules::Error::msg(format!(
                                "command {key} takes several inputs, which the runtime cannot join yet"
                            ))
                            .at_path("/input")
                            .in_command(key),
                        ));
                    }
                };
                tracing::debug!("create_stream: wiring command {key}");
                wired.push((key, input));
                available.insert(key);
                if output_ref == *key {
                    break;
                }
            }

            if available.len() == prev_len {
                let missing: Vec<_> = self
                    .defn
                    .commands
                    .keys()
                    .filter(|k| !available.contains(&***k))
                    .collect();
                tracing::error!(
                    "create_stream: no progress, stuck commands: {missing:?}, have: {available:?}"
                );
                return Err(Error::Command(crate::modules::Error::msg(format!(
                    "Pipeline stuck: cannot resolve dependencies for {missing:?}"
                ))));
            }

            iteration += 1;
        }

        tracing::debug!("create_stream: DAG complete after {iteration} iterations");
        Ok(wired)
    }
}
