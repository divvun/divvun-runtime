//! The panics of threads other than the host, until their traps reach it.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

// [spec:drt:req:wasm.sink.panics]
/// Each panic under the number of its thread, which traps after it, so that
/// two threads that panic close together each find their own panic when the
/// host reports their traps.
pub(crate) struct Panics(Mutex<BTreeMap<u32, String>>);

impl Panics {
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(BTreeMap::new()))
    }

    // [spec:drt:req:wasm.sink.panics]
    /// Holds `panic`, the message of a panic on the thread numbered `thread`.
    pub(crate) fn hold(&self, thread: u32, panic: String) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(thread, panic);
    }

    // [spec:drt:req:wasm.sink.panics]
    /// What to report for the trap of the thread numbered `thread`: the panic
    /// held for it, which it takes, or else `message`, the browser's.
    pub(crate) fn report(&self, thread: u32, message: &str) -> String {
        let panic = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&thread);
        match panic {
            Some(panic) => format!("thread {thread} panicked: {panic}"),
            None => format!("thread {thread} trapped: {message}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [spec:drt:req:wasm.sink.panics/test]
    #[test]
    fn each_trap_is_reported_with_its_own_panic() {
        let panics = Panics::new();
        panics.hold(2, "the first".to_owned());
        panics.hold(3, "the second".to_owned());
        assert_eq!(
            panics.report(3, "unreachable"),
            "thread 3 panicked: the second"
        );
        assert_eq!(
            panics.report(2, "unreachable"),
            "thread 2 panicked: the first"
        );
        assert_eq!(
            panics.report(2, "unreachable"),
            "thread 2 trapped: unreachable"
        );
    }
}
