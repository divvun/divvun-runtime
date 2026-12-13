//! `run` given each type of entry, its input piped in.

mod support {
    pub mod cli;
    pub mod definitions;
    pub mod input;
    pub mod piped;
}

use std::path::Path;

use divvun_runtime_cli::{cli::RunArgs, command::run::run};
use serde_json::{Value, json};
use support::cli::{called, ran, runtime, shell, text};
use support::definitions::{echoing, write_pipeline};
use support::input::run_with_input;
use support::piped::piped;

/// `run`'s arguments for the pipeline in `dir`, writing what it gives to
/// `written`.
fn args(dir: &Path, written: &Path) -> RunArgs {
    RunArgs {
        path: Some(dir.into()),
        input: None,
        config: Vec::new(),
        output_path: Some(written.into()),
        command: None,
        skip_check: false,
        pipeline: None,
        break_after: None,
    }
}

/// A directory holding a pipeline that gives back what its entry, of type
/// `entry`, takes, and the path `run` is to write what it gives to.
fn echo(entry: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    write_pipeline(dir.path(), &echoing(entry));
    let written = dir.path().join("output");
    (dir, written)
}

/// What `run` wrote to `path`: its text, its bytes when they are not text,
/// or null.
fn written(path: &Path) -> Value {
    match std::fs::read(path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => text.into(),
            Err(bytes) => bytes.into_bytes().into(),
        },
        Err(_) => Value::Null,
    }
}

/// Runs `input` through the pipeline in `dir` as a process, giving what it
/// printed and what it wrote.
fn piped_in(dir: &Path, written_to: &Path, input: &[u8]) -> Value {
    let mut command = runtime();
    command
        .arg("run")
        .arg("--path")
        .arg(dir)
        .arg("--output-path")
        .arg(written_to);
    let mut seen = ran(&run_with_input(&mut command, input));
    seen["written"] = written(written_to);
    seen
}

/// Whether `seen` failed, wrote nothing, and said `said`, as a process
/// (`stderr`) or as a call (`error`).
fn refused(seen: &Value, said: &str) -> bool {
    let error = [&seen["stderr"], &seen["error"]].map(text).concat();
    seen["success"] != true && seen["written"].is_null() && error.contains(said)
}

fn takes_text_and_refuses_what_is_not_utf8(seen: Value) -> Result<(), String> {
    let wrote_it = |seen: &Value| seen["success"] == true && seen["written"] == "viessu\n";
    let both = |key: &str, check: &dyn Fn(&Value) -> bool| {
        check(&seen["process"][key]) && check(&seen["called"][key])
    };
    if both("text", &wrote_it) && both("not_text", &|seen| refused(seen, "not UTF-8")) {
        Ok(())
    } else {
        Err(format!("a string entry took {seen:#}"))
    }
}

// [spec:drt:req:cli.run.entry-type/test]
// [spec:drt:req:cli.run.stdin/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_string_entry_takes_the_input_as_text() -> Result<(), String> {
    async fn step() -> Value {
        let mut seen = json!({});
        for (key, input) in [("text", &b"viessu\n"[..]), ("not_text", &[0xff, 0xfe])] {
            let (dir, to) = echo("string");
            seen["process"][key] = piped_in(dir.path(), &to, input);
            let (dir, to) = echo("string");
            let (mut shell, printed) = shell();
            let result = run(&mut shell, args(dir.path(), &to), piped(input)).await;
            seen["called"][key] = called(result, &printed);
            seen["called"][key]["written"] = written(&to);
        }
        seen
    }
    takes_text_and_refuses_what_is_not_utf8(step().await)
}

fn takes_the_bytes_as_they_are(seen: Value) -> Result<(), String> {
    let input = json!([0xff, 0x00, b'a', 0xfe, b'\n']);
    let wrote_it = |seen: &Value| seen["success"] == true && seen["written"] == input;
    if wrote_it(&seen["process"]) && wrote_it(&seen["called"]) {
        Ok(())
    } else {
        Err(format!("a bytes entry took {seen:#}"))
    }
}

// [spec:drt:req:cli.run.entry-type/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_bytes_entry_takes_the_input_undecoded() -> Result<(), String> {
    async fn step() -> Value {
        let input = [0xff, 0x00, b'a', 0xfe, b'\n'];
        let (dir, to) = echo("bytes");
        let process = piped_in(dir.path(), &to, &input);
        let (dir, to) = echo("bytes");
        let (mut shell, printed) = shell();
        let result = run(&mut shell, args(dir.path(), &to), piped(&input)).await;
        let mut called = called(result, &printed);
        called["written"] = written(&to);
        json!({ "process": process, "called": called })
    }
    takes_the_bytes_as_they_are(step().await)
}

fn takes_json_and_refuses_what_is_not(seen: Value) -> Result<(), String> {
    let expected = json!({ "viessu": [1, "dat"] });
    let wrote_it = |seen: &Value| {
        let json = serde_json::from_str::<Value>(text(&seen["written"]));
        seen["success"] == true && json.is_ok_and(|json| json == expected)
    };
    let both = |key: &str, check: &dyn Fn(&Value) -> bool| {
        check(&seen["process"][key]) && check(&seen["called"][key])
    };
    if both("json", &wrote_it) && both("not_json", &|seen| refused(seen, "the input is not JSON")) {
        Ok(())
    } else {
        Err(format!("a JSON entry took {seen:#}"))
    }
}

// [spec:drt:req:cli.run.entry-type/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_json_entry_takes_the_input_as_json() -> Result<(), String> {
    async fn step() -> Value {
        let mut seen = json!({});
        for (key, input) in [
            ("json", &br#"{ "viessu": [1, "dat"] }"#[..]),
            ("not_json", b"viessu"),
        ] {
            let (dir, to) = echo("json");
            seen["process"][key] = piped_in(dir.path(), &to, input);
            let (dir, to) = echo("json");
            let (mut shell, printed) = shell();
            let result = run(&mut shell, args(dir.path(), &to), piped(input)).await;
            seen["called"][key] = called(result, &printed);
            seen["called"][key]["written"] = written(&to);
        }
        seen
    }
    takes_json_and_refuses_what_is_not(step().await)
}
