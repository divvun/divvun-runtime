//! The REPL, driven as a user drives it: `run` starts it only when standard
//! input is a terminal, so these tests give the CLI one.
#![cfg(unix)]

mod support;

use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use support::{echoing, reverse_then_upper, step, suggest_bundle, write_pipeline};

/// A pipeline whose one step, `rev`, reverses its string entry.
fn reversing() -> Value {
    json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "rev" },
        "commands": { "rev": step("example", "reverse", "#/entry", "string") }
    })
}

/// A directory to run the REPL in: the unpacked bundle it runs, under
/// `bundle`, and the home it keeps its history in, under `home`.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new(definition: &Value) -> Fixture {
        let fixture = Fixture::empty();
        write_pipeline(&fixture.bundle(), definition);
        fixture
    }

    fn empty() -> Fixture {
        let fixture = Fixture {
            dir: tempfile::tempdir().unwrap(),
        };
        std::fs::create_dir_all(fixture.bundle()).unwrap();
        std::fs::create_dir_all(fixture.home()).unwrap();
        fixture
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn bundle(&self) -> PathBuf {
        self.path().join("bundle")
    }

    fn home(&self) -> PathBuf {
        self.path().join("home")
    }

    /// Starts the REPL on the bundle, with `args` after `run --path <bundle>`,
    /// in the fixture's directory.
    fn start(&self, args: &[&str]) -> Repl {
        let (controller, terminal) = support::open_pty();
        let mut child = support::runtime()
            .arg("run")
            .arg("--path")
            .arg(self.bundle())
            .args(args)
            .current_dir(self.path())
            // A terminal rustyline does not drive, so it reads whole lines.
            .env("TERM", "dumb")
            // Moves the user's data directory, where the history is kept, so
            // the test never writes the user's own: macOS's Foundation takes
            // the home from CFFIXED_USER_HOME (it ignores HOME), and Linux's
            // XDG lookup from XDG_DATA_HOME.
            .env("CFFIXED_USER_HOME", self.home())
            .env("XDG_DATA_HOME", self.home())
            .stdin(Stdio::from(terminal))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = Arc::new(Mutex::new(Vec::new()));
        let reader = {
            let mut pipe = child.stdout.take().unwrap();
            let stdout = stdout.clone();
            std::thread::spawn(move || {
                let mut chunk = [0; 4096];
                loop {
                    match pipe.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => stdout.lock().unwrap().extend_from_slice(&chunk[..n]),
                    }
                }
            })
        };
        Repl {
            child,
            controller,
            stdout,
            reader,
        }
    }

    /// Starts the REPL with `args`, types `lines` at it, and waits for it to
    /// end of itself, as [`Repl::end`] does.
    fn session(&self, args: &[&str], lines: &[&str]) -> Session {
        let mut repl = self.start(args);
        for line in lines {
            repl.type_line(line);
        }
        repl.end(self)
    }

    /// The REPL's history file, wherever the platform keeps the user's data.
    fn history(&self) -> Option<String> {
        walkdir::WalkDir::new(self.home())
            .into_iter()
            .map(Result::unwrap)
            .find(|entry| entry.file_name() == "repl_history")
            .map(|entry| std::fs::read_to_string(entry.path()).unwrap())
    }
}

/// A running REPL, and what it has printed so far.
struct Repl {
    child: Child,
    controller: std::fs::File,
    stdout: Arc<Mutex<Vec<u8>>>,
    reader: JoinHandle<()>,
}

impl Repl {
    fn type_line(&mut self, line: &str) {
        writeln!(self.controller, "{line}").unwrap();
    }

    fn type_bytes(&mut self, bytes: &[u8]) {
        self.controller.write_all(bytes).unwrap();
    }

    /// Waits until standard output holds `text` `times` times.
    fn wait_for(&self, text: &str, times: usize) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let printed = String::from_utf8_lossy(&self.stdout.lock().unwrap()).into_owned();
            if printed.matches(text).count() >= times {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the REPL printed no {text:?} after {printed}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits for the REPL to end of itself: the terminal stays open, so the
    /// REPL never sees the end of its input.
    fn end(mut self, fixture: &Fixture) -> Session {
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.child.try_wait().unwrap().is_none() {
            if Instant::now() > deadline {
                self.child.kill().unwrap();
                panic!("the REPL was still running");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut stderr = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        let status = self.child.wait().unwrap();
        self.reader.join().unwrap();
        let stdout = String::from_utf8(self.stdout.lock().unwrap().clone()).unwrap();
        assert!(
            status.success(),
            "the REPL ended with {status}\nstdout: {stdout}\nstderr: {stderr}"
        );
        Session {
            stdout,
            stderr,
            history: fixture.history(),
        }
    }
}

struct Session {
    stdout: String,
    stderr: String,
    history: Option<String>,
}

/// Starts the REPL on the reversing pipeline, types `lines` at it, and waits
/// for it to end.
fn session(lines: &[&str]) -> Session {
    session_on(&reversing(), lines)
}

/// Starts the REPL on the pipeline `definition`, as [`session`] does.
fn session_on(definition: &Value, lines: &[&str]) -> Session {
    Fixture::new(definition).session(&[], lines)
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

// [spec:drt:req:cli.run.entry-type/test]
#[test]
fn a_line_goes_in_as_the_entry_type() {
    let bytes = session_on(&echoing("bytes"), &["viessu", ":exit"]);
    assert!(bytes.stdout.contains("<<6 bytes>>"), "{}", bytes.stdout);

    let json = session_on(
        &echoing("json"),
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

// [spec:drt:sem:cli.repl+2/test]
#[test]
fn each_step_and_the_result_are_printed() {
    let session = session_on(&reverse_then_upper(), &["viessu", ":exit"]);

    let expected = format!(
        "Divvun Runtime v{} - type :help for commands\n\
         >> [rev] example::reverse() -> string\nusseiv\n\
         [up] example::upper() -> string\nUSSEIV\n\
         \n\x1b[1;32m[result]\x1b[0m\nUSSEIV\n>> ",
        env!("CARGO_PKG_VERSION")
    );
    assert!(
        session.stdout.starts_with(&expected),
        "{:?}",
        session.stdout
    );
}

// [spec:drt:sem:cli.repl+2/test]
#[test]
fn history_is_read_then_kept_at_the_end() {
    let fixture = Fixture::new(&reversing());
    fixture.session(&[], &["first", ":exit"]);

    // Control-D at the start of a line ends the terminal's input.
    let mut repl = fixture.start(&[]);
    repl.type_line("second");
    repl.type_bytes(b"\x04");
    let session = repl.end(&fixture);

    assert!(session.stdout.contains("dnoces"), "{}", session.stdout);
    let history = session.history.expect("the end of input left no history");
    assert_eq!(entries(&history), ["first", ":exit", "second"]);
}

// [spec:drt:sem:cli.repl+2/test]
#[test]
fn failing_line_is_logged_and_reading_goes_on() {
    let failing = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "rev" },
        "commands": {
            "json": step("cg3", "to_json", "#/entry", "json"),
            "rev": step("example", "reverse", "json", "string"),
        }
    });
    let session = session_on(&failing, &["viessu", ":list", ":exit"]);

    assert!(session.stderr.contains("ERROR"), "{}", session.stderr);
    assert!(!session.stdout.contains("[result]"), "{}", session.stdout);
    assert!(
        session
            .stdout
            .contains("json: cg3::to_json() -> json\nrev: example::reverse() -> string\n"),
        "{}",
        session.stdout
    );
}

// [spec:drt:sem:cli.repl.commands+1/test]
#[test]
fn list_ast_config_and_unknown_commands() {
    let definition = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "rev" },
        "commands": {
            "up": step("example", "upper", "#/entry", "string"),
            "rev": step("example", "reverse", "up", "string"),
        }
    });
    let fixture = Fixture::new(&definition);
    let session = fixture.session(
        &["-c", "up=[1]"],
        &[
            ":list",
            ":ast",
            ":config",
            ":nothing here",
            ":exit",
            ":list",
        ],
    );

    let lists = session
        .stdout
        .matches("up: example::upper() -> string\nrev: example::reverse() -> string\n")
        .count();
    assert_eq!(lists, 1, "{}", session.stdout);
    let ast_start = session.stdout.find(">> {").unwrap() + 3;
    let ast_end = ast_start + session.stdout[ast_start..].find("\n}\n").unwrap() + 2;
    let ast: Value = serde_json::from_str(&session.stdout[ast_start..ast_end]).unwrap();
    assert_eq!(ast["commands"]["rev"]["input"]["ref"], "up", "{ast}");
    assert_eq!(ast["output"]["ref"], "rev", "{ast}");
    assert!(
        session
            .stdout
            .contains(">> {\n  \"up\": [\n    1\n  ]\n}\n"),
        "{}",
        session.stdout
    );
    assert!(
        session.stderr.contains("Unknown command: :nothing"),
        "{}",
        session.stderr
    );
}

// [spec:drt:req:cli.repl.set/test]
#[test]
fn set_restarts_the_pipeline_with_the_configuration() {
    let fixture = Fixture::empty();
    suggest_bundle(&fixture.bundle());
    let session = fixture.session(
        &[],
        &[
            r#""<viessu>""#,
            r#":set suggest {"format":    "cg",  "ignore": ["a  b"]}"#,
            r#""<viessu>""#,
            ":set",
            ":set suggest {nope",
            ":set elsewhere 1",
            ":config",
            ":exit",
        ],
    );

    let results = session.stdout.split("[result]").skip(1).collect::<Vec<_>>();
    assert_eq!(results.len(), 2, "{}", session.stdout);
    assert!(results[0].contains("\"errors\": []"), "{}", results[0]);
    assert!(results[1].contains("\"<viessu>\"\n"), "{}", results[1]);
    assert!(!results[1].contains("errors"), "{}", results[1]);
    assert!(
        session.stderr.contains("Missing id name"),
        "{}",
        session.stderr
    );
    assert!(
        session.stderr.contains("Failed to parse value"),
        "{}",
        session.stderr
    );
    let config = json!({
        "suggest": { "format": "cg", "ignore": ["a b"] },
        "elsewhere": 1
    });
    assert!(
        session
            .stdout
            .contains(&serde_json::to_string_pretty(&config).unwrap()),
        "{}",
        session.stdout
    );
}

// [spec:drt:req:cli.repl.breakpoint/test]
#[test]
fn a_breakpoint_stops_the_line_at_its_command() {
    let session = session_on(
        &reverse_then_upper(),
        &[
            ":breakpoint rev",
            ":breakpoint nothing",
            "viessu",
            ":breakpoint clear",
            "first",
            ":breakpoint up",
            ":breakpoint",
            "second",
            ":exit",
        ],
    );

    let runs = session.stdout.split(">> ").collect::<Vec<_>>();
    let stopped = runs.iter().find(|run| run.contains("usseiv")).unwrap();
    assert_eq!(
        *stopped,
        "[rev] example::reverse() -> string\nusseiv\n[rev] <-> [Breakpoint hit]\n"
    );
    assert!(
        session.stderr.contains("Command 'nothing' not found"),
        "{}",
        session.stderr
    );
    for (line, result) in [("first", "TSRIF"), ("second", "DNOCES")] {
        let run = runs.iter().find(|run| run.contains(result)).unwrap();
        assert!(run.contains("[result]"), "{line}: {run}");
        assert!(!run.contains("Breakpoint hit"), "{line}: {run}");
    }
}

// [spec:drt:req:cli.repl.step/test]
#[test]
fn stepping_waits_for_a_key_at_each_command() {
    let fixture = Fixture::new(&reverse_then_upper());
    let prompt = "<-> [Any to continue, Esc to stop]";
    let mut repl = fixture.start(&[]);

    repl.type_line(":step");
    repl.type_line("viessu");
    repl.wait_for(&format!("[rev] {prompt}"), 1);
    repl.type_bytes(b"x");
    repl.wait_for(&format!("[up] {prompt}"), 1);
    repl.type_bytes(b" ");
    repl.wait_for("[result]", 1);

    repl.type_line("stop");
    repl.wait_for(&format!("[rev] {prompt}"), 2);
    repl.type_bytes(b"\x1b");
    repl.type_line(":step");
    repl.type_line("on");
    repl.type_line(":exit");
    let session = repl.end(&fixture);

    let runs = session.stdout.split(">> ").collect::<Vec<_>>();
    let stepped = runs.iter().find(|run| run.contains("usseiv")).unwrap();
    assert!(stepped.contains(&format!("[up] {prompt}")), "{stepped}");
    assert!(stepped.contains("[result]"), "{stepped}");
    let stopped = runs.iter().find(|run| run.contains("pots")).unwrap();
    assert!(!stopped.contains("[up]"), "{stopped}");
    let unstepped = runs.iter().find(|run| run.contains("no\n")).unwrap();
    assert!(!unstepped.contains(prompt), "{unstepped}");
    assert!(unstepped.contains("[result]"), "{unstepped}");
    assert!(
        session.stderr.contains("Stepping enabled"),
        "{}",
        session.stderr
    );
    assert!(
        session.stderr.contains("Stepping disabled"),
        "{}",
        session.stderr
    );
}

// [spec:drt:req:cli.repl.save/test]
#[test]
fn save_writes_the_last_run_as_markdown() {
    let fixture = Fixture::new(&reverse_then_upper());
    let session = fixture.session(
        &[],
        &[
            ":save early.md",
            "viessu",
            "red m0[\x1b",
            ":save",
            ":save named.md",
            ":exit",
        ],
    );

    assert!(
        session.stderr.contains("No pipeline run to export"),
        "{}",
        session.stderr
    );
    assert!(!fixture.path().join("early.md").exists());
    let saved = std::fs::read_to_string(fixture.path().join("pipeline_debug.md")).unwrap();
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
    assert_eq!(saved, expected);
    assert_eq!(
        std::fs::read_to_string(fixture.path().join("named.md")).unwrap(),
        expected
    );
}

// [spec:drt:req:cli.repl.output/test]
#[test]
fn each_value_is_written_then_the_command_run() {
    let fixture = Fixture::new(&echoing("json"));
    let output = fixture.path().join("output.json");
    let log = fixture.path().join("log");
    let command = format!("cat >> {} <", log.display());
    let session = fixture.session(
        &[
            "--output-path",
            output.to_str().unwrap(),
            "--command",
            &command,
        ],
        &[r#"{"first": 1}"#, "[2]", ":exit"],
    );

    assert!(session.stderr.contains("Running"), "{}", session.stderr);
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "[\n  2\n]");
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "{\n  \"first\": 1\n}[\n  2\n]"
    );

    let bytes = Fixture::new(&echoing("bytes"));
    let written = bytes.path().join("written");
    bytes.session(
        &["--output-path", written.to_str().unwrap()],
        &["viessu", ":exit"],
    );
    assert_eq!(std::fs::read(&written).unwrap(), b"viessu");
}
