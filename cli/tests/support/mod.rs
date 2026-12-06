//! What the CLI's tests share. Each test file uses only some of it.
#![allow(dead_code)]

use std::{
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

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

pub fn run_with_input(command: &mut Command, input: &[u8]) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

pub fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "status: {}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn assert_failure(output: &Output) {
    assert!(
        !output.status.success(),
        "succeeded\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A command of a pipeline's definition, taking the value of `input` and
/// giving a value of type `returns`.
pub fn step(module: &str, command: &str, input: &str, returns: &str) -> Value {
    json!({
        "module": module,
        "command": command,
        "args": {},
        "input": { "ref": input },
        "returns": returns,
    })
}

/// A definition whose `rev` step reverses its string entry and whose `up`
/// step uppercases what `rev` gives, which the pipeline gives.
pub fn reverse_then_upper() -> Value {
    json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "up" },
        "commands": {
            "rev": step("example", "reverse", "#/entry", "string"),
            "up": step("example", "upper", "rev", "string"),
        }
    })
}

/// A definition that gives back what its entry, of type `entry`, takes.
pub fn echoing(entry: &str) -> Value {
    json!({
        "entry": { "value_type": entry },
        "output": { "ref": "#/entry" },
        "commands": {}
    })
}

pub fn write_pipeline(dir: &Path, definition: &Value) {
    std::fs::write(dir.join("pipeline.json"), definition.to_string()).unwrap();
}

/// Writes an unpacked bundle to `dir` whose `suggest` step runs
/// `divvun.suggest` on its string entry, a CG-3 stream, with a generator that
/// generates nothing. Its configuration's `format` decides what it gives: the
/// JSON report, or with `"cg"` the stream.
pub fn suggest_bundle(dir: &Path) {
    use hfst::{
        hfst_data_types::ImplementationType, hfst_output_stream::HfstOutputStream,
        hfst_transducer::HfstTransducer, transducer::Transducer,
    };

    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let generator = dir.join("assets/generator.hfstol");
    let empty =
        HfstTransducer::<Transducer>::read_in_att_format_file(&mut "0\n".as_bytes(), "@0@", false)
            .unwrap();
    let mut out = HfstOutputStream::new_filename(
        generator.to_str().unwrap(),
        ImplementationType::HFST_OLW_TYPE,
        true,
    )
    .unwrap();
    out.write(&empty).unwrap();
    out.close();

    write_pipeline(
        dir,
        &json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "suggest" },
            "commands": {
                "suggest": {
                    "module": "divvun",
                    "command": "suggest",
                    "args": { "model_path": { "type": "path", "value": "generator.hfstol" } },
                    "input": { "ref": "#/entry" },
                    "returns": "json"
                }
            }
        }),
    );
}

/// Opens a pseudo-terminal, giving its controlling side and the terminal.
#[cfg(unix)]
pub fn open_pty() -> (std::fs::File, std::os::fd::OwnedFd) {
    use std::os::fd::{FromRawFd, OwnedFd};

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
