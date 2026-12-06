//! Several `divvun-runtime` processes using one TypeScript pipeline at once,
//! as grammar checker authors run them.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};

const PIPELINE: &str = r#"
import { Command, StringEntry } from "./.divvun-rt/mod.ts";
import * as example from "./.divvun-rt/example.ts";
import { reverseInput } from "./helper.ts";

export default function reverse(entry: StringEntry): Command {
    return reverseInput ? example.reverse("rev", entry) : example.upper("up", entry);
}

export function uppercase_dev(entry: StringEntry): Command {
    return example.upper("up", entry);
}
"#;

fn runtime() -> Command {
    Command::new(env!("CARGO_BIN_EXE_divvun-runtime"))
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "status: {}, stdout: {}, stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn fixture(dir: &Path) {
    fs::write(dir.join("pipeline.ts"), PIPELINE).unwrap();
    fs::write(dir.join("helper.ts"), "export const reverseInput = true;").unwrap();
}

fn spawn_run(dir: &Path, cwd: &Path, pipeline: Option<&str>, input: &str) -> Child {
    let mut command = runtime();
    command.arg("run").arg("--path").arg(dir).current_dir(cwd);
    if let Some(name) = pipeline {
        command.arg("--pipeline").arg(name);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child
}

fn spawn(subcommand: &str, dir: &Path) -> Child {
    runtime()
        .arg(subcommand)
        .arg(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

// [spec:drt:req:cli.concurrent/test]
// [spec:drt:req:cli.pipeline-json+1/test]
#[test]
fn concurrent_runs_sync_and_dump_ast_all_succeed() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    fixture(dir.path());
    fs::write(dir.path().join("pipeline.json"), "stale").unwrap();
    fs::write(cwd.path().join("pipeline.json"), "sentinel").unwrap();

    let mut runs = Vec::new();
    for i in 0..6 {
        let input = format!("text{i}");
        let name = if i % 2 == 0 { None } else { Some("uppercase") };
        let expected = if name.is_some() {
            input.to_uppercase()
        } else {
            input.chars().rev().collect()
        };
        runs.push((spawn_run(dir.path(), cwd.path(), name, &input), expected));
    }
    let sync = spawn("sync", dir.path());
    let dump = spawn("dump-ast", dir.path());

    for (run, expected) in runs {
        let output = run.wait_with_output().unwrap();
        assert_success(&output);
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
    }
    assert_success(&sync.wait_with_output().unwrap());
    assert_success(&dump.wait_with_output().unwrap());
    assert_eq!(
        fs::read_to_string(cwd.path().join("pipeline.json")).unwrap(),
        "sentinel"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("pipeline.json")).unwrap(),
        "stale"
    );
}

// [spec:drt:req:cli.pipeline-json+1/test]
// [spec:drt:def:cli.ast+1/test]
#[cfg(unix)]
#[test]
fn a_linked_pipeline_uses_its_real_directory() {
    let source = tempfile::tempdir().unwrap();
    let alias = tempfile::tempdir().unwrap();
    fixture(source.path());
    std::os::unix::fs::symlink(
        source.path().join("pipeline.ts"),
        alias.path().join("pipeline.ts"),
    )
    .unwrap();

    assert_success(&spawn("dump-ast", alias.path()).wait_with_output().unwrap());
    let run = spawn_run(alias.path(), alias.path(), None, "hello");
    let output = run.wait_with_output().unwrap();
    assert_success(&output);
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "olleh");
    assert!(source.path().join(".divvun-rt/mod.ts").is_file());
    assert!(!alias.path().join(".divvun-rt").exists());
}
