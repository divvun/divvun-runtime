use std::path::PathBuf;

use divvun_runtime::ast::{PipelineDefinition, Value};
use serde_json::json;

// [spec:drt:req:pipeline.assets-map/test]
#[test]
fn map_accessors_refuse_a_non_string_value() {
    let mixed: Value = serde_json::from_value(json!({ "N": "n.hfst", "V": 1 })).unwrap();
    assert!(mixed.try_as_map_path().is_none());
    assert!(mixed.try_as_map_string().is_none());

    let strings: Value = serde_json::from_value(json!({ "N": "n.hfst" })).unwrap();
    assert_eq!(
        strings.try_as_map_path().unwrap()["N"],
        PathBuf::from("n.hfst")
    );
    assert_eq!(strings.try_as_map_string().unwrap()["N"], "n.hfst");
}

// [spec:drt:req:pipeline.assets-map/test]
#[test]
fn assets_skip_a_map_with_a_non_string() {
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

    assert_eq!(pipeline.assets(), vec![PathBuf::from("phon.hfst")]);
}
