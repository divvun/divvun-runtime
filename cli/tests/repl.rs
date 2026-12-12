//! The REPL, driven as a user drives it: `run` starts it only when standard
//! input is a terminal, so these tests give the CLI one. Each test also runs
//! the REPL in its own process, on lines and keys it scripts.
#![cfg(unix)]

mod support {
    pub mod cli;
    pub mod definitions;
    pub mod pty;
    pub mod repl;
    pub mod reversing;
    pub mod suggest;
}

use std::path::PathBuf;

use divvun_runtime_cli::command::run::run_repl;
use serde_json::{Value, json};
use support::cli::text;
use support::definitions::echoing;
use support::repl::{
    Fixture, InProcess, all_succeeded, ended, entries, in_process, open, reversing, run_args,
    uncoloured,
};
use support::reversing::{pipeline_command, reverse_then_upper};
use support::suggest::suggest_bundle;

fn saves_what_was_read_at_exit(seen: Value) -> Result<(), String> {
    let binary = &seen["binary"];
    let called = &seen["called"];
    if binary["success"] == true
        && text(&binary["stdout"]).contains("usseiv")
        && entries(&binary["history"]) == ["viessu", ":exit"]
        && called["success"] == true
        && text(&called["printed"]).contains("usseiv")
        && called["saved"] == json!(["viessu", ":exit"])
    {
        Ok(())
    } else {
        Err(format!(":exit gave {seen:#}"))
    }
}

// [spec:drt:req:cli.repl.history-exit/test]
#[tokio::test(flavor = "multi_thread")]
async fn exit_saves_the_history() -> Result<(), String> {
    async fn step() -> Value {
        let fixture = Fixture::new(&reversing());
        let lines = ["viessu", ":exit", "unread"];
        let binary = fixture.session(&[], &lines);

        let InProcess {
            mut shell,
            io,
            printed,
            saved,
        } = in_process(&lines, &[]);
        let bundle = open(&fixture.bundle()).await;
        let args = run_args(&fixture.bundle(), &[], None);
        let result = run_repl(&mut shell, &bundle, &args, io).await;
        json!({ "binary": binary, "called": ended(result, &printed, &saved) })
    }
    saves_what_was_read_at_exit(step().await)
}

fn describes_list_and_set(seen: Value) -> Result<(), String> {
    let described = |printed: &Value| {
        let help = text(printed).lines().collect::<Vec<_>>();
        help.contains(&":list - List the pipeline's commands")
            && help.contains(
                &":set <id> <value> - Set command <id>'s configuration to the JSON <value>",
            )
    };
    if all_succeeded(&seen)
        && described(&seen["binary"]["stdout"])
        && described(&seen["called"]["printed"])
    {
        Ok(())
    } else {
        Err(format!(":help gave {seen:#}"))
    }
}

// [spec:drt:req:cli.repl.help/test]
#[tokio::test(flavor = "multi_thread")]
async fn help_says_list_lists_the_pipelines_commands() -> Result<(), String> {
    async fn step() -> Value {
        let fixture = Fixture::new(&reversing());
        let lines = [":help", ":exit"];
        let binary = fixture.session(&[], &lines);

        let InProcess {
            mut shell,
            io,
            printed,
            saved,
        } = in_process(&lines, &[]);
        let bundle = open(&fixture.bundle()).await;
        let args = run_args(&fixture.bundle(), &[], None);
        let result = run_repl(&mut shell, &bundle, &args, io).await;
        json!({ "binary": binary, "called": ended(result, &printed, &saved) })
    }
    describes_list_and_set(step().await)
}

fn takes_each_line_as_the_entry_type(seen: Value) -> Result<(), String> {
    let took = |how: &str, printed: &str, errors: &str| {
        let bytes = text(&seen[format!("{how}_bytes")][printed]);
        let json = &seen[format!("{how}_json")];
        let printed = uncoloured(&json[printed]);
        bytes.contains("<<6 bytes>>")
            && printed.contains("{\n  \"viessu\": [\n    1\n  ]\n}")
            && printed.contains("[\n  2\n]")
            && text(&json[errors]).contains("not JSON")
    };
    if all_succeeded(&seen)
        && took("binary", "stdout", "stderr")
        && took("called", "printed", "printed")
    {
        Ok(())
    } else {
        Err(format!("the lines gave {seen:#}"))
    }
}

// [spec:drt:req:cli.run.entry-type/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_line_goes_in_as_the_entry_type() -> Result<(), String> {
    async fn step() -> Value {
        let mut seen = json!({});
        let sessions = [
            ("bytes", &["viessu", ":exit"][..]),
            ("json", &[r#"{"viessu": [1]}"#, "viessu", "[2]", ":exit"]),
        ];
        for (entry, lines) in sessions {
            let fixture = Fixture::new(&echoing(entry));
            seen[format!("binary_{entry}")] = fixture.session(&[], lines);

            let InProcess {
                mut shell,
                io,
                printed,
                saved,
            } = in_process(lines, &[]);
            let bundle = open(&fixture.bundle()).await;
            let args = run_args(&fixture.bundle(), &[], None);
            let result = run_repl(&mut shell, &bundle, &args, io).await;
            seen[format!("called_{entry}")] = ended(result, &printed, &saved);
        }
        seen
    }
    takes_each_line_as_the_entry_type(step().await)
}

fn prints_each_step_then_the_result(seen: Value) -> Result<(), String> {
    let expected = format!(
        "Divvun Runtime v{} - type :help for commands\n\
         >> [rev] example::reverse() -> string\nusseiv\n\
         [up] example::upper() -> string\nUSSEIV\n\
         \n\x1b[1;32m[result]\x1b[0m\nUSSEIV\n>> ",
        env!("CARGO_PKG_VERSION")
    );
    if all_succeeded(&seen)
        && text(&seen["binary"]["stdout"]).starts_with(&expected)
        && text(&seen["called"]["printed"]).starts_with(&expected)
    {
        Ok(())
    } else {
        Err(format!("the REPL printed {seen:#}"))
    }
}

// [spec:drt:sem:cli.repl+2/test]
#[tokio::test(flavor = "multi_thread")]
async fn each_step_and_the_result_are_printed() -> Result<(), String> {
    async fn step() -> Value {
        let fixture = Fixture::new(&reverse_then_upper());
        let lines = ["viessu", ":exit"];
        let binary = fixture.session(&[], &lines);

        let InProcess {
            mut shell,
            io,
            printed,
            saved,
        } = in_process(&lines, &[]);
        let bundle = open(&fixture.bundle()).await;
        let args = run_args(&fixture.bundle(), &[], None);
        let result = run_repl(&mut shell, &bundle, &args, io).await;
        json!({ "binary": binary, "called": ended(result, &printed, &saved) })
    }
    prints_each_step_then_the_result(step().await)
}

fn reads_then_keeps_the_history(seen: Value) -> Result<(), String> {
    let binary = &seen["binary"];
    let called = &seen["called"];
    if seen["first"]["success"] == true
        && binary["success"] == true
        && text(&binary["stdout"]).contains("dnoces")
        && entries(&binary["history"]) == ["first", ":exit", "second"]
        && called["success"] == true
        && text(&called["printed"]).contains("dnoces")
        && called["saved"] == json!(["second"])
    {
        Ok(())
    } else {
        Err(format!("the history gave {seen:#}"))
    }
}

// [spec:drt:sem:cli.repl+2/test]
#[tokio::test(flavor = "multi_thread")]
async fn history_is_read_then_kept_at_the_end() -> Result<(), String> {
    async fn step() -> Value {
        let fixture = Fixture::new(&reversing());
        let first = fixture.session(&[], &["first", ":exit"]);

        // Control-D at the start of a line ends the terminal's input.
        let mut repl = fixture.start(&[]);
        repl.type_line("second");
        repl.type_bytes(b"\x04");
        let binary = repl.end(&fixture);

        let InProcess {
            mut shell,
            io,
            printed,
            saved,
        } = in_process(&["second"], &[]);
        let bundle = open(&fixture.bundle()).await;
        let args = run_args(&fixture.bundle(), &[], None);
        let result = run_repl(&mut shell, &bundle, &args, io).await;
        json!({
            "first": first,
            "binary": binary,
            "called": ended(result, &printed, &saved),
        })
    }
    reads_then_keeps_the_history(step().await)
}

fn logs_the_failure_and_reads_on(seen: Value) -> Result<(), String> {
    let listed = "json: cg3::to_json() -> json\nrev: example::reverse() -> string\n";
    let read_on = |printed: &str| !printed.contains("[result]") && printed.contains(listed);
    let binary = &seen["binary"];
    let called = &seen["called"];
    if all_succeeded(&seen)
        && text(&binary["stderr"]).contains("ERROR")
        && read_on(text(&binary["stdout"]))
        && called["success"] == true
        && read_on(text(&called["printed"]))
    {
        Ok(())
    } else {
        Err(format!("the failing line gave {seen:#}"))
    }
}

// [spec:drt:sem:cli.repl+2/test]
#[tokio::test(flavor = "multi_thread")]
async fn failing_line_is_logged_and_reading_goes_on() -> Result<(), String> {
    async fn step() -> Value {
        let failing = json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "rev" },
            "commands": {
                "json": pipeline_command("cg3", "to_json", "#/entry", "json"),
                "rev": pipeline_command("example", "reverse", "json", "string"),
            }
        });
        let fixture = Fixture::new(&failing);
        let lines = ["viessu", ":list", ":exit"];
        let binary = fixture.session(&[], &lines);

        let InProcess {
            mut shell,
            io,
            printed,
            saved,
        } = in_process(&lines, &[]);
        let bundle = open(&fixture.bundle()).await;
        let args = run_args(&fixture.bundle(), &[], None);
        let result = run_repl(&mut shell, &bundle, &args, io).await;
        json!({ "binary": binary, "called": ended(result, &printed, &saved) })
    }
    logs_the_failure_and_reads_on(step().await)
}

fn lists_shows_and_refuses_as_named(seen: Value) -> Result<(), String> {
    let answered = |printed: &str, errors: &str| {
        let lists = printed
            .matches("up: example::upper() -> string\nrev: example::reverse() -> string\n")
            .count();
        let ast = printed.find(">> {").and_then(|start| {
            let start = start + 3;
            let end = start + printed[start..].find("\n}\n")? + 2;
            serde_json::from_str::<Value>(&printed[start..end]).ok()
        });
        lists == 1
            && ast.is_some_and(|ast| {
                ast["commands"]["rev"]["input"]["ref"] == "up" && ast["output"]["ref"] == "rev"
            })
            && printed.contains(">> {\n  \"up\": [\n    1\n  ]\n}\n")
            && errors.contains("Unknown command: :nothing")
    };
    let binary = &seen["binary"];
    let called = text(&seen["called"]["printed"]);
    if all_succeeded(&seen)
        && answered(text(&binary["stdout"]), text(&binary["stderr"]))
        && answered(called, called)
    {
        Ok(())
    } else {
        Err(format!("the commands gave {seen:#}"))
    }
}

// [spec:drt:sem:cli.repl.commands+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn list_ast_config_and_unknown_commands() -> Result<(), String> {
    async fn step() -> Value {
        let definition = json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "rev" },
            "commands": {
                "up": pipeline_command("example", "upper", "#/entry", "string"),
                "rev": pipeline_command("example", "reverse", "up", "string"),
            }
        });
        let fixture = Fixture::new(&definition);
        let lines = [
            ":list",
            ":ast",
            ":config",
            ":nothing here",
            ":exit",
            ":list",
        ];
        let binary = fixture.session(&["-c", "up=[1]"], &lines);

        let InProcess {
            mut shell,
            io,
            printed,
            saved,
        } = in_process(&lines, &[]);
        let bundle = open(&fixture.bundle()).await;
        let args = run_args(&fixture.bundle(), &["up=[1]"], None);
        let result = run_repl(&mut shell, &bundle, &args, io).await;
        json!({ "binary": binary, "called": ended(result, &printed, &saved) })
    }
    lists_shows_and_refuses_as_named(step().await)
}

fn restarts_with_what_was_set(seen: Value) -> Result<(), String> {
    let config = json!({
        "suggest": { "format": "cg", "ignore": ["a b"] },
        "elsewhere": 1
    });
    let config = serde_json::to_string_pretty(&config).unwrap();
    let restarted = |printed: &str, errors: &str| {
        let results = printed.split("[result]").skip(1).collect::<Vec<_>>();
        results.len() == 2
            && results[0].contains("\"errors\": []")
            && results[1].contains("\"<viessu>\"\n")
            && !results[1].contains("errors")
            && errors.contains("Missing id name")
            && errors.contains("Failed to parse value")
            && printed.contains(&config)
    };
    let binary = &seen["binary"];
    let called = uncoloured(&seen["called"]["printed"]);
    if all_succeeded(&seen)
        && restarted(text(&binary["stdout"]), text(&binary["stderr"]))
        && restarted(&called, &called)
    {
        Ok(())
    } else {
        Err(format!(":set gave {seen:#}"))
    }
}

// [spec:drt:req:cli.repl.set/test]
#[tokio::test(flavor = "multi_thread")]
async fn set_restarts_the_pipeline_with_the_configuration() -> Result<(), String> {
    async fn step() -> Value {
        let fixture = Fixture::empty();
        suggest_bundle(&fixture.bundle());
        let lines = [
            r#""<viessu>""#,
            r#":set suggest {"format":    "cg",  "ignore": ["a  b"]}"#,
            r#""<viessu>""#,
            ":set",
            ":set suggest {nope",
            ":set elsewhere 1",
            ":config",
            ":exit",
        ];
        let binary = fixture.session(&[], &lines);

        let InProcess {
            mut shell,
            io,
            printed,
            saved,
        } = in_process(&lines, &[]);
        let bundle = open(&fixture.bundle()).await;
        let args = run_args(&fixture.bundle(), &[], None);
        let result = run_repl(&mut shell, &bundle, &args, io).await;
        json!({ "binary": binary, "called": ended(result, &printed, &saved) })
    }
    restarts_with_what_was_set(step().await)
}

fn stops_at_the_breakpoint_until_cleared(seen: Value) -> Result<(), String> {
    let stopped_there = |printed: &str, errors: &str| {
        let runs = printed.split(">> ").collect::<Vec<_>>();
        let stopped = runs.iter().find(|run| run.contains("usseiv"));
        let ran_through = [("first", "TSRIF"), ("second", "DNOCES")]
            .iter()
            .all(|(_, result)| {
                runs.iter()
                    .find(|run| run.contains(result))
                    .is_some_and(|run| run.contains("[result]") && !run.contains("Breakpoint hit"))
            });
        stopped.is_some_and(|stopped| {
            *stopped == "[rev] example::reverse() -> string\nusseiv\n[rev] <-> [Breakpoint hit]\n"
        }) && errors.contains("Command 'nothing' not found")
            && ran_through
    };
    let binary = &seen["binary"];
    let called = text(&seen["called"]["printed"]);
    if all_succeeded(&seen)
        && stopped_there(text(&binary["stdout"]), text(&binary["stderr"]))
        && stopped_there(called, called)
    {
        Ok(())
    } else {
        Err(format!(":breakpoint gave {seen:#}"))
    }
}

// [spec:drt:req:cli.repl.breakpoint/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_breakpoint_stops_the_line_at_its_command() -> Result<(), String> {
    async fn step() -> Value {
        let fixture = Fixture::new(&reverse_then_upper());
        let lines = [
            ":breakpoint rev",
            ":breakpoint nothing",
            "viessu",
            ":breakpoint clear",
            "first",
            ":breakpoint up",
            ":breakpoint",
            "second",
            ":exit",
        ];
        let binary = fixture.session(&[], &lines);

        let InProcess {
            mut shell,
            io,
            printed,
            saved,
        } = in_process(&lines, &[]);
        let bundle = open(&fixture.bundle()).await;
        let args = run_args(&fixture.bundle(), &[], None);
        let result = run_repl(&mut shell, &bundle, &args, io).await;
        json!({ "binary": binary, "called": ended(result, &printed, &saved) })
    }
    stops_at_the_breakpoint_until_cleared(step().await)
}

/// The prompt stepping prints after each value, after the command's id.
const STEP_PROMPT: &str = "<-> [Any to continue, Esc to stop]";

fn steps_until_escape(seen: Value) -> Result<(), String> {
    let stepped_through = |printed: &str, said: &str| {
        let runs = printed.split(">> ").collect::<Vec<_>>();
        let find = |marker: &str| runs.iter().find(|run| run.contains(marker));
        let stepped = find("usseiv").is_some_and(|stepped| {
            stepped.contains(&format!("[up] {STEP_PROMPT}")) && stepped.contains("[result]")
        });
        let stopped = find("pots").is_some_and(|stopped| !stopped.contains("[up]"));
        let unstepped = find("no\n").is_some_and(|unstepped| {
            !unstepped.contains(STEP_PROMPT) && unstepped.contains("[result]")
        });
        stepped
            && stopped
            && unstepped
            && said.contains("Stepping enabled")
            && said.contains("Stepping disabled")
    };
    let binary = &seen["binary"];
    let called = text(&seen["called"]["printed"]);
    if all_succeeded(&seen)
        && stepped_through(text(&binary["stdout"]), text(&binary["stderr"]))
        && stepped_through(called, called)
    {
        Ok(())
    } else {
        Err(format!(":step gave {seen:#}"))
    }
}

// [spec:drt:req:cli.repl.step/test]
#[tokio::test(flavor = "multi_thread")]
async fn stepping_waits_for_a_key_at_each_command() -> Result<(), String> {
    async fn step() -> Value {
        let fixture = Fixture::new(&reverse_then_upper());
        let mut repl = fixture.start(&[]);
        repl.type_line(":step");
        repl.type_line("viessu");
        repl.wait_for(&format!("[rev] {STEP_PROMPT}"), 1);
        repl.type_bytes(b"x");
        repl.wait_for(&format!("[up] {STEP_PROMPT}"), 1);
        repl.type_bytes(b" ");
        repl.wait_for("[result]", 1);

        repl.type_line("stop");
        repl.wait_for(&format!("[rev] {STEP_PROMPT}"), 2);
        repl.type_bytes(b"\x1b");
        repl.type_line(":step");
        repl.type_line("on");
        repl.type_line(":exit");
        let binary = repl.end(&fixture);

        let lines = [":step", "viessu", "stop", ":step", "on", ":exit"];
        let InProcess {
            mut shell,
            io,
            printed,
            saved,
        } = in_process(&lines, b"x \x1b");
        let bundle = open(&fixture.bundle()).await;
        let args = run_args(&fixture.bundle(), &[], None);
        let result = run_repl(&mut shell, &bundle, &args, io).await;
        json!({ "binary": binary, "called": ended(result, &printed, &saved) })
    }
    steps_until_escape(step().await)
}

fn saves_the_last_run_without_colour(seen: Value) -> Result<(), String> {
    // `rev` gives an escape that sets colours, which is left out, and `up`
    // one that does not, which is kept.
    let expected = "# Pipeline Debug Report\n\
        \n\
        ## PipelineValue\n\
        ```\n\
        red m0[\x1b\n\
        ```\n\
        \n\
        ## Pipeline Execution\n\
        \n\
        <details>\n\
        <summary><code>[rev]</code> <code>example::reverse() -> string</code></summary>\n\
        \n\
        ```\n\
        \x20der\n\
        ```\n\
        </details>\n\
        \n\
        <details>\n\
        <summary><code>[up]</code> <code>example::upper() -> string</code></summary>\n\
        \n\
        ```\n\
        \x1b[0M DER\n\
        ```\n\
        </details>\n\
        \n";
    let said = [&seen["binary"]["stderr"], &seen["called"]["printed"]].map(text);
    if all_succeeded(&seen)
        && said
            .iter()
            .all(|said| said.contains("No pipeline run to export"))
        && seen["early"] == json!([false, false])
        && seen["saved"] == json!([expected, expected, expected])
    {
        Ok(())
    } else {
        Err(format!(":save gave {seen:#}"))
    }
}

// [spec:drt:req:cli.repl.save/test]
#[tokio::test(flavor = "multi_thread")]
async fn save_writes_the_last_run_as_markdown() -> Result<(), String> {
    async fn step() -> Value {
        let fixture = Fixture::new(&reverse_then_upper());
        let lines = [
            ":save early.md",
            "viessu",
            "red m0[\x1b",
            ":save",
            ":save named.md",
            ":exit",
        ];
        let binary = fixture.session(&[], &lines);
        let read = |path: PathBuf| std::fs::read_to_string(path).ok();

        let elsewhere = tempfile::tempdir().unwrap();
        let in_elsewhere = |name: &str| elsewhere.path().join(name);
        let early = format!(":save {}", in_elsewhere("early.md").display());
        let named = format!(":save {}", in_elsewhere("named.md").display());
        let lines = [&early, "viessu", "red m0[\x1b", &named, ":exit"];
        let InProcess {
            mut shell,
            io,
            printed,
            saved,
        } = in_process(&lines, &[]);
        let bundle = open(&fixture.bundle()).await;
        let args = run_args(&fixture.bundle(), &[], None);
        let result = run_repl(&mut shell, &bundle, &args, io).await;
        json!({
            "binary": binary,
            "called": ended(result, &printed, &saved),
            "early": [
                fixture.path().join("early.md").exists(),
                in_elsewhere("early.md").exists(),
            ],
            "saved": [
                read(fixture.path().join("pipeline_debug.md")),
                read(fixture.path().join("named.md")),
                read(in_elsewhere("named.md")),
            ],
        })
    }
    saves_the_last_run_without_colour(step().await)
}

fn writes_each_value_then_runs_the_command(seen: Value) -> Result<(), String> {
    let wrote = |run: &str| {
        let run = &seen[run];
        let said = [&run["session"]["stderr"], &run["session"]["printed"]].map(text);
        said.concat().contains("Running")
            && run["output"] == "[\n  2\n]"
            && run["log"] == "{\n  \"first\": 1\n}[\n  2\n]"
            && run["bytes"] == json!(b"viessu")
    };
    if all_succeeded(&seen) && wrote("binary") && wrote("called") {
        Ok(())
    } else {
        Err(format!("--output-path gave {seen:#}"))
    }
}

// [spec:drt:req:cli.repl.output/test]
#[tokio::test(flavor = "multi_thread")]
async fn each_value_is_written_then_the_command_run() -> Result<(), String> {
    async fn step() -> Value {
        let mut seen = json!({});
        for how in ["binary", "called"] {
            let fixture = Fixture::new(&echoing("json"));
            let output = fixture.path().join("output.json");
            let log = fixture.path().join("log");
            let command = format!("cat >> {} <", log.display());
            let json_lines = [r#"{"first": 1}"#, "[2]", ":exit"];
            let bytes = Fixture::new(&echoing("bytes"));
            let written = bytes.path().join("written");
            let bytes_lines = ["viessu", ":exit"];
            if how == "binary" {
                let options = ["--output-path", output.to_str().unwrap(), "--command"];
                let options = [&options[..], &[&command]].concat();
                seen[how]["session"] = fixture.session(&options, &json_lines);
                let options = ["--output-path", written.to_str().unwrap()];
                seen[how]["bytes_session"] = bytes.session(&options, &bytes_lines);
            } else {
                let InProcess {
                    mut shell,
                    io,
                    printed,
                    saved,
                } = in_process(&json_lines, &[]);
                let bundle = open(&fixture.bundle()).await;
                let to = Some((output.as_path(), Some(command.as_str())));
                let args = run_args(&fixture.bundle(), &[], to);
                let result = run_repl(&mut shell, &bundle, &args, io).await;
                seen[how]["session"] = ended(result, &printed, &saved);

                let InProcess {
                    mut shell,
                    io,
                    printed,
                    saved,
                } = in_process(&bytes_lines, &[]);
                let bundle = open(&bytes.bundle()).await;
                let args = run_args(&bytes.bundle(), &[], Some((&written, None)));
                let result = run_repl(&mut shell, &bundle, &args, io).await;
                seen[how]["bytes_session"] = ended(result, &printed, &saved);
            }
            seen[how]["output"] = std::fs::read_to_string(&output).ok().into();
            seen[how]["log"] = std::fs::read_to_string(&log).ok().into();
            seen[how]["bytes"] = std::fs::read(&written).ok().into();
        }
        seen
    }
    writes_each_value_then_runs_the_command(step().await)
}
