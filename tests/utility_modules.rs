//! The commands that need no model: `jq.jq`, `ssml.strip` and
//! `cg3.streamcmd`.

#![cfg(feature = "fs")]

use divvun_runtime::{
    ast::{PipelineBundle, PipelineHandle},
    bundle::Bundle,
    modules::{Error, PipelineValue},
};
use futures_util::{Stream, StreamExt};
use miette::Diagnostic;
use serde_json::json;

/// Loads a pipeline whose entry takes `value_type`, of the one command
/// `command` with `args`.
async fn load(
    value_type: &str,
    command: &str,
    args: serde_json::Value,
) -> Result<Bundle, divvun_runtime::bundle::Error> {
    let (module, command) = command.split_once('.').unwrap();
    let definition = PipelineBundle::from_json(json!({
        "entry": { "value_type": value_type },
        "output": { "ref": "c" },
        "commands": {
            "c": {
                "module": module,
                "command": command,
                "args": args,
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    }))
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    Bundle::from_definition(definition, dir.path(), None).await
}

async fn start(
    loaded: Result<Bundle, divvun_runtime::bundle::Error>,
    config: serde_json::Value,
) -> PipelineHandle {
    let bundle = loaded.expect("the command builds");
    bundle.create(config).await.unwrap()
}

/// What `stream` gives: each value, a JSON one as its text, and then the
/// error it ends with, if any, as `error: <message>`.
async fn shown(
    mut stream: impl Stream<Item = Result<PipelineValue, Error>> + Unpin,
) -> Vec<String> {
    let mut shown = Vec::new();
    while let Some(value) = stream.next().await {
        match value {
            Ok(PipelineValue::String(s)) => shown.push(s),
            Ok(PipelineValue::Json(json)) => shown.push(json.to_string()),
            Ok(other) => shown.push(format!("{other:?}")),
            Err(e) => {
                shown.push(format!("error: {e}"));
                break;
            }
        }
    }
    shown
}

fn string(s: &str) -> PipelineValue {
    PipelineValue::String(s.into())
}

fn arg(value: &str) -> serde_json::Value {
    json!({ "type": "string", "value": value })
}

/// The help of the error building the command fails with.
fn build_error(result: Result<Bundle, divvun_runtime::bundle::Error>) -> String {
    let error = result.err().expect("building fails");
    error.help().map(|h| h.to_string()).unwrap_or_default()
}

// [spec:drt:sem:jq.filter/test]
#[cfg(feature = "mod-jq")]
#[tokio::test]
async fn jq_runs_its_filter_on_each_input() -> Result<(), String> {
    /// What each filter gives for its input, then the help of building
    /// with no filter, then what a filter gives for a string.
    async fn step() -> Vec<Vec<String>> {
        let mut seen = Vec::new();
        for (filter, input) in [
            (".a + 1", json!({ "a": 1 })),
            ("map(ascii_downcase) | join(\"-\")", json!(["A", "B"])),
            (".[", json!(1)),
            ("nosuchfn(1)", json!(1)),
        ] {
            let args = json!({ "filter": arg(filter) });
            let handle = start(load("json", "jq.jq", args).await, json!({})).await;
            seen.push(shown(handle.forward(PipelineValue::Json(input)).await).await);
        }
        seen.push(vec![build_error(load("json", "jq.jq", json!({})).await)]);
        let args = json!({ "filter": arg(".") });
        let handle = start(load("string", "jq.jq", args).await, json!({})).await;
        seen.push(shown(handle.forward(string("{}")).await).await);
        seen
    }
    filters_each_input(step().await)
}

// [spec:drt:req:jq.filter.results/test]
#[cfg(feature = "mod-jq")]
#[tokio::test]
async fn jq_gives_one_value_for_each_input() -> Result<(), String> {
    async fn step() -> Vec<Vec<String>> {
        let failing = ".[] | if . == 2 then error(\"two\") else . end";
        let mut seen = Vec::new();
        for (filter, input) in [
            ("empty", json!(1)),
            (".[]", json!([3])),
            (".[]", json!([3, 1, 2])),
            (failing, json!([1, 2, 3])),
        ] {
            let args = json!({ "filter": arg(filter) });
            let handle = start(load("json", "jq.jq", args).await, json!({})).await;
            seen.push(shown(handle.forward(PipelineValue::Json(input)).await).await);
        }
        seen
    }
    one_value_for_each(step().await)
}

// [spec:drt:sem:ssml.strip/test]
#[cfg(feature = "mod-ssml")]
#[tokio::test]
async fn strip_gives_the_text_of_an_ssml_document() -> Result<(), String> {
    /// What a document gives, then a document nested in another, then
    /// bytes.
    async fn step() -> Vec<Vec<String>> {
        let handle = start(load("string", "ssml.strip", json!({})).await, json!({})).await;
        let document = "<speak>Hello <break time=\"1s\"/><emphasis>world</emphasis></speak>";
        let mut seen = vec![shown(handle.forward(string(document)).await).await];
        let nested = string("<speak><speak>x</speak></speak>");
        seen.push(shown(handle.forward(nested).await).await);

        let handle = start(load("bytes", "ssml.strip", json!({})).await, json!({})).await;
        seen.push(shown(handle.forward(PipelineValue::Bytes(vec![b'a'])).await).await);
        seen
    }
    strips_to_the_text(step().await)
}

// [spec:drt:sem:cg3.streamcmd/test]
#[cfg(feature = "mod-cg3")]
#[tokio::test]
async fn streamcmd_puts_its_line_before_the_stream() -> Result<(), String> {
    /// What `FLUSH` and `EXIT` give, then the help of building with no key
    /// and with one that is not a string, then the kind a loaded command
    /// takes.
    async fn step() -> Vec<String> {
        let mut seen = Vec::new();
        for (key, config) in [("FLUSH", json!(null)), ("EXIT", json!("ignored"))] {
            let args = json!({ "key": arg(key) });
            let handle = start(
                load("string", "cg3.streamcmd", args).await,
                json!({ "c": config }),
            )
            .await;
            seen.extend(shown(handle.forward(string("\"<a>\"\n")).await).await);
        }
        for args in [json!({}), json!({ "key": { "type": "int", "value": 1 } })] {
            seen.push(build_error(load("string", "cg3.streamcmd", args).await));
        }
        let bundle = load("string", "cg3.streamcmd", json!({ "key": arg("FLUSH") }))
            .await
            .unwrap();
        seen.push(format!("{:?}", bundle.definition().commands["c"].kind));
        seen
    }
    puts_its_line_first(step().await)
}

// [spec:drt:req:cg3.streamcmd.vars/test]
#[cfg(feature = "mod-cg3")]
#[tokio::test]
async fn setvar_and_remvar_take_their_configured_value() -> Result<(), String> {
    /// For `SETVAR` and then `REMVAR`, what each configuration gives.
    async fn step() -> Vec<Vec<String>> {
        let object =
            json!({ "s": "x", "n": 2, "b": true, "a": [1, "y"], "z": null, "o": { "k": 1 } });
        let configs = [
            json!("x y"),
            json!(1.5),
            json!(false),
            json!([1, "y", null]),
            object,
            json!(null),
            json!([]),
            json!({}),
        ];
        let mut seen = Vec::new();
        for key in ["SETVAR", "REMVAR"] {
            for config in &configs {
                let args = json!({ "key": arg(key) });
                let config = json!({ "c": config });
                let handle = start(load("string", "cg3.streamcmd", args).await, config).await;
                seen.push(shown(handle.forward(string("\"<a>\"\n")).await).await);
            }
        }
        seen
    }
    takes_the_configured_value(step().await)
}

#[cfg(feature = "mod-jq")]
fn filters_each_input(seen: Vec<Vec<String>>) -> Result<(), String> {
    let [sum, joined, unclosed, unknown, missing, text] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if sum != &["2"] || joined != &["\"a-b\""] {
        return Err(format!("the filters gave {sum:?} and {joined:?}"));
    }
    for error in [unclosed, unknown] {
        if !matches!(error.as_slice(), [e] if e.starts_with("error: ") && e.contains("jq filter")) {
            return Err(format!("a bad filter gave {error:?}"));
        }
    }
    if missing != &["at pipeline.json:/commands/c/args/filter"] {
        return Err(format!("building with no filter fails {missing:?}"));
    }
    match text.as_slice() {
        [e] if e == "error: Could not convert input to json" => Ok(()),
        _ => Err(format!("a string gave {text:?}")),
    }
}

#[cfg(feature = "mod-jq")]
fn one_value_for_each(seen: Vec<Vec<String>>) -> Result<(), String> {
    let [empty, one, many, failing] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if (empty, one, many)
        != (
            &vec!["null".to_string()],
            &vec!["3".to_string()],
            &vec!["[3,1,2]".to_string()],
        )
    {
        return Err(format!("{empty:?}, {one:?} and {many:?}"));
    }
    match failing.last() {
        Some(e) if e.starts_with("error: ") => Ok(()),
        _ => Err(format!("a filter that fails gave {failing:?}")),
    }
}

#[cfg(feature = "mod-ssml")]
fn strips_to_the_text(seen: Vec<Vec<String>>) -> Result<(), String> {
    let [text, nested, bytes] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if text != &["Hello world"] {
        return Err(format!("the document gave {text:?}"));
    }
    if !matches!(nested.as_slice(), [e] if e.contains("cannot be placed inside a Speak")) {
        return Err(format!("a nested document gave {nested:?}"));
    }
    match bytes.as_slice() {
        [e] if e == "error: Could not convert input to string" => Ok(()),
        _ => Err(format!("bytes gave {bytes:?}")),
    }
}

#[cfg(feature = "mod-cg3")]
fn puts_its_line_first(seen: Vec<String>) -> Result<(), String> {
    let want = [
        "<STREAMCMD:FLUSH>\n\"<a>\"\n",
        "<STREAMCMD:EXIT>\n\"<a>\"\n",
        "at pipeline.json:/commands/c/args/key",
        "at pipeline.json:/commands/c/args/key",
        "Some(\"cg3\")",
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}

#[cfg(feature = "mod-cg3")]
fn takes_the_configured_value(seen: Vec<Vec<String>>) -> Result<(), String> {
    let values = [
        "x y",
        "1.5",
        "false",
        "1,\"y\",null",
        "s=x,n=2,b=true,a=[1,\"y\"],z,o",
    ];
    let mut want = Vec::new();
    for key in ["SETVAR", "REMVAR"] {
        want.extend(values.map(|value| vec![format!("<STREAMCMD:{key}:{value}>\n\"<a>\"\n")]));
        want.extend([(); 3].map(|()| vec!["\"<a>\"\n".to_string()]));
    }
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}
