#![cfg(all(feature = "fs", feature = "mod-cg3"))]

//! A grammar's `INCLUDE`s, read from its bundle's assets and nowhere else.

use std::path::Path;
use std::sync::Arc;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::{
    bundle::Bundle,
    modules::{PipelineValue, cg3::Vislcg3},
};
use futures_util::StreamExt;
use serde_json::json;

/// A pipeline of `cg3.vislcg3` alone, over the grammar at `main.cg3`.
fn pipeline() -> Vec<u8> {
    serde_json::to_vec(&json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "cg" },
        "commands": {
            "cg": {
                "module": "cg3",
                "command": "vislcg3",
                "args": { "model_path": { "type": "path", "value": "main.cg3" } },
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    }))
    .unwrap()
}

/// A grammar that selects the noun, in three files: `main.cg3` includes
/// `cg/lists/sets.cg3`, which includes `../rules.cg3`, found beside it.
const SPLIT: &[(&str, &str)] = &[
    (
        "main.cg3",
        "DELIMITERS = \"<.>\" ;\nINCLUDE cg/lists/sets.cg3 ;\n",
    ),
    (
        "cg/lists/sets.cg3",
        "LIST N = N ;\nINCLUDE ../rules.cg3 ;\n",
    ),
    ("cg/rules.cg3", "SELECT N ;\n"),
];

/// A grammar whose only include is `include`.
fn including(include: &str) -> Vec<(&'static str, String)> {
    vec![(
        "main.cg3",
        format!("DELIMITERS = \"<.>\" ;\nINCLUDE {include} ;\nLIST N = N ;\nSELECT N ;\n"),
    )]
}

fn directory(dir: &Path, assets: &[(&str, impl AsRef<[u8]>)]) {
    for (name, bytes) in assets {
        let path = dir.join("assets").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    std::fs::write(dir.join("pipeline.json"), pipeline()).unwrap();
}

/// Writes at `path` the archive `divvun-runtime bundle` makes of a bundle
/// holding `assets`.
async fn archive(path: &Path, assets: &[(&str, impl AsRef<[u8]>)]) {
    let mut writer = BoxFileWriter::create_with_alignment(path, 16)
        .await
        .unwrap();
    let mut files = vec![("pipeline.json".to_string(), pipeline())];
    files.extend(
        assets
            .iter()
            .map(|(name, bytes)| (name.to_string(), bytes.as_ref().to_vec())),
    );
    for (name, bytes) in files {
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

/// The bundle holding `assets`, as a directory, an archive file and an
/// archive in memory, each with its kind. The directory also holds `x` beside
/// its `assets`, where an include that left them would find it.
async fn bundles(
    dir: &Path,
    assets: &[(&str, impl AsRef<[u8]>)],
) -> Vec<(Result<Bundle, String>, &'static str)> {
    directory(dir, assets);
    std::fs::write(dir.join("x"), "LIST X = X ;\n").unwrap();
    let drb = dir.join("bundle.drb");
    archive(&drb, assets).await;
    let message = |e: divvun_runtime::bundle::Error| format!("{e}");
    vec![
        (Bundle::from_path(dir).await.map_err(message), "directory"),
        (Bundle::from_bundle(&drb).await.map_err(message), "file"),
        (
            Bundle::from_bytes(std::fs::read(&drb).unwrap())
                .await
                .map_err(message),
            "memory",
        ),
    ]
}

/// As [`run`] gives, for a bundle that may not have loaded.
async fn disambiguate(bundle: Result<Bundle, String>) -> Result<String, String> {
    run(&bundle?).await
}

/// What `bundle`'s pipeline gives for a cohort with a noun and a verb
/// reading, or why it did not start.
async fn run(bundle: &Bundle) -> Result<String, String> {
    let handle = bundle.create(json!({})).await.map_err(|e| format!("{e}"))?;
    let stream = "\"<viessu>\"\n\t\"viessu\" N Sg\n\t\"viessut\" V Ind\n";
    let mut values = handle.forward(PipelineValue::String(stream.into())).await;
    match values.next().await {
        Some(Ok(PipelineValue::String(s))) => Ok(s),
        other => panic!("vislcg3 gives a string, not {other:?}"),
    }
}

/// What a grammar that selects the noun makes of a cohort with a noun and a
/// verb reading.
const NOUN: &str = "\"<viessu>\"\n\t\"viessu\" N Sg\n";
/// What a grammar that selects the verb makes of it.
const VERB: &str = "\"<viessu>\"\n\t\"viessut\" V Ind\n";

/// What one grammar gave in one kind of bundle, as [`disambiguate`] gives
/// it.
struct Outcome {
    grammar: String,
    kind: &'static str,
    gave: Result<String, String>,
}

/// The outcome of each of the [`bundles`] in `dir` holding `assets`, whose
/// grammar is named `grammar`.
async fn outcomes(dir: &Path, grammar: &str, assets: &[(&str, impl AsRef<[u8]>)]) -> Vec<Outcome> {
    let mut outcomes = Vec::new();
    for (bundle, kind) in bundles(dir, assets).await {
        let gave = disambiguate(bundle).await;
        let grammar = grammar.to_string();
        outcomes.push(Outcome {
            grammar,
            kind,
            gave,
        });
    }
    outcomes
}

fn each_selects_the_noun(outcomes: Vec<Outcome>) -> Result<(), String> {
    if outcomes.is_empty() {
        return Err("no bundle was loaded".into());
    }
    for Outcome {
        grammar,
        kind,
        gave,
    } in outcomes
    {
        if gave.as_deref() != Ok(NOUN) {
            return Err(format!("{grammar} in the {kind} bundle gave {gave:?}"));
        }
    }
    Ok(())
}

/// Outcomes whose grammar is the include that leaves the assets.
fn each_include_refused(outcomes: Vec<Outcome>) -> Result<(), String> {
    if outcomes.is_empty() {
        return Err("no bundle was loaded".into());
    }
    for Outcome {
        grammar,
        kind,
        gave,
    } in outcomes
    {
        let refused = format!("cannot read included grammar `{grammar}`");
        let outside = "outside the bundle's assets";
        if !matches!(&gave, Err(error) if error.contains(&refused) && error.contains(outside)) {
            return Err(format!("{grammar} in the {kind} bundle gave {gave:?}"));
        }
    }
    Ok(())
}

/// Outcomes whose grammar is the include the working directory holds.
fn each_unread(outcomes: Vec<Outcome>) -> Result<(), String> {
    if outcomes.is_empty() {
        return Err("no bundle was loaded".into());
    }
    for Outcome {
        grammar,
        kind,
        gave,
    } in outcomes
    {
        let refused = format!("cannot read included grammar `{grammar}` (");
        if !matches!(&gave, Err(error) if error.contains(&refused)) {
            return Err(format!("{grammar} in the {kind} bundle gave {gave:?}"));
        }
    }
    Ok(())
}

/// Outcomes whose grammar is the file whose `EXTERNAL` rule is refused, as
/// text, or `main.cg3b` compiled.
fn each_external_refused(outcomes: Vec<Outcome>) -> Result<(), String> {
    if outcomes.is_empty() {
        return Err("no bundle was loaded".into());
    }
    for Outcome {
        grammar,
        kind,
        gave,
    } in outcomes
    {
        let refused = match grammar.as_str() {
            "main.cg3" => {
                "EXTERNAL rule on line 3 of main.cg3 would run `/nonexistent/cg3-external`"
            }
            "cg/external.cg3" => "EXTERNAL rule on line 2 of cg/external.cg3 would run `ls`",
            "main.cg3b" => "EXTERNAL rule on line 3 would run `/nonexistent/cg3-external`",
            other => return Err(format!("{other} has no EXTERNAL rule to refuse")),
        };
        if !matches!(&gave, Err(error) if error.contains(refused)) {
            return Err(format!("{grammar} in the {kind} bundle gave {gave:?}"));
        }
    }
    Ok(())
}

/// What a bundle gave as it loaded, what one loaded after a file it read
/// changed gave, and what the first gave then.
fn the_change_read_on_reload(runs: Vec<Result<String, String>>) -> Result<(), String> {
    let want = [Ok(NOUN), Ok(VERB), Ok(NOUN)].map(|run| run.map(str::to_string));
    if runs == want {
        Ok(())
    } else {
        Err(format!("gave {runs:?}, not {want:?}"))
    }
}

// [spec:drt:req:cg3.vislcg3.include+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn every_bundle_reads_includes_beside_the_includer() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let dir = tempfile::tempdir().unwrap();
        outcomes(dir.path(), "main.cg3", SPLIT).await
    }
    each_selects_the_noun(step().await)
}

// [spec:drt:req:cg3.vislcg3.include+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn includes_reaching_out_of_the_assets_are_refused() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let mut refused = Vec::new();
        for include in ["/etc/passwd", "../x", "cg/../../x", "~/x"] {
            let dir = tempfile::tempdir().unwrap();
            refused.extend(outcomes(dir.path(), include, &including(include)).await);
        }
        refused
    }
    each_include_refused(step().await)
}

// [spec:drt:req:cg3.vislcg3.include+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn the_working_directory_is_never_searched() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        assert!(Path::new("Cargo.toml").exists(), "tests run in the package");
        let dir = tempfile::tempdir().unwrap();
        outcomes(dir.path(), "Cargo.toml", &including("Cargo.toml")).await
    }
    each_unread(step().await)
}

// [spec:drt:req:bundle.assets.identity.rebuilt/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_rebuilt_archive_is_read_on_reload() -> Result<(), String> {
    async fn step() -> Vec<Result<String, String>> {
        let dir = tempfile::tempdir().unwrap();
        let drb = dir.path().join("bundle.drb");
        let grammar =
            |tag: &str| format!("DELIMITERS = \"<.>\" ;\nLIST {tag} = {tag} ;\nSELECT {tag} ;\n");
        archive(&drb, &[("main.cg3", grammar("N"))]).await;
        let first = Bundle::from_bundle(&drb).await.unwrap();
        let before = run(&first).await;

        // Built beside it and renamed over it, as an archive rebuilt in place
        // would be, so that the archive `first` has open is left whole.
        let rebuilt = dir.path().join("rebuilt.drb");
        archive(&rebuilt, &[("main.cg3", grammar("V"))]).await;
        assert_eq!(
            std::fs::metadata(&rebuilt).unwrap().len(),
            std::fs::metadata(&drb).unwrap().len(),
            "the rebuilt archive differs from the first by its time alone"
        );
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(&rebuilt)
            .and_then(|file| file.set_modified(later))
            .unwrap();
        std::fs::rename(&rebuilt, &drb).unwrap();
        let second = Bundle::from_bundle(&drb).await.unwrap();
        let rebuilt = run(&second).await;
        let held = run(&first).await;
        vec![before, rebuilt, held]
    }
    the_change_read_on_reload(step().await)
}

/// A grammar whose `EXTERNAL` rule, on line 3, would run a program.
const EXTERNAL: &str =
    "DELIMITERS = \"<.>\" ;\nSECTION\nEXTERNAL ONCE /nonexistent/cg3-external (*) ;\n";

/// A bundle of `example.reverse` holding `assets`, so `Vislcg3::new` can load
/// `main.cg3` directly from each bundle kind's `Context`.
async fn external_outcomes(
    dir: &Path,
    grammar: &str,
    assets: &[(&str, impl AsRef<[u8]>)],
) -> Vec<Outcome> {
    let mut all = outcomes(dir, grammar, assets).await;
    let host_dir = tempfile::tempdir().unwrap();
    let reverse = serde_json::to_vec(&json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "r" },
        "commands": {
            "r": {
                "module": "example",
                "command": "reverse",
                "args": {},
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    }))
    .unwrap();
    for (name, bytes) in assets {
        let path = host_dir.path().join("assets").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    std::fs::write(host_dir.path().join("pipeline.json"), &reverse).unwrap();
    let drb = host_dir.path().join("host.drb");
    let mut writer = BoxFileWriter::create_with_alignment(&drb, 16)
        .await
        .unwrap();
    let mut files = vec![("pipeline.json".to_string(), reverse)];
    files.extend(
        assets
            .iter()
            .map(|(name, bytes)| (name.to_string(), bytes.as_ref().to_vec())),
    );
    for (name, bytes) in files {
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
    let args = json!({ "model_path": { "type": "path", "value": "main.cg3" } });
    let hosts = [
        (
            Bundle::from_path(host_dir.path()).await.unwrap(),
            "directory",
        ),
        (Bundle::from_bundle(&drb).await.unwrap(), "file"),
        (
            Bundle::from_bytes(std::fs::read(&drb).unwrap())
                .await
                .unwrap(),
            "memory",
        ),
    ];
    for (bundle, kind) in hosts {
        let gave = Vislcg3::new(
            Arc::clone(bundle.context()),
            serde_json::from_value(args.clone()).unwrap(),
        )
        .await
        .map(|_| String::new())
        .map_err(|e| format!("{e}"));
        all.push(Outcome {
            grammar: grammar.to_string(),
            kind,
            gave,
        });
    }
    all
}

// [spec:drt:req:cg3.vislcg3.external/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_external_rule_is_refused_at_load() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        let text = [("main.cg3", EXTERNAL.as_bytes().to_vec())];
        let dir = tempfile::tempdir().unwrap();
        let mut refused = external_outcomes(dir.path(), "main.cg3", &text).await;

        let included = [
            (
                "main.cg3",
                b"DELIMITERS = \"<.>\" ;\nINCLUDE cg/external.cg3 ;\n".to_vec(),
            ),
            (
                "cg/external.cg3",
                b"SECTION\nEXTERNAL ONCE ls (*) ;\n".to_vec(),
            ),
        ];
        let dir = tempfile::tempdir().unwrap();
        refused.extend(external_outcomes(dir.path(), "cg/external.cg3", &included).await);
        refused
    }
    each_external_refused(step().await)
}

// [spec:drt:req:cg3.vislcg3.external/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_compiled_external_rule_is_refused_at_load() -> Result<(), String> {
    async fn step() -> Vec<Outcome> {
        use cg3::embed::{CompiledGrammar, FileResolver, LoadOptions};

        let allowed = LoadOptions {
            allow_external: true,
            ..LoadOptions::default()
        };
        let cg3b =
            CompiledGrammar::from_text(EXTERNAL.as_bytes(), "main.cg3", FileResolver, &allowed)
                .unwrap()
                .to_cg3b()
                .unwrap();
        let dir = tempfile::tempdir().unwrap();
        external_outcomes(dir.path(), "main.cg3b", &[("main.cg3", cg3b)]).await
    }
    each_external_refused(step().await)
}

// [spec:drt:req:cg3.vislcg3.cache/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_edited_include_is_read_on_reload() -> Result<(), String> {
    async fn step() -> Vec<Result<String, String>> {
        let dir = tempfile::tempdir().unwrap();
        let main = "DELIMITERS = \"<.>\" ;\nINCLUDE rules.cg3 ;\n";
        directory(
            dir.path(),
            &[
                ("main.cg3", main),
                ("rules.cg3", "LIST N = N ;\nSELECT N ;\n"),
            ],
        );
        let first = Bundle::from_path(dir.path()).await.unwrap();
        let before = run(&first).await;

        let rules = dir.path().join("assets/rules.cg3");
        std::fs::write(&rules, "LIST Verb = V ;\nSELECT Verb ;\n").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(&rules)
            .and_then(|file| file.set_modified(later))
            .unwrap();
        let second = Bundle::from_path(dir.path()).await.unwrap();
        let edited = run(&second).await;
        let held = run(&first).await;
        vec![before, edited, held]
    }
    the_change_read_on_reload(step().await)
}
