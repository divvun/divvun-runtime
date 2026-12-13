#![cfg(all(feature = "fs", feature = "mod-cg3", feature = "mod-jq"))]

use std::{collections::HashMap, path::Path, sync::Arc};

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::{
    ast::{Arg, PipelineHandle},
    bundle::Bundle,
    modules::{Error, PipelineValue, get_modules, runtime::Forward},
};
use futures_util::{Stream, StreamExt};
use serde_json::json;

/// Writes a bundle archive at `path` holding `files`, stored as
/// `divvun-runtime bundle` stores them.
async fn drb(path: &Path, files: &[(&str, Vec<u8>)]) {
    let mut writer = BoxFileWriter::create_with_alignment(path, 16)
        .await
        .unwrap();
    for (name, bytes) in files {
        writer
            .insert(
                &CompressionConfig::new(Compression::Stored),
                BoxPath::new(name).unwrap(),
                &mut std::io::Cursor::new(bytes.clone()),
                Default::default(),
            )
            .await
            .unwrap();
    }
    writer.finish().await.unwrap();
}

/// A bundle archive whose pipeline sets the stream variable its
/// configuration gives `set` and then gives the stream twice, `#0` and `#1`
/// after it.
async fn inner_drb(path: &Path) {
    let pipeline = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "twice" },
        "commands": {
            "set": {
                "module": "cg3",
                "command": "streamcmd",
                "args": { "key": { "type": "string", "value": "SETVAR" } },
                "input": { "ref": "#/entry" },
                "returns": "string"
            },
            "twice": {
                "module": "debug",
                "command": "trickle",
                "args": {
                    "count": { "type": "int", "value": 2 },
                    "delay_ms": { "type": "int", "value": 0 }
                },
                "input": { "ref": "set" },
                "returns": "string"
            }
        }
    });
    drb(
        path,
        &[("pipeline.json", serde_json::to_vec(&pipeline).unwrap())],
    )
    .await;
}

/// The `pipeline.json` of a bundle whose pipeline is `runtime.forward` to
/// `pipeline_path`.
fn outer_pipeline(pipeline_path: &str, dev: bool) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "fwd" },
        "commands": {
            "fwd": {
                "module": "runtime",
                "command": "forward",
                "args": {
                    "pipeline_path": { "type": "path", "value": pipeline_path }
                },
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        },
        "dev": dev
    }))
    .unwrap()
}

/// Starts `bundle`'s pipeline, configuring `fwd` to set `lang`.
async fn start(bundle: &Bundle) -> PipelineHandle {
    let config = json!({ "fwd": { "set": "lang" } });
    bundle.create(config).await.expect("a pipeline")
}

/// A value an input gave, which must be a string, or the error it ended
/// with, as `error: <message>`.
fn shown(value: Result<PipelineValue, Error>) -> String {
    match value {
        Ok(PipelineValue::String(s)) => s,
        Ok(other) => panic!("the inner pipeline gives strings, not {other}"),
        Err(e) => format!("error: {e}"),
    }
}

async fn strings(stream: impl Stream<Item = Result<PipelineValue, Error>>) -> Vec<String> {
    stream.map(shown).collect().await
}

fn forward_args(pipeline_path: &str) -> HashMap<String, Arg> {
    let args = json!({ "pipeline_path": { "type": "path", "value": pipeline_path } });
    serde_json::from_value(args).unwrap()
}

// [spec:drt:req:runtime.forward+1/test]
// [spec:drt:req:runtime.forward.run/test]
#[tokio::test(flavor = "multi_thread")]
async fn forward_runs_a_bundle_in_the_assets() -> Result<(), String> {
    /// For a bundle read from a directory, a dev bundle, an archive and an
    /// archive in memory, each with the other bundle among its assets: what
    /// an input gives through its pipeline, then through a
    /// `runtime.forward` built on its context.
    async fn step() -> Vec<Vec<String>> {
        let dir = tempfile::tempdir().unwrap();

        let directory = dir.path().join("directory");
        std::fs::create_dir_all(directory.join("assets")).unwrap();
        inner_drb(&directory.join("assets/inner.drb")).await;
        std::fs::write(
            directory.join("pipeline.json"),
            outer_pipeline("inner.drb", false),
        )
        .unwrap();
        let from_directory = Bundle::from_path(&directory).await.expect("it loads");

        let dev = dir.path().join("dev");
        std::fs::create_dir_all(&dev).unwrap();
        inner_drb(&dev.join("inner.drb")).await;
        std::fs::write(
            dev.join("pipeline.json"),
            outer_pipeline("@inner.drb", true),
        )
        .unwrap();
        let from_dev = Bundle::from_path(&dev).await.expect("it loads");

        let inner = dir.path().join("inner.drb");
        inner_drb(&inner).await;
        let archive = dir.path().join("outer.drb");
        drb(
            &archive,
            &[
                ("pipeline.json", outer_pipeline("inner.drb", false)),
                ("inner.drb", std::fs::read(&inner).unwrap()),
            ],
        )
        .await;
        let from_archive = Bundle::from_bundle(&archive).await.expect("it loads");
        let from_memory = Bundle::from_bytes(std::fs::read(&archive).unwrap())
            .await
            .expect("it loads");

        let mut seen = Vec::new();
        for (bundle, path, input) in [
            (from_directory, "inner.drb", "viessu"),
            (from_dev, "@inner.drb", "Dat"),
            (from_archive, "inner.drb", "ja"),
            (from_memory, "inner.drb", "ii"),
        ] {
            let handle = start(&bundle).await;
            seen.push(strings(handle.forward(PipelineValue::String(input.into())).await).await);

            let forward = Forward::new(Arc::clone(bundle.context()), forward_args(path))
                .await
                .expect("it builds");
            let config = Arc::new(json!({ "set": "lang" }));
            let given = forward.forward(PipelineValue::String(input.into()), config);
            seen.push(match given.await {
                Ok(values) => values.0.into_iter().map(|v| shown(Ok(v))).collect(),
                Err(e) => vec![shown(Err(e))],
            });
        }
        seen
    }
    each_runs_the_other_bundle(step().await)
}

// [spec:drt:req:runtime.forward.run/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_inner_error_fails_the_input() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("assets")).unwrap();
        let json_only = json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "jq" },
            "commands": {
                "jq": {
                    "module": "jq",
                    "command": "jq",
                    "args": { "filter": { "type": "string", "value": "." } },
                    "input": { "ref": "#/entry" },
                    "returns": "json"
                }
            }
        });
        drb(
            &dir.path().join("assets/json.drb"),
            &[("pipeline.json", serde_json::to_vec(&json_only).unwrap())],
        )
        .await;
        std::fs::write(
            dir.path().join("pipeline.json"),
            outer_pipeline("json.drb", false),
        )
        .unwrap();
        let bundle = Bundle::from_path(dir.path()).await.expect("it loads");
        let handle = start(&bundle).await;
        strings(handle.forward(PipelineValue::String("viessu".into())).await).await
    }
    fails_the_input(step().await)
}

fn each_runs_the_other_bundle(seen: Vec<Vec<String>>) -> Result<(), String> {
    let inputs = ["viessu", "Dat", "ja", "ii"];
    let want = (inputs.iter())
        .flat_map(|input| [input, input])
        .map(|input| {
            (0..2)
                .map(|i| format!("<STREAMCMD:SETVAR:lang>\n{input}#{i}"))
                .collect::<Vec<_>>()
        });
    if seen.len() != 2 * inputs.len() {
        return Err(format!("{seen:?}"));
    }
    for (seen, want) in seen.iter().zip(want) {
        if *seen != want {
            return Err(format!("{seen:?} is not {want:?}"));
        }
    }
    Ok(())
}

fn fails_the_input(values: Vec<String>) -> Result<(), String> {
    if values == ["error: Could not convert input to json"] {
        Ok(())
    } else {
        Err(format!("{values:?}"))
    }
}

// [spec:drt:req:runtime.forward.output/test]
#[tokio::test(flavor = "multi_thread")]
async fn forward_declares_what_the_other_pipeline_gives() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let forward = get_modules()
            .iter()
            .filter(|module| module.name == "runtime")
            .flat_map(|module| module.commands)
            .find(|command| command.name == "forward")
            .expect("runtime.forward is registered");
        let dir = tempfile::tempdir().unwrap();
        divvun_runtime::ts::generate(dir.path()).unwrap();
        let ts = std::fs::read_to_string(dir.path().join("runtime.ts")).unwrap();

        let bundle_dir = dir.path().join("bundle");
        std::fs::create_dir_all(bundle_dir.join("assets")).unwrap();
        let json_inner = json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "j" },
            "commands": {
                "j": {
                    "module": "cg3",
                    "command": "to_json",
                    "args": {},
                    "input": { "ref": "#/entry" },
                    "returns": "json"
                }
            }
        });
        drb(
            &bundle_dir.join("assets/to_json.drb"),
            &[("pipeline.json", serde_json::to_vec(&json_inner).unwrap())],
        )
        .await;
        std::fs::write(
            bundle_dir.join("pipeline.json"),
            outer_pipeline("to_json.drb", false),
        )
        .unwrap();
        let bundle = Bundle::from_path(&bundle_dir).await.expect("it loads");
        let cmd = Forward::new(Arc::clone(bundle.context()), forward_args("to_json.drb"))
            .await
            .expect("it builds");
        let cg = "\"<Hi>\"\n\t\"hi\" N\n";
        let values = cmd
            .forward(PipelineValue::String(cg.into()), Arc::new(json!({})))
            .await
            .expect("it forwards non-string output");
        let forwarded = match values.0.into_iter().next().expect("a value") {
            PipelineValue::Json(v) => format!("json:{}", v.is_array()),
            other => format!("{other}"),
        };
        vec![forward.returns.as_dr_type().into_owned(), ts, forwarded]
    }
    declares_any_return(step().await)
}

fn declares_any_return(seen: Vec<String>) -> Result<(), String> {
    let [returns, ts, forwarded] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if returns != "any" {
        return Err(format!("runtime.forward returns {returns:?}"));
    }
    if !ts.contains("        returns: \"any\",\n") {
        return Err(ts.clone());
    }
    if forwarded != "json:true" {
        return Err(format!("forwarded value was {forwarded:?}"));
    }
    Ok(())
}
