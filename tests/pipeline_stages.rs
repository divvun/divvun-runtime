//! A running pipeline: how its stages are wired and pass events on, the
//! configuration and tap it starts with, and what dropping its handle does.

#![cfg(feature = "fs")]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use divvun_runtime::{
    ast::{CHANNEL_CAPACITY, Command, Pipe, PipelineBundle},
    bundle::Bundle,
    modules::{
        CommandDef, CommandRunner, Envelope, Error, Inbox, Interrupt, PipelineEvent, PipelineValue,
        PipelineValueRx, PipelineValueTx, PipelineValues, Tap, TapFn, TapOutput, Ty,
    },
};
use futures_util::{Stream, StreamExt};
use serde_json::json;
use tokio::{sync::mpsc, task::JoinHandle};

/// `test.split` gives each space-separated word of its input as a value of
/// its own, and fails the input `fail`.
struct Split;

#[async_trait]
impl CommandRunner for Split {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, Error> {
        let input = input.try_into_string()?;
        if input == "fail" {
            return Err(Error::msg("split failed"));
        }
        Ok(input
            .split(' ')
            .map(str::to_string)
            .collect::<Vec<_>>()
            .into())
    }

    fn name(&self) -> &'static str {
        "test::split"
    }
}

/// `test.configured` gives its input, `=`, and the JSON of its configuration.
struct Configured;

#[async_trait]
impl CommandRunner for Configured {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, Error> {
        Ok(format!("{}={config}", input.try_into_string()?).into())
    }

    fn name(&self) -> &'static str {
        "test::configured"
    }
}

/// The events each `test.log` stage saw, under the name its configuration
/// gives, so that tests running at once keep apart.
static LOGS: Mutex<Vec<(String, u64, String)>> = Mutex::new(Vec::new());

fn log_of(name: &str) -> Vec<(u64, String)> {
    let logs = LOGS.lock().unwrap();
    logs.iter()
        .filter(|(log, _, _)| log == name)
        .map(|(_, input, event)| (*input, event.clone()))
        .collect()
}

/// `test.log` passes every event on as it came, noting its input and kind.
struct Log;

#[async_trait]
impl CommandRunner for Log {
    fn forward_stream(
        self: Arc<Self>,
        input_rx: PipelineValueRx,
        output: PipelineValueTx,
        _tap: Option<Tap>,
        config: Arc<serde_json::Value>,
    ) -> JoinHandle<Result<(), Error>> {
        tokio::spawn(async move {
            let name = config.as_str().unwrap_or_default().to_string();
            let mut inbox = Inbox::new(input_rx);
            loop {
                let envelope = inbox.next().await?;
                let event = match &envelope.event {
                    PipelineEvent::Value(value) => format!("{value:#}"),
                    PipelineEvent::Error(_) => "error".into(),
                    PipelineEvent::Finish => "finish".into(),
                    PipelineEvent::Cancel => "cancel".into(),
                    PipelineEvent::Close => "close".into(),
                };
                let close = event == "close";
                LOGS.lock()
                    .unwrap()
                    .push((name.clone(), envelope.input, event));
                output.send(envelope).await?;
                if close {
                    return Ok(());
                }
            }
        })
    }

    fn name(&self) -> &'static str {
        "test::log"
    }
}

macro_rules! register {
    ($def:ident, $name:literal, $command:expr) => {
        static $def: CommandDef = CommandDef {
            name: $name,
            module: "test",
            args: &[],
            init: |_, _| {
                Box::pin(async { Ok(Arc::new($command) as Arc<dyn CommandRunner + Send + Sync>) })
            },
            returns: Ty::String,
            kind: None,
            schema: None,
            config: None,
            shape: None,
            config_shape: None,
        };
        inventory::submit! { &$def }
    };
}

register!(SPLIT, "split", Split);
register!(CONFIGURED, "configured", Configured);
register!(LOG, "log", Log);

fn trickle(count: u32, delay_ms: u32) -> serde_json::Value {
    json!({
        "module": "debug",
        "command": "trickle",
        "args": {
            "count": { "type": "int", "value": count },
            "delay_ms": { "type": "int", "value": delay_ms }
        },
        "input": { "ref": "#/entry" },
        "returns": "string"
    })
}

/// A command of `pipeline.json`: `module.command` run on `input`.
fn step(name: &str, input: &str) -> serde_json::Value {
    let (module, command) = name.split_once('.').unwrap();
    json!({
        "module": module,
        "command": command,
        "input": { "ref": input },
        "returns": "string"
    })
}

/// Loads a bundle's one pipeline, whose entry takes `value_type`.
async fn load_taking(
    value_type: &str,
    output: &str,
    commands: &[(&str, serde_json::Value)],
) -> Bundle {
    let commands: serde_json::Map<_, _> = commands
        .iter()
        .map(|(id, command)| (id.to_string(), command.clone()))
        .collect();
    let definition = PipelineBundle::from_json(json!({
        "entry": { "value_type": value_type },
        "output": { "ref": output },
        "commands": commands
    }))
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    Bundle::from_definition(definition, dir.path(), None)
        .await
        .expect("the bundle loads")
}

async fn load(output: &str, commands: &[(&str, serde_json::Value)]) -> Bundle {
    load_taking("string", output, commands).await
}

/// The values `stream` gives, as `{value:#}` shows each, and then the error
/// it ends with, if any, as `error: <message>`.
async fn values(
    mut stream: impl Stream<Item = Result<PipelineValue, Error>> + Unpin,
) -> Vec<String> {
    let mut values = Vec::new();
    while let Some(value) = stream.next().await {
        match value {
            Ok(value) => values.push(format!("{value:#}")),
            Err(e) => {
                values.push(format!("error: {e}"));
                break;
            }
        }
    }
    values
}

/// A tap that calls `f` with each value's command id, command and value.
fn tap(
    f: impl Fn(&str, &Command, &PipelineEvent) -> TapOutput + Send + Sync + 'static,
) -> Arc<TapFn> {
    Arc::new(move |key, command, event| {
        let output = f(key, command, event);
        Box::pin(async move { output })
    })
}

fn string(s: &str) -> PipelineValue {
    PipelineValue::String(s.into())
}

// [spec:drt:def:pipeline.handle+1/test]
#[tokio::test]
async fn handles_run_apart_and_outlive_their_bundle() -> Result<(), String> {
    /// What each of two handles gives, the bundle dropped first and the
    /// first handle before the second runs.
    async fn seen() -> Vec<Vec<String>> {
        let bundle = load("rev", &[("rev", step("example.reverse", "#/entry"))]).await;
        let first = bundle.create(json!({})).await.unwrap();
        let second = bundle.create(json!({})).await.unwrap();
        drop(bundle);

        let abc = values(first.forward(string("abc")).await).await;
        drop(first);
        vec![abc, values(second.forward(string("xyz")).await).await]
    }
    each_handle_runs_its_own(seen().await)
}

// [spec:drt:sem:pipeline.handle.drop/test]
#[tokio::test]
async fn dropping_the_handle_ends_its_streams() -> Result<(), String> {
    /// The first item of a long input's stream, then each item it gives
    /// once its handle is dropped: `value`, or the error.
    async fn seen() -> Vec<String> {
        let bundle = load("trickle", &[("trickle", trickle(1000, 20))]).await;
        let handle = bundle.create(json!({})).await.unwrap();
        let mut stream = handle.forward("x".to_string().into()).await;
        let item = |item: Result<PipelineValue, Error>| match item {
            Ok(_) => "value".to_string(),
            Err(e) => format!("error: {e}"),
        };
        let mut items = vec![item(stream.next().await.unwrap())];

        drop(handle);
        let rest: Vec<_> = tokio::time::timeout(Duration::from_secs(5), stream.collect())
            .await
            .expect("the stream ends");
        items.extend(rest.into_iter().map(item));
        items
    }
    the_stream_ends_early(seen().await)
}

// [spec:drt:def:pipeline.handle.envelope/test]
// [spec:drt:def:pipeline.handle.stage+1/test]
#[tokio::test]
async fn stages_pass_each_input_on_under_its_id() -> Result<(), String> {
    async fn seen() -> Vec<String> {
        let bundle = load(
            "log",
            &[
                ("split", step("test.split", "#/entry")),
                ("log", step("test.log", "split")),
            ],
        )
        .await;
        let handle = bundle.create(json!({ "log": "stages" })).await.unwrap();
        let first = handle.forward("a b".to_string().into()).await;
        let second = handle.forward("fail".to_string().into()).await;
        let third = handle.forward("c".to_string().into()).await;
        for stream in [first, second, third] {
            let _: Vec<_> = stream.collect().await;
        }

        let mut seen: Vec<String> = log_of("stages")
            .into_iter()
            .map(|(i, e)| format!("{i}:{e}"))
            .collect();
        let close = Envelope::close();
        seen.push(format!(
            "close:{}:{}",
            close.input,
            matches!(close.event, PipelineEvent::Close)
        ));
        seen
    }
    passes_each_input_under_its_id(seen().await)
}

fn value(input: u64, text: &str) -> Envelope {
    let event = PipelineEvent::Value(PipelineValue::String(text.into()));
    Envelope { input, event }
}

fn cancel(input: u64) -> Envelope {
    let event = PipelineEvent::Cancel;
    Envelope { input, event }
}

// [spec:drt:def:pipeline.handle.stage+1/test]
#[tokio::test]
async fn an_inbox_hands_back_what_it_read_ahead() -> Result<(), String> {
    async fn seen() -> Vec<String> {
        let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
        let mut inbox = Inbox::new(rx);

        tx.send(value(2, "next")).await.unwrap();
        tx.send(cancel(3)).await.unwrap();
        let done = inbox
            .watch(1, async {
                tokio::time::sleep(Duration::from_millis(50)).await;
                "done"
            })
            .await
            .unwrap();
        let cancelled_3 = inbox.cancelled(3);
        let cancelled_2 = inbox.cancelled(2);

        tx.send(cancel(4)).await.unwrap();
        let stopped = inbox.watch(4, std::future::pending::<()>()).await.unwrap();
        tx.send(Envelope::close()).await.unwrap();
        let closed = inbox.watch(5, std::future::pending::<()>()).await.unwrap();

        let done = match done {
            Ok(s) => format!("ok:{s}"),
            Err(Interrupt::Cancelled) => "cancelled".to_string(),
            Err(Interrupt::Closed) => "closed".to_string(),
        };
        let mut seen = vec![
            format!("done:{done}"),
            format!("cancelled3:{cancelled_3}"),
            format!("cancelled2:{cancelled_2}"),
            format!("stopped:{}", matches!(stopped, Err(Interrupt::Cancelled))),
            format!("closed:{}", matches!(closed, Err(Interrupt::Closed))),
        ];
        for _ in 0..4 {
            let Envelope { input, event } = inbox.next().await.unwrap();
            seen.push(format!(
                "{input}:{}",
                matches!(event, PipelineEvent::Value(_))
            ));
        }
        seen
    }
    hands_back_read_ahead(seen().await)
}

// [spec:drt:def:pipeline.handle.stage+1/test]
#[tokio::test]
async fn an_inbox_reads_one_channel_ahead_at_most() -> Result<(), String> {
    async fn seen() -> Vec<String> {
        let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
        let mut inbox = Inbox::new(rx);
        let sent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let sender = tokio::spawn({
            let sent = Arc::clone(&sent);
            async move {
                for i in 0..3 * CHANNEL_CAPACITY {
                    tx.send(value(2, &i.to_string())).await.unwrap();
                    sent.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            }
        });

        let work = tokio::time::sleep(Duration::from_millis(300));
        let watch_ok = inbox.watch(1, work).await.unwrap().is_ok();
        let read = sent.load(std::sync::atomic::Ordering::SeqCst);
        let mut seen = vec![format!("watch:{watch_ok}"), format!("read:{read}")];

        for _ in 0..3 * CHANNEL_CAPACITY {
            let Envelope { event, .. } = inbox.next().await.unwrap();
            let PipelineEvent::Value(PipelineValue::String(s)) = event else {
                panic!("a value");
            };
            seen.push(s);
        }
        sender.await.unwrap();
        seen
    }
    reads_one_channel_ahead(seen().await)
}

// [spec:drt:req:pipeline.handle.wiring+1/test]
#[tokio::test]
async fn commands_are_wired_from_the_entry_outward() -> Result<(), String> {
    /// For each of two orders of the same commands, what the pipeline gives
    /// and the commands that ran, by name; then the error of each of two
    /// pipelines that cannot be wired.
    async fn seen() -> Vec<Vec<String>> {
        // `third` is wired in the second pass, once `first` is; `after` comes
        // after the output in the pass that wires it, so it never runs.
        let orders = [
            vec![
                ("third", step("example.reverse", "first")),
                ("first", step("example.upper", "#/entry")),
                ("before", step("example.reverse", "#/entry")),
            ],
            vec![
                ("first", step("example.upper", "#/entry")),
                ("third", step("example.reverse", "first")),
                ("after", step("example.reverse", "#/entry")),
            ],
        ];
        let mut seen = Vec::new();
        for commands in orders {
            let bundle = load("third", &commands).await;
            let pipe = pipe(&bundle).await;
            let taps = Arc::new(Mutex::new(Vec::new()));
            let ran = Arc::clone(&taps);
            let tap = tap(move |key, _, _| {
                ran.lock().unwrap().push(key.to_string());
                TapOutput::Continue
            });
            let config = Arc::new(json!({}));
            let handle = pipe.create_stream(config, Some(tap)).await.unwrap();
            seen.push(values(handle.forward(string("abc")).await).await);
            let mut taps = taps.lock().unwrap().clone();
            taps.sort();
            seen.push(taps);
        }

        for commands in [
            vec![("a", step("example.reverse", "nowhere"))],
            vec![
                ("a", step("example.reverse", "b")),
                ("b", step("example.reverse", "a")),
            ],
        ] {
            let bundle = load("a", &commands).await;
            let pipe = pipe(&bundle).await;
            let started = pipe.create_stream(Arc::new(json!({})), None).await;
            seen.push(vec![started.err().unwrap().to_string()]);
        }
        seen
    }
    wires_from_the_entry(seen().await)
}

// [spec:drt:req:pipeline.config/test]
#[tokio::test]
async fn each_command_gets_the_configuration_under_its_id() -> Result<(), String> {
    /// What each of two runs gives, for each configuration in turn.
    async fn seen() -> Vec<Vec<String>> {
        let bundle = load(
            "b",
            &[
                ("a", step("test.configured", "#/entry")),
                ("b", step("test.configured", "a")),
            ],
        )
        .await;
        let configs = [
            json!({ "b": "y", "nobody": 1 }),
            json!({ "a": { "k": 1 }, "b": [2] }),
            json!({}),
            json!("b"),
            json!(["a", "b"]),
        ];
        let mut seen = Vec::new();
        for config in configs {
            let handle = bundle.create(config).await.unwrap();
            for _ in 0..2 {
                seen.push(values(handle.forward(string("x")).await).await);
            }
        }
        seen
    }
    configures_each_command(seen().await)
}

// [spec:drt:req:pipeline.config.tap/test]
#[tokio::test]
async fn a_tap_sees_values_and_may_stop_them() -> Result<(), String> {
    /// What three inputs give through a tap that stops `stop`, then what
    /// the tap saw, then what a command that streams its values itself
    /// gives past a tap.
    async fn seen() -> Vec<Vec<String>> {
        let bundle = load("split", &[("split", step("test.split", "#/entry"))]).await;
        let taps = Arc::new(Mutex::new(Vec::new()));
        let saw = Arc::clone(&taps);
        let stopping = tap(move |key, command, event| {
            let PipelineEvent::Value(value) = event else {
                panic!("only values are tapped");
            };
            let value = format!("{value:#}");
            let module = &command.module;
            let name = &command.command;
            saw.lock()
                .unwrap()
                .push(format!("{key} {module}.{name} {value}"));
            if value == "stop" {
                TapOutput::Stop
            } else {
                TapOutput::Continue
            }
        });
        let handle = bundle.create_with_tap(json!({}), stopping).await.unwrap();
        let mut seen = Vec::new();
        for input in ["a stop b", "fail", "c"] {
            seen.push(values(handle.forward(string(input)).await).await);
        }
        seen.push(taps.lock().unwrap().clone());

        let bundle = load("trickle", &[("trickle", trickle(2, 0))]).await;
        let never = tap(|key, _, _| panic!("{key} streams its values itself"));
        let handle = bundle.create_with_tap(json!({}), never).await.unwrap();
        seen.push(values(handle.forward(string("t")).await).await);
        seen
    }
    the_tap_sees_and_stops(seen().await)
}

// [spec:drt:sem:example.text/test]
#[tokio::test]
async fn reverse_and_upper_work_on_unicode_text() -> Result<(), String> {
    /// What `example.reverse` and `example.upper` give for text, then for
    /// JSON.
    async fn seen() -> Vec<Vec<String>> {
        let mut seen = Vec::new();
        let texts = [
            ("rev", "example.reverse", "e\u{301}a"),
            ("up", "example.upper", "straße"),
        ];
        for (id, command, text) in texts {
            let bundle = load(id, &[(id, step(command, "#/entry"))]).await;
            let handle = bundle.create(json!({})).await.unwrap();
            seen.push(values(handle.forward(string(text)).await).await);
        }
        for command in ["example.reverse", "example.upper"] {
            let bundle = load_taking("json", "c", &[("c", step(command, "#/entry"))]).await;
            let handle = bundle.create(json!({})).await.unwrap();
            seen.push(values(handle.forward(json!("text").into()).await).await);
        }
        seen
    }
    reverses_and_uppers(seen().await)
}

/// A command with nothing but a name, keeping the default `forward`.
struct Unchanged;

#[async_trait]
impl CommandRunner for Unchanged {
    fn name(&self) -> &'static str {
        "test::unchanged"
    }
}

// [spec:drt:sem:module.forward/test]
#[tokio::test]
async fn forward_runs_a_command_on_one_value() -> Result<(), String> {
    /// A command's name and what its default `forward` gives, whether each
    /// of three conversions fails, then what three inputs give through a
    /// stage of `test.split`.
    async fn seen() -> Vec<String> {
        let unchanged = Arc::new(Unchanged);
        let mut seen = vec![unchanged.name().to_string()];
        let given = PipelineValue::Bytes(vec![1, 2]);
        let out = unchanged
            .forward(given, Arc::new(json!(null)))
            .await
            .unwrap();
        seen.push(match &out.0[..] {
            [PipelineValue::Bytes(b)] => format!("bytes {b:?}"),
            other => format!("{other:?}"),
        });

        let to_string = PipelineValue::Bytes(vec![]).try_into_string();
        seen.push(format!("bytes to string fails: {}", to_string.is_err()));
        let to_json = PipelineValue::String("1".into()).try_into_json();
        seen.push(format!("string to json fails: {}", to_json.is_err()));
        let to_bytes = PipelineValue::Json(json!("x")).try_into_bytes();
        seen.push(format!("json to bytes fails: {}", to_bytes.is_err()));

        let bundle = load("split", &[("split", step("test.split", "#/entry"))]).await;
        let handle = bundle.create(json!({})).await.unwrap();
        for input in ["a b c", "fail", "d"] {
            let given = values(handle.forward(string(input)).await).await;
            seen.push(given.join(" "));
        }
        seen
    }
    forwards_one_value(seen().await)
}

/// A pipe of `bundle`'s commands, built again from its context and
/// definition, to start with [`Pipe::create_stream`].
async fn pipe(bundle: &Bundle) -> Pipe {
    let definition = Arc::clone(bundle.definition());
    Pipe::new(Arc::clone(bundle.context()), definition)
        .await
        .expect("its commands build")
}

fn each_handle_runs_its_own(seen: Vec<Vec<String>>) -> Result<(), String> {
    if seen == [["cba"], ["zyx"]] {
        Ok(())
    } else {
        Err(format!("{seen:?}"))
    }
}

fn the_stream_ends_early(items: Vec<String>) -> Result<(), String> {
    let Some((first, rest)) = items.split_first() else {
        return Err("the stream gave nothing".into());
    };
    if first != "value" {
        return Err(format!("the first item is {first}"));
    }
    if rest.len() >= 999 {
        return Err("the trickle ran to its end".into());
    }
    for (i, item) in rest.iter().enumerate() {
        if item.starts_with("error: ") && item != "error: the pipeline stopped" {
            return Err(item.clone());
        }
        if item.starts_with("error: ") && i != rest.len() - 1 {
            return Err(format!("{item} did not end the stream"));
        }
    }
    Ok(())
}

fn passes_each_input_under_its_id(seen: Vec<String>) -> Result<(), String> {
    let Some((close, events)) = seen.split_last() else {
        return Err("no events recorded".into());
    };
    if close != "close:0:true" {
        return Err(format!("close envelope was {close:?}"));
    }
    let expected = [
        "1:a", "1:b", "1:finish", "2:error", "2:finish", "3:c", "3:finish",
    ];
    if events == expected {
        Ok(())
    } else {
        Err(format!("stage events were {events:#?}"))
    }
}

fn hands_back_read_ahead(seen: Vec<String>) -> Result<(), String> {
    if seen.len() != 9 {
        return Err(format!("{seen:?}"));
    }
    let (watches, order) = seen.split_at(5);
    let expected_watches = [
        "done:ok:done",
        "cancelled3:true",
        "cancelled2:false",
        "stopped:true",
        "closed:true",
    ];
    if watches != expected_watches {
        return Err(format!("watch outcomes: {watches:?}"));
    }
    if order != ["2:true", "3:false", "4:false", "0:false"] {
        return Err(format!("replay order: {order:?}"));
    }
    Ok(())
}

fn reads_one_channel_ahead(seen: Vec<String>) -> Result<(), String> {
    let mut want = vec![
        "watch:true".to_string(),
        format!("read:{}", 2 * CHANNEL_CAPACITY),
    ];
    want.extend((0..3 * CHANNEL_CAPACITY).map(|i| i.to_string()));
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:?}"))
    }
}

fn wires_from_the_entry(seen: Vec<Vec<String>>) -> Result<(), String> {
    let [gave, ran, gave_after, ran_after, nowhere, cycle] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    for gave in [gave, gave_after] {
        if gave != &["CBA"] {
            return Err(format!("the pipeline gave {gave:?}"));
        }
    }
    if ran != &["before", "first", "third"] || ran_after != &["first", "third"] {
        return Err(format!("the commands ran were {ran:?} and {ran_after:?}"));
    }
    for (error, stuck) in [(nowhere, "a"), (cycle, "b")] {
        let [error] = error.as_slice() else {
            return Err(format!("{error:?}"));
        };
        if !error.starts_with("Pipeline stuck") || !error.contains(&format!("\"{stuck}\"")) {
            return Err(format!("{error} is not stuck at {stuck}"));
        }
    }
    Ok(())
}

fn configures_each_command(seen: Vec<Vec<String>>) -> Result<(), String> {
    let want = [
        "x=null=\"y\"",
        "x={\"k\":1}=[2]",
        "x=null=null",
        "x=null=null",
        "x=null=null",
    ];
    let want: Vec<[&str; 1]> = want.iter().flat_map(|w| [[*w], [*w]]).collect();
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}

fn the_tap_sees_and_stops(seen: Vec<Vec<String>>) -> Result<(), String> {
    let [stopped, failed, c, taps, trickled] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if stopped != &["a"] || c != &["c"] {
        return Err(format!("the tap let {stopped:?} and {c:?} through"));
    }
    if !matches!(failed.as_slice(), [error] if error.starts_with("error: ")) {
        return Err(format!("a failing input gave {failed:?}"));
    }
    let tapped = [
        "split test.split a",
        "split test.split stop",
        "split test.split c",
    ];
    if taps != &tapped {
        return Err(format!("the tap saw {taps:?}"));
    }
    match trickled.as_slice() {
        [a, b] if a == "t#0" && b == "t#1" => Ok(()),
        _ => Err(format!("the trickle gave {trickled:?}")),
    }
}

fn reverses_and_uppers(seen: Vec<Vec<String>>) -> Result<(), String> {
    let refused = "error: Could not convert input to string";
    let want = [["a\u{301}e"], ["STRASSE"], [refused], [refused]];
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:?}"))
    }
}

fn forwards_one_value(seen: Vec<String>) -> Result<(), String> {
    let want = [
        "test::unchanged",
        "bytes [1, 2]",
        "bytes to string fails: true",
        "string to json fails: true",
        "json to bytes fails: true",
        "a b c",
        "error: split failed",
        "d",
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}
