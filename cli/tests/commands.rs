//! What `divvun-runtime` does before any subcommand runs, and the
//! subcommands that hand their work to another program.

mod support {
    pub mod cli;
    pub mod definitions;
    pub mod input;
    pub mod piped;
    pub mod reversing;
}

use divvun_runtime_cli::{Usage, cli::TestArgs, command::test::test, run_cli};
#[cfg(unix)]
use divvun_runtime_cli::{cli::PlaygroundArgs, command::playground::playground};
use serde_json::{Value, json};
use support::cli::{called, ran, runtime, shell, text};
use support::definitions::{echoing, write_pipeline};
use support::input::run_with_input;
use support::piped::piped;
use support::reversing::reverse_then_upper;

fn subcommands(help: &str) -> Vec<&str> {
    help.lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .collect()
}

fn lists_the_subcommands_but_dump_ast(seen: Value) -> Result<(), String> {
    let expected = [
        "init",
        "bundle",
        "sync",
        "run",
        "list",
        "playground",
        "test",
        "help",
    ];
    let printed = &seen["printed"];
    let listed = [
        subcommands(text(&printed["stdout"])),
        subcommands(text(&seen["parsed"])),
    ];
    if printed["success"] == true
        && listed.iter().all(|listed| *listed == expected)
        && seen["accepted"] == json!({ "play": true, "dump-ast": true })
    {
        Ok(())
    } else {
        Err(format!("--help gave {seen:#}"))
    }
}

// [spec:drt:def:cli/test]
#[tokio::test]
async fn help_lists_the_subcommands_but_dump_ast() -> Result<(), String> {
    async fn step() -> Value {
        let printed = ran(&runtime().arg("--help").output().unwrap());
        let mut accepted = serde_json::Map::new();
        for subcommand in ["play", "dump-ast"] {
            let output = runtime().arg(subcommand).arg("--help").output().unwrap();
            accepted.insert(subcommand.into(), output.status.success().into());
        }
        let (mut shell, _) = shell();
        let parsed = run_cli(&mut shell, ["divvun-runtime", "--help"], piped(b""))
            .await
            .err()
            .and_then(|report| {
                let usage = report.downcast_ref::<Usage>();
                usage.map(|Usage(help)| help.to_string())
            });
        json!({ "printed": printed, "parsed": parsed, "accepted": accepted })
    }
    lists_the_subcommands_but_dump_ast(step().await)
}

fn prints_the_version_and_nothing_else(seen: Value) -> Result<(), String> {
    let line = divvun_runtime::version_line();
    let short = &seen["short"];
    let long = &seen["long"];
    if short["success"] == true
        && short["stdout"] == format!("{line}\n")
        && long["success"] == true
        && text(&long["stdout"]).starts_with(&format!("{line}\nVersionInfo {{"))
        && seen["called"] == json!({ "success": true, "error": null, "printed": "" })
    {
        Ok(())
    } else {
        Err(format!("-V gave {seen:#}"))
    }
}

// [spec:drt:def:cli/test]
#[tokio::test]
async fn v_prints_the_version_and_runs_nothing() -> Result<(), String> {
    async fn step() -> Value {
        let nowhere = ["-V", "run", "--path", "/nowhere"];
        let short = ran(&runtime().args(nowhere).output().unwrap());
        let long = ran(&runtime().arg("-VV").output().unwrap());
        let (mut shell, printed) = shell();
        let args = std::iter::once("divvun-runtime").chain(nowhere);
        let result = run_cli(&mut shell, args, piped(b"")).await;
        json!({ "short": short, "long": long, "called": called(result, &printed) })
    }
    prints_the_version_and_nothing_else(step().await)
}

fn logs_only_to_standard_error_uncoloured(seen: Value) -> Result<(), String> {
    let stderr = |run: &str| text(&seen[run]["stderr"]).to_owned();
    let info = stderr("info");
    let wrong = [
        ("info", "the result", seen["info"]["stdout"] != "USSEIV\n"),
        ("info", "an INFO line", !info.contains(" INFO ")),
        ("info", "no DEBUG line", info.contains("DEBUG")),
        ("info", "no colour", info.contains('\x1b')),
        ("debug", "the result", seen["debug"]["stdout"] != "USSEIV\n"),
        ("debug", "a DEBUG line", !stderr("debug").contains("DEBUG")),
        ("error", "no log", !stderr("error").is_empty()),
    ];
    let succeeded = ["info", "debug", "error"]
        .iter()
        .all(|run| seen[run]["success"] == true);
    let called = json!({ "success": true, "error": null, "printed": "USSEIV\n" });
    match wrong.iter().find(|(_, _, wrong)| *wrong) {
        Some((run, missing, _)) => Err(format!("the {run} run lacks {missing}: {seen:#}")),
        None if succeeded && seen["called"] == called => Ok(()),
        None => Err(format!("a run failed: {seen:#}")),
    }
}

// [spec:drt:def:cli/test]
#[tokio::test(flavor = "multi_thread")]
async fn logs_go_uncoloured_to_standard_error() -> Result<(), String> {
    async fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        write_pipeline(dir.path(), &reverse_then_upper());
        let run = |log: Option<&str>| {
            let mut command = runtime();
            command.arg("run").arg("--path").arg(dir.path());
            if let Some(log) = log {
                command.env("RUST_LOG", log);
            }
            ran(&run_with_input(&mut command, b"viessu"))
        };
        let (info, debug, error) = (run(None), run(Some("debug")), run(Some("error")));

        let (mut shell, printed) = shell();
        let args = [
            "divvun-runtime",
            "run",
            "--path",
            dir.path().to_str().unwrap(),
        ];
        let result = run_cli(&mut shell, args, piped(b"viessu")).await;
        json!({
            "info": info,
            "debug": debug,
            "error": error,
            "called": called(result, &printed),
        })
    }
    logs_only_to_standard_error_uncoloured(step().await)
}

fn the_option_and_the_variable_name_one_theme(seen: Value) -> Result<(), String> {
    let printed = |run: &str| &seen[run]["stdout"];
    let succeeded = ["unthemed", "option", "variable"]
        .iter()
        .all(|run| seen[run]["success"] == true);
    if succeeded
        && printed("option") != printed("unthemed")
        && printed("variable") == printed("option")
        && seen["set"] == "InspiredGitHub"
        && seen["called"]["error"] == "No command specified"
    {
        Ok(())
    } else {
        Err(format!("the themes gave {seen:#}"))
    }
}

// [spec:drt:def:cli/test]
#[tokio::test]
async fn the_theme_is_named_by_option_or_variable() -> Result<(), String> {
    async fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        write_pipeline(dir.path(), &echoing("json"));
        let run = |option: Option<&str>, variable: Option<&str>| {
            let mut command = runtime();
            command.env("FORCE_COLOR", "1");
            if let Some(theme) = option {
                command.args(["--theme", theme]);
            }
            if let Some(theme) = variable {
                command.env("DRT_THEME", theme);
            }
            command.arg("run").arg("--path").arg(dir.path());
            ran(&run_with_input(&mut command, br#"{"viessu": [1]}"#))
        };
        let unthemed = run(None, None);
        let option = run(Some("InspiredGitHub"), None);
        let variable = run(None, Some("InspiredGitHub"));

        let (mut shell, printed) = shell();
        let args = ["divvun-runtime", "--theme", "InspiredGitHub"];
        let result = run_cli(&mut shell, args, piped(b"")).await;
        json!({
            "unthemed": unthemed,
            "option": option,
            "variable": variable,
            "set": shell.theme(),
            "called": called(result, &printed),
        })
    }
    the_option_and_the_variable_name_one_theme(step().await)
}

fn fails_with_no_command_specified(seen: Value) -> Result<(), String> {
    let binary = &seen["binary"];
    let said = "No command specified";
    if binary["success"] == false
        && text(&binary["stderr"]).contains(said)
        && seen["called"]["error"] == said
    {
        Ok(())
    } else {
        Err(format!("no subcommand gave {seen:#}"))
    }
}

// [spec:drt:req:cli.no-command/test]
#[tokio::test]
async fn no_subcommand_fails() -> Result<(), String> {
    async fn step() -> Value {
        let binary = ran(&runtime().output().unwrap());
        let (mut shell, printed) = shell();
        let result = run_cli(&mut shell, ["divvun-runtime"], piped(b"")).await;
        json!({ "binary": binary, "called": called(result, &printed) })
    }
    fails_with_no_command_specified(step().await)
}

/// A Deno test that passes when `LIB_PATH` names the program the test's first
/// argument names, and it may read the environment and load libraries.
const LIB_PATH_TEST: &str = r#"
Deno.test("LIB_PATH is the CLI", () => {
  const ffi = Deno.permissions.querySync({ name: "ffi" }).state;
  if (ffi !== "granted") throw new Error(`ffi is ${ffi}`);
  const path = Deno.env.get("LIB_PATH");
  if (path !== Deno.args[0]) throw new Error(`LIB_PATH is ${path}`);
  // Deno would refuse this file were it checked.
  const unchecked: number = "unchecked";
});
"#;

fn runs_the_tests_deno_finds(seen: Value) -> Result<(), String> {
    let passed = &seen["passed"];
    let failed = &seen["failed"];
    let failure = text(&failed["stdout"]);
    let none_found = seen["none"].as_array().is_some_and(|runs| {
        runs.len() == 2
            && runs
                .iter()
                .all(|run| run["success"] == false && text(&run["stderr"]).contains("No"))
    });
    if passed["success"] == true
        && text(&passed["stdout"]).contains("1 passed")
        && seen["failed_status"] == 1
        && failure.contains("1 failed")
        && failure.contains("LIB_PATH is")
        && !failure.contains("file://")
        && none_found
        && text(&seen["called"]["error"]).contains("No")
    {
        Ok(())
    } else {
        Err(format!("test gave {seen:#}"))
    }
}

// [spec:drt:sem:cli.external+1/test]
#[tokio::test]
async fn test_runs_deno_with_lib_path_set() -> Result<(), String> {
    async fn step() -> Value {
        let dir = tempfile::tempdir().unwrap();
        let tests = dir.path().join("tests");
        std::fs::create_dir_all(tests.join("nested")).unwrap();
        std::fs::write(tests.join("nested/lib_path.ts"), LIB_PATH_TEST).unwrap();
        std::fs::write(tests.join("notes.txt"), "not a test").unwrap();
        let cli = env!("CARGO_BIN_EXE_divvun-runtime");

        let passed = runtime()
            .args(["test", "--", cli])
            .current_dir(dir.path())
            .output()
            .unwrap();
        let failed = runtime()
            .args(["test", "tests/nested/lib_path.ts", "--", "elsewhere"])
            .current_dir(dir.path())
            .output()
            .unwrap();

        let empty = tempfile::tempdir().unwrap();
        let none = [&["test"][..], &["test", "."]].map(|args| {
            let output = runtime().args(args).current_dir(empty.path()).output();
            ran(&output.unwrap())
        });
        let (mut shell, printed) = shell();
        let args = TestArgs {
            files: vec![empty.path().into()],
            script_args: Vec::new(),
        };
        let result = test(&mut shell, args).await;
        json!({
            "passed": ran(&passed),
            "failed": ran(&failed),
            "failed_status": failed.status.code(),
            "none": none,
            "called": called(result, &printed),
        })
    }
    runs_the_tests_deno_finds(step().await)
}

#[cfg(unix)]
fn opens_the_path_it_was_given(seen: Value) -> Result<(), String> {
    let bundle = &seen["bundle"];
    let opened_it = |run: &Value| run["success"] == true && run["opened"] == *bundle;
    let failed = &seen["failed"];
    let opened = seen["opened"]
        .as_array()
        .is_some_and(|runs| runs.len() == 3 && runs.iter().all(opened_it));
    if opened
        && failed["success"] == false
        && text(&failed["stderr"]).contains("Playground exited with status")
    {
        Ok(())
    } else {
        Err(format!("playground gave {seen:#}"))
    }
}

// [spec:drt:sem:cli.external+1/test]
#[cfg(unix)]
#[test]
fn playground_opens_the_path_in_drt_playground() -> Result<(), String> {
    fn step() -> Value {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let opened = dir.path().join("opened");
        let fake = dir.path().join("playground");
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\nprintf '%s' \"$1\" > {}\nexit \"${{STATUS:-0}}\"\n",
                opened.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let bundle = dir.path().join("bundle");
        std::fs::create_dir_all(&bundle).unwrap();
        let read_opened = || std::fs::read_to_string(&opened).unwrap();

        let mut runs = Vec::new();
        for (args, cwd) in [
            (vec!["playground", "bundle"], dir.path().to_path_buf()),
            (vec!["play"], bundle.clone()),
        ] {
            let output = runtime()
                .args(&args)
                .current_dir(&cwd)
                .env("DRT_PLAYGROUND", &fake)
                .env("STATUS", "0")
                .output()
                .unwrap();
            runs.push(json!({ "success": output.status.success(), "opened": read_opened() }));
        }
        let (mut shell, _) = shell();
        let args = PlaygroundArgs {
            path: Some(bundle.clone()),
        };
        let result = playground(&mut shell, args, Some(fake.clone()));
        runs.push(json!({ "success": result.is_ok(), "opened": read_opened() }));

        let failed = runtime()
            .args(["playground", "bundle"])
            .current_dir(dir.path())
            .env("DRT_PLAYGROUND", &fake)
            .env("STATUS", "3")
            .output()
            .unwrap();
        json!({
            "bundle": bundle.canonicalize().unwrap(),
            "opened": runs,
            "failed": ran(&failed),
        })
    }
    opens_the_path_it_was_given(step())
}
