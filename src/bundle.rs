//! Loading bundles, from a `.drb` archive, an unpacked bundle directory, or
//! an archive's bytes in memory, into a [`Bundle`] whose pipeline
//! [`Bundle::create`] starts.

#[cfg(feature = "fs")]
use std::path::Path;
use std::{collections::HashMap, sync::Arc};

#[cfg(feature = "fs")]
use box_format::OpenError;

use crate::{
    ast::{self, Pipe, PipelineBundle, PipelineDefinition, PipelineHandle},
    modules::{self, Context, MemoryBundle, TapFn},
};

/// An error from loading a bundle or starting its pipeline.
#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    // See `ast::Error`: `transparent` keeps the message from being repeated
    // once per wrapper layer.
    /// The pipeline's commands could not be initialized or started.
    #[error(transparent)]
    #[diagnostic(transparent)]
    Ast(#[from] ast::Error),
    /// The bundle could not be read: its archive, its `pipeline.json`, or
    /// the pipeline asked for.
    #[error(transparent)]
    #[diagnostic(transparent)]
    Command(#[from] modules::Error),
    /// The `.drb` archive could not be opened.
    #[cfg(feature = "fs")]
    #[error(transparent)]
    Bundle(#[from] OpenError),
}

// [spec:drt:def:bundle]
/// One pipeline of a bundle, loaded: its commands initialized, their models
/// loaded, ready for [`create`](Self::create) to start. Every handle it
/// starts shares those commands.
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

// [spec:drt:req:bundle.path-errors+1]
/// The bundle directory `path` names: `path` itself, or the directory of the
/// file it names. Fails for an empty path, which names neither.
#[cfg(feature = "fs")]
fn bundle_directory(path: &Path) -> Result<&Path, Error> {
    if path.is_dir() {
        return Ok(path);
    }
    path.parent().ok_or_else(|| {
        Error::Command(modules::Error::msg(format!(
            "no bundle at {:?}: the path names no directory",
            path
        )))
    })
}

// [spec:drt:req:bundle.load+1]
/// Takes the pipeline `name`, or else the default one, from `bundle`, giving
/// each command whose definition has no `kind` the
/// [`kind`](modules::CommandDef::kind) its command registered. Fails if the
/// bundle has no such pipeline.
fn pipeline_definition(
    bundle: &PipelineBundle,
    name: Option<&str>,
) -> Result<PipelineDefinition, modules::Error> {
    let mut pipeline = bundle
        .get_pipeline(name)
        .ok_or_else(|| {
            match name {
                Some(name) => modules::Error::msg(format!("Pipeline '{}' not found", name)),
                None => modules::Error::msg("No default pipeline found"),
            }
            .at_file("pipeline.json")
        })?
        .clone();

    let module_map = modules::get_modules()
        .iter()
        .flat_map(|x| x.commands.iter().map(|cmd| ((x.name, cmd.name), cmd)))
        .collect::<HashMap<_, _>>();
    for command in pipeline.commands.values_mut() {
        if command.kind.is_none()
            && let Some(cmd_def) =
                module_map.get(&(command.module.as_str(), command.command.as_str()))
        {
            command.kind = cmd_def.kind.map(str::to_string);
        }
    }

    Ok(pipeline)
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
    /// Loads the default pipeline of the bundle archive `bytes` (a `.drb`),
    /// held in memory: how a build without the `fs` feature reads a bundle.
    pub async fn from_bytes(bytes: Vec<u8>) -> Result<Bundle, Error> {
        Self::from_memory(Arc::new(MemoryBundle::new(bytes)?), None).await
    }

    // [spec:drt:req:bundle.memory]
    /// Loads the pipeline `pipeline_name` of the bundle archive `bytes` (a
    /// `.drb`), held in memory. Fails if the bundle has no pipeline of that
    /// name.
    pub async fn from_bytes_named(bytes: Vec<u8>, pipeline_name: &str) -> Result<Bundle, Error> {
        Self::from_memory(Arc::new(MemoryBundle::new(bytes)?), Some(pipeline_name)).await
    }

    // [spec:drt:req:bundle.memory]
    /// Loads the pipeline `pipeline_name`, or the default one, of a bundle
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

    // [spec:drt:req:bundle.load+1]
    async fn from_context(context: Context, pipeline_name: Option<&str>) -> Result<Bundle, Error> {
        let bundle = Arc::new(context.load_pipeline_bundle().await?);
        Self::from_context_with(context, bundle, pipeline_name).await
    }

    // [spec:drt:req:bundle.load+1]
    // [spec:drt:req:bundle.definition]
    async fn from_context_with(
        mut context: Context,
        bundle: Arc<PipelineBundle>,
        pipeline_name: Option<&str>,
    ) -> Result<Bundle, Error> {
        let defn = pipeline_definition(&bundle, pipeline_name)?;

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
    /// Reads the pipelines of the bundle archive (a `.drb`) at `bundle_path`,
    /// without loading any of them.
    #[cfg(feature = "fs")]
    pub async fn metadata_from_bundle<P: AsRef<Path>>(
        bundle_path: P,
    ) -> Result<Arc<PipelineBundle>, Error> {
        let archive = modules::archive::Archive::open(bundle_path)?;
        let context = Context {
            data: modules::DataRef::BoxFile(Box::new(archive)),
            dev: false,
            base_path: None,
        };
        Ok(Arc::new(context.load_pipeline_bundle().await?))
    }

    // [spec:drt:req:bundle.metadata]
    /// Reads the pipelines of the `pipeline.json` in the directory
    /// `contents_path`, or in the directory of the file it names, without
    /// loading any of them.
    #[cfg(feature = "fs")]
    pub async fn metadata_from_path<P: AsRef<Path>>(
        contents_path: P,
    ) -> Result<Arc<PipelineBundle>, Error> {
        let base = bundle_directory(contents_path.as_ref())?;

        let context = Context {
            data: modules::DataRef::Path(base.to_path_buf()),
            dev: false,
            base_path: None,
        };
        Ok(Arc::new(context.load_pipeline_bundle().await?))
    }

    // [spec:drt:req:bundle.archive]
    /// Loads the default pipeline of the bundle archive (a `.drb`) at
    /// `bundle_path`, which holds `pipeline.json` and the assets at its root.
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
        let archive = modules::archive::Archive::open(bundle_path)?;
        let context = Context {
            data: modules::DataRef::BoxFile(Box::new(archive)),
            dev: false,
            base_path: None,
        };
        Self::from_context(context, pipeline_name).await
    }

    // [spec:drt:req:bundle.archive]
    /// Loads the pipeline `pipeline_name` of the bundle archive at
    /// `bundle_path`, as [`from_bundle`](Self::from_bundle) does. Fails if
    /// the bundle has no pipeline of that name.
    #[cfg(feature = "fs")]
    pub async fn from_bundle_named<P: AsRef<Path>>(
        bundle_path: P,
        pipeline_name: &str,
    ) -> Result<Bundle, Error> {
        Self::_from_bundle_named(bundle_path, Some(pipeline_name)).await
    }

    // [spec:drt:req:bundle.archive.embedded]
    /// Loads the pipeline `pipeline_name`, or else the default one, of the
    /// bundle archive (a `.drb`) stored at `member` in the box archive at
    /// `archive_path`, such as a package's box. The bundle is read in place,
    /// through one memory map of the box: nothing is extracted. Fails if the
    /// box has no file at `member`, if that file is compressed or no bundle
    /// archive, or if the bundle has no such pipeline.
    #[cfg(feature = "fs")]
    pub async fn from_embedded_bundle<P: AsRef<Path>>(
        archive_path: P,
        member: &str,
        pipeline_name: Option<&str>,
    ) -> Result<Bundle, Error> {
        let archive = modules::archive::Archive::open(archive_path)?.embedded(member)?;
        let context = Context {
            data: modules::DataRef::BoxFile(Box::new(archive)),
            dev: false,
            base_path: None,
        };
        Self::from_context(context, pipeline_name).await
    }

    // [spec:drt:req:bundle.directory]
    /// Loads the default pipeline of the unpacked bundle in the directory
    /// `contents_path`, or in the directory of the file it names: the
    /// `pipeline.json` there, and the files it names from the `assets/`
    /// subdirectory. A development pipeline may also use `@` paths, relative
    /// to that directory.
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

        let base = bundle_directory(contents_path.as_ref())?;

        let context = Context {
            data: modules::DataRef::Path(base.to_path_buf()),
            dev: false,
            base_path: Some(base.to_path_buf()),
        };
        Self::from_context(context, pipeline_name).await
    }

    // [spec:drt:req:bundle.directory]
    /// Loads the pipeline `pipeline_name` of the unpacked bundle at
    /// `contents_path`, as [`from_path`](Self::from_path) does. Fails if the
    /// bundle has no pipeline of that name.
    #[cfg(feature = "fs")]
    pub async fn from_path_named<P: AsRef<Path>>(
        contents_path: P,
        pipeline_name: &str,
    ) -> Result<Bundle, Error> {
        Self::_from_path_named(contents_path, Some(pipeline_name)).await
    }

    // [spec:drt:req:bundle.definition]
    /// Loads the pipeline `pipeline_name`, or else the default one, of
    /// `definition`, a bundle's `pipeline.json` already parsed, such as the
    /// CLI builds from a TypeScript pipeline. Reads no `pipeline.json`: only
    /// the assets, from the bundle directory `contents_path` names, as
    /// [`from_path`](Self::from_path) takes it. Fails if `definition` has no
    /// such pipeline.
    #[cfg(feature = "fs")]
    pub async fn from_definition<P: AsRef<Path>>(
        definition: PipelineBundle,
        contents_path: P,
        pipeline_name: Option<&str>,
    ) -> Result<Bundle, Error> {
        let base = bundle_directory(contents_path.as_ref())?;
        let context = Context {
            data: modules::DataRef::Path(base.to_path_buf()),
            dev: false,
            base_path: Some(base.to_path_buf()),
        };
        Self::from_context_with(context, Arc::new(definition), pipeline_name).await
    }

    // [spec:drt:def:pipeline.handle+1]
    // [spec:drt:req:pipeline.config]
    /// Starts the pipeline, and gives the handle to run inputs through. Each
    /// call starts a new run, with its own tasks, sharing the initialized
    /// commands.
    ///
    /// `config` is a JSON object whose keys are command ids, the keys of the
    /// pipeline's [`commands`](PipelineDefinition::commands), each giving
    /// that command's configuration; a command it leaves out gets `null`, so
    /// `{}` configures none. See [`Pipe::create_stream`] for when it fails or
    /// panics.
    pub async fn create(&self, config: serde_json::Value) -> Result<PipelineHandle, Error> {
        self.pipe
            .create_stream(Arc::new(config), None)
            .await
            .map_err(Error::Ast)
    }

    // [spec:drt:req:pipeline.config.tap]
    /// Starts the pipeline as [`create`](Self::create) does, calling `tap`
    /// with each value a command gives before it goes on, as
    /// [`Pipe::create_stream`] describes.
    pub async fn create_with_tap(
        &self,
        config: serde_json::Value,
        tap: Arc<TapFn>,
    ) -> Result<PipelineHandle, Error> {
        self.pipe
            .create_stream(Arc::new(config), Some(tap))
            .await
            .map_err(Error::Ast)
    }

    // [spec:drt:req:bundle.pipelines]
    /// Returns the definition of the loaded pipeline, with each command's
    /// [`kind`](crate::ast::Command::kind) filled in from its module when
    /// `pipeline.json` leaves it out.
    pub fn definition(&self) -> &Arc<PipelineDefinition> {
        &self.pipe.defn
    }

    // [spec:drt:req:bundle.pipelines]
    /// Finds an initialized command of the loaded pipeline by id and type,
    /// as [`Pipe::command`] does, to call it directly.
    pub fn command<'a, T: modules::CommandRunner>(
        &'a self,
        key: Option<&'a str>,
    ) -> Option<(&'a str, &'a T)> {
        self.pipe.command(key)
    }

    // [spec:drt:def:bundle.context]
    /// Returns the context the pipeline's commands read the bundle's assets
    /// through.
    pub fn context(&self) -> &Arc<Context> {
        &self.context
    }

    // [spec:drt:req:bundle.pipelines]
    /// Lists the names of every pipeline in the bundle, the loaded one among
    /// them.
    pub fn list_pipelines(&self) -> Vec<&str> {
        self.bundle.list_pipelines()
    }

    // [spec:drt:req:bundle.pipelines]
    /// Returns every pipeline of the bundle, as its `pipeline.json` gives
    /// them.
    pub fn bundle(&self) -> &Arc<PipelineBundle> {
        &self.bundle
    }
}
