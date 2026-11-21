//! The C ABI, declared in `bindings/c/divvun_runtime.h`, that the Swift and
//! Java bindings call. `crates/divvun-runtime-ffi` builds it as a shared
//! library.
//!
//! Strings go in and bytes come out as a `{ data, len }` slice of UTF-8,
//! never NUL-terminated. Bytes the library returns belong to the caller,
//! who frees them with [`DRT_Vec_drop`]. A function that can fail takes an
//! error callback as its last argument. On failure it calls the callback
//! once, on the calling thread and before it returns, with the message,
//! which is valid only during the call. It then returns null, an empty
//! slice with null data, or false.
//!
//! Every call blocks on one Tokio runtime that all calling threads share, so
//! a pipeline goes on running when the thread that created it exits.

#![allow(non_snake_case)]
// `#[marshal]` writes each function it wraps anew, without its attributes,
// so rustdoc never sees the doc comments on those below.
#![allow(missing_docs)]

use std::fmt;
use std::sync::{Arc, LazyLock};

use cffi::{FromForeign, ToForeign, marshal};
use futures_util::StreamExt;
use miette::MietteDiagnostic as Message;

use crate::{ast::PipelineHandle, bundle::Bundle, modules::PipelineValue};

// [spec:drt:req:ffi.memory]
type U8VecMarshaler = cffi::VecMarshaler<u8>;
// [spec:drt:def:ffi.abi.handles]
type BundleArcMarshaler = cffi::ArcMarshaler<Bundle>;
type BundleArcRefMarshaler = cffi::ArcRefMarshaler<Bundle>;
type PipelineHandleBoxMarshaler = cffi::BoxMarshaler<PipelineHandle>;
type PipelineHandleBoxRefMarshaler = cffi::BoxRefMarshaler<PipelineHandle>;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// [spec:drt:req:ffi.errors]
/// `cffi::BoolMarshaler` has no fallible form. This one reports an error
/// through the callback and returns false.
struct BoolResultMarshaler;

impl cffi::ReturnType for BoolResultMarshaler {
    type Foreign = u8;
    type ForeignTraitObject = ();

    fn foreign_default() -> u8 {
        0
    }
}

impl ToForeign<Result<bool>, u8> for BoolResultMarshaler {
    type Error = Box<dyn std::error::Error>;

    fn to_foreign(local: Result<bool>) -> std::result::Result<u8, Self::Error> {
        local.map(u8::from)
    }
}

// [spec:drt:req:ffi.errors]
/// An error as the error callback receives it. `#[marshal]` writes an error
/// with `{:?}`, so this one's `Debug` is its message.
struct Failure(String);

impl fmt::Debug for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Failure {}

// [spec:drt:req:ffi.errors]
/// The message of `error`, followed by its help when it has some: for the
/// runtime's errors, the file and the place in it the error is about.
fn failure(error: impl miette::Diagnostic) -> Box<dyn std::error::Error> {
    let mut message = error.to_string();
    if let Some(help) = error.help() {
        message.push_str(" (");
        message.push_str(&help.to_string());
        message.push(')');
    }
    Box::new(Failure(message))
}

// [spec:drt:req:ffi.threads]
/// The Tokio runtime every C-ABI call blocks on, whichever thread makes it.
/// A pipeline's stages are tasks on it, so they live on after the thread that
/// created the pipeline exits.
static RT: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed building the Runtime")
});

// [spec:drt:def:ffi.abi]
/// Force every C-ABI export into the final binary. Nothing in the CLI calls
/// these, so without a live reference the linker never extracts their object
/// file from the rlib and the `-exported_symbol` flags in cli/build.rs come
/// up undefined. The CLI calls this once at startup; it costs nothing.
pub fn link_keep() {
    std::hint::black_box(DRT_Bundle_fromBundle as *const () as usize);
    std::hint::black_box(DRT_Bundle_drop as *const () as usize);
    std::hint::black_box(DRT_Bundle_fromPath as *const () as usize);
    std::hint::black_box(DRT_Bundle_create as *const () as usize);
    std::hint::black_box(DRT_PipelineHandle_drop as *const () as usize);
    std::hint::black_box(DRT_Vec_drop as *const () as usize);
    std::hint::black_box(DRT_PipelineHandle_forward as *const () as usize);
    std::hint::black_box(DRT_PipelineHandle_cancel as *const () as usize);
    std::hint::black_box(DRT_Bundle_runPipeline as *const () as usize);
    std::hint::black_box(DRT_Bundle_metadataAttr as *const () as usize);
    std::hint::black_box(DRT_Bundle_metadataKeys as *const () as usize);
    std::hint::black_box(DRT_Bundle_errorPreferences as *const () as usize);
    std::hint::black_box(DRT_Bundle_messageLocales as *const () as usize);
    std::hint::black_box(DRT_Bundle_isCorrect as *const () as usize);
}

// [spec:drt:sem:ffi.bundle]
/// Loads the default pipeline of the bundle archive (`.drb`) at
/// `bundle_path`. Free the bundle with [`DRT_Bundle_drop`].
#[marshal(return_marshaler = BundleArcMarshaler)]
pub fn DRT_Bundle_fromBundle(
    #[marshal(cffi::StrMarshaler)] bundle_path: &str,
) -> Result<Arc<Bundle>> {
    let bundle_path = bundle_path.to_string();
    RT.block_on(async move {
        Bundle::from_bundle(&bundle_path)
            .await
            .map(Arc::new)
            .map_err(failure)
    })
}

// [spec:drt:sem:ffi.bundle]
/// Loads the default pipeline of an unpacked bundle: a directory holding
/// `pipeline.json` and an `assets` directory of the files it names, or a
/// file in that directory.
/// Free the bundle with [`DRT_Bundle_drop`].
#[marshal(return_marshaler = BundleArcMarshaler)]
pub fn DRT_Bundle_fromPath(#[marshal(cffi::StrMarshaler)] path: &str) -> Result<Arc<Bundle>> {
    let path = path.to_string();
    RT.block_on(async move {
        Bundle::from_path(&path)
            .await
            .map(Arc::new)
            .map_err(failure)
    })
}

// [spec:drt:req:ffi.memory]
// [spec:drt:req:ffi.memory.drop]
// [spec:drt:req:ffi.abi.nullable]
/// Frees a bundle that [`DRT_Bundle_fromBundle`] or [`DRT_Bundle_fromPath`]
/// returned. Pipelines created from it live on. Null does nothing.
///
/// This and the other functions that free or cancel take exactly the
/// arguments the header declares: `#[marshal]` would add an error callback
/// that C callers never pass.
///
/// # Safety
///
/// `bundle` is null, or a bundle this library returned that nothing has
/// freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn DRT_Bundle_drop(bundle: *const Bundle) {
    if !bundle.is_null() {
        drop(unsafe { Arc::from_raw(bundle) });
    }
}

// [spec:drt:sem:ffi.pipeline]
// [spec:drt:req:ffi.abi.strings]
/// Starts the bundle's pipeline. `config`, a JSON object, configures its
/// commands by name; null data means `{}`. Free the pipeline with
/// [`DRT_PipelineHandle_drop`].
#[marshal(return_marshaler = PipelineHandleBoxMarshaler)]
pub fn DRT_Bundle_create(
    #[marshal(BundleArcRefMarshaler)] bundle: Arc<Bundle>,
    #[marshal(cffi::StrMarshaler)] config: Option<&str>,
) -> Result<Box<PipelineHandle>> {
    let config = serde_json::from_str::<serde_json::Value>(config.unwrap_or("{}"))
        .map_err(|e| failure(Message::new(format!("the configuration is not JSON: {e}"))))?;

    RT.block_on(async move { bundle.create(config).await })
        .map(Box::new)
        .map_err(failure)
}

// [spec:drt:req:ffi.memory]
// [spec:drt:req:ffi.memory.drop]
// [spec:drt:req:ffi.abi.nullable]
/// Frees a pipeline that [`DRT_Bundle_create`] returned, and stops its
/// stages. Null does nothing.
///
/// # Safety
///
/// `handle` is null, or a pipeline this library returned that nothing has
/// freed and no other thread is using.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn DRT_PipelineHandle_drop(handle: *mut PipelineHandle) {
    if !handle.is_null() {
        drop(unsafe { Box::from_raw(handle) });
    }
}

// [spec:drt:req:ffi.pipeline.cancel]
// [spec:drt:req:ffi.memory.drop]
// [spec:drt:req:ffi.abi.nullable]
/// Cancels every input of the pipeline still in flight, so that a
/// [`DRT_PipelineHandle_forward`] waiting on another thread fails. The
/// pipeline stays usable. Null does nothing.
///
/// # Safety
///
/// `handle` is null, or a pipeline this library returned that nothing has
/// freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn DRT_PipelineHandle_cancel(handle: *const PipelineHandle) {
    if let Some(pipe) = unsafe { handle.as_ref() } {
        RT.block_on(pipe.cancel());
    }
}

// [spec:drt:req:ffi.memory]
// [spec:drt:req:ffi.memory.drop]
/// Frees bytes this library returned. A slice whose data is null does
/// nothing.
///
/// # Safety
///
/// `vec` is a slice this library returned, unchanged, that nothing has
/// freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn DRT_Vec_drop(vec: cffi::Slice<u8>) {
    if !vec.data.is_null() {
        drop(unsafe { Vec::from_raw_parts(vec.data, vec.len, vec.len) });
    }
}

// [spec:drt:req:ffi.pipeline.first-value]
/// The first value `pipe` gives for `input`, as bytes: a string as UTF-8,
/// JSON as its text, and audio as a WAV file. The rest of the input's
/// values are dropped.
async fn first_output(pipe: &PipelineHandle, input: String) -> Result<Vec<u8>> {
    let mut stream = pipe.forward(PipelineValue::String(input)).await;
    match stream.next().await {
        Some(Ok(PipelineValue::Bytes(bytes))) => Ok(bytes),
        Some(Ok(PipelineValue::String(s))) => Ok(s.into_bytes()),
        Some(Ok(PipelineValue::Json(value))) => {
            serde_json::to_vec(&value).map_err(|e| failure(Message::new(e.to_string())))
        }
        Some(Ok(PipelineValue::Audio(audio))) => audio
            .to_wav_bytes()
            .map_err(|e| failure(Message::new(e.to_string()))),
        Some(Err(e)) => Err(failure(e)),
        None => Err(failure(Message::new("the pipeline gave no output"))),
    }
}

// [spec:drt:sem:ffi.pipeline]
/// Runs `input` through the pipeline and returns its first output, as
/// bytes: a string as UTF-8, JSON as its text, and audio as a WAV file.
/// Free them with [`DRT_Vec_drop`]. Several threads may forward through
/// one pipeline at once.
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_PipelineHandle_forward(
    #[marshal(PipelineHandleBoxRefMarshaler)] pipe: &PipelineHandle,
    #[marshal(cffi::StrMarshaler)] input: &str,
) -> Result<Vec<u8>> {
    let input = input.to_string();
    RT.block_on(first_output(pipe, input))
}

// [spec:drt:sem:ffi.pipeline]
// [spec:drt:req:ffi.abi.strings]
/// Starts the bundle's pipeline with `config` (as [`DRT_Bundle_create`]
/// takes it), runs `input` through it as [`DRT_PipelineHandle_forward`]
/// does, and stops it.
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_Bundle_runPipeline(
    #[marshal(BundleArcRefMarshaler)] bundle: Arc<Bundle>,
    #[marshal(cffi::StrMarshaler)] input: &str,
    #[marshal(cffi::StrMarshaler)] config: Option<&str>,
) -> Result<Vec<u8>> {
    let input = input.to_string();
    let config = serde_json::from_str::<serde_json::Value>(config.unwrap_or("{}"))
        .map_err(|e| failure(Message::new(format!("the configuration is not JSON: {e}"))))?;

    RT.block_on(async move {
        let pipe = bundle.create(config).await.map_err(failure)?;
        first_output(&pipe, input).await
    })
}

// [spec:drt:req:ffi.bundle.metadata]
/// The value of the metadata attribute `key` of the bundle archive at
/// `bundle_path`, empty if it has none. It reads only the archive's
/// trailer, so callers can scan every installed bundle without loading
/// their pipelines.
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_Bundle_metadataAttr(
    #[marshal(cffi::StrMarshaler)] bundle_path: &str,
    #[marshal(cffi::StrMarshaler)] key: &str,
) -> Result<Vec<u8>> {
    let bundle_path = bundle_path.to_string();
    let key = key.to_string();
    RT.block_on(async move {
        let box_file = box_format::BoxFileReader::open(&bundle_path)
            .await
            .map_err(|e| failure(Message::new(e.to_string())))?;
        Ok(box_file
            .metadata()
            .file_attr(&key)
            .map(<[u8]>::to_vec)
            .unwrap_or_default())
    })
}

// [spec:drt:req:ffi.bundle.metadata]
/// A JSON array of the metadata attribute keys of the bundle archive at
/// `bundle_path`, read as [`DRT_Bundle_metadataAttr`] reads them.
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_Bundle_metadataKeys(
    #[marshal(cffi::StrMarshaler)] bundle_path: &str,
) -> Result<Vec<u8>> {
    let bundle_path = bundle_path.to_string();
    RT.block_on(async move {
        let box_file = box_format::BoxFileReader::open(&bundle_path)
            .await
            .map_err(|e| failure(Message::new(e.to_string())))?;
        serde_json::to_vec(&box_file.metadata().attr_keys())
            .map_err(|e| failure(Message::new(e.to_string())))
    })
}

// [spec:drt:req:ffi.bundle.commands]
/// A JSON object from the id of each error the bundle's grammar checker
/// reports to its title, in the first of `locales_json` (a JSON array of
/// BCP 47 tags) that has one. Fails if the bundle has no `suggest`
/// command.
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_Bundle_errorPreferences(
    #[marshal(BundleArcRefMarshaler)] bundle: Arc<Bundle>,
    #[marshal(cffi::StrMarshaler)] locales_json: &str,
) -> Result<Vec<u8>> {
    let locales: Vec<String> = serde_json::from_str(locales_json).map_err(|e| {
        failure(Message::new(format!(
            "the locales are not a JSON array of strings: {e}"
        )))
    })?;
    let locale_refs: Vec<&str> = locales.iter().map(|s| s.as_str()).collect();
    let Some((_, suggest)) = bundle.command::<crate::modules::divvun::Suggest>(None) else {
        return Err(failure(Message::new("the bundle has no suggest command")));
    };
    serde_json::to_vec(&suggest.error_preferences(&locale_refs))
        .map_err(|e| failure(Message::new(e.to_string())))
}

// [spec:drt:req:ffi.bundle.commands]
/// A JSON array of the locales the bundle's grammar checker has messages
/// for, sorted. Fails if the bundle has no `suggest` command.
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_Bundle_messageLocales(
    #[marshal(BundleArcRefMarshaler)] bundle: Arc<Bundle>,
) -> Result<Vec<u8>> {
    let Some((_, suggest)) = bundle.command::<crate::modules::divvun::Suggest>(None) else {
        return Err(failure(Message::new("the bundle has no suggest command")));
    };
    serde_json::to_vec(&suggest.message_locales()).map_err(|e| failure(Message::new(e.to_string())))
}

// [spec:drt:req:ffi.bundle.commands]
// [spec:drt:req:divvun.cgspell.is-correct-input]
/// Whether the bundle's speller accepts `word` as a single entry, asked of the
/// cgspell acceptor directly rather than by running the pipeline. A string
/// with a space in it is accepted only as a multi-word entry, and one with no
/// letter in it, such as a number or punctuation, is accepted. Fails if
/// `word` is empty, or if the bundle has no `cgspell` command.
#[marshal(return_marshaler = BoolResultMarshaler)]
pub fn DRT_Bundle_isCorrect(
    #[marshal(BundleArcRefMarshaler)] bundle: Arc<Bundle>,
    #[marshal(cffi::StrMarshaler)] word: &str,
) -> Result<bool> {
    let Some((_, cgspell)) = bundle.command::<crate::modules::divvun::Cgspell>(None) else {
        return Err(failure(Message::new("the bundle has no cgspell command")));
    };
    cgspell.is_correct(word).map_err(failure)
}

#[cfg(test)]
mod tests {
    use super::*;

    // [spec:drt:req:ffi.memory.drop/test]
    #[test]
    fn freeing_or_cancelling_null_does_nothing() {
        unsafe {
            DRT_Bundle_drop(std::ptr::null());
            DRT_PipelineHandle_drop(std::ptr::null_mut());
            DRT_PipelineHandle_cancel(std::ptr::null());
            DRT_Vec_drop(cffi::Slice {
                data: std::ptr::null_mut(),
                len: 0,
            });
        }
    }

    // [spec:drt:req:ffi.errors/test]
    #[test]
    fn a_failure_carries_its_message_and_help() {
        let error = failure(Message::new("it broke").with_help("at pipeline.json"));
        assert_eq!(format!("{error:?}"), "it broke (at pipeline.json)");
        assert_eq!(error.to_string(), "it broke (at pipeline.json)");
        let plain = failure(Message::new("it broke"));
        assert_eq!(format!("{plain:?}"), "it broke");
    }

    fn slice(s: &str) -> cffi::Slice<u8> {
        cffi::Slice {
            data: s.as_ptr().cast_mut(),
            len: s.len(),
        }
    }

    thread_local! {
        static ERROR: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    }

    /// Keeps the message for [`take_error`] on the calling thread.
    extern "C" fn keep_error(data: *const u8, len: usize) {
        let message = unsafe { std::slice::from_raw_parts(data, len) };
        ERROR.set(Some(String::from_utf8_lossy(message).into_owned()));
    }

    fn take_error() -> Option<String> {
        ERROR.take()
    }

    // [spec:drt:req:ffi.threads/test]
    #[test]
    fn a_pipeline_outlives_the_thread_that_created_it() {
        let dir = tempfile::tempdir().unwrap();
        let pipeline = serde_json::json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "rev" },
            "commands": {
                "rev": {
                    "module": "example",
                    "command": "reverse",
                    "args": {},
                    "input": { "ref": "#/entry" },
                    "returns": "string"
                }
            }
        });
        std::fs::write(dir.path().join("pipeline.json"), pipeline.to_string()).unwrap();
        let path = dir.path().to_str().unwrap().to_string();

        let (bundle, pipe) = std::thread::spawn(move || {
            let bundle = DRT_Bundle_fromPath(slice(&path), Some(keep_error));
            assert!(!bundle.is_null(), "{:?}", take_error());
            let pipe = DRT_Bundle_create(bundle, slice("{}"), Some(keep_error));
            assert!(!pipe.is_null(), "{:?}", take_error());
            (bundle as usize, pipe as usize)
        })
        .join()
        .unwrap();

        let output =
            DRT_PipelineHandle_forward(pipe as *mut PipelineHandle, slice("abc"), Some(keep_error));
        assert_eq!(take_error(), None);
        let bytes = unsafe { Vec::from_raw_parts(output.data, output.len, output.len) };
        assert_eq!(bytes, b"cba");

        unsafe {
            DRT_PipelineHandle_drop(pipe as *mut PipelineHandle);
            DRT_Bundle_drop(bundle as *const Bundle);
        }
    }
}
