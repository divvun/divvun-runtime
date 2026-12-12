#![cfg(feature = "fs")]

use std::sync::Arc;

use divvun_runtime::{ast::Pipe, bundle::Bundle};
use serde_json::json;

fn names_the_joined_command(refusal: Vec<String>) -> Result<(), String> {
    let [message, help] = refusal.as_slice() else {
        return Err(format!("not a message and its help: {refusal:?}"));
    };
    if !message.contains("joined") {
        return Err(format!("{message} does not name `joined`"));
    }
    match help.as_str() {
        "at pipeline.json:/commands/joined/input" => Ok(()),
        _ => Err(format!("{message} is located {help}")),
    }
}

// [spec:drt:req:pipeline.multiple-inputs/test]
#[tokio::test]
async fn several_inputs_fail_the_pipeline_naming_the_command() -> Result<(), String> {
    /// The message of the error starting the pipeline fails with, and its
    /// help, if it has any.
    async fn step() -> Vec<String> {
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
        let definition = Arc::clone(bundle.definition());
        let pipe = Pipe::new(Arc::clone(bundle.context()), definition)
            .await
            .expect("its commands build");
        match pipe.create_stream(Arc::new(json!({})), None).await {
            Ok(_) => vec!["the pipeline started".to_string()],
            Err(error) => {
                let help = miette::Diagnostic::help(&error).map(|h| h.to_string());
                std::iter::once(error.to_string()).chain(help).collect()
            }
        }
    }
    names_the_joined_command(step().await)
}
