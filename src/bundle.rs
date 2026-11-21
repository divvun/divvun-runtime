#[cfg(feature = "fs")]
use std::path::Path;
use std::sync::Arc;

#[cfg(feature = "fs")]
use box_format::OpenError;

use crate::{
    ast::{self, Pipe, PipelineBundle, PipelineDefinition, PipelineHandle},
    modules::{self, Context, MemoryBundle, TapFn},
};

#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    // See `ast::Error`: `transparent` keeps the message from being repeated
    // once per wrapper layer.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Ast(#[from] ast::Error),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Command(#[from] modules::Error),
    #[cfg(feature = "fs")]
    #[error(transparent)]
    Bundle(#[from] OpenError),
}

// [spec:drt:def:bundle]
pub struct Bundle {
    context: Arc<Context>,
    bundle: Arc<PipelineBundle>,
    pipe: Pipe,
}

impl Drop for Bundle {
    fn drop(&mut self) {
        tracing::trace!("DROPPING BUNDLE");
    }
}

impl Bundle {
    // [spec:drt:req:bundle.metadata]
    /// The pipelines of the bundle archive `bytes` (a `.drb`), without
    /// loading any of them.
    pub async fn metadata_from_bytes(bytes: Vec<u8>) -> Result<Arc<PipelineBundle>, Error> {
        Self::metadata_from_memory(Arc::new(MemoryBundle::new(bytes)?)).await
    }

    // [spec:drt:req:bundle.metadata]
    /// The pipelines of a bundle archive held in memory, without loading any
    /// of them.
    pub async fn metadata_from_memory(
        archive: Arc<MemoryBundle>,
    ) -> Result<Arc<PipelineBundle>, Error> {
        let context = Context {
            data: modules::DataRef::Memory(archive),
            dev: false,
            base_path: None,
        };
        Ok(Arc::new(context.load_pipeline_bundle().await?))
    }

    // [spec:drt:req:bundle.memory]
    /// Load the default pipeline of the bundle archive `bytes` (a `.drb`),
    /// held in memory: how a build without the `fs` feature reads a bundle.
    pub async fn from_bytes(bytes: Vec<u8>) -> Result<Bundle, Error> {
        Self::from_memory(Arc::new(MemoryBundle::new(bytes)?), None).await
    }

    // [spec:drt:req:bundle.memory]
    pub async fn from_bytes_named(bytes: Vec<u8>, pipeline_name: &str) -> Result<Bundle, Error> {
        Self::from_memory(Arc::new(MemoryBundle::new(bytes)?), Some(pipeline_name)).await
    }

    // [spec:drt:req:bundle.memory]
    /// Load the pipeline `pipeline_name`, or the default one, of a bundle
    /// archive held in memory. Pipelines loaded from one archive share the
    /// models they have in common, for as long as any of them holds one.
    pub async fn from_memory(
        archive: Arc<MemoryBundle>,
        pipeline_name: Option<&str>,
    ) -> Result<Bundle, Error> {
        let context = Context {
            data: modules::DataRef::Memory(archive),
            dev: false,
            base_path: None,
        };
        Self::from_context(context, pipeline_name).await
    }

    // [spec:drt:req:bundle.load]
    async fn from_context(
        mut context: Context,
        pipeline_name: Option<&str>,
    ) -> Result<Bundle, Error> {
        let bundle = Arc::new(context.load_pipeline_bundle().await?);
        let defn = if let Some(name) = pipeline_name {
            context.load_pipeline_definition_named(name).await?
        } else {
            context.load_pipeline_definition().await?
        };

        // Update context with pipeline's dev flag
        context.dev = defn.dev;
        let context = Arc::new(context);

        let pipe = Pipe::new(context.clone(), Arc::new(defn)).await?;

        Ok(Bundle {
            context,
            bundle,
            pipe,
        })
    }

    // [spec:drt:req:bundle.metadata]
    #[cfg(feature = "fs")]
    pub async fn metadata_from_bundle<P: AsRef<Path>>(
        bundle_path: P,
    ) -> Result<Arc<PipelineBundle>, Error> {
        let box_file = box_format::BoxFileReader::open(bundle_path).await?;
        let context = Context {
            data: modules::DataRef::BoxFile(Box::new(box_file)),
            dev: false,
            base_path: None,
        };
        Ok(Arc::new(context.load_pipeline_bundle().await?))
    }

    // [spec:drt:req:bundle.metadata]
    #[cfg(feature = "fs")]
    pub async fn metadata_from_path<P: AsRef<Path>>(
        contents_path: P,
    ) -> Result<Arc<PipelineBundle>, Error> {
        let base = if contents_path.as_ref().is_dir() {
            contents_path.as_ref()
        } else {
            contents_path.as_ref().parent().unwrap()
        };

        let context = Context {
            data: modules::DataRef::Path(base.to_path_buf()),
            dev: false,
            base_path: None,
        };
        Ok(Arc::new(context.load_pipeline_bundle().await?))
    }

    // [spec:drt:req:bundle.archive]
    #[cfg(feature = "fs")]
    pub async fn from_bundle<P: AsRef<Path>>(bundle_path: P) -> Result<Bundle, Error> {
        Self::_from_bundle_named(bundle_path, None).await
    }

    // [spec:drt:req:bundle.archive]
    #[cfg(feature = "fs")]
    async fn _from_bundle_named<P: AsRef<Path>>(
        bundle_path: P,
        pipeline_name: Option<&str>,
    ) -> Result<Bundle, Error> {
        tracing::debug!("Loading bundle");
        let box_file = box_format::BoxFileReader::open(bundle_path).await?;
        let context = Context {
            data: modules::DataRef::BoxFile(Box::new(box_file)),
            dev: false,
            base_path: None,
        };
        Self::from_context(context, pipeline_name).await
    }

    // [spec:drt:req:bundle.archive]
    #[cfg(feature = "fs")]
    pub async fn from_bundle_named<P: AsRef<Path>>(
        bundle_path: P,
        pipeline_name: &str,
    ) -> Result<Bundle, Error> {
        Self::_from_bundle_named(bundle_path, Some(pipeline_name)).await
    }

    // [spec:drt:req:bundle.directory]
    #[cfg(feature = "fs")]
    pub async fn from_path<P: AsRef<Path>>(contents_path: P) -> Result<Bundle, Error> {
        Self::_from_path_named(contents_path, None).await
    }

    // [spec:drt:req:bundle.directory]
    #[cfg(feature = "fs")]
    async fn _from_path_named<P: AsRef<Path>>(
        contents_path: P,
        pipeline_name: Option<&str>,
    ) -> Result<Bundle, Error> {
        tracing::debug!(
            "Loading bundle from path: {}",
            contents_path.as_ref().display()
        );

        let base = if contents_path.as_ref().is_dir() {
            contents_path.as_ref()
        } else {
            contents_path.as_ref().parent().unwrap()
        };

        let context = Context {
            data: modules::DataRef::Path(base.to_path_buf()),
            dev: false,
            base_path: Some(base.to_path_buf()),
        };
        Self::from_context(context, pipeline_name).await
    }

    // [spec:drt:req:bundle.directory]
    #[cfg(feature = "fs")]
    pub async fn from_path_named<P: AsRef<Path>>(
        contents_path: P,
        pipeline_name: &str,
    ) -> Result<Bundle, Error> {
        Self::_from_path_named(contents_path, Some(pipeline_name)).await
    }

    // [spec:drt:def:pipeline.handle]
    // [spec:drt:req:pipeline.config]
    pub async fn create(&self, config: serde_json::Value) -> Result<PipelineHandle, Error> {
        self.pipe
            .create_stream(Arc::new(config), None)
            .await
            .map_err(|e| Error::Ast(e))
    }

    // [spec:drt:req:pipeline.config.tap]
    pub async fn create_with_tap(
        &self,
        config: serde_json::Value,
        tap: Arc<TapFn>,
    ) -> Result<PipelineHandle, Error> {
        self.pipe
            .create_stream(Arc::new(config), Some(tap))
            .await
            .map_err(|e| Error::Ast(e))
    }

    // [spec:drt:req:bundle.pipelines]
    pub fn definition(&self) -> &Arc<PipelineDefinition> {
        &self.pipe.defn
    }

    // [spec:drt:req:bundle.pipelines]
    pub fn command<'a, T: modules::CommandRunner>(
        &'a self,
        key: Option<&'a str>,
    ) -> Option<(&'a str, &'a T)> {
        self.pipe.command(key)
    }

    // [spec:drt:def:bundle.context]
    pub fn context(&self) -> &Arc<Context> {
        &self.context
    }

    // [spec:drt:req:bundle.pipelines]
    pub fn list_pipelines(&self) -> Vec<&str> {
        self.bundle.list_pipelines()
    }

    // [spec:drt:req:bundle.pipelines]
    pub fn bundle(&self) -> &Arc<PipelineBundle> {
        &self.bundle
    }
}
