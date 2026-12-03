use miette::IntoDiagnostic;

use crate::{cli::SyncArgs, shell::Shell};

// [spec:drt:req:cli.sync+1]
// [spec:drt:req:cli.concurrent]
pub async fn sync(shell: &mut Shell, args: SyncArgs) -> miette::Result<()> {
    let cur_dir = args
        .path
        .unwrap_or_else(|| std::env::current_dir().unwrap());

    shell
        .status("Initializing", "TypeScript runtime environment")
        .into_diagnostic()?;

    shell
        .status("Generating", "Divvun Runtime TypeScript bindings")
        .into_diagnostic()?;
    divvun_runtime::ts::generate(cur_dir.join(".divvun-rt")).into_diagnostic()?;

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
