use std::{collections::HashMap, sync::Arc};

use async_trait::async_trait;
use divvun_runtime_macros::rt_command;
use futures_util::StreamExt;

use crate::{
    ast::{self, PipelineHandle},
    bundle::Bundle,
};

use super::{CommandRunner, Context, DataRef, PipelineValue, PipelineValues};

// [spec:drt:req:runtime.forward]
// [spec:drt:req:runtime.forward.reuse]
/// Runs its input through the default pipeline of another bundle: the
/// `.drb` archive `pipeline_path` names among this bundle's assets, read as
/// any command reads its models. The configuration the command runs with is
/// that pipeline's configuration, and the values that pipeline gives for an
/// input, of whatever type, are the command's. That pipeline is started once
/// for each configuration the command runs with, and every input given that
/// configuration goes through it.
#[derive(facet::Facet)]
pub struct Forward {
    #[facet(opaque)]
    bundle: Bundle,
    /// The pipeline started for each configuration, compared as JSON
    /// values, so the order of an object's keys does not matter. Kept for as
    /// long as the command is.
    #[facet(opaque)]
    pipelines: tokio::sync::Mutex<Vec<(serde_json::Value, Arc<PipelineHandle>)>>,
}

// [spec:drt:req:runtime.forward]
// [spec:drt:req:runtime.forward.output]
#[rt_command(
    module = "runtime",
    name = "forward",
    output = "Any",
    args = [pipeline_path = "Path"]
)]
impl Forward {
    /// Builds the command from its `pipeline_path` argument, opening the
    /// bundle it names and loading its default pipeline. Fails, at the
    /// argument, if it is missing or the bundle does not load.
    pub async fn new(
        context: Arc<Context>,
        mut kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, crate::modules::Error> {
        tracing::debug!("Creating forward");
        let path = kwargs
            .remove("pipeline_path")
            .and_then(|x| x.value)
            .and_then(|x| x.try_as_string())
            .ok_or_else(|| {
                crate::modules::Error::msg("pipeline_path missing")
                    .at("pipeline.json", "/args/pipeline_path")
            })?;

        // A file on the host opens in place, its members mapped rather than
        // read into memory; a member of an archive has no path of its own to
        // open, so it is read out and loaded from its bytes.
        let opened = async {
            if path.starts_with('@') || matches!(context.data, DataRef::Path(_)) {
                Bundle::from_bundle(context.resolve_path(&path)?).await
            } else {
                Bundle::from_bytes(context.load_file(&path).await?).await
            }
        };
        let bundle = opened.await.map_err(|e| {
            let at = miette::Diagnostic::help(&e)
                .map(|help| format!(" ({help})"))
                .unwrap_or_default();
            crate::modules::Error::msg(format!("the bundle {path} did not load: {e}{at}"))
                .at("pipeline.json", "/args/pipeline_path")
        })?;

        Ok(Arc::new(Self {
            bundle,
            pipelines: Default::default(),
        }) as _)
    }
}

// [spec:drt:req:runtime.forward]
// [spec:drt:req:runtime.forward.reuse]
#[async_trait]
impl CommandRunner for Forward {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;
        let handle = {
            // Held while a pipeline starts, so inputs that arrive together
            // with a new configuration start one between them.
            let mut pipelines = self.pipelines.lock().await;
            match pipelines.iter().find(|(seen, _)| *seen == *config) {
                Some((_, handle)) => handle.clone(),
                None => {
                    let handle = Arc::new(
                        self.bundle
                            .create((*config).clone())
                            .await
                            .map_err(crate::modules::Error::wrap)?,
                    );
                    pipelines.push(((*config).clone(), handle.clone()));
                    handle
                }
            }
        };
        let mut stream = handle.forward(PipelineValue::String(input)).await;
        let mut values = Vec::new();
        while let Some(value) = stream.next().await {
            values.push(value?);
        }
        Ok(PipelineValues(values))
    }

    fn name(&self) -> &'static str {
        "runtime::forward"
    }
}

#[cfg(test)]
mod reuse_tests;

#[cfg(test)]
mod tests {
    use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
    use serde_json::json;

    use super::*;

    // [spec:drt:req:runtime.forward/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_bundle_that_does_not_load_fails_building() {
        let dir = tempfile::tempdir().unwrap();
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let broken = json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "x" },
            "commands": {
                "x": {
                    "module": "nowhere",
                    "command": "x",
                    "input": { "ref": "#/entry" },
                    "returns": "string"
                }
            }
        });
        let mut writer = BoxFileWriter::create_with_alignment(assets.join("broken.drb"), 16)
            .await
            .unwrap();
        writer
            .insert(
                &CompressionConfig::new(Compression::Stored),
                BoxPath::new("pipeline.json").unwrap(),
                &mut std::io::Cursor::new(serde_json::to_vec(&broken).unwrap()),
                Default::default(),
            )
            .await
            .unwrap();
        writer.finish().await.unwrap();

        let context = Arc::new(Context {
            data: DataRef::Path(dir.path().to_path_buf()),
            dev: false,
            base_path: None,
        });
        for path in [None, Some("absent.drb"), Some("broken.drb")] {
            let args = path
                .map(|path| {
                    let arg = ast::Arg {
                        r#type: "path".into(),
                        value_type: None,
                        value: Some(ast::Value::String(path.into())),
                    };
                    ("pipeline_path".to_string(), arg)
                })
                .into_iter()
                .collect();
            let Err(error) = Forward::new(context.clone(), args).await else {
                panic!("{path:?} cannot be forwarded to");
            };
            let help = miette::Diagnostic::help(&error).map(|h| h.to_string());
            assert_eq!(
                help.as_deref(),
                Some("at pipeline.json:/args/pipeline_path"),
                "{path:?}: {error}"
            );
        }
    }
}
