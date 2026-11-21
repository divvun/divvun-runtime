use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use futures_util::StreamExt;
use serde_json::json;

use super::Forward;
use crate::{bundle::Bundle, modules::PipelineValue};

// [spec:drt:req:runtime.forward.reuse/test]
#[tokio::test(flavor = "multi_thread")]
async fn each_configuration_starts_one_pipeline() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("assets")).unwrap();
    let inner = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "upper" },
        "commands": {
            "upper": {
                "module": "example",
                "command": "upper",
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    });
    let mut writer = BoxFileWriter::create_with_alignment(dir.path().join("assets/inner.drb"), 16)
        .await
        .unwrap();
    writer
        .insert(
            &CompressionConfig::new(Compression::Stored),
            BoxPath::new("pipeline.json").unwrap(),
            &mut std::io::Cursor::new(serde_json::to_vec(&inner).unwrap()),
            Default::default(),
        )
        .await
        .unwrap();
    writer.finish().await.unwrap();
    let outer = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "fwd" },
        "commands": {
            "fwd": {
                "module": "runtime",
                "command": "forward",
                "args": { "pipeline_path": { "type": "path", "value": "inner.drb" } },
                "input": { "ref": "#/entry" },
                "returns": "any"
            }
        }
    });
    std::fs::write(
        dir.path().join("pipeline.json"),
        serde_json::to_vec(&outer).unwrap(),
    )
    .unwrap();
    let bundle = Bundle::from_path(dir.path()).await.expect("it loads");

    // The first two are one configuration, their keys in another order.
    for config in [
        json!({ "fwd": { "a": 1, "b": 2 } }),
        json!({ "fwd": { "b": 2, "a": 1 } }),
        json!({ "fwd": { "a": 2 } }),
    ] {
        let handle = bundle.create(config).await.expect("a pipeline");
        let inputs = ["viessu", "dat", "ja"];
        let streams = inputs.map(|input| handle.forward(PipelineValue::String(input.into())));
        for (input, stream) in inputs
            .into_iter()
            .zip(futures_util::future::join_all(streams).await)
        {
            let values = stream
                .map(|value| match value.expect("the input runs") {
                    PipelineValue::String(s) => s,
                    other => panic!("upper gives a string, not {other}"),
                })
                .collect::<Vec<_>>()
                .await;
            assert_eq!(values, [input.to_uppercase()]);
        }
    }

    let (_, forward) = bundle
        .command::<Forward>(Some("fwd"))
        .expect("fwd is a runtime.forward");
    assert_eq!(forward.pipelines.lock().await.len(), 2);
}
