#![cfg(feature = "fs")]

use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use serde_json::json;

// [spec:drt:req:pipeline.output-entry+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_entry_output_gives_each_input_back() {
    let pipeline = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "#/entry" },
        "commands": {
            "upper": {
                "module": "example",
                "command": "upper",
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    });
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("pipeline.json"),
        serde_json::to_vec(&pipeline).unwrap(),
    )
    .unwrap();
    let bundle = Bundle::from_path(dir.path())
        .await
        .expect("the bundle loads");
    let handle = bundle.create(json!({})).await.expect("a pipeline");

    let collect = async |input: PipelineValue| {
        let stream = handle.forward(input).await;
        stream
            .map(|value| match value.expect("the input runs") {
                PipelineValue::String(s) => s,
                other => panic!("the input comes back as it went in, not {other}"),
            })
            .collect::<Vec<_>>()
            .await
    };
    let (a, b, c) = tokio::join!(
        collect(PipelineValue::String("viessu".into())),
        collect(PipelineValue::String("Dat".into())),
        collect(PipelineValue::String(String::new())),
    );
    assert_eq!(a, ["viessu"]);
    assert_eq!(b, ["Dat"]);
    assert_eq!(c, [""]);
}
