#![cfg(feature = "fs")]

use std::path::{Path, PathBuf};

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

/// What a glob matched, each path with what it holds, in order of path.
fn sorted(found: Vec<(PathBuf, Vec<u8>)>) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = found
        .into_iter()
        .map(|(path, bytes)| {
            let path = path.to_str().unwrap().to_string();
            (path, String::from_utf8(bytes).unwrap())
        })
        .collect();
    files.sort();
    files
}

/// What one pattern matched in one kind of bundle.
struct Globbed {
    pattern: String,
    kind: &'static str,
    found: Vec<(String, String)>,
}

/// The assets each of `paths` names, each holding its own path.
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

/// What each of [`PATTERNS`] matched in each kind of bundle.
fn each_matches_its_assets(globbed: Vec<Globbed>) -> Result<(), String> {
    if globbed.is_empty() {
        return Err("nothing was globbed".into());
    }
    for Globbed {
        pattern,
        kind,
        found: got,
    } in globbed
    {
        let paths = (PATTERNS.iter().find(|(p, _)| *p == pattern))
            .ok_or(format!("{pattern} is not one of the patterns"))?
            .1;
        if got != found(paths) {
            return Err(format!("{pattern} in the {kind} bundle found {got:?}"));
        }
    }
    Ok(())
}

/// What each of [`PATTERNS`] matched, after `@assets/`, in a development
/// pipeline's directory, then what `@./assets/models/*.hfst` matched.
fn each_dev_path_matches(globbed: Vec<Globbed>) -> Result<(), String> {
    if globbed.is_empty() {
        return Err("nothing was globbed".into());
    }
    for Globbed {
        pattern,
        kind,
        found,
    } in globbed
    {
        let holds: Vec<&str> = match pattern.strip_prefix("@assets/") {
            Some(asset) => (PATTERNS.iter().find(|(p, _)| *p == asset))
                .ok_or(format!("{pattern} is not one of the patterns"))?
                .1
                .to_vec(),
            None if pattern == "@./assets/models/*.hfst" => vec!["models/a.hfst"],
            None => return Err(format!("{pattern} is not one of the patterns")),
        };
        let want: Vec<(String, String)> = (holds.into_iter())
            .map(|p| (format!("@assets/{p}"), p.to_string()))
            .collect();
        if found != want {
            return Err(format!("{pattern} in the {kind} bundle found {found:?}"));
        }
    }
    Ok(())
}

/// Each bundle's error globbing `@assets/*.ftl`, `None` if it matched.
fn each_refuses_at_paths(errors: Vec<Option<String>>) -> Result<(), String> {
    let refused = "@ prefix paths are only allowed in dev pipelines";
    if !errors.is_empty()
        && errors
            .iter()
            .all(|e| matches!(e, Some(e) if e.contains(refused)))
    {
        Ok(())
    } else {
        Err(format!("globbing gave {errors:?}"))
    }
}

/// What `**/*.hfst` matched, then the same in order of path, then
/// `@assets/**/*.hfst` in order of path.
fn under_both_paths(globbed: Vec<Globbed>) -> Result<(), String> {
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
    let dev: Vec<(String, String)> = expected
        .iter()
        .map(|(path, holds)| (format!("@assets/{path}"), holds.clone()))
        .collect();
    let want = [
        ("**/*.hfst", expected.clone()),
        ("**/*.hfst", expected),
        ("@assets/**/*.hfst", dev),
    ];
    if globbed.len() != want.len() {
        return Err(format!("{} globs, not {}", globbed.len(), want.len()));
    }
    for (
        Globbed {
            pattern,
            kind,
            found,
        },
        (glob, want),
    ) in globbed.into_iter().zip(want)
    {
        if (pattern.as_str(), &found) != (glob, &want) {
            return Err(format!("{pattern} in the {kind} bundle found {found:?}"));
        }
    }
    Ok(())
}

// [spec:drt:req:bundle.assets.glob-uniform/test]
// [spec:drt:req:bundle.assets.glob+3/test]
#[tokio::test]
async fn archives_and_directories_glob_alike() -> Result<(), String> {
    async fn step() -> Vec<Globbed> {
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

        let mut globbed = Vec::new();
        for (pattern, _) in PATTERNS {
            for (bundle, kind) in bundles.iter().zip(["directory", "file", "memory"]) {
                let found = bundle.context().load_files_glob(pattern).await.unwrap();
                let pattern = pattern.to_string();
                let found = sorted(found);
                globbed.push(Globbed {
                    pattern,
                    kind,
                    found,
                });
            }
        }
        globbed
    }
    each_matches_its_assets(step().await)
}

// [spec:drt:req:bundle.assets.glob-uniform/test]
// [spec:drt:req:bundle.assets.glob+3/test]
#[tokio::test]
async fn dev_paths_take_the_same_patterns() -> Result<(), String> {
    async fn step() -> Vec<Globbed> {
        let dir = tempfile::tempdir().unwrap();
        directory(dir.path(), true);
        let bundle = Bundle::from_path(dir.path()).await.unwrap();

        let patterns = PATTERNS.iter().map(|(p, _)| format!("@assets/{p}"));
        let mut globbed = Vec::new();
        for pattern in patterns.chain(["@./assets/models/*.hfst".to_string()]) {
            let found = bundle.context().load_files_glob(&pattern).await.unwrap();
            let found = sorted(found);
            let kind = "directory";
            globbed.push(Globbed {
                pattern,
                kind,
                found,
            });
        }
        globbed
    }
    each_dev_path_matches(step().await)
}

// [spec:drt:req:bundle.assets.glob-uniform/test]
// [spec:drt:req:bundle.assets.glob+3/test]
#[tokio::test]
async fn only_a_dev_pipeline_globs_at_paths() -> Result<(), String> {
    async fn step() -> Vec<Option<String>> {
        let dir = tempfile::tempdir().unwrap();
        directory(dir.path(), false);
        archive(&dir.path().join("bundle.drb")).await;
        let bundles = [
            Bundle::from_path(dir.path()).await.unwrap(),
            Bundle::from_bundle(dir.path().join("bundle.drb"))
                .await
                .unwrap(),
        ];

        let mut errors = Vec::new();
        for bundle in &bundles {
            let globbed = bundle.context().load_files_glob("@assets/*.ftl").await;
            errors.push(globbed.err().map(|e| e.to_string()));
        }
        errors
    }
    each_refuses_at_paths(step().await)
}

// [spec:drt:req:bundle.assets.glob.links/test]
#[cfg(unix)]
#[tokio::test]
async fn a_linked_directory_matches_under_both_paths() -> Result<(), String> {
    async fn step() -> Vec<Globbed> {
        let dir = tempfile::tempdir().unwrap();
        directory(dir.path(), true);
        std::os::unix::fs::symlink("models", dir.path().join("assets/linked")).unwrap();
        std::os::unix::fs::symlink("..", dir.path().join("assets/models/sub/up")).unwrap();
        let bundle = Bundle::from_path(dir.path()).await.unwrap();
        let context = bundle.context();

        let mut globbed = Vec::new();
        for (pattern, sort) in [
            ("**/*.hfst", false),
            ("**/*.hfst", true),
            ("@assets/**/*.hfst", true),
        ] {
            let found = context.load_files_glob(pattern).await.unwrap();
            let found = match sort {
                true => sorted(found),
                false => (found.into_iter())
                    .map(|(path, bytes)| {
                        let path = path.to_str().unwrap().to_string();
                        (path, String::from_utf8(bytes).unwrap())
                    })
                    .collect(),
            };
            let pattern = pattern.to_string();
            let kind = "directory";
            globbed.push(Globbed {
                pattern,
                kind,
                found,
            });
        }
        globbed
    }
    under_both_paths(step().await)
}
