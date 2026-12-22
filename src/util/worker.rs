//! A request/response worker thread for linguistic resources that are neither
//! `Send` nor re-entrant, and so have to live on one dedicated OS thread.
//!
//! Every response is delivered on a [`tokio::sync::oneshot`] channel that
//! travels *with* its request, so a response can only ever reach the caller
//! that asked for it. The older shape — a shared `mpsc` receiver behind a
//! `Mutex`, sent to before the lock was taken — could hand caller B the output
//! the worker computed for caller A whenever two pipeline tasks shared one
//! command instance.
//!
//! The thread is [`util::thread`](crate::util::thread)'s: a Web Worker on
//! the web. Where no thread can start (wasm built without shared memory) the
//! handler runs in place on the caller's, one request at a time behind a
//! lock, and must be `Send` like everything else a command holds.

#[cfg(threads)]
use tokio::sync::{mpsc, oneshot};

// [spec:drt:req:module.worker.gone]
/// The worker thread is no longer able to answer: either it has finished (the
/// command was dropped) or it died while handling a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerGone;

impl std::fmt::Display for WorkerGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("worker thread is no longer running")
    }
}

impl std::error::Error for WorkerGone {}

// [spec:drt:def:module.worker+1]
// [spec:drt:req:module.worker.serial]
/// A handle to a worker thread that answers one request at a time.
///
/// `Req` values are handed over one at a time (the channel holds a single
/// slot), and each carries the reply channel for its own response.
#[cfg(threads)]
pub struct Worker<Req, Resp> {
    tx: mpsc::Sender<(Req, oneshot::Sender<Resp>)>,
}

// [spec:drt:req:module.worker.in-place]
/// A handler that answers one request at a time, run in place by whoever
/// calls it.
#[cfg(not(threads))]
pub struct Worker<Req, Resp> {
    handler: std::sync::Mutex<Box<InPlace<Req, Resp>>>,
}

/// What a worker without a thread keeps: a handler that takes a request and
/// whether its caller still waits.
#[cfg(not(threads))]
type InPlace<Req, Resp> = dyn FnMut(Req, &dyn Fn() -> bool) -> Resp + Send;

#[cfg(not(threads))]
impl<Req, Resp> Worker<Req, Resp>
where
    Req: Send + 'static,
    Resp: Send + 'static,
{
    // [spec:drt:req:module.worker.in-place]
    /// `init` runs on the calling thread, before this returns.
    pub fn spawn<Init, Handler>(name: &str, init: Init) -> std::io::Result<Self>
    where
        Init: FnOnce() -> Handler + Send + 'static,
        Handler: FnMut(Req) -> Resp + Send + 'static,
    {
        Self::spawn_watching(name, || {
            let mut handler = init();
            move |req, _: &dyn Fn() -> bool| handler(req)
        })
    }

    // [spec:drt:req:module.worker.in-place]
    // [spec:drt:req:module.worker.abandoned]
    /// As [`spawn`](Self::spawn), for a handler that takes whether its caller
    /// still waits, which one that runs in place always does.
    pub fn spawn_watching<Init, Handler>(_name: &str, init: Init) -> std::io::Result<Self>
    where
        Init: FnOnce() -> Handler + Send + 'static,
        Handler: FnMut(Req, &dyn Fn() -> bool) -> Resp + Send + 'static,
    {
        Ok(Self {
            handler: std::sync::Mutex::new(Box::new(init())),
        })
    }

    // [spec:drt:req:module.worker.in-place]
    // [spec:drt:req:module.worker.gone]
    /// Answer `req`. A handler that panicked once answers nothing again.
    pub async fn call(&self, req: Req) -> Result<Resp, WorkerGone> {
        let mut handler = self.handler.lock().map_err(|_| WorkerGone)?;
        Ok(handler(req, &|| true))
    }
}

#[cfg(threads)]
impl<Req, Resp> Worker<Req, Resp>
where
    Req: Send + 'static,
    Resp: Send + 'static,
{
    // [spec:drt:def:module.worker+1]
    // [spec:drt:req:module.worker.reply]
    // [spec:drt:req:module.worker.serial]
    /// Spawn the worker thread, named `name`. `init` runs *on that thread*
    /// and returns the handler; put resource loading in there when the
    /// resource cannot cross a thread boundary, and close over it when it can.
    pub fn spawn<Init, Handler>(name: &str, init: Init) -> std::io::Result<Self>
    where
        Init: FnOnce() -> Handler + Send + 'static,
        Handler: FnMut(Req) -> Resp + 'static,
    {
        Self::spawn_watching(name, || {
            let mut handler = init();
            move |req, _: &dyn Fn() -> bool| handler(req)
        })
    }

    // [spec:drt:def:module.worker+1]
    // [spec:drt:req:module.worker.reply]
    // [spec:drt:req:module.worker.serial]
    // [spec:drt:req:module.worker.abandoned]
    /// As [`spawn`](Self::spawn), for a handler that can stop early: beside
    /// each request it takes whether its caller still waits for the answer.
    pub fn spawn_watching<Init, Handler>(name: &str, init: Init) -> std::io::Result<Self>
    where
        Init: FnOnce() -> Handler + Send + 'static,
        Handler: FnMut(Req, &dyn Fn() -> bool) -> Resp + 'static,
    {
        let (tx, mut rx) = mpsc::channel::<(Req, oneshot::Sender<Resp>)>(1);

        crate::util::thread::spawn(name, move || {
            let mut handler = init();

            // Ends when the last `Worker` handle is dropped and the channel
            // closes — the old explicit `None` shutdown message was never sent
            // by anyone.
            while let Some((req, reply)) = rx.blocking_recv() {
                // A dropped receiver means the caller went away (cancelled
                // future): its request is not started, and a response to it is
                // discarded rather than handed to whoever asks next.
                if reply.is_closed() {
                    continue;
                }
                let answer = handler(req, &|| !reply.is_closed());
                let _ = reply.send(answer);
            }
        })?;

        Ok(Self { tx })
    }

    // [spec:drt:req:module.worker.reply]
    // [spec:drt:req:module.worker.gone]
    /// Hand `req` to the worker and await *this* request's response.
    pub async fn call(&self, req: Req) -> Result<Resp, WorkerGone> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send((req, reply_tx))
            .await
            .map_err(|_| WorkerGone)?;
        reply_rx.await.map_err(|_| WorkerGone)
    }
}

#[cfg(test)]
#[cfg(not(target_family = "wasm"))]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;

    struct Answer<T> {
        asked: T,
        got: Result<T, String>,
    }

    fn own_answers(answers: &[Answer<String>]) -> Result<(), String> {
        for Answer { asked, got } in answers {
            let expected: String = asked.chars().rev().collect();
            if got.as_ref() != Ok(&expected) {
                return Err(format!(
                    "caller for {asked:?} received another caller's response: {got:?}"
                ));
            }
        }
        Ok(())
    }

    // [spec:drt:req:module.worker.reply/test]
    /// The regression test for response attribution: N callers share one
    /// worker, the handler is slow enough that all of them are in flight at
    /// once, and every caller must get the answer to its own question. Under
    /// the old send-then-lock-the-shared-receiver shape the answers crossed.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn each_caller_receives_its_own_response() -> Result<(), String> {
        async fn step() -> Vec<Answer<String>> {
            let worker: Arc<Worker<String, String>> = Arc::new(
                Worker::spawn("test worker", || {
                    |input: String| {
                        // Slow enough that later callers queue up behind this one.
                        std::thread::sleep(Duration::from_millis(20));
                        input.chars().rev().collect::<String>()
                    }
                })
                .expect("worker thread"),
            );

            let inputs: Vec<String> = (0..8).map(|i| format!("request-{i}")).collect();

            let mut tasks = Vec::new();
            for input in inputs.clone() {
                let worker = worker.clone();
                tasks.push(tokio::spawn(async move {
                    let got = worker.call(input.clone()).await;
                    Answer {
                        asked: input,
                        got: got.map_err(|e| e.to_string()),
                    }
                }));
            }

            let mut answers = Vec::new();
            for task in tasks {
                answers.push(task.await.expect("join"));
            }
            answers
        }
        each_of_eight_got_its_own(step().await)
    }

    fn each_of_eight_got_its_own(answers: Vec<Answer<String>>) -> Result<(), String> {
        if answers.len() != 8 {
            return Err(format!("{} of 8 callers answered", answers.len()));
        }
        own_answers(&answers)
    }

    // [spec:drt:req:module.worker.reply/test]
    /// The abandoned-request case, which is how the crossing shows up in a
    /// pipeline: caller A sends, then goes away (its future is dropped — a
    /// cancelled forward, a closed stream) before the worker answers. A's
    /// answer must not be handed to caller B.
    ///
    /// With a shared response channel this is deterministic corruption: A's
    /// output sits in the single output slot and every later caller reads one
    /// response behind.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn abandoned_request_does_not_poison_the_next_caller() -> Result<(), String> {
        async fn step() -> Vec<Answer<String>> {
            let worker: Arc<Worker<String, String>> = Arc::new(
                Worker::spawn("test worker", || {
                    |input: String| {
                        std::thread::sleep(Duration::from_millis(50));
                        input.chars().rev().collect::<String>()
                    }
                })
                .expect("worker thread"),
            );

            // Caller A gives up waiting; the request is already with the worker.
            let abandoned = tokio::time::timeout(
                Duration::from_millis(5),
                worker.call("abandoned".to_string()),
            )
            .await;
            let mut answers = vec![Answer {
                asked: "abandoned".to_string(),
                got: match abandoned {
                    Ok(got) => got.map_err(|e| e.to_string()),
                    Err(..) => Err("timed out".to_string()),
                },
            }];

            // Let the worker finish A's request and try to deliver it.
            tokio::time::sleep(Duration::from_millis(100)).await;

            for caller in ["second", "third"] {
                let got = worker.call(caller.to_string()).await;
                answers.push(Answer {
                    asked: caller.to_string(),
                    got: got.map_err(|e| e.to_string()),
                });
            }
            answers
        }
        the_abandoned_answer_reaches_nobody(step().await)
    }

    fn the_abandoned_answer_reaches_nobody(answers: Vec<Answer<String>>) -> Result<(), String> {
        let [Answer { asked, got }, rest @ ..] = answers.as_slice() else {
            return Err("nobody called".into());
        };
        if got.as_ref().err().map(String::as_str) != Some("timed out") {
            return Err(format!(
                "the call for {asked:?} should have timed out: {got:?}"
            ));
        }
        if rest.len() != 2 {
            return Err(format!("{} of 2 later callers answered", rest.len()));
        }
        own_answers(rest)
    }

    // [spec:drt:req:module.worker.reply/test]
    /// Interleaved-latency variant: the first caller is much slower than the
    /// rest, which is the ordering that made the old code hand caller A's
    /// output to caller B.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn slow_first_caller_does_not_lose_its_response() -> Result<(), String> {
        async fn step() -> Vec<Answer<u32>> {
            let worker: Arc<Worker<u32, u32>> = Arc::new(
                Worker::spawn("test worker", || {
                    |n: u32| {
                        if n == 0 {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        n * 10
                    }
                })
                .expect("worker thread"),
            );

            let mut tasks = Vec::new();
            for n in 0..6u32 {
                let worker = worker.clone();
                tasks.push(tokio::spawn(async move {
                    // Stagger the sends so the slow request is genuinely first.
                    tokio::time::sleep(Duration::from_millis(u64::from(n) * 2)).await;
                    let got = worker.call(n).await;
                    Answer {
                        asked: n,
                        got: got.map_err(|e| e.to_string()),
                    }
                }));
            }

            let mut answers = Vec::new();
            for task in tasks {
                answers.push(task.await.expect("join"));
            }
            answers
        }
        each_got_ten_times_its_own(step().await)
    }

    fn each_got_ten_times_its_own(answers: Vec<Answer<u32>>) -> Result<(), String> {
        if answers.len() != 6 {
            return Err(format!("{} of 6 callers answered", answers.len()));
        }
        for Answer { asked, got } in answers {
            if got != Ok(asked * 10) {
                return Err(format!(
                    "caller {asked} received another caller's response: {got:?}"
                ));
            }
        }
        Ok(())
    }

    // [spec:drt:req:module.worker.gone/test]
    /// A dead worker surfaces as an error instead of the caller hanging (or
    /// the old `.expect()` panicking inside a pipeline task).
    #[tokio::test]
    async fn dead_worker_reports_error() -> Result<(), String> {
        async fn step() -> Vec<Answer<u32>> {
            // The panic message this provokes on stderr is expected test output.
            let worker: Worker<u32, u32> = Worker::spawn("test worker", || {
                |n: u32| {
                    if n == 0 {
                        panic!("worker handler exploded");
                    }
                    n
                }
            })
            .expect("worker thread");

            let mut answers = Vec::new();
            // The second call comes after the thread is gone, so the request
            // channel is closed too.
            for n in [0, 1] {
                let got = worker.call(n).await;
                answers.push(Answer {
                    asked: n,
                    got: got.map_err(|e| e.to_string()),
                });
            }
            answers
        }
        every_call_finds_it_gone(step().await)
    }

    fn every_call_finds_it_gone(answers: Vec<Answer<u32>>) -> Result<(), String> {
        let gone = WorkerGone.to_string();
        if answers.len() != 2 {
            return Err(format!("{} of 2 calls answered", answers.len()));
        }
        for Answer { asked, got } in answers {
            if got.as_ref() != Err(&gone) {
                return Err(format!("call {asked} got {got:?}"));
            }
        }
        Ok(())
    }

    // [spec:drt:req:module.worker.serial/test]
    /// While the handler works on a request, one more waits in the channel,
    /// and a third caller waits for room without holding up its thread.
    #[tokio::test]
    async fn one_request_runs_and_one_waits() -> Result<(), String> {
        async fn step() -> Vec<String> {
            let (started_tx, mut started) = tokio::sync::mpsc::unbounded_channel();
            let (gate, gate_rx) = std::sync::mpsc::channel::<()>();
            let worker: Arc<Worker<u32, u32>> = Arc::new(
                Worker::spawn("test worker", move || {
                    move |n: u32| {
                        started_tx.send(n).unwrap();
                        gate_rx.recv().unwrap();
                        n
                    }
                })
                .expect("worker thread"),
            );
            let call = |n: u32| {
                let worker = Arc::clone(&worker);
                tokio::spawn(async move { worker.call(n).await })
            };
            let soon = Duration::from_secs(5);
            let mut seen = Vec::new();

            let first = call(1);
            let next = tokio::time::timeout(soon, started.recv());
            seen.push(format!(
                "started {:?}",
                next.await.expect("the first starts")
            ));
            let second = call(2);
            let third = call(3);
            // The runtime has one thread: the sleep ends only if no waiting
            // caller blocks it.
            tokio::time::sleep(Duration::from_millis(50)).await;
            seen.push(format!("meanwhile {:?}", started.try_recv().ok()));
            seen.push(format!("room {}", worker.tx.capacity()));
            seen.push(format!("third finished {}", third.is_finished()));

            for (n, call) in [(1, first), (2, second), (3, third)] {
                if n > 1 {
                    let next = tokio::time::timeout(soon, started.recv());
                    seen.push(format!(
                        "started {:?}",
                        next.await.expect("the next starts")
                    ));
                }
                gate.send(()).unwrap();
                let answer = tokio::time::timeout(soon, call).await;
                seen.push(format!(
                    "answered {:?}",
                    answer.expect("an answer").unwrap()
                ));
            }
            seen
        }
        one_at_a_time_and_one_waiting(step().await)
    }

    fn one_at_a_time_and_one_waiting(seen: Vec<String>) -> Result<(), String> {
        let want = [
            "started Some(1)",
            "meanwhile None",
            "room 0",
            "third finished false",
            "answered Ok(1)",
            "started Some(2)",
            "answered Ok(2)",
            "started Some(3)",
            "answered Ok(3)",
        ];
        if seen == want {
            Ok(())
        } else {
            Err(format!("got {seen:#?}\nwant {want:#?}"))
        }
    }

    // [spec:drt:req:module.worker.abandoned/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn requests_nobody_awaits_are_not_started() -> Result<(), String> {
        /// What the handlers of two workers say they start, and whether their
        /// caller waits before and after they are held, of which one does not
        /// ask: the first caller goes while its request is held, and the second
        /// before the handler could start on it.
        async fn step() -> Vec<String> {
            let mut seen = Vec::new();
            for watching in [true, false] {
                let (said, mut says) = mpsc::unbounded_channel();
                let (gate, held) = std::sync::mpsc::channel::<()>();
                let handle = move |n: u32, awaited: &dyn Fn() -> bool| {
                    said.send(format!("{n} {}", awaited())).unwrap();
                    held.recv().unwrap();
                    said.send(format!("{n} {}", awaited())).unwrap();
                    n
                };
                let worker = if watching {
                    Worker::spawn_watching("test worker", || handle)
                } else {
                    Worker::spawn("test worker", || move |n| handle(n, &|| true))
                };
                let worker = Arc::new(worker.expect("worker thread"));
                let call = |n: u32| {
                    let worker = Arc::clone(&worker);
                    tokio::spawn(async move { worker.call(n).await })
                };

                let first = call(1);
                seen.push(says.recv().await.unwrap());
                let second = call(2);
                while worker.tx.capacity() > 0 {
                    tokio::task::yield_now().await;
                }
                for caller in [first, second] {
                    caller.abort();
                    let _ = caller.await;
                }
                let third = call(3);
                gate.send(()).unwrap();
                gate.send(()).unwrap();
                seen.push(format!("answered {:?}", third.await.unwrap()));
                while let Ok(said) = says.try_recv() {
                    seen.push(said);
                }
            }
            seen
        }
        only_the_third_is_answered(step().await)
    }

    fn only_the_third_is_answered(seen: Vec<String>) -> Result<(), String> {
        let watching = ["1 true", "answered Ok(3)", "1 false", "3 true", "3 true"];
        let plain = ["1 true", "answered Ok(3)", "1 true", "3 true", "3 true"];
        let want = [watching, plain].concat();
        if seen == want {
            Ok(())
        } else {
            Err(format!("got {seen:#?}, want {want:#?}"))
        }
    }

    // [spec:drt:def:module.worker+1/test]
    /// `init` runs on the worker thread, so a handler may close over state that
    /// is not `Send`, and that state persists across calls.
    #[tokio::test]
    async fn init_runs_on_the_worker_thread_and_state_persists() -> Result<(), String> {
        async fn step() -> Vec<Result<usize, String>> {
            let worker: Worker<(), usize> = Worker::spawn("test worker", || {
                let not_send = std::rc::Rc::new(std::cell::Cell::new(0usize));
                move |()| {
                    not_send.set(not_send.get() + 1);
                    not_send.get()
                }
            })
            .expect("worker thread");

            let mut counts = Vec::new();
            for () in [(), (), ()] {
                let got = worker.call(()).await;
                counts.push(got.map_err(|e| e.to_string()));
            }
            counts
        }
        the_count_persists(step().await)
    }

    fn the_count_persists(counts: Vec<Result<usize, String>>) -> Result<(), String> {
        if counts == [Ok(1), Ok(2), Ok(3)] {
            Ok(())
        } else {
            Err(format!("counted {counts:?}, not 1, 2, 3"))
        }
    }
}
