//! One bundle in each of the forms it lies in: an archive file, a directory
//! and an archive in memory, loaded whole or read for its metadata alone.

#![cfg(all(feature = "fs", feature = "mod-cg3"))]

use std::path::{Path, PathBuf};

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::{
    bundle::Bundle,
    modules::{Context, MemoryBundle, PipelineValue},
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

/// Whether `text` is [`INPUT`] disambiguated: the noun reading kept, the
/// verb one removed.
fn disambiguated(text: &str) -> bool {
    text.contains("\"viessu\" N") && !text.contains(" V")
}

/// Each form's commands, as `Debug`, and what it gave for [`INPUT`].
fn each_form_disambiguates(forms: Vec<[String; 2]>) -> Result<(), String> {
    let want = format!("{:?}", ["c"]);
    for [commands, gave] in forms {
        if commands != want || !disambiguated(&gave) {
            return Err(format!("commands {commands}, gave {gave}"));
        }
    }
    Ok(())
}

/// The default pipeline's commands, as `Debug`; what `reverse` gave for
/// `abc`; the error loading a pipeline it lacks; and the error, as `Debug`,
/// opening a file that is no archive.
fn default_named_or_refused(
    [default_commands, reversed, missing, not_archive]: [String; 4],
) -> Result<(), String> {
    if !default_commands.contains("\"c\"") {
        return Err(format!(
            "the default pipeline's commands are {default_commands}"
        ));
    }
    if reversed != "cba" {
        return Err(format!("reverse gave {reversed}"));
    }
    if missing != "Pipeline 'nowhere' not found" {
        return Err(format!("a missing pipeline failed with {missing}"));
    }
    if !not_archive.starts_with("Bundle(") {
        return Err(format!(
            "a file that is no archive failed with {not_archive}"
        ));
    }
    Ok(())
}

/// For the directory, its `pipeline.json` and its `pipeline.ts`, what the
/// default pipeline gave for [`INPUT`] and `reverse` for `abc`; then what
/// the development pipeline `local` gave for [`INPUT`].
fn each_path_loads(
    [
        dir,
        dir_reversed,
        json,
        json_reversed,
        ts,
        ts_reversed,
        local,
    ]: [String; 7],
) -> Result<(), String> {
    for (path, default, reversed) in [
        ("the directory", dir, dir_reversed),
        ("pipeline.json", json, json_reversed),
        ("pipeline.ts", ts, ts_reversed),
    ] {
        if !default.contains("\"viessu\" N") || reversed != "cba" {
            return Err(format!("{path} gave {default} and {reversed}"));
        }
    }
    if !local.contains("\"viessu\" N") {
        return Err(format!("the @ path's grammar gave {local}"));
    }
    Ok(())
}

/// Whether loading `missing` failed, then each form's default pipeline and
/// its pipelines, as `Debug`.
fn metadata_without_models([missing_fails, metadata @ ..]: [String; 6]) -> Result<(), String> {
    if missing_fails != "true" {
        return Err("`missing` loaded without its grammar".into());
    }
    let all = ["disambiguate", "reverse", "missing", "local"];
    let want = format!("disambiguate {all:?}");
    match metadata.iter().find(|m| **m != want) {
        Some(other) => Err(format!("read {other}, not {want}")),
        None => Ok(()),
    }
}

/// Each context, as [`described`] gives it.
fn contexts_say_where(contexts: Vec<String>) -> Result<(), String> {
    let grammar = format!("{GRAMMAR:?}");
    let want = [
        format!("dev true, base <dir>, grammar.cg3 {grammar}, @local.cg3 {grammar}"),
        "dev false, base <dir>".to_string(),
        format!("dev false, base None, grammar.cg3 {grammar}"),
        format!("dev false, base None, grammar.cg3 {grammar}"),
    ];
    if contexts == want {
        Ok(())
    } else {
        Err(format!("contexts {contexts:?}, not {want:?}"))
    }
}

/// Whether a context's pipeline is a development one, its base path, with
/// `dir` given as `<dir>`, and each of `files` as it reads it.
async fn described(context: &Context, dir: &Path, files: &[&str]) -> String {
    let base = (context.base_path.as_deref())
        .map(|p| format!("<dir>{}", p.strip_prefix(dir).unwrap_or(p).display()));
    let mut described = format!(
        "dev {}, base {}",
        context.dev,
        base.as_deref().unwrap_or("None")
    );
    for file in files {
        let bytes = context.load_file(file).await.unwrap();
        let text = String::from_utf8(bytes).unwrap();
        described.push_str(&format!(", {file} {text:?}"));
    }
    described
}

// [spec:drt:def:bundle/test]
#[tokio::test]
async fn each_form_of_one_bundle_runs_alike() -> Result<(), String> {
    async fn step() -> Vec<[String; 2]> {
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
        let mut forms = Vec::new();
        for bundle in &bundles {
            let commands: Vec<_> = bundle.definition().commands.keys().collect();
            forms.push([format!("{commands:?}"), run(bundle, INPUT).await]);
        }
        forms
    }
    each_form_disambiguates(step().await)
}

// [spec:drt:req:bundle.archive/test]
#[tokio::test]
async fn an_archive_loads_its_default_or_named_pipeline() -> Result<(), String> {
    async fn step() -> [String; 4] {
        let dir = tempfile::tempdir().unwrap();
        let drb = archived(dir.path()).await;

        let default = Bundle::from_bundle(&drb).await.unwrap();
        let commands: Vec<_> = default.definition().commands.keys().collect();
        let named = Bundle::from_bundle_named(&drb, "reverse").await.unwrap();
        let missing = Bundle::from_bundle_named(&drb, "nowhere").await;

        let not_archive = dir.path().join("not.drb");
        std::fs::write(&not_archive, "not a box archive").unwrap();
        let not_archive = Bundle::from_bundle(&not_archive).await;
        [
            format!("{commands:?}"),
            run(&named, "abc").await,
            missing.err().expect("the bundle loaded").to_string(),
            format!("{:?}", not_archive.err().expect("the bundle loaded")),
        ]
    }
    default_named_or_refused(step().await)
}

// [spec:drt:req:bundle.directory/test]
#[tokio::test]
async fn a_directory_or_a_file_in_it_loads() -> Result<(), String> {
    async fn step() -> [String; 7] {
        let dir = tempfile::tempdir().unwrap();
        unpacked(dir.path());

        let mut gave = Vec::new();
        for path in [
            dir.path().to_path_buf(),
            dir.path().join("pipeline.json"),
            dir.path().join("pipeline.ts"),
        ] {
            let bundle = Bundle::from_path(&path).await.expect("the bundle loads");
            gave.push(run(&bundle, INPUT).await);
            let named = Bundle::from_path_named(&path, "reverse").await.unwrap();
            gave.push(run(&named, "abc").await);
        }

        // `@local.cg3` lies beside pipeline.json, not among the assets.
        let local = Bundle::from_path_named(dir.path().join("pipeline.json"), "local")
            .await
            .expect("the @ path is read from the bundle's directory");
        gave.push(run(&local, INPUT).await);
        gave.try_into().unwrap()
    }
    each_path_loads(step().await)
}

// [spec:drt:req:bundle.metadata/test]
#[tokio::test]
async fn metadata_reads_pipelines_without_loading_models() -> Result<(), String> {
    async fn step() -> [String; 6] {
        let dir = tempfile::tempdir().unwrap();
        unpacked(dir.path());
        let drb = archived(dir.path()).await;
        let bytes = std::fs::read(&drb).unwrap();

        // Loading `missing` fails on its grammar; reading metadata never loads it.
        let missing = Bundle::from_bundle_named(&drb, "missing").await;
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
        let [a, b, c, d, e] =
            metadata.map(|bundle| format!("{} {:?}", bundle.default, bundle.list_pipelines()));
        [format!("{:?}", missing.is_err()), a, b, c, d, e]
    }
    metadata_without_models(step().await)
}

// [spec:drt:def:bundle.context/test]
#[tokio::test]
async fn the_context_says_where_the_bundle_lies() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        unpacked(dir.path());
        let drb = archived(dir.path()).await;

        let local = Bundle::from_path_named(dir.path(), "local").await.unwrap();
        let directory = Bundle::from_path(dir.path()).await.unwrap();
        let mut contexts = vec![
            described(local.context(), dir.path(), &["grammar.cg3", "@local.cg3"]).await,
            described(directory.context(), dir.path(), &[]).await,
        ];
        for archive in [
            Bundle::from_bundle(&drb).await.unwrap(),
            Bundle::from_bytes(std::fs::read(&drb).unwrap())
                .await
                .unwrap(),
        ] {
            contexts.push(described(archive.context(), dir.path(), &["grammar.cg3"]).await);
        }
        contexts
    }
    contexts_say_where(step().await)
}
