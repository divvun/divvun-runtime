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

/// What [`GRAMMAR`] makes of a cohort with a noun and a verb reading.
const SELECTED: &str = "\"<viessu>\"\n\t\"viessu\" N Sg\n";

/// What one path gave in one kind of bundle: why the bundle did not load or
/// the path was not read, or what was read.
struct Outcome {
    path: String,
    kind: &'static str,
    gave: Result<String, String>,
}

/// The outcome of each of the [`bundles`] under `root` whose `pipeline.json`
/// is `pipeline`, which gives `path`: what [`disambiguate`] gives, or why
/// the bundle did not load, with `root` given as `{root}`.
async fn loaded(root: &Path, path: &str, pipeline: &[u8]) -> Vec<Outcome> {
    let shown = root.display().to_string();
    let mut outcomes = Vec::new();
    for (bundle, kind) in bundles(root, pipeline).await {
        let gave = match bundle {
            Ok(bundle) => Ok(disambiguate(&bundle).await),
            Err(error) => Err(error.replace(&shown, "{root}")),
        };
        let path = path.to_string();
        outcomes.push(Outcome { path, kind, gave });
    }
    outcomes
}

fn each_selects_the_noun(outcomes: Vec<Outcome>) -> Result<(), String> {
    if outcomes.is_empty() {
        return Err("no bundle was loaded".into());
    }
    for Outcome { path, kind, gave } in outcomes {
        if gave.as_deref() != Ok(SELECTED) {
            return Err(format!("{path} in the {kind} bundle gave {gave:?}"));
        }
    }
    Ok(())
}

/// Each path, with `{root}` for the directory the bundle's lies in, and why
/// an argument giving it is refused.
const REFUSED: &[(&str, &str)] = &[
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

fn each_refused_saying_why(outcomes: Vec<Outcome>) -> Result<(), String> {
    if outcomes.is_empty() {
        return Err("no bundle was loaded".into());
    }
    for Outcome { path, kind, gave } in outcomes {
        let why = (REFUSED.iter().find(|(refused, _)| *refused == path))
            .ok_or(format!("{path} is no path to refuse"))?
            .1;
        let want = format!(
            "argument `model_path` cannot name `{path}` ({why}) \
             [at pipeline.json:/commands/cg/args/model_path]"
        );
        if gave != Err(want) {
            return Err(format!("{path} in the {kind} bundle gave {gave:?}"));
        }
    }
    Ok(())
}

/// Outcomes whose path is the type of the argument that gives a list or a
/// map with a path that leaves the assets.
fn each_refused_at_the_path(outcomes: Vec<Outcome>) -> Result<(), String> {
    if outcomes.is_empty() {
        return Err("no bundle was loaded".into());
    }
    for Outcome { path, kind, gave } in outcomes {
        let within = match path.as_str() {
            "[path]" => "/1",
            "{path}" => "/x~1~0y",
            other => return Err(format!("{other} is no type to refuse")),
        };
        let at = format!("[at pipeline.json:/commands/cg/args/model_path{within}]");
        if !matches!(&gave, Err(error) if error.ends_with(&at)) {
            return Err(format!("{path} in the {kind} bundle gave {gave:?}"));
        }
    }
    Ok(())
}

/// Outcomes of reading paths and globbing patterns, `*` only in a pattern,
/// that leave the assets, then of globbing `a/./*.cg3`, giving the paths
/// matched as `Debug`, and reading `x/../a/b.cg3`. `{root}` is the
/// directory the bundle's lies in.
fn only_assets_are_read(outcomes: Vec<Outcome>) -> Result<(), String> {
    if outcomes.is_empty() {
        return Err("no bundle was loaded".into());
    }
    for Outcome { path, kind, gave } in outcomes {
        let read = match path.as_str() {
            "a/./*.cg3" => gave == Ok(format!("{:?}", ["a/b.cg3"])),
            "x/../a/b.cg3" => gave.as_deref() == Ok(GRAMMAR),
            pattern if pattern.contains('*') => {
                let refused = format!("cannot match assets against `{pattern}` (");
                matches!(&gave, Err(error) if error.starts_with(&refused))
            }
            path => {
                let refused = format!("cannot read asset `{path}` (");
                matches!(&gave, Err(error) if error.starts_with(&refused))
            }
        };
        if !read {
            return Err(format!("{path} in the {kind} bundle gave {gave:?}"));
        }
    }
    Ok(())
}

// [spec:drt:req:bundle.assets.confined+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn nested_asset_paths_still_load() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        for path in ["a/b.cg3", "./a//b.cg3", "a/../a/b.cg3"] {
            let root = tempfile::tempdir().unwrap();
            let pipeline = pipeline("path", json!(path), false);
            outcomes.extend(loaded(root.path(), path, &pipeline).await);
        }
        outcomes
    }
    each_selects_the_noun(step().await)
}

// [spec:drt:req:bundle.assets.confined+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn arguments_leaving_the_assets_are_refused() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        for (path, _) in REFUSED {
            let root = tempfile::tempdir().unwrap();
            let given = path.replace("{root}", &root.path().display().to_string());
            let pipeline = pipeline("path", json!(given), false);
            outcomes.extend(loaded(root.path(), path, &pipeline).await);
        }
        outcomes
    }
    each_refused_saying_why(step().await)
}

// [spec:drt:req:bundle.assets.confined+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_list_or_map_path_is_located() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let located = [
            ("[path]", json!(["a/b.cg3", "../x"])),
            ("{path}", json!({ "ok": "a/b.cg3", "x/~y": "../x" })),
        ];
        let mut outcomes = Vec::new();
        for (r#type, value) in located {
            let root = tempfile::tempdir().unwrap();
            let pipeline = pipeline(r#type, value, false);
            outcomes.extend(loaded(root.path(), r#type, &pipeline).await);
        }
        outcomes
    }
    each_refused_at_the_path(step().await)
}

// [spec:drt:req:bundle.assets.confined+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn context_methods_refuse_paths_leaving_the_assets() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let root = tempfile::tempdir().unwrap();
        let pipeline = pipeline("path", json!("a/b.cg3"), false);
        let shown = root.path().display().to_string();
        let secret = format!("{shown}/secret.cg3");
        let mut outcomes = Vec::new();
        for (bundle, kind) in bundles(root.path(), &pipeline).await {
            let bundle = bundle.unwrap();
            let context = bundle.context();
            let mut gave = |path: &str, read: Result<String, String>| {
                let path = path.replace(&shown, "{root}");
                let gave = read.map_err(|error| error.replace(&shown, "{root}"));
                outcomes.push(Outcome { path, kind, gave });
            };
            for path in ["../../secret.cg3", "a/../../../secret.cg3", &secret, "~/x"] {
                let read = |r: Result<(), divvun_runtime::modules::Error>| {
                    r.map(|()| "read".to_string()).map_err(|e| e.to_string())
                };
                gave(path, read(context.load_file(path).await.map(drop)));
                gave(path, read(context.load_file_optional(path).await.map(drop)));
                gave(path, read(context.memory_map_file(path).await.map(drop)));
            }
            let glob = |found: Result<Vec<(std::path::PathBuf, Vec<u8>)>, _>| {
                found
                    .map_err(|e: divvun_runtime::modules::Error| e.to_string())
                    .map(|found| {
                        let paths: Vec<_> =
                            found.iter().map(|(p, _)| p.to_str().unwrap()).collect();
                        format!("{paths:?}")
                    })
            };
            for pattern in ["../*.cg3", "a/../../*.cg3", "/*", "~/*", "a/./*.cg3"] {
                gave(pattern, glob(context.load_files_glob(pattern).await));
            }
            let read = context.load_file("x/../a/b.cg3").await;
            let read = read.map(|bytes| String::from_utf8(bytes).unwrap());
            gave("x/../a/b.cg3", read.map_err(|e| e.to_string()));
        }
        outcomes
    }
    only_assets_are_read(step().await)
}

// [spec:drt:req:bundle.assets.confined+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_dev_pipeline_still_reads_at_paths() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let root = tempfile::tempdir().unwrap();
        let path = "@../secret.cg3";
        let pipeline = pipeline("path", json!(path), true);
        let loaded = loaded(root.path(), path, &pipeline).await;
        loaded.into_iter().take(1).collect()
    }
    each_selects_the_noun(step().await)
}
