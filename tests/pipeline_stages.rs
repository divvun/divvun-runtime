//! A running pipeline: how its stages are wired and pass events on, the
//! configuration and tap it starts with, and what dropping its handle does.

#![cfg(feature = "fs")]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use divvun_runtime::{
    ast::{CHANNEL_CAPACITY, Command, PipelineBundle, PipelineHandle},
    bundle::Bundle,
    modules::{
        CommandDef, CommandRunner, Envelope, Error, Inbox, Interrupt, PipelineEvent, PipelineValue,
        PipelineValueRx, PipelineValueTx, PipelineValues, Tap, TapFn, TapOutput, Ty,
    },
};
use futures_util::StreamExt;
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

/// The values the input `input` gives, and the error it ends with, if any.
async fn run(
    handle: &PipelineHandle,
    input: impl Into<PipelineValue>,
) -> (Vec<String>, Option<Error>) {
    let mut stream = handle.forward(input.into()).await;
    let mut values = Vec::new();
    while let Some(value) = stream.next().await {
        match value {
            Ok(value) => values.push(format!("{value:#}")),
            Err(e) => return (values, Some(e)),
        }
    }
    (values, None)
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

async fn values(handle: &PipelineHandle, input: &str) -> Vec<String> {
    let (values, error) = run(handle, input.to_string()).await;
    assert!(error.is_none(), "{error:?}");
    values
}

// [spec:drt:def:pipeline.handle+1/test]
#[tokio::test]
async fn handles_run_apart_and_outlive_their_bundle() {
    let bundle = load("rev", &[("rev", step("example.reverse", "#/entry"))]).await;
    let first = bundle.create(json!({})).await.unwrap();
    let second = bundle.create(json!({})).await.unwrap();
    drop(bundle);

    assert_eq!(values(&first, "abc").await, ["cba"]);
    drop(first);
    assert_eq!(values(&second, "xyz").await, ["zyx"]);
}

// [spec:drt:sem:pipeline.handle.drop/test]
#[tokio::test]
async fn dropping_the_handle_ends_its_streams() {
    let bundle = load("trickle", &[("trickle", trickle(1000, 20))]).await;
    let handle = bundle.create(json!({})).await.unwrap();
    let mut stream = handle.forward("x".to_string().into()).await;
    assert!(stream.next().await.unwrap().is_ok());

    drop(handle);
    let rest: Vec<_> = tokio::time::timeout(Duration::from_secs(5), stream.collect())
        .await
        .expect("the stream ends");
    assert!(rest.len() < 999, "the trickle ran to its end");
    for (i, item) in rest.iter().enumerate() {
        if let Err(e) = item {
            assert_eq!(e.to_string(), "the pipeline stopped");
            assert_eq!(i, rest.len() - 1, "an error ends the stream");
        }
    }
}

// [spec:drt:def:pipeline.handle.envelope/test]
// [spec:drt:def:pipeline.handle.stage+1/test]
#[tokio::test]
async fn stages_pass_each_input_on_under_its_id() {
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

    let seen = log_of("stages");
    let expected = [
        (1, "a"),
        (1, "b"),
        (1, "finish"),
        (2, "error"),
        (2, "finish"),
        (3, "c"),
        (3, "finish"),
    ];
    let expected: Vec<_> = expected.iter().map(|(i, e)| (*i, e.to_string())).collect();
    assert_eq!(seen, expected);

    let close = Envelope::close();
    assert_eq!(close.input, 0);
    assert!(matches!(close.event, PipelineEvent::Close));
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
async fn an_inbox_hands_back_what_it_read_ahead() {
    let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
    let mut inbox = Inbox::new(rx);

    tx.send(value(2, "next")).await.unwrap();
    tx.send(cancel(3)).await.unwrap();
    let done = inbox.watch(1, async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        "done"
    });
    assert!(matches!(done.await.unwrap(), Ok("done")));
    assert!(inbox.cancelled(3));
    assert!(!inbox.cancelled(2));

    tx.send(cancel(4)).await.unwrap();
    let stopped = inbox.watch(4, std::future::pending::<()>()).await.unwrap();
    assert!(matches!(stopped, Err(Interrupt::Cancelled)));
    tx.send(Envelope::close()).await.unwrap();
    let closed = inbox.watch(5, std::future::pending::<()>()).await.unwrap();
    assert!(matches!(closed, Err(Interrupt::Closed)));

    let mut order = Vec::new();
    for _ in 0..4 {
        let Envelope { input, event } = inbox.next().await.unwrap();
        order.push((input, matches!(event, PipelineEvent::Value(_))));
    }
    assert_eq!(order, [(2, true), (3, false), (4, false), (0, false)]);
}

// [spec:drt:def:pipeline.handle.stage+1/test]
#[tokio::test]
async fn an_inbox_reads_one_channel_ahead_at_most() {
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
    assert!(inbox.watch(1, work).await.unwrap().is_ok());
    let read = sent.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(read, 2 * CHANNEL_CAPACITY, "read ahead and channel full");

    for i in 0..3 * CHANNEL_CAPACITY {
        let Envelope { event, .. } = inbox.next().await.unwrap();
        let PipelineEvent::Value(PipelineValue::String(s)) = event else {
            panic!("a value");
        };
        assert_eq!(s, i.to_string());
    }
    sender.await.unwrap();
}

// [spec:drt:req:pipeline.handle.wiring+1/test]
#[tokio::test]
async fn commands_are_wired_from_the_entry_outward() {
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
    let wired = [vec!["first", "before", "third"], vec!["first", "third"]];
    for (commands, wired) in orders.iter().zip(wired) {
        let bundle = load("third", commands).await;
        let taps = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&taps);
        let tap = tap(move |key, _, _| {
            seen.lock().unwrap().push(key.to_string());
            TapOutput::Continue
        });
        let handle = bundle.create_with_tap(json!({}), tap).await.unwrap();
        assert_eq!(values(&handle, "abc").await, ["CBA"]);
        let mut taps = taps.lock().unwrap().clone();
        taps.sort_by_key(|key| wired.iter().position(|w| w == key));
        assert_eq!(taps, wired);
    }

    for (commands, stuck) in [
        (vec![("a", step("example.reverse", "nowhere"))], "a"),
        (
            vec![
                ("a", step("example.reverse", "b")),
                ("b", step("example.reverse", "a")),
            ],
            "b",
        ),
    ] {
        let bundle = load("a", &commands).await;
        let error = bundle.create(json!({})).await.err().unwrap().to_string();
        assert!(error.starts_with("Pipeline stuck"), "{error}");
        assert!(error.contains(&format!("\"{stuck}\"")), "{error}");
    }
}

// [spec:drt:req:pipeline.config/test]
#[tokio::test]
async fn each_command_gets_the_configuration_under_its_id() {
    let bundle = load(
        "b",
        &[
            ("a", step("test.configured", "#/entry")),
            ("b", step("test.configured", "a")),
        ],
    )
    .await;
    let cases = [
        (json!({ "b": "y", "nobody": 1 }), "x=null=\"y\""),
        (json!({ "a": { "k": 1 }, "b": [2] }), "x={\"k\":1}=[2]"),
        (json!({}), "x=null=null"),
        (json!("b"), "x=null=null"),
        (json!(["a", "b"]), "x=null=null"),
    ];
    for (config, expected) in cases {
        let handle = bundle.create(config).await.unwrap();
        for _ in 0..2 {
            assert_eq!(values(&handle, "x").await, [expected]);
        }
    }
}

// [spec:drt:req:pipeline.config.tap/test]
#[tokio::test]
async fn a_tap_sees_values_and_may_stop_them() {
    let bundle = load("split", &[("split", step("test.split", "#/entry"))]).await;
    let taps = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&taps);
    let stopping = tap(move |key, command, event| {
        let PipelineEvent::Value(value) = event else {
            panic!("only values are tapped");
        };
        let value = format!("{value:#}");
        let module = &command.module;
        let name = &command.command;
        seen.lock()
            .unwrap()
            .push(format!("{key} {module}.{name} {value}"));
        if value == "stop" {
            TapOutput::Stop
        } else {
            TapOutput::Continue
        }
    });
    let handle = bundle.create_with_tap(json!({}), stopping).await.unwrap();

    assert_eq!(values(&handle, "a stop b").await, ["a"]);
    let (fine, error) = run(&handle, "fail".to_string()).await;
    assert!(fine.is_empty() && error.is_some());
    assert_eq!(values(&handle, "c").await, ["c"]);
    let expected = [
        "split test.split a",
        "split test.split stop",
        "split test.split c",
    ];
    assert_eq!(*taps.lock().unwrap(), expected);

    let bundle = load("trickle", &[("trickle", trickle(2, 0))]).await;
    let never = tap(|key, _, _| panic!("{key} streams its values itself"));
    let handle = bundle.create_with_tap(json!({}), never).await.unwrap();
    assert_eq!(values(&handle, "t").await, ["t#0", "t#1"]);
}

// [spec:drt:sem:example.text/test]
#[tokio::test]
async fn reverse_and_upper_work_on_unicode_text() {
    let bundle = load("rev", &[("rev", step("example.reverse", "#/entry"))]).await;
    let handle = bundle.create(json!({})).await.unwrap();
    assert_eq!(values(&handle, "e\u{301}a").await, ["a\u{301}e"]);

    let bundle = load("up", &[("up", step("example.upper", "#/entry"))]).await;
    let handle = bundle.create(json!({})).await.unwrap();
    assert_eq!(values(&handle, "straße").await, ["STRASSE"]);

    for command in ["example.reverse", "example.upper"] {
        let bundle = load_taking("json", "c", &[("c", step(command, "#/entry"))]).await;
        let handle = bundle.create(json!({})).await.unwrap();
        let (out, error) = run(&handle, json!("text")).await;
        assert!(out.is_empty());
        assert_eq!(
            error.unwrap().to_string(),
            "Could not convert input to string"
        );
    }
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
async fn forward_runs_a_command_on_one_value() {
    let unchanged = Arc::new(Unchanged);
    assert_eq!(unchanged.name(), "test::unchanged");
    let given = PipelineValue::Bytes(vec![1, 2]);
    let out = unchanged
        .forward(given, Arc::new(json!(null)))
        .await
        .unwrap();
    assert!(matches!(&out.0[..], [PipelineValue::Bytes(b)] if b == &[1, 2]));

    assert!(PipelineValue::Bytes(vec![]).try_into_string().is_err());
    assert!(PipelineValue::String("1".into()).try_into_json().is_err());
    assert!(PipelineValue::Json(json!("x")).try_into_bytes().is_err());

    let bundle = load("split", &[("split", step("test.split", "#/entry"))]).await;
    let handle = bundle.create(json!({})).await.unwrap();
    assert_eq!(values(&handle, "a b c").await, ["a", "b", "c"]);
    let (_, error) = run(&handle, "fail".to_string()).await;
    assert_eq!(error.unwrap().to_string(), "split failed");
    assert_eq!(values(&handle, "d").await, ["d"]);
}
