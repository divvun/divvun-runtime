//! Bundles of one speech command, loaded from a directory, for the tests
//! that run the command and build it themselves, and the transducers their
//! assets hold.

use std::path::Path;

use futures_util::StreamExt;
use serde_json::json;

use super::*;
use crate::ast::PipelineBundle;
use crate::bundle::{self, Bundle};
use crate::modules::hfst::att_tests::write_hfstol;

pub(super) fn chars(text: &str) -> Vec<String> {
    text.chars().map(String::from).collect()
}

pub(super) fn path(value: &str) -> serde_json::Value {
    json!({ "type": "path", "value": value })
}

pub(super) fn described(error: impl miette::Diagnostic) -> String {
    let help = error.help().map(|h| h.to_string()).unwrap_or_default();
    format!("{error} {help}")
}

pub(super) fn one_string(values: &[PipelineValue]) -> String {
    match values {
        [PipelineValue::String(s)] => s.clone(),
        other => format!("{other:?}"),
    }
}

/// A path of a transducer: its input symbols, and each output it gives
/// them with its weight, its symbols separated by spaces.
pub(super) type AttPath = (Vec<String>, Vec<(&'static str, f32)>);

/// Writes at `path` a transducer that takes each path's input, a symbol at
/// a time, to each of its outputs with its weight.
pub(super) fn write_paths(path: &Path, paths: &[AttPath]) {
    let mut lines = Vec::new();
    let mut next = 1;
    for (input, outputs) in paths {
        let mut state = 0;
        for symbol in input {
            lines.push(format!("{state}\t{next}\t{symbol}\t@0@\t0"));
            state = next;
            next += 1;
        }
        for (output, weight) in outputs {
            let mut from = state;
            let mut weight = *weight;
            for symbol in output.split(' ') {
                lines.push(format!("{from}\t{next}\t@0@\t{symbol}\t{weight}"));
                weight = 0.0;
                from = next;
                next += 1;
            }
            lines.push(format!("{from}\t0"));
        }
    }
    write_hfstol(path, &(lines.join("\n") + "\n"));
}

/// The `pipeline.json` of a bundle whose one pipeline runs the one command
/// `module.command` with `args` on a string.
pub(super) fn pipeline(command: &str, args: serde_json::Value) -> serde_json::Value {
    let (module, command) = command.split_once('.').unwrap();
    let input = json!({ "ref": "#/entry" });
    let c = json!({ "module": module, "command": command, "args": args, "input": input, "returns": "string" });
    json!({ "entry": { "value_type": "string" }, "output": { "ref": "c" }, "commands": { "c": c } })
}

/// Loads `pipeline(command, args)` from a bundle directory. `assets` writes
/// the bundle's assets into the directory it is given.
pub(super) async fn load_with_assets(
    command: &str,
    args: serde_json::Value,
    assets: impl FnOnce(&Path),
) -> (tempfile::TempDir, Result<Bundle, bundle::Error>) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    assets(&dir.path().join("assets"));
    let definition = PipelineBundle::from_json(pipeline(command, args)).unwrap();
    let bundle = Bundle::from_definition(definition, dir.path(), None).await;
    (dir, bundle)
}

pub(super) async fn run(
    bundle: &Bundle,
    input: PipelineValue,
) -> Result<Vec<PipelineValue>, Error> {
    let handle = bundle.create(json!({})).await.unwrap();
    let mut stream = handle.forward(input).await;
    let mut values = Vec::new();
    while let Some(value) = stream.next().await {
        values.push(value?);
    }
    Ok(values)
}

pub(super) fn load_error(result: Result<Bundle, bundle::Error>) -> (String, String) {
    use miette::Diagnostic;
    let error = result.err().expect("loading fails");
    let help = error.help().map(|h| h.to_string()).unwrap_or_default();
    (error.to_string(), help)
}
