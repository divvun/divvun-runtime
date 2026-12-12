use std::ffi::OsString;
use std::io::{IsTerminal, Read};
use std::path::PathBuf;

use clap::Parser;
use cli::{Args, Command, DebugArgs};
use command::{
    bundle::bundle,
    init::init,
    list::list,
    playground::playground,
    run::{dump_ast, run},
    sync::sync,
    test::test,
};
use shell::Shell;

pub mod cli;
pub mod command;
pub mod shell;

/// Arguments clap refused, or that asked for help, which it prints and
/// exits for with [`clap::Error::exit`].
#[derive(Debug, thiserror::Error, miette::Diagnostic)]
#[error(transparent)]
pub struct Usage(pub clap::Error);

// [spec:drt:def:cli]
// [spec:drt:req:cli.no-command]
/// Runs the command `args` names, the first of them being the program's
/// name, printing on `shell`, with `stdin` as the standard input `run` reads.
pub async fn run_cli<I, T>(
    shell: &mut Shell,
    args: I,
    stdin: impl Read + IsTerminal,
) -> miette::Result<()>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let args = Args::try_parse_from(args).map_err(Usage)?;

    if args.version > 0 {
        divvun_runtime::print_version(args.version > 1);
        return Ok(());
    }

    // Set theme: either from CLI arg, auto-detect, or use default
    let theme = if let Some(theme_name) = args.theme {
        Some(theme_name)
    } else if std::io::stderr().is_terminal() {
        // Auto-detect theme based on terminal background
        match terminal_colorsaurus::theme_mode(terminal_colorsaurus::QueryOptions::default()) {
            Ok(terminal_colorsaurus::ThemeMode::Dark) => {
                Some(syntax_highlight::get_default_theme_for_background(true).to_string())
            }
            Ok(terminal_colorsaurus::ThemeMode::Light) => {
                Some(syntax_highlight::get_default_theme_for_background(false).to_string())
            }
            Err(_) => {
                // Fall back to dark theme if detection fails
                Some(syntax_highlight::get_default_theme_for_background(true).to_string())
            }
        }
    } else {
        None
    };

    shell.set_theme(theme);

    let Some(command) = args.command else {
        return Err(miette::miette!("No command specified"));
    };

    match command {
        Command::Init(args) => init(shell, args).await?,
        Command::Run(args) => run(shell, args, stdin).await?,
        Command::Sync(args) => sync(shell, args).await?,
        Command::Bundle(args) => bundle(shell, args).await?,
        Command::List(args) => list(shell, args).await?,
        Command::Playground(args) => playground(
            shell,
            args,
            std::env::var("DRT_PLAYGROUND").ok().map(PathBuf::from),
        )?,
        Command::Test(args) => test(shell, args).await?,
        Command::Debug(args) => match args {
            DebugArgs::DumpAst(args) => {
                dump_ast(shell, args)?;
            }
        },
    }

    Ok(())
}
