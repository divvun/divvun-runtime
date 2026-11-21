use std::any::Any;
use std::collections::HashSet;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{collections::HashMap, fmt::Display, sync::Arc};

use crate::modules::{
    CommandRunner, Envelope, InputId, PipelineEvent, PipelineValueRx, PipelineValueTx, Tap, TapFn,
};
use futures_util::Stream;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::task::JoinHandle;

use crate::{
    modules::{Context, PipelineValue},
    ts::MODULES,
};

// [spec:drt:def:pipeline.definition.command]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ref {
    pub r#ref: String,
}

impl Ref {
    pub fn resolve<'a>(&self, defn: &'a PipelineDefinition) -> Option<&'a Command> {
        defn.commands.get(&self.r#ref)
    }
}

// [spec:drt:def:pipeline.definition]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub value_type: String,
}

// [spec:drt:def:pipeline.definition]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineDefinition {
    pub entry: Entry,
    pub output: Ref,
    pub commands: IndexMap<String, Command>,
    // [spec:drt:def:pipeline.definition.dev]
    #[serde(default)]
    pub dev: bool,
}

// [spec:drt:def:pipeline.definition.bundle]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineBundle {
    pub version: u32,
    pub default: String,
    pub pipelines: IndexMap<String, PipelineDefinition>,
}

impl PipelineBundle {
    // [spec:drt:req:pipeline.definition.legacy]
    pub fn from_json(json: serde_json::Value) -> Result<Self, serde_json::Error> {
        if json.get("version").is_some() {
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
    pub fn get_pipeline(&self, name: Option<&str>) -> Option<&PipelineDefinition> {
        let name = name.unwrap_or(&self.default);
        self.pipelines.get(name)
    }

    // [spec:drt:req:pipeline.definition.lookup]
    pub fn list_pipelines(&self) -> Vec<&str> {
        self.pipelines.keys().map(|s| s.as_str()).collect()
    }

    // [spec:drt:req:pipeline.definition.assets]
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
    pub fn assets(&self) -> Vec<PathBuf> {
        self.commands
            .values()
            .map(|cmd| {
                cmd.args
                    .values()
                    .cloned()
                    .filter(|x| {
                        // Strictly speaking, this is a hack and should be parsed properly
                        x.r#type.contains("path")
                    })
                    .filter_map(|x| x.value)
                    .map(|x| {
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
                    .flatten()
                    .collect::<Vec<_>>()
            })
            .flatten()
            .collect::<Vec<_>>()
    }
}

// [spec:drt:def:pipeline.definition.command]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum InputValue {
    Single(Ref),
    Multiple(Vec<Ref>),
}

// [spec:drt:def:pipeline.definition.command]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Command {
    pub module: String,
    pub command: String,
    #[serde(default)]
    pub args: HashMap<String, Arg>,
    pub input: InputValue,
    pub returns: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

impl Command {
    pub fn as_str(&self, colors: Option<&syntax_highlight::CommandColors>) -> String {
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

// [spec:drt:def:pipeline.definition.arg]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Int(isize),
    Bool(bool),
    String(String),
    Array(Vec<Value>),
    Map(IndexMap<String, Value>),
    #[default]
    Null,
}

impl Value {
    pub fn as_str(&self, colors: Option<&syntax_highlight::CommandColors>) -> String {
        match self {
            Value::Int(x) => {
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
    pub fn try_as_int(&self) -> Option<isize> {
        match self {
            Value::Int(x) => Some(*x),
            _ => None,
        }
    }

    pub fn try_as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(x) => Some(*x),
            _ => None,
        }
    }

    pub fn try_as_string(&self) -> Option<String> {
        match self {
            Value::String(x) => Some(x.clone()),
            _ => None,
        }
    }

    pub fn try_as_path(&self) -> Option<PathBuf> {
        match self {
            Value::String(x) => Some(PathBuf::from(x)),
            _ => None,
        }
    }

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

    pub fn try_as_map_path(&self) -> Option<IndexMap<String, PathBuf>> {
        match self {
            Value::Map(x) => Some(
                x.iter()
                    .map(|(k, v)| (k.clone(), v.try_as_path().unwrap()))
                    .collect(),
            ),
            _ => None,
        }
    }

    pub fn try_as_map_string(&self) -> Option<IndexMap<String, String>> {
        match self {
            Value::Map(x) => Some(
                x.iter()
                    .map(|(k, v)| (k.clone(), v.try_as_string().unwrap()))
                    .collect(),
            ),
            _ => None,
        }
    }

    pub fn try_as_json(&self) -> Result<serde_json::Value, serde_json::Error> {
        match self {
            Value::Bool(x) => Ok(serde_json::Value::Bool(*x)),
            Value::Int(x) => Ok(serde_json::Value::Number(serde_json::Number::from(*x))),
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

// [spec:drt:def:pipeline.definition.arg]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Arg {
    pub r#type: String,
    pub value_type: Option<String>,
    pub value: Option<Value>,
}

pub struct Pipe {
    _context: Arc<Context>,
    modules: IndexMap<String, Arc<dyn CommandRunner + Send + Sync>>,
    pub(crate) defn: Arc<PipelineDefinition>,
}

#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    // Transparent, not `"{0}"`: these wrappers add no information, and anything
    // but `transparent` makes the inner error a *source*, so miette prints the
    // same message once per layer it passed through.
    #[error(transparent)]
    #[diagnostic(transparent)]
    Command(#[from] crate::modules::Error),
}

// [spec:drt:def:pipeline.handle]
pub struct PipelineHandle {
    handles: Vec<JoinHandle<Result<(), crate::modules::Error>>>,
    input: PipelineValueTx,
    output: PipelineValueRx,
    next_input: AtomicU64,
    /// The inputs whose streams have not ended, for `cancel`.
    in_flight: Arc<std::sync::Mutex<HashSet<InputId>>>,
}

// [spec:drt:sem:pipeline.handle.drop]
impl Drop for PipelineHandle {
    fn drop(&mut self) {
        let _ = self.input.send(Envelope::close());
        for handle in self.handles.iter() {
            handle.abort();
        }
        self.handles.clear();
    }
}

type PipelineStream =
    Pin<Box<dyn Stream<Item = Result<PipelineValue, crate::modules::Error>> + Send + 'static>>;

// [spec:drt:req:pipeline.handle.drop-stream]
/// An input whose stream has not ended. Dropped before it ends, which is
/// how a caller that stops reading gives the input up, it cancels the input.
struct InFlight {
    id: InputId,
    input: PipelineValueTx,
    in_flight: Arc<std::sync::Mutex<HashSet<InputId>>>,
    ended: bool,
}

// [spec:drt:req:pipeline.handle.drop-stream]
impl Drop for InFlight {
    fn drop(&mut self) {
        self.in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.id);
        if !self.ended {
            tracing::debug!("pipeline: input {} given up, cancelling it", self.id);
            let _ = self.input.send(Envelope {
                input: self.id,
                event: PipelineEvent::Cancel,
            });
        }
    }
}

impl PipelineHandle {
    /// Runs `input` through the pipeline, and streams the values it gives.
    /// Inputs may overlap: each stream has its own input's values, and the
    /// stages take the inputs in the order they were given. Dropping the
    /// stream before it ends cancels its input.
    pub async fn forward(&self, input: PipelineValue) -> PipelineStream {
        let id = self.next_input.fetch_add(1, Ordering::Relaxed);
        // Subscribed before the input goes in, so no value of it is missed.
        let mut rx = self.output.resubscribe();
        self.in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id);
        let flight = InFlight {
            id,
            input: self.input.clone(),
            in_flight: Arc::clone(&self.in_flight),
            ended: false,
        };
        let sent = self
            .input
            .send(Envelope {
                input: id,
                event: PipelineEvent::Value(input),
            })
            .and_then(|_| {
                self.input.send(Envelope {
                    input: id,
                    event: PipelineEvent::Finish,
                })
            });

        Box::pin(async_stream::stream! {
            // The whole guard moves in, so it lives as long as the stream;
            // the block would otherwise take only the flag it assigns.
            let mut flight = flight;
            if let Err(e) = sent {
                tracing::error!("pipeline: failed to send input {id}: {e}");
                flight.ended = true;
                yield Err(crate::modules::Error::msg(e.to_string()));
                return;
            }
            tracing::debug!("pipeline: waiting for the output of input {id}");
            loop {
                match rx.recv().await {
                    Ok(Envelope { event: PipelineEvent::Close, .. }) => {
                        tracing::debug!("pipeline: received Close");
                        flight.ended = true;
                        break;
                    }
                    Ok(envelope) if envelope.input != id => continue,
                    Ok(Envelope { event: PipelineEvent::Value(value), .. }) => {
                        tracing::debug!("pipeline: received output of input {id}");
                        yield Ok(value)
                    }
                    Ok(Envelope { event: PipelineEvent::Error(e), .. }) => {
                        tracing::error!("pipeline: input {id} failed: {e:?}");
                        flight.ended = true;
                        yield Err(e);
                        break;
                    }
                    Ok(Envelope { event: PipelineEvent::Finish | PipelineEvent::Cancel, .. }) => {
                        tracing::debug!("pipeline: input {id} ended");
                        flight.ended = true;
                        break;
                    }
                    Err(RecvError::Closed) => {
                        tracing::error!("pipeline: the output closed before input {id} ended");
                        flight.ended = true;
                        yield Err(crate::modules::Error::msg("the pipeline stopped"));
                        break;
                    }
                    Err(e @ RecvError::Lagged(_)) => {
                        tracing::error!("pipeline: recv error: {e}");
                        yield Err(crate::modules::Error::msg(e.to_string()));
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
        let in_flight = self
            .in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        for id in in_flight {
            let _ = self.input.send(Envelope {
                input: id,
                event: PipelineEvent::Cancel,
            });
        }
    }
}

impl Pipe {
    // [spec:drt:req:bundle.load]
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
            tracing::info!(
                "Initializing command: {key} ({}.{})",
                command.module,
                command.command
            );
            let cmd = (subcommand.init)(context.clone(), command.args.clone())
                .await
                .map_err(|e| Error::Command(e.in_command(&key)))?;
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

    // [spec:drt:req:pipeline.handle.wiring]
    // [spec:drt:req:pipeline.config]
    // [spec:drt:req:pipeline.config.tap]
    pub async fn create_stream(
        &self,
        config: Arc<serde_json::Value>,
        tap: Option<Arc<TapFn>>,
    ) -> Result<PipelineHandle, Error> {
        let (main_input_tx, _main_input_rx) = broadcast::channel(16);
        let mut cache: IndexMap<&str, PipelineValueTx> = IndexMap::new();
        let mut outputs: HashMap<&str, PipelineValueRx> = HashMap::new();
        let mut handles: HashMap<&str, JoinHandle<Result<(), crate::modules::Error>>> =
            HashMap::new();

        cache.insert("#/entry", main_input_tx.clone());
        let output_ref = &*self.defn.output.r#ref;

        tracing::debug!(
            "create_stream: output_ref={output_ref}, commands={:?}",
            self.defn.commands.keys().collect::<Vec<_>>()
        );

        let mut iteration = 0u32;
        while !cache.contains_key(output_ref) {
            let prev_len = cache.len();

            for (key, command) in self.defn.commands.iter() {
                if cache.contains_key(&**key) {
                    continue;
                }

                match &command.input {
                    InputValue::Single(x) => {
                        if !cache.contains_key(&*x.r#ref) {
                            continue;
                        }
                    }
                    InputValue::Multiple(x) => {
                        if !x.iter().all(|x| cache.contains_key(&*x.r#ref)) {
                            continue;
                        }
                    }
                }

                tracing::debug!("create_stream: wiring command {key}");
                let cmd = Arc::clone(self.modules.get(&**key).unwrap());

                match &command.input {
                    InputValue::Single(x) => {
                        let parent_input = cache.get(&*x.r#ref).unwrap().clone();
                        let parent_output = parent_input.subscribe();
                        let (child_input, child_output) = broadcast::channel::<Envelope>(16);

                        let tap = tap.clone().map(|x| Tap {
                            key: key.to_string().into(),
                            command: Arc::new(command.clone()),
                            tap: x,
                        });
                        // Extract command-specific config or use empty object
                        let cmd_config = config
                            .as_object()
                            .and_then(|obj| obj.get(key))
                            .map(|v| Arc::new(v.clone()))
                            .unwrap_or_else(|| Arc::new(serde_json::Value::Null));

                        let handle =
                            cmd.forward_stream(parent_output, child_input.clone(), tap, cmd_config);
                        handles.insert(key, handle);
                        cache.insert(key, child_input);
                        outputs.insert(key, child_output);

                        if output_ref == *key {
                            break;
                        }
                    }
                    InputValue::Multiple(_) => {
                        todo!("a command with multiple inputs cannot be streamed yet")
                        // let inputs = x
                        //     .iter()
                        //     .map(|x| cache.get(&*x.r#ref).unwrap().clone())
                        //     .collect::<Vec<_>>();
                        // let fut = join_all(inputs.into_iter());
                        // let input: PipelineValueFut = Box::pin(async move {
                        //     Ok(PipelineValue::Multiple(
                        //         fut.await
                        //             .into_iter()
                        //             .collect::<Result<Vec<_>, _>>()?
                        //             .into_boxed_slice(),
                        //     ))
                        // });
                        // cache.insert(
                        //     key,
                        //     cmd.forward(input.boxed_shared(), config.clone())
                        //         .boxed_shared(),
                        // );
                    }
                }
            }

            if cache.len() == prev_len {
                let missing: Vec<_> = self
                    .defn
                    .commands
                    .keys()
                    .filter(|k| !cache.contains_key(&***k))
                    .collect();
                tracing::error!(
                    "create_stream: no progress, stuck commands: {missing:?}, have: {:?}",
                    cache.keys().collect::<Vec<_>>()
                );
                return Err(Error::Command(crate::modules::Error::msg(format!(
                    "Pipeline stuck: cannot resolve dependencies for {missing:?}"
                ))));
            }

            iteration += 1;
        }

        tracing::debug!("create_stream: DAG complete after {iteration} iterations");

        let main_output_rx = outputs.remove(output_ref).unwrap();

        Ok(PipelineHandle {
            handles: handles.into_values().collect(),
            input: main_input_tx,
            output: main_output_rx,
            next_input: AtomicU64::new(1),
            in_flight: Default::default(),
        })
    }
}
