use std::{collections::HashMap, sync::Arc};

use async_trait::async_trait;
use divvun_runtime_macros::rt_command;

use crate::ast;

use super::{CommandRunner, Context, PipelineValue, PipelineValues};

// [spec:drt:sem:example.text]
/// Outputs the input string reversed, one Unicode scalar value at a time, so a
/// combining mark ends up before the letter it was on.
#[derive(facet::Facet)]
pub struct Reverse;

#[rt_command(
    module = "example",
    name = "reverse", 
    input = [String],
    output = "String",
    args = []
)]
impl Reverse {
    /// Builds the command, which takes no arguments.
    pub async fn new(
        _context: Arc<Context>,
        _kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, super::Error> {
        Ok(Arc::new(Self) as _)
    }
}

// [spec:drt:sem:example.text]
#[async_trait]
impl CommandRunner for Reverse {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;
        Ok(input.chars().rev().collect::<String>().into())
    }

    fn name(&self) -> &'static str {
        "example::reverse"
    }
}

// [spec:drt:sem:example.text]
/// Outputs the input string in upper case, by Unicode's case mapping, which can
/// lengthen it: `ß` becomes `SS`.
#[derive(facet::Facet)]
pub struct Upper;

#[rt_command(
    module = "example",
    name = "upper",
    input = [String],
    output = "String",
    args = []
)]
impl Upper {
    /// Builds the command, which takes no arguments.
    pub async fn new(
        _context: Arc<Context>,
        _kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, super::Error> {
        Ok(Arc::new(Self) as _)
    }
}

// [spec:drt:sem:example.text]
#[async_trait]
impl CommandRunner for Upper {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;
        Ok(input.to_uppercase().into())
    }

    fn name(&self) -> &'static str {
        "example::upper"
    }
}
