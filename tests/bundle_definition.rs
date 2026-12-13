//! A bundle loaded from a definition already parsed, as the CLI loads one it
//! built from a TypeScript pipeline.

#![cfg(all(feature = "mod-cg3", feature = "fs"))]

use divvun_runtime::{ast::PipelineBundle, bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use serde_json::json;

const GRAMMAR: &str = "DELIMITERS = \"<.>\" ;\nLIST N = N ;\nSELECT N ;\n";
const INPUT: &str = "\"<viessu>\"\n\t\"viessu\" N\n\t\"viessu\" V\n";

fn definition() -> PipelineBundle {
    PipelineBundle::from_json(json!({
        "version": 1,
        "default": "reverse",
        "pipelines": {
            "reverse": {
                "entry": { "value_type": "string" },
                "output": { "ref": "rev" },
                "commands": {
                    "rev": {
                        "module": "example",
                        "command": "reverse",
                        "args": {},
                        "input": { "ref": "#/entry" },
                        "returns": "string"
                    }
                }
            },
            "disambiguate": {
                "entry": { "value_type": "string" },
                "output": { "ref": "cg" },
                "commands": {
                    "cg": {
                        "module": "cg3",
                        "command": "vislcg3",
                        "args": { "model_path": { "type": "path", "value": "grammar.cg3" } },
                        "input": { "ref": "#/entry" },
                        "returns": "string"
                    }
                }
            }
        }
    }))
    .unwrap()
}

/// Fails unless loading `disambiguate` lists the definition's pipelines
/// and disambiguates, its default pipeline has the command `rev`, and
/// `absent` fails to load. Each is as `Debug`, the text as it was given.
fn loads_as_defined(
    [pipelines, text, default_commands, absent]: [String; 4],
) -> Result<(), String> {
    if pipelines != format!("{:?}", ["reverse", "disambiguate"]) {
        return Err(format!("pipelines {pipelines}"));
    }
    if !text.contains("\"viessu\" N") || text.contains("\"viessu\" V") {
        return Err(format!("disambiguated to {text}"));
    }
    if !default_commands.contains("\"rev\"") {
        return Err(format!(
            "the default pipeline's commands are {default_commands}"
        ));
    }
    if absent != "true" {
        return Err("a pipeline the definition does not have loaded".into());
    }
    Ok(())
}

// [spec:drt:req:bundle.definition/test]
#[tokio::test]
async fn a_given_definition_loads_with_the_directory_assets() -> Result<(), String> {
    async fn step() -> [String; 4] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        std::fs::write(dir.path().join("assets/grammar.cg3"), GRAMMAR).unwrap();
        // A pipeline.json that is not one: loading must never read it.
        std::fs::write(dir.path().join("pipeline.json"), "not json").unwrap();

        let bundle = Bundle::from_definition(definition(), dir.path(), Some("disambiguate"))
            .await
            .expect("the bundle loads");
        let pipe = bundle.create(json!({})).await.expect("a pipeline");
        let mut output = pipe.forward(PipelineValue::String(INPUT.into())).await;
        let mut text = String::new();
        while let Some(value) = output.next().await {
            if let PipelineValue::String(s) = value.expect("output") {
                text.push_str(&s);
            }
        }

        let default = Bundle::from_definition(definition(), dir.path().join("pipeline.ts"), None)
            .await
            .expect("the default pipeline loads");
        let commands: Vec<_> = default.definition().commands.keys().collect();
        let missing = Bundle::from_definition(definition(), dir.path(), Some("absent")).await;
        [
            format!("{:?}", bundle.list_pipelines()),
            text,
            format!("{commands:?}"),
            format!("{:?}", missing.is_err()),
        ]
    }
    loads_as_defined(step().await)
}
