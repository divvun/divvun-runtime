//! The subcommands for TypeScript pipelines: `sync` and `init`, which write
//! what a pipeline is written with; `bundle`, which packages one as a `.drb`;
//! `list`, which shows a bundle's pipelines; and `dump-ast`, which prints a
//! pipeline's definition.

mod support {
    pub mod cli;
    pub mod input;
}

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use box_format::{BoxFileReader, BoxPath};
use divvun_runtime_cli::{
    cli::{BundleArgs, DebugDumpAstArgs, InitArgs, ListArgs, SyncArgs},
    command::{bundle::bundle, init::init, list::list, run::dump_ast, sync::sync},
};
use serde_json::{Value, json};
use support::cli::{called, ran, runtime, shell, text};
use support::input::run_with_input;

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

fn bundle_binary(dir: &Path, args: &[&str]) -> Value {
    let output = runtime()
        .arg("bundle")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    ran(&output)
}

/// `bundle`'s arguments when none is given but `--skip-check`, as `skip_check`
/// says.
fn bundle_args(skip_check: bool) -> BundleArgs {
    BundleArgs {
        assets_path: None,
        pipeline_path: None,
        skip_check,
        r#type: None,
        name: None,
        vers: None,
        locales: None,
    }
}

/// `bundle` reads and writes the current directory, which every test in
/// this process shares, and the Deno a command runs starts in it; holding
/// this keeps it the one a test chose, and one that exists. A process a test
/// starts is given its own.
static CURRENT_DIR: Mutex<()> = Mutex::new(());

/// The current directory, made `dir` until this is dropped.
struct InDir {
    previous: PathBuf,
    _lock: MutexGuard<'static, ()>,
}

fn in_dir(dir: &Path) -> InDir {
    let _lock = CURRENT_DIR.lock().unwrap_or_else(PoisonError::into_inner);
    let previous = std::env::current_dir().unwrap();
    std::env::set_current_dir(dir).unwrap();
    InDir { previous, _lock }
}

impl Drop for InDir {
    fn drop(&mut self) {
        std::env::set_current_dir(&self.previous).unwrap();
    }
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Runtime::new().unwrap().block_on(future)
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

/// What `bundle` wrote to `dir`: the files of its archive, the definition's
/// default, and its archive attributes; null when it wrote none.
fn bundled(dir: &Path) -> Value {
    let drb = dir.join("bundle.drb");
    if !drb.exists() {
        return Value::Null;
    }
    let (reader, definition) = open(&drb);
    let attribute = |name: &str| {
        let value = reader.metadata().file_attr(name);
        value.map(|value| String::from_utf8(value.to_vec()).unwrap())
    };
    let pipelines = definition["pipelines"].as_object();
    json!({
        "files": files(&reader),
        "default": definition["default"],
        "pipelines": pipelines.map(|pipelines| pipelines.keys().collect::<Vec<_>>()),
        "type": attribute("drb.type"),
        "name": attribute("drb.name"),
        "version": attribute("drb.version"),
        "locales": attribute("drb.locales"),
    })
}

/// What a run or call printed to standard error, or the error it gave.
fn said(seen: &Value) -> String {
    [&seen["stderr"], &seen["printed"], &seen["error"]]
        .map(text)
        .concat()
}

fn packages_the_pipeline_and_its_assets(seen: Value) -> Result<(), String> {
    let packaged = |run: &str, archive: &str| {
        let archive = &seen[archive];
        seen[run]["success"] == true
            && said(&seen[run]).contains("Type-checking")
            && archive["files"] == json!(["pipeline.json", "sub/other.pmhfst", "tokeniser.pmhfst"])
            && archive["default"] == "main-one"
    };
    let elsewhere = &seen["elsewhere"];
    if packaged("default", "default_archive")
        && seen["bindings"] == true
        && elsewhere["success"] == true
        && !said(elsewhere).contains("Type-checking")
        && seen["elsewhere_bindings"] == true
        && packaged("called", "called_archive")
    {
        Ok(())
    } else {
        Err(format!("bundle gave {seen:#}"))
    }
}

// [spec:drt:req:cli.bundle+1/test]
#[test]
fn bundle_packages_the_pipeline_and_its_assets() -> Result<(), String> {
    fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        project(dir.path(), PIPELINES);
        std::fs::write(dir.path().join("bundle.drb"), "an old bundle").unwrap();
        let default = bundle_binary(dir.path(), &[]);
        let default_archive = bundled(dir.path());

        let elsewhere = tempfile::tempdir().unwrap();
        std::fs::write(elsewhere.path().join("p.ts"), PIPELINES).unwrap();
        let assets = elsewhere.path().join("models");
        std::fs::create_dir_all(assets.join("sub")).unwrap();
        std::fs::write(assets.join("tokeniser.pmhfst"), "tokeniser").unwrap();
        std::fs::write(assets.join("sub/other.pmhfst"), "other").unwrap();
        let pipeline = elsewhere.path().join("p.ts");
        let args = [
            "--pipeline-path",
            pipeline.to_str().unwrap(),
            "--assets-path",
            assets.to_str().unwrap(),
            "--skip-check",
        ];
        let elsewhere_run = bundle_binary(dir.path(), &args);

        let called_dir = tempfile::tempdir().unwrap();
        project(called_dir.path(), PIPELINES);
        std::fs::write(called_dir.path().join("bundle.drb"), "an old bundle").unwrap();
        let (mut shell, printed) = shell();
        let in_called_dir = in_dir(called_dir.path());
        let result = block_on(bundle(&mut shell, bundle_args(false)));
        drop(in_called_dir);
        json!({
            "default": default,
            "default_archive": default_archive,
            "bindings": dir.path().join(".divvun-rt/mod.ts").is_file(),
            "elsewhere": elsewhere_run,
            "elsewhere_bindings": elsewhere.path().join(".divvun-rt/mod.ts").is_file(),
            "called": called(result, &printed),
            "called_archive": bundled(called_dir.path()),
        })
    }
    packages_the_pipeline_and_its_assets(step())
}

fn bundles_only_unchecked(seen: Value) -> Result<(), String> {
    let refused = |run: &Value| {
        run["success"] == false && said(run).contains("TypeScript type checking failed")
    };
    if refused(&seen["called"])
        && refused(&seen["checked"])
        && seen["checked_archive"].is_null()
        && seen["unchecked"]["success"] == true
        && seen["unchecked_archive"]["default"] == "main-one"
    {
        Ok(())
    } else {
        Err(format!("bundle gave {seen:#}"))
    }
}

// [spec:drt:req:cli.bundle+1/test]
#[test]
fn bundle_refuses_a_pipeline_deno_refuses() -> Result<(), String> {
    fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        project(
            dir.path(),
            &format!("{PIPELINES}\nconst n: number = \"viessu\";\n"),
        );

        let (mut shell, printed) = shell();
        let in_project = in_dir(dir.path());
        let result = block_on(bundle(&mut shell, bundle_args(false)));
        drop(in_project);
        let called = called(result, &printed);
        let checked = bundle_binary(dir.path(), &[]);
        let checked_archive = bundled(dir.path());
        let unchecked = bundle_binary(dir.path(), &["--skip-check"]);
        json!({
            "called": called,
            "checked": checked,
            "checked_archive": checked_archive,
            "unchecked": unchecked,
            "unchecked_archive": bundled(dir.path()),
        })
    }
    bundles_only_unchecked(step())
}

fn leaves_out_the_dev_pipelines(seen: Value) -> Result<(), String> {
    let both = |check: &dyn Fn(&Value) -> bool| {
        seen.as_array()
            .is_some_and(|runs| runs.len() == 2 && runs.iter().all(check))
    };
    let skipped = |run: &Value| {
        run["one_dev"]["success"] == true
            && said(&run["one_dev"]).contains("1 dev pipeline(s): local-test")
            && run["one_dev_archive"]["pipelines"] == json!(["main-one", "second-one"])
    };
    let defaulted = |run: &Value| {
        run["dev_default"]["success"] == true
            && run["dev_default_archive"]["default"] == "second-one"
    };
    let refused = |run: &Value| {
        run["all_dev"]["success"] == false
            && said(&run["all_dev"]).contains("all pipelines are marked as dev-only")
    };
    if both(&skipped) && both(&defaulted) && both(&refused) {
        Ok(())
    } else {
        Err(format!("bundle gave {seen:#}"))
    }
}

// [spec:drt:req:cli.bundle.dev/test]
#[test]
fn bundle_leaves_dev_pipelines_out() -> Result<(), String> {
    fn step() -> Value {
        let dev_default = PIPELINES
            .replace("function mainOne", "function mainOne_dev")
            .replace("localTest_dev", "zOne");
        let all_dev = PIPELINES
            .replace("function mainOne", "function mainOne_dev")
            .replace("function secondOne", "function secondOne_dev");
        let sources = [
            ("one_dev", PIPELINES),
            ("dev_default", &dev_default),
            ("all_dev", &all_dev),
        ];
        let (mut binary, mut in_process) = (json!({}), json!({}));
        for (name, source) in sources {
            let dir = tempfile::tempdir().unwrap();
            project(dir.path(), source);
            binary[name] = bundle_binary(dir.path(), &["--skip-check"]);
            binary[format!("{name}_archive")] = bundled(dir.path());

            let dir = tempfile::tempdir().unwrap();
            project(dir.path(), source);
            let (mut shell, printed) = shell();
            let in_project = in_dir(dir.path());
            let result = block_on(bundle(&mut shell, bundle_args(true)));
            drop(in_project);
            in_process[name] = called(result, &printed);
            in_process[format!("{name}_archive")] = bundled(dir.path());
        }
        json!([binary, in_process])
    }
    leaves_out_the_dev_pipelines(step())
}

fn lists_the_missing_assets(seen: Value) -> Result<(), String> {
    let missing = "Missing assets: ./assets/tokeniser.pmhfst, ./assets/sub/other.pmhfst. \
                   Please check the asset paths.";
    let refused = |run: &Value| {
        // The error's lines are wrapped to the width of a terminal.
        let error = said(run);
        let words = error.split_whitespace().filter(|word| *word != "│");
        run["success"] == false && words.collect::<Vec<_>>().join(" ").contains(missing)
    };
    if refused(&seen["binary"])
        && seen["binary_archive"].is_null()
        && refused(&seen["called"])
        && seen["called_archive"].is_null()
    {
        Ok(())
    } else {
        Err(format!("bundle gave {seen:#}"))
    }
}

// [spec:drt:req:cli.bundle.missing-assets/test]
#[test]
fn bundle_lists_the_missing_assets() -> Result<(), String> {
    fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        project(dir.path(), PIPELINES);
        std::fs::remove_file(dir.path().join("assets/tokeniser.pmhfst")).unwrap();
        std::fs::remove_file(dir.path().join("assets/sub/other.pmhfst")).unwrap();

        let binary = bundle_binary(dir.path(), &["--skip-check"]);
        let binary_archive = bundled(dir.path());
        let (mut shell, printed) = shell();
        let in_project = in_dir(dir.path());
        let result = block_on(bundle(&mut shell, bundle_args(true)));
        drop(in_project);
        json!({
            "binary": binary,
            "binary_archive": binary_archive,
            "called": called(result, &printed),
            "called_archive": bundled(dir.path()),
        })
    }
    lists_the_missing_assets(step())
}

fn sets_the_attributes_it_was_given(seen: Value) -> Result<(), String> {
    let attributes = |archive: &Value| {
        let named = ["type", "name", "version", "locales"].map(|name| archive[name].clone());
        Value::from(Vec::from(named))
    };
    let given = json!(["grammar", "Viessu", "1.2.3", "se-NO,se-SE"]);
    if seen["given"]["success"] == true
        && attributes(&seen["given_archive"]) == given
        && seen["plain"]["success"] == true
        && seen["plain_archive"]["type"].is_null()
        && seen["called"]["success"] == true
        && attributes(&seen["called_archive"]) == given
    {
        Ok(())
    } else {
        Err(format!("bundle gave {seen:#}"))
    }
}

// [spec:drt:req:cli.bundle.attributes/test]
#[test]
fn bundle_options_become_archive_attributes() -> Result<(), String> {
    fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        project(dir.path(), PIPELINES);
        let options = [
            "--skip-check",
            "--type",
            "grammar",
            "--name",
            "Viessu",
            "--vers",
            "1.2.3",
            "--locales",
            " se-NO, ,se-SE,",
        ];
        let given = bundle_binary(dir.path(), &options);
        let given_archive = bundled(dir.path());
        let plain = bundle_binary(dir.path(), &["--skip-check"]);
        let plain_archive = bundled(dir.path());

        let (mut shell, printed) = shell();
        let args = BundleArgs {
            r#type: Some(options[2].into()),
            name: Some(options[4].into()),
            vers: Some(options[6].into()),
            locales: Some(options[8].into()),
            ..bundle_args(true)
        };
        let in_project = in_dir(dir.path());
        let result = block_on(bundle(&mut shell, args));
        drop(in_project);
        json!({
            "given": given,
            "given_archive": given_archive,
            "plain": plain,
            "plain_archive": plain_archive,
            "called": called(result, &printed),
            "called_archive": bundled(dir.path()),
        })
    }
    sets_the_attributes_it_was_given(step())
}

/// What `list` prints for the pipeline at `path`, run as a process.
fn listed_by_binary(path: &Path) -> Value {
    let mut command = runtime();
    command
        .arg("list")
        .arg(path)
        .current_dir(std::env::temp_dir());
    ran(&command.output().unwrap())
}

fn marks_the_default_and_dev_pipelines(seen: Value) -> Result<(), String> {
    let source_lines = [
        "Pipelines 3 available",
        "• main-one (default)",
        "• local-test (dev)",
        "• second-one\n",
    ];
    let archive_lines = [
        "Note: .drb is a production bundle; dev pipelines are not present",
        "Type grammar",
        "Name Viessu",
        "Version 1.2.3",
        "Locales se-NO,se-SE",
        "Pipelines 2 available",
        "• main-one (default)",
    ];
    let lists = |run: &str, lines: &[&str]| {
        let listed = said(&seen[run]);
        seen[run]["success"] == true && lines.iter().all(|line| listed.contains(line))
    };
    let source = ["source", "called_source"];
    let archive = ["archive", "called_archive"];
    if source.iter().all(|run| lists(run, &source_lines))
        && source.iter().all(|run| !said(&seen[run]).contains("Note:"))
        && seen["bindings"] == true
        && seen["pipeline_json"] == false
        && seen["bundled"]["success"] == true
        && archive.iter().all(|run| lists(run, &archive_lines))
        && archive
            .iter()
            .all(|run| !said(&seen[run]).contains("local-test"))
    {
        Ok(())
    } else {
        Err(format!("list gave {seen:#}"))
    }
}

// [spec:drt:sem:cli.list+1/test]
#[test]
fn list_marks_the_default_and_dev_pipelines() -> Result<(), String> {
    fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        project(dir.path(), PIPELINES);
        let mut seen = json!({ "source": listed_by_binary(dir.path()) });
        seen["bindings"] = dir.path().join(".divvun-rt/mod.ts").is_file().into();
        seen["pipeline_json"] = dir.path().join("pipeline.json").exists().into();
        let options = [
            "--skip-check",
            "--type",
            "grammar",
            "--name",
            "Viessu",
            "--vers",
            "1.2.3",
            "--locales",
            "se-NO,se-SE",
        ];
        seen["bundled"] = bundle_binary(dir.path(), &options);
        let drb = dir.path().join("bundle.drb");
        seen["archive"] = listed_by_binary(&drb);

        for (key, path) in [("called_source", dir.path()), ("called_archive", &drb)] {
            let (mut shell, printed) = shell();
            let args = ListArgs {
                path: Some(path.into()),
            };
            let in_project = in_dir(dir.path());
            let result = block_on(list(&mut shell, args));
            drop(in_project);
            seen[key] = called(result, &printed);
        }
        seen
    }
    marks_the_default_and_dev_pipelines(step())
}

fn defines_the_pipelines(definition: &Value) -> bool {
    let pipelines = &definition["pipelines"];
    let commands = |name: &str| {
        let commands = pipelines[name]["commands"].as_object();
        commands.map(|commands| commands.keys().cloned().collect::<Vec<_>>())
    };
    let names = pipelines
        .as_object()
        .map(|p| p.keys().cloned().collect::<Vec<_>>());
    let local = &pipelines["local-test"];
    let second = &pipelines["second-one"];
    definition["version"] == 1
        && definition["default"] == "main-one"
        && names
            == Some(vec![
                "main-one".into(),
                "local-test".into(),
                "second-one".into(),
            ])
        && local["dev"] == true
        && local["entry"] == json!({ "type": "entry", "value_type": "string" })
        && local["output"] == json!({ "type": "ref", "ref": "loud" })
        && commands("main-one") == Some(vec!["rev".into()])
        && commands("local-test") == Some(vec!["loud".into()])
        && commands("second-one") == Some(["tok", "again", "rev", "up"].map(String::from).to_vec())
        && second["dev"] == false
        && second["commands"]["again"]["input"] == json!({ "type": "ref", "ref": "tok" })
}

fn gives_each_named_function_a_pipeline(seen: Value) -> Result<(), String> {
    let printed = |run: &str| serde_json::from_str::<Value>(text(&seen[run]));
    let defined =
        |run: &str| printed(run).is_ok_and(|definition| defines_the_pipelines(&definition));
    if seen["success"] == json!([true, true])
        && defined("binary")
        && defined("called")
        && text(&seen["example"]).contains("export function reverse")
    {
        Ok(())
    } else {
        Err(format!("dump-ast gave {seen:#}"))
    }
}

// [spec:drt:def:cli.ast+1/test]
#[test]
fn dump_ast_gives_each_named_function_a_pipeline() -> Result<(), String> {
    fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        project(dir.path(), PIPELINES);
        std::fs::create_dir_all(dir.path().join(".divvun-rt")).unwrap();
        std::fs::write(dir.path().join(".divvun-rt/example.ts"), "stale").unwrap();

        let mut command = runtime();
        command
            .arg("dump-ast")
            .arg(dir.path())
            .current_dir(dir.path());
        let output = command.output().unwrap();
        let binary = ran(&output);
        let (mut shell, printed) = shell();
        let args = DebugDumpAstArgs {
            path: dir.path().into(),
        };
        let in_project = in_dir(dir.path());
        let result = dump_ast(&mut shell, args);
        drop(in_project);
        let called = called(result, &printed);
        let example = std::fs::read_to_string(dir.path().join(".divvun-rt/example.ts")).unwrap();
        json!({
            "success": [binary["success"], called["success"]],
            "binary": binary["stdout"],
            "called": called["printed"],
            "example": example,
        })
    }
    gives_each_named_function_a_pipeline(step())
}

fn defaults_to_the_first_and_needs_one(seen: Value) -> Result<(), String> {
    let first = |run: &Value| {
        let definition = serde_json::from_str::<Value>(text(&run["printed"]));
        run["success"] == true && definition.is_ok_and(|d| d["default"] == "local-test")
    };
    let refused =
        |run: &Value| run["success"] == false && said(run).contains("No pipeline functions found!");
    let runs = seen.as_array();
    if runs.is_some_and(|runs| {
        runs.len() == 4
            && first(&runs[0])
            && first(&runs[1])
            && refused(&runs[2])
            && refused(&runs[3])
    }) {
        Ok(())
    } else {
        Err(format!("dump-ast gave {seen:#}"))
    }
}

// [spec:drt:def:cli.ast+1/test]
#[test]
fn dump_ast_defaults_to_the_first_pipeline() -> Result<(), String> {
    fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        let source = PIPELINES.replace("export default function", "export function");
        project(dir.path(), &source);
        let mut runs = Vec::new();
        for source in [None, Some("export const notAPipeline = 1;\n")] {
            if let Some(source) = source {
                std::fs::write(dir.path().join("pipeline.ts"), source).unwrap();
            }
            let mut command = runtime();
            command
                .arg("dump-ast")
                .arg(dir.path())
                .current_dir(dir.path());
            let output = command.output().unwrap();
            let mut binary = ran(&output);
            binary["printed"] = binary["stdout"].clone();
            runs.push(binary);
            let (mut shell, printed) = shell();
            let args = DebugDumpAstArgs {
                path: dir.path().into(),
            };
            let in_project = in_dir(dir.path());
            let result = dump_ast(&mut shell, args);
            drop(in_project);
            runs.push(called(result, &printed));
        }
        Value::from(runs)
    }
    defaults_to_the_first_and_needs_one(step())
}

fn writes_the_bindings_and_keeps_what_is_right(seen: Value) -> Result<(), String> {
    let long_ago = 1_000_000;
    let no_deno = &seen["no_deno"];
    if seen["here"]["success"] == true
        && text(&seen["example"]).contains("export function reverse")
        && seen["there"]["success"] == true
        && seen["called"]["success"] == true
        && seen["modified"] == json!([long_ago, long_ago])
        && seen["elsewhere_bindings"] == false
        && no_deno["success"] == false
        && said(no_deno).contains("Deno is not installed or not in PATH")
        && seen["no_deno_bindings"] == true
    {
        Ok(())
    } else {
        Err(format!("sync gave {seen:#}"))
    }
}

// [spec:drt:req:cli.sync+1/test]
#[test]
fn sync_writes_bindings_and_keeps_what_is_right() -> Result<(), String> {
    fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        let output = runtime()
            .arg("sync")
            .current_dir(dir.path())
            .output()
            .unwrap();
        let here = ran(&output);
        let example = dir.path().join(".divvun-rt/example.ts");
        let example_text = std::fs::read_to_string(&example).unwrap();
        let modified = || {
            let modified = std::fs::metadata(&example).unwrap().modified().unwrap();
            modified
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs()
        };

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
        let there = ran(&output);
        let modified_there = modified();
        let (mut shell, printed) = shell();
        let args = SyncArgs {
            path: Some(dir.path().into()),
        };
        let in_elsewhere = in_dir(elsewhere.path());
        let result = block_on(sync(&mut shell, args));
        drop(in_elsewhere);
        let called = called(result, &printed);

        let no_deno = tempfile::tempdir().unwrap();
        let output = runtime()
            .arg("sync")
            .arg(no_deno.path())
            .current_dir(no_deno.path())
            .env("PATH", no_deno.path())
            .output()
            .unwrap();
        json!({
            "here": here,
            "example": example_text,
            "there": there,
            "called": called,
            "modified": [modified_there, modified()],
            "elsewhere_bindings": elsewhere.path().join(".divvun-rt").exists(),
            "no_deno": ran(&output),
            "no_deno_bindings": no_deno.path().join(".divvun-rt/mod.ts").is_file(),
        })
    }
    writes_the_bindings_and_keeps_what_is_right(step())
}

fn writes_an_example_that_reverses_then_shouts(seen: Value) -> Result<(), String> {
    let initialised = |run: &str| {
        let seen = &seen[run];
        seen["init"]["success"] == true
            && seen["bindings"] == true
            && seen["run"]["success"] == true
            && seen["run"]["stdout"] == "USSEIV\n"
    };
    if initialised("binary") && initialised("called") {
        Ok(())
    } else {
        Err(format!("init gave {seen:#}"))
    }
}

// [spec:drt:req:cli.sync+1/test]
#[test]
fn init_writes_an_example_that_reverses_then_shouts() -> Result<(), String> {
    fn step() -> Value {
        let mut seen = json!({});
        for how in ["binary", "called"] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("pipeline.ts"), "an old pipeline").unwrap();
            seen[how]["init"] = if how == "binary" {
                let mut command = runtime();
                command.arg("init").arg(dir.path()).current_dir(dir.path());
                ran(&command.output().unwrap())
            } else {
                let (mut shell, printed) = shell();
                let args = InitArgs {
                    path: Some(dir.path().into()),
                };
                let in_project = in_dir(dir.path());
                let result = block_on(init(&mut shell, args));
                drop(in_project);
                called(result, &printed)
            };
            seen[how]["bindings"] = dir.path().join(".divvun-rt/mod.ts").is_file().into();
            let mut command = runtime();
            command.arg("run").arg("--path").arg(dir.path());
            command.current_dir(dir.path());
            seen[how]["run"] = ran(&run_with_input(&mut command, b"viessu"));
        }
        seen
    }
    writes_an_example_that_reverses_then_shouts(step())
}
