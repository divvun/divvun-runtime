//! The thread the runtime runs on, and how the host's calls reach it.
//!
//! The runtime blocks the thread it runs on whenever it waits, and the host
//! may never block, so the runtime gets a thread of its own. The host starts
//! each call's work there and awaits its result, staying free to start the
//! threads the work asks for.

use std::future::Future;
use std::sync::OnceLock;

use tokio::runtime::Handle;
use tokio::sync::oneshot;
use wasm_bindgen::prelude::*;

use crate::error::{Code, GlueError};
use crate::sink;

static RUNTIME: OnceLock<Handle> = OnceLock::new();

// [spec:drt:req:wasm.runtime-thread]
/// Makes this thread the host, which starts every thread from here on with
/// glue imported from `glue_url`, and starts the runtime's thread. The
/// wrapper calls it once, from `init()`, after `install`.
#[wasm_bindgen(js_name = startRuntime)]
pub async fn start_runtime(glue_url: String) -> Result<(), GlueError> {
    divvun_runtime::util::thread::start_host(glue_url, sink::trapped)
        .map_err(|e| GlueError::new(Code::ThreadFailed, e.to_string()))?;

    let (tx, rx) = oneshot::channel();
    divvun_runtime::util::thread::spawn("divvun-runtime", move || {
        // No timers: tokio's clock is std's, which wasm32-unknown-unknown
        // does not have.
        match tokio::runtime::Builder::new_current_thread().build() {
            Ok(runtime) => {
                let _ = tx.send(Ok(runtime.handle().clone()));
                runtime.block_on(std::future::pending::<()>());
            }
            Err(e) => {
                let _ = tx.send(Err(e.to_string()));
            }
        }
    })
    .map_err(|e| GlueError::new(Code::ThreadFailed, e.to_string()))?;

    let handle = rx
        .await
        .map_err(|_| GlueError::new(Code::ThreadFailed, "the runtime's thread did not start"))?
        .map_err(|e| GlueError::new(Code::ThreadFailed, e))?;
    // `start_host` lets only the first call through, so nothing has set it.
    let _ = RUNTIME.set(handle);
    Ok(())
}

// [spec:drt:req:wasm.runtime-thread]
fn handle() -> Result<&'static Handle, GlueError> {
    RUNTIME
        .get()
        .ok_or_else(|| GlueError::new(Code::Internal, "the runtime has not started"))
}

// [spec:drt:req:wasm.runtime-thread]
/// Runs `future` on the runtime's thread, and waits here for what it gives.
pub(crate) async fn run<F, T>(future: F) -> Result<T, GlueError>
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let (tx, rx) = oneshot::channel();
    spawn(async move {
        let _ = tx.send(future.await);
    })?;
    rx.await
        .map_err(|_| GlueError::new(Code::ThreadFailed, "the runtime dropped the call"))
}

// [spec:drt:req:wasm.runtime-thread]
/// Starts `future` on the runtime's thread. Nothing waits for it.
pub(crate) fn spawn<F>(future: F) -> Result<(), GlueError>
where
    F: Future<Output = ()> + Send + 'static,
{
    handle()?.spawn(future);
    Ok(())
}

// [spec:drt:req:wasm.runtime-thread]
/// Drops `value` on the runtime's thread: a pipeline stops the tasks it runs
/// there as it goes.
pub(crate) fn drop_there<T: Send + 'static>(value: T) {
    if let Ok(handle) = handle() {
        handle.spawn(async move { drop(value) });
    }
}
