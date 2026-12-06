//! The subcommands for TypeScript pipelines: `sync` and `init`, which write
//! what a pipeline is written with; `bundle`, which packages one as a `.drb`;
//! `list`, which shows a bundle's pipelines; and `dump-ast`, which prints a
//! pipeline's definition.

mod support;

use std::path::Path;

use box_format::{BoxFileReader, BoxPath};
use serde_json::{Value, json};
use support::{assert_failure, assert_success, runtime, stderr, stdout};

/// Pipelines named for what they show: `mainOne`, the default; `localTest`,
/// a dev pipeline that shouts with a command no other pipeline has; and
/// `secondOne`, which tokenises twice, with `tokeniser.pmhfst` and
/// `sub/other.pmhfst` from the assets, then reverses and shouts.
const PIPELINES: &str = r#"import { Command, StringEntry } from "./.divvun-rt/mod.ts";
import * as example from "./.divvun-rt/example.ts";
import * as hfst from "./.divvun-rt/hfst.ts";

export function localTest_dev(entry: StringEntry): Command {
  return example.upper("loud", entry);
}

export default function mainOne(entry: StringEntry): Command {
  return example.reverse("rev", entry);
}

export function secondOne(entry: StringEntry): Command {
  const tokens = hfst.tokenize("tok", entry, { model_path: "tokeniser.pmhfst" });
  const again = hfst.tokenize("again", tokens, { model_path: "sub/other.pmhfst" });
  return example.upper("up", example.reverse("rev", again));
}

export const notAPipeline = 1;
"#;

/// Writes `source` as the `pipeline.ts` of `dir`, with the assets
/// [`PIPELINES`] names.
fn project(dir: &Path, source: &str) {
    std::fs::write(dir.join("pipeline.ts"), source).unwrap();
    std::fs::create_dir_all(dir.join("assets/sub")).unwrap();
    std::fs::write(dir.join("assets/tokeniser.pmhfst"), "tokeniser").unwrap();
    std::fs::write(dir.join("assets/sub/other.pmhfst"), "other").unwrap();
}

fn bundle(dir: &Path, args: &[&str]) -> std::process::Output {
    runtime()
        .arg("bundle")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

/// The archive at `path`, and its `pipeline.json`.
fn open(path: &Path) -> (BoxFileReader, Value) {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let reader = BoxFileReader::open(path).await.unwrap();
        let record = reader
            .find(&BoxPath::new("pipeline.json").unwrap())
            .unwrap()
            .as_file()
            .unwrap()
            .clone();
        let mapped = reader.memory_map(&record).unwrap();
        let definition = serde_json::from_slice(&mapped.as_slice().unwrap()).unwrap();
        (reader, definition)
    })
}

/// The paths of the files `reader`'s archive holds, sorted.
fn files(reader: &BoxFileReader) -> Vec<String> {
    let mut files = reader
        .metadata()
        .iter()
        .filter(|entry| entry.record.as_file().is_some())
        .map(|entry| entry.path.to_string())
        .collect::<Vec<_>>();
    files.sort();
    files
}

// [spec:drt:req:cli.bundle+1/test]
#[test]
fn bundle_packages_the_pipeline_and_its_assets() {
    let dir = tempfile::tempdir().unwrap();
    project(dir.path(), PIPELINES);
    std::fs::write(dir.path().join("bundle.drb"), "an old bundle").unwrap();

    let output = bundle(dir.path(), &[]);
    assert_success(&output);
    assert!(
        stderr(&output).contains("Type-checking"),
        "{}",
        stderr(&output)
    );

    let (reader, definition) = open(&dir.path().join("bundle.drb"));
    assert_eq!(
        files(&reader),
        ["pipeline.json", "sub/other.pmhfst", "tokeniser.pmhfst"]
    );
    assert_eq!(definition["default"], "main-one");
    assert!(dir.path().join(".divvun-rt/mod.ts").is_file());

    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::write(elsewhere.path().join("p.ts"), PIPELINES).unwrap();
    let assets = elsewhere.path().join("models");
    std::fs::create_dir_all(assets.join("sub")).unwrap();
    std::fs::write(assets.join("tokeniser.pmhfst"), "tokeniser").unwrap();
    std::fs::write(assets.join("sub/other.pmhfst"), "other").unwrap();
    let output = bundle(
        dir.path(),
        &[
            "--pipeline-path",
            elsewhere.path().join("p.ts").to_str().unwrap(),
            "--assets-path",
            assets.to_str().unwrap(),
            "--skip-check",
        ],
    );
    assert_success(&output);
    assert!(
        !stderr(&output).contains("Type-checking"),
        "{}",
        stderr(&output)
    );
    assert!(elsewhere.path().join(".divvun-rt/mod.ts").is_file());
}

// [spec:drt:req:cli.bundle+1/test]
#[test]
fn bundle_refuses_a_pipeline_deno_refuses() {
    let dir = tempfile::tempdir().unwrap();
    project(
        dir.path(),
        &format!("{PIPELINES}\nconst n: number = \"viessu\";\n"),
    );

    let output = bundle(dir.path(), &[]);
    assert_failure(&output);
    assert!(
        stderr(&output).contains("TypeScript type checking failed"),
        "{}",
        stderr(&output)
    );
    assert!(!dir.path().join("bundle.drb").exists());

    assert_success(&bundle(dir.path(), &["--skip-check"]));
    assert!(dir.path().join("bundle.drb").is_file());
}

// [spec:drt:req:cli.bundle.dev/test]
#[test]
fn bundle_leaves_dev_pipelines_out() {
    let dir = tempfile::tempdir().unwrap();
    project(dir.path(), PIPELINES);
    let output = bundle(dir.path(), &["--skip-check"]);
    assert_success(&output);
    assert!(
        stderr(&output).contains("1 dev pipeline(s): local-test"),
        "{}",
        stderr(&output)
    );
    let (_, definition) = open(&dir.path().join("bundle.drb"));
    let names = definition["pipelines"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(names, ["main-one", "second-one"]);

    let dev_default = PIPELINES
        .replace("function mainOne", "function mainOne_dev")
        .replace("localTest_dev", "zOne");
    project(dir.path(), &dev_default);
    assert_success(&bundle(dir.path(), &["--skip-check"]));
    let (_, definition) = open(&dir.path().join("bundle.drb"));
    assert_eq!(definition["default"], "second-one");

    let all_dev = PIPELINES
        .replace("function mainOne", "function mainOne_dev")
        .replace("function secondOne", "function secondOne_dev");
    project(dir.path(), &all_dev);
    let output = bundle(dir.path(), &["--skip-check"]);
    assert_failure(&output);
    assert!(
        stderr(&output).contains("all pipelines are marked as dev-only"),
        "{}",
        stderr(&output)
    );
}

// [spec:drt:req:cli.bundle.missing-assets/test]
#[test]
fn bundle_lists_the_missing_assets() {
    let dir = tempfile::tempdir().unwrap();
    project(dir.path(), PIPELINES);
    std::fs::remove_file(dir.path().join("assets/tokeniser.pmhfst")).unwrap();
    std::fs::remove_file(dir.path().join("assets/sub/other.pmhfst")).unwrap();

    let output = bundle(dir.path(), &["--skip-check"]);
    assert_failure(&output);
    // The error's lines are wrapped to the width of a terminal.
    let error = stderr(&output)
        .split_whitespace()
        .filter(|word| *word != "│")
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        error.contains(
            "Missing assets: ./assets/tokeniser.pmhfst, ./assets/sub/other.pmhfst. Please check the asset paths."
        ),
        "{error}"
    );
    assert!(!dir.path().join("bundle.drb").exists());
}

// [spec:drt:req:cli.bundle.attributes/test]
#[test]
fn bundle_options_become_archive_attributes() {
    let dir = tempfile::tempdir().unwrap();
    project(dir.path(), PIPELINES);
    let output = bundle(
        dir.path(),
        &[
            "--skip-check",
            "--type",
            "grammar",
            "--name",
            "Viessu",
            "--vers",
            "1.2.3",
            "--locales",
            " se-NO, ,se-SE,",
        ],
    );
    assert_success(&output);

    let (reader, _) = open(&dir.path().join("bundle.drb"));
    let attr = |name: &str| {
        reader
            .metadata()
            .file_attr(name)
            .map(|value| String::from_utf8(value.to_vec()).unwrap())
    };
    assert_eq!(attr("drb.type").as_deref(), Some("grammar"));
    assert_eq!(attr("drb.name").as_deref(), Some("Viessu"));
    assert_eq!(attr("drb.version").as_deref(), Some("1.2.3"));
    assert_eq!(attr("drb.locales").as_deref(), Some("se-NO,se-SE"));

    assert_success(&bundle(dir.path(), &["--skip-check"]));
    let (reader, _) = open(&dir.path().join("bundle.drb"));
    assert_eq!(reader.metadata().file_attr("drb.type"), None);
}

/// The lines `list` prints for the pipeline at `path`.
fn list(path: &Path) -> String {
    let output = runtime().arg("list").arg(path).output().unwrap();
    assert_success(&output);
    stderr(&output)
}

// [spec:drt:sem:cli.list+1/test]
#[test]
fn list_marks_the_default_and_dev_pipelines() {
    let dir = tempfile::tempdir().unwrap();
    project(dir.path(), PIPELINES);
    let listed = list(dir.path());
    for line in [
        "Pipelines 3 available",
        "• main-one (default)",
        "• local-test (dev)",
        "• second-one\n",
    ] {
        assert!(listed.contains(line), "{line}: {listed}");
    }
    assert!(!listed.contains("Note:"), "{listed}");
    assert!(dir.path().join(".divvun-rt/mod.ts").is_file());
    assert!(!dir.path().join("pipeline.json").exists());

    let output = bundle(
        dir.path(),
        &[
            "--skip-check",
            "--type",
            "grammar",
            "--name",
            "Viessu",
            "--vers",
            "1.2.3",
            "--locales",
            "se-NO,se-SE",
        ],
    );
    assert_success(&output);
    let listed = list(&dir.path().join("bundle.drb"));
    for line in [
        "Note: .drb is a production bundle; dev pipelines are not present",
        "Type grammar",
        "Name Viessu",
        "Version 1.2.3",
        "Locales se-NO,se-SE",
        "Pipelines 2 available",
        "• main-one (default)",
    ] {
        assert!(listed.contains(line), "{line}: {listed}");
    }
    assert!(!listed.contains("local-test"), "{listed}");
}

// [spec:drt:def:cli.ast+1/test]
#[test]
fn dump_ast_gives_each_named_function_a_pipeline() {
    let dir = tempfile::tempdir().unwrap();
    project(dir.path(), PIPELINES);
    std::fs::create_dir_all(dir.path().join(".divvun-rt")).unwrap();
    std::fs::write(dir.path().join(".divvun-rt/example.ts"), "stale").unwrap();

    let output = runtime().arg("dump-ast").arg(dir.path()).output().unwrap();
    assert_success(&output);
    let definition: Value = serde_json::from_str(&stdout(&output)).unwrap();

    assert_eq!(definition["version"], 1);
    assert_eq!(definition["default"], "main-one");
    let pipelines = definition["pipelines"].as_object().unwrap();
    let names = pipelines.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names, ["main-one", "local-test", "second-one"]);
    let local = &pipelines["local-test"];
    assert_eq!(local["dev"], true);
    assert_eq!(
        local["entry"],
        json!({ "type": "entry", "value_type": "string" })
    );
    assert_eq!(local["output"], json!({ "type": "ref", "ref": "loud" }));
    let commands = |name: &str| {
        pipelines[name]["commands"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(commands("main-one"), ["rev"]);
    assert_eq!(commands("local-test"), ["loud"]);
    assert_eq!(commands("second-one"), ["tok", "again", "rev", "up"]);
    let second = &pipelines["second-one"];
    assert_eq!(second["dev"], false);
    assert_eq!(
        second["commands"]["again"]["input"],
        json!({ "type": "ref", "ref": "tok" })
    );
    let example = std::fs::read_to_string(dir.path().join(".divvun-rt/example.ts")).unwrap();
    assert!(example.contains("export function reverse"), "{example}");
}

// [spec:drt:def:cli.ast+1/test]
#[test]
fn dump_ast_defaults_to_the_first_pipeline() {
    let dir = tempfile::tempdir().unwrap();
    let source = PIPELINES.replace("export default function", "export function");
    project(dir.path(), &source);
    let output = runtime().arg("dump-ast").arg(dir.path()).output().unwrap();
    assert_success(&output);
    let definition: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(definition["default"], "local-test");

    std::fs::write(
        dir.path().join("pipeline.ts"),
        "export const notAPipeline = 1;\n",
    )
    .unwrap();
    let output = runtime().arg("dump-ast").arg(dir.path()).output().unwrap();
    assert_failure(&output);
    assert!(
        stderr(&output).contains("No pipeline functions found!"),
        "{}",
        stderr(&output)
    );
}

// [spec:drt:req:cli.sync+1/test]
#[test]
fn sync_writes_bindings_and_keeps_what_is_right() {
    let dir = tempfile::tempdir().unwrap();
    let output = runtime()
        .arg("sync")
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_success(&output);
    let bindings = dir.path().join(".divvun-rt");
    let example = bindings.join("example.ts");
    assert!(
        std::fs::read_to_string(&example)
            .unwrap()
            .contains("export function reverse")
    );

    let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    std::fs::File::options()
        .write(true)
        .open(&example)
        .unwrap()
        .set_modified(long_ago)
        .unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let output = runtime()
        .arg("sync")
        .arg(dir.path())
        .current_dir(elsewhere.path())
        .output()
        .unwrap();
    assert_success(&output);
    assert_eq!(
        std::fs::metadata(&example).unwrap().modified().unwrap(),
        long_ago
    );
    assert!(!elsewhere.path().join(".divvun-rt").exists());

    let no_deno = tempfile::tempdir().unwrap();
    let output = runtime()
        .arg("sync")
        .arg(no_deno.path())
        .env("PATH", no_deno.path())
        .output()
        .unwrap();
    assert_failure(&output);
    assert!(
        stderr(&output).contains("Deno is not installed or not in PATH"),
        "{}",
        stderr(&output)
    );
    assert!(no_deno.path().join(".divvun-rt/mod.ts").is_file());
}

// [spec:drt:req:cli.sync+1/test]
#[test]
fn init_writes_an_example_that_reverses_then_shouts() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("pipeline.ts"), "an old pipeline").unwrap();

    let output = runtime().arg("init").arg(dir.path()).output().unwrap();
    assert_success(&output);
    assert!(dir.path().join(".divvun-rt/mod.ts").is_file());

    let output = support::run_with_input(
        runtime().arg("run").arg("--path").arg(dir.path()),
        b"viessu",
    );
    assert_success(&output);
    assert_eq!(stdout(&output), "USSEIV\n");
}
