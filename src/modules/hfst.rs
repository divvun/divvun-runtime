use std::{borrow::Cow, collections::HashMap, sync::Arc};

use async_trait::async_trait;
use divvun_runtime_macros::rt_command;

use std::path::Path;

use hfst::hfst_flag_diacritics::FdOperation;
use hfst::hfst_input_stream::HfstInputStream;
use hfst::hfst_transducer::AnyTransducer;
use hfst::pmatch::PmatchContainer;
use hfst::pmatch_core::PmatchCore;
use hfst::pmatch_tokenize::{
    OutputFormat, TokenizeInputSettings, TokenizeSettings, process_input_stream,
};

use crate::ast;
use crate::util::asset_cache::{AssetCache, cache_get_or_load, cache_peek};
use crate::util::worker::Worker;

use super::{AssetBytes, CommandRunner, Context, PipelineValue, PipelineValues};

// [spec:drt:req:hfst.lookup]
// [spec:drt:req:divvun.blanktag.model-errors]
// [spec:drt:req:speech.phon.models-errors]
/// Load an optimized-lookup transducer for morphological lookup. The loaded
/// machine is immutable and `Sync`: lookups take `&self` and keep their scratch
/// in a run state created per call, so one loaded transducer serves any number
/// of concurrent callers without a lock.
pub(crate) async fn load_lookup(
    context: &Context,
    path: impl AsRef<Path>,
) -> Result<Arc<AnyTransducer>, crate::modules::Error> {
    let label = path.as_ref().display().to_string();
    let identity = context.file_identity(&label)?;
    if let Some(shared) = cache_peek(&LOOKUP_CACHE, &identity) {
        tracing::debug!("lookup transducer shared from cache: {label}");
        return Ok(shared);
    }
    let mapped = context.memory_map_file(path).await?;
    cache_get_or_load(&LOOKUP_CACHE, identity, || {
        let bytes = mapped.as_slice().map_err(|e| {
            crate::modules::Error::msg(format!("failed to map transducer {label}: {e}"))
        })?;
        let mut input = std::io::Cursor::new(bytes);
        let mut stream = HfstInputStream::read_from(&mut input).map_err(|e| {
            crate::modules::Error::msg(format!("failed to open transducer {label}: {e}"))
        })?;
        let transducer = stream.read().map_err(|e| {
            crate::modules::Error::msg(format!("failed to read transducer {label}: {e}"))
        })?;
        match &transducer {
            AnyTransducer::OlW(_) | AnyTransducer::OlU(_) => {}
            _ => {
                return Err(crate::modules::Error::msg(format!(
                    "transducer {label} is not an optimized-lookup transducer"
                )));
            }
        }
        tracing::debug!("loaded lookup transducer: {label}");
        Ok(Arc::new(transducer))
    })
}

/// Process-wide cache of loaded lookup transducers, sibling of [`CORE_CACHE`]
/// with the same key and lifetime rules.
static LOOKUP_CACHE: std::sync::LazyLock<AssetCache<AnyTransducer>> =
    std::sync::LazyLock::new(Default::default);

// [spec:drt:req:hfst.lookup]
/// Flag-diacritic-aware lookup. Returns one output string per result path,
/// keeping only the non-diacritic symbols (`is_diacritic == false`) or only the
/// flag-diacritic symbols (`is_diacritic == true`). Mirrors the old FFI
/// wrapper's `lookup_fd(input, -1, 10.0)` + `FdOperation::is_diacritic` filter.
pub(crate) fn lookup_tags(
    transducer: &AnyTransducer,
    input: &str,
    is_diacritic: bool,
) -> Vec<String> {
    let paths = match transducer {
        AnyTransducer::OlW(t) => t.lookup_fd_string(input, -1, 10.0),
        AnyTransducer::OlU(t) => t.lookup_fd_string(input, -1, 10.0),
        _ => return Vec::new(),
    };
    let Ok(paths) = paths else {
        return Vec::new();
    };
    paths
        .into_iter()
        .map(|path| {
            path.second
                .iter()
                .filter(|sym| FdOperation::is_diacritic(sym.as_str()) == is_diacritic)
                .map(|sym| sym.as_str())
                .collect::<String>()
        })
        .collect()
}

// [spec:drt:sem:hfst.tokenize]
/// The giellacg tokenizer settings divvun-runtime uses — mirrors the C++
/// `hfst-tokenize --giella-cg` `init_settings()` the old FFI wrapper hard-coded.
fn giellacg_settings() -> TokenizeSettings {
    TokenizeSettings {
        output_format: OutputFormat::giellacg,
        print_weights: true,
        print_all: true,
        dedupe: true,
        max_weight_classes: i32::MAX,
        tokenize_multichar: false,
        ..TokenizeSettings::default()
    }
}

// [spec:drt:req:hfst.tokenize.model]
/// Load a pmatch (`.pmhfst`) tokenizer archive. What comes back is the core:
/// everything fixed at load, `Send + Sync`, and shareable by `Arc` across any
/// number of concurrent runs. Nothing can tokenize with it until a run state is
/// made from it — see [`tokenizer_run_state`].
fn load_tokenizer_core(
    mapped: AssetBytes,
    label: &str,
) -> Result<Arc<PmatchCore>, crate::modules::Error> {
    let bytes = mapped
        .as_slice()
        .map_err(|e| crate::modules::Error::msg(format!("failed to map tokenizer {label}: {e}")))?;
    let mut stream = std::io::Cursor::new(bytes);
    let core = PmatchCore::from_stream(&mut stream).map_err(|e| {
        crate::modules::Error::msg(format!("failed to load tokenizer {label}: {e}"))
    })?;
    Ok(Arc::new(core))
}

// [spec:drt:req:hfst.tokenize.model]
/// Process-wide cache of loaded tokenizer cores, keyed by
/// [`Context::file_identity`]. A `Context`-level cache would miss the point:
/// every pipeline handle owns its own `Context` over the same bundle, so
/// without this each handle paid a full core load (+244 MiB, ~125 ms) for the
/// same model. Weak entries: a core lives exactly as long as some pipeline
/// uses it.
static CORE_CACHE: std::sync::LazyLock<AssetCache<PmatchCore>> =
    std::sync::LazyLock::new(Default::default);

// [spec:drt:sem:hfst.tokenize]
/// A run state over an already-loaded tokenizer core, with single-codepoint
/// tokenization (i.e. `tokenize_multichar == false`). Cheap: it allocates only
/// this run's scratch — the tables stay in the shared core. The state carries
/// the line counter the giellacg output format numbers cohorts with, so one
/// state belongs to one running pipeline, not to one call.
fn tokenizer_run_state(core: Arc<PmatchCore>) -> PmatchContainer {
    let mut container = PmatchContainer::from_core(core);
    container.set_verbose(false);
    container.set_single_codepoint_tokenization(true);
    container
}

// [spec:drt:sem:hfst.tokenize]
/// Tokenize a single input string into CG3 (giellacg) output. Drives the same
/// `process_input_0delim` path the C++ wrapper used (newline-delimited
/// `match_and_print`, `<STREAMCMD:FLUSH>` on NUL).
fn run_tokenizer(
    container: &mut PmatchContainer,
    settings: &TokenizeSettings,
    input: &str,
) -> String {
    let input_settings = TokenizeInputSettings {
        superblanks: false,
        verbose: false,
        ..TokenizeInputSettings::default()
    };
    let mut output: Vec<u8> = Vec::new();
    let mut msg = std::io::sink();
    let mut reader = std::io::Cursor::new(input.as_bytes());
    process_input_stream(
        container,
        &mut reader,
        &mut output,
        &mut msg,
        settings,
        &input_settings,
    );
    String::from_utf8_lossy(&output).into_owned()
}

// [spec:drt:sem:hfst.tokenize]
/// Tokenizes and analyses text with an HFST pmatch tokenizer, and outputs the
/// result as a CG3 stream: a cohort for each token, with every analysis the
/// tokenizer gives it and its weight, in the format of
/// `hfst-tokenize --giella-cg`.
///
/// In builds with the `mod-ssml` feature, input that starts with `<speak`
/// (after any whitespace) is read as SSML. Each run of text is tokenized on
/// its own, and its readings are tagged with the settings of the `<prosody>`,
/// `<voice>`, `<lang>`, `<emphasis>`, `<say-as>` and `<phoneme>` elements
/// around it, as `<DRT-NAME:value>` tags such as `<DRT-PROSODY-RATE:fast>`. A
/// `<break>` adds `<DRT-BREAK-AFTER:ms>` to the readings of the last cohort
/// before it, or, when no cohort comes before it, `<DRT-BREAK-BEFORE:ms>` to
/// those of the first cohort after it, the milliseconds taken from its
/// `time`, else its `strength`, else 500. When the document has no cohort at
/// all, its breaks' pauses, added up, end the stream as a line of their own,
/// `<DRT-BREAK:ms>`. A `<sub>` is tokenized as its `alias` in place of its
/// content.
/// `cg3.sentences` turns these tags into instructions for `speech.tts`.
///
/// `model_path` names the tokenizer, a `.pmhfst` file in the bundle's assets.
#[derive(facet::Facet)]
pub struct Tokenize {
    #[facet(opaque)]
    _context: Arc<Context>,
    /// The loaded archive, held apart from the run state that walks it. This
    /// instance's worker thread holds a clone; handing out further clones is
    /// all it takes to run more tokenizers off this one load.
    #[facet(opaque)]
    core: Arc<PmatchCore>,
    #[facet(opaque)]
    worker: Worker<String, String>,
}

// [spec:drt:req:hfst.tokenize.model]
#[rt_command(
    module = "hfst",
    name = "tokenize",
    output = "String",
    kind = "cg3",
    args = [model_path = "Path"]
)]
impl Tokenize {
    /// Builds the command from its `model_path` argument, loading the
    /// tokenizer or sharing one already loaded from the same file, and starts
    /// the worker thread it runs on. Fails if the argument is missing or the
    /// file is not a tokenizer that loads.
    pub async fn new(
        context: Arc<Context>,
        mut kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, crate::modules::Error> {
        tracing::debug!("Creating tokenize");
        let model_path = kwargs
            .remove("model_path")
            .and_then(|x| x.value)
            .and_then(|x| x.try_as_string())
            .ok_or_else(|| {
                crate::modules::Error::msg("model_path missing")
                    .at("pipeline.json", "/args/model_path")
            })?;
        let identity = context.file_identity(&model_path)?;
        let core = match cache_peek(&CORE_CACHE, &identity) {
            Some(core) => {
                tracing::debug!("hfst tokenizer core shared from cache: {model_path}");
                core
            }
            None => {
                let mapped_model = context.memory_map_file(&model_path).await?;

                // Loading on the pipeline's own thread, rather than on the
                // worker below, is what lets a bad archive fail this call: the
                // old code could only panic the detached worker, leaving a
                // pipeline that hung on its first input. The single-flight
                // lookup runs inside the same blocking task, so a racing
                // constructor waits there for the first load instead of
                // repeating it.
                let label = model_path.clone();
                crate::util::spawn_blocking(move || {
                    cache_get_or_load(&CORE_CACHE, identity, || {
                        let core = load_tokenizer_core(mapped_model, &label)?;
                        tracing::debug!("loaded hfst tokenizer core: {label}");
                        Ok(core)
                    })
                })
                .await
                .map_err(|e| {
                    crate::modules::Error::msg(format!("tokenizer load task failed: {e}"))
                        .at("pipeline.json", "/args/model_path")
                })??
            }
        };

        // One run state per pipeline instance, not per call: the giellacg
        // output numbers cohorts from a line counter the state carries, so a
        // fresh state per input would restart the numbering mid-document.
        let worker_core = Arc::clone(&core);
        let worker = Worker::spawn("hfst::tokenize", move || {
            let settings = giellacg_settings();
            let mut container = tokenizer_run_state(worker_core);

            move |input: String| run_tokenizer(&mut container, &settings, &input)
        })
        .map_err(crate::modules::Error::wrap)?;

        Ok(Arc::new(Self {
            _context: context,
            core,
            worker,
        }) as _)
    }
}

// [spec:drt:req:hfst.tokenize.ssml.tags]
#[cfg(feature = "mod-ssml")]
#[derive(Clone, Debug, Default)]
struct SsmlFrame {
    // Effective overrides at this scope. None = inherit / unset.
    // Strings hold the SSML wire form (e.g. "fast", "+20Hz") so we
    // can round-trip them verbatim into CG3 tag values.
    prosody_rate: Option<String>,
    prosody_pitch: Option<String>,
    prosody_volume: Option<String>,
    prosody_range: Option<String>,
    prosody_contour: Option<String>,
    prosody_duration: Option<String>,
    voice_name: Option<String>,
    voice_gender: Option<String>,
    voice_age: Option<u8>,
    voice_variant: Option<u32>,
    voice_lang: Option<String>,
    lang: Option<String>,
    emphasis: Option<String>,
    say_as: Option<String>,
    say_as_format: Option<String>,
    say_as_detail: Option<String>,
    phoneme_ph: Option<String>,
    phoneme_alphabet: Option<String>,
    suppress: bool,
}

// [spec:drt:req:hfst.tokenize.ssml+1]
// [spec:drt:req:hfst.tokenize.ssml.tags]
// [spec:drt:req:hfst.tokenize.ssml.sub]
// [spec:drt:req:hfst.tokenize.ssml.break]
// [spec:drt:req:hfst.tokenize.ssml.leading-break]
// [spec:drt:req:hfst.tokenize.ssml.breaks-only]
// [spec:drt:req:speech.tts.ssml.breaks-only]
// [spec:drt:req:module.blocking-errors]
#[cfg(feature = "mod-ssml")]
impl Tokenize {
    async fn forward_ssml(
        self: Arc<Self>,
        input: String,
    ) -> Result<PipelineValues, crate::modules::Error> {
        use ssml_parser::ParserEvent;
        use ssml_parser::elements::ParsedElement;

        let events: Vec<ParserEvent> =
            crate::util::spawn_blocking_for("hfst::tokenize", move || {
                ssml_parser::parse_ssml(&input)
                    .map(|s| s.event_iter().collect::<Vec<_>>())
                    .map_err(|e| crate::modules::Error::msg(e.to_string()))
            })
            .await??;

        let mut fragments: Vec<String> = Vec::new();
        let mut pending_break_ms: u32 = 0;
        let mut stack: Vec<SsmlFrame> = vec![SsmlFrame::default()];

        for event in events {
            match event {
                ParserEvent::Text(s) => {
                    let frame = stack.last().unwrap().clone();
                    if frame.suppress {
                        continue;
                    }
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let fragment = self.tokenize_one(trimmed.to_string(), &frame).await?;
                    push_run(&mut fragments, &mut pending_break_ms, fragment);
                }
                ParserEvent::Empty(ParsedElement::Break(attrs)) => {
                    pending_break_ms = pending_break_ms.saturating_add(break_ms(&attrs));
                }
                ParserEvent::Open(elem) => {
                    let parent = stack.last().unwrap().clone();
                    let mut frame = parent.clone();

                    match &elem {
                        ParsedElement::Prosody(attrs) => {
                            if let Some(v) = attrs.rate.as_ref() {
                                frame.prosody_rate = Some(v.to_string());
                            }
                            if let Some(v) = attrs.pitch.as_ref() {
                                frame.prosody_pitch = Some(v.to_string());
                            }
                            if let Some(v) = attrs.volume.as_ref() {
                                frame.prosody_volume = Some(v.to_string());
                            }
                            if let Some(v) = attrs.range.as_ref() {
                                frame.prosody_range = Some(v.to_string());
                            }
                            if let Some(v) = attrs.contour.as_ref() {
                                frame.prosody_contour = Some(v.to_string());
                            }
                            if let Some(v) = attrs.duration.as_ref() {
                                frame.prosody_duration = Some(v.to_string());
                            }
                        }
                        ParsedElement::Voice(attrs) => {
                            if !attrs.name.is_empty() {
                                frame.voice_name = Some(attrs.name.join(","));
                            }
                            if let Some(g) = attrs.gender {
                                frame.voice_gender = Some(g.to_string());
                            }
                            if let Some(a) = attrs.age {
                                frame.voice_age = Some(a);
                            }
                            if let Some(v) = attrs.variant {
                                frame.voice_variant = Some(v.get() as u32);
                            }
                            if !attrs.languages.is_empty() {
                                let joined = attrs
                                    .languages
                                    .iter()
                                    .map(|p| p.to_string())
                                    .collect::<Vec<_>>()
                                    .join(",");
                                frame.voice_lang = Some(joined);
                            }
                        }
                        ParsedElement::Lang(attrs) => {
                            frame.lang = Some(attrs.lang.clone());
                        }
                        ParsedElement::Emphasis(attrs) => {
                            if let Some(level) = attrs.level {
                                frame.emphasis = Some(level.to_string());
                            }
                        }
                        ParsedElement::SayAs(attrs) => {
                            frame.say_as = Some(attrs.interpret_as.clone());
                            if let Some(f) = attrs.format.as_ref() {
                                frame.say_as_format = Some(f.clone());
                            }
                            if let Some(d) = attrs.detail.as_ref() {
                                frame.say_as_detail = Some(d.clone());
                            }
                        }
                        ParsedElement::Phoneme(attrs) => {
                            frame.phoneme_ph = Some(attrs.ph.clone());
                            if let Some(a) = attrs.alphabet.as_ref() {
                                frame.phoneme_alphabet = Some(a.to_string());
                            }
                        }
                        ParsedElement::Sub(attrs) => {
                            // The alias is spoken in place of the inner text. Tokenize
                            // the alias now (under the *parent* scope's overrides),
                            // then suppress the inner text events until Close.
                            if !parent.suppress {
                                let trimmed = attrs.alias.trim();
                                if !trimmed.is_empty() {
                                    let fragment =
                                        self.tokenize_one(trimmed.to_string(), &parent).await?;
                                    push_run(&mut fragments, &mut pending_break_ms, fragment);
                                }
                            }
                            frame.suppress = true;
                        }
                        _ => {}
                    }

                    stack.push(frame);
                }
                ParserEvent::Close(_) => {
                    if stack.len() > 1 {
                        stack.pop();
                    }
                }
                _ => {}
            }
        }

        if pending_break_ms > 0 {
            match fragments.iter().rposition(|f| has_cohort(f)) {
                Some(last) => {
                    fragments[last] = inject_break_after_tag(&fragments[last], pending_break_ms);
                }
                None => fragments.push(format!("<DRT-BREAK:{pending_break_ms}>\n")),
            }
        }

        Ok(fragments.concat().into())
    }

    async fn tokenize_one(
        &self,
        text: String,
        frame: &SsmlFrame,
    ) -> Result<String, crate::modules::Error> {
        let fragment = self
            .worker
            .call(text)
            .await
            .map_err(|e| crate::modules::Error::msg(format!("hfst::tokenize: {e}")))?;
        Ok(inject_opts_tags(&fragment, frame))
    }
}

// [spec:drt:sem:hfst.tokenize]
// [spec:drt:req:hfst.tokenize.ssml+1]
#[async_trait]
impl CommandRunner for Tokenize {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;

        #[cfg(feature = "mod-ssml")]
        if input.trim_start().starts_with("<speak") {
            return self.forward_ssml(input).await;
        }

        let output = self
            .worker
            .call(input)
            .await
            .map_err(|e| crate::modules::Error::msg(format!("hfst::tokenize: {e}")))?;

        Ok(output.into())
    }

    fn name(&self) -> &'static str {
        "hfst::tokenize"
    }
}

// [spec:drt:req:hfst.tokenize.ssml.break]
#[cfg(feature = "mod-ssml")]
const DEFAULT_BREAK_MS: u32 = 500;

// [spec:drt:req:hfst.tokenize.ssml.break]
/// SSML 1.1 §3.2.3 strength → ms. `medium` is anchored to an ordinary
/// inter-sentence pause; the scale walks outward monotonically from there.
#[cfg(feature = "mod-ssml")]
fn strength_to_ms(s: ssml_parser::elements::Strength) -> u32 {
    use ssml_parser::elements::Strength;
    match s {
        Strength::No => 0,
        Strength::ExtraWeak => 100,
        Strength::Weak => 250,
        Strength::Medium => 500,
        Strength::Strong => 1000,
        Strength::ExtraStrong => 1500,
    }
}

// [spec:drt:req:hfst.tokenize.ssml.break]
#[cfg(feature = "mod-ssml")]
fn break_ms(attrs: &ssml_parser::elements::BreakAttributes) -> u32 {
    // SSML 1.1 §3.2.3: when both `time` and `strength` are present, time
    // governs duration; strength's other prosodic changes we don't model.
    if let Some(td) = &attrs.time {
        return td.duration().as_millis().min(u32::MAX as u128) as u32;
    }
    if let Some(s) = attrs.strength {
        return strength_to_ms(s);
    }
    DEFAULT_BREAK_MS
}

// [spec:drt:req:hfst.tokenize.ssml.escape]
/// Percent-encode characters that would break CG3 tag tokenisation
/// (whitespace, `<`, `>`) or our OPTS-prefix encoding (`;`, `=`, `\x1F`).
/// `%` is encoded too for round-trip integrity. Everything else passes through.
#[cfg(feature = "mod-ssml")]
fn encode_tag_value(s: &str) -> Cow<'_, str> {
    let needs = s.bytes().any(|b| {
        matches!(
            b,
            b' ' | b'\t' | b'\n' | b'\r' | b'<' | b'>' | b';' | b'=' | b'%' | 0x1F
        )
    });
    if !needs {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len() + 8);
    for b in s.bytes() {
        match b {
            b' ' | b'\t' | b'\n' | b'\r' | b'<' | b'>' | b';' | b'=' | b'%' | 0x1F => {
                out.push('%');
                out.push_str(&format!("{:02X}", b));
            }
            _ => out.push(b as char),
        }
    }
    Cow::Owned(out)
}

// [spec:drt:req:hfst.tokenize.ssml.tags]
// [spec:drt:req:hfst.tokenize.ssml.escape]
/// Build the space-prefixed tag string for the overrides in `frame`. Empty
/// when no fields are set. The tag names mirror the SSML element/attr names
/// (uppercased, hyphen-joined).
#[cfg(feature = "mod-ssml")]
fn append_drt_tag(tags: &mut String, name: &str, value: &str) {
    tags.push_str(" <DRT-");
    tags.push_str(name);
    tags.push(':');
    tags.push_str(&encode_tag_value(value));
    tags.push('>');
}

// [spec:drt:req:hfst.tokenize.ssml.tags]
#[cfg(feature = "mod-ssml")]
fn format_opts_tags(frame: &SsmlFrame) -> String {
    let mut tags = String::new();
    if let Some(v) = frame.prosody_rate.as_ref() {
        append_drt_tag(&mut tags, "PROSODY-RATE", v);
    }
    if let Some(v) = frame.prosody_pitch.as_ref() {
        append_drt_tag(&mut tags, "PROSODY-PITCH", v);
    }
    if let Some(v) = frame.prosody_volume.as_ref() {
        append_drt_tag(&mut tags, "PROSODY-VOLUME", v);
    }
    if let Some(v) = frame.prosody_range.as_ref() {
        append_drt_tag(&mut tags, "PROSODY-RANGE", v);
    }
    if let Some(v) = frame.prosody_contour.as_ref() {
        append_drt_tag(&mut tags, "PROSODY-CONTOUR", v);
    }
    if let Some(v) = frame.prosody_duration.as_ref() {
        append_drt_tag(&mut tags, "PROSODY-DURATION", v);
    }
    if let Some(v) = frame.voice_name.as_ref() {
        append_drt_tag(&mut tags, "VOICE-NAME", v);
    }
    if let Some(v) = frame.voice_gender.as_ref() {
        append_drt_tag(&mut tags, "VOICE-GENDER", v);
    }
    if let Some(n) = frame.voice_age {
        append_drt_tag(&mut tags, "VOICE-AGE", &n.to_string());
    }
    if let Some(n) = frame.voice_variant {
        append_drt_tag(&mut tags, "VOICE-VARIANT", &n.to_string());
    }
    if let Some(v) = frame.voice_lang.as_ref() {
        append_drt_tag(&mut tags, "VOICE-LANG", v);
    }
    if let Some(v) = frame.lang.as_ref() {
        append_drt_tag(&mut tags, "LANG", v);
    }
    if let Some(v) = frame.emphasis.as_ref() {
        append_drt_tag(&mut tags, "EMPHASIS", v);
    }
    if let Some(v) = frame.say_as.as_ref() {
        append_drt_tag(&mut tags, "SAY-AS", v);
    }
    if let Some(v) = frame.say_as_format.as_ref() {
        append_drt_tag(&mut tags, "SAY-AS-FORMAT", v);
    }
    if let Some(v) = frame.say_as_detail.as_ref() {
        append_drt_tag(&mut tags, "SAY-AS-DETAIL", v);
    }
    if let Some(v) = frame.phoneme_ph.as_ref() {
        append_drt_tag(&mut tags, "PHONEME-PH", v);
    }
    if let Some(v) = frame.phoneme_alphabet.as_ref() {
        append_drt_tag(&mut tags, "PHONEME-ALPHABET", v);
    }
    tags
}

// [spec:drt:req:hfst.tokenize.ssml.tags]
/// Append the frame's `<DRT-*:V>` tags to every reading line in this CG3
/// fragment. Applies to *every* cohort because the whole text-run was uttered
/// inside the same SSML scope.
#[cfg(feature = "mod-ssml")]
fn inject_opts_tags(fragment: &str, frame: &SsmlFrame) -> String {
    let tags = format_opts_tags(frame);
    if tags.is_empty() {
        return fragment.to_string();
    }
    let mut out = String::with_capacity(fragment.len() + fragment.lines().count() * tags.len());
    for line in fragment.lines() {
        if line.starts_with('\t') {
            out.push_str(line);
            out.push_str(&tags);
            out.push('\n');
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

// [spec:drt:req:hfst.tokenize.ssml.break]
// [spec:drt:req:hfst.tokenize.ssml.leading-break]
/// Adds `fragment`, the CG3 stream of a run of text, after the runs before
/// it, first putting the pause still pending from the breaks before it on a
/// cohort: on the readings of the runs' last cohort before it, as
/// `<DRT-BREAK-AFTER:ms>`, or, when they have none, on those of this run's
/// first, as `<DRT-BREAK-BEFORE:ms>`. When neither has a cohort, the pause
/// stays pending.
#[cfg(feature = "mod-ssml")]
fn push_run(fragments: &mut Vec<String>, pending_break_ms: &mut u32, mut fragment: String) {
    let ms = *pending_break_ms;
    if ms > 0 {
        if let Some(last) = fragments.iter().rposition(|f| has_cohort(f)) {
            fragments[last] = inject_break_after_tag(&fragments[last], ms);
            *pending_break_ms = 0;
        } else if has_cohort(&fragment) {
            fragment = inject_break_before_tag(&fragment, ms);
            *pending_break_ms = 0;
        }
    }
    fragments.push(fragment);
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break]
/// Whether a CG3 fragment has a cohort. A run of text the tokenizer matches
/// nothing in has none: it comes out as text lines.
#[cfg(feature = "mod-ssml")]
fn has_cohort(fragment: &str) -> bool {
    fragment.lines().any(|l| l.starts_with("\"<"))
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break]
/// Append `<DRT-BREAK-BEFORE:NNNN>` to every reading line under the first
/// cohort header in this CG3 fragment.
#[cfg(feature = "mod-ssml")]
fn inject_break_before_tag(fragment: &str, ms: u32) -> String {
    let tag = format!(" <DRT-BREAK-BEFORE:{ms}>");
    let mut out = String::with_capacity(fragment.len() + 2 * tag.len());
    let mut cohorts = 0;
    for line in fragment.lines() {
        out.push_str(line);
        if line.starts_with("\"<") {
            cohorts += 1;
        } else if cohorts == 1 && line.starts_with('\t') {
            out.push_str(&tag);
        }
        out.push('\n');
    }
    out
}

// [spec:drt:req:hfst.tokenize.ssml.break]
/// Append `<DRT-BREAK-AFTER:NNNN>` to every reading line under the last cohort
/// header in this CG3 fragment.
#[cfg(feature = "mod-ssml")]
fn inject_break_after_tag(fragment: &str, ms: u32) -> String {
    let tag = format!("<DRT-BREAK-AFTER:{ms}>");
    let lines: Vec<&str> = fragment.lines().collect();
    let Some(start) = lines.iter().rposition(|l| l.starts_with("\"<")) else {
        return fragment.to_string();
    };

    let mut out = String::with_capacity(fragment.len() + (lines.len() - start) * (tag.len() + 1));
    for (i, line) in lines.iter().enumerate() {
        if i > start && line.starts_with('\t') {
            out.push_str(line);
            out.push(' ');
            out.push_str(&tag);
            out.push('\n');
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

#[cfg(all(test, feature = "mod-ssml"))]
mod tests {
    use super::*;

    // [spec:drt:req:hfst.tokenize.ssml.break/test]
    #[test]
    fn inject_into_last_cohort_only() {
        let frag = "\"<Hello>\"\n\t\"Hello\" N <W:0.0>\n\"<world>\"\n\t\"world\" N <W:0.0>\n";
        let out = inject_break_after_tag(frag, 500);
        assert!(
            out.contains("\t\"Hello\" N <W:0.0>\n"),
            "first cohort untouched, got: {out}"
        );
        assert!(
            out.contains("\t\"world\" N <W:0.0> <DRT-BREAK-AFTER:500>\n"),
            "got: {out}"
        );
    }

    // [spec:drt:req:hfst.tokenize.ssml.break/test]
    #[test]
    fn inject_with_multiple_readings() {
        let frag = "\"<x>\"\n\t\"x\" N <W:0.0>\n\t\"x\" V <W:0.5>\n";
        let out = inject_break_after_tag(frag, 250);
        assert!(out.contains("\t\"x\" N <W:0.0> <DRT-BREAK-AFTER:250>\n"));
        assert!(out.contains("\t\"x\" V <W:0.5> <DRT-BREAK-AFTER:250>\n"));
    }

    // [spec:drt:req:hfst.tokenize.ssml.break/test]
    #[test]
    fn inject_into_empty_fragment_is_passthrough() {
        assert_eq!(inject_break_after_tag("", 500), "");
    }

    // [spec:drt:req:hfst.tokenize.ssml.break/test]
    #[test]
    fn break_ms_time_only() {
        let attrs = parse_break("<speak><break time=\"500ms\"/></speak>");
        assert_eq!(break_ms(&attrs), 500);
    }

    // [spec:drt:req:hfst.tokenize.ssml.break/test]
    #[test]
    fn break_ms_time_fractional_seconds() {
        let attrs = parse_break("<speak><break time=\"1.5s\"/></speak>");
        assert_eq!(break_ms(&attrs), 1500);
    }

    // [spec:drt:req:hfst.tokenize.ssml.break/test]
    #[test]
    fn break_ms_strength_only() {
        assert_eq!(
            break_ms(&parse_break("<speak><break strength=\"none\"/></speak>")),
            0
        );
        assert_eq!(
            break_ms(&parse_break("<speak><break strength=\"x-weak\"/></speak>")),
            100
        );
        assert_eq!(
            break_ms(&parse_break("<speak><break strength=\"weak\"/></speak>")),
            250
        );
        assert_eq!(
            break_ms(&parse_break("<speak><break strength=\"medium\"/></speak>")),
            500
        );
        assert_eq!(
            break_ms(&parse_break("<speak><break strength=\"strong\"/></speak>")),
            1000
        );
        assert_eq!(
            break_ms(&parse_break(
                "<speak><break strength=\"x-strong\"/></speak>"
            )),
            1500
        );
    }

    // [spec:drt:req:hfst.tokenize.ssml.break/test]
    #[test]
    fn break_ms_no_attrs_is_medium_default() {
        assert_eq!(break_ms(&parse_break("<speak><break/></speak>")), 500);
    }

    // [spec:drt:req:hfst.tokenize.ssml.break/test]
    #[test]
    fn break_ms_time_wins_over_strength() {
        assert_eq!(
            break_ms(&parse_break(
                "<speak><break time=\"2s\" strength=\"weak\"/></speak>"
            )),
            2000
        );
    }

    fn parse_break(ssml: &str) -> ssml_parser::elements::BreakAttributes {
        use ssml_parser::ParserEvent;
        use ssml_parser::elements::ParsedElement;
        let parsed = ssml_parser::parse_ssml(ssml).expect("parse");
        for ev in parsed.event_iter() {
            if let ParserEvent::Empty(ParsedElement::Break(attrs)) = ev {
                return attrs;
            }
        }
        panic!("no <break> in {ssml:?}");
    }

    // [spec:drt:req:hfst.tokenize.ssml.tags/test]
    #[test]
    fn inject_opts_prosody_rate() {
        let frag = "\"<a>\"\n\t\"a\" N <W:0.0>\n\"<b>\"\n\t\"b\" N <W:0.0>\n";
        let frame = SsmlFrame {
            prosody_rate: Some("fast".to_string()),
            ..Default::default()
        };
        let out = inject_opts_tags(frag, &frame);
        assert!(out.contains("\t\"a\" N <W:0.0> <DRT-PROSODY-RATE:fast>\n"));
        assert!(out.contains("\t\"b\" N <W:0.0> <DRT-PROSODY-RATE:fast>\n"));
        assert!(out.contains("\"<a>\"\n"), "cohort header untouched: {out}");
    }

    // [spec:drt:req:hfst.tokenize.ssml.tags/test]
    #[test]
    fn inject_opts_multiple_attrs() {
        let frag = "\"<a>\"\n\t\"a\" N <W:0.0>\n";
        let frame = SsmlFrame {
            prosody_rate: Some("fast".to_string()),
            prosody_pitch: Some("high".to_string()),
            voice_gender: Some("female".to_string()),
            voice_age: Some(30),
            emphasis: Some("strong".to_string()),
            ..Default::default()
        };
        let out = inject_opts_tags(frag, &frame);
        assert!(out.contains("<DRT-PROSODY-RATE:fast>"));
        assert!(out.contains("<DRT-PROSODY-PITCH:high>"));
        assert!(out.contains("<DRT-VOICE-GENDER:female>"));
        assert!(out.contains("<DRT-VOICE-AGE:30>"));
        assert!(out.contains("<DRT-EMPHASIS:strong>"));
    }

    // [spec:drt:req:hfst.tokenize.ssml.tags/test]
    #[test]
    fn inject_opts_no_overrides_is_passthrough() {
        let frag = "\"<a>\"\n\t\"a\" N <W:0.0>\n";
        let frame = SsmlFrame::default();
        assert_eq!(inject_opts_tags(frag, &frame), frag);
    }

    // [spec:drt:req:hfst.tokenize.ssml.escape/test]
    #[test]
    fn encode_tag_value_passthrough_simple() {
        assert_eq!(encode_tag_value("fast"), "fast");
        assert_eq!(encode_tag_value("+20Hz"), "+20Hz");
        assert_eq!(encode_tag_value("200"), "200");
        // No percent sign in input → no encoding needed.
        assert_eq!(encode_tag_value("Alice,Bob"), "Alice,Bob");
    }

    // [spec:drt:req:hfst.tokenize.ssml.escape/test]
    #[test]
    fn encode_tag_value_escapes_problematic() {
        // Spaces in contour expressions.
        assert_eq!(
            encode_tag_value("(0%,+20Hz) (50%,+30Hz)"),
            "(0%25,+20Hz)%20(50%25,+30Hz)"
        );
        // Angle brackets must not break CG3 tag tokenisation.
        assert_eq!(encode_tag_value("a<b>c"), "a%3Cb%3Ec");
        // Tab.
        assert_eq!(encode_tag_value("a\tb"), "a%09b");
        // Percent itself must round-trip.
        assert_eq!(encode_tag_value("200%"), "200%25");
    }

    // [spec:drt:req:hfst.tokenize.ssml.escape/test]
    #[test]
    fn inject_opts_encodes_problematic_values() {
        let frag = "\"<a>\"\n\t\"a\" N <W:0.0>\n";
        let frame = SsmlFrame {
            prosody_contour: Some("(0%,+20Hz) (50%,+30Hz)".to_string()),
            ..Default::default()
        };
        let out = inject_opts_tags(frag, &frame);
        assert!(
            out.contains("<DRT-PROSODY-CONTOUR:(0%25,+20Hz)%20(50%25,+30Hz)>"),
            "got: {out}"
        );
    }
}

#[cfg(test)]
pub(crate) mod att_tests;
#[cfg(test)]
mod lookup_tests;
