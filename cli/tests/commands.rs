//! What `divvun-runtime` does before any subcommand runs, and the
//! subcommands that hand their work to another program.

mod support;

use support::{
    assert_failure, assert_success, reverse_then_upper, run_with_input, runtime, stderr, stdout,
    write_pipeline,
};

// [spec:drt:def:cli/test]
#[test]
fn help_lists_the_subcommands_but_dump_ast() {
    let output = runtime().arg("--help").output().unwrap();
    assert_success(&output);
    let help = stdout(&output);
    let listed = help
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .collect::<Vec<_>>();
    assert_eq!(
        listed,
        [
            "init",
            "bundle",
            "sync",
            "run",
            "list",
            "playground",
            "test",
            "help"
        ]
    );

    for subcommand in ["play", "dump-ast"] {
        let output = runtime().arg(subcommand).arg("--help").output().unwrap();
        assert_success(&output);
    }
}

// [spec:drt:def:cli/test]
#[test]
fn v_prints_the_version_and_runs_nothing() {
    let output = runtime()
        .args(["-V", "run", "--path", "/nowhere"])
        .output()
        .unwrap();
    assert_success(&output);
    assert_eq!(
        stdout(&output),
        format!("{}\n", divvun_runtime::version_line())
    );

    let output = runtime().arg("-VV").output().unwrap();
    assert_success(&output);
    let printed = stdout(&output);
    assert!(
        printed.starts_with(&format!(
            "{}\nVersionInfo {{",
            divvun_runtime::version_line()
        )),
        "{printed}"
    );
}

// [spec:drt:def:cli/test]
#[test]
fn logs_go_uncoloured_to_standard_error() {
    let dir = tempfile::tempdir().unwrap();
    write_pipeline(dir.path(), &reverse_then_upper());
    let run = |log: Option<&str>| {
        let mut command = runtime();
        command.arg("run").arg("--path").arg(dir.path());
        if let Some(log) = log {
            command.env("RUST_LOG", log);
        }
        run_with_input(&mut command, b"viessu")
    };

    let info = run(None);
    assert_success(&info);
    assert_eq!(stdout(&info), "USSEIV\n");
    assert!(stderr(&info).contains(" INFO "), "{}", stderr(&info));
    assert!(!stderr(&info).contains("DEBUG"), "{}", stderr(&info));
    assert!(!stderr(&info).contains('\x1b'), "{}", stderr(&info));

    let debug = run(Some("debug"));
    assert_success(&debug);
    assert_eq!(stdout(&debug), "USSEIV\n");
    assert!(stderr(&debug).contains("DEBUG"), "{}", stderr(&debug));

    let quiet = run(Some("error"));
    assert_success(&quiet);
    assert_eq!(stderr(&quiet), "");
}

// [spec:drt:def:cli/test]
#[test]
fn the_theme_is_named_by_option_or_variable() {
    let dir = tempfile::tempdir().unwrap();
    write_pipeline(dir.path(), &support::echoing("json"));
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
        let output = run_with_input(&mut command, br#"{"viessu": [1]}"#);
        assert_success(&output);
        stdout(&output)
    };

    let unthemed = run(None, None);
    let light = run(Some("InspiredGitHub"), None);
    assert_ne!(light, unthemed);
    assert_eq!(run(None, Some("InspiredGitHub")), light);
}

// [spec:drt:req:cli.no-command/test]
#[test]
fn no_subcommand_fails() {
    let output = runtime().output().unwrap();
    assert_failure(&output);
    assert!(
        stderr(&output).contains("No command specified"),
        "{}",
        stderr(&output)
    );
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

// [spec:drt:sem:cli.external+1/test]
#[test]
fn test_runs_deno_with_lib_path_set() {
    let dir = tempfile::tempdir().unwrap();
    let tests = dir.path().join("tests");
    std::fs::create_dir_all(tests.join("nested")).unwrap();
    std::fs::write(tests.join("nested/lib_path.ts"), LIB_PATH_TEST).unwrap();
    std::fs::write(tests.join("notes.txt"), "not a test").unwrap();
    let cli = env!("CARGO_BIN_EXE_divvun-runtime");

    let output = runtime()
        .args(["test", "--", cli])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_success(&output);
    assert!(stdout(&output).contains("1 passed"), "{}", stdout(&output));

    let output = runtime()
        .args(["test", "tests/nested/lib_path.ts", "--", "elsewhere"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    let failed = stdout(&output);
    assert!(failed.contains("1 failed"), "{failed}");
    assert!(failed.contains("LIB_PATH is"), "{failed}");
    assert!(!failed.contains("file://"), "a stack trace: {failed}");

    let empty = tempfile::tempdir().unwrap();
    for args in [&["test"][..], &["test", "."]] {
        let output = runtime()
            .args(args)
            .current_dir(empty.path())
            .output()
            .unwrap();
        assert_failure(&output);
        assert!(stderr(&output).contains("No"), "{}", stderr(&output));
    }
}

// [spec:drt:sem:cli.external+1/test]
#[cfg(unix)]
#[test]
fn playground_opens_the_path_in_drt_playground() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let opened = dir.path().join("opened");
    let playground = dir.path().join("playground");
    std::fs::write(
        &playground,
        format!(
            "#!/bin/sh\nprintf '%s' \"$1\" > {}\nexit \"$STATUS\"\n",
            opened.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&playground, std::fs::Permissions::from_mode(0o755)).unwrap();
    let bundle = dir.path().join("bundle");
    std::fs::create_dir_all(&bundle).unwrap();
    let real = |path: &std::path::Path| path.canonicalize().unwrap().display().to_string();

    for (args, cwd) in [
        (vec!["playground", "bundle"], dir.path().to_path_buf()),
        (vec!["play"], bundle.clone()),
    ] {
        let output = runtime()
            .args(&args)
            .current_dir(&cwd)
            .env("DRT_PLAYGROUND", &playground)
            .env("STATUS", "0")
            .output()
            .unwrap();
        assert_success(&output);
        assert_eq!(std::fs::read_to_string(&opened).unwrap(), real(&bundle));
    }

    let output = runtime()
        .args(["playground", "bundle"])
        .current_dir(dir.path())
        .env("DRT_PLAYGROUND", &playground)
        .env("STATUS", "3")
        .output()
        .unwrap();
    assert_failure(&output);
    assert!(
        stderr(&output).contains("Playground exited with status"),
        "{}",
        stderr(&output)
    );
}
