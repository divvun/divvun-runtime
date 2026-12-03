//! `run` given each type of entry, its input piped in.

use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

/// Runs `input` once through a pipeline that gives back what its entry, of
/// type `entry`, takes, and gives what `run` wrote to `--output-path`.
fn run(entry: &str, input: &[u8]) -> (Output, Option<Vec<u8>>) {
    let dir = tempfile::tempdir().unwrap();
    let pipeline = serde_json::json!({
        "entry": { "value_type": entry },
        "output": { "ref": "#/entry" },
        "commands": {}
    });
    std::fs::write(dir.path().join("pipeline.json"), pipeline.to_string()).unwrap();
    let written = dir.path().join("output");

    let mut child = Command::new(env!("CARGO_BIN_EXE_divvun-runtime"))
        .arg("run")
        .arg("--path")
        .arg(dir.path())
        .arg("--output-path")
        .arg(&written)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    (output, std::fs::read(&written).ok())
}

// [spec:drt:req:cli.run.entry-type/test]
// [spec:drt:req:cli.run.stdin/test]
#[test]
fn a_string_entry_takes_the_input_as_text() {
    let (output, written) = run("string", "viessu\n".as_bytes());
    assert!(output.status.success(), "{output:?}");
    assert_eq!(written.as_deref(), Some("viessu\n".as_bytes()));

    let (output, written) = run("string", &[0xff, 0xfe]);
    assert!(!output.status.success(), "{output:?}");
    assert!(written.is_none());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("not UTF-8"), "{stderr}");
}

// [spec:drt:req:cli.run.entry-type/test]
#[test]
fn a_bytes_entry_takes_the_input_undecoded() {
    let input = [0xff, 0x00, b'a', 0xfe, b'\n'];
    let (output, written) = run("bytes", &input);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(written.as_deref(), Some(&input[..]));
}

// [spec:drt:req:cli.run.entry-type/test]
#[test]
fn a_json_entry_takes_the_input_as_json() {
    let (output, written) = run("json", br#"{ "viessu": [1, "dat"] }"#);
    assert!(output.status.success(), "{output:?}");
    let written: serde_json::Value = serde_json::from_slice(&written.unwrap()).unwrap();
    assert_eq!(written, serde_json::json!({ "viessu": [1, "dat"] }));

    let (output, written) = run("json", b"viessu");
    assert!(!output.status.success(), "{output:?}");
    assert!(written.is_none());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("the input is not JSON"), "{stderr}");
}
