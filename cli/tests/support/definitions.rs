//! Pipeline definitions, written as an unpacked bundle's `pipeline.json`.

use std::path::Path;

use serde_json::{Value, json};

/// A definition that gives back what its entry, of type `entry`, takes.
pub fn echoing(entry: &str) -> Value {
    json!({
        "entry": { "value_type": entry },
        "output": { "ref": "#/entry" },
        "commands": {}
    })
}

pub fn write_pipeline(dir: &Path, definition: &Value) {
    std::fs::write(dir.join("pipeline.json"), definition.to_string()).unwrap();
}
