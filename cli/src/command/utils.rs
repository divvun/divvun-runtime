use std::path::{Path, PathBuf};

use divvun_runtime::ast::PipelineBundle;
use miette::IntoDiagnostic;

use crate::shell::Shell;

// [spec:drt:req:cli.pipeline-json+1]
/// The TypeScript source of the pipeline at `path`, with any links resolved:
/// `path` itself when it names a `.ts` file, and otherwise the `pipeline.ts`
/// in the directory `path` names or lies in, if there is one.
fn pipeline_source(path: &Path) -> miette::Result<Option<PathBuf>> {
    let source = if !path.is_dir() && path.extension().is_some_and(|ext| ext == "ts") {
        path.to_path_buf()
    } else {
        let dir = if path.is_dir() {
            Some(path)
        } else {
            path.parent()
        };
        match dir.map(|dir| dir.join("pipeline.ts")) {
            Some(source) if source.is_file() => source,
            _ => return Ok(None),
        }
    };
    std::fs::canonicalize(&source).into_diagnostic().map(Some)
}

// [spec:drt:req:cli.pipeline-json+1]
// [spec:drt:req:cli.concurrent]
/// The definition of the pipeline at `path`, built in memory from its
/// TypeScript source once that is prepared as [`prepare_typescript_pipeline`]
/// prepares it, and that source's path, whose directory holds the
/// pipeline's assets. `None` for a pipeline with no source, such as an
/// unpacked bundle, whose `pipeline.json` is read as it is.
pub fn typescript_definition(
    shell: &mut Shell,
    path: &Path,
    skip_check: bool,
) -> miette::Result<Option<(PathBuf, PipelineBundle)>> {
    let Some(source) = pipeline_source(path)? else {
        return Ok(None);
    };
    prepare_typescript_pipeline(shell, &source, skip_check)?;
    shell
        .status("Building", "pipeline definition from TypeScript")
        .into_diagnostic()?;
    let json = crate::deno_rt::dump_ast(&source)?;
    let definition = PipelineBundle::from_json(json)
        .map_err(|e| miette::miette!("{} gives no pipeline definition: {}", source.display(), e))?;
    Ok(Some((source, definition)))
}

// [spec:drt:req:cli.sync+1]
// [spec:drt:req:cli.concurrent]
/// Prepares a TypeScript pipeline for execution by:
/// 1. Generating/updating .divvun-rt directory with TypeScript bindings
/// 2. Running `deno check` on the pipeline file (unless skipped)
pub fn prepare_typescript_pipeline(
    shell: &mut Shell,
    pipeline_path: &Path,
    skip_check: bool,
) -> miette::Result<()> {
    let divvun_rt_path = pipeline_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("./"))
        .join(".divvun-rt");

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

    // [spec:drt:req:cli.pipeline-json+1/test]
    #[test]
    fn unpacked_bundle_gives_no_typescript_definition() {
        let dir = tempfile::tempdir().unwrap();
        let json = dir.path().join("pipeline.json");
        std::fs::write(&json, r#"{"unpacked":true}"#).unwrap();

        let definition = typescript_definition(&mut quiet_shell(), dir.path(), true).unwrap();

        assert!(definition.is_none());
        assert_eq!(
            std::fs::read_to_string(&json).unwrap(),
            r#"{"unpacked":true}"#
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    // [spec:drt:req:cli.pipeline-json+1/test]
    #[test]
    fn typescript_definition_writes_no_pipeline_json() {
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

        let (source, definition) = typescript_definition(&mut quiet_shell(), dir.path(), true)
            .unwrap()
            .expect("a definition from pipeline.ts");

        assert_eq!(
            source,
            dir.path().canonicalize().unwrap().join("pipeline.ts")
        );
        assert_eq!(definition.default, "reversed");
        assert!(
            definition.pipelines["reversed"]
                .commands
                .contains_key("rev")
        );
        assert_eq!(std::fs::read_to_string(&json).unwrap(), r#"{"stale":true}"#);
    }
}
