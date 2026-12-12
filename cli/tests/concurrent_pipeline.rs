//! Several `divvun-runtime` processes using one TypeScript pipeline at once,
//! as grammar checker authors run them.

mod support {
    pub mod cli;
}

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Child, Stdio};

use divvun_runtime_cli::{
    cli::DebugDumpAstArgs,
    command::{run::dump_ast, utils::typescript_definition},
};
use serde_json::{Value, json};
use support::cli::{called, ran, runtime, shell, text};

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

fn all_succeed_and_leave_pipeline_json(seen: Value) -> Result<(), String> {
    let gave = |run: &Value| {
        let input = text(&run["input"]);
        let expected = match run["pipeline"].as_str() {
            Some(_) => input.to_uppercase(),
            None => input.chars().rev().collect(),
        };
        run["success"] == true && text(&run["stdout"]).trim() == expected
    };
    let runs = seen["runs"].as_array();
    let built = &seen["built"];
    if runs.is_some_and(|runs| runs.len() == 6 && runs.iter().all(gave))
        && seen["sync"]["success"] == true
        && seen["dump"]["success"] == true
        && built["success"] == true
        && built["default"] == "reverse"
        && seen["sentinel"] == "sentinel"
        && seen["stale"] == "stale"
    {
        Ok(())
    } else {
        Err(format!("the concurrent runs gave {seen:#}"))
    }
}

// [spec:drt:req:cli.concurrent/test]
// [spec:drt:req:cli.pipeline-json+1/test]
#[test]
fn concurrent_runs_sync_and_dump_ast_all_succeed() -> Result<(), String> {
    fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        let cwd = tempfile::tempdir().unwrap();
        fixture(dir.path());
        fs::write(dir.path().join("pipeline.json"), "stale").unwrap();
        fs::write(cwd.path().join("pipeline.json"), "sentinel").unwrap();

        let mut runs = Vec::new();
        for i in 0..6 {
            let input = format!("text{i}");
            let name = if i % 2 == 0 { None } else { Some("uppercase") };
            runs.push((spawn_run(dir.path(), cwd.path(), name, &input), input, name));
        }
        let sync = spawn("sync", dir.path());
        let dump = spawn("dump-ast", dir.path());
        let (mut shell, _) = shell();
        let built = typescript_definition(&mut shell, dir.path(), true);
        let built = match built {
            Ok(Some((_, definition))) => json!({ "success": true, "default": definition.default }),
            Ok(None) => json!({ "success": true, "default": null }),
            Err(error) => json!({ "success": false, "error": error.to_string() }),
        };

        let runs = runs.into_iter().map(|(run, input, pipeline)| {
            let mut seen = ran(&run.wait_with_output().unwrap());
            seen["input"] = input.into();
            seen["pipeline"] = pipeline.into();
            seen
        });
        json!({
            "runs": runs.collect::<Vec<_>>(),
            "sync": ran(&sync.wait_with_output().unwrap()),
            "dump": ran(&dump.wait_with_output().unwrap()),
            "built": built,
            "sentinel": fs::read_to_string(cwd.path().join("pipeline.json")).unwrap(),
            "stale": fs::read_to_string(dir.path().join("pipeline.json")).unwrap(),
        })
    }
    all_succeed_and_leave_pipeline_json(step())
}

#[cfg(unix)]
fn writes_beside_the_linked_file(seen: Value) -> Result<(), String> {
    let dumped = serde_json::from_str::<Value>(text(&seen["called_dump"]["printed"]));
    if seen["dump"]["success"] == true
        && seen["run"]["success"] == true
        && text(&seen["run"]["stdout"]).trim() == "olleh"
        && seen["called_dump"]["success"] == true
        && dumped.is_ok_and(|dumped| dumped["default"] == "reverse")
        && seen["source"] == seen["linked_source"]
        && seen["bindings_at_source"] == true
        && seen["bindings_at_link"] == false
    {
        Ok(())
    } else {
        Err(format!("the linked pipeline gave {seen:#}"))
    }
}

// [spec:drt:req:cli.pipeline-json+1/test]
// [spec:drt:def:cli.ast+1/test]
#[cfg(unix)]
#[test]
fn a_linked_pipeline_uses_its_real_directory() -> Result<(), String> {
    fn step() -> Value {
        let source = tempfile::tempdir().unwrap();
        let alias = tempfile::tempdir().unwrap();
        fixture(source.path());
        std::os::unix::fs::symlink(
            source.path().join("pipeline.ts"),
            alias.path().join("pipeline.ts"),
        )
        .unwrap();

        let dump = ran(&spawn("dump-ast", alias.path()).wait_with_output().unwrap());
        let run = spawn_run(alias.path(), alias.path(), None, "hello");
        let run = ran(&run.wait_with_output().unwrap());

        let (mut dumping, printed) = shell();
        let args = DebugDumpAstArgs {
            path: alias.path().into(),
        };
        let result = dump_ast(&mut dumping, args);
        let called_dump = called(result, &printed);
        let (mut building, _) = shell();
        let built = typescript_definition(&mut building, alias.path(), true);
        let linked_source = built.ok().flatten().map(|(source, _)| source);
        json!({
            "dump": dump,
            "run": run,
            "called_dump": called_dump,
            "linked_source": linked_source,
            "source": source.path().canonicalize().unwrap().join("pipeline.ts"),
            "bindings_at_source": source.path().join(".divvun-rt/mod.ts").is_file(),
            "bindings_at_link": alias.path().join(".divvun-rt").exists(),
        })
    }
    writes_beside_the_linked_file(step())
}
