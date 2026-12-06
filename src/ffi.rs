//! The C ABI, declared in `bindings/c/divvun_runtime.h`, that the Swift and
//! Java bindings call. `crates/divvun-runtime-ffi` builds it as a shared
//! library.
//!
//! Strings go in and bytes come out as a `{ data, len }` slice of UTF-8,
//! never NUL-terminated. Bytes the library returns belong to the caller,
//! who frees them with [`DRT_Vec_drop`].
//!
//! A function that can fail ends with two more arguments: an error callback,
//! `__exception` (the header's `error_callback`), and a context pointer,
//! `__context` (the header's `context`). On failure it calls the callback
//! once, on the calling thread and before it returns, with the message, which
//! is valid only during the call, and with the context, untouched. A C
//! function pointer captures nothing, so the context is how the callback
//! finds where the caller wants the message. The function then returns null,
//! an empty slice with null data, or false. An argument it cannot read fails
//! with a message that names it as the header does, such as
//! ``argument `path` is null`` or ``argument `path` is not valid UTF-8: …``.
//!
//! Every call blocks on one Tokio runtime that all calling threads share, so
//! a pipeline goes on running when the thread that created it exits.
//!
//! A panic inside a call goes no further than the call: it reaches the error
//! callback as `panicked: ` and its message, and the call returns as it does
//! on any other failure. That needs the library built to unwind on panic, as
//! the workspace's release profile is; `crates/divvun-runtime-ffi` refuses to
//! build otherwise.
//!
//! # Safety
//!
//! A function that reads a pointer it is given is an `unsafe extern "C" fn`,
//! whose own `# Safety` section says what its pointers must be. Called from
//! Rust, it needs an `unsafe` block:
//!
//! ```
//! use divvun_runtime::ffi::DRT_Bundle_fromPath;
//!
//! let path = "/nowhere";
//! let path = cffi::Slice { data: path.as_ptr().cast_mut(), len: path.len() };
//! let bundle = unsafe { DRT_Bundle_fromPath(path, None, std::ptr::null_mut()) };
//! assert!(bundle.is_null());
//! ```
//!
//! Without the block, the same call does not compile:
//!
// [spec:drt:req:ffi.abi.unsafe/test]
//! ```compile_fail
//! # use divvun_runtime::ffi::DRT_Bundle_fromPath;
//! # let path = "/nowhere";
//! # let path = cffi::Slice { data: path.as_ptr().cast_mut(), len: path.len() };
//! let bundle = DRT_Bundle_fromPath(path, None, std::ptr::null_mut());
//! ```

#![allow(non_snake_case)]
// [spec:drt:req:ffi.abi.documented]
#![deny(missing_docs)]

use std::fmt;
use std::sync::{Arc, LazyLock};

use cffi::{FromForeign, ToForeign, marshal};
use futures_util::StreamExt;
use miette::MietteDiagnostic as Message;

use crate::{ast::PipelineHandle, bundle::Bundle, modules::PipelineValue};

// [spec:drt:req:ffi.memory]
// [spec:drt:req:ffi.memory.exact]
/// Hands bytes out as a boxed slice, whose allocation holds exactly `len`
/// bytes, and frees them as one.
type U8VecMarshaler = cffi::VecMarshaler<u8>;
// [spec:drt:def:ffi.abi.handles]
type BundleArcMarshaler = cffi::ArcMarshaler<Bundle>;
type BundleArcRefMarshaler = cffi::ArcRefMarshaler<Bundle>;
type PipelineHandleBoxMarshaler = cffi::BoxMarshaler<PipelineHandle>;
type PipelineHandleBoxRefMarshaler = cffi::BoxRefMarshaler<PipelineHandle>;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// [spec:drt:req:ffi.errors+1]
/// How a function that answers yes or no and can fail, such as
/// [`DRT_Bundle_isCorrect`], returns: its `Foreign` type is `u8`, 1 for yes
/// and 0 for no. On failure the function calls the error callback and
/// returns 0. `cffi::BoolMarshaler` has no form that can fail.
pub struct BoolResultMarshaler;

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

// [spec:drt:req:ffi.errors+1]
/// An error as the error callback receives it: `#[marshal]` hands the callback
/// its `Display` text.
#[derive(Debug)]
struct Failure(String);

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Failure {}

// [spec:drt:req:ffi.errors+1]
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
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
/// Loads the default pipeline of the bundle archive (`.drb`) at
/// `bundle_path`, and returns the bundle, or null if it fails. Free the
/// bundle with [`DRT_Bundle_drop`].
///
/// # Safety
///
/// `bundle_path`'s data is null, which fails, or points to `len` bytes that
/// stay valid until this returns. `__exception` is null or a function to call
/// with a message and `__context`, which this does not read.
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
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
/// Loads the default pipeline of the unpacked bundle at `path`, a directory
/// holding `pipeline.json` and an `assets` directory of the files it names,
/// or a file in that directory, and returns the bundle, or null if it fails.
/// Free the bundle with [`DRT_Bundle_drop`].
///
/// # Safety
///
/// `path`'s data is null, which fails, or points to `len` bytes that stay
/// valid until this returns. `__exception` is null or a function to call with
/// a message and `__context`, which this does not read.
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
// [spec:drt:req:ffi.abi.unsafe]
/// Frees a bundle that [`DRT_Bundle_fromBundle`] or [`DRT_Bundle_fromPath`]
/// returned. Pipelines created from it live on. Null does nothing.
///
/// This and the other functions that free or cancel take exactly the
/// arguments the header declares: `#[marshal]` would add an error callback
/// and a context, which C callers never pass.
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
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
/// Starts the bundle's pipeline, and returns it, or null if it fails.
/// `config`, a JSON object, configures its commands by name; null data means
/// `{}`. The bundle stays the caller's. Free the pipeline with
/// [`DRT_PipelineHandle_drop`].
///
/// # Safety
///
/// `bundle` is null, which fails, or a bundle this library returned that
/// nothing frees before this returns. `config`'s data is null, which means
/// `{}`, or points to `len` bytes that stay valid until this returns.
/// `__exception` is null or a function to call with a message and
/// `__context`, which this does not read.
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
// [spec:drt:req:ffi.abi.unsafe]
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
// [spec:drt:req:ffi.abi.unsafe]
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
// [spec:drt:req:ffi.memory.exact]
// [spec:drt:req:ffi.abi.unsafe]
/// Frees bytes this library returned, as the allocation of exactly `len`
/// bytes they were handed out in. A slice whose data is null, or whose length
/// is 0, holds no allocation and does nothing.
///
/// # Safety
///
/// `vec` has null data, or is a slice this library returned, unchanged, that
/// nothing has freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn DRT_Vec_drop(vec: cffi::Slice<u8>) {
    unsafe { U8VecMarshaler::free(vec) }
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
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
/// Runs `input` through the pipeline and returns its first output, as
/// bytes: a string as UTF-8, JSON as its text, and audio as a WAV file.
/// Free them with [`DRT_Vec_drop`]. Several threads may forward through
/// one pipeline at once. If it fails, the slice's data is null.
///
/// # Safety
///
/// `handle` is null, which fails, or a pipeline this library returned that
/// nothing frees before this returns. `input`'s data is null, which fails, or
/// points to `len` bytes that stay valid until this returns. `__exception` is
/// null or a function to call with a message and `__context`, which this does
/// not read.
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_PipelineHandle_forward(
    #[marshal(PipelineHandleBoxRefMarshaler)] handle: &PipelineHandle,
    #[marshal(cffi::StrMarshaler)] input: &str,
) -> Result<Vec<u8>> {
    let input = input.to_string();
    RT.block_on(first_output(handle, input))
}

// [spec:drt:sem:ffi.pipeline]
// [spec:drt:req:ffi.abi.strings]
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
/// Starts the bundle's pipeline with `config` (as [`DRT_Bundle_create`]
/// takes it), runs `input` through it as [`DRT_PipelineHandle_forward`]
/// does, and stops it. Free the bytes it returns with [`DRT_Vec_drop`]. If it
/// fails, the slice's data is null.
///
/// # Safety
///
/// `bundle` is null, which fails, or a bundle this library returned that
/// nothing frees before this returns. `input`'s data is null, which fails, or
/// points to `len` bytes that stay valid until this returns. `config`'s data
/// is null, which means `{}`, or points to `len` bytes that stay valid until
/// this returns. `__exception` is null or a function to call with a message
/// and `__context`, which this does not read.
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
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
/// Returns the value of the metadata attribute `key` of the bundle archive
/// at `bundle_path`, empty if it has none. It reads only the archive's
/// trailer, so callers can scan every installed bundle without loading
/// their pipelines. Free the bytes with [`DRT_Vec_drop`]. If the archive does
/// not open, the slice's data is null.
///
/// # Safety
///
/// `bundle_path`'s and `key`'s data are each null, which fails, or point to
/// `len` bytes that stay valid until this returns. `__exception` is null or a
/// function to call with a message and `__context`, which this does not read.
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
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
/// Returns a JSON array of the metadata attribute keys of the bundle archive
/// at `bundle_path`, read as [`DRT_Bundle_metadataAttr`] reads them. Free the
/// bytes with [`DRT_Vec_drop`]. If the archive does not open, the slice's
/// data is null.
///
/// # Safety
///
/// `bundle_path`'s data is null, which fails, or points to `len` bytes that
/// stay valid until this returns. `__exception` is null or a function to call
/// with a message and `__context`, which this does not read.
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
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
/// Returns a JSON object from the id of each error the bundle's grammar
/// checker reports to its title, in the first of `locales`, a JSON array of
/// locales, most preferred first, that has one. Free the bytes with
/// [`DRT_Vec_drop`]. Fails, and the slice's data is null, if `locales` is not
/// a JSON array of strings, or if the bundle has no `suggest` command.
///
/// # Safety
///
/// `bundle` is null, which fails, or a bundle this library returned that
/// nothing frees before this returns. `locales`'s data is null, which fails,
/// or points to `len` bytes that stay valid until this returns.
/// `__exception` is null or a function to call with a message and
/// `__context`, which this does not read.
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_Bundle_errorPreferences(
    #[marshal(BundleArcRefMarshaler)] bundle: Arc<Bundle>,
    #[marshal(cffi::StrMarshaler)] locales: &str,
) -> Result<Vec<u8>> {
    let locales: Vec<String> = serde_json::from_str(locales).map_err(|e| {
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
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
/// Returns a JSON array of the locales the bundle's grammar checker has
/// messages for, sorted. Free the bytes with [`DRT_Vec_drop`]. Fails, and the
/// slice's data is null, if the bundle has no `suggest` command.
///
/// # Safety
///
/// `bundle` is null, which fails, or a bundle this library returned that
/// nothing frees before this returns. `__exception` is null or a function to
/// call with a message and `__context`, which this does not read.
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
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
/// Returns whether the bundle's speller accepts `word` as a single entry,
/// asked of the cgspell acceptor directly rather than by running the
/// pipeline. A string with a space in it is accepted only as a multi-word
/// entry, and one with no letter in it, such as a number or punctuation, is
/// accepted. Fails, and returns false, if `word` is empty, or if the bundle
/// has no `cgspell` command.
///
/// # Safety
///
/// `bundle` is null, which fails, or a bundle this library returned that
/// nothing frees before this returns. `word`'s data is null, which fails, or
/// points to `len` bytes that stay valid until this returns. `__exception` is
/// null or a function to call with a message and `__context`, which this does
/// not read.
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
    use std::ffi::c_void;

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

    // [spec:drt:req:ffi.abi.documented/test]
    #[test]
    fn the_module_denies_undocumented_functions() {
        // missing_docs fires on each function #[marshal] makes, so denied, it
        // fails the build when one's docs do not reach rustdoc.
        let levels: Vec<&str> = include_str!("ffi.rs")
            .lines()
            .filter(|line| line.starts_with("#![") && line.contains("missing_docs"))
            .collect();
        assert_eq!(levels, ["#![deny(missing_docs)]"]);
    }

    // [spec:drt:req:ffi.errors+1/test]
    #[test]
    fn a_failure_carries_its_message_and_help() {
        let error = failure(Message::new("it broke").with_help("at pipeline.json"));
        assert_eq!(error.to_string(), "it broke (at pipeline.json)");
        let plain = failure(Message::new("it broke"));
        assert_eq!(plain.to_string(), "it broke");
    }

    pub(super) fn slice(s: &str) -> cffi::Slice<u8> {
        cffi::Slice {
            data: s.as_ptr().cast_mut(),
            len: s.len(),
        }
    }

    /// The context under which [`keep_error`] keeps a message in `error`.
    pub(super) fn context(error: &mut Option<String>) -> *mut c_void {
        (error as *mut Option<String>).cast()
    }

    /// Keeps the message in the `Option<String>` that `context` points to.
    pub(super) extern "C" fn keep_error(data: *const u8, len: usize, context: *mut c_void) {
        let message = unsafe { std::slice::from_raw_parts(data, len) };
        let error = unsafe { &mut *context.cast::<Option<String>>() };
        *error = Some(String::from_utf8_lossy(message).into_owned());
    }

    // [spec:drt:req:ffi.errors+1/test]
    #[test]
    fn a_failure_reaches_the_callback_with_its_context() {
        let mut error = None;
        let bundle = unsafe {
            DRT_Bundle_fromPath(
                slice("/nowhere/no-bundle"),
                Some(keep_error),
                context(&mut error),
            )
        };
        assert!(bundle.is_null());
        let error = error.expect("the callback was handed the context");
        assert!(error.contains("/nowhere/"), "{error}");
    }

    /// An unpacked bundle whose pipeline reverses its input.
    pub(super) fn reversing_bundle() -> tempfile::TempDir {
        bundle_of(serde_json::json!({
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
        }))
    }

    pub(super) fn bundle_of(pipeline: serde_json::Value) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pipeline.json"), pipeline.to_string()).unwrap();
        dir
    }

    /// What `call` returns, given [`keep_error`] and a context for it, and
    /// the message the callback was handed, if it was.
    pub(super) fn calling<T>(
        call: impl FnOnce(cffi::ErrCallback, *mut c_void) -> T,
    ) -> (T, Option<String>) {
        let mut error = None;
        let returned = call(Some(keep_error), context(&mut error));
        (returned, error)
    }

    /// The bytes of `slice`, which the library returned, freed with
    /// [`DRT_Vec_drop`] once copied, or `None` if its data is null.
    pub(super) fn taken(slice: cffi::Slice<u8>) -> Option<Vec<u8>> {
        if slice.data.is_null() {
            return None;
        }
        let bytes = unsafe { std::slice::from_raw_parts(slice.data, slice.len) }.to_vec();
        unsafe { DRT_Vec_drop(slice) };
        Some(bytes)
    }

    /// What the pipeline `pipe` gives for `input`, through
    /// [`DRT_PipelineHandle_forward`], or the error it fails with.
    pub(super) fn forward(
        pipe: *mut PipelineHandle,
        input: &str,
    ) -> std::result::Result<Vec<u8>, String> {
        let (output, error) =
            calling(|e, c| unsafe { DRT_PipelineHandle_forward(pipe, slice(input), e, c) });
        taken(output).ok_or_else(|| error.unwrap())
    }

    /// What the bundle `bundle` gives for `input` with `config`, through
    /// [`DRT_Bundle_runPipeline`], or the error it fails with.
    pub(super) fn run(
        bundle: *const Bundle,
        input: &str,
        config: &str,
    ) -> std::result::Result<Vec<u8>, String> {
        let (output, error) = calling(|e, c| unsafe {
            DRT_Bundle_runPipeline(bundle, slice(input), slice(config), e, c)
        });
        taken(output).ok_or_else(|| error.unwrap())
    }

    /// Loads the bundle at `path` through [`DRT_Bundle_fromPath`], and fails
    /// the test if it does not load.
    pub(super) fn loaded(path: &std::path::Path) -> *const Bundle {
        let path = slice(path.to_str().unwrap());
        let (bundle, error) = calling(|e, c| unsafe { DRT_Bundle_fromPath(path, e, c) });
        assert!(!bundle.is_null(), "{error:?}");
        bundle
    }

    // [spec:drt:req:ffi.errors.arguments+1/test]
    #[test]
    fn unreadable_arguments_go_by_their_header_names() {
        let null = || cffi::Slice {
            data: std::ptr::null_mut(),
            len: 0,
        };
        let mut error = None;

        unsafe { DRT_Bundle_fromPath(null(), Some(keep_error), context(&mut error)) };
        assert_eq!(error.take().as_deref(), Some("argument `path` is null"));

        let not_utf8 = b"a\xffb";
        let not_utf8 = cffi::Slice {
            data: not_utf8.as_ptr().cast_mut(),
            len: not_utf8.len(),
        };
        unsafe { DRT_Bundle_fromPath(not_utf8, Some(keep_error), context(&mut error)) };
        let message = error.take().unwrap();
        assert!(
            message.starts_with("argument `path` is not valid UTF-8: "),
            "{message}"
        );

        let handle = std::ptr::null_mut();
        unsafe {
            DRT_PipelineHandle_forward(handle, slice("abc"), Some(keep_error), context(&mut error))
        };
        assert_eq!(error.take().as_deref(), Some("argument `handle` is null"));

        let dir = reversing_bundle();
        let path = slice(dir.path().to_str().unwrap());
        let bundle = unsafe { DRT_Bundle_fromPath(path, Some(keep_error), context(&mut error)) };
        assert!(!bundle.is_null(), "{error:?}");
        unsafe {
            DRT_Bundle_errorPreferences(bundle, null(), Some(keep_error), context(&mut error))
        };
        assert_eq!(error.take().as_deref(), Some("argument `locales` is null"));
        unsafe { DRT_Bundle_drop(bundle) };
    }

    /// A C-ABI function made as every `DRT_*` one is, whose work panics with
    /// `message` inside the runtime the library's calls block on.
    #[marshal(return_marshaler = BoolResultMarshaler)]
    fn DRT_test_panics(#[marshal(cffi::StrMarshaler)] message: &str) -> Result<bool> {
        RT.block_on(async { panic!("{message}") })
    }

    // [spec:drt:req:ffi.panics/test]
    #[test]
    fn a_panicking_call_fails_and_the_host_continues() {
        let mut error = None;
        let returned =
            unsafe { DRT_test_panics(slice("boom"), Some(keep_error), context(&mut error)) };
        assert_eq!(returned, 0);
        assert_eq!(error.take().as_deref(), Some("panicked: boom"));

        let dir = reversing_bundle();
        let path = slice(dir.path().to_str().unwrap());
        let bundle = unsafe { DRT_Bundle_fromPath(path, Some(keep_error), context(&mut error)) };
        assert!(!bundle.is_null(), "{error:?}");
        let output = unsafe {
            DRT_Bundle_runPipeline(
                bundle,
                slice("abc"),
                slice("{}"),
                Some(keep_error),
                context(&mut error),
            )
        };
        assert_eq!(error, None);
        let bytes = unsafe { Vec::from_raw_parts(output.data, output.len, output.len) };
        assert_eq!(bytes, b"cba");
        unsafe { DRT_Bundle_drop(bundle) };
    }

    // [spec:drt:req:ffi.panics/test]
    /// The test harness unwinds whatever the profile says, so the test above
    /// shows what a release build does only while the release profile unwinds
    /// too.
    #[test]
    fn release_builds_unwind_and_only_wasm_aborts() {
        let mut profile = "";
        let mut panics = Vec::new();
        for line in include_str!("../Cargo.toml").lines() {
            if line.starts_with('[') {
                profile = line
                    .strip_prefix("[profile.")
                    .and_then(|rest| rest.strip_suffix(']'))
                    .unwrap_or("");
            } else if let Some(strategy) = line.strip_prefix("panic = ") {
                panics.push((profile, strategy));
            }
        }
        assert_eq!(
            panics,
            [("release", "\"unwind\""), ("wasm-release", "\"abort\"")]
        );
    }

    // [spec:drt:req:ffi.threads/test]
    #[test]
    fn a_pipeline_outlives_the_thread_that_created_it() {
        let dir = reversing_bundle();
        let path = dir.path().to_str().unwrap().to_string();

        let (bundle, pipe) = std::thread::spawn(move || {
            let mut error = None;
            let bundle =
                unsafe { DRT_Bundle_fromPath(slice(&path), Some(keep_error), context(&mut error)) };
            assert!(!bundle.is_null(), "{error:?}");
            let pipe = unsafe {
                DRT_Bundle_create(bundle, slice("{}"), Some(keep_error), context(&mut error))
            };
            assert!(!pipe.is_null(), "{error:?}");
            (bundle as usize, pipe as usize)
        })
        .join()
        .unwrap();

        let mut error = None;
        let output = unsafe {
            DRT_PipelineHandle_forward(
                pipe as *mut PipelineHandle,
                slice("abc"),
                Some(keep_error),
                context(&mut error),
            )
        };
        assert_eq!(error, None);
        let bytes = unsafe { Vec::from_raw_parts(output.data, output.len, output.len) };
        assert_eq!(bytes, b"cba");

        unsafe {
            DRT_PipelineHandle_drop(pipe as *mut PipelineHandle);
            DRT_Bundle_drop(bundle as *const Bundle);
        }
    }
}

#[cfg(test)]
mod abi_tests;
#[cfg(test)]
mod bundle_tests;
#[cfg(test)]
mod pipeline_tests;
