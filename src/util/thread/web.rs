//! Threads as Web Workers. Each imports the module's wasm-bindgen glue,
//! instantiates the module over the shared memory, and runs its closure.
//!
//! A Web Worker does not start while the thread that created it is blocked,
//! and every thread of the runtime blocks, so all of them are created by the
//! host: the thread that called [`start_host`], which must never block. Any
//! thread may ask for one; the request waits in a queue the host serves.

use std::cell::Cell;
use std::io;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

type Job = Box<dyn FnOnce() + Send>;

/// A thread to start: its name, and the address of the leaked `Box<Job>` it
/// runs.
struct Request {
    name: String,
    job: usize,
}

static QUEUE: OnceLock<UnboundedSender<Request>> = OnceLock::new();

/// Timers for the host to set: how long, and who to tell when it is up.
static TIMERS: OnceLock<UnboundedSender<(Duration, oneshot::Sender<()>)>> = OnceLock::new();

const WORKER_JS: &str = include_str!("worker.js");

thread_local! {
    static NUMBER: Cell<Option<u32>> = const { Cell::new(None) };
}

// [spec:drt:req:wasm.sink.panics]
/// The number the host gave this thread's Web Worker when it created it,
/// counting from 1 in the order it created them, or None on a thread it did
/// not create, the host itself.
pub fn thread_number() -> Option<u32> {
    NUMBER.get()
}

// [spec:drt:req:wasm.host+1]
// [spec:drt:req:wasm.host.start]
// [spec:drt:req:wasm.host.worker]
// [spec:drt:req:wasm.sleep]
/// Make this thread the host, the one that creates every Web Worker, which
/// import the glue from `glue_url` (wasm-bindgen's `--target web` output).
/// The host must never wait for another thread, and must be a Web Worker
/// itself: it still takes locks other threads hold, and a page's main thread
/// traps waiting even for one of those. `on_trap` runs on the host when
/// another thread traps, with that thread's [`thread_number`] and the
/// browser's message: the module's memory cannot be trusted after that.
pub fn start_host(glue_url: String, on_trap: impl Fn(u32, String) + 'static) -> io::Result<()> {
    let (tx, mut rx) = unbounded_channel::<Request>();
    QUEUE
        .set(tx)
        .map_err(|_| io::Error::new(io::ErrorKind::AlreadyExists, "the host is started"))?;
    let script = script_url().map_err(js_error)?;
    let on_trap: Rc<dyn Fn(u32, String)> = Rc::new(on_trap);
    wasm_bindgen_futures::spawn_local(async move {
        let mut created: u32 = 0;
        while let Some(request) = rx.recv().await {
            created = created.wrapping_add(1);
            if let Err(e) = start_worker(&script, &glue_url, &request, created, &on_trap) {
                // SAFETY: the worker that would have taken `job` never started.
                drop(unsafe { Box::from_raw(request.job as *mut Job) });
                tracing::error!("thread {} failed to start: {e:?}", request.name);
            }
        }
    });

    let (timers, mut set) = unbounded_channel::<(Duration, oneshot::Sender<()>)>();
    let _ = TIMERS.set(timers);
    wasm_bindgen_futures::spawn_local(async move {
        while let Some((duration, up)) = set.recv().await {
            wasm_bindgen_futures::spawn_local(async move {
                gloo_timers::future::sleep(duration).await;
                let _ = up.send(());
            });
        }
    });
    Ok(())
}

// [spec:drt:req:wasm.sleep]
/// Waits `duration` on a timer the host sets. Before the host starts there
/// is none, and it returns at once.
pub(crate) async fn sleep(duration: Duration) {
    let (up, wait) = oneshot::channel();
    if TIMERS
        .get()
        .is_some_and(|timers| timers.send((duration, up)).is_ok())
    {
        let _ = wait.await;
    }
}

// [spec:drt:req:wasm.host.worker]
/// Run the closure at `job` on this thread, the worker the host numbered
/// `number`. Only `worker.js` calls this, once, with what [`spawn`] queued.
#[wasm_bindgen(js_name = "__divvun_runtime_thread_start")]
pub fn thread_start(job: usize, number: u32) {
    NUMBER.set(Some(number));
    // SAFETY: `job` is the `Box<Job>` that `spawn` leaked for this worker,
    // and the worker hands it here exactly once.
    let job = unsafe { Box::from_raw(job as *mut Job) };
    job();
}

// [spec:drt:req:wasm.host+1]
// [spec:drt:req:wasm.host.start]
// [spec:drt:req:wasm.host.worker]
/// Have the host start a Web Worker named `name` running `f`. Nothing waits
/// for it to start or end.
pub(super) fn spawn<F>(name: &str, f: F) -> io::Result<()>
where
    F: FnOnce() + Send + 'static,
{
    let queue = QUEUE.get().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "no thread can start before util::thread::start_host is called",
        )
    })?;
    let job = Box::into_raw(Box::new(Box::new(f) as Job)) as usize;
    queue
        .send(Request {
            name: name.to_owned(),
            job,
        })
        .map_err(|request| {
            // SAFETY: the request carrying `job` was never queued.
            drop(unsafe { Box::from_raw(request.0.job as *mut Job) });
            io::Error::other("the host has stopped")
        })
}

// [spec:drt:req:wasm.host.worker]
// [spec:drt:req:wasm.sink+1]
fn start_worker(
    script: &str,
    glue_url: &str,
    request: &Request,
    number: u32,
    on_trap: &Rc<dyn Fn(u32, String)>,
) -> Result<(), JsValue> {
    let options = web_sys::WorkerOptions::new();
    options.set_type(web_sys::WorkerType::Module);
    options.set_name(&request.name);
    let worker = web_sys::Worker::new_with_options(script, &options)?;

    // `worker.js` posts once at most: that the closure trapped, or that the
    // worker could not join the module, so the closure is still here, never
    // run.
    let job = request.job;
    let name = request.name.clone();
    let trapped = Rc::clone(on_trap);
    let on_message = Closure::once_into_js(move |event: web_sys::MessageEvent| {
        let data = event.data();
        let field = |key: &str| {
            js_sys::Reflect::get(&data, &JsValue::from_str(key))
                .ok()
                .and_then(|value| value.as_string())
        };
        if let Some(message) = field("trapped") {
            trapped(number, message);
        } else {
            // SAFETY: the worker never took `job`; nothing else holds it.
            drop(unsafe { Box::from_raw(job as *mut Job) });
            let reason = field("failed").unwrap_or_else(|| format!("{data:?}"));
            tracing::error!("thread {name} failed to start: {reason}");
        }
    });
    worker.set_onmessage(Some(on_message.unchecked_ref()));

    // An error `worker.js` did not catch. It is reported, so it is handled:
    // Deno would otherwise pass it on to the host's own parent, and end the
    // host with it.
    let on_trap = Rc::clone(on_trap);
    let on_error =
        Closure::<dyn FnMut(web_sys::ErrorEvent)>::new(move |event: web_sys::ErrorEvent| {
            event.prevent_default();
            on_trap(number, event.message());
        })
        .into_js_value();
    worker.set_onerror(Some(on_error.unchecked_ref()));

    let message = js_sys::Array::of5(
        &JsValue::from_str(glue_url),
        &wasm_bindgen::module(),
        &wasm_bindgen::memory(),
        &JsValue::from(job),
        &JsValue::from(number),
    );
    if let Err(e) = worker.post_message(&message) {
        worker.terminate();
        return Err(e);
    }
    Ok(())
}

/// A blob URL for `worker.js`, made on the host, where every worker is
/// created.
fn script_url() -> Result<String, JsValue> {
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("text/javascript");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(
        &js_sys::Array::of1(&JsValue::from_str(WORKER_JS)),
        &options,
    )?;
    web_sys::Url::create_object_url_with_blob(&blob)
}

fn js_error(e: JsValue) -> io::Error {
    io::Error::other(format!("{e:?}"))
}
