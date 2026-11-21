//! An entry's value type: what a pipeline takes, and what forwarding a value
//! of another type does.

#![cfg(feature = "fs")]

use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use serde_json::json;

/// A pipeline whose output is its entry, which takes `value_type`.
async fn load(value_type: &str) -> Result<Bundle, divvun_runtime::bundle::Error> {
    let pipeline = json!({
        "entry": { "value_type": value_type },
        "output": { "ref": "#/entry" },
        "commands": {}
    });
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("pipeline.json"),
        serde_json::to_vec(&pipeline).unwrap(),
    )
    .unwrap();
    Bundle::from_path(dir.path()).await
}

async fn run(bundle: &Bundle, input: PipelineValue) -> Vec<Result<PipelineValue, String>> {
    let handle = bundle.create(json!({})).await.expect("a pipeline");
    handle
        .forward(input)
        .await
        .map(|value| value.map_err(|e| e.to_string()))
        .collect()
        .await
}

fn refusal(results: Vec<Result<PipelineValue, String>>) -> String {
    match results.as_slice() {
        [Err(message)] => message.clone(),
        other => panic!("the input should fail, alone, but gave {other:?}"),
    }
}

// [spec:drt:req:pipeline.entry-type/test]
#[tokio::test(flavor = "multi_thread")]
async fn each_entry_takes_its_own_type() {
    let cases = [
        ("string", PipelineValue::String("viessu".into())),
        ("bytes", PipelineValue::Bytes(vec![1, 2, 3])),
        ("json", PipelineValue::Json(json!({ "n": 1 }))),
    ];
    for (value_type, input) in cases {
        let bundle = load(value_type).await.expect("the bundle loads");
        let results = run(&bundle, input.clone()).await;
        match results.as_slice() {
            [Ok(value)] => assert_eq!(format!("{value:?}"), format!("{input:?}")),
            other => panic!("a {value_type} entry gave {other:?}"),
        }
    }
}

// [spec:drt:req:pipeline.entry-type/test]
#[tokio::test(flavor = "multi_thread")]
async fn another_type_fails_naming_both() {
    let bundle = load("string").await.expect("the bundle loads");
    let message = refusal(run(&bundle, PipelineValue::Json(json!({ "n": 1 }))).await);
    assert!(
        message.contains("string") && message.contains("json"),
        "{message}"
    );
    let message = refusal(run(&bundle, PipelineValue::Bytes(vec![1])).await);
    assert!(
        message.contains("string") && message.contains("bytes"),
        "{message}"
    );

    let bundle = load("json").await.expect("the bundle loads");
    let message = refusal(run(&bundle, PipelineValue::String("viessu".into())).await);
    assert!(
        message.contains("json") && message.contains("string"),
        "{message}"
    );
}

// [spec:drt:req:pipeline.entry-type/test]
#[tokio::test]
async fn path_is_not_a_value_type() {
    let message = match load("path").await {
        Ok(_) => panic!("an entry of path loaded"),
        Err(error) => error.to_string(),
    };
    assert!(message.contains("path"), "{message}");
}
