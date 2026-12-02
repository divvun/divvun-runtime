use miette::IntoDiagnostic;

use crate::{cli::SyncArgs, shell::Shell};

use super::utils;

pub async fn sync(shell: &mut Shell, args: SyncArgs) -> miette::Result<()> {
    let cur_dir = args
        .path
        .unwrap_or_else(|| std::env::current_dir().unwrap());

    shell
        .status("Initializing", "TypeScript runtime environment")
        .into_diagnostic()?;

    let _lock = utils::lock_pipeline_dir(&cur_dir)?;

    shell
        .status("Generating", "Divvun Runtime TypeScript bindings")
        .into_diagnostic()?;
    utils::generate_bindings(&cur_dir)?;

    shell
        .status("Checking", "Deno installation")
        .into_diagnostic()?;
    let result = std::process::Command::new("deno")
        .args(&["--version"])
        .output();

    match result {
        Ok(output) if output.status.success() => {
            let version = String::from_utf8_lossy(&output.stdout);
            shell
                .status(
                    "Found",
                    format!("Deno {}", version.lines().next().unwrap_or("")),
                )
                .into_diagnostic()?;
        }
        _ => {
            return Err(miette::miette!(
                "Deno is not installed or not in PATH. Please install Deno from https://deno.land/"
            ));
        }
    }

    Ok(())
}
