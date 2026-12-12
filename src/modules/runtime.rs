use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use async_trait::async_trait;
use divvun_runtime_macros::rt_command;
use futures_util::StreamExt;

use crate::{
    ast::{self, PipelineHandle},
    bundle::Bundle,
};

use super::{CommandRunner, Context, DataRef, PipelineValue, PipelineValues};

// [spec:drt:req:runtime.forward+1]
// [spec:drt:req:runtime.forward.reuse+1]
// [spec:drt:req:runtime.forward.bound]
/// Runs its input through the default pipeline of another bundle: the
/// `.drb` archive `pipeline_path` names among this bundle's assets, read as
/// any command reads its models. The configuration the command runs with is
/// that pipeline's configuration, and the values that pipeline gives for an
/// input, of whatever type, are the command's. It keeps the pipelines of the
/// last few configurations it ran with running, and every input given one of
/// those configurations goes through its pipeline.
#[derive(facet::Facet)]
pub struct Forward {
    #[facet(opaque)]
    bundle: Bundle,
    #[facet(opaque)]
    pipelines: Mutex<Pipelines>,
    /// Held while a pipeline starts, so inputs that arrive together with a
    /// new configuration start one between them.
    #[facet(opaque)]
    starting: tokio::sync::Mutex<()>,
}

// [spec:drt:req:runtime.forward.bound]
/// The most pipelines a [`Forward`] keeps while no more than this many
/// configurations have inputs in flight. Each holds a task per command of the
/// other pipeline and the channels between them, but no models of its own:
/// those are the bundle's, which every pipeline shares. A caller that moves
/// between a few configurations keeps them all running; one that gives every
/// input another configuration starts a pipeline for each, and keeps only
/// the last few.
const KEPT_PIPELINES: usize = 4;

/// The pipelines a [`Forward`] keeps, by configuration.
#[derive(Default)]
struct Pipelines {
    kept: Vec<Kept>,
    /// Counts the uses of every pipeline, to order them.
    clock: u64,
}

struct Kept {
    /// Compared as JSON values, so the order of an object's keys does not
    /// matter.
    config: serde_json::Value,
    handle: Arc<PipelineHandle>,
    in_flight: usize,
    /// The [`clock`](Pipelines::clock) when it was last used.
    used: u64,
}

impl Pipelines {
    /// Gives the pipeline kept for `config` to one more input.
    fn take(&mut self, config: &serde_json::Value) -> Option<Arc<PipelineHandle>> {
        self.clock += 1;
        let kept = self.kept.iter_mut().find(|kept| kept.config == *config)?;
        kept.in_flight += 1;
        kept.used = self.clock;
        Some(kept.handle.clone())
    }

    // [spec:drt:req:runtime.forward.bound]
    /// Takes out the least recently used pipelines with no input in flight
    /// until [`KEPT_PIPELINES`] are kept or none is idle, for the caller to
    /// drop, which closes them, once the lock is let go.
    fn trim(&mut self) -> Vec<Kept> {
        let mut closed = Vec::new();
        while self.kept.len() > KEPT_PIPELINES {
            let idle = self
                .kept
                .iter()
                .enumerate()
                .filter(|(_, kept)| kept.in_flight == 0)
                .min_by_key(|(_, kept)| kept.used);
            let Some((index, _)) = idle else { break };
            closed.push(self.kept.remove(index));
        }
        closed
    }
}

/// One input's hold on the pipeline it runs through, which keeps the
/// pipeline from being closed. Dropped when the input ends or is given up.
struct Hold<'a> {
    forward: &'a Forward,
    handle: Arc<PipelineHandle>,
}

// [spec:drt:req:runtime.forward.bound]
impl Drop for Hold<'_> {
    fn drop(&mut self) {
        let mut pipelines = self.forward.lock();
        pipelines.clock += 1;
        let clock = pipelines.clock;
        let held = pipelines
            .kept
            .iter_mut()
            .find(|kept| Arc::ptr_eq(&kept.handle, &self.handle));
        if let Some(kept) = held {
            kept.in_flight -= 1;
            kept.used = clock;
        }
        let closed = pipelines.trim();
        drop(pipelines);
        drop(closed);
    }
}

impl Forward {
    fn lock(&self) -> std::sync::MutexGuard<'_, Pipelines> {
        self.pipelines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    // [spec:drt:req:runtime.forward.reuse+1]
    // [spec:drt:req:runtime.forward.bound]
    /// Gives one input the pipeline kept for `config`, starting it if none is.
    async fn hold(&self, config: &serde_json::Value) -> Result<Hold<'_>, crate::modules::Error> {
        let hold = |handle| Hold {
            forward: self,
            handle,
        };
        if let Some(handle) = self.lock().take(config) {
            return Ok(hold(handle));
        }
        let _starting = self.starting.lock().await;
        // Another input may have started it while this one waited.
        if let Some(handle) = self.lock().take(config) {
            return Ok(hold(handle));
        }
        let handle = Arc::new(
            self.bundle
                .create(config.clone())
                .await
                .map_err(crate::modules::Error::wrap)?,
        );
        let mut pipelines = self.lock();
        pipelines.clock += 1;
        let used = pipelines.clock;
        pipelines.kept.push(Kept {
            config: config.clone(),
            handle: handle.clone(),
            in_flight: 1,
            used,
        });
        let closed = pipelines.trim();
        drop(pipelines);
        drop(closed);
        Ok(hold(handle))
    }
}

// [spec:drt:req:runtime.forward+1]
// [spec:drt:req:runtime.forward.load]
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
            starting: Default::default(),
        }) as _)
    }
}

// [spec:drt:req:runtime.forward.run]
// [spec:drt:req:runtime.forward.reuse+1]
#[async_trait]
impl CommandRunner for Forward {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;
        let hold = self.hold(&config).await?;
        let mut stream = hold.handle.forward(PipelineValue::String(input)).await;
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
mod bound_tests;
#[cfg(test)]
mod reuse_tests;

#[cfg(test)]
mod tests {
    use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
    use serde_json::json;

    use super::*;

    fn fails_at_its_path(seen: Vec<String>) -> Result<(), String> {
        let at = "at pipeline.json:/args/pipeline_path";
        let want = [
            format!("None: {at}"),
            format!("Some(\"absent.drb\"): {at}"),
            format!("Some(\"broken.drb\"): {at}"),
        ];
        if seen == want {
            Ok(())
        } else {
            Err(format!("saw {seen:#?}, want {want:#?}"))
        }
    }

    // [spec:drt:req:runtime.forward.load/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_bundle_that_does_not_load_fails_building() -> Result<(), String> {
        /// What building the command gives with no `pipeline_path`, with one
        /// to a bundle that is missing and with one to a bundle that does not
        /// load, each error as its help.
        async fn step() -> Vec<String> {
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
            let mut seen = Vec::new();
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
                seen.push(match Forward::new(context.clone(), args).await {
                    Ok(_) => format!("{path:?}: built"),
                    Err(error) => match miette::Diagnostic::help(&error) {
                        Some(help) => format!("{path:?}: {help}"),
                        None => format!("{path:?}: {error}, with no help"),
                    },
                });
            }
            seen
        }
        fails_at_its_path(step().await)
    }
}
