//! The commands that need no model: `jq.jq`, `ssml.strip` and
//! `cg3.streamcmd`.

#![cfg(feature = "fs")]

use divvun_runtime::{
    ast::PipelineBundle,
    bundle::Bundle,
    modules::{Error, PipelineValue},
};
use futures_util::StreamExt;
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

async fn run(
    bundle: &Bundle,
    config: serde_json::Value,
    input: PipelineValue,
) -> Result<Vec<PipelineValue>, Error> {
    let handle = bundle.create(config).await.unwrap();
    let mut stream = handle.forward(input).await;
    let mut values = Vec::new();
    while let Some(value) = stream.next().await {
        values.push(value?);
    }
    Ok(values)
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

#[cfg(feature = "mod-jq")]
async fn jq(filter: &str, input: serde_json::Value) -> Result<serde_json::Value, Error> {
    let bundle = load("json", "jq.jq", json!({ "filter": arg(filter) }))
        .await
        .expect("a filter is only parsed when run");
    let values = run(&bundle, json!({}), PipelineValue::Json(input)).await?;
    match &values[..] {
        [PipelineValue::Json(value)] => Ok(value.clone()),
        other => panic!("one JSON value, not {other:?}"),
    }
}

// [spec:drt:sem:jq.filter/test]
#[cfg(feature = "mod-jq")]
#[tokio::test]
async fn jq_runs_its_filter_on_each_input() {
    assert_eq!(jq(".a + 1", json!({ "a": 1 })).await.unwrap(), json!(2));
    let std = jq("map(ascii_downcase) | join(\"-\")", json!(["A", "B"]));
    assert_eq!(std.await.unwrap(), json!("a-b"));

    let missing = build_error(load("json", "jq.jq", json!({})).await);
    assert_eq!(missing, "at pipeline.json:/commands/c/args/filter");
    for filter in [".[", "nosuchfn(1)"] {
        let error = jq(filter, json!(1)).await.unwrap_err();
        assert!(error.to_string().contains("jq filter"), "{error}");
    }

    let bundle = load("string", "jq.jq", json!({ "filter": arg(".") }))
        .await
        .unwrap();
    let error = run(&bundle, json!({}), string("{}")).await.unwrap_err();
    assert_eq!(error.to_string(), "Could not convert input to json");
}

// [spec:drt:req:jq.filter.results/test]
#[cfg(feature = "mod-jq")]
#[tokio::test]
async fn jq_gives_one_value_for_each_input() {
    assert_eq!(jq("empty", json!(1)).await.unwrap(), json!(null));
    assert_eq!(jq(".[]", json!([3])).await.unwrap(), json!(3));
    assert_eq!(jq(".[]", json!([3, 1, 2])).await.unwrap(), json!([3, 1, 2]));
    let failing = ".[] | if . == 2 then error(\"two\") else . end";
    assert!(jq(failing, json!([1, 2, 3])).await.is_err());
}

// [spec:drt:sem:ssml.strip/test]
#[cfg(feature = "mod-ssml")]
#[tokio::test]
async fn strip_gives_the_text_of_an_ssml_document() {
    let bundle = load("string", "ssml.strip", json!({})).await.unwrap();
    let document = "<speak>Hello <break time=\"1s\"/><emphasis>world</emphasis></speak>";
    let values = run(&bundle, json!({}), string(document)).await.unwrap();
    assert!(
        matches!(&values[..], [PipelineValue::String(s)] if s == "Hello world"),
        "{values:?}"
    );

    let nested = string("<speak><speak>x</speak></speak>");
    let error = run(&bundle, json!({}), nested).await.unwrap_err();
    assert!(
        error
            .to_string()
            .contains("cannot be placed inside a Speak"),
        "{error}"
    );
    let bundle = load("bytes", "ssml.strip", json!({})).await.unwrap();
    let error = run(&bundle, json!({}), PipelineValue::Bytes(vec![b'a'])).await;
    assert_eq!(
        error.unwrap_err().to_string(),
        "Could not convert input to string"
    );
}

#[cfg(feature = "mod-cg3")]
async fn streamcmd(key: &str, config: serde_json::Value) -> String {
    let bundle = load("string", "cg3.streamcmd", json!({ "key": arg(key) }))
        .await
        .unwrap();
    let values = run(&bundle, json!({ "c": config }), string("\"<a>\"\n"))
        .await
        .unwrap();
    match &values[..] {
        [PipelineValue::String(s)] => s.clone(),
        other => panic!("one string, not {other:?}"),
    }
}

// [spec:drt:sem:cg3.streamcmd/test]
#[cfg(feature = "mod-cg3")]
#[tokio::test]
async fn streamcmd_puts_its_line_before_the_stream() {
    assert_eq!(
        streamcmd("FLUSH", json!(null)).await,
        "<STREAMCMD:FLUSH>\n\"<a>\"\n"
    );
    assert_eq!(
        streamcmd("EXIT", json!("ignored")).await,
        "<STREAMCMD:EXIT>\n\"<a>\"\n"
    );

    for args in [json!({}), json!({ "key": { "type": "int", "value": 1 } })] {
        let error = build_error(load("string", "cg3.streamcmd", args).await);
        assert_eq!(error, "at pipeline.json:/commands/c/args/key");
    }
    let bundle = load("string", "cg3.streamcmd", json!({ "key": arg("FLUSH") }))
        .await
        .unwrap();
    assert_eq!(
        bundle.definition().commands["c"].kind.as_deref(),
        Some("cg3")
    );
}

// [spec:drt:req:cg3.streamcmd.vars/test]
#[cfg(feature = "mod-cg3")]
#[tokio::test]
async fn setvar_and_remvar_take_their_configured_value() {
    let object = json!({ "s": "x", "n": 2, "b": true, "a": [1, "y"], "z": null, "o": { "k": 1 } });
    let cases = [
        (json!("x y"), "x y"),
        (json!(1.5), "1.5"),
        (json!(false), "false"),
        (json!([1, "y", null]), "1,\"y\",null"),
        (object, "s=x,n=2,b=true,a=[1,\"y\"],z,o"),
    ];
    for key in ["SETVAR", "REMVAR"] {
        for (config, value) in &cases {
            let line = format!("<STREAMCMD:{key}:{value}>\n\"<a>\"\n");
            assert_eq!(streamcmd(key, config.clone()).await, line);
        }
        for config in [json!(null), json!([]), json!({})] {
            assert_eq!(streamcmd(key, config).await, "\"<a>\"\n");
        }
    }
}
