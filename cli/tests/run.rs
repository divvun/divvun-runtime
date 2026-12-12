//! `run` given one input on standard input.

mod support {
    pub mod cli;
    pub mod colour;
    pub mod definitions;
    pub mod input;
    pub mod piped;
    pub mod reversing;
    pub mod suggest;
}

use std::{io::IsTerminal, path::Path};

use divvun_runtime::modules::PipelineValue;
use divvun_runtime_cli::{
    cli::RunArgs,
    command::run::{print_input_highlighted, run},
};
use serde_json::{Value, json};
use support::cli::{called, ran, runtime, shell, text};
use support::colour::{colour_variables, takes_colour};
use support::definitions::{echoing, write_pipeline};
use support::input::run_with_input;
use support::piped::piped;
use support::reversing::{pipeline_command, reverse_then_upper};
use support::suggest::suggest_bundle;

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

fn run_binary(path: &Path, args: &[&str], input: &str) -> Value {
    let mut command = runtime();
    command.arg("run").arg("--path").arg(path).args(args);
    ran(&run_with_input(&mut command, input.as_bytes()))
}

/// `run`'s arguments for the pipeline at `path`, with nothing else given.
fn args(path: &Path) -> RunArgs {
    RunArgs {
        path: Some(path.into()),
        input: None,
        config: Vec::new(),
        output_path: None,
        command: None,
        skip_check: false,
        pipeline: None,
        break_after: None,
    }
}

/// Writes a `.drb` at `drb` that holds only `definition`, as `pipeline.json`.
async fn write_drb(definition: &serde_json::Value, drb: &Path) {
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
}

/// Whether `seen` succeeded and printed exactly `printed`: a process to its
/// standard output, or a call to its shell.
fn succeeded_printing(seen: &Value, printed: &str) -> bool {
    seen["success"] == true && (seen["stdout"] == printed || seen["printed"] == printed)
}

fn loads_each_kind_of_pipeline(seen: Value) -> Result<(), String> {
    let type_checked = |run: &str| text(&seen[run]["stderr"]).contains("Type-checking");
    let loaded = [
        succeeded_printing(&seen["archive"], "USSEIV\n"),
        succeeded_printing(&seen["current"], "USSEIV\n"),
        succeeded_printing(&seen["typescript"], "usseiv\n"),
        type_checked("typescript"),
        text(&seen["example"]).contains("export function reverse"),
        succeeded_printing(&seen["shout"], "VIESSU\n"),
        !type_checked("shout"),
        succeeded_printing(&seen["called_archive"], "USSEIV\n"),
        succeeded_printing(&seen["called_directory"], "USSEIV\n"),
    ];
    match loaded.iter().position(|loaded| !loaded) {
        None => Ok(()),
        Some(wrong) => Err(format!("check {wrong} fails: {seen:#}")),
    }
}

// [spec:drt:req:cli.run+3/test]
#[tokio::test(flavor = "multi_thread")]
async fn run_loads_an_archive_a_directory_or_typescript() -> Result<(), String> {
    async fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        let drb = dir.path().join("pipeline.drb");
        write_drb(&reverse_then_upper(), &drb).await;
        let archive = run_binary(&drb, &[], "viessu");

        write_pipeline(dir.path(), &reverse_then_upper());
        let output = run_with_input(runtime().arg("run").current_dir(dir.path()), b"viessu");
        let current = ran(&output);

        let ts = tempfile::tempdir().unwrap();
        std::fs::write(ts.path().join("pipeline.ts"), PIPELINE_TS).unwrap();
        std::fs::create_dir_all(ts.path().join(".divvun-rt")).unwrap();
        std::fs::write(ts.path().join(".divvun-rt/example.ts"), "stale").unwrap();
        let typescript = run_binary(ts.path(), &[], "viessu");
        let example = std::fs::read_to_string(ts.path().join(".divvun-rt/example.ts")).unwrap();
        let shout = ["--pipeline", "shout", "--skip-check"];
        let shout = run_binary(ts.path(), &shout, "viessu");

        let mut calls = Vec::new();
        for path in [drb.as_path(), dir.path()] {
            let (mut shell, printed) = shell();
            let result = run(&mut shell, args(path), piped(b"viessu")).await;
            calls.push(called(result, &printed));
        }
        json!({
            "archive": archive,
            "current": current,
            "typescript": typescript,
            "example": example,
            "shout": shout,
            "called_archive": calls[0],
            "called_directory": calls[1],
        })
    }
    loads_each_kind_of_pipeline(step().await)
}

fn refuses_unless_unchecked(seen: Value) -> Result<(), String> {
    let refused = |seen: &Value| {
        let said = [&seen["stderr"], &seen["error"]].map(text).concat();
        seen["success"] == false && said.contains("TypeScript type checking failed")
    };
    let skipped = &seen["called_unchecked"];
    if refused(&seen["checked"])
        && succeeded_printing(&seen["unchecked"], "usseiv\n")
        && refused(&seen["called_checked"])
        && skipped["success"] == true
        && text(&skipped["printed"]).ends_with("usseiv\n")
    {
        Ok(())
    } else {
        Err(format!("a pipeline Deno refuses gave {seen:#}"))
    }
}

// [spec:drt:req:cli.run+3/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_pipeline_deno_refuses_runs_only_unchecked() -> Result<(), String> {
    async fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        let refused = format!("{PIPELINE_TS}\nconst n: number = \"viessu\";\n");
        std::fs::write(dir.path().join("pipeline.ts"), refused).unwrap();

        let checked = run_binary(dir.path(), &[], "viessu");
        let unchecked = run_binary(dir.path(), &["--skip-check"], "viessu");
        let mut seen = json!({ "checked": checked, "unchecked": unchecked });
        for (key, skip_check) in [("called_checked", false), ("called_unchecked", true)] {
            let (mut shell, printed) = shell();
            let args = RunArgs {
                skip_check,
                ..args(dir.path())
            };
            let result = run(&mut shell, args, piped(b"viessu")).await;
            seen[key] = called(result, &printed);
        }
        seen
    }
    refuses_unless_unchecked(step().await)
}

fn ends_each_value_with_one_newline(seen: Value) -> Result<(), String> {
    let lines = "viessu#0\nviessu#1\nviessu#2\n";
    if succeeded_printing(&seen["trickle"], lines)
        && succeeded_printing(&seen["echo"], "viessu\n")
        && seen["printed_trickle"] == lines
        && seen["printed_echo"] == "viessu\n"
    {
        Ok(())
    } else {
        Err(format!("the values were printed as {seen:#}"))
    }
}

// [spec:drt:req:cli.run.print/test]
#[tokio::test]
async fn each_value_is_printed_on_its_own_line() -> Result<(), String> {
    async fn step() -> Value {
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
        let trickle = run_binary(dir.path(), &[], "viessu");

        let echo = tempfile::tempdir().unwrap();
        write_pipeline(echo.path(), &echoing("string"));
        let echoed = run_binary(echo.path(), &[], "viessu\n");

        let mut each = Vec::new();
        for values in [&["viessu#0", "viessu#1", "viessu#2"][..], &["viessu\n"]] {
            let (mut shell, printed) = shell();
            for value in values {
                let value = PipelineValue::String(value.to_string());
                print_input_highlighted(&mut shell, &value, None).unwrap();
            }
            each.push(printed.text());
        }
        json!({
            "trickle": trickle,
            "echo": echoed,
            "printed_trickle": each[0],
            "printed_echo": each[1],
        })
    }
    ends_each_value_with_one_newline(step().await)
}

fn colours_only_when_forced_or_a_terminal(seen: Value) -> Result<(), String> {
    let pretty = "{\n  \"viessu\": [\n    1\n  ]\n}\n";
    let coloured = |printed: &Value| {
        let printed = text(printed);
        printed.contains("\x1b[38;2;") && printed != pretty
    };
    let forced = &seen["forced"];
    let variables = &seen["variables"];
    let colours_here = takes_colour(variables)
        && (!variables["FORCE_COLOR"].is_null() || seen["terminal"] == true);
    let printed_here = if colours_here {
        coloured(&seen["printed"])
    } else {
        seen["printed"] == pretty
    };
    if succeeded_printing(&seen["plain"], pretty)
        && forced["success"] == true
        && coloured(&forced["stdout"])
        && succeeded_printing(&seen["refused"], pretty)
        && printed_here
    {
        Ok(())
    } else {
        Err(format!("the JSON was printed as {seen:#}"))
    }
}

// [spec:drt:req:cli.run.print/test]
#[test]
fn piped_output_is_highlighted_only_when_forced() -> Result<(), String> {
    fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        write_pipeline(dir.path(), &echoing("json"));
        let input = br#"{"viessu": [1]}"#;
        let run_with = |env: &[(&str, &str)]| {
            let mut command = runtime();
            command.arg("run").arg("--path").arg(dir.path());
            command.envs(env.iter().copied());
            ran(&run_with_input(&mut command, input))
        };
        let plain = run_with(&[]);
        let forced = run_with(&[("FORCE_COLOR", "1")]);
        let refused = run_with(&[("FORCE_COLOR", "1"), ("NO_COLOR", "1")]);

        let (mut shell, printed) = shell();
        let value = PipelineValue::Json(serde_json::from_slice(input).unwrap());
        print_input_highlighted(&mut shell, &value, None).unwrap();
        json!({
            "plain": plain,
            "forced": forced,
            "refused": refused,
            "variables": colour_variables(),
            "terminal": std::io::stdout().is_terminal(),
            "printed": printed.text(),
        })
    }
    colours_only_when_forced_or_a_terminal(step())
}

fn configures_each_command_by_its_id(seen: Value) -> Result<(), String> {
    let stream = "\"<viessu>\"\n";
    let report = serde_json::from_str::<Value>(text(&seen["report"]["stdout"]));
    let refused = |runs: &Value| {
        let runs = runs.as_array();
        runs.is_some_and(|runs| runs.len() == 2 && runs.iter().all(|run| run["success"] == false))
    };
    let printed_nothing = seen["wrong"]
        .as_array()
        .is_some_and(|runs| runs.iter().all(|run| run["stdout"] == ""));
    if seen["report"]["success"] == true
        && report.is_ok_and(|report| report["errors"] == json!([]))
        && succeeded_printing(&seen["configured"], stream)
        && refused(&seen["wrong"])
        && printed_nothing
        && succeeded_printing(&seen["called_configured"], stream)
        && refused(&seen["called_wrong"])
    {
        Ok(())
    } else {
        Err(format!("the configurations gave {seen:#}"))
    }
}

// [spec:drt:req:cli.run.config/test]
#[tokio::test(flavor = "multi_thread")]
async fn c_options_configure_commands_by_id() -> Result<(), String> {
    async fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        suggest_bundle(dir.path());
        let stream = "\"<viessu>\"\n";
        let configured = ["-c", r#"suggest={"format": "cg"}"#, "-c", "elsewhere=[1]"];
        let wrong = ["suggest", "suggest={format"];

        let report = run_binary(dir.path(), &[], stream);
        let configured_run = run_binary(dir.path(), &configured, stream);
        let wrong_runs = wrong.map(|wrong| run_binary(dir.path(), &["-c", wrong], stream));

        let mut calls = Vec::new();
        for config in [
            &[configured[1], configured[3]][..],
            &wrong[..1],
            &wrong[1..],
        ] {
            let (mut shell, printed) = shell();
            let args = RunArgs {
                config: config.iter().map(|c| c.to_string()).collect(),
                ..args(dir.path())
            };
            let result = run(&mut shell, args, piped(stream.as_bytes())).await;
            calls.push(called(result, &printed));
        }
        json!({
            "report": report,
            "configured": configured_run,
            "wrong": wrong_runs,
            "called_configured": calls[0],
            "called_wrong": calls[1..],
        })
    }
    configures_each_command_by_its_id(step().await)
}

fn prints_only_what_the_step_gave(seen: Value) -> Result<(), String> {
    let failed_saying = |run: &str, said: &str| {
        let seen = &seen[run];
        let message = [&seen["stderr"], &seen["error"]].map(text).concat();
        seen["success"] == false && message.contains(said)
    };
    let steps = "no pipeline step named 'nothing'; available steps: aside, rev, up";
    let nothing = "pipeline produced no output at step 'aside'";
    if succeeded_printing(&seen["rev"], "usseiv\n")
        && failed_saying("nothing", steps)
        && failed_saying("aside", nothing)
        && succeeded_printing(&seen["called_rev"], "usseiv\n")
        && failed_saying("called_nothing", steps)
        && failed_saying("called_aside", nothing)
    {
        Ok(())
    } else {
        Err(format!("--break-after gave {seen:#}"))
    }
}

// [spec:drt:req:cli.run.break-after/test]
#[tokio::test(flavor = "multi_thread")]
async fn break_after_prints_only_that_steps_value() -> Result<(), String> {
    async fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        let mut definition = reverse_then_upper();
        definition["commands"]["aside"] = pipeline_command("example", "upper", "#/entry", "string");
        write_pipeline(dir.path(), &definition);

        let mut seen = json!({});
        for at in ["rev", "nothing", "aside"] {
            seen[at] = run_binary(dir.path(), &["--break-after", at], "viessu");
            let (mut shell, printed) = shell();
            let args = RunArgs {
                break_after: Some(at.into()),
                ..args(dir.path())
            };
            let result = run(&mut shell, args, piped(b"viessu")).await;
            seen[format!("called_{at}")] = called(result, &printed);
        }
        seen
    }
    prints_only_what_the_step_gave(step().await)
}
