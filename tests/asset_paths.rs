#![cfg(all(feature = "fs", feature = "mod-cg3"))]

//! Asset paths name the bundle's assets and nothing else, in a directory, an
//! archive file and memory alike.

use std::path::Path;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use serde_json::{Value, json};

/// A grammar that selects the noun.
const GRAMMAR: &str = "DELIMITERS = \"<.>\" ;\nLIST N = N ;\nSELECT N ;\n";

/// A pipeline of `cg3.vislcg3` alone, whose `model_path` argument is of type
/// `type` and gives `value`.
fn pipeline(r#type: &str, value: Value, dev: bool) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "cg" },
        "commands": {
            "cg": {
                "module": "cg3",
                "command": "vislcg3",
                "args": { "model_path": { "type": r#type, "value": value } },
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        },
        "dev": dev
    }))
    .unwrap()
}

/// Writes at `path` the archive `divvun-runtime bundle` makes of a bundle
/// whose `pipeline.json` is `pipeline`, holding the grammar at `a/b.cg3`.
async fn archive(path: &Path, pipeline: &[u8]) {
    let mut writer = BoxFileWriter::create_with_alignment(path, 16)
        .await
        .unwrap();
    for (name, bytes) in [("pipeline.json", pipeline), ("a/b.cg3", GRAMMAR.as_bytes())] {
        let box_path = BoxPath::new(name).unwrap();
        if let Some(parent) = box_path.parent() {
            writer
                .mkdir_all(parent.into_owned(), Default::default())
                .unwrap();
        }
        writer
            .insert(
                &CompressionConfig::new(Compression::Stored),
                box_path,
                &mut std::io::Cursor::new(bytes),
                Default::default(),
            )
            .await
            .unwrap();
    }
    writer.finish().await.unwrap();
}

/// The bundle whose `pipeline.json` is `pipeline`, holding the grammar at
/// `a/b.cg3`, as a directory, an archive file and an archive in memory, each
/// with its kind. Beside the directory, in `root`, lies `secret.cg3`, a
/// grammar a path that left the assets could load.
async fn bundles(root: &Path, pipeline: &[u8]) -> Vec<(Result<Bundle, String>, &'static str)> {
    let dir = root.join("bundle");
    std::fs::create_dir_all(dir.join("assets/a")).unwrap();
    std::fs::write(dir.join("assets/a/b.cg3"), GRAMMAR).unwrap();
    std::fs::write(dir.join("pipeline.json"), pipeline).unwrap();
    std::fs::write(root.join("secret.cg3"), GRAMMAR).unwrap();
    let drb = root.join("bundle.drb");
    archive(&drb, pipeline).await;
    let message = |e: divvun_runtime::bundle::Error| {
        let at = miette::Diagnostic::help(&e).map(|h| h.to_string());
        format!("{e} [{}]", at.unwrap_or_default())
    };
    vec![
        (Bundle::from_path(&dir).await.map_err(message), "directory"),
        (Bundle::from_bundle(&drb).await.map_err(message), "file"),
        (
            Bundle::from_bytes(std::fs::read(&drb).unwrap())
                .await
                .map_err(message),
            "memory",
        ),
    ]
}

/// What `bundle`'s pipeline gives for a cohort with a noun and a verb reading.
async fn disambiguate(bundle: &Bundle) -> String {
    let handle = bundle.create(json!({})).await.unwrap();
    let stream = "\"<viessu>\"\n\t\"viessu\" N Sg\n\t\"viessut\" V Ind\n";
    let mut values = handle.forward(PipelineValue::String(stream.into())).await;
    match values.next().await {
        Some(Ok(PipelineValue::String(s))) => s,
        other => panic!("vislcg3 gives a string, not {other:?}"),
    }
}

// [spec:drt:req:bundle.assets.confined+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn nested_asset_paths_still_load() {
    for path in ["a/b.cg3", "./a//b.cg3", "a/../a/b.cg3"] {
        let root = tempfile::tempdir().unwrap();
        for (bundle, kind) in bundles(root.path(), &pipeline("path", json!(path), false)).await {
            let bundle = bundle.unwrap_or_else(|e| panic!("{path} in the {kind} bundle: {e}"));
            assert_eq!(
                disambiguate(&bundle).await,
                "\"<viessu>\"\n\t\"viessu\" N Sg\n",
                "{path} in the {kind} bundle"
            );
        }
    }
}

// [spec:drt:req:bundle.assets.confined+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn arguments_leaving_the_assets_are_refused() {
    let refused = [
        ("../../secret.cg3", "outside the bundle's assets"),
        ("a/../../../secret.cg3", "outside the bundle's assets"),
        (
            "{root}/secret.cg3",
            "an absolute path, outside the bundle's assets",
        ),
        (
            "C:/secret.cg3",
            "a Windows drive, outside the bundle's assets",
        ),
        (
            "~/secret.cg3",
            "a home directory, outside the bundle's assets",
        ),
        ("a\\b.cg3", "a backslash, which no asset path has"),
        (
            "@../secret.cg3",
            "@ prefix paths are only allowed in dev pipelines",
        ),
    ];
    for (path, why) in refused {
        let root = tempfile::tempdir().unwrap();
        let path = path.replace("{root}", &root.path().display().to_string());
        let pipeline = pipeline("path", json!(path), false);
        for (bundle, kind) in bundles(root.path(), &pipeline).await {
            let error = bundle
                .err()
                .unwrap_or_else(|| panic!("{path} in the {kind} bundle loads"));
            assert_eq!(
                error,
                format!(
                    "argument `model_path` cannot name `{path}` ({why}) \
                     [at pipeline.json:/commands/cg/args/model_path]"
                ),
                "{path} in the {kind} bundle"
            );
        }
    }
}

// [spec:drt:req:bundle.assets.confined+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_list_or_map_path_is_located() {
    let located = [
        ("[path]", json!(["a/b.cg3", "../x"]), "/1"),
        (
            "{path}",
            json!({ "ok": "a/b.cg3", "x/~y": "../x" }),
            "/x~1~0y",
        ),
    ];
    for (r#type, value, within) in located {
        let root = tempfile::tempdir().unwrap();
        for (bundle, kind) in bundles(root.path(), &pipeline(r#type, value, false)).await {
            let error = bundle
                .err()
                .unwrap_or_else(|| panic!("the {kind} bundle loads"));
            assert!(
                error.ends_with(&format!(
                    "[at pipeline.json:/commands/cg/args/model_path{within}]"
                )),
                "{type} in the {kind} bundle: {error}"
            );
        }
    }
}

// [spec:drt:req:bundle.assets.confined+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn context_methods_refuse_paths_leaving_the_assets() {
    let root = tempfile::tempdir().unwrap();
    let pipeline = pipeline("path", json!("a/b.cg3"), false);
    let secret = root.path().join("secret.cg3").display().to_string();
    for (bundle, kind) in bundles(root.path(), &pipeline).await {
        let bundle = bundle.unwrap();
        let context = bundle.context();
        for path in ["../../secret.cg3", "a/../../../secret.cg3", &secret, "~/x"] {
            let refused = format!("cannot read asset `{path}` (");
            let errors = [
                context.load_file(path).await.map(|_| ()),
                context.load_file_optional(path).await.map(|_| ()),
                context.memory_map_file(path).await.map(|_| ()),
            ];
            for error in errors {
                let error = error.expect_err(&format!("{path} in the {kind} bundle reads"));
                assert!(
                    error.to_string().starts_with(&refused),
                    "{path} in the {kind} bundle: {error}"
                );
            }
        }
        for pattern in ["../*.cg3", "a/../../*.cg3", "/*", "~/*"] {
            let error = context
                .load_files_glob(pattern)
                .await
                .expect_err(&format!("{pattern} in the {kind} bundle matches"));
            assert!(
                error
                    .to_string()
                    .starts_with(&format!("cannot match assets against `{pattern}` (")),
                "{pattern} in the {kind} bundle: {error}"
            );
        }

        let found = context.load_files_glob("a/./*.cg3").await.unwrap();
        let paths: Vec<_> = found
            .iter()
            .map(|(path, _)| path.to_str().unwrap())
            .collect();
        assert_eq!(paths, ["a/b.cg3"], "the {kind} bundle");
        assert_eq!(
            context.load_file("x/../a/b.cg3").await.unwrap(),
            GRAMMAR.as_bytes(),
            "the {kind} bundle"
        );
    }
}

// [spec:drt:req:bundle.assets.confined+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_dev_pipeline_still_reads_at_paths() {
    let root = tempfile::tempdir().unwrap();
    let pipeline = pipeline("path", json!("@../secret.cg3"), true);
    let mut loaded = bundles(root.path(), &pipeline).await.into_iter();
    let (directory, _) = loaded.next().unwrap();
    assert_eq!(
        disambiguate(&directory.unwrap()).await,
        "\"<viessu>\"\n\t\"viessu\" N Sg\n"
    );
}
