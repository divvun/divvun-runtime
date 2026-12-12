use std::{
    borrow::Cow,
    io::{self, IsTerminal, Read, Write},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use miette::IntoDiagnostic;

use divvun_runtime::{
    ast::{Command, ValueType},
    bundle::Bundle,
    modules::{PipelineEvent, PipelineValue, TapOutput},
};
use futures_util::{FutureExt, StreamExt};
use pathos::AppDirs;
use rustyline::{
    Helper,
    completion::Completer,
    error::ReadlineError,
    highlight::{CmdKind, Highlighter},
    hint::Hinter,
    validate::Validator,
};
use serde_json::Map;
use termcolor::Color;
use tokio::{io::AsyncReadExt as _, sync::RwLock};

use crate::{
    cli::{DebugDumpAstArgs, RunArgs},
    shell::Shell,
};

use super::utils;

// Themed helper for rustyline that applies background/foreground colors
// [spec:drt:sem:cli.repl+2]
struct ThemedHelper {
    background: String,
    foreground: String,
}

impl ThemedHelper {
    fn new(colors: Option<&syntax_highlight::CommandColors>) -> Self {
        if let Some(colors) = colors {
            Self {
                background: colors.background.clone(),
                foreground: colors.foreground.clone(),
            }
        } else {
            Self {
                background: String::new(),
                foreground: String::new(),
            }
        }
    }
}

impl Completer for ThemedHelper {
    type Candidate = String;
}

impl Hinter for ThemedHelper {
    type Hint = String;
}

impl Validator for ThemedHelper {}

impl Highlighter for ThemedHelper {
    fn highlight_prompt<'b, 's: 'b, 'p: 'b>(
        &'s self,
        prompt: &'p str,
        _default: bool,
    ) -> Cow<'b, str> {
        if self.background.is_empty() {
            Cow::Borrowed(prompt)
        } else {
            Cow::Owned(format!("{}{}", self.background, prompt))
        }
    }

    fn highlight<'l>(&self, line: &'l str, _pos: usize) -> Cow<'l, str> {
        if self.background.is_empty() {
            Cow::Borrowed(line)
        } else {
            Cow::Owned(format!("{}{}{}", self.background, self.foreground, line))
        }
    }

    fn highlight_char(&self, _line: &str, _pos: usize, _kind: CmdKind) -> bool {
        !self.background.is_empty()
    }
}

impl Helper for ThemedHelper {}

// [spec:drt:req:cli.run.print]
fn format_input_highlighted(
    input: &PipelineValue,
    command: Option<&Command>,
    theme: Option<&str>,
    override_bg: Option<syntax_highlight::ThemeColor>,
) -> String {
    // Don't emit ANSI colour when stdout isn't a terminal (e.g. piped to a file
    // or another command), unless colour is explicitly forced via FORCE_COLOR.
    // Mirrors how coreutils' `--color=auto` behaves (#39).
    let use_color = syntax_highlight::supports_color()
        && (std::env::var("FORCE_COLOR").is_ok() || io::stdout().is_terminal());
    if !use_color {
        return format!("{:#}", input);
    }

    match input {
        PipelineValue::Json(j) => {
            let json = serde_json::to_string_pretty(j).unwrap();
            syntax_highlight::highlight_to_terminal_with_theme(&json, "json", theme, override_bg)
        }
        PipelineValue::String(s) => {
            let syntax = command
                .and_then(|cmd| cmd.kind.as_deref())
                .filter(|k| *k == "cg3");

            if let Some("cg3") = syntax {
                syntax_highlight::highlight_to_terminal_with_theme(s, "cg3", theme, override_bg)
            } else {
                s.clone()
            }
        }
        _ => format!("{:#}", input),
    }
}

// [spec:drt:req:cli.run.print]
fn print_input_highlighted(
    shell: &mut Shell,
    input: &PipelineValue,
    command: Option<&Command>,
) -> miette::Result<()> {
    let theme_bg = shell.theme().and_then(|theme_name| {
        syntax_highlight::get_theme_by_name(theme_name)
            .map(|theme| syntax_highlight::extract_command_colors(theme).1)
    });

    let formatted = format_input_highlighted(input, command, shell.theme(), theme_bg);
    io::Write::write_all(shell.out(), formatted.as_bytes()).into_diagnostic()?;
    // A CG3 stream already ends in a newline; terminating it again would print a
    // blank line that isn't in the value.
    if !matches!(input, PipelineValue::String(s) if s.ends_with('\n')) {
        writeln!(shell.out()).into_diagnostic()?;
    }
    shell.out().flush().into_diagnostic()?;
    Ok(())
}

pub fn dump_ast(shell: &mut Shell, args: DebugDumpAstArgs) -> miette::Result<()> {
    let value = divvun_runtime::ts::pipeline::dump_ast(&args.path)?;
    let json = serde_json::to_string_pretty(&value).unwrap();
    shell
        .print_highlighted_stdout(&json, "json")
        .into_diagnostic()?;
    Ok(())
}

// fn tap((i, j): (usize, usize), cmd: &Command, input: &PipelineValue) {
//     match input {
//         PipelineValue::String(s) => println!("[{i}] {cmd}\n{s}"),
//         PipelineValue::Bytes(b) => println!("[{i}] {cmd}\nbytes: {}", b.len()),
//         PipelineValue::Json(j) => println!("[{i}] {cmd}\n{}", serde_json::to_string_pretty(j).unwrap()),
//         PipelineValue::Multiple(x) => {
//             for (n, input) in x.iter().enumerate() {
//                 print!("[{n}]:");
//                 tap((i, j), &cmd, input);
//             }
//         }
//         PipelineValue::ArrayString(x) => {
//             for (n, input) in x.iter().enumerate() {
//                 print!("[{n}]:");
//                 tap((i, j), &cmd, &PipelineValue::String(input.clone()));
//             }
//         }
//         PipelineValue::ArrayBytes(x) => {
//             for (n, input) in x.iter().enumerate() {
//                 print!("[{n}]:");
//                 tap((i, j), &cmd, &PipelineValue::Bytes(input.clone()));
//             }
//         }
//     }
// }

// fn step_tap((i, j): (usize, usize), cmd: &Command, input: &PipelineValue) {
//     tap((i, j), cmd, input);
//     if i + 1 < j {
//         print!("[{i}] <->");
//         std::io::stdout().flush().unwrap();
//         std::io::stdin().lines().next();
//     }
// }

#[derive(Clone)]
struct TapEvent {
    key: String,
    command: Command,
    event: PipelineEvent,
}

// [spec:drt:req:cli.repl.save]
#[derive(Clone)]
struct PipelineRun {
    input: String,
    events: Vec<TapEvent>,
}

// [spec:drt:sem:cli.repl+2]
// [spec:drt:req:cli.repl.output]
// [spec:drt:sem:cli.repl.commands+1]
// [spec:drt:req:cli.repl.set]
// [spec:drt:req:cli.repl.step]
// [spec:drt:req:cli.repl.breakpoint]
// [spec:drt:req:cli.repl.save]
// [spec:drt:req:cli.repl.history-exit]
// [spec:drt:req:cli.repl.help]
// [spec:drt:req:cli.run.entry-type]
async fn run_repl(shell: &mut Shell, bundle: &Bundle, args: &RunArgs) -> miette::Result<()> {
    let dirs = pathos::user::AppDirs::new("Divvun Runtime").into_diagnostic()?;
    std::fs::create_dir_all(dirs.data_dir()).into_diagnostic()?;

    let history_path = dirs.data_dir().join("repl_history");

    // Extract command colors from theme BEFORE creating editor
    let (cmd_colors, theme_bg) = shell
        .theme()
        .and_then(|theme_name| {
            syntax_highlight::get_theme_by_name(theme_name)
                .map(syntax_highlight::extract_command_colors)
        })
        .map(|(colors, bg)| (Some(colors), Some(bg)))
        .unwrap_or((None, None));

    // Create themed editor
    let helper = ThemedHelper::new(cmd_colors.as_ref());
    let mut rl = rustyline::Editor::new().into_diagnostic()?;
    rl.set_helper(Some(helper));
    if rl.load_history(&history_path).is_err() {
        // Do nothing
    }

    let is_stepping = Arc::new(AtomicBool::new(false));

    // Print welcome message with theme background if available
    if let Some(ref colors) = cmd_colors {
        println!(
            "{}Divvun Runtime v{} - type :help for commands\x1b[K\x1b[0m",
            colors.background,
            env!("CARGO_PKG_VERSION")
        );
    } else {
        println!(
            "Divvun Runtime v{} - type :help for commands",
            env!("CARGO_PKG_VERSION")
        );
    }

    let mut config = parse_config(&args.config)?;
    let breakpoint: Arc<RwLock<Option<String>>> = Arc::new(RwLock::new(None));

    // Buffer to store the last pipeline run
    let last_run: Arc<Mutex<Option<PipelineRun>>> = Arc::new(Mutex::new(None));
    let current_events: Arc<Mutex<Vec<TapEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let current_events_clone = current_events.clone();

    let tap_stepping = is_stepping.clone();
    let tap_breakpoint = breakpoint.clone();
    let theme = shell.theme().map(|s| s.to_string());

    // Prompt is simple - ThemedHelper::highlight_prompt applies theming
    let prompt = ">> ";

    // Clone cmd_colors before it's moved into the tap closure
    let output_cmd_colors = cmd_colors.clone();

    let tap = Arc::new(move |key: &str, cmd: &Command, event: &PipelineEvent| {
        let current_events_clone = current_events_clone.clone();
        let tap_breakpoint = tap_breakpoint.clone();
        let tap_stepping = tap_stepping.clone();
        let cmd_colors_clone = cmd_colors.clone();
        let theme_bg_clone = theme_bg;

        // Print with theme colors applied to background
        if let Some(ref colors) = cmd_colors_clone {
            println!(
                "{}[{}] {}\x1b[K\x1b[0m",
                colors.background,
                key,
                cmd.as_str(Some(colors))
            );
        } else {
            println!("[{}] {}", key, cmd.as_str(None));
        }

        match event {
            PipelineEvent::Value(input) => {
                let formatted =
                    format_input_highlighted(input, Some(cmd), theme.as_deref(), theme_bg_clone);
                // format_input_highlighted returns content with \x1b[K per line and final \x1b[0m
                println!("{}", formatted);
            }
            _ => {
                if let Some(ref colors) = cmd_colors_clone {
                    print!("{}{:#}\x1b[K", colors.background, event);
                    println!("\x1b[0m");
                } else {
                    println!("{:#}", event);
                }
            }
        }

        // Store the event for the current run
        if let Ok(mut events) = current_events_clone.lock() {
            events.push(TapEvent {
                key: key.to_string(),
                command: cmd.clone(),
                event: event.clone(),
            });
        }

        let key = key.to_string();

        async move {
            if tap_breakpoint.read().await.as_deref() == Some(&key) {
                if let Some(ref colors) = cmd_colors_clone {
                    println!(
                        "{}[{}] <-> [Breakpoint hit]\x1b[K\x1b[0m",
                        colors.background, key
                    );
                } else {
                    println!("[{}] <-> [Breakpoint hit]", key);
                }
                TapOutput::Stop
            } else if tap_stepping.load(Ordering::Relaxed) {
                use crossterm::terminal;
                if let Some(ref colors) = cmd_colors_clone {
                    println!(
                        "{}[{}] <-> [Any to continue, Esc to stop]\x1b[K\x1b[0m",
                        colors.background, key
                    );
                } else {
                    println!("[{}] <-> [Any to continue, Esc to stop]", key);
                }

                terminal::enable_raw_mode().unwrap();
                let buf = tokio::io::stdin().read_u8().await.unwrap();
                terminal::disable_raw_mode().unwrap();

                if buf == 0x1B {
                    TapOutput::Stop
                } else {
                    TapOutput::Continue
                }
            } else {
                TapOutput::Continue
            }
        }
        .boxed()
    });

    let mut pipe = bundle
        .create_with_tap(config.clone(), tap.clone())
        .await
        .into_diagnostic()?;

    loop {
        let readline = rl.readline(prompt);
        let line = match readline {
            Ok(line) => {
                rl.add_history_entry(&line).into_diagnostic()?;

                line
            }
            Err(ReadlineError::Interrupted) => {
                print!("\x1b[0m");
                std::io::stdout().flush().ok();
                break;
            }
            Err(ReadlineError::Eof) => {
                print!("\x1b[0m");
                std::io::stdout().flush().ok();
                break;
            }
            Err(err) => {
                shell.error(err).into_diagnostic()?;
                print!("\x1b[0m");
                std::io::stdout().flush().ok();
                break;
            }
        };

        if line.starts_with(":") {
            let mut chunks = line.split_ascii_whitespace();
            let command = chunks.next().unwrap();

            match command {
                ":help" => {
                    println!("Available commands:");
                    println!(":help - Display this help message");
                    println!(":list - List the pipeline's commands");
                    println!(":step - Enable/disable stepping through pipeline");
                    println!(":ast - Display the parsed AST");
                    println!(":config - Display the current configuration");
                    println!(
                        ":set <id> <value> - Set command <id>'s configuration to the JSON <value>"
                    );
                    println!(":breakpoint [command_id|clear] - Set/clear breakpoint at command");
                    println!(":save [filename] - Export last run as markdown");
                    println!(":exit - Exit the REPL");
                    println!();
                }
                ":exit" => break,
                ":list" => {
                    for (id, command) in bundle.definition().commands.iter() {
                        println!("{}: {}", id, command);
                    }
                    println!();
                }
                ":ast" => {
                    let json = serde_json::to_string_pretty(&**bundle.definition()).unwrap();
                    shell
                        .print_highlighted_stdout(&json, "json")
                        .into_diagnostic()?;
                    println!();
                }
                ":step" => {
                    let cur = is_stepping.fetch_xor(true, Ordering::Relaxed);

                    if !cur {
                        shell.status("Stepping", "enabled").into_diagnostic()?;
                    } else {
                        shell.status("Stepping", "disabled").into_diagnostic()?;
                    }
                }
                ":config" => {
                    let json = serde_json::to_string_pretty(&config).unwrap();
                    shell
                        .print_highlighted_stdout(&json, "json")
                        .into_diagnostic()?;
                    println!();
                }
                ":save" => {
                    let filename = chunks.next().unwrap_or("pipeline_debug.md");
                    match save_markdown(&last_run, filename) {
                        Ok(()) => shell
                            .status("Saved", format!("Debug log to {}", filename))
                            .into_diagnostic()?,
                        Err(e) => shell
                            .error(format!("Failed to save: {}", e))
                            .into_diagnostic()?,
                    }
                }
                ":set" => {
                    let Some(var) = chunks.next() else {
                        shell.error("Missing id name").into_diagnostic()?;
                        continue;
                    };
                    let value = chunks.collect::<Vec<_>>().join(" ");
                    let value = match serde_json::from_str::<serde_json::Value>(&value) {
                        Ok(v) => v,
                        Err(e) => {
                            shell
                                .error(format!("Failed to parse value: {}", e))
                                .into_diagnostic()?;
                            continue;
                        }
                    };

                    shell
                        .status("Setting", format!("{var} = {value:?}"))
                        .into_diagnostic()?;
                    config
                        .as_object_mut()
                        .unwrap()
                        .insert(var.to_string(), value);
                    pipe = bundle
                        .create_with_tap(config.clone(), tap.clone())
                        .await
                        .into_diagnostic()?;
                }
                ":breakpoint" => {
                    let arg = chunks.next();
                    let mut breakpoint_guard = breakpoint.write().await;
                    match arg {
                        Some("clear") | None => {
                            *breakpoint_guard = None;
                            shell.status("Breakpoint", "cleared").into_diagnostic()?;
                        }
                        Some(id) => {
                            if bundle.definition().commands.contains_key(id) {
                                *breakpoint_guard = Some(id.to_string());
                                shell
                                    .status("Breakpoint", format!("set at command '{}'", id))
                                    .into_diagnostic()?;
                            } else {
                                shell
                                    .error(format!("Command '{}' not found", id))
                                    .into_diagnostic()?;
                                continue;
                            }
                        }
                    }
                }
                unknown => {
                    shell
                        .error(format!("Unknown command: {}", unknown))
                        .into_diagnostic()?;
                }
            }
            continue;
        }

        let entry = bundle.definition().entry.value_type;
        let input = match entry_value(entry, line.clone().into_bytes()) {
            Ok(input) => input,
            Err(e) => {
                shell.error(e).into_diagnostic()?;
                continue;
            }
        };

        // Clear the events for the new run
        if let Ok(mut events) = current_events.lock() {
            events.clear();
        }

        // let result = if is_stepping {
        //     bundle
        //         .run_pipeline_with_tap(
        //             PipelineValue::String(line.to_string()),
        //             config.clone(),
        //             step_tap,
        //         )
        //         .await
        //         .map_err(|e| Arc::new(e.into()))?
        // } else {
        //     bundle
        //         .run_pipeline_with_tap(PipelineValue::String(line.to_string()), config.clone(), tap)
        //         .await
        //         .map_err(|e| Arc::new(e.into()))?
        // };
        let mut stream = pipe.forward(input).await;

        let output_cmd = bundle.definition().output.resolve(bundle.definition());

        while let Some(input) = stream.next().await {
            match input {
                Ok(input) => {
                    if let Some(ref colors) = output_cmd_colors {
                        // Bold green [result] with themed background, newlines before and after
                        println!(
                            "{}\x1b[1;32m\x1b[0m{}\x1b[K",
                            colors.background, colors.background
                        );
                        println!(
                            "{}\x1b[1;32m[result]\x1b[0m{}\x1b[K",
                            colors.background, colors.background
                        );
                    } else {
                        println!();
                        println!("\x1b[1;32m[result]\x1b[0m");
                    }
                    print_input_highlighted(shell, &input, output_cmd)?;
                    if let Some(output) = OutputFile::of(args) {
                        output.write(shell, &input)?;
                    }
                }
                Err(e) => {
                    tracing::error!("{}", e);
                }
            }
        }

        // Save the completed run for potential export
        if let Ok(events) = current_events.lock()
            && !events.is_empty()
            && let Ok(mut run) = last_run.lock()
        {
            *run = Some(PipelineRun {
                input: line.to_string(),
                events: events.clone(),
            });
        }

        tracing::debug!("DONE");
    }

    // Reset terminal colors before exiting
    print!("\x1b[0m");
    std::io::stdout().flush().ok();

    rl.save_history(&history_path).into_diagnostic()?;

    Ok(())
}

// [spec:drt:req:cli.run.entry-type]
/// `input` as a value of the type `entry` takes: text, which must be UTF-8;
/// the bytes as they are; or the JSON they hold.
fn entry_value(entry: ValueType, input: Vec<u8>) -> miette::Result<PipelineValue> {
    match entry {
        ValueType::String => String::from_utf8(input)
            .map(PipelineValue::String)
            .map_err(|e| {
                miette::miette!("the pipeline takes a string, but the input is not UTF-8: {e}")
            }),
        ValueType::Bytes => Ok(PipelineValue::Bytes(input)),
        ValueType::Json => serde_json::from_slice(&input)
            .map(PipelineValue::Json)
            .map_err(|e| {
                miette::miette!("the pipeline takes JSON, but the input is not JSON: {e}")
            }),
    }
}

// [spec:drt:req:cli.run.config]
fn parse_config(config: &[String]) -> miette::Result<serde_json::Value> {
    tracing::debug!("Parsing config: {:?}", config);
    let map = config
        .iter()
        .map(|x| {
            let mut arr = x.splitn(2, '=');
            let Some(a) = arr.next() else {
                miette::bail!("Invalid input: {}", x);
            };
            let Some(b) = arr.next() else {
                miette::bail!("Invalid input: {}", x);
            };
            serde_json::from_str::<'_, serde_json::Value>(b)
                .into_diagnostic()
                .map(|b| (a.to_string(), b))
        })
        .collect::<Result<Map<_, _>, _>>()?;

    Ok(serde_json::Value::Object(map))
}

// [spec:drt:req:cli.repl.save]
fn strip_ansi_codes(s: &str) -> String {
    // Simple ANSI escape sequence removal
    use regex::Regex;
    let re = Regex::new(r"\x1b\[[0-9;]*m").unwrap();
    re.replace_all(s, "").to_string()
}

// [spec:drt:req:cli.repl.save]
fn save_markdown(last_run: &Arc<Mutex<Option<PipelineRun>>>, filename: &str) -> miette::Result<()> {
    use std::fmt::Write;

    let Some(run) = last_run
        .lock()
        .map_err(|_| miette::miette!("Failed to acquire lock on pipeline run"))?
        .clone()
    else {
        miette::bail!("No pipeline run to export");
    };

    let mut markdown = String::new();

    writeln!(markdown, "# Pipeline Debug Report").into_diagnostic()?;
    writeln!(markdown).into_diagnostic()?;
    writeln!(markdown, "## PipelineValue").into_diagnostic()?;
    writeln!(markdown, "```").into_diagnostic()?;
    writeln!(markdown, "{}", run.input).into_diagnostic()?;
    writeln!(markdown, "```").into_diagnostic()?;
    writeln!(markdown).into_diagnostic()?;
    writeln!(markdown, "## Pipeline Execution").into_diagnostic()?;
    writeln!(markdown).into_diagnostic()?;

    for event in &run.events {
        let command_str = strip_ansi_codes(&format!("{}", event.command));
        let event_str = strip_ansi_codes(&format!("{:#}", event.event));

        writeln!(markdown, "<details>").into_diagnostic()?;
        writeln!(
            markdown,
            "<summary><code>[{}]</code> <code>{}</code></summary>",
            event.key, command_str
        )
        .into_diagnostic()?;
        writeln!(markdown).into_diagnostic()?;
        writeln!(markdown, "```").into_diagnostic()?;
        writeln!(markdown, "{}", event_str).into_diagnostic()?;
        writeln!(markdown, "```").into_diagnostic()?;
        writeln!(markdown, "</details>").into_diagnostic()?;
        writeln!(markdown).into_diagnostic()?;
    }

    std::fs::write(filename, markdown).into_diagnostic()?;

    Ok(())
}

// [spec:drt:req:cli.repl.output]
// [spec:drt:req:cli.run.output-command]
/// `--output-path`, and the `--command` to run on it, if any.
struct OutputFile<'a> {
    path: &'a Path,
    command: Option<&'a str>,
}

impl<'a> OutputFile<'a> {
    fn of(args: &'a RunArgs) -> Option<Self> {
        args.output_path.as_deref().map(|path| OutputFile {
            path,
            command: args.command.as_deref(),
        })
    }

    // [spec:drt:req:cli.repl.output]
    // [spec:drt:req:cli.run.output-command]
    /// Writes `value` to the file, replacing what it held, then runs the
    /// command on it and waits for it to end.
    fn write(&self, shell: &mut Shell, value: &PipelineValue) -> miette::Result<()> {
        let path = self.path;
        match value {
            PipelineValue::String(s) => std::fs::write(path, s).into_diagnostic()?,
            PipelineValue::Bytes(b) => std::fs::write(path, b).into_diagnostic()?,
            PipelineValue::Json(j) => {
                std::fs::write(path, serde_json::to_string_pretty(j).into_diagnostic()?)
                    .into_diagnostic()?
            }
            PipelineValue::Audio(audio) => {
                std::fs::write(path, audio.to_wav_bytes().into_diagnostic()?).into_diagnostic()?
            }
        }

        let Some(app) = self.command else {
            return Ok(());
        };
        let line = format!("{app} {}", path.display());
        shell
            .status_with_color("Running", &line, Color::Cyan)
            .into_diagnostic()?;
        let shell_program = if cfg!(windows) { "pwsh" } else { "sh" };
        std::process::Command::new(shell_program)
            .arg("-c")
            .arg(&line)
            .status()
            .into_diagnostic()?;
        shell.err_erase_line();
        Ok(())
    }
}

// [spec:drt:req:cli.run.print]
// [spec:drt:req:cli.run.break-after]
// [spec:drt:req:cli.run-errors]
// [spec:drt:req:cli.run.output-command]
/// Runs `input` once through the pipeline of `bundle`, started with `config`,
/// and prints each value it gives, or with `break_after`, only the first value
/// that step gives, writing each printed value to `output` too. Fails with the
/// pipeline's error if the input fails.
async fn run_once(
    shell: &mut Shell,
    bundle: &Bundle,
    config: serde_json::Value,
    input: PipelineValue,
    break_after: Option<&str>,
    output: Option<OutputFile<'_>>,
) -> miette::Result<()> {
    let captured: Arc<Mutex<Option<(PipelineValue, Command)>>> = Arc::new(Mutex::new(None));

    let pipe = if let Some(step) = break_after {
        let step = step.to_string();
        let captured = captured.clone();
        let tap = Arc::new(move |key: &str, cmd: &Command, event: &PipelineEvent| {
            let stop = key == step.as_str();
            if stop && let PipelineEvent::Value(v) = event {
                *captured.lock().unwrap() = Some((v.clone(), cmd.clone()));
            }
            async move {
                if stop {
                    TapOutput::Stop
                } else {
                    TapOutput::Continue
                }
            }
            .boxed()
        });
        bundle
            .create_with_tap(config, tap)
            .await
            .into_diagnostic()?
    } else {
        bundle.create(config).await.into_diagnostic()?
    };

    let mut stream = pipe.forward(input).await;

    if let Some(step) = break_after {
        // Drain so the pipeline runs up to the breakpoint; the tap captured
        // the step's output and stopped the run there.
        while let Some(value) = stream.next().await {
            value?;
        }
        match captured.lock().unwrap().take() {
            Some((value, cmd)) => {
                print_input_highlighted(shell, &value, Some(&cmd))?;
                if let Some(output) = &output {
                    output.write(shell, &value)?;
                }
            }
            None => {
                return Err(miette::miette!(
                    "pipeline produced no output at step '{step}'"
                ));
            }
        }
    } else {
        let output_cmd = bundle.definition().output.resolve(bundle.definition());

        while let Some(value) = stream.next().await {
            let value = value?;
            print_input_highlighted(shell, &value, output_cmd)?;
            if let Some(output) = &output {
                output.write(shell, &value)?;
            }
        }
    }

    Ok(())
}

// [spec:drt:req:cli.run+3]
// [spec:drt:req:cli.run.stdin]
// [spec:drt:req:cli.run.entry-type]
// [spec:drt:req:cli.run.config]
// [spec:drt:req:cli.run.break-after]
// [spec:drt:req:cli.pipeline-json+1]
// [spec:drt:req:cli.run-errors]
pub async fn run(shell: &mut Shell, mut args: RunArgs) -> miette::Result<()> {
    let path = args
        .path
        .as_ref()
        .cloned()
        .unwrap_or_else(|| std::env::current_dir().unwrap());
    // No `into_diagnostic()` on the bundle loads: it wraps the error as a plain
    // one and throws away the `Diagnostic` impl, which is what carries the
    // file:path of whatever in the pipeline failed to load.
    let bundle = if path.extension().map(|x| x.as_encoded_bytes()) == Some(b"drb") {
        if let Some(ref pipeline_name) = args.pipeline {
            Bundle::from_bundle_named(&path, pipeline_name).await?
        } else {
            Bundle::from_bundle(&path).await?
        }
    } else if let Some((source, definition)) =
        utils::typescript_definition(shell, &path, args.skip_check)?
    {
        Bundle::from_definition(definition, &source, args.pipeline.as_deref()).await?
    } else if let Some(ref pipeline_name) = args.pipeline {
        Bundle::from_path_named(&path, pipeline_name).await?
    } else {
        Bundle::from_path(&path).await?
    };

    let config = parse_config(&args.config)?;

    let input = if std::io::stdin().is_terminal() {
        args.input.take().map(String::into_bytes)
    } else {
        let mut bytes = Vec::new();
        std::io::stdin().read_to_end(&mut bytes).into_diagnostic()?;
        Some(bytes)
    };

    // --break-after <step>: run the pipeline up to the named step, print that
    // step's raw output, and stop — for inspecting an intermediate stage
    // non-interactively, like libdivvun's modes files (#40).
    if let Some(step) = args.break_after.as_deref()
        && !bundle.definition().commands.contains_key(step)
    {
        let mut steps = bundle
            .definition()
            .commands
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        steps.sort();
        return Err(miette::miette!(
            "no pipeline step named '{step}'; available steps: {}",
            steps.join(", ")
        ));
    }

    if let Some(input) = input {
        let input = entry_value(bundle.definition().entry.value_type, input)?;
        run_once(
            shell,
            &bundle,
            config,
            input,
            args.break_after.as_deref(),
            OutputFile::of(&args),
        )
        .await?;
    } else {
        run_repl(shell, &bundle, &args).await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `future` to its end on a runtime of several threads, as the
    /// CLI's `main` runs its commands.
    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    /// An unpacked bundle whose `rev` step fails every input, as
    /// `example.reverse` takes a string and `cg3.to_json` gives it JSON.
    async fn failing_bundle(dir: &std::path::Path) -> Bundle {
        let pipeline = serde_json::json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "rev" },
            "commands": {
                "json": {
                    "module": "cg3",
                    "command": "to_json",
                    "args": {},
                    "input": { "ref": "#/entry" },
                    "returns": "json"
                },
                "rev": {
                    "module": "example",
                    "command": "reverse",
                    "args": {},
                    "input": { "ref": "json" },
                    "returns": "string"
                }
            }
        });
        std::fs::write(dir.join("pipeline.json"), pipeline.to_string()).unwrap();
        Bundle::from_path(dir).await.unwrap()
    }

    /// An unpacked bundle that reverses its input.
    async fn reversing_bundle(dir: &std::path::Path) -> Bundle {
        let pipeline = serde_json::json!({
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
        });
        std::fs::write(dir.join("pipeline.json"), pipeline.to_string()).unwrap();
        Bundle::from_path(dir).await.unwrap()
    }

    // [spec:drt:req:cli.run.output-command/test]
    #[cfg(unix)]
    #[test]
    fn one_shot_output_reaches_the_path_and_command() -> Result<(), String> {
        fn step() -> Vec<String> {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("output.txt");
            let copy = dir.path().join("copy.txt");
            let command = format!("cat > '{}' <", copy.display());
            let mut shell = Shell::from_write(Box::new(std::io::sink()));

            block_on(async {
                let bundle = reversing_bundle(dir.path()).await;
                run_once(
                    &mut shell,
                    &bundle,
                    serde_json::json!({}),
                    PipelineValue::String("viessu".into()),
                    None,
                    Some(OutputFile {
                        path: &path,
                        command: Some(&command),
                    }),
                )
                .await
            })
            .unwrap();

            [path, copy]
                .iter()
                .map(|written| std::fs::read_to_string(written).unwrap())
                .collect()
        }
        fn assert(written: Vec<String>) -> Result<(), String> {
            if written == ["usseiv", "usseiv"] {
                Ok(())
            } else {
                Err(format!("the output path and the copy hold {written:?}"))
            }
        }
        assert(step())
    }

    // [spec:drt:req:cli.run.entry-type/test]
    #[test]
    fn each_entry_type_takes_its_value() -> Result<(), String> {
        fn step() -> serde_json::Value {
            let taken = |entry, input: &[u8]| match entry_value(entry, input.to_vec()) {
                Ok(PipelineValue::String(s)) => serde_json::json!({ "string": s }),
                Ok(PipelineValue::Bytes(b)) => serde_json::json!({ "bytes": b }),
                Ok(PipelineValue::Json(j)) => serde_json::json!({ "json": j }),
                Ok(PipelineValue::Audio(_)) => serde_json::json!("audio"),
                Err(error) => serde_json::json!({ "error": error.to_string() }),
            };
            let not_json = [&b"viessu"[..], b"", b"{\"a\":"]
                .into_iter()
                .map(|input| taken(ValueType::Json, input))
                .collect::<Vec<_>>();
            serde_json::json!({
                "text": taken(ValueType::String, b"viessu\n"),
                "not_utf8": taken(ValueType::String, &[0xff]),
                "bytes": taken(ValueType::Bytes, &[0xff, 0x00]),
                "json": taken(ValueType::Json, br#"{"a": [1]}"#),
                "not_json": not_json,
            })
        }
        fn assert(taken: serde_json::Value) -> Result<(), String> {
            let says = |value: &serde_json::Value, what: &str| {
                value["error"].as_str().is_some_and(|e| e.contains(what))
            };
            let refused_json = taken["not_json"].as_array().is_some_and(|errors| {
                errors.len() == 3 && errors.iter().all(|e| says(e, "not JSON"))
            });
            if taken["text"] == serde_json::json!({ "string": "viessu\n" })
                && says(&taken["not_utf8"], "not UTF-8")
                && taken["bytes"] == serde_json::json!({ "bytes": [0xff, 0x00] })
                && taken["json"] == serde_json::json!({ "json": { "a": [1] } })
                && refused_json
            {
                Ok(())
            } else {
                Err(format!("the entry types took {taken:#}"))
            }
        }
        assert(step())
    }

    // [spec:drt:req:cli.run-errors/test]
    #[test]
    fn a_failing_input_fails_with_its_error() -> Result<(), String> {
        fn step() -> Option<String> {
            let dir = tempfile::tempdir().unwrap();
            let mut shell = Shell::from_write(Box::new(std::io::sink()));

            block_on(async {
                let bundle = failing_bundle(dir.path()).await;
                run_once(
                    &mut shell,
                    &bundle,
                    serde_json::json!({}),
                    PipelineValue::String("viessu".into()),
                    None,
                    None,
                )
                .await
            })
            .err()
            .map(|error| error.to_string())
        }
        fn assert(error: Option<String>) -> Result<(), String> {
            if error.as_deref() == Some("Could not convert input to string") {
                Ok(())
            } else {
                Err(format!("the run gave {error:?}"))
            }
        }
        assert(step())
    }

    // [spec:drt:req:cli.run-errors/test]
    #[test]
    fn breaking_after_a_failing_step_gives_its_error() -> Result<(), String> {
        fn step() -> Option<String> {
            let dir = tempfile::tempdir().unwrap();
            let mut shell = Shell::from_write(Box::new(std::io::sink()));

            block_on(async {
                let bundle = failing_bundle(dir.path()).await;
                run_once(
                    &mut shell,
                    &bundle,
                    serde_json::json!({}),
                    PipelineValue::String("viessu".into()),
                    Some("rev"),
                    None,
                )
                .await
            })
            .err()
            .map(|error| error.to_string())
        }
        fn assert(error: Option<String>) -> Result<(), String> {
            if error.as_deref() == Some("Could not convert input to string") {
                Ok(())
            } else {
                Err(format!("the run gave {error:?}"))
            }
        }
        assert(step())
    }
}
