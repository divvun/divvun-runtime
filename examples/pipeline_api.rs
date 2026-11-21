//! Writes the pipeline-authoring API, every module this build enables, as a
//! TypeScript package in the directory given, for Fieldbook's TypeScript
//! producer to document. `./x produce pipeline` runs it.
//!
//!     cargo run --example pipeline_api -- <dir>

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args_os()
        .nth(1)
        .ok_or("usage: pipeline_api <dir>")?;
    let _ = std::fs::remove_dir_all(&dir);
    divvun_runtime::ts::generate_package(&dir, env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
