//! The commands pipelines are made of, and what they share.
//!
//! Each submodule below is one module of commands, such as `hfst` or `cg3`.
//! A command registers itself with `#[rt_command]`, which makes a
//! [`CommandDef`] for it, and [`get_modules`] lists them all. A pipeline
//! runs each of its commands as a stage: a task, spawned by
//! [`CommandRunner::forward_stream`], that reads [`Envelope`]s from the stage
//! before it and sends its own to the stages after. A command reads its
//! bundle's files through the bundle's [`Context`].

use std::{
    any::Any,
    borrow::Cow,
    collections::HashMap,
    fmt::{Display, Write},
    future::Future,
    ops::Deref,
    path::{Path, PathBuf},
    pin::Pin,
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use once_cell::sync::Lazy;

use async_trait::async_trait;
#[cfg(feature = "fs")]
use box_format::{BoxFileReader, BoxPath, Compression};
use divvun_fst::vfs::{File as _, Filesystem as _};
#[cfg(feature = "fs")]
use mmap_io::{MappedSlice, MemoryMappedFile, segment::Segment};
#[cfg(feature = "fs")]
use tokio::io::AsyncReadExt;
use tokio::{
    sync::broadcast::{Receiver, Sender},
    task::JoinHandle,
};

use crate::ast::{self, Command, PipelineBundle, PipelineDefinition};

// Simple glob matching for patterns like "errors-*.ftl"
// [spec:drt:req:bundle.assets.glob]
fn glob_match(pattern: &str, text: &str) -> bool {
    // Simple implementation for patterns like "errors-*.ftl"
    if let Some(star_pos) = pattern.find('*') {
        let prefix = &pattern[..star_pos];
        let suffix = &pattern[star_pos + 1..];
        text.starts_with(prefix) && text.ends_with(suffix)
    } else {
        pattern == text
    }
}

/// The `debug` module: `trickle`, which gives its values one at a time with
/// a delay between them, for testing cancellation.
pub mod debug;
/// The `example` module: `reverse` and `upper`, which reverse and upper-case
/// a string.
pub mod example;
// [spec:drt:req:module.features]
/// The `runtime` module: `forward`, which opens another bundle by its path on
/// the host. Running input through that bundle is not implemented yet: its
/// `forward` panics.
#[cfg(feature = "fs")]
pub mod runtime;
/// The `spell` module: `suggest`, which gives spelling suggestions for each
/// word of a text from a divvun-fst speller.
pub mod spell;

// [spec:drt:req:module.features]
/// The `cg3` module: Constraint Grammar commands over CG-3 streams, such as
/// `vislcg3`, which runs a grammar, and `sentences` and `to_json`, which
/// turn a stream into sentences and JSON.
#[cfg(feature = "mod-cg3")]
pub mod cg3;

#[cfg(feature = "mod-cg3")]
pub(crate) mod cg3_util;

// [spec:drt:req:module.features]
/// The `divvun` module: grammar and spelling checking. `blanktag` and
/// `cgspell` annotate a CG-3 stream, and `suggest` turns it into errors and
/// their suggestions.
#[cfg(feature = "mod-divvun")]
pub mod divvun;

// [spec:drt:req:module.features]
/// The `hfst` module: `tokenize`, which analyses text into a CG-3 stream
/// with an HFST tokenizer.
#[cfg(feature = "mod-hfst")]
pub mod hfst;

// [spec:drt:req:module.features]
/// The `jq` module: `jq`, which runs a jq filter over JSON.
#[cfg(feature = "mod-jq")]
pub mod jq;

// [spec:drt:req:module.features]
/// The `speech` module: text to speech. `normalize` and `phon` prepare text,
/// and `tts` synthesizes it into audio.
#[cfg(feature = "mod-speech")]
pub mod speech;

// [spec:drt:req:module.features]
/// The `ssml` module: `strip`, which removes SSML tags from text.
#[cfg(feature = "mod-ssml")]
pub mod ssml;

/// A boxed future of one [`PipelineValue`].
pub type PipelineValueFut = Pin<Box<dyn Future<Output = Result<PipelineValue, Error>> + Send>>;

// [spec:drt:def:pipeline.handle.envelope]
/// An event on a channel between a pipeline's stages. Every event but
/// Close belongs to one input, which the [`Envelope`] carrying it names.
#[derive(Debug, Clone)]
pub enum PipelineEvent {
    /// A value of the input.
    Value(PipelineValue),
    /// The input failed. The pipeline stays alive for the inputs after it.
    Error(Error),
    /// The input has no more values.
    Finish,
    /// "Stop the work you're doing for this input." Drop the work in flight
    /// for it and any of its values still to come, forward downstream, and
    /// carry on with the next input. The pipeline stays alive — distinct from
    /// Close, which tears it down.
    Cancel,
    /// Tears the pipeline down: each stage passes it on and ends. It belongs
    /// to no input. A [`PipelineHandle`](crate::ast::PipelineHandle) sends it
    /// when dropped.
    Close,
}

// [spec:drt:def:pipeline.handle.envelope]
/// Which input of a pipeline handle an event belongs to. A handle numbers its
/// inputs from 1, in the order it is given them; Close belongs to none, and
/// carries 0.
pub type InputId = u64;

// [spec:drt:def:pipeline.handle.envelope]
/// An event on its way through a pipeline, with the input it belongs to.
/// Every stage passes an input's id on with whatever it makes of the input,
/// so the handle can tell inputs' events apart however they overlap.
#[derive(Debug, Clone)]
pub struct Envelope {
    /// The input the event belongs to; 0 for a Close.
    pub input: InputId,
    /// The event.
    pub event: PipelineEvent,
}

impl Envelope {
    /// The Close event, which belongs to no input.
    pub fn close() -> Envelope {
        Envelope {
            input: 0,
            event: PipelineEvent::Close,
        }
    }
}

/// The sending end of the broadcast channel out of a stage, or into the
/// pipeline. Each stage that takes the stage's output subscribes to it.
pub type PipelineValueTx = Sender<Envelope>;
/// The receiving end of the broadcast channel into a stage. A receiver that
/// falls more than the channel's capacity behind loses events, and its next
/// read fails.
pub type PipelineValueRx = Receiver<Envelope>;

/// Why a stage stopped working on an input before the work was done.
pub enum Interrupt {
    /// A Cancel came for the input. It waits among the events read ahead, for
    /// the stage to pass on in its turn.
    Cancelled,
    /// A Close came. The stage passes it on and ends.
    Closed,
}

// [spec:drt:def:pipeline.handle.stage]
/// The events a stage reads: its channel, and the events it read ahead while
/// it worked on an input, in the order they came.
pub struct Inbox {
    rx: PipelineValueRx,
    ahead: std::collections::VecDeque<Envelope>,
}

impl Inbox {
    /// Reads from `rx`, with nothing read ahead yet.
    pub fn new(rx: PipelineValueRx) -> Inbox {
        Inbox {
            rx,
            ahead: std::collections::VecDeque::new(),
        }
    }

    /// The next event: the first read ahead, or else the channel's next.
    pub async fn next(&mut self) -> Result<Envelope, Error> {
        match self.ahead.pop_front() {
            Some(envelope) => Ok(envelope),
            None => self.rx.recv().await.map_err(Error::wrap),
        }
    }

    // [spec:drt:req:pipeline.handle.cancel]
    /// Whether `input` was cancelled among the events read ahead: its values
    /// still to come are to be dropped.
    pub fn cancelled(&self, input: InputId) -> bool {
        self.ahead
            .iter()
            .any(|e| e.input == input && matches!(e.event, PipelineEvent::Cancel))
    }

    // [spec:drt:req:pipeline.handle.cancel]
    /// Runs `work` for `input`, reading the channel meanwhile. Stops `work`,
    /// dropping it, at a Cancel for `input` or at a Close.
    pub async fn watch<F: Future>(
        &mut self,
        input: InputId,
        work: F,
    ) -> Result<Result<F::Output, Interrupt>, Error> {
        tokio::pin!(work);
        loop {
            tokio::select! {
                output = &mut work => return Ok(Ok(output)),
                next = self.rx.recv() => {
                    let next = next.map_err(Error::wrap)?;
                    let interrupt = match next.event {
                        PipelineEvent::Close => Some(Interrupt::Closed),
                        PipelineEvent::Cancel if next.input == input => Some(Interrupt::Cancelled),
                        _ => None,
                    };
                    self.ahead.push_back(next);
                    if let Some(interrupt) = interrupt {
                        return Ok(Err(interrupt));
                    }
                }
            }
        }
    }
}

/// Owned interleaved floating-point audio produced by a pipeline stage.
#[derive(Debug, Clone)]
pub struct AudioBuffer {
    /// The samples, a frame at a time: one sample per channel, in channel
    /// order.
    pub samples: Vec<f32>,
    /// Frames per second, in hertz.
    pub sample_rate: u32,
    /// The number of channels: the samples in each frame.
    pub channels: u16,
    /// Optional word ranges expressed as sample indices into `samples`.
    pub word_timings: Vec<AudioWordTiming>,
}

/// A word and its half-open sample range in an [`AudioBuffer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioWordTiming {
    /// The word.
    pub word: String,
    /// The index in [`AudioBuffer::samples`] of the word's first sample.
    pub start_sample: usize,
    /// The index in [`AudioBuffer::samples`] just past the word's last sample.
    pub end_sample: usize,
}

impl AudioBuffer {
    /// Encodes the audio as a WAV file of 32-bit float samples, without the
    /// word timings. Fails if `sample_rate` or `channels` is zero, if
    /// `samples` does not hold whole frames, or if the samples are too many
    /// for a WAV file.
    pub fn to_wav_bytes(&self) -> std::io::Result<Vec<u8>> {
        use std::io::{Error as IoError, ErrorKind, Write};

        if self.sample_rate == 0 {
            return Err(IoError::new(
                ErrorKind::InvalidInput,
                "audio sample rate must be non-zero",
            ));
        }
        if self.channels == 0 {
            return Err(IoError::new(
                ErrorKind::InvalidInput,
                "audio channel count must be non-zero",
            ));
        }
        if self.samples.len() % self.channels as usize != 0 {
            return Err(IoError::new(
                ErrorKind::InvalidInput,
                "audio samples must contain complete channel frames",
            ));
        }

        let data_size = self
            .samples
            .len()
            .checked_mul(std::mem::size_of::<f32>())
            .and_then(|size| u32::try_from(size).ok())
            .ok_or_else(|| {
                IoError::new(ErrorKind::InvalidInput, "audio data exceeds WAV limits")
            })?;
        let block_align = self
            .channels
            .checked_mul(std::mem::size_of::<f32>() as u16)
            .ok_or_else(|| IoError::new(ErrorKind::InvalidInput, "invalid WAV block alignment"))?;
        let byte_rate = self
            .sample_rate
            .checked_mul(block_align as u32)
            .ok_or_else(|| IoError::new(ErrorKind::InvalidInput, "invalid WAV byte rate"))?;
        let file_size = 36_u32.checked_add(data_size).ok_or_else(|| {
            IoError::new(ErrorKind::InvalidInput, "audio data exceeds WAV limits")
        })?;
        let mut output = Vec::with_capacity(44 + data_size as usize);

        output.write_all(b"RIFF")?;
        output.write_all(&file_size.to_le_bytes())?;
        output.write_all(b"WAVE")?;
        output.write_all(b"fmt ")?;
        output.write_all(&16_u32.to_le_bytes())?;
        output.write_all(&3_u16.to_le_bytes())?;
        output.write_all(&self.channels.to_le_bytes())?;
        output.write_all(&self.sample_rate.to_le_bytes())?;
        output.write_all(&byte_rate.to_le_bytes())?;
        output.write_all(&block_align.to_le_bytes())?;
        output.write_all(&32_u16.to_le_bytes())?;
        output.write_all(b"data")?;
        output.write_all(&data_size.to_le_bytes())?;
        for sample in &self.samples {
            output.write_all(&sample.to_le_bytes())?;
        }

        Ok(output)
    }
}

/// A single value flowing through a pipeline. Multiplicity is expressed via
/// [`PipelineValues`] at the return-type level (see
/// [`CommandRunner::forward`]), not via dedicated array variants.
#[derive(Debug, Clone)]
pub enum PipelineValue {
    /// Text.
    String(String),
    /// Raw bytes, such as a WAV file.
    Bytes(Vec<u8>),
    /// A JSON value, such as the errors `divvun::suggest` finds.
    Json(serde_json::Value),
    /// Audio, as `speech::tts` gives it when its config asks for raw audio.
    Audio(AudioBuffer),
}

/// Ordered sequence of values produced by a single `forward()` call. A length-1
/// `PipelineValues` is the common case (single in, single out); longer sequences
/// express batch producers (e.g. sentence splitting).
#[derive(Debug, Clone, Default)]
pub struct PipelineValues(pub Vec<PipelineValue>);

impl IntoIterator for PipelineValues {
    type Item = PipelineValue;
    type IntoIter = std::vec::IntoIter<PipelineValue>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl Display for PipelineEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PipelineEvent::Value(x) => write!(f, "{:#}", x)?,
            PipelineEvent::Error(x) => write!(f, "Error: {:#}", x)?,
            PipelineEvent::Finish => write!(f, "Finish")?,
            PipelineEvent::Cancel => write!(f, "Cancel")?,
            PipelineEvent::Close => write!(f, "Close")?,
        }
        Ok(())
    }
}

impl Display for PipelineValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if f.alternate() {
            match self {
                PipelineValue::String(x) => write!(f, "{}", x),
                PipelineValue::Bytes(x) => write!(f, "<<{} bytes>>", x.len()),
                PipelineValue::Json(x) => {
                    write!(f, "{}", serde_json::to_string_pretty(&x).unwrap())
                }
                PipelineValue::Audio(x) => write!(
                    f,
                    "<<{} audio samples, {} Hz, {} channel(s)>>",
                    x.samples.len(),
                    x.sample_rate,
                    x.channels
                ),
            }
        } else {
            match self {
                PipelineValue::String(x) => write!(f, "{}", x),
                PipelineValue::Bytes(x) => write!(f, "<<{} bytes>>", x.len()),
                PipelineValue::Json(x) => write!(f, "{}", serde_json::to_string(&x).unwrap()),
                PipelineValue::Audio(x) => write!(
                    f,
                    "<<{} audio samples, {} Hz, {} channel(s)>>",
                    x.samples.len(),
                    x.sample_rate,
                    x.channels
                ),
            }
        }
    }
}

// [spec:drt:def:module.error]
/// Where an error lies: a file of the bundle, and a JSON path within it,
/// rather than byte offsets. Either may be empty.
#[derive(Clone, Debug, Default)]
pub struct ErrorLocation {
    /// File name (e.g., "pipeline.json", "config.json")
    pub file: String,
    /// JSON path (e.g., "/commands/tok/args/model_path")
    pub path: String,
}

impl std::fmt::Display for ErrorLocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.file.is_empty() && self.path.is_empty() {
            Ok(())
        } else if self.path.is_empty() {
            write!(f, " at {}", self.file)
        } else {
            write!(f, " at {}:{}", self.file, self.path)
        }
    }
}

// [spec:drt:def:module.error]
/// What an [`Error`] says: a message of its own, or another error's.
#[derive(Clone, Debug)]
pub enum ErrorKind {
    /// A message, from [`Error::msg`].
    Msg(String),
    /// Another error, from [`Error::wrap`], shared so the error can be cloned.
    Wrapped(Arc<dyn std::error::Error + Send + Sync>),
}

// [spec:drt:def:module.error]
/// An error with where in the bundle it lies, if that is known.
#[derive(Clone, Debug)]
pub struct Error {
    kind: ErrorKind,
    location: ErrorLocation,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.kind {
            ErrorKind::Msg(s) => write!(f, "{}", s),
            ErrorKind::Wrapped(e) => write!(f, "{}", e),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.kind {
            ErrorKind::Msg(_) => None,
            ErrorKind::Wrapped(e) => e.source(),
        }
    }
}

// [spec:drt:def:module.error]
impl miette::Diagnostic for Error {
    fn help<'a>(&'a self) -> Option<Box<dyn std::fmt::Display + 'a>> {
        if self.location.file.is_empty() && self.location.path.is_empty() {
            None
        } else if self.location.path.is_empty() {
            Some(Box::new(format!("at {}", self.location.file)))
        } else {
            Some(Box::new(format!(
                "at {}:{}",
                self.location.file, self.location.path
            )))
        }
    }
}

impl Error {
    /// Makes an error of `msg`, with no location.
    pub fn msg(msg: impl Into<String>) -> Self {
        Error {
            kind: ErrorKind::Msg(msg.into()),
            location: ErrorLocation::default(),
        }
    }

    /// Sets the file the error lies in.
    pub fn at_file(mut self, file: impl Into<String>) -> Self {
        self.location.file = file.into();
        self
    }

    /// Sets the JSON path within the file the error lies at.
    pub fn at_path(mut self, path: impl Into<String>) -> Self {
        self.location.path = path.into();
        self
    }

    /// Sets the file and the JSON path within it the error lies at.
    pub fn at(mut self, file: impl Into<String>, path: impl Into<String>) -> Self {
        self.location.file = file.into();
        self.location.path = path.into();
        self
    }

    // [spec:drt:req:module.error.location+1]
    // [spec:drt:req:module.error.asset-location]
    /// Anchor an error raised while building a command at that command's entry
    /// in the pipeline definition, so the reader is told *which* step of the
    /// pipeline failed and not just that something did. An error located in
    /// another file, such as one of the command's assets, is left where it
    /// is: a JSON path names a place in `pipeline.json`, not in the asset.
    pub fn in_command(mut self, key: &str) -> Self {
        if self.location.file.is_empty() {
            self.location.file = "pipeline.json".to_string();
        }
        if self.location.file == "pipeline.json" {
            self.location.path = format!("/commands/{key}{}", self.location.path);
        }
        self
    }

    /// Makes an error of `err`, with no location.
    pub fn wrap<E: std::error::Error + Send + Sync + 'static>(err: E) -> Self {
        Error {
            kind: ErrorKind::Wrapped(Arc::new(err)),
            location: ErrorLocation::default(),
        }
    }
}

// [spec:drt:sem:module.forward]
impl PipelineValue {
    /// Takes the text out. Fails if the value is not a
    /// [`String`](PipelineValue::String); nothing is converted.
    pub fn try_into_string(self) -> Result<String, Error> {
        match self {
            PipelineValue::String(x) => Ok(x),
            _ => Err(Error::msg("Could not convert input to string")),
        }
    }

    /// Takes the bytes out. Fails if the value is not
    /// [`Bytes`](PipelineValue::Bytes); nothing is converted.
    pub fn try_into_bytes(self) -> Result<Vec<u8>, Error> {
        match self {
            PipelineValue::Bytes(x) => Ok(x),
            _ => Err(Error::msg("Could not convert input to bytes")),
        }
    }

    /// Takes the JSON value out. Fails if the value is not
    /// [`Json`](PipelineValue::Json); nothing is converted.
    pub fn try_into_json(self) -> Result<serde_json::Value, Error> {
        match self {
            PipelineValue::Json(x) => Ok(x),
            _ => Err(Error::msg("Could not convert input to json")),
        }
    }

    /// Takes the audio out. Fails if the value is not
    /// [`Audio`](PipelineValue::Audio); nothing is converted.
    pub fn try_into_audio(self) -> Result<AudioBuffer, Error> {
        match self {
            PipelineValue::Audio(x) => Ok(x),
            _ => Err(Error::msg("Could not convert input to audio")),
        }
    }
}

impl From<String> for PipelineValue {
    fn from(value: String) -> Self {
        PipelineValue::String(value)
    }
}

impl From<Vec<u8>> for PipelineValue {
    fn from(value: Vec<u8>) -> Self {
        PipelineValue::Bytes(value)
    }
}

impl From<serde_json::Value> for PipelineValue {
    fn from(value: serde_json::Value) -> Self {
        PipelineValue::Json(value)
    }
}

impl From<AudioBuffer> for PipelineValue {
    fn from(value: AudioBuffer) -> Self {
        PipelineValue::Audio(value)
    }
}

// --- Convenience conversions so a `forward` impl can keep writing
//     `Ok(x.into())` for a single output, regardless of x's underlying type.
impl From<PipelineValue> for PipelineValues {
    fn from(v: PipelineValue) -> Self {
        PipelineValues(vec![v])
    }
}

impl From<String> for PipelineValues {
    fn from(s: String) -> Self {
        PipelineValues(vec![PipelineValue::String(s)])
    }
}

impl From<Vec<u8>> for PipelineValues {
    fn from(b: Vec<u8>) -> Self {
        PipelineValues(vec![PipelineValue::Bytes(b)])
    }
}

impl From<serde_json::Value> for PipelineValues {
    fn from(v: serde_json::Value) -> Self {
        PipelineValues(vec![PipelineValue::Json(v)])
    }
}

impl From<AudioBuffer> for PipelineValues {
    fn from(audio: AudioBuffer) -> Self {
        PipelineValues(vec![PipelineValue::Audio(audio)])
    }
}

impl From<Vec<String>> for PipelineValues {
    fn from(v: Vec<String>) -> Self {
        PipelineValues(v.into_iter().map(PipelineValue::String).collect())
    }
}

impl From<Vec<PipelineValue>> for PipelineValues {
    fn from(v: Vec<PipelineValue>) -> Self {
        PipelineValues(v)
    }
}

// [spec:drt:def:bundle]
/// Where a [`Context`] reads its bundle from.
pub enum DataRef {
    /// A bundle archive (`.drb`) file on the host.
    #[cfg(feature = "fs")]
    BoxFile(Box<BoxFileReader>),
    /// A bundle's directory on the host, holding `pipeline.json` and an
    /// `assets` directory.
    #[cfg(feature = "fs")]
    Path(PathBuf),
    /// A bundle archive held in memory, as
    /// [`Bundle::from_bytes`](crate::bundle::Bundle::from_bytes) reads one.
    Memory(Arc<MemoryBundle>),
}

// [spec:drt:req:bundle.memory]
/// A bundle's box archive held in memory. Its members are read in place,
/// so it must store them uncompressed, as `divvun-runtime bundle` does.
pub struct MemoryBundle {
    /// Tells the bundle's assets apart from another's in the process-wide
    /// asset caches, which key them by [`Context::file_identity`].
    id: u64,
    files: divvun_fst::vfs::bytes::Filesystem,
}

impl MemoryBundle {
    // [spec:drt:req:bundle.memory]
    /// Opens the box archive `bytes`. Fails if they are not one; a member
    /// stored compressed fails only when it is read.
    pub fn new(bytes: Vec<u8>) -> Result<MemoryBundle, Error> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let files = divvun_fst::vfs::bytes::Filesystem::from_box(bytes)
            .map_err(|e| Error::wrap(e).at_file("bundle"))?;
        Ok(MemoryBundle {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            files,
        })
    }

    // [spec:drt:req:bundle.assets.read]
    /// The member at `path`, or `None` if the archive has none there.
    fn get(&self, path: &Path) -> Result<Option<divvun_fst::vfs::Bytes>, Error> {
        let display = || path.display().to_string();
        match self.files.open_file(path) {
            Ok(file) => file
                .contents()
                .map(Some)
                .map_err(|e| Error::wrap(e).at_file(display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::wrap(e).at_file(display())),
        }
    }

    // [spec:drt:req:bundle.assets.read]
    fn read(&self, path: &Path) -> Result<divvun_fst::vfs::Bytes, Error> {
        self.get(path)?.ok_or_else(|| {
            Error::msg("not found in the bundle").at_file(path.display().to_string())
        })
    }
}

/// The bytes of an asset, read where they lie: a memory map of a file on
/// the host, or a window onto a bundle held in memory.
pub enum AssetBytes {
    /// A memory map of a file on the host, or of a member of a bundle
    /// archive file.
    #[cfg(feature = "fs")]
    Mapped(Segment),
    /// A window onto a bundle held in memory.
    Memory(divvun_fst::vfs::Bytes),
}

/// A borrow of [`AssetBytes`].
pub enum AssetSlice<'a> {
    /// A borrow of a memory map.
    #[cfg(feature = "fs")]
    Mapped(MappedSlice<'a>),
    /// A borrow of a bundle held in memory.
    Memory(&'a [u8]),
}

impl AssetBytes {
    /// Borrows the bytes. Fails only for a memory map whose range lies past
    /// the end of the file it maps, as when the file shrank after mapping.
    pub fn as_slice(&self) -> Result<AssetSlice<'_>, Error> {
        match self {
            #[cfg(feature = "fs")]
            AssetBytes::Mapped(segment) => segment
                .as_slice()
                .map(AssetSlice::Mapped)
                .map_err(Error::wrap),
            AssetBytes::Memory(bytes) => Ok(AssetSlice::Memory(bytes)),
        }
    }
}

impl Deref for AssetSlice<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            #[cfg(feature = "fs")]
            AssetSlice::Mapped(slice) => slice,
            AssetSlice::Memory(bytes) => bytes,
        }
    }
}

impl AsRef<[u8]> for AssetSlice<'_> {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

/// What [`Context::load_fst`] can load: a transducer that reads from every
/// kind of bundle this build can open.
#[cfg(feature = "fs")]
pub(crate) trait FstLoader:
    divvun_fst::transducer::TransducerLoader<std::fs::File>
    + divvun_fst::transducer::TransducerLoader<divvun_fst::vfs::boxf::File>
    + divvun_fst::transducer::TransducerLoader<divvun_fst::vfs::bytes::File>
{
}

#[cfg(feature = "fs")]
impl<T> FstLoader for T where
    T: divvun_fst::transducer::TransducerLoader<std::fs::File>
        + divvun_fst::transducer::TransducerLoader<divvun_fst::vfs::boxf::File>
        + divvun_fst::transducer::TransducerLoader<divvun_fst::vfs::bytes::File>
{
}

/// What [`Context::load_fst`] can load: a transducer that reads from every
/// kind of bundle this build can open.
#[cfg(not(feature = "fs"))]
pub(crate) trait FstLoader:
    divvun_fst::transducer::TransducerLoader<divvun_fst::vfs::bytes::File>
{
}

#[cfg(not(feature = "fs"))]
impl<T> FstLoader for T where
    T: divvun_fst::transducer::TransducerLoader<divvun_fst::vfs::bytes::File>
{
}

// [spec:drt:def:bundle.context]
// [spec:drt:def:bundle.assets]
/// A bundle as its commands see it: its pipeline definitions and its assets,
/// wherever the bundle lies.
///
/// A command names an asset by its path among the bundle's assets: under
/// the `assets` directory of a bundle read from a directory, or from the
/// root of a bundle archive. A dev pipeline may also name a file by a path
/// that starts with `@`, relative to [`base_path`](Self::base_path); any
/// other pipeline fails to load it.
pub struct Context {
    pub(crate) data: DataRef,
    /// Whether the pipeline being run is a dev pipeline, which may load
    /// files by `@` paths.
    pub dev: bool,
    /// The directory `@` paths are relative to: the bundle's own directory,
    /// where its `pipeline.ts` lies, for a bundle read from one. `None` for
    /// an archive, where `@` paths fail.
    pub base_path: Option<PathBuf>,
}

impl Context {
    // [spec:drt:req:bundle.load]
    // [spec:drt:req:bundle.path-errors]
    /// Reads and parses the bundle's `pipeline.json`. Fails if it is missing,
    /// is a directory, or does not describe a bundle's pipelines.
    pub async fn load_pipeline_bundle(&self) -> Result<PipelineBundle, Error> {
        let bundle: PipelineBundle = match &self.data {
            DataRef::Memory(bundle) => {
                let bytes = bundle.read(Path::new("pipeline.json"))?;
                let json: serde_json::Value = serde_json::from_slice(&bytes)
                    .map_err(|e| Error::wrap(e).at_file("pipeline.json"))?;
                PipelineBundle::from_json(json)
                    .map_err(|e| Error::wrap(e).at_file("pipeline.json"))?
            }
            #[cfg(feature = "fs")]
            DataRef::BoxFile(bf) => {
                let record = bf
                    .find(
                        &BoxPath::new("pipeline.json")
                            .map_err(|e| Error::wrap(e).at_file("pipeline.json"))?,
                    )
                    .map_err(|e| Error::wrap(e).at_file("pipeline.json"))?
                    .as_file()
                    .ok_or_else(|| Error::msg("Not a file").at_file("pipeline.json"))?;
                let json: serde_json::Value = if record.compression == Compression::Stored {
                    let m = bf
                        .memory_map(&record)
                        .map_err(|e| Error::wrap(e).at_file("pipeline.json"))?;
                    serde_json::from_slice(
                        &m.as_slice()
                            .map_err(|e| Error::wrap(e).at_file("pipeline.json"))?,
                    )
                    .map_err(|e| Error::wrap(e).at_file("pipeline.json"))?
                } else {
                    let mut buf = Vec::with_capacity(record.decompressed_length as _);
                    let mut reader = bf
                        .read_bytes(record)
                        .await
                        .map_err(|e| Error::wrap(e).at_file("pipeline.json"))?;
                    reader
                        .read_to_end(&mut buf)
                        .await
                        .map_err(|e| Error::wrap(e).at_file("pipeline.json"))?;
                    serde_json::from_slice(&buf)
                        .map_err(|e| Error::wrap(e).at_file("pipeline.json"))?
                };
                PipelineBundle::from_json(json)
                    .map_err(|e| Error::wrap(e).at_file("pipeline.json"))?
            }
            #[cfg(feature = "fs")]
            DataRef::Path(p) => {
                let p = p.join("pipeline.json");
                let contents = tokio::fs::read(&p)
                    .await
                    .map_err(|e| Error::wrap(e).at_file(p.display().to_string()))?;
                let json: serde_json::Value = serde_json::from_slice(&contents)
                    .map_err(|e| Error::wrap(e).at_file(p.display().to_string()))?;
                PipelineBundle::from_json(json)
                    .map_err(|e| Error::wrap(e).at_file(p.display().to_string()))?
            }
        };

        Ok(bundle)
    }

    // [spec:drt:req:bundle.load]
    /// Loads the bundle's default pipeline, giving each command whose
    /// definition has no `kind` the [`kind`](CommandDef::kind) its command
    /// registered. Fails if `pipeline.json` cannot be read or its default
    /// pipeline is not among its pipelines.
    pub async fn load_pipeline_definition(&self) -> Result<PipelineDefinition, Error> {
        let bundle = self.load_pipeline_bundle().await?;
        self.enrich_pipeline(
            bundle
                .get_pipeline(None)
                .ok_or_else(|| Error::msg("No default pipeline found").at_file("pipeline.json"))?
                .clone(),
        )
    }

    // [spec:drt:req:bundle.load]
    /// Loads the pipeline `name`, as
    /// [`load_pipeline_definition`](Self::load_pipeline_definition) loads
    /// the default one. Fails if the bundle has no pipeline of that name.
    pub async fn load_pipeline_definition_named(
        &self,
        name: &str,
    ) -> Result<PipelineDefinition, Error> {
        let bundle = self.load_pipeline_bundle().await?;
        self.enrich_pipeline(
            bundle
                .get_pipeline(Some(name))
                .ok_or_else(|| {
                    Error::msg(format!("Pipeline '{}' not found", name)).at_file("pipeline.json")
                })?
                .clone(),
        )
    }

    // [spec:drt:req:bundle.load]
    fn enrich_pipeline(
        &self,
        mut pipeline: PipelineDefinition,
    ) -> Result<PipelineDefinition, Error> {
        let module_map = get_modules()
            .iter()
            .map(|x| x.commands.iter().map(|cmd| ((x.name, cmd.name), cmd)))
            .flatten()
            .collect::<HashMap<_, _>>();

        // Enrich commands with metadata from CommandDefs
        for (_key, command) in pipeline.commands.iter_mut() {
            // If kind is not set in JSON, copy from CommandDef
            if command.kind.is_none() {
                if let Some(cmd_def) =
                    module_map.get(&(command.module.as_str(), command.command.as_str()))
                {
                    if let Some(kind) = cmd_def.kind {
                        command.kind = Some(kind.to_string());
                    }
                }
            }
        }

        Ok(pipeline)
    }

    // [spec:drt:def:bundle.assets]
    // [spec:drt:req:bundle.assets.dev-paths]
    fn resolve_path(&self, path: &str) -> Result<PathBuf, Error> {
        if path.starts_with('@') {
            // @ prefix - only allowed in dev mode
            if !self.dev {
                return Err(
                    Error::msg("@ prefix paths are only allowed in dev pipelines").at_file(path),
                );
            }
            // Drop the @ and resolve relative to pipeline.ts location
            let relative_path = &path[1..];
            let base = self
                .base_path
                .as_ref()
                .ok_or_else(|| Error::msg("base_path not set for dev context"))?;
            Ok(base.join(relative_path))
        } else {
            // Regular path - loads from assets/
            match &self.data {
                DataRef::Memory(_) => Ok(PathBuf::from(path)),
                #[cfg(feature = "fs")]
                DataRef::BoxFile(_) => Ok(PathBuf::from(path)),
                #[cfg(feature = "fs")]
                DataRef::Path(p) => Ok(p.join("assets").join(path)),
            }
        }
    }

    // [spec:drt:sem:bundle.assets.identity]
    /// A process-wide identity for the file `path` resolves to, stable across
    /// `Context` instances over the same bundle or directory. Filesystem paths
    /// include length and mtime so an edited model reads as a different file.
    pub(crate) fn file_identity(&self, path: &str) -> Result<String, Error> {
        let resolved = self.resolve_path(path)?;
        match &self.data {
            DataRef::Memory(bundle) => Ok(format!("mem:{}:{}", bundle.id, resolved.display())),
            #[cfg(feature = "fs")]
            DataRef::BoxFile(bf) if !path.starts_with('@') => Ok(format!(
                "box:{}:{}",
                bf.path().display(),
                resolved.display()
            )),
            #[cfg(feature = "fs")]
            _ => {
                let meta = std::fs::metadata(&resolved)
                    .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string()))?;
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                Ok(format!(
                    "fs:{}:{}:{}",
                    resolved.display(),
                    meta.len(),
                    mtime
                ))
            }
        }
    }

    /// Load a divvun-fst model from either the ordinary assets directory or
    /// directly from records in a bundle. The returned transducer owns its
    /// mappings, so the temporary synchronous bundle reader can be dropped.
    pub(crate) fn load_fst<T: FstLoader>(&self, path: impl AsRef<Path>) -> Result<T, Error> {
        let path_str = path
            .as_ref()
            .to_str()
            .ok_or_else(|| Error::msg("Invalid path"))?;
        let resolved = self.resolve_path(path_str)?;

        match &self.data {
            DataRef::Memory(bundle) => T::from_path(&bundle.files, &resolved)
                .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string())),
            #[cfg(feature = "fs")]
            DataRef::BoxFile(bf) if !path_str.starts_with('@') => {
                let reader = box_format::sync::BoxReader::open(bf.path())
                    .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string()))?;
                let fs = divvun_fst::vfs::boxf::Filesystem::new(&reader);
                T::from_path(&fs, &resolved)
                    .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string()))
            }
            #[cfg(feature = "fs")]
            _ => T::from_path(&divvun_fst::vfs::Fs, &resolved)
                .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string())),
        }
    }

    // [spec:drt:req:bundle.assets.read]
    // [spec:drt:req:bundle.path-errors]
    /// Reads the whole of the asset at `path`. Fails if there is none, if it
    /// is a directory, or if `path` is not valid UTF-8.
    pub async fn load_file(&self, path: impl AsRef<Path>) -> Result<Vec<u8>, Error> {
        let path_str = path
            .as_ref()
            .to_str()
            .ok_or_else(|| Error::msg("Invalid path"))?;
        let resolved = self.resolve_path(path_str)?;

        match &self.data {
            DataRef::Memory(bundle) => Ok(bundle.read(&resolved)?.to_vec()),
            #[cfg(feature = "fs")]
            DataRef::BoxFile(bf) => {
                tracing::debug!("Loading file from box file: {}", resolved.display());
                let record = bf
                    .find(
                        &BoxPath::new(&resolved)
                            .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string()))?,
                    )
                    .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string()))?
                    .as_file()
                    .ok_or_else(|| {
                        Error::msg("Not a file").at_file(resolved.display().to_string())
                    })?;
                let mut reader = bf
                    .read_bytes(record)
                    .await
                    .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string()))?;
                let mut buf = Vec::new();
                reader
                    .read_to_end(&mut buf)
                    .await
                    .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string()))?;
                Ok(buf)
            }
            #[cfg(feature = "fs")]
            DataRef::Path(_) => {
                tracing::debug!("Loading file from path: {}", resolved.display());
                tokio::fs::read(&resolved)
                    .await
                    .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string()))
            }
        }
    }

    // [spec:drt:req:bundle.assets.read]
    /// Reads the whole of the asset at `path`, or gives `None` if there is
    /// none. Fails if it cannot be read, or if `path` is not valid UTF-8.
    pub async fn load_file_optional(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<Option<Vec<u8>>, Error> {
        let path_str = path
            .as_ref()
            .to_str()
            .ok_or_else(|| Error::msg("Invalid path"))?;
        let resolved = self.resolve_path(path_str)?;

        match &self.data {
            DataRef::Memory(bundle) => Ok(bundle.get(&resolved)?.map(|bytes| bytes.to_vec())),
            #[cfg(feature = "fs")]
            DataRef::BoxFile(bf) if !path_str.starts_with('@') => {
                let bpath = BoxPath::new(&resolved)
                    .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string()))?;
                let Some(index) = bf.metadata().index(&bpath) else {
                    return Ok(None);
                };
                let record = bf
                    .metadata()
                    .record(index)
                    .and_then(|record| record.as_file())
                    .ok_or_else(|| {
                        Error::msg("Not a file").at_file(resolved.display().to_string())
                    })?;
                let mut reader = bf
                    .read_bytes(record)
                    .await
                    .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string()))?;
                let mut buf = Vec::new();
                reader
                    .read_to_end(&mut buf)
                    .await
                    .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string()))?;
                Ok(Some(buf))
            }
            #[cfg(feature = "fs")]
            _ => match tokio::fs::read(&resolved).await {
                Ok(contents) => Ok(Some(contents)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(Error::wrap(e).at_file(resolved.display().to_string())),
            },
        }
    }

    // [spec:drt:req:bundle.assets.glob]
    // [spec:drt:req:bundle.path-errors]
    /// Reads every asset whose path matches `pattern`, each with its path, in
    /// no particular order. `pattern` takes no `@` prefix.
    ///
    /// In a bundle archive, `pattern` may hold one `*`, which matches any run
    /// of characters, `/` included, and the paths given are the archive's.
    /// In a bundle's directory, `pattern` is a glob pattern under `assets`,
    /// and the paths given are the files' paths on the host; it fails if the
    /// directory's path is not UTF-8, which a glob pattern must be.
    pub async fn load_files_glob(&self, pattern: &str) -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
        match &self.data {
            DataRef::Memory(bundle) => {
                let mut files = Vec::new();
                for path in bundle
                    .files
                    .paths()
                    .filter(|path| glob_match(pattern, path))
                {
                    let path = PathBuf::from(path);
                    let contents = bundle.read(&path)?.to_vec();
                    files.push((path, contents));
                }
                Ok(files)
            }
            #[cfg(feature = "fs")]
            DataRef::BoxFile(bf) => {
                // For box files, we need to iterate through entries and match the pattern
                let mut files = Vec::new();
                for entry in bf.metadata().iter() {
                    let path_str = entry.path.to_string();
                    if glob_match(pattern, &path_str) {
                        if let Some(file_record) = entry.record.as_file() {
                            let mut reader = bf
                                .read_bytes(file_record)
                                .await
                                .map_err(|e| Error::wrap(e).at_file(&path_str))?;
                            let mut buf = Vec::new();
                            reader
                                .read_to_end(&mut buf)
                                .await
                                .map_err(|e| Error::wrap(e).at_file(&path_str))?;
                            files.push((PathBuf::from(path_str), buf));
                        }
                    }
                }
                Ok(files)
            }
            #[cfg(feature = "fs")]
            DataRef::Path(p) => {
                // For regular paths, use filesystem globbing
                let assets_dir = p.join("assets");
                let full_pattern = assets_dir.join(pattern);
                let mut files = Vec::new();

                let full_pattern = full_pattern.to_str().ok_or_else(|| {
                    Error::msg("a glob cannot match in a directory whose path is not UTF-8")
                        .at_file(assets_dir.display().to_string())
                })?;
                for entry in
                    glob::glob(full_pattern).map_err(|e| Error::wrap(e).at_file(pattern))?
                {
                    let path = entry.map_err(Error::wrap)?;
                    if path.is_file() {
                        let contents = tokio::fs::read(&path)
                            .await
                            .map_err(|e| Error::wrap(e).at_file(path.display().to_string()))?;
                        files.push((path, contents));
                    }
                }
                Ok(files)
            }
        }
    }

    // [spec:drt:req:bundle.assets.read]
    /// The bytes of the asset at `path`, without copying them: memory-mapped
    /// from a file, or read in place from a bundle held in memory.
    pub async fn memory_map_file(&self, path: impl AsRef<Path>) -> Result<AssetBytes, Error> {
        let path_str = path
            .as_ref()
            .to_str()
            .ok_or_else(|| Error::msg("Invalid path"))?;
        let resolved = self.resolve_path(path_str)?;
        match &self.data {
            DataRef::Memory(bundle) => Ok(AssetBytes::Memory(bundle.read(&resolved)?)),
            #[cfg(feature = "fs")]
            DataRef::BoxFile(bf) if !path_str.starts_with('@') => {
                let path_display = resolved.display().to_string();
                tracing::debug!("Memory mapping file from box: {}", resolved.display());
                let bpath =
                    BoxPath::new(&resolved).map_err(|e| Error::wrap(e).at_file(&path_display))?;
                let node = bf
                    .find(&bpath)
                    .map_err(|e| Error::wrap(e).at_file(&path_display))?;
                let node = node
                    .as_file()
                    .ok_or_else(|| Error::msg("Not a file").at_file(&path_display))?;

                bf.memory_map(node)
                    .map(AssetBytes::Mapped)
                    .map_err(|e| Error::wrap(e).at_file(&path_display))
            }
            #[cfg(feature = "fs")]
            _ => {
                tracing::debug!("Memory mapping file: {}", resolved.display());
                let full_path_clone = resolved.clone();
                crate::util::spawn_blocking(move || {
                    // SAFETY: the runtime only reads assets, and a model is
                    // not rewritten while a pipeline that loaded it runs.
                    let mmap =
                        unsafe { MemoryMappedFile::open_ro(&full_path_clone) }.map_err(|e| {
                            Error::wrap(e).at_file(full_path_clone.display().to_string())
                        })?;
                    let mmap = Arc::new(mmap);
                    let len = mmap.len();
                    Segment::new(mmap, 0, len)
                        .map(AssetBytes::Mapped)
                        .map_err(|e| Error::wrap(e).at_file(full_path_clone.display().to_string()))
                })
                .await
                .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string()))?
            }
        }
    }
}

// [spec:drt:def:module]
/// A module of commands, such as `hfst`, as [`get_modules`] lists it.
#[derive(Debug, Clone, Copy)]
pub struct Module {
    /// The module's name, which a pipeline's commands give as their `module`.
    pub name: &'static str,
    /// The module's commands, in no particular order.
    pub commands: &'static [CommandDef],
}

impl Display for Module {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Module: ")?;
        f.write_str(self.name)?;
        f.write_str("\n")?;
        for command in self.commands {
            f.write_str("  ")?;
            f.write_str(command.name)?;
            f.write_char('\n')?;
        }
        Ok(())
    }
}

// [spec:drt:req:module.init]
/// Builds a command from its bundle's [`Context`] and the arguments its
/// pipeline definition gives it, by name. `#[rt_command]` makes one of the
/// command type's `new`.
pub type InitFn = fn(
    Arc<Context>,
    HashMap<String, ast::Arg>,
) -> Pin<
    Box<dyn Future<Output = Result<Arc<dyn CommandRunner + Send + Sync>, Error>> + Send>,
>;

// [spec:drt:def:module.command]
/// A command as its module registers it: what it takes and gives, and how
/// to build it. `#[rt_command]` makes one for each command type, and
/// [`get_modules`] gathers them; [`ts`](crate::ts) writes the TypeScript API
/// pipelines are written in from them.
#[derive(Debug, Clone)]
pub struct CommandDef {
    /// The command's name in its module, such as `tokenize`.
    pub name: &'static str,
    /// The name of the module the command belongs to.
    pub module: &'static str,
    /// The types of value the command takes as input.
    pub input: &'static [Ty],
    /// The arguments the command takes in its pipeline definition.
    pub args: &'static [Arg],
    /// The assets the command declares it needs from its bundle.
    pub assets: &'static [AssetDep],
    /// Builds the command.
    pub init: InitFn,
    /// The type of value the command gives.
    pub returns: Ty,
    /// The format of the command's output, for tools that show it: `cg3`
    /// for a CG-3 stream, `audio` for speech. Loading a pipeline copies it
    /// onto each command whose definition has none.
    pub kind: Option<&'static str>,
    /// The name of the `#[rt_struct]` type the command's JSON output has,
    /// such as `GrammarOutput`.
    pub schema: Option<&'static str>,
    /// The name of the `#[rt_struct]` type of the configuration the command
    /// reads, if it reads one: its entry in the configuration a pipeline is
    /// created with, which [`CommandRunner::forward`] is given.
    pub config: Option<&'static str>,
    /// The command type's shape, whose doc comments document the command
    /// and its arguments in the TypeScript API.
    pub shape: Option<&'static facet::Shape>,
    /// The shape of the [`config`](Self::config) type, which the playground
    /// lists the fields of.
    pub config_shape: Option<&'static facet::Shape>,
}

// [spec:drt:def:module.arg]
/// An argument a command takes in its pipeline definition.
#[derive(Debug, Clone)]
pub struct Arg {
    /// The argument's name.
    pub name: &'static str,
    /// The type of the argument's value.
    pub ty: Ty,
    /// Whether a pipeline may leave the argument out.
    pub optional: bool,
}

// [spec:drt:def:module.struct]
/// A type commands take or give, registered with `#[rt_struct]` so the
/// TypeScript API declares an interface for it. [`get_structs`] lists them.
#[derive(Debug, Clone)]
pub struct StructDef {
    /// The type's name, which the interface takes.
    pub name: &'static str,
    /// The name of the module whose TypeScript file declares the interface.
    pub module: &'static str,
    /// The type's fields.
    pub fields: &'static [StructField],
    /// The type's shape, whose doc comments document the interface.
    pub shape: Option<&'static facet::Shape>,
}

// [spec:drt:def:module.struct]
/// A field of a [`StructDef`].
#[derive(Debug, Clone)]
pub struct StructField {
    /// The field's name.
    pub name: &'static str,
    /// The field's TypeScript type, such as `string` or `number[]`.
    pub ty: &'static str,
    /// Whether the field may be left out: it is an `Option`, or has
    /// `#[serde(default)]`.
    pub optional: bool,
}

/// An asset a command declares it needs, in the `assets` of its
/// `#[rt_command]`.
#[derive(Debug, Clone)]
pub enum AssetDep {
    /// A file the command needs, by path: `required("file.json")`.
    Required(&'static str),
    /// Files the command needs, by a pattern their paths match:
    /// `required(r"pattern")`.
    RequiredRegex(&'static str),
    /// A file the command uses if it is there, by path:
    /// `optional("file.json")`.
    Optional(&'static str),
    /// Files the command uses if they are there, by a pattern their paths
    /// match: `optional(r"pattern")`.
    OptionalRegex(&'static str),
}

// [spec:drt:def:module.ty]
/// The type of a command's input, output or argument. A pipeline's JSON
/// and the TypeScript API name it by [`as_dr_type`](Self::as_dr_type).
#[derive(Debug, Clone)]
pub enum Ty {
    /// The path of an asset of the bundle, as a string: `path`.
    Path,
    /// Text: `string`.
    String,
    /// A JSON value: `json`.
    Json,
    /// Raw bytes: `bytes`.
    Bytes,
    /// An integer: `int`.
    Int,
    /// A list of strings: `[string]`.
    ArrayString,
    /// A list of byte strings: `[bytes]`.
    ArrayBytes,
    /// A map of strings to asset paths: `{path}`.
    MapPath,
    /// A map of strings to strings: `{string}`.
    MapString,
    /// A map of strings to byte strings: `{bytes}`.
    MapBytes,
    /// A type registered with `#[rt_struct]`, by its name.
    Struct(&'static str),
    /// Any of several types, named by their names joined with ` | `.
    Union(Vec<Ty>),
}

// [spec:drt:syn:module.ty.tag]
impl FromStr for Ty {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.starts_with('[') && s.ends_with(']') {
            let inner = Ty::from_str(&s[1..s.len() - 1])?;
            return if matches!(inner, Ty::String) {
                Ok(Ty::ArrayString)
            } else if matches!(inner, Ty::Bytes) {
                Ok(Ty::ArrayBytes)
            } else {
                Err(())
            };
        }

        if s.starts_with("{") && s.ends_with("}") {
            let inner = Ty::from_str(&s[1..s.len() - 1])?;
            return if matches!(inner, Ty::Path) {
                Ok(Ty::MapPath)
            } else if matches!(inner, Ty::String) {
                Ok(Ty::MapString)
            } else if matches!(inner, Ty::Bytes) {
                Ok(Ty::MapBytes)
            } else {
                Err(())
            };
        }

        match s {
            "path" => Ok(Ty::Path),
            "string" => Ok(Ty::String),
            "json" => Ok(Ty::Json),
            "bytes" => Ok(Ty::Bytes),
            "int" => Ok(Ty::Int),
            _ => Err(()),
        }
    }
}

impl Ty {
    // [spec:drt:def:module.ty]
    /// The type's name in a pipeline's JSON, such as `string`, `[string]` or
    /// `{path}`. [`FromStr`] reads every one of these names back but those
    /// of structs and unions.
    pub fn as_dr_type(&self) -> Cow<'static, str> {
        match self {
            Ty::Path => "path".into(),
            Ty::String => "string".into(),
            Ty::Json => "json".into(),
            Ty::Bytes => "bytes".into(),
            Ty::Int => "int".into(),
            Ty::ArrayString => "[string]".into(),
            Ty::ArrayBytes => "[bytes]".into(),
            Ty::MapPath => "{path}".into(),
            Ty::MapString => "{string}".into(),
            Ty::MapBytes => "{bytes}".into(),
            Ty::Struct(name) => Cow::Owned(name.to_string()),
            Ty::Union(types) => {
                let type_strs: Vec<_> = types.iter().map(|t| t.as_dr_type()).collect();
                Cow::Owned(type_strs.join(" | "))
            }
        }
    }
}

// [spec:drt:req:module.register]
inventory::collect!(&'static CommandDef);
inventory::collect!(&'static StructDef);

// [spec:drt:def:module]
static MODULES: Lazy<Vec<Module>> = Lazy::new(|| {
    let mut modules_map: HashMap<&str, Vec<&CommandDef>> = HashMap::new();

    // Group commands by module
    for command_def in inventory::iter::<&CommandDef>() {
        modules_map
            .entry(command_def.module)
            .or_insert_with(Vec::new)
            .push(command_def);
    }

    // Convert to Module structs
    let mut modules = Vec::new();
    for (module_name, command_defs) in modules_map {
        // Convert Vec<&CommandDef> to &'static [CommandDef]
        let commands: Vec<CommandDef> = command_defs.into_iter().cloned().collect();
        let commands_slice = Box::leak(commands.into_boxed_slice());

        modules.push(Module {
            name: module_name,
            commands: commands_slice,
        });
    }

    modules.sort_by(|a, b| a.name.cmp(b.name));
    modules
});

// [spec:drt:def:module]
/// Every module of commands in this build, sorted by name, gathered on the
/// first call from the commands `#[rt_command]` registered.
pub fn get_modules() -> &'static Vec<Module> {
    &*MODULES
}

// [spec:drt:def:module.struct]
/// Every type registered with `#[rt_struct]` in this build, in no particular
/// order.
pub fn get_structs() -> impl Iterator<Item = &'static StructDef> {
    inventory::iter::<&StructDef>().copied()
}

// [spec:drt:req:pipeline.config.tap]
/// What a stage does with a value once its [`TapFn`] has seen it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TapOutput {
    /// Sends the value on.
    #[default]
    Continue,
    /// Holds the value back, with the values after it from the same call of
    /// [`CommandRunner::forward`]. The input's stream goes on to its end.
    Stop,
}

// [spec:drt:req:pipeline.config.tap]
/// A callback that sees each value a stage gives before the stage sends it
/// on, given to
/// [`Bundle::create_with_tap`](crate::bundle::Bundle::create_with_tap). It
/// is called with the stage's key in the pipeline definition, the stage's
/// command and the event, and its [`TapOutput`] says whether the value goes
/// on. Only stages that keep the default
/// [`CommandRunner::forward_stream`] call it.
pub type TapFn = dyn Fn(&str, &Command, &PipelineEvent) -> Pin<Box<dyn Future<Output = TapOutput> + Send>>
    + Send
    + Sync;

/// A [`TapFn`] together with the stage it is given to.
#[derive(Clone)]
pub struct Tap {
    /// The stage's key in the pipeline definition.
    pub key: Arc<str>,
    /// The stage's command, as the pipeline definition gives it.
    pub command: Arc<Command>,
    /// The callback.
    pub tap: Arc<TapFn>,
}

// [spec:drt:sem:module.forward]
/// A built command, which a pipeline runs as one of its stages.
///
/// A command implements [`forward`](Self::forward), which turns one value
/// into the values it gives, and [`name`](Self::name). The default
/// [`forward_stream`](Self::forward_stream) runs `forward` as a stage; a
/// command that gives its values over time overrides it, as `debug::trickle`
/// does.
#[async_trait]
pub trait CommandRunner: Any
where
    Self: 'static,
{
    /// Runs the command on one value, and gives the values it makes of it.
    /// `config` is the command's entry, by its key, in the configuration the
    /// pipeline was created with, or `null` if there is none. An error fails
    /// the value's input, and the stage carries on with the next. The
    /// default gives `input` back unchanged.
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, Error> {
        Ok(input.into())
    }

    // [spec:drt:def:pipeline.handle.stage]
    // [spec:drt:sem:pipeline.handle.failure]
    // [spec:drt:req:pipeline.handle.cancel]
    // [spec:drt:req:pipeline.config]
    // [spec:drt:req:pipeline.config.tap]
    /// Spawns the task that runs the command as a stage. It reads events from
    /// `input_rx`, runs [`forward`](Self::forward) on each value with
    /// `config`, and sends what it gives to `output`, each value past `tap`
    /// first. Every other event goes on as it came. A Cancel for an input
    /// stops the work in flight for it and drops its values still to come; a
    /// Close is passed on and ends the task.
    ///
    /// The task fails if `input_rx` falls behind or closes, or if `output`
    /// has no receivers left.
    fn forward_stream(
        self: Arc<Self>,
        input_rx: PipelineValueRx,
        output: PipelineValueTx,
        tap: Option<Tap>,
        config: Arc<serde_json::Value>,
    ) -> JoinHandle<Result<(), Error>>
    where
        Self: Send + Sync + 'static,
    {
        let this = self.clone();
        let name = self.name().to_string();
        tokio::spawn(async move {
            tracing::debug!("{name}: forward_stream task started");
            let mut inbox = Inbox::new(input_rx);
            loop {
                let Envelope { input, event } = inbox.next().await?;
                match event {
                    PipelineEvent::Value(value) => {
                        if inbox.cancelled(input) {
                            tracing::debug!("{name}: input {input} was cancelled before its turn");
                            continue;
                        }
                        tracing::debug!("{name}: received input {input}, forwarding");
                        let work = this.clone().forward(value, config.clone());
                        let outputs = match inbox.watch(input, work).await? {
                            Ok(Ok(outputs)) => {
                                tracing::debug!(
                                    "{name}: forward produced {} value(s)",
                                    outputs.0.len()
                                );
                                outputs
                            }
                            Ok(Err(e)) => {
                                tracing::error!("{name}: forward error: {e:?}");
                                output
                                    .send(Envelope {
                                        input,
                                        event: PipelineEvent::Error(e),
                                    })
                                    .map_err(Error::wrap)?;
                                continue;
                            }
                            Err(Interrupt::Cancelled) => {
                                tracing::debug!("{name}: input {input} cancelled mid-forward");
                                continue;
                            }
                            Err(Interrupt::Closed) => {
                                output.send(Envelope::close()).map_err(Error::wrap)?;
                                break;
                            }
                        };

                        for value in outputs {
                            let event = PipelineEvent::Value(value);
                            if let Some(tap) = &tap {
                                let tap_output = (tap.tap)(&tap.key, &tap.command, &event).await;
                                if let TapOutput::Stop = tap_output {
                                    break;
                                }
                            }
                            output
                                .send(Envelope { input, event })
                                .map_err(Error::wrap)?;
                        }
                    }
                    PipelineEvent::Close => {
                        tracing::debug!("{name}: received Close");
                        output.send(Envelope::close()).map_err(Error::wrap)?;
                        break;
                    }
                    // Finish, Cancel and an upstream Error end this input
                    // downstream too.
                    event => {
                        tracing::trace!("{name}: passing on {event} for input {input}");
                        output
                            .send(Envelope { input, event })
                            .map_err(Error::wrap)?;
                    }
                }
            }
            Ok(())
        })
    }

    /// The command's name, `module::command`, for logs.
    fn name(&self) -> &'static str;
}

#[cfg(test)]
mod context_tests {
    use super::*;

    #[test]
    fn audio_buffer_serializes_as_float_wav() {
        let audio = AudioBuffer {
            samples: vec![-0.5, 0.25],
            sample_rate: 22_050,
            channels: 1,
            word_timings: vec![AudioWordTiming {
                word: "test".into(),
                start_sample: 0,
                end_sample: 2,
            }],
        };
        let wav = audio.to_wav_bytes().unwrap();
        let mut reader = hound::WavReader::new(std::io::Cursor::new(wav)).unwrap();

        assert_eq!(reader.spec().sample_rate, 22_050);
        assert_eq!(reader.spec().channels, 1);
        assert_eq!(reader.spec().bits_per_sample, 32);
        assert_eq!(reader.spec().sample_format, hound::SampleFormat::Float);
        assert_eq!(
            reader
                .samples::<f32>()
                .collect::<Result<Vec<_>, _>>()
                .unwrap(),
            audio.samples
        );
    }

    // [spec:drt:def:bundle.assets/test]
    // [spec:drt:req:bundle.assets.dev-paths/test]
    // [spec:drt:req:bundle.assets.read/test]
    #[cfg(feature = "fs")]
    #[tokio::test]
    async fn memory_map_file_resolves_asset_and_dev_paths() {
        let temp = tempfile::tempdir().unwrap();
        let assets = temp.path().join("assets");
        std::fs::create_dir(&assets).unwrap();
        std::fs::write(assets.join("model.bin"), b"asset model").unwrap();
        std::fs::write(temp.path().join("dev-model.bin"), b"dev model").unwrap();

        let context = Context {
            data: DataRef::Path(temp.path().to_path_buf()),
            dev: true,
            base_path: Some(temp.path().to_path_buf()),
        };

        let asset = context.memory_map_file("model.bin").await.unwrap();
        assert_eq!(&*asset.as_slice().unwrap(), b"asset model");

        let dev = context.memory_map_file("@dev-model.bin").await.unwrap();
        assert_eq!(&*dev.as_slice().unwrap(), b"dev model");

        assert_eq!(
            context.load_file_optional("model.bin").await.unwrap(),
            Some(b"asset model".to_vec())
        );
        assert_eq!(
            context.load_file_optional("@dev-model.bin").await.unwrap(),
            Some(b"dev model".to_vec())
        );
        assert_eq!(
            context.load_file_optional("missing.bin").await.unwrap(),
            None
        );
    }
}
