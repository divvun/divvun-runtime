#![cfg(feature = "fs")]

use std::sync::Arc;

use divvun_runtime::{ast::Pipe, bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use serde_json::json;

fn gives_each_input_back(outputs: Vec<Vec<String>>) -> Result<(), String> {
    if outputs == [["viessu"], ["Dat"], [""]] {
        Ok(())
    } else {
        Err(format!("the inputs came back as {outputs:?}"))
    }
}

// [spec:drt:req:pipeline.output-entry+2/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_entry_output_gives_each_input_back() -> Result<(), String> {
    /// What each of three inputs run at once gives, each value that is not
    /// a string as its debug form.
    async fn step() -> Vec<Vec<String>> {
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
        let definition = Arc::clone(bundle.definition());
        let pipe = Pipe::new(Arc::clone(bundle.context()), definition)
            .await
            .expect("its commands build");
        let handle = (pipe.create_stream(Arc::new(json!({})), None).await).expect("a pipeline");

        let collect = async |input: PipelineValue| {
            let stream = handle.forward(input).await;
            stream
                .map(|value| match value.expect("the input runs") {
                    PipelineValue::String(s) => s,
                    other => format!("{other:?}"),
                })
                .collect::<Vec<_>>()
                .await
        };
        let (a, b, c) = tokio::join!(
            collect(PipelineValue::String("viessu".into())),
            collect(PipelineValue::String("Dat".into())),
            collect(PipelineValue::String(String::new())),
        );
        vec![a, b, c]
    }
    gives_each_input_back(step().await)
}
