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
use futures_util::{Stream, StreamExt};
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

// [spec:drt:req:ffi.pipeline.latest]
/// How a function that may have no bytes to give without having failed, such
/// as [`DRT_PipelineHandle_forwardLatest`], returns: `None` crosses as a slice
/// with null data, and bytes as [`cffi::VecMarshaler`] hands them out, whose
/// data is never null. On failure the function calls the error callback, and
/// the slice's data is null too.
pub struct OptionalBytesMarshaler;

impl cffi::ReturnType for OptionalBytesMarshaler {
    type Foreign = cffi::Slice<u8>;
    type ForeignTraitObject = ();

    fn foreign_default() -> cffi::Slice<u8> {
        <U8VecMarshaler as cffi::ReturnType>::foreign_default()
    }
}

impl ToForeign<Result<Option<Vec<u8>>>, cffi::Slice<u8>> for OptionalBytesMarshaler {
    type Error = Box<dyn std::error::Error>;

    fn to_foreign(
        local: Result<Option<Vec<u8>>>,
    ) -> std::result::Result<cffi::Slice<u8>, Self::Error> {
        match local? {
            Some(bytes) => U8VecMarshaler::to_foreign(Ok(bytes)),
            None => Ok(<Self as cffi::ReturnType>::foreign_default()),
        }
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

// [spec:drt:def:ffi.abi+1]
/// Every C-ABI function, by its name in `bindings/c/divvun_runtime.h`, with
/// its address in this library.
fn exports() -> [(&'static str, *const ()); 17] {
    [
        ("DRT_Bundle_fromBundle", DRT_Bundle_fromBundle as *const ()),
        ("DRT_Bundle_fromPath", DRT_Bundle_fromPath as *const ()),
        (
            "DRT_Bundle_fromArchive",
            DRT_Bundle_fromArchive as *const (),
        ),
        ("DRT_Bundle_drop", DRT_Bundle_drop as *const ()),
        ("DRT_Bundle_create", DRT_Bundle_create as *const ()),
        (
            "DRT_Bundle_runPipeline",
            DRT_Bundle_runPipeline as *const (),
        ),
        (
            "DRT_Bundle_metadataAttr",
            DRT_Bundle_metadataAttr as *const (),
        ),
        (
            "DRT_Bundle_metadataKeys",
            DRT_Bundle_metadataKeys as *const (),
        ),
        (
            "DRT_Bundle_errorPreferences",
            DRT_Bundle_errorPreferences as *const (),
        ),
        (
            "DRT_Bundle_messageLocales",
            DRT_Bundle_messageLocales as *const (),
        ),
        ("DRT_Bundle_isCorrect", DRT_Bundle_isCorrect as *const ()),
        (
            "DRT_PipelineHandle_forward",
            DRT_PipelineHandle_forward as *const (),
        ),
        (
            "DRT_PipelineHandle_forwardLatest",
            DRT_PipelineHandle_forwardLatest as *const (),
        ),
        (
            "DRT_PipelineHandle_cancel",
            DRT_PipelineHandle_cancel as *const (),
        ),
        (
            "DRT_PipelineHandle_drop",
            DRT_PipelineHandle_drop as *const (),
        ),
        ("DRT_cursorContext", DRT_cursorContext as *const ()),
        ("DRT_Vec_drop", DRT_Vec_drop as *const ()),
    ]
}

// [spec:drt:def:ffi.abi+1]
/// Force every C-ABI export into the final binary. Nothing in the CLI calls
/// these, so without a live reference the linker never extracts their object
/// file from the rlib and the `-exported_symbol` flags in cli/build.rs come
/// up undefined. The CLI calls this once at startup; it costs nothing.
pub fn link_keep() {
    for (_, address) in exports() {
        std::hint::black_box(address as usize);
    }
}

// [spec:drt:sem:ffi.bundle]
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
// [spec:drt:req:ffi.errors+1]
// [spec:drt:def:ffi.abi.handles]
// [spec:drt:req:ffi.threads]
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
// [spec:drt:req:ffi.abi.nullable]
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
// [spec:drt:req:ffi.errors+1]
// [spec:drt:def:ffi.abi.handles]
// [spec:drt:req:ffi.threads]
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

// [spec:drt:req:ffi.bundle.archive]
// [spec:drt:req:ffi.abi.nullable]
// [spec:drt:req:ffi.abi.strings+1]
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
// [spec:drt:req:ffi.errors+1]
// [spec:drt:def:ffi.abi.handles]
// [spec:drt:req:ffi.threads]
/// Loads the pipeline `pipeline`, or the default one if its data is null, of
/// the bundle archive (`.drb`) at `path`, and returns the bundle, or null if
/// it fails. No other pipeline of the bundle is loaded. If `member`'s data is
/// not null, the file at `path` is a box archive that holds the bundle at
/// `member`, stored uncompressed, and the bundle is read in place there. Free
/// the bundle with [`DRT_Bundle_drop`].
///
/// # Safety
///
/// `path`'s data is null, which fails, or points to `len` bytes that stay
/// valid until this returns; `member`'s and `pipeline`'s are each null, or
/// the same. `__exception` is null or a function to call with a message and
/// `__context`, which this does not read.
#[marshal(return_marshaler = BundleArcMarshaler)]
pub fn DRT_Bundle_fromArchive(
    #[marshal(cffi::StrMarshaler)] path: &str,
    #[marshal(cffi::StrMarshaler)] member: Option<&str>,
    #[marshal(cffi::StrMarshaler)] pipeline: Option<&str>,
) -> Result<Arc<Bundle>> {
    let path = path.to_string();
    let member = member.map(str::to_string);
    let pipeline = pipeline.map(str::to_string);
    RT.block_on(async move {
        match (member, pipeline) {
            (Some(member), pipeline) => {
                Bundle::from_embedded_bundle(&path, &member, pipeline.as_deref()).await
            }
            (None, Some(pipeline)) => Bundle::from_bundle_named(&path, &pipeline).await,
            (None, None) => Bundle::from_bundle(&path).await,
        }
        .map(Arc::new)
        .map_err(failure)
    })
}

// [spec:drt:req:ffi.memory]
// [spec:drt:req:ffi.memory.drop]
// [spec:drt:req:ffi.abi.nullable]
// [spec:drt:req:ffi.abi.unsafe]
/// Frees a bundle that [`DRT_Bundle_fromBundle`], [`DRT_Bundle_fromPath`] or
/// [`DRT_Bundle_fromArchive`] returned. Pipelines created from it live on.
/// Null does nothing.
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
// [spec:drt:req:ffi.abi.strings+1]
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
// [spec:drt:req:ffi.errors+1]
// [spec:drt:def:ffi.abi.handles]
// [spec:drt:req:ffi.threads]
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
// [spec:drt:req:ffi.threads]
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
/// The first value of an input's `stream`, as bytes: a string as UTF-8, JSON
/// as its text, and audio as a WAV file; or `None` if the stream ends without
/// one. The rest of the input's values are dropped.
async fn first_value(
    mut stream: impl Stream<Item = std::result::Result<PipelineValue, crate::modules::Error>> + Unpin,
) -> Result<Option<Vec<u8>>> {
    match stream.next().await {
        Some(Ok(PipelineValue::Bytes(bytes))) => Ok(Some(bytes)),
        Some(Ok(PipelineValue::String(s))) => Ok(Some(s.into_bytes())),
        Some(Ok(PipelineValue::Json(value))) => serde_json::to_vec(&value)
            .map(Some)
            .map_err(|e| failure(Message::new(e.to_string()))),
        Some(Ok(PipelineValue::Audio(audio))) => audio
            .to_wav_bytes()
            .map(Some)
            .map_err(|e| failure(Message::new(e.to_string()))),
        Some(Err(e)) => Err(failure(e)),
        None => Ok(None),
    }
}

// [spec:drt:req:ffi.pipeline.first-value]
/// The first value `pipe` gives for `input`, as [`first_value`] gives it.
/// Fails if there is none.
async fn first_output(pipe: &PipelineHandle, input: String) -> Result<Vec<u8>> {
    first_value(pipe.forward(PipelineValue::String(input)).await)
        .await?
        .ok_or_else(|| failure(Message::new("the pipeline gave no output")))
}

// [spec:drt:sem:ffi.pipeline]
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
// [spec:drt:req:ffi.errors+1]
// [spec:drt:def:ffi.abi.handles]
// [spec:drt:req:ffi.threads]
// [spec:drt:req:ffi.pipeline.first-value]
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

// [spec:drt:req:ffi.pipeline.latest]
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
// [spec:drt:req:ffi.errors+1]
// [spec:drt:def:ffi.abi.handles]
// [spec:drt:req:ffi.threads]
/// Runs `input` through the pipeline as [`DRT_PipelineHandle_forward`] does,
/// in place of every input given before it, whichever function gave it: those
/// still in flight are cancelled. If the input ends without an output, as it
/// does when a later call takes its place or [`DRT_PipelineHandle_cancel`]
/// cancels it, the slice's data is null and the error callback is not
/// called. Free the bytes with [`DRT_Vec_drop`]. If it fails, the error
/// callback is called, and the slice's data is null.
///
/// # Safety
///
/// `handle` is null, which fails, or a pipeline this library returned that
/// nothing frees before this returns. `input`'s data is null, which fails, or
/// points to `len` bytes that stay valid until this returns. `__exception` is
/// null or a function to call with a message and `__context`, which this does
/// not read.
#[marshal(return_marshaler = OptionalBytesMarshaler)]
pub fn DRT_PipelineHandle_forwardLatest(
    #[marshal(PipelineHandleBoxRefMarshaler)] handle: &PipelineHandle,
    #[marshal(cffi::StrMarshaler)] input: &str,
) -> Result<Option<Vec<u8>>> {
    let input = PipelineValue::String(input.to_string());
    RT.block_on(async move { first_value(handle.forward_latest(input).await).await })
}

// [spec:drt:sem:ffi.pipeline]
// [spec:drt:req:ffi.abi.strings+1]
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
// [spec:drt:req:ffi.errors+1]
// [spec:drt:def:ffi.abi.handles]
// [spec:drt:req:ffi.threads]
// [spec:drt:req:ffi.pipeline.first-value]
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
// [spec:drt:req:ffi.errors+1]
// [spec:drt:req:ffi.threads]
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
// [spec:drt:req:ffi.errors+1]
// [spec:drt:req:ffi.threads]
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
// [spec:drt:req:ffi.errors+1]
// [spec:drt:def:ffi.abi.handles]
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
    #[cfg(feature = "mod-divvun")]
    if let Some((_, suggest)) = bundle.command::<crate::modules::divvun::Suggest>(None) {
        let locales: Vec<&str> = locales.iter().map(|s| s.as_str()).collect();
        return serde_json::to_vec(&suggest.error_preferences(&locales))
            .map_err(|e| failure(Message::new(e.to_string())));
    }
    #[cfg(not(feature = "mod-divvun"))]
    drop((bundle, locales));
    Err(failure(Message::new("the bundle has no suggest command")))
}

// [spec:drt:req:ffi.bundle.commands]
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
// [spec:drt:req:ffi.errors+1]
// [spec:drt:def:ffi.abi.handles]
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
    #[cfg(feature = "mod-divvun")]
    if let Some((_, suggest)) = bundle.command::<crate::modules::divvun::Suggest>(None) {
        return serde_json::to_vec(&suggest.message_locales())
            .map_err(|e| failure(Message::new(e.to_string())));
    }
    #[cfg(not(feature = "mod-divvun"))]
    drop(bundle);
    Err(failure(Message::new("the bundle has no suggest command")))
}

// [spec:drt:req:ffi.bundle.commands]
// [spec:drt:req:divvun.cgspell.is-correct-input]
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
// [spec:drt:req:ffi.errors+1]
// [spec:drt:def:ffi.abi.handles]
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
    #[cfg(feature = "mod-divvun")]
    if let Some((_, cgspell)) = bundle.command::<crate::modules::divvun::Cgspell>(None) {
        return cgspell.is_correct(word).map_err(failure);
    }
    #[cfg(not(feature = "mod-divvun"))]
    let _ = (bundle, word);
    Err(failure(Message::new("the bundle has no cgspell command")))
}

// [spec:drt:req:ffi.cursor-context]
// [spec:drt:req:ffi.abi.unsafe]
// [spec:drt:req:ffi.errors.arguments+1]
// [spec:drt:req:ffi.errors+1]
/// Returns, as a JSON object, the word at a cursor in a text and the words
/// around it, where `before` is the text before the cursor and `after` the
/// text after it. `current` is the word the cursor is in or beside, empty if
/// there is none; `first_before` and `second_before` are the nearest word
/// before that and the one before it; and `first_after` and `second_after`
/// those after it, each null if there is none. Free the bytes with
/// [`DRT_Vec_drop`].
///
/// # Safety
///
/// `before`'s and `after`'s data are each null, which fails, or point to
/// `len` bytes that stay valid until this returns. `__exception` is null or a
/// function to call with a message and `__context`, which this does not read.
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_cursorContext(
    #[marshal(cffi::StrMarshaler)] before: &str,
    #[marshal(cffi::StrMarshaler)] after: &str,
) -> Result<Vec<u8>> {
    let context = divvun_fst::tokenizer::cursor_context(before, after);
    let word = |found: Option<(usize, &str)>| found.map(|(_, word)| word.to_string());
    serde_json::to_vec(&serde_json::json!({
        "current": context.current.1,
        "first_before": word(context.first_before),
        "second_before": word(context.second_before),
        "first_after": word(context.first_after),
        "second_after": word(context.second_after),
    }))
    .map_err(|e| failure(Message::new(e.to_string())))
}

// These load the grammar checker's fixtures among others.
#[cfg(test)]
#[cfg(feature = "mod-divvun")]
mod tests {
    use std::ffi::c_void;
    use std::result::Result;

    use super::*;

    // [spec:drt:req:ffi.memory.drop/test]
    #[test]
    fn freeing_or_cancelling_null_does_nothing() -> Result<(), String> {
        fn step() -> Vec<&'static str> {
            let mut returned = Vec::new();
            unsafe { DRT_Bundle_drop(std::ptr::null()) };
            returned.push("DRT_Bundle_drop");
            unsafe { DRT_PipelineHandle_drop(std::ptr::null_mut()) };
            returned.push("DRT_PipelineHandle_drop");
            unsafe { DRT_PipelineHandle_cancel(std::ptr::null()) };
            returned.push("DRT_PipelineHandle_cancel");
            let empty = cffi::Slice {
                data: std::ptr::null_mut(),
                len: 0,
            };
            unsafe { DRT_Vec_drop(empty) };
            returned.push("DRT_Vec_drop");
            returned
        }
        fn assert(returned: Vec<&'static str>) -> Result<(), String> {
            let all = [
                "DRT_Bundle_drop",
                "DRT_PipelineHandle_drop",
                "DRT_PipelineHandle_cancel",
                "DRT_Vec_drop",
            ];
            if returned == all {
                Ok(())
            } else {
                Err(format!("only {returned:?} returned"))
            }
        }
        assert(step())
    }

    // [spec:drt:req:ffi.errors+1/test]
    #[test]
    fn a_failure_carries_its_message_and_help() -> Result<(), String> {
        fn step() -> [String; 2] {
            let helped = failure(Message::new("it broke").with_help("at pipeline.json"));
            let plain = failure(Message::new("it broke"));
            [helped.to_string(), plain.to_string()]
        }
        fn assert(messages: [String; 2]) -> Result<(), String> {
            if messages == ["it broke (at pipeline.json)", "it broke"] {
                Ok(())
            } else {
                Err(format!("{messages:?}"))
            }
        }
        assert(step())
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
    fn a_failure_reaches_the_callback_with_its_context() -> Result<(), String> {
        /// Whether the call returned null, and the message it gave.
        fn step() -> Called<bool> {
            let mut error = None;
            let bundle = unsafe {
                DRT_Bundle_fromPath(
                    slice("/nowhere/no-bundle"),
                    Some(keep_error),
                    context(&mut error),
                )
            };
            Called {
                returned: bundle.is_null(),
                error,
            }
        }
        fn assert(Called { returned, error }: Called<bool>) -> Result<(), String> {
            if !returned {
                return Err("a bundle loaded from /nowhere/".into());
            }
            match error {
                Some(error) if error.contains("/nowhere/") => Ok(()),
                Some(error) => Err(format!("the message does not name the path: {error}")),
                None => Err("the callback was not handed the context".into()),
            }
        }
        assert(step())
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

    /// What a C-ABI call returned, or what a test read from it, and the
    /// message its error callback was handed, if it was.
    pub(super) struct Called<T> {
        pub(super) returned: T,
        pub(super) error: Option<String>,
    }

    /// What `call` returns, given [`keep_error`] and a context for it, and
    /// the message the callback was handed, if it was.
    pub(super) fn calling<T>(call: impl FnOnce(cffi::ErrCallback, *mut c_void) -> T) -> Called<T> {
        let mut error = None;
        let returned = call(Some(keep_error), context(&mut error));
        Called { returned, error }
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
    pub(super) fn forward(pipe: *mut PipelineHandle, input: &str) -> Result<Vec<u8>, String> {
        let Called { returned, error } =
            calling(|e, c| unsafe { DRT_PipelineHandle_forward(pipe, slice(input), e, c) });
        taken(returned).ok_or_else(|| error.unwrap())
    }

    /// What the bundle `bundle` gives for `input` with `config`, through
    /// [`DRT_Bundle_runPipeline`], or the error it fails with.
    pub(super) fn run(bundle: *const Bundle, input: &str, config: &str) -> Result<Vec<u8>, String> {
        let Called { returned, error } = calling(|e, c| unsafe {
            DRT_Bundle_runPipeline(bundle, slice(input), slice(config), e, c)
        });
        taken(returned).ok_or_else(|| error.unwrap())
    }

    /// Loads the bundle at `path` through [`DRT_Bundle_fromPath`], and fails
    /// the test if it does not load.
    pub(super) fn loaded(path: &std::path::Path) -> *const Bundle {
        let path = slice(path.to_str().unwrap());
        let Called { returned, error } = calling(|e, c| unsafe { DRT_Bundle_fromPath(path, e, c) });
        assert!(!returned.is_null(), "{error:?}");
        returned
    }

    // [spec:drt:req:ffi.errors.arguments+1/test]
    #[test]
    fn unreadable_arguments_go_by_their_header_names() -> Result<(), String> {
        fn step() -> Vec<Option<String>> {
            let null = || cffi::Slice {
                data: std::ptr::null_mut(),
                len: 0,
            };
            let mut errors = Vec::new();
            let mut error = None;

            unsafe { DRT_Bundle_fromPath(null(), Some(keep_error), context(&mut error)) };
            errors.push(error.take());

            let not_utf8 = b"a\xffb";
            let not_utf8 = cffi::Slice {
                data: not_utf8.as_ptr().cast_mut(),
                len: not_utf8.len(),
            };
            unsafe { DRT_Bundle_fromPath(not_utf8, Some(keep_error), context(&mut error)) };
            errors.push(error.take());

            let handle = std::ptr::null_mut();
            unsafe {
                DRT_PipelineHandle_forward(
                    handle,
                    slice("abc"),
                    Some(keep_error),
                    context(&mut error),
                )
            };
            errors.push(error.take());

            let dir = reversing_bundle();
            let path = slice(dir.path().to_str().unwrap());
            let bundle =
                unsafe { DRT_Bundle_fromPath(path, Some(keep_error), context(&mut error)) };
            assert!(!bundle.is_null(), "{error:?}");
            unsafe {
                DRT_Bundle_errorPreferences(bundle, null(), Some(keep_error), context(&mut error))
            };
            errors.push(error.take());
            unsafe { DRT_Bundle_drop(bundle) };
            errors
        }
        fn assert(errors: Vec<Option<String>>) -> Result<(), String> {
            let [null_path, not_utf8, null_handle, null_locales] = errors.as_slice() else {
                return Err(format!("{errors:?}"));
            };
            let not_utf8_named = (not_utf8.as_deref())
                .is_some_and(|e| e.starts_with("argument `path` is not valid UTF-8: "));
            if null_path.as_deref() == Some("argument `path` is null")
                && not_utf8_named
                && null_handle.as_deref() == Some("argument `handle` is null")
                && null_locales.as_deref() == Some("argument `locales` is null")
            {
                Ok(())
            } else {
                Err(format!("{errors:?}"))
            }
        }
        assert(step())
    }

    // [spec:drt:req:ffi.threads/test]
    #[test]
    fn a_pipeline_outlives_the_thread_that_created_it() -> Result<(), String> {
        fn step() -> Called<Vec<u8>> {
            let dir = reversing_bundle();
            let path = dir.path().to_str().unwrap().to_string();

            let (bundle, pipe) = std::thread::spawn(move || {
                let mut error = None;
                let bundle = unsafe {
                    DRT_Bundle_fromPath(slice(&path), Some(keep_error), context(&mut error))
                };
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
            let returned = unsafe { Vec::from_raw_parts(output.data, output.len, output.len) };

            unsafe {
                DRT_PipelineHandle_drop(pipe as *mut PipelineHandle);
                DRT_Bundle_drop(bundle as *const Bundle);
            }
            Called { returned, error }
        }
        fn assert(Called { returned, error }: Called<Vec<u8>>) -> Result<(), String> {
            if error.is_none() && returned == b"cba" {
                Ok(())
            } else {
                Err(format!("{error:?}, {returned:?}"))
            }
        }
        assert(step())
    }
}

#[cfg(test)]
#[cfg(feature = "mod-divvun")]
mod abi_tests;
#[cfg(test)]
#[cfg(feature = "mod-divvun")]
mod bundle_tests;
#[cfg(test)]
#[cfg(feature = "mod-divvun")]
mod pipeline_tests;
