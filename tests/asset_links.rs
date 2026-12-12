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
/// the directory the bundle's lies in, given as `{root}`.
fn outside(link: &str, target: &str) -> String {
    format!("`{link}` links to `{{root}}/{target}`, outside the bundle's assets")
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

/// What a bundle gave for one path: why it did not load or read it, with
/// the real path of the directory the bundle's lies in given as `{root}`,
/// or what it read.
struct Outcome {
    path: String,
    gave: Result<String, String>,
}

/// `root` is given as `{root}` by its real path, which is the one an error
/// shows where a link leads.
fn outcome(root: &Path, path: &str, gave: Result<String, String>) -> Outcome {
    let real = std::fs::canonicalize(root).unwrap();
    let real = real.display().to_string();
    let gave = gave.map_err(|error| error.replace(&real, "{root}"));
    let path = path.to_string();
    Outcome { path, gave }
}

/// How a read of each path, or a glob of each pattern, fails: the start of
/// its error, and the link it names, with where that leads.
const REFUSED: &[(&str, &str, &str, &str)] = &[
    (
        "file.cg3",
        "cannot read asset `file.cg3`",
        "file.cg3",
        "outside/b.cg3",
    ),
    (
        "up.cg3",
        "cannot read asset `up.cg3`",
        "up.cg3",
        "outside/b.cg3",
    ),
    (
        "dir/b.cg3",
        "cannot read asset `dir/b.cg3`",
        "dir",
        "outside",
    ),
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

/// Outcomes of loading a bundle whose model is each path.
fn each_names_the_link(outcomes: Vec<Outcome>) -> Result<(), String> {
    let links = [
        ("file.cg3", "file.cg3", "outside/b.cg3"),
        ("up.cg3", "up.cg3", "outside/b.cg3"),
        ("dir/b.cg3", "dir", "outside"),
        ("d/../dir/b.cg3", "dir", "outside"),
        ("main.cg3", "file.cg3", "outside/b.cg3"),
    ];
    if outcomes.is_empty() {
        return Err("no bundle was loaded".into());
    }
    for Outcome { path, gave } in outcomes {
        let (_, link, target) = (links.iter().find(|(model, ..)| *model == path))
            .ok_or(format!("{path} is no model to refuse"))?;
        if !matches!(&gave, Err(error) if error.contains(&outside(link, target))) {
            return Err(format!("{path}: {gave:?}"));
        }
    }
    Ok(())
}

/// Outcomes of reading each path, or globbing each pattern, of [`REFUSED`].
fn each_refused_naming_the_link(outcomes: Vec<Outcome>) -> Result<(), String> {
    if outcomes.is_empty() {
        return Err("nothing was read".into());
    }
    for Outcome { path, gave } in outcomes {
        let (_, refused, link, target) = (REFUSED.iter().find(|(read, ..)| *read == path))
            .ok_or(format!("{path} is no path to refuse"))?;
        let refused = format!("{refused} ({})", outside(link, target));
        if !matches!(&gave, Err(error) if error.starts_with(&refused)) {
            return Err(format!("{path}: {gave:?}"));
        }
    }
    Ok(())
}

/// Outcomes of loading a bundle whose model is each path, as [`SELECTED`],
/// or of globbing each pattern, as the paths matched, as `Debug`.
fn each_followed(outcomes: Vec<Outcome>) -> Result<(), String> {
    if outcomes.is_empty() {
        return Err("nothing was read".into());
    }
    for Outcome { path, gave } in outcomes {
        let want = match path.as_str() {
            "d/*.cg3" => format!("{:?}", ["d/b.cg3"]),
            "c.*" => format!("{:?}", ["c.cg3"]),
            _ => SELECTED.to_string(),
        };
        if gave != Ok(want) {
            return Err(format!("{path}: {gave:?}"));
        }
    }
    Ok(())
}

// [spec:drt:req:bundle.assets.links/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_model_linked_outside_the_assets_is_refused() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        for model in [
            "file.cg3",
            "up.cg3",
            "dir/b.cg3",
            "d/../dir/b.cg3",
            "main.cg3",
        ] {
            let root = tempfile::tempdir().unwrap();
            let dir = directory(root.path(), model, false);
            let gave = disambiguate(&dir).await;
            outcomes.push(outcome(root.path(), model, gave));
        }
        outcomes
    }
    each_names_the_link(step().await)
}

// [spec:drt:req:bundle.assets.links/test]
#[tokio::test(flavor = "multi_thread")]
async fn context_methods_refuse_links_leaving_the_assets() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let root = tempfile::tempdir().unwrap();
        let bundle = Bundle::from_path(directory(root.path(), "a/b.cg3", false))
            .await
            .unwrap();
        let context = bundle.context();
        let mut outcomes = Vec::new();
        for path in ["file.cg3", "up.cg3", "dir/b.cg3"] {
            let reads = [
                context.load_file(path).await.map(drop),
                context.load_file_optional(path).await.map(drop),
                context.memory_map_file(path).await.map(drop),
            ];
            for read in reads {
                let gave = read.map(|()| "read".to_string()).map_err(|e| e.to_string());
                outcomes.push(outcome(root.path(), path, gave));
            }
        }
        for pattern in ["*.cg3", "**/*.cg3", "dir/*.cg3"] {
            let globbed = context.load_files_glob(pattern).await;
            let gave =
                (globbed.map(|found| format!("{} found", found.len()))).map_err(|e| e.to_string());
            outcomes.push(outcome(root.path(), pattern, gave));
        }
        outcomes
    }
    each_refused_naming_the_link(step().await)
}

// [spec:drt:req:bundle.assets.links/test]
#[tokio::test(flavor = "multi_thread")]
async fn links_within_the_assets_are_followed() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        for model in ["c.cg3", "d/b.cg3", "inside.cg3"] {
            let root = tempfile::tempdir().unwrap();
            let dir = directory(root.path(), model, false);
            let gave = disambiguate(&dir).await;
            outcomes.push(outcome(root.path(), model, gave));
        }

        let root = tempfile::tempdir().unwrap();
        let bundle = Bundle::from_path(directory(root.path(), "a/b.cg3", false))
            .await
            .unwrap();
        for pattern in ["d/*.cg3", "c.*"] {
            let files = bundle.context().load_files_glob(pattern).await;
            let gave = files.map_err(|e| e.to_string()).map(|files| {
                let paths: Vec<_> = files.iter().map(|(p, _)| p.to_str().unwrap()).collect();
                format!("{paths:?}")
            });
            outcomes.push(outcome(root.path(), pattern, gave));
        }
        outcomes
    }
    each_followed(step().await)
}

// [spec:drt:req:bundle.assets.links/test]
#[tokio::test(flavor = "multi_thread")]
async fn assets_that_are_a_link_are_followed() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("bundle");
        std::fs::create_dir_all(root.path().join("elsewhere/a")).unwrap();
        std::fs::write(root.path().join("elsewhere/a/b.cg3"), GRAMMAR).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pipeline.json"), pipeline("a/b.cg3", false)).unwrap();
        symlink("../elsewhere", dir.join("assets")).unwrap();
        vec![outcome(root.path(), "a/b.cg3", disambiguate(&dir).await)]
    }
    each_followed(step().await)
}

// [spec:drt:req:bundle.assets.links/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_dev_path_may_leave_through_a_link() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let root = tempfile::tempdir().unwrap();
        let model = "@assets/file.cg3";
        let dir = directory(root.path(), model, true);
        vec![outcome(root.path(), model, disambiguate(&dir).await)]
    }
    each_followed(step().await)
}
