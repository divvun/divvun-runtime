use std::path::{Path, PathBuf};

use miette::IntoDiagnostic;

use crate::shell::Shell;

// [spec:drt:req:cli.pipeline-json]
/// The TypeScript source of the pipeline at `path` and the `pipeline.json`
/// beside it: `path` itself when it names a `.ts` file, and otherwise the
/// `pipeline.ts` in the directory `path` names or lies in, if there is one.
fn pipeline_files(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let source = if !path.is_dir() && path.extension().is_some_and(|ext| ext == "ts") {
        path.to_path_buf()
    } else {
        let dir = if path.is_dir() { path } else { path.parent()? };
        let source = dir.join("pipeline.ts");
        if !source.is_file() {
            return None;
        }
        source
    };
    let json = source.with_file_name("pipeline.json");
    Some((source, json))
}

// [spec:drt:req:cli.pipeline-json]
/// Writes the `pipeline.json` of the pipeline at `path` afresh from its
/// TypeScript source, beside that source, once the source is prepared as
/// [`prepare_typescript_pipeline`] prepares it. A pipeline with no source, as
/// an unpacked bundle has none, keeps the `pipeline.json` it has.
pub fn write_pipeline_json(shell: &mut Shell, path: &Path, skip_check: bool) -> miette::Result<()> {
    let Some((source, json)) = pipeline_files(path) else {
        return Ok(());
    };
    prepare_typescript_pipeline(shell, &source, skip_check)?;
    shell
        .status("Generating", "pipeline.json from TypeScript")
        .into_diagnostic()?;
    crate::deno_rt::save_ast(&source, &json)?;
    Ok(())
}

// [spec:drt:req:cli.sync]
/// Prepares a TypeScript pipeline for execution by:
/// 1. Generating/updating .divvun-rt directory with TypeScript bindings
/// 2. Running `deno check` on the pipeline file (unless skipped)
pub fn prepare_typescript_pipeline(
    shell: &mut Shell,
    pipeline_path: &Path,
    skip_check: bool,
) -> miette::Result<()> {
    // Generate/update .divvun-rt directory with TypeScript bindings
    let divvun_rt_path = pipeline_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("./"))
        .join(".divvun-rt");

    // Remove existing .divvun-rt directory
    match std::fs::remove_dir_all(&divvun_rt_path) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(miette::miette!(
                "Failed to remove .divvun-rt directory: {}",
                e
            ));
        }
    }

    shell
        .status("Generating", "Divvun Runtime TypeScript bindings")
        .into_diagnostic()?;
    divvun_runtime::ts::generate(&divvun_rt_path).into_diagnostic()?;

    // Type check pipeline file unless skipped
    if !skip_check {
        shell
            .status("Type-checking", "pipeline with Deno")
            .into_diagnostic()?;
        let output = std::process::Command::new("deno")
            .args(&["check", pipeline_path.to_str().unwrap()])
            .output();

        match output {
            Ok(result) if result.status.success() => {
                shell.status("Type-check", "passed").into_diagnostic()?;
            }
            Ok(result) => {
                let mut msg = String::from("TypeScript type checking failed");
                if !result.stderr.is_empty() {
                    msg.push_str(&format!("\n{}", String::from_utf8_lossy(&result.stderr)));
                }
                if !result.stdout.is_empty() {
                    msg.push_str(&format!("\n{}", String::from_utf8_lossy(&result.stdout)));
                }
                return Err(miette::miette!("{}", msg));
            }
            Err(e) => {
                return Err(miette::miette!(
                    "Failed to run deno check: {}. Make sure Deno is installed and available in PATH",
                    e
                ));
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet_shell() -> Shell {
        Shell::from_write(Box::new(std::io::sink()))
    }

    // [spec:drt:req:cli.pipeline-json/test]
    #[test]
    fn unpacked_bundle_keeps_its_pipeline_json() {
        let dir = tempfile::tempdir().unwrap();
        let json = dir.path().join("pipeline.json");
        std::fs::write(&json, r#"{"unpacked":true}"#).unwrap();

        write_pipeline_json(&mut quiet_shell(), dir.path(), true).unwrap();

        assert_eq!(
            std::fs::read_to_string(&json).unwrap(),
            r#"{"unpacked":true}"#
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    // [spec:drt:req:cli.pipeline-json/test]
    #[test]
    fn stale_pipeline_json_is_rewritten_beside_pipeline_ts() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("pipeline.ts"),
            r#"import * as example from "./.divvun-rt/example.ts";
import { Command, StringEntry } from "./.divvun-rt/mod.ts";

export default function reversed(entry: StringEntry): Command {
  return example.reverse("rev", entry);
}
"#,
        )
        .unwrap();
        let json = dir.path().join("pipeline.json");
        std::fs::write(&json, r#"{"stale":true}"#).unwrap();

        write_pipeline_json(&mut quiet_shell(), dir.path(), true).unwrap();

        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&json).unwrap()).unwrap();
        assert_eq!(written["default"], "reversed");
        assert!(written["pipelines"]["reversed"]["commands"]["rev"].is_object());
    }
}
