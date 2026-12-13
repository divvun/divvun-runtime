//! Where the threads `testThreadPanics` starts wait for one another, so that
//! they panic together.

use std::{
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

// [spec:drt:sem:wasm.test-hooks+1]
/// A meeting of a number of threads, none of which leaves until every one
/// has come and the thread starting them has started them all. The starter
/// calls it off when it cannot start one, and a thread gives up once its
/// patience runs out with nothing changing, so no thread waits for one that
/// never comes.
pub(crate) struct Meeting {
    expected: usize,
    patience: Duration,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// Whether every thread was started: `None` while they are being
    /// started.
    started: Option<bool>,
    came: usize,
}

/// How a thread's wait at a [`Meeting`] ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Attendance {
    /// Every thread came.
    All,
    /// The starter could not start every thread.
    CalledOff,
    /// Only `came` threads came before a thread's patience ran out.
    Missing { came: usize },
}

impl Meeting {
    /// A meeting of `expected` threads, each waiting at most `patience` for
    /// the next change before it gives up.
    pub(crate) fn new(expected: usize, patience: Duration) -> Self {
        Self {
            expected,
            patience,
            state: Mutex::default(),
            changed: Condvar::new(),
        }
    }

    // [spec:drt:sem:wasm.test-hooks+1]
    /// Says whether every thread was started, which lets them leave once
    /// all have come, or, when one was not, sends the rest away.
    pub(crate) fn started(&self, all: bool) {
        self.lock().started = Some(all);
        self.changed.notify_all();
    }

    // [spec:drt:sem:wasm.test-hooks+1]
    /// Comes to the meeting and waits for it to end.
    pub(crate) fn attend(&self) -> Attendance {
        let mut state = self.lock();
        state.came += 1;
        self.changed.notify_all();
        loop {
            match state.started {
                Some(false) => return Attendance::CalledOff,
                Some(true) if state.came == self.expected => return Attendance::All,
                _ => {}
            }
            // A deadline would need a clock, which wasm32-unknown-unknown's
            // std lacks: each change, a bounded number, starts the wait anew.
            let (next, waited) = self
                .changed
                .wait_timeout(state, self.patience)
                .unwrap_or_else(PoisonError::into_inner);
            state = next;
            if waited.timed_out() && state.started != Some(false) && state.came < self.expected {
                return Attendance::Missing { came: state.came };
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};

    use super::*;

    /// Each thread's attendance, failing the test rather than waiting on one
    /// that never ends.
    fn attendances(results: &mpsc::Receiver<Attendance>, threads: usize) -> Vec<Attendance> {
        (0..threads)
            .map(|_| {
                results
                    .recv_timeout(Duration::from_secs(10))
                    .expect("a thread still waits at the meeting")
            })
            .collect()
    }

    /// Starts `threads` threads that attend `meeting`, each sending how its
    /// wait ended to the receiver this gives.
    fn attending(meeting: &Arc<Meeting>, threads: usize) -> mpsc::Receiver<Attendance> {
        let (sender, results) = mpsc::channel();
        for _ in 0..threads {
            let meeting = Arc::clone(meeting);
            let sender = sender.clone();
            std::thread::Builder::new()
                .spawn(move || sender.send(meeting.attend()).unwrap())
                .expect("a thread starts");
        }
        results
    }

    // [spec:drt:sem:wasm.test-hooks+1/test]
    #[test]
    fn no_thread_leaves_before_every_one_is_started() -> Result<(), String> {
        /// How each thread's wait ended, or how the first that left before
        /// every thread was started left.
        fn step() -> Result<Vec<Attendance>, Attendance> {
            let meeting = Arc::new(Meeting::new(3, Duration::from_secs(10)));
            let results = attending(&meeting, 3);
            std::thread::sleep(Duration::from_millis(50));
            if let Ok(early) = results.try_recv() {
                return Err(early);
            }
            meeting.started(true);
            Ok(attendances(&results, 3))
        }
        fn assert(ended: Result<Vec<Attendance>, Attendance>) -> Result<(), String> {
            match ended {
                Ok(ended) if ended == [const { Attendance::All }; 3] => Ok(()),
                Ok(ended) => Err(format!("{ended:?}")),
                Err(early) => Err(format!("a thread left early: {early:?}")),
            }
        }
        assert(step())
    }

    // [spec:drt:sem:wasm.test-hooks+1/test]
    #[test]
    fn a_thread_not_started_sends_the_rest_away() -> Result<(), String> {
        fn step() -> Vec<Attendance> {
            let meeting = Arc::new(Meeting::new(3, Duration::from_secs(10)));
            let results = attending(&meeting, 2);
            meeting.started(false);
            attendances(&results, 2)
        }
        fn assert(ended: Vec<Attendance>) -> Result<(), String> {
            if ended == [const { Attendance::CalledOff }; 2] {
                Ok(())
            } else {
                Err(format!("{ended:?}"))
            }
        }
        assert(step())
    }

    // [spec:drt:sem:wasm.test-hooks+1/test]
    #[test]
    fn a_thread_that_never_comes_ends_the_wait() -> Result<(), String> {
        fn step() -> Vec<Attendance> {
            let meeting = Arc::new(Meeting::new(2, Duration::from_millis(50)));
            let results = attending(&meeting, 1);
            meeting.started(true);
            attendances(&results, 1)
        }
        fn assert(ended: Vec<Attendance>) -> Result<(), String> {
            if ended == [Attendance::Missing { came: 1 }] {
                Ok(())
            } else {
                Err(format!("{ended:?}"))
            }
        }
        assert(step())
    }
}
