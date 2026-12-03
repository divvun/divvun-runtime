use std::path::{Path, PathBuf};

use divvun_runtime::ast::PipelineBundle;
use divvun_runtime::ts::pipeline::{self, Step};

use crate::shell::Shell;

/// Shows each step of making a pipeline ready on `shell`, as it starts.
fn progress(shell: &mut Shell) -> impl FnMut(Step) + '_ {
    move |step| {
        let (status, message) = match step {
            Step::Bindings => ("Generating", "Divvun Runtime TypeScript bindings"),
            Step::Check => ("Type-checking", "pipeline with Deno"),
            Step::Definition => ("Building", "pipeline definition from TypeScript"),
        };
        // The status line is only news; a pipeline that cannot be shown
        // making progress can still be made ready.
        let _ = shell.status(status, message);
    }
}

// [spec:drt:req:cli.pipeline-json+1]
// [spec:drt:req:cli.concurrent]
/// The definition of the pipeline at `path`, built in memory from its
/// TypeScript source, and that source's path, whose directory holds the
/// pipeline's assets, as [`pipeline::definition`] gives them, showing each
/// step on `shell`. `None` for a pipeline with no source, such as an unpacked
/// bundle, whose `pipeline.json` is read as it is.
pub fn typescript_definition(
    shell: &mut Shell,
    path: &Path,
    skip_check: bool,
) -> miette::Result<Option<(PathBuf, PipelineBundle)>> {
    Ok(pipeline::definition(
        path,
        !skip_check,
        &mut progress(shell),
    )?)
}

// [spec:drt:req:cli.sync+1]
// [spec:drt:req:cli.concurrent]
/// Writes the bindings the pipeline at `pipeline_path` imports beside it and,
/// unless `skip_check`, type-checks it with Deno, as [`pipeline::prepare`]
/// does, showing each step on `shell`.
pub fn prepare_typescript_pipeline(
    shell: &mut Shell,
    pipeline_path: &Path,
    skip_check: bool,
) -> miette::Result<()> {
    Ok(pipeline::prepare(
        pipeline_path,
        !skip_check,
        &mut progress(shell),
    )?)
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
