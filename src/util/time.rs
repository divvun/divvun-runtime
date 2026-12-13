//! Waiting a while, on every target.

use std::time::Duration;

// [spec:drt:req:wasm.sleep]
/// Waits `duration`, on tokio's timer.
#[cfg(not(all(target_family = "wasm", target_os = "unknown")))]
pub async fn sleep(duration: Duration) {
    tokio::time::sleep(duration).await
}

// [spec:drt:req:wasm.sleep]
/// Waits `duration` on a timer of the host's. A thread that waits here is
/// blocked in tokio, so its own event loop would never run a timer it set;
/// the host's runs all the time.
#[cfg(web_threads)]
pub async fn sleep(duration: Duration) {
    crate::util::thread::sleep_on_host(duration).await
}

// [spec:drt:req:wasm.sleep]
/// Returns at once. Built without threads, the runtime blocks the module's
/// only thread while it waits, and nothing is left to keep time.
#[cfg(all(target_family = "wasm", target_os = "unknown", not(threads)))]
pub async fn sleep(_duration: Duration) {}
