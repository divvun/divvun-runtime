use std::io::IsTerminal;

use divvun_runtime_cli::{Usage, shell::Shell};

// [spec:drt:def:cli]
fn main() -> miette::Result<()> {
    // Keep the C-ABI surface linked; see divvun_runtime::ffi::link_keep.
    #[cfg(feature = "ffi")]
    divvun_runtime::ffi::link_keep();
    miette::set_hook(Box::new(|_| {
        Box::new(
            miette::MietteHandlerOpts::new()
                .terminal_links(false)
                .context_lines(0)
                .build(),
        )
    }))?;

    // Diagnostic logs go to stderr (not stdout) so they never pollute piped
    // output, and only use ANSI colour when stderr is a terminal (#39).
    // RUST_LOG keeps overriding the default `info` level as before.
    let filter = std::env::var("RUST_LOG")
        .map(tracing_subscriber::EnvFilter::new)
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .init();

    let result = tokio::runtime::Runtime::new()
        .map_err(|e| miette::miette!("Failed to create tokio runtime: {}", e))?
        .block_on(divvun_runtime_cli::run_cli(
            &mut Shell::new(),
            std::env::args_os(),
            std::io::stdin(),
        ));
    if let Err(report) = &result
        && let Some(Usage(error)) = report.downcast_ref()
    {
        error.exit();
    }
    result
}
