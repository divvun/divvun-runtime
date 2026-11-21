//! What the module tells the wrapper unasked: a panic's message, another
//! thread's trap, and the runtime's tracing events.
//!
//! Only the host holds the wrapper's sink. `sink.js` belongs to a realm, and
//! every other thread imports a copy of its own that holds none. So the log
//! level lives here, where every thread reads it, and an event or a panic on
//! another thread is left for the host to deliver.

use std::cell::Cell;
use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tracing_core::field::{Field, Visit};
use tracing_core::subscriber::Interest;
use tracing_core::{Event, Level, LevelFilter, Metadata, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use wasm_bindgen::prelude::*;

use crate::error::{Code, GlueError};

#[wasm_bindgen(module = "/src/sink.js")]
extern "C" {
    #[wasm_bindgen(js_name = installSink)]
    fn install_sink(sink: JsValue);
    #[wasm_bindgen(js_name = sinkLog)]
    fn sink_log(level: u8, target: &str, message: &str);
    #[wasm_bindgen(js_name = sinkPanic)]
    fn sink_panic(message: &str);
    #[wasm_bindgen(js_name = sinkTrap)]
    fn sink_trap(message: &str);
}

/// The level in the wrapper's numbering: 0 is off, then 1 error to 5 trace.
static LEVEL: AtomicU8 = AtomicU8::new(0);

/// Events from threads other than the host, on their way to it.
static EVENTS: OnceLock<UnboundedSender<(u8, String, String)>> = OnceLock::new();

/// The last panic on a thread other than the host. That thread traps next,
/// and the host reports the two together.
static PANIC: Mutex<Option<String>> = Mutex::new(None);

thread_local! {
    static HOST: Cell<bool> = const { Cell::new(false) };
}

fn is_host() -> bool {
    HOST.get()
}

// [spec:drt:req:wasm.sink]
/// Starts the module instance on the host: hands it the wrapper's sink,
/// sends every panic message there before the panic aborts into a trap, and
/// sends tracing events at `level` and above there. The wrapper calls it
/// once, from `init()`, on the thread it runs on.
#[wasm_bindgen]
pub fn install(sink: JsValue, level: u8) -> Result<(), GlueError> {
    install_sink(sink);
    HOST.set(true);
    LEVEL.store(level, Ordering::Relaxed);

    let (tx, mut rx) = unbounded_channel();
    EVENTS
        .set(tx)
        .map_err(|_| GlueError::new(Code::Internal, "the module is installed already"))?;
    wasm_bindgen_futures::spawn_local(async move {
        while let Some((level, target, message)) = rx.recv().await {
            sink_log(level, &target, &message);
        }
    });

    std::panic::set_hook(Box::new(|info| {
        let message = info.to_string();
        if is_host() {
            sink_panic(&message);
        } else {
            *PANIC.lock().unwrap_or_else(PoisonError::into_inner) = Some(message);
        }
    }));
    let subscriber = tracing_subscriber::registry().with(SinkLayer);
    tracing::subscriber::set_global_default(subscriber)
        .map_err(|error| GlueError::new(Code::Internal, error.to_string()))
}

// [spec:drt:req:wasm.sink]
/// Tells the wrapper, on the host, that another thread trapped, with the
/// panic behind it when there was one, or else the browser's `message`.
pub(crate) fn trapped(message: String) {
    let panic = PANIC.lock().unwrap_or_else(PoisonError::into_inner).take();
    match panic {
        Some(panic) => sink_trap(&format!("a thread panicked: {panic}")),
        None => sink_trap(&format!("a thread trapped: {message}")),
    }
}

// [spec:drt:req:wasm.sink]
/// Sends tracing events at `level` and above from here on. Tracing caches
/// which callsites are enabled, so the cache is rebuilt against the new level.
#[wasm_bindgen(js_name = setLogLevel)]
pub fn set_log_level(level: u8) {
    LEVEL.store(level, Ordering::Relaxed);
    tracing_core::callsite::rebuild_interest_cache();
}

/// The levels in the wrapper's numbering: level `n` is `LEVELS[n - 1]`, and 0
/// turns logging off.
const LEVELS: [Level; 5] = [
    Level::ERROR,
    Level::WARN,
    Level::INFO,
    Level::DEBUG,
    Level::TRACE,
];

fn level_number(level: Level) -> u8 {
    LEVELS
        .iter()
        .position(|known| *known == level)
        .map_or(5, |index| index as u8 + 1)
}

fn level_filter(number: u8) -> LevelFilter {
    match number.checked_sub(1) {
        None => LevelFilter::OFF,
        Some(index) => LevelFilter::from_level(LEVELS[usize::from(index).min(4)]),
    }
}

// [spec:drt:req:wasm.sink]
/// Sends tracing events to the wrapper's logger. A callsite below the level
/// gets `Interest::never`, so a disabled event costs one cached check. Spans
/// are never enabled, so the registry under it never records one.
struct SinkLayer;

impl SinkLayer {
    fn filter() -> LevelFilter {
        level_filter(LEVEL.load(Ordering::Relaxed))
    }

    fn wants(metadata: &Metadata<'_>) -> bool {
        metadata.is_event() && *metadata.level() <= Self::filter()
    }
}

impl<S: Subscriber> Layer<S> for SinkLayer {
    fn register_callsite(&self, metadata: &'static Metadata<'static>) -> Interest {
        if Self::wants(metadata) {
            Interest::always()
        } else {
            Interest::never()
        }
    }

    fn enabled(&self, metadata: &Metadata<'_>, _context: Context<'_, S>) -> bool {
        Self::wants(metadata)
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(Self::filter())
    }

    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let metadata = event.metadata();
        let level = level_number(*metadata.level());
        if is_host() {
            sink_log(level, metadata.target(), &render(event));
        } else if let Some(events) = EVENTS.get() {
            let _ = events.send((level, metadata.target().to_owned(), render(event)));
        }
    }
}

// [spec:drt:req:wasm.sink]
/// An event's message followed by its other fields as `name=value`.
fn render(event: &Event<'_>) -> String {
    let mut text = Text::default();
    event.record(&mut text);
    if text.message.is_empty() {
        text.fields.trim_start().to_owned()
    } else {
        text.message + &text.fields
    }
}

#[derive(Default)]
struct Text {
    message: String,
    fields: String,
}

impl Visit for Text {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            self.fields
                .push_str(&format!(" {}={value:?}", field.name()));
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            self.message.push_str(&format!("{value:?}"));
        } else {
            self.fields
                .push_str(&format!(" {}={value:?}", field.name()));
        }
    }
}
