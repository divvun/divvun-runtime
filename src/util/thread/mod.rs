//! Threads: std's where std can start one, and Web Workers sharing the
//! module's memory on wasm32-unknown-unknown, where it cannot.
//!
//! A wasm module can run Rust on another thread only when it is built with
//! shared memory: `-C target-feature=+atomics,+bulk-memory,+mutable-globals`
//! over a std rebuilt to match (`-Z build-std=std,panic_abort`), linked with
//! `--shared-memory --import-memory --max-memory=<bytes>` and exporting
//! `__heap_base`, `__tls_base`, `__tls_size`, `__tls_align` and
//! `__wasm_init_tls` for wasm-bindgen. Without shared memory there is no
//! thread to start: [`spawn`] does not exist, and `spawn_blocking` runs
//! its work in place. build.rs sets the `threads` and `web_threads` cfgs that
//! tell these cases apart.
//!
//! On wasm, threads are pooled and reused: a thread that finishes its work
//! waits for more. Each command that keeps a thread
//! ([`Worker`](crate::util::worker::Worker)) holds one for as long as it
//! lives, and every blocking task holds one while it runs. On the web, no
//! thread starts before `start_host` names the thread that creates them,
//! which must never block.

#[cfg(all(threads, target_family = "wasm"))]
mod pool;
#[cfg(web_threads)]
mod web;

#[cfg(all(threads, target_family = "wasm"))]
pub use pool::start;
#[cfg(web_threads)]
pub(crate) use web::sleep as sleep_on_host;
#[cfg(web_threads)]
pub use web::{start_host, thread_number};

/// A blocking task that ended without an answer: it panicked, or no thread
/// could be started to run it.
#[derive(Debug)]
pub struct BlockingTaskFailed(String);

impl std::fmt::Display for BlockingTaskFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "blocking task failed: {}", self.0)
    }
}

impl std::error::Error for BlockingTaskFailed {}

/// Start a thread named `name` running `f`. Nothing waits for it to end.
#[cfg(not(target_family = "wasm"))]
pub fn spawn<F>(name: &str, f: F) -> std::io::Result<()>
where
    F: FnOnce() + Send + 'static,
{
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(f)
        .map(drop)
}

// [spec:drt:req:wasm.host.pool]
/// Run `f` on a pooled thread, starting one if none is idle. Nothing waits
/// for it to end. Pooled threads are shared, so `name` names none of them.
#[cfg(all(threads, target_family = "wasm"))]
pub fn spawn<F>(_name: &str, f: F) -> std::io::Result<()>
where
    F: FnOnce() + Send + 'static,
{
    pool::execute(Box::new(f))
}

/// Run `f`, which blocks, off the async executor: on tokio's blocking pool.
#[cfg(any(
    feature = "fs",
    feature = "mod-hfst",
    feature = "mod-cg3",
    feature = "mod-ssml"
))]
#[cfg(not(target_family = "wasm"))]
pub(crate) async fn spawn_blocking<F, R>(f: F) -> Result<R, BlockingTaskFailed>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| BlockingTaskFailed(e.to_string()))
}

// [spec:drt:req:wasm.host.pool]
/// Run `f`, which blocks, off the async executor: on a pooled thread.
/// tokio's blocking pool starts its threads through std, which cannot start
/// one on wasm32-unknown-unknown.
#[cfg(any(
    feature = "fs",
    feature = "mod-hfst",
    feature = "mod-cg3",
    feature = "mod-ssml"
))]
#[cfg(all(threads, target_family = "wasm"))]
pub(crate) async fn spawn_blocking<F, R>(f: F) -> Result<R, BlockingTaskFailed>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    spawn("blocking", move || {
        let _ = tx.send(f());
    })
    .map_err(|e| BlockingTaskFailed(e.to_string()))?;
    rx.await
        .map_err(|_| BlockingTaskFailed("it panicked".to_owned()))
}

// [spec:drt:req:wasm.host.pool]
/// Run `f`, which blocks, in place: there is no other thread to run it on.
#[cfg(any(
    feature = "fs",
    feature = "mod-hfst",
    feature = "mod-cg3",
    feature = "mod-ssml"
))]
#[cfg(not(threads))]
pub(crate) async fn spawn_blocking<F, R>(f: F) -> Result<R, BlockingTaskFailed>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    Ok(f())
}

// [spec:drt:req:module.blocking-errors]
/// Run `f`, which blocks, for the command named `command`, as
/// [`spawn_blocking`] does. If `f` panics or cannot be started, the error
/// names the command, to fail the input it was working on: a panic in the
/// command's `forward` would end its stage, and every input after.
#[cfg(any(feature = "mod-ssml", feature = "mod-divvun", feature = "mod-speech"))]
pub(crate) async fn spawn_blocking_for<F, R>(
    command: &str,
    f: F,
) -> Result<R, crate::modules::Error>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    spawn_blocking(f)
        .await
        .map_err(|e| crate::modules::Error::msg(format!("{command}: {e}")))
}

#[cfg(any(feature = "mod-ssml", feature = "mod-divvun", feature = "mod-speech"))]
#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use std::sync::Arc;

    use crate::modules::{
        CommandRunner, Envelope, Error, PipelineEvent, PipelineValue, PipelineValues,
    };

    /// Upper-cases its input on a blocking task, which panics on `panic`.
    struct Fragile;

    #[async_trait::async_trait]
    impl CommandRunner for Fragile {
        async fn forward(
            self: Arc<Self>,
            input: PipelineValue,
            _config: Arc<serde_json::Value>,
        ) -> Result<PipelineValues, Error> {
            let input = input.try_into_string()?;
            let output = super::spawn_blocking_for("test::fragile", move || {
                assert_ne!(input, "panic", "the blocking work panics");
                input.to_uppercase()
            })
            .await?;
            Ok(output.into())
        }

        fn name(&self) -> &'static str {
            "test::fragile"
        }
    }

    fn value(input: u64, text: &str) -> Envelope {
        Envelope {
            input,
            event: PipelineEvent::Value(PipelineValue::String(text.into())),
        }
    }

    // [spec:drt:req:module.blocking-errors/test]
    #[tokio::test]
    async fn a_blocking_panic_fails_only_its_input() {
        let (input_tx, input_rx) = tokio::sync::mpsc::channel(16);
        let (output_tx, mut output_rx) = tokio::sync::mpsc::channel(16);
        let output = crate::modules::PipelineValueTx {
            consumers: vec![output_tx],
        };
        let stage = Arc::new(Fragile).forward_stream(
            input_rx,
            output,
            None,
            Arc::new(serde_json::Value::Null),
        );

        input_tx.send(value(1, "panic")).await.unwrap();
        let failed = output_rx.recv().await.unwrap();
        assert_eq!(failed.input, 1);
        match failed.event {
            PipelineEvent::Error(e) => {
                assert!(e.to_string().starts_with("test::fragile: "), "{e}")
            }
            other => panic!("the panicking input fails, not {other}"),
        }

        input_tx.send(value(2, "fine")).await.unwrap();
        let fine = output_rx.recv().await.unwrap();
        assert_eq!(fine.input, 2);
        match fine.event {
            PipelineEvent::Value(PipelineValue::String(s)) => assert_eq!(s, "FINE"),
            other => panic!("the next input gets its value, not {other}"),
        }

        input_tx.send(Envelope::close()).await.unwrap();
        assert!(matches!(
            output_rx.recv().await.unwrap().event,
            PipelineEvent::Close
        ));
        stage.await.unwrap().unwrap();
    }
}
