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

/// What a string, bytes and JSON each gave through an entry of their own
/// type: each value as its `Debug`, or each error's message.
fn each_value_comes_back(gave: Vec<Vec<Result<String, String>>>) -> Result<(), String> {
    let want = [
        PipelineValue::String("viessu".into()),
        PipelineValue::Bytes(vec![1, 2, 3]),
        PipelineValue::Json(json!({ "n": 1 })),
    ]
    .map(|value| vec![Ok(format!("{value:?}"))]);
    if gave == want {
        Ok(())
    } else {
        Err(format!("gave {gave:?}, not {want:?}"))
    }
}

/// What JSON and bytes each gave through a string entry, then a string
/// through a JSON entry.
fn each_refusal_names_both(gave: Vec<Vec<Result<String, String>>>) -> Result<(), String> {
    let names = [("string", "json"), ("string", "bytes"), ("json", "string")];
    if gave.len() != names.len() {
        return Err(format!("gave {gave:?}"));
    }
    for (gave, (entry, given)) in gave.into_iter().zip(names) {
        match &gave[..] {
            [Err(message)] if message.contains(entry) && message.contains(given) => {}
            other => return Err(format!("a {entry} entry given {given} gave {other:?}")),
        }
    }
    Ok(())
}

/// Loading a pipeline whose entry takes `path`: its error's message, or
/// `Ok` when it loaded.
fn fails_naming_path(loaded: Result<(), String>) -> Result<(), String> {
    match loaded {
        Err(message) if message.contains("path") => Ok(()),
        Err(message) => Err(format!("failed with {message:?}")),
        Ok(()) => Err("an entry of path loaded".into()),
    }
}

// [spec:drt:req:pipeline.entry-type/test]
#[tokio::test(flavor = "multi_thread")]
async fn each_entry_takes_its_own_type() -> Result<(), String> {
    async fn step() -> Vec<Vec<Result<String, String>>> {
        let cases = [
            ("string", PipelineValue::String("viessu".into())),
            ("bytes", PipelineValue::Bytes(vec![1, 2, 3])),
            ("json", PipelineValue::Json(json!({ "n": 1 }))),
        ];
        let mut gave = Vec::new();
        for (value_type, input) in cases {
            let bundle = load(value_type).await.expect("the bundle loads");
            let handle = bundle.create(json!({})).await.expect("a pipeline");
            let values = (handle.forward(input).await)
                .map(|value| value.map(|v| format!("{v:?}")).map_err(|e| e.to_string()))
                .collect()
                .await;
            gave.push(values);
        }
        gave
    }
    each_value_comes_back(step().await)
}

// [spec:drt:req:pipeline.entry-type/test]
#[tokio::test(flavor = "multi_thread")]
async fn another_type_fails_naming_both() -> Result<(), String> {
    async fn step() -> Vec<Vec<Result<String, String>>> {
        let cases = [
            ("string", PipelineValue::Json(json!({ "n": 1 }))),
            ("string", PipelineValue::Bytes(vec![1])),
            ("json", PipelineValue::String("viessu".into())),
        ];
        let mut gave = Vec::new();
        for (value_type, input) in cases {
            let bundle = load(value_type).await.expect("the bundle loads");
            let handle = bundle.create(json!({})).await.expect("a pipeline");
            let values = (handle.forward(input).await)
                .map(|value| value.map(|v| format!("{v:?}")).map_err(|e| e.to_string()))
                .collect()
                .await;
            gave.push(values);
        }
        gave
    }
    each_refusal_names_both(step().await)
}

// [spec:drt:req:pipeline.entry-type/test]
#[tokio::test]
async fn path_is_not_a_value_type() -> Result<(), String> {
    async fn step() -> Result<(), String> {
        load("path")
            .await
            .map(drop)
            .map_err(|error| error.to_string())
    }
    fails_naming_path(step().await)
}
