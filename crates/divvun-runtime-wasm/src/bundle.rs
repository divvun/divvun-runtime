//! A bundle held in the module's memory, and the pipelines made from it.

use std::sync::Arc;

use divvun_runtime::ast::PipelineBundle;
use divvun_runtime::modules::MemoryBundle;
use wasm_bindgen::prelude::*;

use crate::error::{Code, GlueError};
use crate::pipeline::Pipeline;
use crate::runtime;

/// A bundle archive (a `.drb`) and the pipelines its pipeline.json names.
/// Pipelines made from one bundle share the models they have in common.
#[wasm_bindgen]
pub struct Bundle {
    archive: Arc<MemoryBundle>,
    metadata: Arc<PipelineBundle>,
}

// [spec:drt:sem:wasm.output]
/// Reads the bundle archive `bytes`, which the module keeps for as long as
/// the bundle or a pipeline made from it lives. Its members must be stored
/// uncompressed, as `divvun-runtime bundle` stores them.
#[wasm_bindgen(js_name = readBundle)]
pub async fn read_bundle(bytes: Vec<u8>) -> Result<Bundle, GlueError> {
    runtime::run(async move {
        let archive = MemoryBundle::new(bytes)
            .map_err(|e| GlueError::from_runtime(Code::InvalidBundle, &e))?;
        let archive = Arc::new(archive);
        let metadata = divvun_runtime::bundle::Bundle::metadata_from_memory(Arc::clone(&archive))
            .await
            .map_err(|e| GlueError::from_runtime(Code::InvalidBundle, &e))?;
        Ok(Bundle { archive, metadata })
    })
    .await?
}

#[wasm_bindgen]
impl Bundle {
    /// The names of its pipelines, in pipeline.json's order.
    pub fn pipelines(&self) -> Vec<String> {
        self.metadata.pipelines.keys().cloned().collect()
    }

    #[wasm_bindgen(js_name = defaultPipeline)]
    pub fn default_pipeline(&self) -> String {
        self.metadata.default.clone()
    }

    // [spec:drt:sem:wasm.output]
    /// Loads the pipeline `name`, or the default one, with `config` (JSON
    /// text) as each command's config, keyed by command. Resolves to a
    /// `Pipeline`.
    pub fn create(&self, name: Option<String>, config: String) -> js_sys::Promise {
        let archive = Arc::clone(&self.archive);
        let unknown = name
            .as_ref()
            .filter(|name| !self.metadata.pipelines.contains_key(name.as_str()))
            .cloned();
        wasm_bindgen_futures::future_to_promise(async move {
            if let Some(name) = unknown {
                return Err(GlueError::new(
                    Code::InvalidArgument,
                    format!("the bundle has no pipeline called {name}"),
                )
                .into());
            }
            let config: serde_json::Value = serde_json::from_str(&config).map_err(|e| {
                GlueError::new(Code::InvalidArgument, format!("config is not JSON: {e}"))
            })?;
            let pipeline = runtime::run(async move {
                let bundle = divvun_runtime::bundle::Bundle::from_memory(archive, name.as_deref())
                    .await
                    .map_err(|e| GlueError::from_runtime(Code::LoadFailed, &e))?;
                let handle = bundle
                    .create(config)
                    .await
                    .map_err(|e| GlueError::from_runtime(Code::LoadFailed, &e))?;
                Ok::<_, GlueError>(Pipeline::new(bundle, handle))
            })
            .await??;
            Ok(pipeline.into())
        })
    }
}
