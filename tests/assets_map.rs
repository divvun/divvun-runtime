use std::path::PathBuf;

use divvun_runtime::ast::{PipelineDefinition, Value};
use serde_json::json;

/// Reads of a map of a number and a string, as paths then as strings, as
/// their `Debug`; then the value of `N` in a map of strings, as a path and
/// as a string.
fn mixed_refused_strings_read(reads: [Option<String>; 4]) -> Result<(), String> {
    let want = [None, None, Some("n.hfst".into()), Some("n.hfst".into())];
    if reads == want {
        Ok(())
    } else {
        Err(format!("read {reads:?}, not {want:?}"))
    }
}

fn only_the_model(assets: Vec<PathBuf>) -> Result<(), String> {
    if assets == [PathBuf::from("phon.hfst")] {
        Ok(())
    } else {
        Err(format!("assets {assets:?}"))
    }
}

// [spec:drt:req:pipeline.assets-map/test]
#[test]
fn map_accessors_refuse_a_non_string_value() -> Result<(), String> {
    fn step() -> [Option<String>; 4] {
        let mixed: Value = serde_json::from_value(json!({ "N": "n.hfst", "V": 1 })).unwrap();
        let strings: Value = serde_json::from_value(json!({ "N": "n.hfst" })).unwrap();
        [
            mixed.try_as_map_path().map(|map| format!("{map:?}")),
            mixed.try_as_map_string().map(|map| format!("{map:?}")),
            (strings.try_as_map_path()).map(|map| map["N"].to_str().unwrap().to_string()),
            strings.try_as_map_string().map(|map| map["N"].clone()),
        ]
    }
    mixed_refused_strings_read(step())
}

// [spec:drt:req:pipeline.assets-map/test]
#[test]
fn assets_skip_a_map_with_a_non_string() -> Result<(), String> {
    fn step() -> Vec<PathBuf> {
        let pipeline: PipelineDefinition = serde_json::from_value(json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "phon" },
            "commands": {
                "phon": {
                    "module": "speech",
                    "command": "phon",
                    "args": {
                        "model": { "type": "path", "value": "phon.hfst" },
                        "tag_models": { "type": "{path}", "value": { "N": "n.hfst", "V": 1 } }
                    },
                    "input": { "ref": "#/entry" },
                    "returns": "string"
                }
            }
        }))
        .unwrap();
        pipeline.assets()
    }
    only_the_model(step())
}
