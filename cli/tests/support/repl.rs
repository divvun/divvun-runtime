//! Running the REPL: on a terminal, as a user does, and in the test's own
//! process, on lines and keys a test scripts.

use std::{
    collections::VecDeque,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use divvun_runtime::bundle::Bundle;
use divvun_runtime_cli::{
    cli::RunArgs,
    command::run::{Lines, ReplIo},
    shell::Shell,
};
use futures_util::FutureExt;
use rustyline::error::ReadlineError;
use serde_json::{Value, json};

use super::cli::{Printed, called, ran, runtime, shell, text};
use super::definitions::write_pipeline;
use super::pty;
use super::reversing::pipeline_command;

/// A pipeline whose one step, `rev`, reverses its string entry.
pub fn reversing() -> Value {
    json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "rev" },
        "commands": { "rev": pipeline_command("example", "reverse", "#/entry", "string") }
    })
}

/// A directory to run the REPL in: the unpacked bundle it runs, under
/// `bundle`, and the home it keeps its history in, under `home`.
pub struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    pub fn new(definition: &Value) -> Fixture {
        let fixture = Fixture::empty();
        write_pipeline(&fixture.bundle(), definition);
        fixture
    }

    pub fn empty() -> Fixture {
        let fixture = Fixture {
            dir: tempfile::tempdir().unwrap(),
        };
        std::fs::create_dir_all(fixture.bundle()).unwrap();
        std::fs::create_dir_all(fixture.home()).unwrap();
        fixture
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn bundle(&self) -> PathBuf {
        self.path().join("bundle")
    }

    pub fn home(&self) -> PathBuf {
        self.path().join("home")
    }

    /// Starts the REPL on the bundle, with `args` after `run --path <bundle>`,
    /// in the fixture's directory.
    pub fn start(&self, args: &[&str]) -> Repl {
        let (controller, terminal) = pty::open_pty();
        let mut child = runtime()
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
    pub fn session(&self, args: &[&str], lines: &[&str]) -> Value {
        let mut repl = self.start(args);
        for line in lines {
            repl.type_line(line);
        }
        repl.end(self)
    }

    /// The REPL's history file, wherever the platform keeps the user's data.
    pub fn history(&self) -> Option<String> {
        walkdir::WalkDir::new(self.home())
            .into_iter()
            .map(Result::unwrap)
            .find(|entry| entry.file_name() == "repl_history")
            .map(|entry| std::fs::read_to_string(entry.path()).unwrap())
    }
}

/// A running REPL, and what it has printed so far.
pub struct Repl {
    child: Child,
    controller: std::fs::File,
    stdout: Arc<Mutex<Vec<u8>>>,
    reader: JoinHandle<()>,
}

impl Repl {
    pub fn type_line(&mut self, line: &str) {
        writeln!(self.controller, "{line}").unwrap();
    }

    pub fn type_bytes(&mut self, bytes: &[u8]) {
        self.controller.write_all(bytes).unwrap();
    }

    /// Waits until standard output holds `text` `times` times.
    pub fn wait_for(&self, text: &str, times: usize) {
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
    /// REPL never sees the end of its input. Gives whether it succeeded, what
    /// it printed, and the history it kept.
    pub fn end(mut self, fixture: &Fixture) -> Value {
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.child.try_wait().unwrap().is_none() {
            if Instant::now() > deadline {
                self.child.kill().unwrap();
                panic!("the REPL was still running");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut seen = ran(&self.child.wait_with_output().unwrap());
        self.reader.join().unwrap();
        seen["stdout"] = String::from_utf8(self.stdout.lock().unwrap().clone())
            .unwrap()
            .into();
        seen["history"] = fixture.history().into();
        seen
    }
}

/// Lines a test types at a REPL in its own process: each is read after the
/// prompt is printed, as a terminal shows it, and the end of them is the end
/// of the input.
pub struct Script {
    lines: VecDeque<String>,
    out: Printed,
    history: Vec<String>,
    saved: Arc<Mutex<Option<Vec<String>>>>,
}

impl Lines for Script {
    fn readline(&mut self, prompt: &str) -> Result<String, ReadlineError> {
        write!(self.out, "{prompt}")?;
        self.lines.pop_front().ok_or(ReadlineError::Eof)
    }

    fn add_history_entry(&mut self, line: &str) -> Result<(), ReadlineError> {
        self.history.push(line.into());
        Ok(())
    }

    fn save_history(&mut self) -> Result<(), ReadlineError> {
        *self.saved.lock().unwrap() = Some(self.history.clone());
        Ok(())
    }
}

/// A REPL to run in the test's process: its shell and what it reads, which
/// share what they print, and the history it saves.
pub struct InProcess {
    pub shell: Shell,
    pub io: ReplIo,
    pub printed: Printed,
    pub saved: Arc<Mutex<Option<Vec<String>>>>,
}

/// A REPL to run in the test's process that reads `lines`, and `keys` as
/// each step waits for one.
pub fn in_process(lines: &[&str], keys: &[u8]) -> InProcess {
    let (shell, printed) = shell();
    let saved = Arc::new(Mutex::new(None));
    let script = Script {
        lines: lines.iter().map(|line| line.to_string()).collect(),
        out: printed.clone(),
        history: Vec::new(),
        saved: saved.clone(),
    };
    let keys = Arc::new(Mutex::new(keys.iter().copied().collect::<VecDeque<_>>()));
    let key = move || {
        let key = keys.lock().unwrap().pop_front().expect("a key to press");
        async move { key }.boxed()
    };
    let io = ReplIo {
        lines: Box::new(script),
        out: Arc::new(Mutex::new(printed.clone())),
        key: Arc::new(key),
    };
    InProcess {
        shell,
        io,
        printed,
        saved,
    }
}

/// `run`'s arguments for the bundle at `path`, with `config` as `-c` gives
/// it and `output` as `--output-path` and `--command` give them.
pub fn run_args(path: &Path, config: &[&str], output: Option<(&Path, Option<&str>)>) -> RunArgs {
    RunArgs {
        path: Some(path.into()),
        input: None,
        config: config.iter().map(|c| c.to_string()).collect(),
        output_path: output.map(|(path, _)| path.into()),
        command: output.and_then(|(_, command)| command.map(Into::into)),
        skip_check: false,
        pipeline: None,
        break_after: None,
    }
}

pub async fn open(path: &Path) -> Bundle {
    Bundle::from_path(path).await.unwrap()
}

/// What the REPL run in the test's process gave, and the history it saved.
pub fn ended(
    result: miette::Result<()>,
    printed: &Printed,
    saved: &Mutex<Option<Vec<String>>>,
) -> Value {
    let mut seen = called(result, printed);
    seen["saved"] = saved.lock().unwrap().clone().into();
    seen
}

/// Whether every run in `seen` succeeded, the REPL ending of itself.
pub fn all_succeeded(seen: &Value) -> bool {
    match seen {
        Value::Object(fields) => fields.iter().all(|(name, field)| {
            if name == "success" {
                *field == true
            } else {
                all_succeeded(field)
            }
        }),
        Value::Array(items) => items.iter().all(all_succeeded),
        _ => true,
    }
}

/// The lines of a history file, without rustyline's version header.
pub fn entries(history: &Value) -> Vec<&str> {
    text(history)
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect()
}

/// What the REPL printed, without the colours a terminal would show.
pub fn uncoloured(printed: &Value) -> String {
    let printed = text(printed);
    let mut plain = String::with_capacity(printed.len());
    let mut rest = printed;
    while let Some(start) = rest.find("\x1b[") {
        plain.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after
            .find(|c: char| c.is_ascii_alphabetic())
            .map_or(after.len(), |end| end + 1);
        rest = &after[end..];
    }
    plain.push_str(rest);
    plain
}
