//! One bundle in each of the forms it lies in: an archive file, a directory
//! and an archive in memory, loaded whole or read for its metadata alone.

#![cfg(all(feature = "fs", feature = "mod-cg3"))]

use std::path::{Path, PathBuf};

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::{
    bundle::{Bundle, Error},
    modules::{MemoryBundle, PipelineValue},
};
use futures_util::StreamExt;
use serde_json::json;

const GRAMMAR: &str = "DELIMITERS = \"<.>\" ;\nLIST N = N ;\nSELECT N ;\n";
const INPUT: &str = "\"<viessu>\"\n\t\"viessu\" N\n\t\"viessu\" V\n";

/// A pipeline of one command, `c`, which runs `command` on the entry.
fn pipeline(command: &str, args: serde_json::Value) -> serde_json::Value {
    let (module, command) = command.split_once('.').unwrap();
    let step = json!({
        "module": module,
        "command": command,
        "args": args,
        "input": { "ref": "#/entry" },
        "returns": "string"
    });
    json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "c" },
        "commands": { "c": step }
    })
}

fn vislcg3(grammar: &str) -> serde_json::Value {
    let model = json!({ "type": "path", "value": grammar });
    pipeline("cg3.vislcg3", json!({ "model_path": model }))
}

/// A bundle whose default pipeline `disambiguate` reads `grammar.cg3`, and
/// whose pipeline `reverse` reads nothing.
fn pipeline_json() -> Vec<u8> {
    let mut local = vislcg3("@local.cg3");
    local["dev"] = json!(true);
    let pipelines = json!({
        "disambiguate": vislcg3("grammar.cg3"),
        "reverse": pipeline("example.reverse", json!({})),
        "missing": vislcg3("missing.cg3"),
        "local": local
    });
    let bundle = json!({ "version": 1, "default": "disambiguate", "pipelines": pipelines });
    serde_json::to_vec(&bundle).unwrap()
}

/// The bundle unpacked into `dir`: `pipeline.json`, `assets/grammar.cg3`,
/// and `local.cg3` beside them for the development pipeline.
fn unpacked(dir: &Path) {
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("pipeline.json"), pipeline_json()).unwrap();
    std::fs::write(dir.join("assets/grammar.cg3"), GRAMMAR).unwrap();
    std::fs::write(dir.join("local.cg3"), GRAMMAR).unwrap();
}

/// The bundle as a `.drb` at `dir/bundle.drb`.
async fn archived(dir: &Path) -> PathBuf {
    let path = dir.join("bundle.drb");
    let mut writer = BoxFileWriter::create_with_alignment(&path, 16)
        .await
        .unwrap();
    let pipeline = pipeline_json();
    for (name, bytes) in [
        ("pipeline.json", &pipeline[..]),
        ("grammar.cg3", GRAMMAR.as_bytes()),
    ] {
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
    path
}

async fn run(bundle: &Bundle, input: &str) -> String {
    let handle = bundle.create(json!({})).await.expect("a pipeline");
    let mut stream = handle.forward(PipelineValue::String(input.into())).await;
    let mut out = String::new();
    while let Some(value) = stream.next().await {
        match value.expect("the input runs") {
            PipelineValue::String(s) => out.push_str(&s),
            other => panic!("a string, not {other}"),
        }
    }
    out
}

fn message<T>(result: Result<T, Error>) -> String {
    match result {
        Ok(_) => panic!("the bundle loaded"),
        Err(e) => e.to_string(),
    }
}

// [spec:drt:def:bundle/test]
#[tokio::test]
async fn each_form_of_one_bundle_runs_alike() {
    let dir = tempfile::tempdir().unwrap();
    unpacked(dir.path());
    let drb = archived(dir.path()).await;

    let bundles = [
        Bundle::from_bundle(&drb).await.expect("an archive file"),
        Bundle::from_path(dir.path()).await.expect("a directory"),
        Bundle::from_bytes(std::fs::read(&drb).unwrap())
            .await
            .expect("an archive in memory"),
    ];
    for bundle in &bundles {
        assert_eq!(bundle.definition().commands.len(), 1);
        assert!(bundle.definition().commands.contains_key("c"));
        let out = run(bundle, INPUT).await;
        assert!(out.contains("\"viessu\" N") && !out.contains(" V"), "{out}");
    }
}

// [spec:drt:req:bundle.archive/test]
#[tokio::test]
async fn an_archive_loads_its_default_or_named_pipeline() {
    let dir = tempfile::tempdir().unwrap();
    let drb = archived(dir.path()).await;

    let default = Bundle::from_bundle(&drb).await.unwrap();
    assert!(default.definition().commands.contains_key("c"));
    let named = Bundle::from_bundle_named(&drb, "reverse").await.unwrap();
    assert_eq!(run(&named, "abc").await, "cba");

    let missing = message(Bundle::from_bundle_named(&drb, "nowhere").await);
    assert_eq!(missing, "Pipeline 'nowhere' not found");

    let not_archive = dir.path().join("not.drb");
    std::fs::write(&not_archive, "not a box archive").unwrap();
    let error = Bundle::from_bundle(&not_archive).await.err().unwrap();
    assert!(matches!(error, Error::Bundle(_)), "{error:?}");
}

// [spec:drt:req:bundle.directory/test]
#[tokio::test]
async fn a_directory_or_a_file_in_it_loads() {
    let dir = tempfile::tempdir().unwrap();
    unpacked(dir.path());

    for path in [
        dir.path().to_path_buf(),
        dir.path().join("pipeline.json"),
        dir.path().join("pipeline.ts"),
    ] {
        let bundle = Bundle::from_path(&path).await.expect("the bundle loads");
        assert!(run(&bundle, INPUT).await.contains("\"viessu\" N"));
        let named = Bundle::from_path_named(&path, "reverse").await.unwrap();
        assert_eq!(run(&named, "abc").await, "cba");
    }

    // `@local.cg3` lies beside pipeline.json, not among the assets.
    let local = Bundle::from_path_named(dir.path().join("pipeline.json"), "local")
        .await
        .expect("the @ path is read from the bundle's directory");
    assert!(run(&local, INPUT).await.contains("\"viessu\" N"));
}

// [spec:drt:req:bundle.metadata/test]
#[tokio::test]
async fn metadata_reads_pipelines_without_loading_models() {
    let dir = tempfile::tempdir().unwrap();
    unpacked(dir.path());
    let drb = archived(dir.path()).await;
    let bytes = std::fs::read(&drb).unwrap();

    // Loading `missing` fails on its grammar; reading metadata never loads it.
    assert!(Bundle::from_bundle_named(&drb, "missing").await.is_err());
    let all = ["disambiguate", "reverse", "missing", "local"];
    let metadata = [
        Bundle::metadata_from_bundle(&drb).await.unwrap(),
        Bundle::metadata_from_path(dir.path()).await.unwrap(),
        Bundle::metadata_from_path(dir.path().join("pipeline.json"))
            .await
            .unwrap(),
        Bundle::metadata_from_bytes(bytes.clone()).await.unwrap(),
        Bundle::metadata_from_memory(MemoryBundle::new(bytes).unwrap().into())
            .await
            .unwrap(),
    ];
    for bundle in metadata {
        assert_eq!(bundle.default, "disambiguate");
        assert_eq!(bundle.list_pipelines(), all);
    }
}

// [spec:drt:def:bundle.context/test]
#[tokio::test]
async fn the_context_says_where_the_bundle_lies() {
    let dir = tempfile::tempdir().unwrap();
    unpacked(dir.path());
    let drb = archived(dir.path()).await;

    let local = Bundle::from_path_named(dir.path(), "local").await.unwrap();
    let context = local.context();
    assert!(context.dev);
    assert_eq!(context.base_path.as_deref(), Some(dir.path()));
    assert_eq!(
        context.load_file("grammar.cg3").await.unwrap(),
        GRAMMAR.as_bytes()
    );
    assert_eq!(
        context.load_file("@local.cg3").await.unwrap(),
        GRAMMAR.as_bytes()
    );

    let directory = Bundle::from_path(dir.path()).await.unwrap();
    assert!(!directory.context().dev);
    assert_eq!(directory.context().base_path.as_deref(), Some(dir.path()));

    for archive in [
        Bundle::from_bundle(&drb).await.unwrap(),
        Bundle::from_bytes(std::fs::read(&drb).unwrap())
            .await
            .unwrap(),
    ] {
        let context = archive.context();
        assert!(!context.dev);
        assert_eq!(context.base_path, None);
        assert_eq!(
            context.load_file("grammar.cg3").await.unwrap(),
            GRAMMAR.as_bytes()
        );
    }
}
