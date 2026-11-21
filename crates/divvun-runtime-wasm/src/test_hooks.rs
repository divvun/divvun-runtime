//! Exports for the JavaScript test suite: panics and log events on the host
//! and on another thread. Only the `test-hooks` feature compiles them, and
//! only `js/build.mjs --test` turns it on, writing outside the package
//! directory, so the published package never carries them.

use std::sync::{Arc, Barrier};

use wasm_bindgen::prelude::*;

use crate::error::{Code, GlueError};

// [spec:drt:sem:wasm.test-hooks+1]
const TARGET: &str = "divvun_runtime_wasm::test_hooks";

// [spec:drt:sem:wasm.test-hooks+1]
#[wasm_bindgen(js_name = testPanic)]
pub fn test_panic(message: &str) {
    panic!("{message}")
}

// [spec:drt:sem:wasm.test-hooks+1]
/// Panics on a thread of its own for each of `messages`, with that message,
/// all at once: each thread waits until every one of them is running. The
/// host learns of their traps afterwards.
#[wasm_bindgen(js_name = testThreadPanics)]
pub fn test_thread_panics(messages: Vec<String>) -> Result<(), GlueError> {
    let running = Arc::new(Barrier::new(messages.len()));
    for message in messages {
        let running = Arc::clone(&running);
        divvun_runtime::util::thread::spawn("test panic", move || {
            running.wait();
            panic!("{message}")
        })
        .map_err(|e| GlueError::new(Code::ThreadFailed, e.to_string()))?;
    }
    Ok(())
}

// [spec:drt:sem:wasm.test-hooks+1]
/// Logs `message` at `level`, in the wrapper's numbering (1 is error, 5 is
/// trace), on another thread.
#[wasm_bindgen(js_name = testThreadLog)]
pub fn test_thread_log(level: u8, message: String) -> Result<(), GlueError> {
    divvun_runtime::util::thread::spawn("test log", move || log(level, &message))
        .map_err(|e| GlueError::new(Code::ThreadFailed, e.to_string()))
}

// [spec:drt:sem:wasm.test-hooks+1]
/// Logs `message` at `level` on the host.
#[wasm_bindgen(js_name = testLog)]
pub fn test_log(level: u8, message: &str) {
    log(level, message);
}

// [spec:drt:sem:wasm.test-hooks+1]
fn log(level: u8, message: &str) {
    match level {
        0..=1 => tracing::error!(target: TARGET, "{message}"),
        2 => tracing::warn!(target: TARGET, "{message}"),
        3 => tracing::info!(target: TARGET, "{message}"),
        4 => tracing::debug!(target: TARGET, "{message}"),
        5.. => tracing::trace!(target: TARGET, "{message}"),
    }
}
