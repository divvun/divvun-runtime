//! A TypeScript pipeline, a `pipeline.ts`, made ready to run: the bindings
//! it imports written beside it, the pipeline type-checked with `deno check`,
//! and its definition built in memory by running it through Deno. The CLI and
//! the playground both open TypeScript pipelines through this, and it needs
//! the `deno` executable on the `PATH`.

use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::tempdir;

use crate::ast::PipelineBundle;

/// Why a TypeScript pipeline could not be made ready.
#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    /// A file could not be read or written, or Deno could not be started.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// Deno was not found, or would not start, to type-check the pipeline.
    #[error("Failed to run deno check: {0}. Make sure Deno is installed and available in PATH")]
    CheckNotRun(std::io::Error),
    /// `deno check` found the pipeline wrong; what it printed follows.
    #[error("TypeScript type checking failed{0}")]
    Check(String),
    /// Running the pipeline through Deno failed.
    #[error("Deno execution failed: {0}")]
    DenoExecution(String),
    /// Deno printed something other than JSON.
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    /// The JSON Deno printed is no bundle's definition.
    #[error("{path} gives no pipeline definition: {error}")]
    Definition {
        /// The pipeline's source.
        path: String,
        /// Why the JSON is no definition.
        error: serde_json::Error,
    },
}

/// A step of making a pipeline ready, given to the caller's `progress` as it
/// starts, for a caller that shows how far it has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Writing the bindings to `.divvun-rt` beside the pipeline.
    Bindings,
    /// Type-checking the pipeline with `deno check`.
    Check,
    /// Running the pipeline through Deno to build its definition.
    Definition,
}

// [spec:drt:req:cli.pipeline-json+1]
/// The TypeScript source of the pipeline at `path`, with any links resolved:
/// `path` itself when it names a `.ts` file, and otherwise the `pipeline.ts`
/// in the directory `path` names or lies in, if there is one.
pub fn source(path: &Path) -> std::io::Result<Option<PathBuf>> {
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
    std::fs::canonicalize(&source).map(Some)
}

// [spec:drt:req:cli.pipeline-json+1]
// [spec:drt:req:cli.concurrent]
// [spec:drt:req:playground.typescript]
/// The definition of the pipeline at `path`, as [`source`] finds it, built in
/// memory once the pipeline is prepared as [`prepare`] prepares it, with that
/// source's path, whose directory holds the pipeline's assets. `None` for a
/// pipeline with no TypeScript source, such as an unpacked bundle, whose
/// `pipeline.json` is read as it is. Writes no `pipeline.json`.
pub fn definition(
    path: &Path,
    check: bool,
    progress: &mut dyn FnMut(Step),
) -> Result<Option<(PathBuf, PipelineBundle)>, Error> {
    let Some(source) = source(path)? else {
        return Ok(None);
    };
    prepare(&source, check, progress)?;
    progress(Step::Definition);
    let json = dump_ast(&source)?;
    let definition = PipelineBundle::from_json(json).map_err(|error| Error::Definition {
        path: source.display().to_string(),
        error,
    })?;
    Ok(Some((source, definition)))
}

// [spec:drt:req:cli.sync+1]
// [spec:drt:req:cli.concurrent]
/// Writes the bindings the pipeline at `source` imports to `.divvun-rt` beside
/// it, and, when `check`, type-checks the pipeline with `deno check`, failing
/// with what Deno found.
pub fn prepare(source: &Path, check: bool, progress: &mut dyn FnMut(Step)) -> Result<(), Error> {
    progress(Step::Bindings);
    let dir = source.parent().unwrap_or_else(|| Path::new("./"));
    crate::ts::generate(dir.join(".divvun-rt"))?;
    if !check {
        return Ok(());
    }
    progress(Step::Check);
    let output = Command::new("deno")
        .arg("check")
        .arg(source)
        .output()
        .map_err(Error::CheckNotRun)?;
    if output.status.success() {
        return Ok(());
    }
    let mut found = String::new();
    for printed in [&output.stderr, &output.stdout] {
        if !printed.is_empty() {
            found.push('\n');
            found.push_str(&String::from_utf8_lossy(printed));
        }
    }
    Err(Error::Check(found))
}

// [spec:drt:def:cli.ast+1]
/// The wrapper Deno runs: imports the runtime bindings and the pipeline by
/// absolute file URL (tokens replaced at runtime), collects the command
/// registry, and prints the AST as JSON.
const WRAPPER_TEMPLATE: &str = r#"
import { toKebabCase } from "jsr:@std/text/to-kebab-case";
import { StringEntry, Ref, _current } from '__RT_MOD_URL__';
import * as pipelineModule from '__PIPELINE_URL__';

const pipelines: { [key: string]: any } = {};
let defaultPipelineName: string | null = null;

// Process all exports (both default and named)
for (const [exportName, fn] of Object.entries(pipelineModule)) {
    if (typeof fn !== 'function') continue;
    if (!fn.name) continue;  // Skip anonymous functions

    // Check if function name ends with _dev
    const isDev = fn.name.endsWith('_dev');

    // Strip _dev suffix before converting to kebab-case
    const cleanName = isDev ? fn.name.slice(0, -4) : fn.name;
    const name = toKebabCase(cleanName);

    _current.clear();
    const entry = new StringEntry();
    const output = fn(entry);
    const commands: { [key: string]: any } = {};

    for (const [id, command] of _current.entries()) {
        if (Array.isArray(command.input)) {
            command.input = command.input.map(x => new Ref(x));
        } else if (command.input) {
            command.input = new Ref(command.input);
        }
        commands[id] = command;
    }

    pipelines[name] = {
        entry,
        output: new Ref(output),
        commands,
        dev: isDev
    };

    // Mark which one is the default export
    if (exportName === 'default') {
        defaultPipelineName = name;
    }
}

if (Object.keys(pipelines).length === 0) {
    throw new Error("No pipeline functions found!");
}

// If no default export, use the first pipeline
if (!defaultPipelineName) {
    defaultPipelineName = Object.keys(pipelines)[0];
}

const result = {
    version: 1,
    default: defaultPipelineName,
    pipelines
};

console.log(JSON.stringify(result));
"#;

/// A file URL for an absolute path, with just enough percent-encoding for a
/// module specifier to survive spaces and URL metacharacters in the path.
fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let encoded = text
        .replace('%', "%25")
        .replace(' ', "%20")
        .replace('#', "%23")
        .replace('?', "%3F");
    if encoded.starts_with('/') {
        format!("file://{}", encoded)
    } else {
        format!("file:///{}", encoded)
    }
}

// [spec:drt:def:cli.ast+1]
// [spec:drt:req:cli.concurrent]
/// The JSON of the definition of the pipeline at `pipeline_path`, a
/// `pipeline.ts` or the directory holding one, as running it through Deno
/// prints it. Writes the bindings it imports first, as [`prepare`] does.
pub fn dump_ast(pipeline_path: impl AsRef<Path>) -> Result<serde_json::Value, Error> {
    // The pipeline runs IN PLACE, not from a tempdir copy, so its own
    // relative imports resolve - a JSON config beside it, a sibling helper
    // module. Copying the source text into a tempdir made every such import
    // dangle at bundle time while `deno check` (run against the real file)
    // passed, which is the worst place for the failure to appear.
    // Deno resolves a linked pipeline's imports from where the link points,
    // so that is where the bindings must be.
    let pipeline_path = pipeline_path.as_ref();
    let pipeline_path = if pipeline_path.is_dir() {
        std::fs::canonicalize(pipeline_path.join("pipeline.ts"))?
    } else {
        std::fs::canonicalize(pipeline_path)?
    };
    let pipeline_dir = pipeline_path
        .parent()
        .ok_or_else(|| {
            Error::Io(std::io::Error::other(
                "pipeline path has no parent directory",
            ))
        })?
        .to_path_buf();

    // Regenerate the runtime bindings beside the pipeline, where its own
    // `./.divvun-rt/` imports resolve. The wrapper below must import the SAME
    // mod.ts module instance the pipeline imports - a second copy would have
    // its own empty `_current` registry - so both import from here.
    let rt_dir = pipeline_dir.join(".divvun-rt");
    crate::ts::generate(&rt_dir)?;

    // The wrapper lives in a tempdir so nothing is written next to the
    // user's pipeline beyond the bindings; it reaches both real files by URL.
    let tmp = tempdir()?;
    let wrapper_content = WRAPPER_TEMPLATE
        .replace("__RT_MOD_URL__", &file_url(&rt_dir.join("mod.ts")))
        .replace("__PIPELINE_URL__", &file_url(&pipeline_path));

    let wrapper_path = tmp.path().join("wrapper.ts");
    std::fs::write(&wrapper_path, wrapper_content)?;

    let output = Command::new("deno")
        .args(["run", "--allow-read"])
        .arg(&wrapper_path)
        .current_dir(&pipeline_dir)
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::DenoExecution(format!(
            "Exit code: {}, stderr: {}",
            output.status.code().unwrap_or(-1),
            stderr
        )));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let json_value: serde_json::Value = serde_json::from_str(&stdout)?;

    Ok(json_value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What [`definition`] did for a directory: the steps it reported, the
    /// source it found, relative to the directory, with the default
    /// pipeline's name and its commands' ids, and the names of the entries
    /// the directory holds afterwards.
    struct Defined {
        steps: Vec<Step>,
        found: Option<(PathBuf, String, Vec<String>)>,
        entries: Vec<String>,
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    // [spec:drt:req:playground.typescript/test]
    #[test]
    fn only_a_pipeline_ts_gives_its_definition() -> Result<(), String> {
        fn step() -> Defined {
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

            let mut steps = Vec::new();
            let found = definition(dir.path(), true, &mut |step| steps.push(step)).unwrap();
            let canonical = dir.path().canonicalize().unwrap();
            let found = found.map(|(source, definition)| {
                let source = source
                    .strip_prefix(&canonical)
                    .unwrap_or(&source)
                    .to_path_buf();
                let commands = definition.pipelines[&definition.default]
                    .commands
                    .keys()
                    .cloned()
                    .collect();
                (source, definition.default, commands)
            });
            Defined {
                steps,
                found,
                entries: entries(dir.path()),
            }
        }
        assert_defined_from_pipeline_ts(step())
    }

    fn assert_defined_from_pipeline_ts(
        Defined {
            steps,
            found,
            entries,
        }: Defined,
    ) -> Result<(), String> {
        if steps != [Step::Bindings, Step::Check, Step::Definition] {
            return Err(format!("steps: {steps:?}"));
        }
        let Some((source, default, commands)) = found else {
            return Err("no definition from pipeline.ts".into());
        };
        if source != Path::new("pipeline.ts") || default != "reversed" {
            return Err(format!("{} gave {default}", source.display()));
        }
        if !commands.contains(&"rev".to_string()) {
            return Err(format!("the default pipeline has {commands:?}"));
        }
        if entries.contains(&"pipeline.json".to_string()) {
            return Err("pipeline.json was written".into());
        }
        Ok(())
    }

    // [spec:drt:req:playground.typescript/test]
    #[test]
    fn a_directory_without_pipeline_ts_gives_none() -> Result<(), String> {
        fn step() -> Defined {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("pipeline.json"), "{}").unwrap();

            let mut steps = Vec::new();
            let found = definition(dir.path(), true, &mut |step| steps.push(step)).unwrap();
            Defined {
                steps,
                found: found.map(|(source, definition)| (source, definition.default, Vec::new())),
                entries: entries(dir.path()),
            }
        }
        assert_nothing_defined(step())
    }

    fn assert_nothing_defined(
        Defined {
            steps,
            found,
            entries,
        }: Defined,
    ) -> Result<(), String> {
        if found.is_some() || !steps.is_empty() {
            return Err(format!("{found:?} after {steps:?}"));
        }
        if entries != ["pipeline.json"] {
            return Err(format!("the directory holds {entries:?}"));
        }
        Ok(())
    }
}
