#![cfg(feature = "fs")]

use std::path::Path;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::bundle::Bundle;
use serde_json::json;

const ASSETS: &[&str] = &[
    "errors-en.ftl",
    "errors-se.ftl",
    "errors.json",
    "errors-x/y.ftl",
    "models/a.hfst",
    "models/sub/b.hfst",
];

/// A pipeline that upper-cases its input, a development one if `dev`.
fn pipeline(dev: bool) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "upper" },
        "commands": {
            "upper": {
                "module": "example",
                "command": "upper",
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        },
        "dev": dev
    }))
    .unwrap()
}

/// Writes a bundle directory at `dir`, each asset holding its own path.
fn directory(dir: &Path, dev: bool) {
    for asset in ASSETS {
        let path = dir.join("assets").join(asset);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, asset).unwrap();
    }
    std::fs::write(dir.join("pipeline.json"), pipeline(dev)).unwrap();
}

/// Writes at `path` the archive `divvun-runtime bundle` makes of a
/// `directory`.
async fn archive(path: &Path) {
    let mut writer = BoxFileWriter::create_with_alignment(path, 16)
        .await
        .unwrap();
    let mut insert = vec![("pipeline.json".to_string(), pipeline(false))];
    insert.extend(
        ASSETS
            .iter()
            .map(|a| (a.to_string(), a.as_bytes().to_vec())),
    );
    for (name, bytes) in insert {
        let box_path = BoxPath::new(&name).unwrap();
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

/// What `pattern` matches in `bundle`, each path with what it holds.
async fn matches(bundle: &Bundle, pattern: &str) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = bundle
        .context()
        .load_files_glob(pattern)
        .await
        .unwrap()
        .into_iter()
        .map(|(path, bytes)| {
            let path = path.to_str().unwrap().to_string();
            (path, String::from_utf8(bytes).unwrap())
        })
        .collect();
    files.sort();
    files
}

fn found(paths: &[&str]) -> Vec<(String, String)> {
    paths
        .iter()
        .map(|p| (p.to_string(), p.to_string()))
        .collect()
}

const PATTERNS: &[(&str, &[&str])] = &[
    ("errors-*.ftl", &["errors-en.ftl", "errors-se.ftl"]),
    ("errors.json", &["errors.json"]),
    ("*/*.ftl", &["errors-x/y.ftl"]),
    ("models/?.hfst", &["models/a.hfst"]),
    ("./models//*.hfst", &["models/a.hfst"]),
    ("models/**/*.hfst", &["models/a.hfst", "models/sub/b.hfst"]),
    ("**/b.hfst", &["models/sub/b.hfst"]),
    ("models/**", &["models/a.hfst", "models/sub/b.hfst"]),
    ("errors.json/**", &[]),
    ("nowhere/*.ftl", &[]),
    ("nowhere/**/*.ftl", &[]),
    ("errors.json/*", &[]),
];

// [spec:drt:req:bundle.assets.glob-uniform/test]
// [spec:drt:req:bundle.assets.glob+3/test]
#[tokio::test]
async fn archives_and_directories_glob_alike() {
    let dir = tempfile::tempdir().unwrap();
    directory(dir.path(), false);
    archive(&dir.path().join("bundle.drb")).await;
    let bundles = [
        Bundle::from_path(dir.path()).await.unwrap(),
        Bundle::from_bundle(dir.path().join("bundle.drb"))
            .await
            .unwrap(),
        Bundle::from_bytes(std::fs::read(dir.path().join("bundle.drb")).unwrap())
            .await
            .unwrap(),
    ];

    for (pattern, paths) in PATTERNS {
        for (bundle, kind) in bundles.iter().zip(["directory", "file", "memory"]) {
            assert_eq!(
                matches(bundle, pattern).await,
                found(paths),
                "{pattern} in the {kind} bundle"
            );
        }
    }
}

// [spec:drt:req:bundle.assets.glob-uniform/test]
// [spec:drt:req:bundle.assets.glob+3/test]
#[tokio::test]
async fn dev_paths_take_the_same_patterns() {
    let dir = tempfile::tempdir().unwrap();
    directory(dir.path(), true);
    let bundle = Bundle::from_path(dir.path()).await.unwrap();

    for (pattern, paths) in PATTERNS {
        let paths: Vec<String> = paths.iter().map(|p| format!("@assets/{p}")).collect();
        let found: Vec<(String, String)> = paths
            .iter()
            .map(|p| (p.clone(), p["@assets/".len()..].to_string()))
            .collect();
        assert_eq!(
            matches(&bundle, &format!("@assets/{pattern}")).await,
            found,
            "@assets/{pattern}"
        );
    }
    assert_eq!(
        matches(&bundle, "@./assets/models/*.hfst").await,
        [(
            "@assets/models/a.hfst".to_string(),
            "models/a.hfst".to_string()
        )]
    );
}

// [spec:drt:req:bundle.assets.glob-uniform/test]
// [spec:drt:req:bundle.assets.glob+3/test]
#[tokio::test]
async fn only_a_dev_pipeline_globs_at_paths() {
    let dir = tempfile::tempdir().unwrap();
    directory(dir.path(), false);
    archive(&dir.path().join("bundle.drb")).await;
    let bundles = [
        Bundle::from_path(dir.path()).await.unwrap(),
        Bundle::from_bundle(dir.path().join("bundle.drb"))
            .await
            .unwrap(),
    ];

    for bundle in &bundles {
        let error = bundle
            .context()
            .load_files_glob("@assets/*.ftl")
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("@ prefix paths are only allowed in dev pipelines"),
            "{error}"
        );
    }
}

// [spec:drt:req:bundle.assets.glob.links/test]
#[cfg(unix)]
#[tokio::test]
async fn a_linked_directory_matches_under_both_paths() {
    let dir = tempfile::tempdir().unwrap();
    directory(dir.path(), true);
    std::os::unix::fs::symlink("models", dir.path().join("assets/linked")).unwrap();
    std::os::unix::fs::symlink("..", dir.path().join("assets/models/sub/up")).unwrap();
    let bundle = Bundle::from_path(dir.path()).await.unwrap();

    let both = [
        ("linked/a.hfst", "models/a.hfst"),
        ("linked/sub/b.hfst", "models/sub/b.hfst"),
        ("models/a.hfst", "models/a.hfst"),
        ("models/sub/b.hfst", "models/sub/b.hfst"),
    ];
    let expected: Vec<(String, String)> = both
        .iter()
        .map(|(path, holds)| (path.to_string(), holds.to_string()))
        .collect();
    let paths: Vec<String> = bundle
        .context()
        .load_files_glob("**/*.hfst")
        .await
        .unwrap()
        .into_iter()
        .map(|(path, _)| path.to_str().unwrap().to_string())
        .collect();
    assert_eq!(
        paths,
        expected.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>()
    );
    assert_eq!(matches(&bundle, "**/*.hfst").await, expected);

    let dev: Vec<(String, String)> = expected
        .iter()
        .map(|(path, holds)| (format!("@assets/{path}"), holds.clone()))
        .collect();
    assert_eq!(matches(&bundle, "@assets/**/*.hfst").await, dev);
}
