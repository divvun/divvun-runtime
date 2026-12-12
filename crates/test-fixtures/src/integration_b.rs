//! Helpers that start a pipeline and give its handle, so that a test runs
//! its inputs through it with `forward` itself. They load a bundle from a
//! directory, which only divvun-runtime with `fs` can.

#![cfg(feature = "fs")]

use divvun_runtime::{ast::PipelineHandle, bundle::Bundle};
use serde_json::json;

/// Starts a directory bundle whose pipeline tokenizes its input with the
/// tokenizer `script` compiles to and gives what `output`, `tok` or
/// `sentences`, gives. The directory is the bundle's: keep it while the
/// handle runs.
pub async fn tokenizing(script: &str, output: &str) -> (tempfile::TempDir, PipelineHandle) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("assets")).unwrap();
    crate::tokenizer(&dir.path().join("assets/tok.pmhfst"), script);
    let tok = json!({
        "module": "hfst",
        "command": "tokenize",
        "args": { "model_path": { "type": "path", "value": "tok.pmhfst" } },
        "input": { "ref": "#/entry" },
        "returns": "string"
    });
    let sentences = json!({
        "module": "cg3",
        "command": "sentences",
        "input": { "ref": "tok" },
        "returns": "[string]"
    });
    let pipeline = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": output },
        "commands": { "tok": tok, "sentences": sentences }
    });
    std::fs::write(dir.path().join("pipeline.json"), pipeline.to_string()).unwrap();
    let bundle = Bundle::from_path(dir.path()).await.expect("it loads");
    let handle = bundle.create(json!({})).await.unwrap();
    (dir, handle)
}
