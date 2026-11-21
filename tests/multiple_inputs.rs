#![cfg(feature = "fs")]

use divvun_runtime::bundle::Bundle;
use serde_json::json;

// [spec:drt:req:pipeline.multiple-inputs/test]
#[tokio::test]
async fn several_inputs_fail_the_pipeline_naming_the_command() {
    let pipeline = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "joined" },
        "commands": {
            "upper": {
                "module": "example",
                "command": "upper",
                "input": { "ref": "#/entry" },
                "returns": "string"
            },
            "reverse": {
                "module": "example",
                "command": "reverse",
                "input": { "ref": "#/entry" },
                "returns": "string"
            },
            "joined": {
                "module": "example",
                "command": "upper",
                "input": [{ "ref": "upper" }, { "ref": "reverse" }],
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
    let error = match bundle.create(json!({})).await {
        Ok(_) => panic!("a command with several inputs cannot start"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("joined"), "{error}");
    let help = miette::Diagnostic::help(&error).map(|h| h.to_string());
    assert_eq!(
        help.as_deref(),
        Some("at pipeline.json:/commands/joined/input")
    );
}
