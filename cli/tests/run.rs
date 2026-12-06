//! `run` given one input on standard input.

mod support;

use std::path::Path;

use serde_json::json;
use support::{
    assert_failure, assert_success, echoing, reverse_then_upper, run_with_input, runtime, stderr,
    stdout, step, suggest_bundle, write_pipeline,
};

/// A TypeScript pipeline whose default, `reversed`, reverses the input, and
/// whose `shout` uppercases it.
const PIPELINE_TS: &str = r#"import { Command, StringEntry } from "./.divvun-rt/mod.ts";
import * as example from "./.divvun-rt/example.ts";

export default function reversed(entry: StringEntry): Command {
  return example.reverse("rev", entry);
}

export function shout(entry: StringEntry): Command {
  return example.upper("up", entry);
}
"#;

fn run(path: &Path, args: &[&str], input: &str) -> std::process::Output {
    run_with_input(
        runtime().arg("run").arg("--path").arg(path).args(args),
        input.as_bytes(),
    )
}

/// Writes a `.drb` at `drb` that holds only `definition`, as `pipeline.json`.
fn write_drb(definition: &serde_json::Value, drb: &Path) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let mut writer = box_format::BoxFileWriter::create_with_alignment(drb, 16)
            .await
            .unwrap();
        writer
            .insert(
                &box_format::CompressionConfig::new(box_format::Compression::Stored),
                box_format::BoxPath::new("pipeline.json").unwrap(),
                &mut std::io::Cursor::new(serde_json::to_vec(definition).unwrap()),
                Default::default(),
            )
            .await
            .unwrap();
        writer.finish().await.unwrap();
    });
}

// [spec:drt:req:cli.run+3/test]
#[test]
fn run_loads_an_archive_a_directory_or_typescript() {
    let dir = tempfile::tempdir().unwrap();
    let drb = dir.path().join("pipeline.drb");
    write_drb(&reverse_then_upper(), &drb);
    let output = run(&drb, &[], "viessu");
    assert_success(&output);
    assert_eq!(stdout(&output), "USSEIV\n");

    write_pipeline(dir.path(), &reverse_then_upper());
    let output = run_with_input(runtime().arg("run").current_dir(dir.path()), b"viessu");
    assert_success(&output);
    assert_eq!(stdout(&output), "USSEIV\n");

    let ts = tempfile::tempdir().unwrap();
    std::fs::write(ts.path().join("pipeline.ts"), PIPELINE_TS).unwrap();
    std::fs::create_dir_all(ts.path().join(".divvun-rt")).unwrap();
    std::fs::write(ts.path().join(".divvun-rt/example.ts"), "stale").unwrap();
    let output = run(ts.path(), &[], "viessu");
    assert_success(&output);
    assert_eq!(stdout(&output), "usseiv\n");
    assert!(
        stderr(&output).contains("Type-checking"),
        "{}",
        stderr(&output)
    );
    let example = std::fs::read_to_string(ts.path().join(".divvun-rt/example.ts")).unwrap();
    assert!(example.contains("export function reverse"), "{example}");

    let output = run(
        ts.path(),
        &["--pipeline", "shout", "--skip-check"],
        "viessu",
    );
    assert_success(&output);
    assert_eq!(stdout(&output), "VIESSU\n");
    assert!(
        !stderr(&output).contains("Type-checking"),
        "{}",
        stderr(&output)
    );
}

// [spec:drt:req:cli.run+3/test]
#[test]
fn a_pipeline_deno_refuses_runs_only_unchecked() {
    let dir = tempfile::tempdir().unwrap();
    let refused = format!("{PIPELINE_TS}\nconst n: number = \"viessu\";\n");
    std::fs::write(dir.path().join("pipeline.ts"), refused).unwrap();

    let output = run(dir.path(), &[], "viessu");
    assert_failure(&output);
    assert!(
        stderr(&output).contains("TypeScript type checking failed"),
        "{}",
        stderr(&output)
    );

    let output = run(dir.path(), &["--skip-check"], "viessu");
    assert_success(&output);
    assert_eq!(stdout(&output), "usseiv\n");
}

// [spec:drt:req:cli.run.print/test]
#[test]
fn each_value_is_printed_on_its_own_line() {
    let dir = tempfile::tempdir().unwrap();
    write_pipeline(
        dir.path(),
        &json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "trickle" },
            "commands": {
                "trickle": {
                    "module": "debug",
                    "command": "trickle",
                    "args": {
                        "count": { "type": "int", "value": 3 },
                        "delay_ms": { "type": "int", "value": 0 }
                    },
                    "input": { "ref": "#/entry" },
                    "returns": "string"
                }
            }
        }),
    );
    let output = run(dir.path(), &[], "viessu");
    assert_success(&output);
    assert_eq!(stdout(&output), "viessu#0\nviessu#1\nviessu#2\n");

    let echo = tempfile::tempdir().unwrap();
    write_pipeline(echo.path(), &echoing("string"));
    let output = run(echo.path(), &[], "viessu\n");
    assert_success(&output);
    assert_eq!(stdout(&output), "viessu\n");
}

// [spec:drt:req:cli.run.print/test]
#[test]
fn piped_output_is_highlighted_only_when_forced() {
    let dir = tempfile::tempdir().unwrap();
    write_pipeline(dir.path(), &echoing("json"));
    let input = br#"{"viessu": [1]}"#;
    let pretty = "{\n  \"viessu\": [\n    1\n  ]\n}\n";

    let plain = run_with_input(runtime().arg("run").arg("--path").arg(dir.path()), input);
    assert_success(&plain);
    assert_eq!(stdout(&plain), pretty);

    let forced = run_with_input(
        runtime()
            .arg("run")
            .arg("--path")
            .arg(dir.path())
            .env("FORCE_COLOR", "1"),
        input,
    );
    assert_success(&forced);
    assert!(
        stdout(&forced).contains("\x1b[38;2;"),
        "{:?}",
        stdout(&forced)
    );
    assert_ne!(stdout(&forced), pretty);

    let refused = run_with_input(
        runtime()
            .arg("run")
            .arg("--path")
            .arg(dir.path())
            .env("FORCE_COLOR", "1")
            .env("NO_COLOR", "1"),
        input,
    );
    assert_success(&refused);
    assert_eq!(stdout(&refused), pretty);
}

// [spec:drt:req:cli.run.config/test]
#[test]
fn c_options_configure_commands_by_id() {
    let dir = tempfile::tempdir().unwrap();
    suggest_bundle(dir.path());
    let stream = "\"<viessu>\"\n";

    let report = run(dir.path(), &[], stream);
    assert_success(&report);
    let report: serde_json::Value = serde_json::from_str(&stdout(&report)).unwrap();
    assert_eq!(report["errors"], json!([]), "{report}");

    let configured = run(
        dir.path(),
        &["-c", r#"suggest={"format": "cg"}"#, "-c", "elsewhere=[1]"],
        stream,
    );
    assert_success(&configured);
    assert_eq!(stdout(&configured), stream);

    for wrong in ["suggest", "suggest={format"] {
        let output = run(dir.path(), &["-c", wrong], stream);
        assert_failure(&output);
        assert_eq!(stdout(&output), "");
    }
}

// [spec:drt:req:cli.run.break-after/test]
#[test]
fn break_after_prints_only_that_steps_value() {
    let dir = tempfile::tempdir().unwrap();
    let mut definition = reverse_then_upper();
    definition["commands"]["aside"] = step("example", "upper", "#/entry", "string");
    write_pipeline(dir.path(), &definition);

    let output = run(dir.path(), &["--break-after", "rev"], "viessu");
    assert_success(&output);
    assert_eq!(stdout(&output), "usseiv\n");

    let output = run(dir.path(), &["--break-after", "nothing"], "viessu");
    assert_failure(&output);
    assert!(
        stderr(&output)
            .contains("no pipeline step named 'nothing'; available steps: aside, rev, up"),
        "{}",
        stderr(&output)
    );

    let output = run(dir.path(), &["--break-after", "aside"], "viessu");
    assert_failure(&output);
    assert!(
        stderr(&output).contains("pipeline produced no output at step 'aside'"),
        "{}",
        stderr(&output)
    );
}
