//! Highlighting: the `syntax-highlight` crate the CLI highlights with, and
//! when the CLI highlights what it prints.

mod support {
    #[cfg(unix)]
    pub mod cli;
    #[cfg(unix)]
    pub mod colour;
    #[cfg(unix)]
    pub mod definitions;
    #[cfg(unix)]
    pub mod pty;
}

use serde_json::{Value, json};
#[cfg(unix)]
use support::cli::{called, ran, runtime, shell, text};
#[cfg(unix)]
use support::colour::{colour_variables, takes_colour};
#[cfg(unix)]
use support::{definitions, pty};
#[cfg(unix)]
use syntax_highlight::supports_color;
use syntax_highlight::{
    get_default_theme_for_background, highlight_to_html, highlight_to_terminal,
    highlight_to_terminal_with_theme,
};

/// The background a line of text between cohorts gets in the terminal.
const BETWEEN_COHORTS: &str = "\x1b[48;2;60;90;60m";

fn marks_only_the_line_between_cohorts(highlighted: String) -> Result<(), String> {
    let lines = highlighted
        .strip_suffix("\x1b[0m")
        .map(|lines| lines.split_inclusive('\n').collect::<Vec<_>>());
    let marked = lines.as_ref().is_some_and(|lines| {
        lines.len() == 3
            && !lines[0].contains(BETWEEN_COHORTS)
            && !lines[1].contains(BETWEEN_COHORTS)
            && lines[2].starts_with(BETWEEN_COHORTS)
            && lines[2].ends_with("\x1b[K\n")
    });
    if marked {
        Ok(())
    } else {
        Err(format!("the stream was highlighted as {highlighted:?}"))
    }
}

// [spec:drt:sem:cli.highlight/test]
#[test]
fn text_between_cohorts_gets_its_own_background() -> Result<(), String> {
    fn step() -> String {
        let stream = "\"<viessu>\"\n\t\"viessu\" N\n  : \n";
        highlight_to_terminal_with_theme(stream, "cg3", None, None)
    }
    marks_only_the_line_between_cohorts(step())
}

fn colours_each_token_as_the_theme_says(seen: Value) -> Result<(), String> {
    let json = "{\"viessu\": [1]}\n";
    let highlighted = seen["json"].as_str().unwrap_or_default();
    let themed = highlighted.contains("\x1b[38;2;")
        && highlighted.contains("\x1b[48;2;")
        && highlighted.ends_with("\n\x1b[0m");
    if themed
        && seen["by_name"] == highlighted
        && seen["no_syntax"] == json
        && seen["mocha"] == highlighted
        && seen["no_theme"] == highlighted
        && seen["light"] != highlighted
        && seen["dark_default"] == "base16-mocha.dark"
        && seen["light_default"] == "base16-ocean.light"
    {
        Ok(())
    } else {
        Err(format!("the themes gave {seen:#}"))
    }
}

// [spec:drt:sem:cli.highlight/test]
#[test]
fn tokens_get_24_bit_colours_from_the_theme() -> Result<(), String> {
    fn step() -> Value {
        let json = "{\"viessu\": [1]}\n";
        let themed = |theme| highlight_to_terminal_with_theme(json, "json", Some(theme), None);
        json!({
            "json": highlight_to_terminal(json, "json"),
            "by_name": highlight_to_terminal(json, "JSON"),
            "no_syntax": highlight_to_terminal(json, "no such syntax"),
            "mocha": themed("base16-mocha.dark"),
            "no_theme": themed("no such theme"),
            "light": themed("InspiredGitHub"),
            "dark_default": get_default_theme_for_background(true),
            "light_default": get_default_theme_for_background(false),
        })
    }
    colours_each_token_as_the_theme_says(step())
}

fn gives_each_line_the_background_to_its_end(highlighted: String) -> Result<(), String> {
    let lines = highlighted.trim_end_matches("\x1b[0m").lines();
    let backed = lines.clone().count() == 2
        && lines.into_iter().all(|line| {
            line.starts_with("\x1b[48;2;1;2;3m")
                && line.ends_with("\x1b[K")
                && !line[1..].contains("\x1b[48;2;")
        });
    if backed {
        Ok(())
    } else {
        Err(format!("the background gave {highlighted:?}"))
    }
}

// [spec:drt:sem:cli.highlight/test]
#[test]
fn a_background_runs_to_each_lines_end() -> Result<(), String> {
    fn step() -> String {
        let background = syntax_highlight::ThemeColor {
            r: 1,
            g: 2,
            b: 3,
            a: 255,
        };
        highlight_to_terminal_with_theme("[1,\n2]\n", "json", None, Some(background))
    }
    gives_each_line_the_background_to_its_end(step())
}

fn escapes_and_marks_the_html(html: Vec<String>) -> Result<(), String> {
    let mark = "<span style=\"background-color: rgba(100, 150, 100, 0.2);\">";
    let marked = html[0]
        .split(mark)
        .nth(1)
        .is_some_and(|marked| marked.contains("&lt;b&gt;&amp;"));
    if html[0].starts_with("<span style=\"color:#")
        && html[0].contains("&quot;&lt;</span>")
        && marked
        && !html[0].contains("<b>")
        && html[1] == "&lt;b&gt;"
    {
        Ok(())
    } else {
        Err(format!("the HTML is {html:?}"))
    }
}

// [spec:drt:sem:cli.highlight/test]
#[test]
fn html_escapes_the_text_and_marks_between_cohorts() -> Result<(), String> {
    fn step() -> Vec<String> {
        let cohorts = highlight_to_html("\"<viessu>\"\n: <b>&\n", "cg3");
        let unknown = highlight_to_html("<b>", "no such syntax");
        Vec::from([cohorts, unknown])
    }
    escapes_and_marks_the_html(step())
}

/// Reads what processes print to the terminal `controller` controls, until
/// none holds it open.
#[cfg(unix)]
fn read_until_closed(mut controller: std::fs::File) -> std::thread::JoinHandle<String> {
    use std::io::Read;

    std::thread::spawn(move || {
        let mut printed = Vec::new();
        let mut chunk = [0; 4096];
        // The terminal's side gives an error, not an end, once the last
        // process holding it has closed it.
        while let Ok(n @ 1..) = controller.read(&mut chunk) {
            printed.extend_from_slice(&chunk[..n]);
        }
        String::from_utf8(printed).unwrap()
    })
}

/// Whether `run` coloured what it printed to a terminal for a JSON value,
/// with `env` set, and whether it succeeded.
#[cfg(unix)]
fn coloured_on_a_terminal(env: &[(&str, &str)]) -> Value {
    use std::io::Write;
    use std::process::Stdio;

    let dir = tempfile::tempdir().unwrap();
    definitions::write_pipeline(dir.path(), &definitions::echoing("json"));
    let (controller, terminal) = pty::open_pty();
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
    let reader = read_until_closed(controller);
    let output = child.wait_with_output().unwrap();
    let printed = reader.join().unwrap();
    json!({ "run": ran(&output), "coloured": printed.contains("\x1b[38;2;") })
}

#[cfg(unix)]
fn colours_as_the_variables_say(seen: Value) -> Result<(), String> {
    let expected = json!({
        "TERM=dumb": false,
        "TERM=xterm": true,
        "TERM=screen": true,
        "TERM=tmux": true,
        "TERM=ansi": true,
        "TERM=vt100-color": true,
        "TERM=foo-256": true,
        "TERM=dumb COLORTERM=truecolor": true,
        "TERM=dumb COLORTERM=24bit": true,
        "TERM=dumb WT_SESSION=1": true,
        "TERM=dumb TERM_PROGRAM=x": true,
        "TERM=dumb FORCE_COLOR=1": true,
        "TERM=dumb COLORTERM=256": false,
        "TERM=xterm NO_COLOR=1": false,
        "NO_COLOR=1 FORCE_COLOR=1": false,
    });
    let succeeded = seen["succeeded"] == true;
    let here = seen["supports_color"] == takes_colour(&seen["variables"]);
    if succeeded && seen["coloured"] == expected && here {
        Ok(())
    } else {
        Err(format!("the variables gave {seen:#}"))
    }
}

// [spec:drt:sem:cli.highlight/test]
#[cfg(unix)]
#[test]
fn a_terminal_gets_colour_as_its_variables_say() -> Result<(), String> {
    fn step() -> Value {
        let cases: [&[(&str, &str)]; 15] = [
            &[("TERM", "dumb")],
            &[("TERM", "xterm")],
            &[("TERM", "screen")],
            &[("TERM", "tmux")],
            &[("TERM", "ansi")],
            &[("TERM", "vt100-color")],
            &[("TERM", "foo-256")],
            &[("TERM", "dumb"), ("COLORTERM", "truecolor")],
            &[("TERM", "dumb"), ("COLORTERM", "24bit")],
            &[("TERM", "dumb"), ("WT_SESSION", "1")],
            &[("TERM", "dumb"), ("TERM_PROGRAM", "x")],
            &[("TERM", "dumb"), ("FORCE_COLOR", "1")],
            &[("TERM", "dumb"), ("COLORTERM", "256")],
            &[("TERM", "xterm"), ("NO_COLOR", "1")],
            &[("NO_COLOR", "1"), ("FORCE_COLOR", "1")],
        ];
        let mut coloured = serde_json::Map::new();
        let mut succeeded = true;
        for env in cases {
            let named = env.iter().map(|(name, value)| format!("{name}={value}"));
            let seen = coloured_on_a_terminal(env);
            succeeded &= seen["run"]["success"] == true;
            coloured.insert(
                named.collect::<Vec<_>>().join(" "),
                seen["coloured"].clone(),
            );
        }
        let supported = supports_color();
        json!({
            "coloured": coloured,
            "succeeded": succeeded,
            "variables": colour_variables(),
            "supports_color": supported,
        })
    }
    colours_as_the_variables_say(step())
}

#[cfg(unix)]
fn highlights_only_for_a_terminal(seen: Value) -> Result<(), String> {
    let json = "{\"viessu\": [1]}";
    if seen["succeeded"] == true
        && text(&seen["terminal"]).contains("\x1b[38;2;")
        && !text(&seen["refused"]).contains('\x1b')
        && !text(&seen["piped"]).contains('\x1b')
        && seen["shell"] == json!({ "success": true, "error": null, "printed": json })
    {
        Ok(())
    } else {
        Err(format!("the shell printed {seen:#}"))
    }
}

// [spec:drt:sem:cli.highlight/test]
#[cfg(unix)]
#[test]
fn the_shell_highlights_only_for_a_terminal() -> Result<(), String> {
    fn step() -> Value {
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
                let piped = String::from_utf8(output.stdout).unwrap();
                return json!({ "success": output.status.success(), "printed": piped });
            }
            let (controller, terminal) = pty::open_pty();
            let mut child = command
                .stdout(Stdio::from(terminal))
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            // The command holds the terminal open until it is dropped, and the
            // reader reads until no process holds it.
            drop(command);
            let reader = read_until_closed(controller);
            let success = child.wait().unwrap().success();
            json!({ "success": success, "printed": reader.join().unwrap() })
        };
        let runs = [
            dump(&[("TERM", "xterm")], true),
            dump(&[("TERM", "xterm"), ("NO_COLOR", "1")], true),
            dump(&[("TERM", "xterm"), ("FORCE_COLOR", "1")], false),
        ];

        let (mut shell, printed) = shell();
        let result = shell.print_highlighted_stdout("{\"viessu\": [1]}", "json");
        json!({
            "terminal": runs[0]["printed"],
            "refused": runs[1]["printed"],
            "piped": runs[2]["printed"],
            "succeeded": runs.iter().all(|run| run["success"] == true),
            "shell": called(result, &printed),
        })
    }
    highlights_only_for_a_terminal(step())
}
