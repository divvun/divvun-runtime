//! What every test of the CLI uses: its binary, run as a process, and a
//! shell that keeps what a command prints when it runs in the test's own
//! process.

use std::{
    io::Write,
    process::{Command, Output},
    sync::{Arc, Mutex},
};

use divvun_runtime_cli::shell::Shell;
use serde_json::{Value, json};

/// The CLI, run without the variables of the test's own environment that
/// change what it prints: a theme, colour forced or refused, a log level, and
/// anything that says the terminal takes colour.
pub fn runtime() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_divvun-runtime"));
    for var in [
        "DRT_THEME",
        "FORCE_COLOR",
        "NO_COLOR",
        "COLORTERM",
        "TERM",
        "WT_SESSION",
        "TERM_PROGRAM",
        "RUST_LOG",
    ] {
        command.env_remove(var);
    }
    command
}

/// Whether a run of the CLI succeeded, and what it printed.
pub fn ran(output: &Output) -> Value {
    json!({
        "success": output.status.success(),
        "stdout": String::from_utf8_lossy(&output.stdout),
        "stderr": String::from_utf8_lossy(&output.stderr),
    })
}

/// The text of `value`, or nothing when it holds none.
pub fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// What a shell [`shell`] made has printed, to standard output and standard
/// error together.
#[derive(Clone, Default)]
pub struct Printed(Arc<Mutex<Vec<u8>>>);

impl Printed {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

impl Write for Printed {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A shell for a command run in the test's process, without colour, and
/// what it prints.
pub fn shell() -> (Shell, Printed) {
    let printed = Printed::default();
    (Shell::from_write(Box::new(printed.clone())), printed)
}

/// What a command run in the test's process gave: whether it succeeded, its
/// error, and what it printed.
pub fn called<E: std::fmt::Display>(result: Result<(), E>, printed: &Printed) -> Value {
    json!({
        "success": result.is_ok(),
        "error": result.err().map(|error| error.to_string()),
        "printed": printed.text(),
    })
}
