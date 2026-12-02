use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::Duration;

const PIPELINE: &str = r#"
import { Command, StringEntry } from "./.divvun-rt/mod.ts";
import * as example from "./.divvun-rt/example.ts";
import { reverseInput } from "./helper.ts";

export default function reverse(entry: StringEntry): Command {
    return reverseInput ? example.reverse(entry) : example.upper(entry);
}

export function uppercase_dev(entry: StringEntry): Command {
    return example.upper(entry);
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

#[test]
fn concurrent_runs_use_fresh_asts_without_touching_working_directory() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    fixture(dir.path());
    fs::write(dir.path().join("pipeline.json"), "stale").unwrap();
    fs::write(cwd.path().join("pipeline.json"), "sentinel").unwrap();

    let mut children = Vec::new();
    for i in 0..6 {
        let input = format!("text{i}");
        let name = if i % 2 == 0 { None } else { Some("uppercase") };
        let expected = if name.is_some() {
            input.to_uppercase()
        } else {
            input.chars().rev().collect()
        };
        children.push((spawn_run(dir.path(), cwd.path(), name, &input), expected));
    }
    let sync = runtime()
        .arg("sync")
        .arg(dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let dump = runtime()
        .arg("dump-ast")
        .arg(dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    for (child, expected) in children {
        let output = child.wait_with_output().unwrap();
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

#[test]
fn preparation_lock_blocks_sync_and_is_released_after_failure() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.path().join(".divvun-rt.lock"))
        .unwrap();
    lock.lock().unwrap();
    let mut child = runtime()
        .arg("sync")
        .arg(dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(250));
    assert!(child.try_wait().unwrap().is_none());
    assert!(!dir.path().join(".divvun-rt").exists());
    drop(lock);
    assert_success(&child.wait_with_output().unwrap());

    fs::write(dir.path().join("pipeline.ts"), "not valid TypeScript !").unwrap();
    let failure = spawn_run(dir.path(), dir.path(), None, "test")
        .wait_with_output()
        .unwrap();
    assert!(!failure.status.success());
    fixture(dir.path());
    let output = spawn_run(dir.path(), dir.path(), None, "hello")
        .wait_with_output()
        .unwrap();
    assert_success(&output);
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "olleh");
}

#[cfg(unix)]
#[test]
fn dump_ast_uses_real_pipeline_directory_for_symlinked_file() {
    let source = tempfile::tempdir().unwrap();
    let alias = tempfile::tempdir().unwrap();
    fixture(source.path());
    std::os::unix::fs::symlink(
        source.path().join("pipeline.ts"),
        alias.path().join("pipeline.ts"),
    )
    .unwrap();

    let output = runtime()
        .arg("dump-ast")
        .arg(alias.path())
        .output()
        .unwrap();
    assert_success(&output);
    assert!(source.path().join(".divvun-rt/mod.ts").is_file());
    assert!(!alias.path().join(".divvun-rt").exists());
}
