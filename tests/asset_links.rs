#![cfg(all(unix, feature = "fs", feature = "mod-cg3"))]

//! A directory bundle follows a link among its assets only as far as the link
//! stays within them.

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use serde_json::json;

/// A grammar that selects the noun.
const GRAMMAR: &str = "DELIMITERS = \"<.>\" ;\nLIST N = N ;\nSELECT N ;\n";

/// What [`GRAMMAR`] makes of a cohort with a noun and a verb reading.
const SELECTED: &str = "\"<viessu>\"\n\t\"viessu\" N Sg\n";

/// A pipeline of `cg3.vislcg3` alone, over the grammar at `model`.
fn pipeline(model: &str, dev: bool) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "cg" },
        "commands": {
            "cg": {
                "module": "cg3",
                "command": "vislcg3",
                "args": { "model_path": { "type": "path", "value": model } },
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        },
        "dev": dev
    }))
    .unwrap()
}

/// The links under the assets of a [`directory`], each with where it leads:
/// `{root}` stands for the directory the bundle's directory is in.
const LINKS: &[(&str, &str)] = &[
    ("file.cg3", "{root}/outside/b.cg3"),
    ("up.cg3", "../../outside/b.cg3"),
    ("dir", "{root}/outside"),
    ("c.cg3", "a/b.cg3"),
    ("d", "a"),
];

/// Writes under `root` a bundle directory, `bundle`, whose pipeline loads
/// `model`, and `outside` beside it, holding [`GRAMMAR`] at `b.cg3`. The
/// bundle's assets hold [`GRAMMAR`] at `a/b.cg3`, [`LINKS`], and two grammars
/// that only include another: `main.cg3` includes `file.cg3`, and
/// `inside.cg3` includes `c.cg3`. Gives the bundle's directory.
fn directory(root: &Path, model: &str, dev: bool) -> PathBuf {
    let dir = root.join("bundle");
    let assets = dir.join("assets");
    std::fs::create_dir_all(assets.join("a")).unwrap();
    std::fs::write(assets.join("a/b.cg3"), GRAMMAR).unwrap();
    std::fs::write(assets.join("main.cg3"), "INCLUDE file.cg3 ;\n").unwrap();
    std::fs::write(assets.join("inside.cg3"), "INCLUDE c.cg3 ;\n").unwrap();
    std::fs::write(dir.join("pipeline.json"), pipeline(model, dev)).unwrap();
    std::fs::create_dir_all(root.join("outside")).unwrap();
    std::fs::write(root.join("outside/b.cg3"), GRAMMAR).unwrap();
    for (link, target) in LINKS {
        let target = target.replace("{root}", &root.display().to_string());
        symlink(target, assets.join(link)).unwrap();
    }
    dir
}

/// What an error says of the link at `link` that leads to `target`, under
/// `root`.
fn outside(root: &Path, link: &str, target: &str) -> String {
    let target = std::fs::canonicalize(root.join(target)).unwrap();
    format!(
        "`{link}` links to `{}`, outside the bundle's assets",
        target.display()
    )
}

/// What the pipeline of the bundle at `dir` gives for a cohort with a noun
/// and a verb reading, or why the bundle did not load.
async fn disambiguate(dir: &Path) -> Result<String, String> {
    let bundle = Bundle::from_path(dir).await.map_err(|e| e.to_string())?;
    let handle = bundle.create(json!({})).await.map_err(|e| e.to_string())?;
    let stream = "\"<viessu>\"\n\t\"viessu\" N Sg\n\t\"viessut\" V Ind\n";
    let mut values = handle.forward(PipelineValue::String(stream.into())).await;
    match values.next().await {
        Some(Ok(PipelineValue::String(s))) => Ok(s),
        other => panic!("vislcg3 gives a string, not {other:?}"),
    }
}

// [spec:drt:req:bundle.assets.links/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_model_linked_outside_the_assets_is_refused() {
    let refused = [
        ("file.cg3", "file.cg3", "outside/b.cg3"),
        ("up.cg3", "up.cg3", "outside/b.cg3"),
        ("dir/b.cg3", "dir", "outside"),
        ("d/../dir/b.cg3", "dir", "outside"),
        ("main.cg3", "file.cg3", "outside/b.cg3"),
    ];
    for (model, link, target) in refused {
        let root = tempfile::tempdir().unwrap();
        let dir = directory(root.path(), model, false);
        let error = disambiguate(&dir)
            .await
            .expect_err(&format!("{model} loads"));
        assert!(
            error.contains(&outside(root.path(), link, target)),
            "{model}: {error}"
        );
    }
}

// [spec:drt:req:bundle.assets.links/test]
#[tokio::test(flavor = "multi_thread")]
async fn context_methods_refuse_links_leaving_the_assets() {
    let root = tempfile::tempdir().unwrap();
    let bundle = Bundle::from_path(directory(root.path(), "a/b.cg3", false))
        .await
        .unwrap();
    let context = bundle.context();
    for (path, link, target) in [
        ("file.cg3", "file.cg3", "outside/b.cg3"),
        ("up.cg3", "up.cg3", "outside/b.cg3"),
        ("dir/b.cg3", "dir", "outside"),
    ] {
        let refused = format!(
            "cannot read asset `{path}` ({})",
            outside(root.path(), link, target)
        );
        let errors = [
            context.load_file(path).await.map(|_| ()),
            context.load_file_optional(path).await.map(|_| ()),
            context.memory_map_file(path).await.map(|_| ()),
        ];
        for error in errors {
            let error = error.expect_err(&format!("{path} reads"));
            assert!(error.to_string().starts_with(&refused), "{path}: {error}");
        }
    }

    let globs = [
        (
            "*.cg3",
            "cannot read asset `file.cg3`",
            "file.cg3",
            "outside/b.cg3",
        ),
        (
            "**/*.cg3",
            "cannot match assets against `**/*.cg3`",
            "dir",
            "outside",
        ),
        ("dir/*.cg3", "cannot read asset `dir`", "dir", "outside"),
    ];
    for (pattern, refused, link, target) in globs {
        let error = context
            .load_files_glob(pattern)
            .await
            .expect_err(&format!("{pattern} matches"));
        let refused = format!("{refused} ({})", outside(root.path(), link, target));
        assert!(
            error.to_string().starts_with(&refused),
            "{pattern}: {error}"
        );
    }
}

// [spec:drt:req:bundle.assets.links/test]
#[tokio::test(flavor = "multi_thread")]
async fn links_within_the_assets_are_followed() {
    for model in ["c.cg3", "d/b.cg3", "inside.cg3"] {
        let root = tempfile::tempdir().unwrap();
        let dir = directory(root.path(), model, false);
        assert_eq!(disambiguate(&dir).await.as_deref(), Ok(SELECTED), "{model}");
    }

    let root = tempfile::tempdir().unwrap();
    let bundle = Bundle::from_path(directory(root.path(), "a/b.cg3", false))
        .await
        .unwrap();
    for (pattern, found) in [("d/*.cg3", "d/b.cg3"), ("c.*", "c.cg3")] {
        let files = bundle.context().load_files_glob(pattern).await.unwrap();
        let paths: Vec<_> = files.iter().map(|(p, _)| p.to_str().unwrap()).collect();
        assert_eq!(paths, [found], "{pattern}");
    }
}

// [spec:drt:req:bundle.assets.links/test]
#[tokio::test(flavor = "multi_thread")]
async fn assets_that_are_a_link_are_followed() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("bundle");
    std::fs::create_dir_all(root.path().join("elsewhere/a")).unwrap();
    std::fs::write(root.path().join("elsewhere/a/b.cg3"), GRAMMAR).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("pipeline.json"), pipeline("a/b.cg3", false)).unwrap();
    symlink("../elsewhere", dir.join("assets")).unwrap();
    assert_eq!(disambiguate(&dir).await.as_deref(), Ok(SELECTED));
}

// [spec:drt:req:bundle.assets.links/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_dev_path_may_leave_through_a_link() {
    let root = tempfile::tempdir().unwrap();
    let dir = directory(root.path(), "@assets/file.cg3", true);
    assert_eq!(disambiguate(&dir).await.as_deref(), Ok(SELECTED));
}
