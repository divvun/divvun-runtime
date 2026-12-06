//! Helpers the integration tests share: a test binary takes them with
//! `mod common;`, and uses what it needs.

#![allow(dead_code)]

use std::path::Path;

use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use hfst::hfst_data_types::ImplementationType;
use hfst::hfst_output_stream::HfstOutputStream;
use hfst::tools::pmatch2fst::{Pmatch2FstOptions, compile_ruleset, write_ruleset};
use serde_json::json;

/// Writes at `path` the pmatch tokenizer the pmatch2fst script `script`
/// compiles to.
pub fn tokenizer(path: &Path, script: &str) {
    let mut compiler = Pmatch2FstOptions::default().compiler();
    let mut definitions = compile_ruleset(&mut compiler, script).expect("the script compiles");
    let mut out = HfstOutputStream::new_filename(
        path.to_str().unwrap(),
        ImplementationType::HFST_OLW_TYPE,
        true,
    )
    .unwrap();
    write_ruleset(&mut definitions, &mut out, false, &mut std::io::sink()).unwrap();
    out.close();
}

/// Runs each of `inputs` through a directory bundle whose pipeline tokenizes
/// it with the tokenizer `script` compiles to, and gives the strings of
/// `output`, `tok` or `sentences`.
pub async fn tokenize(script: &str, output: &str, inputs: &[&str]) -> Vec<Vec<String>> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("assets")).unwrap();
    tokenizer(&dir.path().join("assets/tok.pmhfst"), script);
    let pipeline = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": output },
        "commands": {
            "tok": {
                "module": "hfst",
                "command": "tokenize",
                "args": { "model_path": { "type": "path", "value": "tok.pmhfst" } },
                "input": { "ref": "#/entry" },
                "returns": "string"
            },
            "sentences": {
                "module": "cg3",
                "command": "sentences",
                "input": { "ref": "tok" },
                "returns": "[string]"
            }
        }
    });
    std::fs::write(dir.path().join("pipeline.json"), pipeline.to_string()).unwrap();
    let bundle = Bundle::from_path(dir.path()).await.expect("it loads");
    let pipe = bundle.create(json!({})).await.unwrap();
    let mut outputs = Vec::new();
    for input in inputs {
        let values = pipe
            .forward(PipelineValue::String(input.to_string()))
            .await
            .map(|value| match value.expect("the input runs") {
                PipelineValue::String(s) => s,
                other => panic!("not a string: {other:?}"),
            })
            .collect()
            .await;
        outputs.push(values);
    }
    outputs
}
