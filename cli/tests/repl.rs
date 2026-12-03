//! The REPL, driven as a user drives it: `run` starts it only when standard
//! input is a terminal, so these tests give the CLI one.
#![cfg(unix)]

use std::{
    io::Write,
    os::fd::{FromRawFd, OwnedFd},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const REVERSING_PIPELINE: &str = r##"{
    "entry": { "value_type": "string" },
    "output": { "ref": "rev" },
    "commands": {
        "rev": {
            "module": "example",
            "command": "reverse",
            "args": {},
            "input": { "ref": "#/entry" },
            "returns": "string"
        }
    }
}"##;

struct Session {
    stdout: String,
    stderr: String,
    history: Option<String>,
}

/// Opens a pseudo-terminal, giving its controlling side and the terminal.
fn open_pty() -> (std::fs::File, OwnedFd) {
    let (mut controller, mut terminal) = (0, 0);
    let status = unsafe {
        libc::openpty(
            &mut controller,
            &mut terminal,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(status, 0, "openpty: {}", std::io::Error::last_os_error());
    unsafe {
        (
            std::fs::File::from_raw_fd(controller),
            OwnedFd::from_raw_fd(terminal),
        )
    }
}

/// Starts the REPL on the reversing pipeline, types `lines` at it, and waits
/// for it to end of itself: the terminal stays open, so the REPL never sees
/// the end of its input.
fn session(lines: &[&str]) -> Session {
    session_on(REVERSING_PIPELINE, lines)
}

/// Starts the REPL on the pipeline whose `pipeline.json` is `pipeline`, as
/// [`session`] does.
fn session_on(pipeline: &str, lines: &[&str]) -> Session {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let bundle = dir.path().join("bundle");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&bundle).unwrap();
    std::fs::write(bundle.join("pipeline.json"), pipeline).unwrap();

    let (mut controller, terminal) = open_pty();
    let mut child = Command::new(env!("CARGO_BIN_EXE_divvun-runtime"))
        .arg("run")
        .arg("--path")
        .arg(&bundle)
        // A terminal rustyline does not drive, so it reads whole lines.
        .env("TERM", "dumb")
        // Moves the user's data directory, where the history is kept, so the
        // test never writes the user's own: macOS's Foundation takes the home
        // from CFFIXED_USER_HOME (it ignores HOME), and Linux's XDG lookup
        // from XDG_DATA_HOME.
        .env("CFFIXED_USER_HOME", &home)
        .env("XDG_DATA_HOME", &home)
        .stdin(Stdio::from(terminal))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    for line in lines {
        writeln!(controller, "{line}").unwrap();
    }

    let deadline = Instant::now() + Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            child.kill().unwrap();
            panic!("the REPL was still running after {lines:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "the REPL ended with {}",
        output.status
    );

    Session {
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
        history: find_history(&home),
    }
}

/// The REPL's history file under `home`, wherever the platform keeps the
/// user's data.
fn find_history(home: &Path) -> Option<String> {
    walkdir::WalkDir::new(home)
        .into_iter()
        .map(Result::unwrap)
        .find(|entry| entry.file_name() == "repl_history")
        .map(|entry| std::fs::read_to_string(entry.path()).unwrap())
}

/// The lines of a history file, without rustyline's version header.
fn entries(history: &str) -> Vec<&str> {
    history
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect()
}

// [spec:drt:req:cli.repl.history-exit/test]
#[test]
fn exit_saves_the_history() {
    let session = session(&["viessu", ":exit", "unread"]);

    assert!(session.stdout.contains("usseiv"), "{}", session.stdout);
    let history = session.history.expect(":exit left no history");
    assert_eq!(entries(&history), ["viessu", ":exit"]);
}

// [spec:drt:req:cli.repl.help/test]
#[test]
fn help_says_list_lists_the_pipelines_commands() {
    let session = session(&[":help", ":exit"]);
    let help = session.stdout.lines().collect::<Vec<_>>();

    assert!(
        help.contains(&":list - List the pipeline's commands"),
        "{}",
        session.stdout
    );
    assert!(
        help.contains(&":set <id> <value> - Set command <id>'s configuration to the JSON <value>"),
        "{}",
        session.stdout
    );
}

/// A pipeline that gives back what its entry, of type `entry`, takes.
fn echoing_pipeline(entry: &str) -> String {
    serde_json::json!({
        "entry": { "value_type": entry },
        "output": { "ref": "#/entry" },
        "commands": {}
    })
    .to_string()
}

// [spec:drt:req:cli.run.entry-type/test]
#[test]
fn a_line_goes_in_as_the_entry_type() {
    let bytes = session_on(&echoing_pipeline("bytes"), &["viessu", ":exit"]);
    assert!(bytes.stdout.contains("<<6 bytes>>"), "{}", bytes.stdout);

    let json = session_on(
        &echoing_pipeline("json"),
        &[r#"{"viessu": [1]}"#, "viessu", "[2]", ":exit"],
    );
    assert!(
        json.stdout.contains("{\n  \"viessu\": [\n    1\n  ]\n}"),
        "{}",
        json.stdout
    );
    assert!(json.stdout.contains("[\n  2\n]"), "{}", json.stdout);
    assert!(json.stderr.contains("not JSON"), "{}", json.stderr);
}
