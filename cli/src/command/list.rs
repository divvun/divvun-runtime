use divvun_runtime::bundle::Bundle;
use miette::IntoDiagnostic;
use termcolor::Color;

use crate::{cli::ListArgs, shell::Shell};

use super::utils;

pub async fn list(shell: &mut Shell, args: ListArgs) -> miette::Result<()> {
    let path = args
        .path
        .unwrap_or_else(|| std::env::current_dir().unwrap());

    let is_drb = path.extension().map(|x| x.as_encoded_bytes()) == Some(b"drb");

    // Read box file metadata if it's a .drb bundle
    let (bundle_type, bundle_name, bundle_version, bundle_locales) = if is_drb {
        let box_file = box_format::BoxFileReader::open(&path)
            .await
            .into_diagnostic()?;
        let metadata = box_file.metadata();

        let bundle_type = metadata
            .file_attr("drb.type")
            .map(|v| String::from_utf8_lossy(v).to_string());
        let bundle_name = metadata
            .file_attr("drb.name")
            .map(|v| String::from_utf8_lossy(v).to_string());
        let bundle_version = metadata
            .file_attr("drb.version")
            .map(|v| String::from_utf8_lossy(v).to_string());
        let bundle_locales = metadata
            .file_attr("drb.locales")
            .map(|v| String::from_utf8_lossy(v).to_string());

        (bundle_type, bundle_name, bundle_version, bundle_locales)
    } else {
        (None, None, None, None)
    };

    let bundle = if is_drb {
        Bundle::metadata_from_bundle(&path)
            .await
            .into_diagnostic()?
    } else {
        // For TypeScript files, check if we need to generate the AST
        let (pipeline_path, pipeline_json_path) = if path.is_dir() {
            (path.join("pipeline.ts"), path.join("pipeline.json"))
        } else {
            (path.clone(), path.parent().unwrap().join("pipeline.json"))
        };

        if pipeline_path.exists() && !pipeline_json_path.exists() {
            let pipeline_path = std::fs::canonicalize(pipeline_path).into_diagnostic()?;
            let _lock = utils::lock_pipeline_dir(utils::pipeline_dir(&pipeline_path))?;
            if !pipeline_json_path.exists() {
                shell
                    .status("Generating", "pipeline.json from TypeScript")
                    .into_diagnostic()?;
                utils::prepare_typescript_pipeline(shell, &pipeline_path, false)?;
                let ast = crate::deno_rt::dump_ast_prepared(&pipeline_path)?;
                let mut temp =
                    tempfile::NamedTempFile::new_in(utils::pipeline_dir(&pipeline_json_path))
                        .into_diagnostic()?;
                serde_json::to_writer(&mut temp, &ast).into_diagnostic()?;
                temp.persist(&pipeline_json_path).into_diagnostic()?;
            }
        }

        Bundle::metadata_from_path(&path).await.into_diagnostic()?
    };

    let pipelines: Vec<&str> = bundle.pipelines.keys().map(|s| s.as_str()).collect();
    let default = &bundle.default;

    shell.status("Bundle", path.display()).into_diagnostic()?;

    if is_drb {
        shell
            .note(".drb is a production bundle; dev pipelines are not present")
            .into_diagnostic()?;
    }

    // Display box metadata if available
    if let Some(ref type_str) = bundle_type {
        shell.status("Type", type_str).into_diagnostic()?;
    }
    if let Some(ref name_str) = bundle_name {
        shell.status("Name", name_str).into_diagnostic()?;
    }
    if let Some(ref version_str) = bundle_version {
        shell.status("Version", version_str).into_diagnostic()?;
    }
    if let Some(ref locales_str) = bundle_locales {
        shell.status("Locales", locales_str).into_diagnostic()?;
    }

    shell
        .status("Pipelines", format!("{} available", pipelines.len()))
        .into_diagnostic()?;

    for name in pipelines {
        let pipeline = bundle.pipelines.get(name).unwrap();
        let mut tags = Vec::new();

        if pipeline.dev {
            tags.push("dev");
        }
        if name == default {
            tags.push("default");
        }

        let label = if tags.is_empty() {
            name.to_string()
        } else {
            format!("{} ({})", name, tags.join(", "))
        };

        if name == default || pipeline.dev {
            shell
                .status_with_color(
                    "•",
                    label,
                    if pipeline.dev {
                        Color::Yellow
                    } else {
                        Color::Green
                    },
                )
                .into_diagnostic()?;
        } else {
            shell.status("•", label).into_diagnostic()?;
        }
    }

    Ok(())
}
