use std::env;
use std::path::PathBuf;
use std::process::Command;

use miette::IntoDiagnostic;

use crate::cli::PlaygroundArgs;
use crate::shell::Shell;

// [spec:drt:sem:cli.external+1]
/// Opens `args.path` in the playground, looking for it first at
/// `configured`, the path `DRT_PLAYGROUND` names.
pub fn playground(
    _shell: &mut Shell,
    args: PlaygroundArgs,
    configured: Option<PathBuf>,
) -> miette::Result<()> {
    let path = args.path.unwrap_or_else(|| env::current_dir().unwrap());

    let playground_path = find_playground_binary(configured)?;

    let mut cmd = Command::new(&playground_path);
    cmd.arg(path.canonicalize().into_diagnostic()?);

    let status = cmd.status().into_diagnostic()?;

    if !status.success() {
        miette::bail!("Playground exited with status: {}", status);
    }

    Ok(())
}

// [spec:drt:sem:cli.external+1]
fn find_playground_binary(configured: Option<PathBuf>) -> miette::Result<PathBuf> {
    if let Some(path) = configured
        && path.exists()
    {
        return Ok(path);
    }

    #[cfg(target_os = "macos")]
    {
        let app_path = PathBuf::from(
            "/Applications/Divvun Runtime Playground.app/Contents/MacOS/divvun-rt-playground",
        );
        if app_path.exists() {
            return Ok(app_path);
        }
    }

    if let Ok(output) = Command::new("which").arg("divvun-rt-playground").output()
        && output.status.success()
    {
        let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !path_str.is_empty() {
            return Ok(PathBuf::from(path_str));
        }
    }

    Err(miette::miette!(
        "Playground not installed. Install from: https://github.com/divvun/divvun-runtime"
    ))
}
