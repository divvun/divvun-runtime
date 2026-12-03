#![cfg(all(feature = "fs", feature = "mod-cg3", feature = "mod-jq"))]

use std::path::Path;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::{
    bundle::Bundle,
    modules::{PipelineValue, get_modules},
};
use futures_util::StreamExt;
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

async fn run(bundle: &Bundle, input: &str) -> Vec<Result<String, String>> {
    let handle = bundle
        .create(json!({ "fwd": { "set": "lang" } }))
        .await
        .expect("a pipeline");
    handle
        .forward(PipelineValue::String(input.into()))
        .await
        .map(|value| match value {
            Ok(PipelineValue::String(s)) => Ok(s),
            Ok(other) => panic!("the inner pipeline gives strings, not {other}"),
            Err(e) => Err(e.to_string()),
        })
        .collect()
        .await
}

fn expected(input: &str) -> Vec<Result<String, String>> {
    (0..2)
        .map(|i| Ok(format!("<STREAMCMD:SETVAR:lang>\n{input}#{i}")))
        .collect()
}

// [spec:drt:req:runtime.forward+1/test]
// [spec:drt:req:runtime.forward.run/test]
#[tokio::test(flavor = "multi_thread")]
async fn forward_runs_a_bundle_in_the_assets() {
    let dir = tempfile::tempdir().unwrap();

    let directory = dir.path().join("directory");
    std::fs::create_dir_all(directory.join("assets")).unwrap();
    inner_drb(&directory.join("assets/inner.drb")).await;
    std::fs::write(
        directory.join("pipeline.json"),
        outer_pipeline("inner.drb", false),
    )
    .unwrap();
    let bundle = Bundle::from_path(&directory).await.expect("it loads");
    assert_eq!(run(&bundle, "viessu").await, expected("viessu"));

    let dev = dir.path().join("dev");
    std::fs::create_dir_all(&dev).unwrap();
    inner_drb(&dev.join("inner.drb")).await;
    std::fs::write(
        dev.join("pipeline.json"),
        outer_pipeline("@inner.drb", true),
    )
    .unwrap();
    let bundle = Bundle::from_path(&dev).await.expect("it loads");
    assert_eq!(run(&bundle, "Dat").await, expected("Dat"));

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
    let bundle = Bundle::from_bundle(&archive).await.expect("it loads");
    assert_eq!(run(&bundle, "ja").await, expected("ja"));
    let bundle = Bundle::from_bytes(std::fs::read(&archive).unwrap())
        .await
        .expect("it loads");
    assert_eq!(run(&bundle, "ii").await, expected("ii"));
}

// [spec:drt:req:runtime.forward.run/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_inner_error_fails_the_input() {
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

    let values = run(&bundle, "viessu").await;
    assert_eq!(
        values,
        [Err::<String, _>(
            "Could not convert input to json".to_string()
        )]
    );
}

// [spec:drt:req:runtime.forward.output/test]
#[test]
fn forward_declares_what_the_other_pipeline_gives() {
    let forward = get_modules()
        .iter()
        .filter(|module| module.name == "runtime")
        .flat_map(|module| module.commands)
        .find(|command| command.name == "forward")
        .expect("runtime.forward is registered");
    assert_eq!(forward.returns.as_dr_type(), "any");

    let dir = tempfile::tempdir().unwrap();
    divvun_runtime::ts::generate(dir.path()).unwrap();
    let ts = std::fs::read_to_string(dir.path().join("runtime.ts")).unwrap();
    assert!(ts.contains("        returns: \"any\",\n"), "{ts}");
}
