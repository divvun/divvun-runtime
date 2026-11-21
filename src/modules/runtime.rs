use std::{collections::HashMap, sync::Arc};

use async_trait::async_trait;
use divvun_runtime_macros::rt_command;

use crate::{ast, bundle::Bundle};

use super::{CommandRunner, Context, PipelineValue, PipelineValues};

/// Meant to run its input through the default pipeline of another bundle, but
/// not implemented yet: building the command opens the bundle, and running it
/// panics.
///
/// `pipeline_path` is the path of the other bundle's `.drb` file on the file
/// system, not in this bundle's assets.
#[derive(facet::Facet)]
pub struct Forward {
    #[facet(opaque)]
    bundle: Bundle,
}

#[rt_command(
    module = "runtime",
    name = "forward",
    input = [String],
    output = "String",
    args = [pipeline_path = "Path"]
)]
impl Forward {
    /// Builds the command from its `pipeline_path` argument, opening the bundle
    /// it names. Fails if the argument is missing or the bundle does not open.
    pub async fn new(
        _context: Arc<Context>,
        mut kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, crate::modules::Error> {
        tracing::debug!("Creating forward");
        let bundle_path = kwargs
            .remove("pipeline_path")
            .and_then(|x| x.value)
            .and_then(|x| x.try_as_string())
            .ok_or_else(|| {
                crate::modules::Error::msg("pipeline_path missing")
                    .at("pipeline.json", "/args/pipeline_path")
            })?;

        let bundle = Bundle::from_bundle(bundle_path)
            .await
            .map_err(crate::modules::Error::wrap)?;

        Ok(Arc::new(Self { bundle }) as _)
    }
}

#[async_trait]
impl CommandRunner for Forward {
    async fn forward(
        self: Arc<Self>,
        _input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        // let output = self
        //     .bundle
        //     .run_pipeline(input, config.to_owned())
        //     .await
        //     .map_err(|e| crate::modules::Error(e.to_string()))?;
        // Ok(output)
        todo!()
    }

    fn name(&self) -> &'static str {
        "runtime::forward"
    }
}
