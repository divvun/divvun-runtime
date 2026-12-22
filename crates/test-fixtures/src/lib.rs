//! Helpers divvun-runtime's integration tests share: a test binary takes
//! them with `use divvun_runtime_test_fixtures as common;`, and uses what it
//! needs.

use std::path::Path;

use divvun_fst::transducer::{Transducer as _, dhfst, hfst::HfstTransducer};
use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use hfst::hfst_data_types::ImplementationType;
use hfst::hfst_output_stream::HfstOutputStream;
use hfst::tools::pmatch2fst::{Pmatch2FstOptions, compile_ruleset, write_ruleset};
use serde_json::json;

pub mod integration_b;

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
#[cfg(feature = "fs")]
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

/// Writes at `path` the weighted optimized-lookup transducer the AT&T text
/// `att` describes, `@0@` being epsilon.
pub fn hfstol(path: &Path, att: &str) {
    use hfst::hfst_transducer::HfstTransducer;
    use hfst::transducer::Transducer;

    let transducer =
        HfstTransducer::<Transducer>::read_in_att_format_file(&mut att.as_bytes(), "@0@", false)
            .unwrap();
    let mut out = HfstOutputStream::new_filename(
        path.to_str().unwrap(),
        ImplementationType::HFST_OLW_TYPE,
        true,
    )
    .unwrap();
    out.write(&transducer).unwrap();
    out.close();
}

/// The transducer the AT&T text `att` describes, as divvun-fst reads it, with
/// its symbols' names as its file spells them.
fn read_att(att: &str) -> (HfstTransducer, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.hfstol");
    hfstol(&path, att);
    let transducer = HfstTransducer::from_bytes(&std::fs::read(&path).unwrap(), &path).unwrap();
    let mut names: Vec<String> = (transducer.alphabet().key_table().iter())
        .map(|name| name.to_string())
        .collect();
    names[0] = "@_EPSILON_SYMBOL_@".into();
    (transducer, names)
}

/// The DHFST error model the AT&T text `att` describes, `@0@` being epsilon.
pub fn dhfst_error_model(att: &str) -> Vec<u8> {
    use dhfst::writer::{SourceModel, WriteOptions, write};

    let (transducer, names) = read_att(att);
    let model = SourceModel::from_transducer(&transducer, names).unwrap();
    write(&model, &WriteOptions::default()).unwrap().bytes
}

/// The DHFST acceptor the AT&T text `att` describes, `@0@` being epsilon.
pub fn dhfst_acceptor(att: &str) -> Vec<u8> {
    use dhfst::acceptor_writer::{AcceptorOptions, write_acceptor};

    let (transducer, names) = read_att(att);
    let written = write_acceptor(&transducer, &names, &AcceptorOptions::default());
    written.unwrap().bytes
}

/// A path of a transducer: its input symbols, and each output it gives
/// them with its weight, its symbols separated by spaces.
pub type AttPath = (Vec<String>, Vec<(&'static str, f32)>);

/// AT&T text for a transducer that takes each path's input, a symbol at a
/// time, to each of its outputs with its weight.
pub fn att(paths: &[AttPath]) -> String {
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
    lines.join("\n") + "\n"
}

/// Loads, from a bundle directory, a pipeline of the one command
/// `module.command` with `args`, whose entry takes `value_type`. `assets`
/// writes the bundle's assets into the directory it is given.
#[cfg(feature = "fs")]
pub async fn load_with_assets(
    value_type: &str,
    command: &str,
    args: serde_json::Value,
    assets: impl FnOnce(&Path),
) -> (
    tempfile::TempDir,
    Result<Bundle, divvun_runtime::bundle::Error>,
) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    assets(&dir.path().join("assets"));
    let (module, command) = command.split_once('.').unwrap();
    let definition = divvun_runtime::ast::PipelineBundle::from_json(json!({
        "entry": { "value_type": value_type },
        "output": { "ref": "c" },
        "commands": {
            "c": {
                "module": module,
                "command": command,
                "args": args,
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    }))
    .unwrap();
    let bundle = Bundle::from_definition(definition, dir.path(), None).await;
    (dir, bundle)
}

/// The values `input` gives through `bundle`, or the error it fails with.
pub async fn run(
    bundle: &Bundle,
    input: PipelineValue,
) -> Result<Vec<PipelineValue>, divvun_runtime::modules::Error> {
    let handle = bundle.create(json!({})).await.unwrap();
    let mut stream = handle.forward(input).await;
    let mut values = Vec::new();
    while let Some(value) = stream.next().await {
        values.push(value?);
    }
    Ok(values)
}

/// The values `input` gives through `handle`, each of which must be one.
pub async fn run_handle(
    handle: &divvun_runtime::ast::PipelineHandle,
    input: PipelineValue,
) -> Vec<PipelineValue> {
    let stream = handle.forward(input).await;
    stream
        .map(|value| value.expect("the input runs"))
        .collect()
        .await
}

/// The help of the error a bundle failed to load with.
pub fn load_error(result: Result<Bundle, divvun_runtime::bundle::Error>) -> (String, String) {
    use miette::Diagnostic;
    let error = result.err().expect("loading fails");
    let help = error.help().map(|h| h.to_string()).unwrap_or_default();
    (error.to_string(), help)
}

/// The `pipeline.json` of a bundle whose one pipeline is the one command
/// `module.command` with `args`, run on a string.
pub fn pipeline_json(command: &str, args: serde_json::Value) -> Vec<u8> {
    let (module, command) = command.split_once('.').unwrap();
    let pipeline = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "c" },
        "commands": {
            "c": {
                "module": module,
                "command": command,
                "args": args,
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    });
    serde_json::to_vec(&pipeline).unwrap()
}

/// The bytes of a `.drb` holding `files`, stored as `divvun-runtime bundle`
/// stores them.
pub async fn drb(files: &[(&str, &[u8])]) -> Vec<u8> {
    use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bundle.drb");
    let mut writer = BoxFileWriter::create_with_alignment(&path, 16)
        .await
        .unwrap();
    for (name, bytes) in files {
        writer
            .insert(
                &CompressionConfig::new(Compression::Stored),
                BoxPath::new(name).unwrap(),
                &mut std::io::Cursor::new(bytes.to_vec()),
                Default::default(),
            )
            .await
            .unwrap();
    }
    writer.finish().await.unwrap();
    std::fs::read(&path).unwrap()
}
