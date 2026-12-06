//! Highlighting: the `syntax-highlight` crate the CLI highlights with, and
//! when the CLI highlights what it prints.

mod support;

use support::{assert_success, echoing, runtime, write_pipeline};
use syntax_highlight::{
    get_default_theme_for_background, highlight_to_html, highlight_to_terminal,
    highlight_to_terminal_with_theme,
};

/// The background a line of text between cohorts gets in the terminal.
const BETWEEN_COHORTS: &str = "\x1b[48;2;60;90;60m";

// [spec:drt:sem:cli.highlight/test]
#[test]
fn text_between_cohorts_gets_its_own_background() {
    let stream = "\"<viessu>\"\n\t\"viessu\" N\n  : \n";
    let highlighted = highlight_to_terminal(stream, "cg3");

    let lines = highlighted
        .strip_suffix("\x1b[0m")
        .unwrap()
        .split_inclusive('\n')
        .collect::<Vec<_>>();
    assert_eq!(lines.len(), 3, "{highlighted:?}");
    assert!(!lines[0].contains(BETWEEN_COHORTS), "{highlighted:?}");
    assert!(!lines[1].contains(BETWEEN_COHORTS), "{highlighted:?}");
    assert!(lines[2].starts_with(BETWEEN_COHORTS), "{highlighted:?}");
    assert!(lines[2].ends_with("\x1b[K\n"), "{highlighted:?}");
    assert!(highlighted.ends_with("\x1b[0m"), "{highlighted:?}");
}

// [spec:drt:sem:cli.highlight/test]
#[test]
fn tokens_get_24_bit_colours_from_the_theme() {
    let json = "{\"viessu\": [1]}\n";
    let highlighted = highlight_to_terminal(json, "json");
    assert!(highlighted.contains("\x1b[38;2;"), "{highlighted:?}");
    assert!(highlighted.contains("\x1b[48;2;"), "{highlighted:?}");
    assert!(highlighted.ends_with("\n\x1b[0m"), "{highlighted:?}");

    assert_eq!(highlight_to_terminal(json, "JSON"), highlighted);
    assert_eq!(highlight_to_terminal(json, "no such syntax"), json);

    let mocha = highlight_to_terminal_with_theme(json, "json", Some("base16-mocha.dark"), None);
    let unknown = highlight_to_terminal_with_theme(json, "json", Some("no such theme"), None);
    let light = highlight_to_terminal_with_theme(json, "json", Some("InspiredGitHub"), None);
    assert_eq!(mocha, highlighted);
    assert_eq!(unknown, highlighted);
    assert_ne!(light, highlighted);

    assert_eq!(get_default_theme_for_background(true), "base16-mocha.dark");
    assert_eq!(
        get_default_theme_for_background(false),
        "base16-ocean.light"
    );
}

// [spec:drt:sem:cli.highlight/test]
#[test]
fn a_background_runs_to_each_lines_end() {
    let background = syntax_highlight::ThemeColor {
        r: 1,
        g: 2,
        b: 3,
        a: 255,
    };
    let highlighted = highlight_to_terminal_with_theme("[1,\n2]\n", "json", None, Some(background));
    for line in highlighted.trim_end_matches("\x1b[0m").lines() {
        assert!(line.starts_with("\x1b[48;2;1;2;3m"), "{highlighted:?}");
        assert!(line.ends_with("\x1b[K"), "{highlighted:?}");
        assert!(!line[1..].contains("\x1b[48;2;"), "{highlighted:?}");
    }
}

// [spec:drt:sem:cli.highlight/test]
#[test]
fn html_escapes_the_text_and_marks_between_cohorts() {
    let html = highlight_to_html("\"<viessu>\"\n: <b>&\n", "cg3");
    assert!(html.starts_with("<span style=\"color:#"), "{html}");
    assert!(html.contains("&quot;&lt;</span>"), "{html}");
    let marked = html
        .split("<span style=\"background-color: rgba(100, 150, 100, 0.2);\">")
        .nth(1)
        .unwrap();
    assert!(marked.contains("&lt;b&gt;&amp;"), "{html}");
    assert!(!html.contains("<b>"), "{html}");

    assert_eq!(highlight_to_html("<b>", "no such syntax"), "&lt;b&gt;");
}

/// What `run` prints to a terminal for a JSON value, with `env` set.
#[cfg(unix)]
fn printed_to_a_terminal(env: &[(&str, &str)]) -> String {
    use std::io::{Read, Write};
    use std::process::Stdio;

    let dir = tempfile::tempdir().unwrap();
    write_pipeline(dir.path(), &echoing("json"));
    let (mut controller, terminal) = support::open_pty();
    let mut child = runtime()
        .arg("run")
        .arg("--path")
        .arg(dir.path())
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::from(terminal))
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"viessu": [1]}"#)
        .unwrap();
    let reader = std::thread::spawn(move || {
        let mut printed = Vec::new();
        let mut chunk = [0; 4096];
        // The terminal's side gives an error, not an end, once the last
        // process holding it has closed it.
        while let Ok(n @ 1..) = controller.read(&mut chunk) {
            printed.extend_from_slice(&chunk[..n]);
        }
        printed
    });
    let output = child.wait_with_output().unwrap();
    assert_success(&output);
    String::from_utf8(reader.join().unwrap()).unwrap()
}

// [spec:drt:sem:cli.highlight/test]
#[cfg(unix)]
#[test]
fn a_terminal_gets_colour_as_its_variables_say() {
    let coloured = |env: &[(&str, &str)]| printed_to_a_terminal(env).contains("\x1b[38;2;");

    assert!(!coloured(&[("TERM", "dumb")]));
    for term in ["xterm", "screen", "tmux", "ansi", "vt100-color", "foo-256"] {
        assert!(coloured(&[("TERM", term)]), "{term}");
    }
    for env in [
        [("TERM", "dumb"), ("COLORTERM", "truecolor")],
        [("TERM", "dumb"), ("COLORTERM", "24bit")],
        [("TERM", "dumb"), ("WT_SESSION", "1")],
        [("TERM", "dumb"), ("TERM_PROGRAM", "x")],
        [("TERM", "dumb"), ("FORCE_COLOR", "1")],
    ] {
        assert!(coloured(&env), "{env:?}");
    }
    assert!(!coloured(&[("TERM", "dumb"), ("COLORTERM", "256")]));
    assert!(!coloured(&[("TERM", "xterm"), ("NO_COLOR", "1")]));
    assert!(!coloured(&[("NO_COLOR", "1"), ("FORCE_COLOR", "1")]));
}

// [spec:drt:sem:cli.highlight/test]
#[cfg(unix)]
#[test]
fn the_shell_highlights_only_for_a_terminal() {
    use std::io::Read;
    use std::process::Stdio;

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("pipeline.ts"),
        r#"import { Command, StringEntry } from "./.divvun-rt/mod.ts";
import * as example from "./.divvun-rt/example.ts";

export default function reversed(entry: StringEntry): Command {
  return example.reverse("rev", entry);
}
"#,
    )
    .unwrap();
    let dump = |env: &[(&str, &str)], terminal: bool| {
        let mut command = runtime();
        command
            .arg("dump-ast")
            .arg(dir.path())
            .envs(env.iter().copied());
        if !terminal {
            let output = command.output().unwrap();
            assert_success(&output);
            return String::from_utf8(output.stdout).unwrap();
        }
        let (mut controller, terminal) = support::open_pty();
        let mut child = command
            .stdout(Stdio::from(terminal))
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // The command holds the terminal open until it is dropped, and the
        // reader below reads until no process holds it.
        drop(command);
        let reader = std::thread::spawn(move || {
            let mut printed = Vec::new();
            let mut chunk = [0; 4096];
            while let Ok(n @ 1..) = controller.read(&mut chunk) {
                printed.extend_from_slice(&chunk[..n]);
            }
            printed
        });
        assert!(child.wait().unwrap().success());
        String::from_utf8(reader.join().unwrap()).unwrap()
    };

    assert!(dump(&[("TERM", "xterm")], true).contains("\x1b[38;2;"));
    assert!(!dump(&[("TERM", "xterm"), ("NO_COLOR", "1")], true).contains('\x1b'));
    assert!(!dump(&[("TERM", "xterm"), ("FORCE_COLOR", "1")], false).contains('\x1b'));
}
