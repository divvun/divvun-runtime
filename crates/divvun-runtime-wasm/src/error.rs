//! Errors on their way to JavaScript.

use wasm_bindgen::JsValue;

// [spec:drt:def:wasm.errors]
/// The codes of the errors the module raises itself. The wrapper raises the
/// rest of `DivvunRuntimeErrorCode` in `js/runtime/errors.ts`, which
/// documents them all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// An argument the module cannot use, such as config that is not JSON.
    InvalidArgument,
    /// Bytes that are not a bundle, or a bundle whose pipeline.json does not
    /// describe its pipelines.
    InvalidBundle,
    /// A pipeline whose commands could not be built, such as one naming a
    /// model the bundle does not hold.
    LoadFailed,
    /// A pipeline that failed on its input.
    RunFailed,
    /// A thread the runtime needs could not be started, or stopped.
    ThreadFailed,
    /// A failure inside the module that no input should cause.
    Internal,
}

impl Code {
    pub const ALL: [Code; 6] = [
        Code::InvalidArgument,
        Code::InvalidBundle,
        Code::LoadFailed,
        Code::RunFailed,
        Code::ThreadFailed,
        Code::Internal,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Code::InvalidArgument => "invalid-argument",
            Code::InvalidBundle => "invalid-bundle",
            Code::LoadFailed => "load-failed",
            Code::RunFailed => "run-failed",
            Code::ThreadFailed => "thread-failed",
            Code::Internal => "internal",
        }
    }
}

// [spec:drt:def:wasm.errors]
/// An error for the wrapper: a stable code and the message. Every export that
/// can fail returns it, and it reaches JavaScript as a plain object with
/// `code` and `message`, which the wrapper rethrows as a
/// `DivvunRuntimeError`.
#[derive(Debug)]
pub struct GlueError {
    code: Code,
    message: String,
}

impl GlueError {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        GlueError {
            code,
            message: message.into(),
        }
    }

    // [spec:drt:def:wasm.errors]
    /// An error of the runtime's, with its message and where it points.
    pub fn from_runtime(code: Code, error: &dyn miette::Diagnostic) -> Self {
        let message = match error.help() {
            Some(location) => format!("{error} ({location})"),
            None => error.to_string(),
        };
        GlueError::new(code, message)
    }
}

// [spec:drt:def:wasm.errors]
impl From<GlueError> for JsValue {
    fn from(error: GlueError) -> Self {
        let object = js_sys::Object::new();
        set(&object, "code", &JsValue::from_str(error.code.name()));
        set(&object, "message", &JsValue::from_str(&error.message));
        object.into()
    }
}

pub fn set(object: &js_sys::Object, key: &str, value: &JsValue) {
    js_sys::Reflect::set(object, &JsValue::from_str(key), value)
        .expect("a fresh plain object takes any property");
}

#[cfg(test)]
mod tests {
    use super::*;

    // [spec:drt:def:wasm.errors/test]
    #[test]
    fn the_wrapper_documents_every_code() {
        let errors_ts = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../js/runtime/errors.ts"
        ))
        .expect("js/runtime/errors.ts is in the repository");
        for code in Code::ALL {
            assert!(
                errors_ts.contains(&format!("\"{}\"", code.name())),
                "js/runtime/errors.ts lists {}",
                code.name()
            );
        }
    }

    // [spec:drt:def:wasm.errors/test]
    #[test]
    fn a_runtime_error_keeps_where_it_points() {
        let error = divvun_runtime::modules::Error::msg("model_path missing")
            .at("pipeline.json", "/args/model_path");
        let glue = GlueError::from_runtime(Code::LoadFailed, &error);
        assert_eq!(glue.code, Code::LoadFailed);
        assert_eq!(
            glue.message,
            "model_path missing (at pipeline.json:/args/model_path)"
        );
    }
}
