use std::path::Path;
use std::process::Command;

use tempfile::tempdir;

use crate::command::utils;

#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    #[error("Deno execution failed: {0}")]
    DenoExecution(String),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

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

pub fn dump_ast(pipeline_path: impl AsRef<Path>) -> miette::Result<serde_json::Value> {
    let path = pipeline_path.as_ref();
    let path = if path.is_dir() {
        path.join("pipeline.ts")
    } else {
        path.to_path_buf()
    };
    let path = std::fs::canonicalize(path).map_err(Error::Io)?;
    let _lock = utils::lock_pipeline_dir(utils::pipeline_dir(&path))?;
    utils::generate_bindings(utils::pipeline_dir(&path))?;
    Ok(dump_ast_prepared(&path)?)
}

pub fn dump_ast_prepared(pipeline_path: impl AsRef<Path>) -> Result<serde_json::Value, Error> {
    // The pipeline runs IN PLACE, not from a tempdir copy, so its own
    // relative imports resolve - a JSON config beside it, a sibling helper
    // module. Copying the source text into a tempdir made every such import
    // dangle at bundle time while `deno check` (run against the real file)
    // passed, which is the worst place for the failure to appear.
    let mut pipeline_path = std::fs::canonicalize(pipeline_path.as_ref())?;
    if pipeline_path.is_dir() {
        pipeline_path = pipeline_path.join("pipeline.ts");
    }
    let pipeline_dir = pipeline_path
        .parent()
        .ok_or_else(|| {
            Error::Io(std::io::Error::other(
                "pipeline path has no parent directory",
            ))
        })?
        .to_path_buf();

    // Both imports must use the same mod.ts instance to share its registry.
    let rt_dir = pipeline_dir.join(".divvun-rt");

    // The wrapper still lives in a tempdir so nothing is written next to the
    // user's pipeline beyond the bindings; it reaches both real files by URL.
    let tmp = tempdir()?;
    let wrapper_content = WRAPPER_TEMPLATE
        .replace("__RT_MOD_URL__", &file_url(&rt_dir.join("mod.ts")))
        .replace("__PIPELINE_URL__", &file_url(&pipeline_path));

    let wrapper_path = tmp.path().join("wrapper.ts");
    std::fs::write(&wrapper_path, wrapper_content)?;

    // Execute with Deno
    let output = Command::new("deno")
        .args(&["run", "--allow-read"])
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
