use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use divvun_runtime_macros::rt_command;

use crate::ast;

use super::{CommandRunner, Error, PipelineValue, PipelineValues};

// [spec:drt:sem:jq.filter]
/// Runs a jq filter over the input JSON, with jaq and its standard library.
/// Outputs `null` if the filter gives no values, the value if it gives one,
/// and an array of them if it gives several.
///
/// The filter is compiled afresh for each input, so one that does not parse
/// fails on the first input, not when the pipeline is built.
#[derive(facet::Facet)]
pub struct Jq {
    /// The jq program to run over each input.
    filter: String,
}

// [spec:drt:sem:jq.filter]
#[rt_command(
    module = "jq",
    name = "jq",
    input = [Json],
    output = "Json",
    args = [filter = "String"]
)]
impl Jq {
    /// Builds the command from its `filter` argument, without checking the
    /// filter. Fails if the argument is missing.
    pub async fn new(
        _context: Arc<super::Context>,
        mut kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, super::Error> {
        let filter = kwargs
            .remove("filter")
            .and_then(|x| x.value)
            .and_then(|x| x.try_as_string())
            .ok_or_else(|| Error::msg("filter missing").at("pipeline.json", "/args/filter"))?;

        Ok(Arc::new(Self { filter }) as _)
    }
}

// [spec:drt:sem:jq.filter]
// [spec:drt:req:jq.filter.results]
#[async_trait]
impl CommandRunner for Jq {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        use jaq_core::load::{Arena, File, Loader};
        use jaq_json::Val;

        let json_input = input.try_into_json()?;

        // Set up jaq components
        let arena = Arena::default();
        let loader = Loader::new(jaq_std::defs().chain(jaq_json::defs()));
        let program = File {
            code: self.filter.as_str(),
            path: (),
        };

        // Parse the filter
        let modules = loader
            .load(&arena, program)
            .map_err(|e| Error::msg(format!("Failed to parse jq filter: {:?}", e)))?;

        // Compile the filter
        let filter = jaq_core::Compiler::default()
            .with_funs(jaq_std::funs().chain(jaq_json::funs()))
            .compile(modules)
            .map_err(|e| Error::msg(format!("Failed to compile jq filter: {:?}", e)))?;

        // Create execution context
        let inputs = jaq_core::RcIter::new(core::iter::empty());
        let ctx = jaq_core::Ctx::new([], &inputs);

        // Convert input to jaq Val type
        let input_val = Val::from(json_input);

        // Execute the filter and collect results
        let results: Result<Vec<serde_json::Value>, _> = filter
            .run((ctx, input_val))
            .map(|result| match result {
                Ok(val) => Ok(serde_json::Value::from(val)),
                Err(e) => Err(Error::msg(format!("Filter execution error: {:?}", e))),
            })
            .collect();

        let results = results?;

        // Return results based on count
        match results.len() {
            0 => Ok(PipelineValue::Json(serde_json::Value::Null).into()),
            1 => Ok(PipelineValue::Json(results.into_iter().next().unwrap()).into()),
            _ => Ok(PipelineValue::Json(serde_json::Value::Array(results)).into()),
        }
    }

    fn name(&self) -> &'static str {
        "jq::jq"
    }
}
