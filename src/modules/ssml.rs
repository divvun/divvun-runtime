use std::{collections::HashMap, sync::Arc};

use async_trait::async_trait;
use divvun_runtime_macros::rt_command;

use crate::ast;

use super::{CommandRunner, Context, PipelineValue, PipelineValues};

// [spec:drt:sem:ssml.strip]
/// Parses the input as an SSML document and outputs its text with the markup
/// removed. Fails if the input is not SSML the parser accepts.
#[derive(facet::Facet)]
pub struct Strip;

#[rt_command(
    module = "ssml",
    name = "strip",
    input = [String],
    output = "String",
    args = []
)]
impl Strip {
    /// Builds the command, which takes no arguments.
    pub async fn new(
        _context: Arc<Context>,
        _kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, super::Error> {
        Ok(Arc::new(Self) as _)
    }
}

// [spec:drt:sem:ssml.strip]
// [spec:drt:req:module.blocking-errors]
#[async_trait]
impl CommandRunner for Strip {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;
        let output = crate::util::spawn_blocking_for("ssml::strip", move || {
            let ssml = ssml_parser::parse_ssml(&input)
                .map_err(|e| crate::modules::Error::msg(e.to_string()))?;
            Ok::<_, crate::modules::Error>(ssml.get_text().to_string())
        })
        .await??;

        Ok(output.into())
    }

    fn name(&self) -> &'static str {
        "ssml::strip"
    }
}
