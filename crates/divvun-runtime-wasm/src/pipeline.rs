//! A loaded pipeline, and the values it gives for an input.

use std::sync::Arc;

use divvun_runtime::ast::PipelineHandle;
use divvun_runtime::bundle::Bundle;
use divvun_runtime::modules::PipelineValue;
use futures_util::StreamExt;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use wasm_bindgen::prelude::*;

use crate::error::{Code, GlueError, set};
use crate::runtime;

struct Loaded {
    /// Its inputs may overlap: each stream it gives has its own input's
    /// values.
    handle: PipelineHandle,
    /// Kept for its commands; dropped after the handle, whose tasks run them.
    _bundle: Bundle,
}

/// A pipeline loaded from a bundle, with the state its commands keep from one
/// input to the next.
#[wasm_bindgen]
pub struct Pipeline {
    loaded: Option<Arc<Loaded>>,
}

impl Pipeline {
    pub(crate) fn new(bundle: Bundle, handle: PipelineHandle) -> Pipeline {
        Pipeline {
            loaded: Some(Arc::new(Loaded {
                handle,
                _bundle: bundle,
            })),
        }
    }

    // [spec:drt:sem:wasm.output]
    fn forward(&self, input: PipelineValue) -> Result<Output, GlueError> {
        let loaded = Arc::clone(
            self.loaded
                .as_ref()
                .ok_or_else(|| GlueError::new(Code::Internal, "the pipeline is gone"))?,
        );
        let (tx, rx) = unbounded_channel();
        runtime::spawn(async move {
            let mut stream = loaded.handle.forward(input).await;
            loop {
                tokio::select! {
                    // A dropped `Output` gives the input up: dropping the
                    // stream cancels it.
                    _ = tx.closed() => break,
                    value = stream.next() => {
                        let Some(value) = value else { break };
                        let value = value
                            .map_err(|e| GlueError::from_runtime(Code::RunFailed, &e))
                            .and_then(Value::try_from);
                        let failed = value.is_err();
                        let _ = tx.send(value);
                        if failed {
                            break;
                        }
                    }
                }
            }
        })?;
        Ok(Output {
            rx: Arc::new(tokio::sync::Mutex::new(rx)),
        })
    }
}

// [spec:drt:req:wasm.runtime-thread]
impl Drop for Pipeline {
    fn drop(&mut self) {
        if let Some(loaded) = self.loaded.take() {
            runtime::drop_there(loaded);
        }
    }
}

#[wasm_bindgen]
impl Pipeline {
    /// Runs the pipeline on a string.
    #[wasm_bindgen(js_name = forwardString)]
    pub fn forward_string(&self, input: String) -> Result<Output, GlueError> {
        self.forward(PipelineValue::String(input))
    }

    #[wasm_bindgen(js_name = forwardBytes)]
    pub fn forward_bytes(&self, input: Vec<u8>) -> Result<Output, GlueError> {
        self.forward(PipelineValue::Bytes(input))
    }

    /// Runs the pipeline on JSON, given as its text.
    #[wasm_bindgen(js_name = forwardJson)]
    pub fn forward_json(&self, input: String) -> Result<Output, GlueError> {
        let input = serde_json::from_str(&input).map_err(|e| {
            GlueError::new(Code::InvalidArgument, format!("the input is not JSON: {e}"))
        })?;
        self.forward(PipelineValue::Json(input))
    }
}

/// One output value, as it crosses to JavaScript.
enum Value {
    String(String),
    Bytes(Vec<u8>),
    /// JSON text, which the wrapper parses.
    Json(String),
}

// [spec:drt:sem:wasm.output]
impl TryFrom<PipelineValue> for Value {
    type Error = GlueError;

    fn try_from(value: PipelineValue) -> Result<Value, GlueError> {
        match value {
            PipelineValue::String(s) => Ok(Value::String(s)),
            PipelineValue::Bytes(b) => Ok(Value::Bytes(b)),
            PipelineValue::Json(j) => Ok(Value::Json(j.to_string())),
            PipelineValue::Audio(_) => Err(GlueError::new(
                Code::RunFailed,
                "the pipeline gave audio, which this module has no speech to make",
            )),
        }
    }
}

impl From<Value> for JsValue {
    fn from(value: Value) -> JsValue {
        let object = js_sys::Object::new();
        let (kind, payload): (&str, JsValue) = match value {
            Value::String(s) => ("string", JsValue::from_str(&s)),
            Value::Bytes(b) => ("bytes", js_sys::Uint8Array::from(b.as_slice()).into()),
            Value::Json(j) => ("json", JsValue::from_str(&j)),
        };
        set(&object, "type", &JsValue::from_str(kind));
        set(&object, "value", &payload);
        object.into()
    }
}

// [spec:drt:sem:wasm.output]
/// The values the pipeline gives for one input, in the order it gives them.
/// Dropping it before they run out cancels the input.
#[wasm_bindgen]
pub struct Output {
    rx: Arc<tokio::sync::Mutex<UnboundedReceiver<Result<Value, GlueError>>>>,
}

#[wasm_bindgen]
impl Output {
    // [spec:drt:sem:wasm.output]
    /// Resolves to the next value, as `{ type, value }`, or to `undefined`
    /// once there are no more. Rejects with the pipeline's error, after which
    /// there are no more.
    pub fn next(&self) -> js_sys::Promise {
        let rx = Arc::clone(&self.rx);
        wasm_bindgen_futures::future_to_promise(async move {
            match rx.lock().await.recv().await {
                None => Ok(JsValue::UNDEFINED),
                Some(Ok(value)) => Ok(value.into()),
                Some(Err(error)) => Err(error.into()),
            }
        })
    }
}
