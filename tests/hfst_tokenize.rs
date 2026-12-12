//! `hfst.tokenize` with a pmatch tokenizer the test compiles.

#![cfg(all(feature = "fs", feature = "mod-hfst", feature = "mod-cg3"))]

use divvun_runtime_test_fixtures as common;

use divvun_runtime::{ast::PipelineBundle, bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use miette::Diagnostic;
use serde_json::json;

/// `cat` with two analyses, weighted 1 and 2, the first given twice.
const CAT: &str = "Define TOP [ {cat} [ 0:%+N::1 | 0:%+V::2 | 0:%+N::1 ] ] ;\n";

/// Loads, from a bundle directory holding `assets/tok.pmhfst` compiled from
/// [`CAT`], a pipeline whose entry takes `value_type` and tokenizes it with
/// `args`.
async fn load(
    value_type: &str,
    args: serde_json::Value,
) -> (
    tempfile::TempDir,
    Result<Bundle, divvun_runtime::bundle::Error>,
) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    common::tokenizer(&dir.path().join("assets/tok.pmhfst"), CAT);
    std::fs::write(dir.path().join("assets/not.pmhfst"), "not a tokenizer").unwrap();
    let definition = PipelineBundle::from_json(json!({
        "entry": { "value_type": value_type },
        "output": { "ref": "tok" },
        "commands": {
            "tok": {
                "module": "hfst",
                "command": "tokenize",
                "args": args,
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    }))
    .unwrap();
    let bundle = Bundle::from_definition(definition, dir.path(), None).await;
    (dir, bundle)
}

fn model(path: &str) -> serde_json::Value {
    json!({ "model_path": { "type": "path", "value": path } })
}

// [spec:drt:sem:hfst.tokenize/test]
#[tokio::test(flavor = "multi_thread")]
async fn tokens_become_cohorts_of_weighted_analyses() {
    let out = common::tokenize(CAT, "tok", &["cat dog\u{0}cat."]).await;
    let cohort = "\"<cat>\"\n\t\"cat\"+N <W:1.0>\n\t\"cat\"+V <W:2.0>\n";
    let stream = format!("{cohort}: dog\n<STREAMCMD:FLUSH>\n{cohort}:.\n");
    assert_eq!(out, [[stream]]);

    let (_dir, bundle) = load("string", model("tok.pmhfst")).await;
    let bundle = bundle.unwrap();
    assert_eq!(
        bundle.definition().commands["tok"].kind.as_deref(),
        Some("cg3")
    );
    let handle = bundle.create(json!({})).await.unwrap();
    for _ in 0..2 {
        let mut stream = handle.forward(PipelineValue::String("cat".into())).await;
        let value = stream.next().await.unwrap().unwrap();
        assert!(matches!(value, PipelineValue::String(s) if s == cohort));
    }

    let (_dir, bundle) = load("bytes", model("tok.pmhfst")).await;
    let handle = bundle.unwrap().create(json!({})).await.unwrap();
    let mut stream = handle.forward(PipelineValue::Bytes(b"cat".to_vec())).await;
    let error = stream.next().await.unwrap().unwrap_err();
    assert_eq!(error.to_string(), "Could not convert input to string");
}

// [spec:drt:req:hfst.tokenize.model/test]
#[tokio::test(flavor = "multi_thread")]
async fn building_fails_on_a_missing_or_bad_model() {
    let help = |result: Result<Bundle, divvun_runtime::bundle::Error>| {
        let error = result.err().expect("building fails");
        (error.to_string(), error.help().map(|h| h.to_string()))
    };

    let (_dir, missing) = load("string", json!({})).await;
    let (_, location) = help(missing);
    assert_eq!(
        location.as_deref(),
        Some("at pipeline.json:/commands/tok/args/model_path")
    );

    let (_dir, unreadable) = load("string", model("nowhere.pmhfst")).await;
    let (message, location) = help(unreadable);
    let location = location.unwrap_or_default();
    assert!(
        format!("{message} {location}").contains("nowhere.pmhfst"),
        "{message} {location}"
    );

    let (_dir, not_tokenizer) = load("string", model("not.pmhfst")).await;
    let (message, _) = help(not_tokenizer);
    assert!(message.contains("not.pmhfst"), "{message}");
}
