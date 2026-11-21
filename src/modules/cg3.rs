use std::{collections::HashMap, str::FromStr, sync::Arc};

use async_trait::async_trait;
use divvun_runtime_macros::{rt_command, rt_struct};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::ast;
use crate::util::asset_cache::{AssetCache, cache_get_or_load, cache_peek};
use crate::util::worker::Worker;

use super::{CommandRunner, Context, Error, PipelineValue, PipelineValues};

// [spec:drt:req:cg3.vislcg3.model]
/// Process-wide cache of loaded grammar cores, keyed by
/// [`Context::file_identity`] — sibling of the hfst module's tokenizer-core
/// cache, for the same reason: every pipeline handle owns its own `Context`
/// over the same bundle, and the disambiguation grammar is the largest thing
/// a bundle loads. Weak entries: a core lives exactly as long as some
/// pipeline uses it.
static GRAMMAR_CACHE: std::sync::LazyLock<AssetCache<::cg3::grammar::GrammarCore>> =
    std::sync::LazyLock::new(Default::default);

// ---------------------------------------------------------------------------
// Native VISL CG-3 engine adapters + stream parser.
//
// The `cg3` dependency is the pure-Rust VISL CG-3 port. It exposes a low-level
// engine (`GrammarApplicator` + `run_grammar_on_text`), not the string-in /
// string-out API this module (and the divvun/speech modules) drive. The
// `Applicator` (vislcg3) and `MweSplit` wrappers below adapt that engine, and
// `Output`/`Block`/`Cohort`/`Reading` parse a CG stream — a pure-Rust concern
// that never touched the old C++ FFI. Everything the rest of the crate needs
// lives here (see `crate::modules::cg3`).
// ---------------------------------------------------------------------------

// [spec:drt:req:cg3.vislcg3.model]
/// Turn a grammar that wouldn't load into something a human can act on.
///
/// The engine reports every bad tag from one load together, with the tag text
/// and the reason, and every parse error with the span it sits on plus the
/// sources those spans index, so this is just presentation.
fn grammar_load_error(source: &str, error: ::cg3::error::Cg3Error) -> Error {
    use std::fmt::Write as _;

    use ::cg3::error::{Cg3Error, GrammarError};

    let mut msg = format!("could not load CG-3 grammar {source}");

    let tag_errors = error.tag_regex_errors();
    if !tag_errors.is_empty() {
        let _ = write!(
            &mut msg,
            ": {} tag pattern(s) would not compile",
            tag_errors.len()
        );
        for error in tag_errors {
            let _ = write!(&mut msg, "\n  {error}");
        }
    } else if let Cg3Error::Grammar(GrammarError::Parse { errors, sources }) = &error {
        let _ = write!(&mut msg, ": {} parse error(s)", errors.len());

        // Quote the lines that failed. Colour off: this text ends up inside an
        // error that gets rendered wherever the caller renders errors, which is
        // not necessarily a terminal.
        let mut report = Vec::new();
        let rendered = ::cg3::diagnostics::render_parse_errors(errors, sources, &mut report, false)
            .ok()
            .and_then(|()| String::from_utf8(report).ok());

        match rendered {
            Some(report) => {
                let _ = write!(&mut msg, "\n{}", report.trim_end());
            }
            // Nothing to quote (or unquotable): the errors still name their
            // file, line and the text they failed near.
            None => {
                for error in errors {
                    let _ = write!(&mut msg, "\n  {error}");
                }
            }
        }
    } else {
        let _ = write!(&mut msg, ": {error}");
    }

    Error::msg(msg).at_file(source)
}

// [spec:drt:req:cg3.vislcg3.model]
/// Parse + reindex a CG-3 grammar (textual or binary) and hand back its
/// shareable core: everything fixed at load, `Send + Sync`, `Arc`-shared
/// across any number of engines — see [`Applicator::from_core`].
pub(crate) fn load_grammar_core(
    buffer: &[u8],
    source: &str,
) -> Result<std::sync::Arc<::cg3::grammar::GrammarCore>, Error> {
    use ::cg3::binary_grammar::BinaryGrammar;
    use ::cg3::grammar::Grammar;
    use ::cg3::inlines::is_cg3b;
    use ::cg3::textual_parser::TextualParser;

    let mut grammar = if is_cg3b(buffer) {
        let mut parser = BinaryGrammar::new(Grammar::default());
        parser
            .parse_grammar_buffer(buffer)
            .map_err(|e| grammar_load_error(source, e))?;
        parser.grammar
    } else {
        let mut parser = TextualParser::new(Grammar::default(), false);
        // Named rather than anonymous: the parse heads its diagnostics with
        // this, and resolves relative `#include`s against its directory.
        parser
            .parse_grammar_named(buffer, source)
            .map_err(|e| grammar_load_error(source, e))?;
        parser.grammar
    };

    // The outcome is only interesting when `used_tags` asks the engine to
    // dump its tags and stop, which this never does.
    let _ = grammar
        .reindex(false, false)
        .map_err(|e| grammar_load_error(source, e))?;

    Ok(grammar.shared_core())
}

// [spec:drt:sem:cg3.vislcg3]
/// Constraint Grammar 3 disambiguator engine (native VISL CG-3 port).
///
/// Holds the loaded grammar's shared core. Each [`run`](Self::run) builds a
/// fresh applicator over that core: the sets, rules, contexts and load-time
/// tags are shared, and the run gets its own overlay for window state and any
/// tags it interns — so runs are independent, and N engines over one grammar
/// cost one load plus N overlays instead of N loads.
pub struct Applicator {
    core: std::sync::Arc<::cg3::grammar::GrammarCore>,
    trace: std::sync::atomic::AtomicBool,
}

impl Applicator {
    /// Loads the grammar, textual or binary, from the file at `path`. Fails if
    /// the file cannot be read or the grammar does not load, with an error
    /// that quotes what is wrong in it.
    pub fn new<P: AsRef<std::path::Path>>(path: P) -> Result<Self, Error> {
        let path = path.as_ref();
        let source = path.display().to_string();
        let buffer = std::fs::read(path).map_err(|e| {
            Error::msg(format!("cannot read CG-3 grammar {source}: {e}")).at_file(&source)
        })?;
        Self::from_bytes(&buffer, &source)
    }

    fn from_bytes(buffer: &[u8], source: &str) -> Result<Self, Error> {
        Ok(Self::from_core(load_grammar_core(buffer, source)?))
    }

    /// An engine over a core someone else already loaded.
    pub(crate) fn from_core(core: std::sync::Arc<::cg3::grammar::GrammarCore>) -> Self {
        Self {
            core,
            trace: std::sync::atomic::AtomicBool::new(false),
        }
    }

    // [spec:drt:req:cg3.vislcg3.trace]
    /// Sets whether later runs trace, as `vislcg3 --trace` does: readings carry
    /// a tag for each rule that touched them, such as `SELECT:12` for a rule
    /// on line 12, and readings a rule removed stay in the output behind a
    /// `;`.
    pub fn set_trace(&self, trace: bool) {
        self.trace.store(trace, std::sync::atomic::Ordering::SeqCst);
    }

    // [spec:drt:sem:cg3.vislcg3]
    /// Runs the grammar over `input`, a CG3 stream, and returns the stream as
    /// the grammar leaves it. Returns `None` if the engine fails, logging why,
    /// or its output is not UTF-8.
    pub fn run(&self, input: &str) -> Option<String> {
        use ::cg3::format_converter::FormatConverter;
        use ::cg3::grammar::Grammar;
        use ::cg3::grammar_applicator::{GrammarApplicator, StreamFormatKind};
        use ::cg3::options::{Opt, options};

        let base = GrammarApplicator::new(Grammar::default());
        // The converter builds and installs its own conversion grammar, which
        // is where this can fail before it has seen a byte of input.
        let mut applicator = match FormatConverter::new(base) {
            Ok(applicator) => applicator,
            Err(e) => {
                tracing::error!("could not create CG-3 applicator: {e}");
                return None;
            }
        };
        applicator.base_mut().cfg.fmt_input = StreamFormatKind::Cg;
        applicator.base_mut().cfg.fmt_output = StreamFormatKind::Cg;
        // A fresh overlay over the shared core: `set_grammar`'s tag seeding and
        // anything the run interns land in the overlay, so no run sees another.
        applicator.base_mut().grammar = Grammar::from_core(std::sync::Arc::clone(&self.core));

        let mut opts = options();
        if self.trace.load(std::sync::atomic::Ordering::SeqCst) {
            opts[Opt::Trace as usize].does_occur = true;
        }

        let result = (|| -> Result<Vec<u8>, ::cg3::error::Cg3Error> {
            applicator.base_mut().set_grammar()?;
            applicator.base_mut().set_options(&opts)?;
            let mut cursor = std::io::Cursor::new(input.as_bytes().to_vec());
            let mut out: Vec<u8> = Vec::new();
            applicator.run_grammar_on_text(&mut cursor, &mut out)?;
            Ok(out)
        })();

        match result {
            Ok(out) => String::from_utf8(out).ok(),
            Err(e) => {
                // The engine names the rule and input a runtime failure came
                // from; dropping the stream without saying why hides that.
                tracing::error!("CG-3 grammar failed on input: {e}");
                None
            }
        }
    }
}

#[cfg(test)]
mod grammar_load_tests {
    use super::*;

    /// Load a grammar written to a temporary file, and give back what the
    /// failure would say to a pipeline author.
    fn load_error(name: &str, grammar: &str) -> String {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, grammar).unwrap();

        match Applicator::new(&path) {
            Ok(_) => panic!("{name} loaded, but was supposed to fail"),
            Err(e) => e.to_string(),
        }
    }

    // [spec:drt:req:cg3.vislcg3.model/test]
    #[test]
    fn a_syntax_error_quotes_the_line_it_is_on() {
        let msg = load_error(
            "broken.cg3",
            "DELIMITERS = \"<.>\" ;\nLIST N = N ;\nSELECT N IF (-1 \n",
        );

        assert!(msg.contains("broken.cg3"), "got: {msg}");
        assert!(msg.contains("1 parse error(s)"), "got: {msg}");
        // The engine's rendered report, not just a count.
        assert!(msg.contains("SELECT N IF (-1"), "got: {msg}");
    }

    // [spec:drt:req:cg3.vislcg3.model/test]
    #[test]
    fn a_tag_pattern_that_will_not_compile_names_the_tag() {
        let msg = load_error(
            "bad-tag.cg3",
            "DELIMITERS = \"<.>\" ;\nLIST Bad = \"([a\"r ;\nSELECT Bad ;\n",
        );

        assert!(msg.contains("([a"), "got: {msg}");
    }

    // [spec:drt:req:cg3.vislcg3.model/test]
    #[test]
    fn an_empty_grammar_is_an_error_rather_than_a_panic() {
        let msg = load_error("nothing.cg3", "");

        assert!(msg.contains("input is empty"), "got: {msg}");
    }
}

#[cfg(test)]
mod grammar_share_tests {
    use super::*;

    const GRAMMAR: &str = "DELIMITERS = \"<.>\" ;\nLIST N = N ;\nSELECT N ;\n";
    const INPUT: &str = "\"<viessu>\"\n\t\"viessu\" N\n\t\"viessu\" V\n";

    // [spec:drt:sem:cg3.vislcg3/test]
    /// Two engines over one shared core disambiguate identically and
    /// independently — the property the grammar cache relies on.
    #[test]
    fn engines_over_one_shared_core_run_independently() {
        let first = Applicator::from_bytes(GRAMMAR.as_bytes(), "shared.cg3").expect("grammar");
        let second = Applicator::from_core(std::sync::Arc::clone(&first.core));

        let a = first.run(INPUT).expect("first engine runs");
        let b = second.run(INPUT).expect("second engine runs");

        assert_eq!(a, b);
        assert!(a.contains("\"viessu\" N"), "got: {a}");
        assert!(!a.contains("\"viessu\" V"), "got: {a}");
    }

    // [spec:drt:sem:cg3.vislcg3/test]
    /// A second run on the same engine still has its grammar — the shared
    /// core replaced the old move-in/move-out dance, which this would have
    /// caught misplacing.
    #[test]
    fn an_engine_runs_more_than_once() {
        let engine = Applicator::from_bytes(GRAMMAR.as_bytes(), "again.cg3").expect("grammar");

        let a = engine.run(INPUT).expect("first run");
        let b = engine.run(INPUT).expect("second run");

        assert_eq!(a, b);
    }
}

// [spec:drt:sem:cg3.mwesplit]
/// Multi-word-expression splitter (native VISL CG-3 port). Builds its own
/// minimal dummy grammar, so a fresh applicator per run is cheap.
pub struct MweSplit {
    _private: (),
}

impl Default for MweSplit {
    fn default() -> Self {
        Self::new()
    }
}

impl MweSplit {
    /// Creates a splitter.
    pub fn new() -> Self {
        Self { _private: () }
    }

    /// Splits every cohort of `input`, a CG3 stream, whose readings carry
    /// wordform tags for its component words into a cohort per component
    /// word, and returns the stream. Returns `None` if the engine fails,
    /// logging why, or its output is not UTF-8.
    pub fn run(&self, input: &str) -> Option<String> {
        use ::cg3::grammar::Grammar;
        use ::cg3::grammar_applicator::GrammarApplicator;
        use ::cg3::mwesplit_applicator::MweSplitApplicator;

        let base = GrammarApplicator::new(Grammar::default());
        let mut applicator = match MweSplitApplicator::new(base) {
            Ok(applicator) => applicator,
            Err(e) => {
                tracing::error!("could not create CG-3 mwesplit applicator: {e}");
                return None;
            }
        };
        applicator.base.cfg.verbosity_level = 0;

        let mut cursor = std::io::Cursor::new(input.as_bytes().to_vec());
        let mut out: Vec<u8> = Vec::new();
        if let Err(e) = applicator.run_grammar_on_text(&mut cursor, &mut out) {
            tracing::error!("CG-3 mwesplit failed on input: {e}");
            return None;
        }
        String::from_utf8(out).ok()
    }
}

// --- Pure-Rust CG stream parser (ported from the old FFI wrapper's Rust side;
// never involved the C++ engine). `Output` iterates a CG stream into `Block`s;
// cohorts carry a `word_form` and tab-indented `Reading`s of `tags`. ---

// [spec:drt:def:cg3.stream.blocks]
/// A CG3 stream, borrowed or owned, to read with [`iter`](Self::iter). Its
/// `Display` writes the parsed stream back out, and a line that does not parse
/// as it came, where `iter` gives its error.
#[derive(Debug, Clone)]
pub struct Output<'a> {
    buf: std::borrow::Cow<'a, str>,
}

// [spec:drt:def:cg3.stream]
/// One line of a CG3 stream, told apart by how it starts.
#[derive(Debug, Clone)]
pub enum Line<'a> {
    /// A line starting with `"`: a cohort's `"<form>"`.
    WordForm(&'a str),
    /// A line starting with a tab: a reading, one tab deeper for each level of
    /// subreading.
    Reading(&'a str),
    /// A `--trace` removed reading, with the leading `;` already stripped so the
    /// remainder parses exactly like a kept reading.
    Removed(&'a str),
    /// A stream command, such as `<STREAMCMD:FLUSH>`.
    StreamCmd(&'a str),
    /// Any other line, `:` blanks included.
    Text(&'a str),
}

// [spec:drt:def:cg3.stream.blocks]
/// A part of a parsed CG3 stream: a cohort, or a line between cohorts.
#[derive(Debug, Clone)]
pub enum Block<'a> {
    /// A cohort and its readings.
    Cohort(Cohort<'a>),
    /// A blank: the text of a `:` line after the `:`, still escaped as the
    /// stream writes it, so a newline is `\n`.
    Escaped(&'a str),
    /// A stream command line, such as `<STREAMCMD:FLUSH>`.
    StreamCmd(&'a str),
    /// A line that is not part of the CG stream at all. Traced readings and
    /// stream commands are *not* this — they have their own representations.
    Text(&'a str),
}

// [spec:drt:def:cg3.stream.blocks]
/// One reading of a cohort: a base form and its tags.
#[derive(Clone)]
pub struct Reading<'a> {
    /// The reading's line after its indentation, without the `;` of a removed
    /// reading.
    pub raw_line: &'a str,
    /// The base form, without its quotes.
    pub base_form: &'a str,
    /// The tags after the base form, in order. A quoted tag such as
    /// `"form"S` is one tag, quotes included.
    pub tags: Vec<&'a str>,
    /// How deep the reading is indented: 1 for a reading, 2 and up for its
    /// subreadings.
    pub depth: usize,
    /// Removed by a rule under `--trace`; kept in stream order so the cohort
    /// round-trips, but excluded from `Cohort::kept`.
    pub removed: bool,
}

impl std::fmt::Debug for Reading<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let alt = f.alternate();

        let mut x = f.debug_struct("Reading");
        x.field("base_form", &self.base_form)
            .field("tags", &self.tags)
            .field("depth", &self.depth)
            .field("removed", &self.removed);

        if alt {
            x.field("raw_line", &self.raw_line).finish()
        } else {
            x.finish_non_exhaustive()
        }
    }
}

// [spec:drt:req:cg3.stream.display+1]
impl std::fmt::Display for Reading<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}{}\"{}\"{}",
            if self.removed { ";" } else { "" },
            "\t".repeat(self.depth),
            self.base_form,
            self.tags.iter().fold(String::new(), |mut acc, tag| {
                acc.push(' ');
                acc.push_str(tag);
                acc
            })
        )
    }
}

// [spec:drt:def:cg3.stream.blocks]
/// A cohort of a CG3 stream: a word form and its readings.
#[derive(Debug, Clone)]
pub struct Cohort<'a> {
    /// The word form, without the `"<` and `>"` around it.
    pub word_form: &'a str,
    /// Every reading the stream carried for this cohort, in stream order —
    /// including any `--trace` removed ones. Use [`Cohort::kept`] for analysis;
    /// iterate this directly only when re-emitting the stream verbatim.
    pub readings: Vec<Reading<'a>>,
}

// [spec:drt:def:cg3.stream.blocks]
impl<'a> Cohort<'a> {
    /// The readings that survived the grammar — what every consumer doing
    /// linguistic analysis actually means by "the readings".
    pub fn kept(&self) -> impl Iterator<Item = &Reading<'a>> {
        self.readings.iter().filter(|r| !r.removed)
    }
}

// [spec:drt:req:cg3.stream.display+1]
impl std::fmt::Display for Cohort<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "\"<{}>\"", self.word_form)?;
        for reading in &self.readings {
            writeln!(f, "{}", reading)?;
        }
        Ok(())
    }
}

// [spec:drt:req:cg3.stream.iter+1]
/// Why a line of a CG3 stream did not parse. Each gives the line whole, as it
/// came.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    /// A line starting with `"` that holds no `"<form>"`.
    #[error("Invalid line: {0}")]
    InvalidLine(String),
    /// A reading before any cohort, or one that does not start with a quoted
    /// base form, with its tabs and the `;` of a removed one.
    #[error("Invalid reading: {0}")]
    InvalidReading(String),
}

// [spec:drt:req:cg3.stream.display+1]
// [spec:drt:req:cg3.stream.display-total]
impl std::fmt::Display for Output<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for block in self.iter() {
            match block {
                Ok(block) => write!(f, "{}", block)?,
                Err(ParseError::InvalidLine(line) | ParseError::InvalidReading(line)) => {
                    writeln!(f, "{line}")?
                }
            }
        }
        Ok(())
    }
}

impl<'a> Output<'a> {
    /// Wraps `buf`, a CG3 stream. Nothing is parsed until it is read.
    pub fn new<S: Into<std::borrow::Cow<'a, str>>>(buf: S) -> Self {
        let buf = buf.into();
        Self { buf }
    }

    // [spec:drt:def:cg3.stream]
    fn lines(&'a self) -> impl Iterator<Item = Line<'a>> {
        let mut lines = self.buf.lines();
        std::iter::from_fn(move || {
            for line in lines.by_ref() {
                // A blank line carries nothing in a CG stream: inter-cohort
                // whitespace arrives as a `:`-prefixed superblank. Emitting a
                // block for it would invent content that isn't there.
                if line.is_empty() {
                    continue;
                }

                return Some(if line.starts_with('"') {
                    Line::WordForm(line)
                } else if line.starts_with('\t') {
                    Line::Reading(line)
                } else if let Some(rest) = line.strip_prefix(';')
                    && rest.starts_with('\t')
                {
                    // `;\t+…` is a reading a rule removed under --trace, not a
                    // foreign line: CG_LINE group 8.
                    Line::Removed(rest)
                } else if line.starts_with("<STREAMCMD:") && line.ends_with('>') {
                    Line::StreamCmd(line)
                } else {
                    Line::Text(line)
                });
            }
            None
        })
    }

    // [spec:drt:req:cg3.stream.text]
    /// Iterates the stream's sentences as text, trimmed: the base form of each
    /// cohort's first kept reading (its word form if it has none) and the text
    /// of the blanks, with `\n` made a newline. A sentence ends after a cohort
    /// whose first kept reading is tagged `CLB` and has a base form other than
    /// `,`. A line that does not parse gives its error in place of a sentence.
    pub fn sentences(&'a self) -> impl Iterator<Item = Result<String, ParseError>> {
        let mut iter = self.iter();

        std::iter::from_fn(move || {
            let mut sentence = String::new();

            for block in iter.by_ref() {
                let block = match block {
                    Ok(v) => v,
                    Err(e) => return Some(Err(e)),
                };

                match block {
                    Block::Cohort(cohort) => {
                        sentence.push_str(
                            cohort
                                .kept()
                                .next()
                                .map(|r| r.base_form)
                                .unwrap_or(cohort.word_form),
                        );
                        if cohort
                            .kept()
                            .next()
                            // Rudimentary check for sentence end. We want to include '.', '?', '!', but not commas.
                            .map(|x| x.base_form != "," && x.tags.contains(&"CLB"))
                            .unwrap_or(false)
                        {
                            return Some(Ok(sentence.trim().to_string()));
                        }
                    }
                    Block::Escaped(text) => {
                        let text = text.replace("\\n", "\n");
                        sentence.push_str(&text);
                    }
                    Block::StreamCmd(_) | Block::Text(_) => {}
                }
            }

            if !sentence.is_empty() {
                return Some(Ok(sentence.trim().to_string()));
            }

            None
        })
    }

    // [spec:drt:req:cg3.stream.iter+1]
    // [spec:drt:syn:cg3.stream.reading]
    // [spec:drt:req:cg3.parse-advances]
    // [spec:drt:req:cg3.reading-depth]
    /// Iterates the stream's blocks in order, skipping empty lines. A line
    /// that does not parse gives an error, once, and reading goes on with the
    /// line after it.
    pub fn iter(&'a self) -> impl Iterator<Item = Result<Block<'a>, ParseError>> {
        let mut lines = self.lines().peekable();
        let mut cohort = None;
        let mut text = std::collections::VecDeque::new();

        std::iter::from_fn(move || {
            loop {
                if cohort.is_none() {
                    if let Some(t) = text.pop_front() {
                        return Some(Ok(t));
                    }
                }

                let Some(line) = lines.peek() else {
                    if let Some(cohort) = cohort.take() {
                        return Some(Ok(Block::Cohort(cohort)));
                    }

                    return None;
                };

                let ret = loop {
                    match line {
                        Line::WordForm(x) => {
                            if let Some(cohort) = cohort.take() {
                                return Some(Ok(Block::Cohort(cohort)));
                            }

                            let (Some(start), Some(end)) = (x.find("\"<"), x.find(">\"")) else {
                                break Some(Err(ParseError::InvalidLine(x.to_string())));
                            };
                            let Some(word_form) = x.get(start + 2..end) else {
                                break Some(Err(ParseError::InvalidLine(x.to_string())));
                            };

                            cohort = Some(Cohort {
                                word_form,
                                readings: Vec::new(),
                            });

                            break None;
                        }
                        Line::Reading(x) | Line::Removed(x) => {
                            let removed = matches!(line, Line::Removed(_));

                            let read = 'read: {
                                let Some(cohort) = cohort.as_mut() else {
                                    break 'read false;
                                };

                                let depth = x.len() - x.trim_start_matches('\t').len();
                                if depth == 0 {
                                    break 'read false;
                                }

                                let x = &x[depth..];
                                let mut chunks = tokenize_tags(x).into_iter();

                                let Some(base_form) = chunks.next() else {
                                    break 'read false;
                                };
                                if !(base_form.len() >= 2
                                    && base_form.starts_with('"')
                                    && base_form.ends_with('"'))
                                {
                                    break 'read false;
                                }
                                let base_form = &base_form[1..base_form.len() - 1];

                                cohort.readings.push(Reading {
                                    raw_line: x,
                                    base_form,
                                    tags: chunks.collect(),
                                    depth,
                                    removed,
                                });
                                true
                            };

                            if read {
                                break None;
                            }
                            let as_came = if removed {
                                format!(";{x}")
                            } else {
                                x.to_string()
                            };
                            break Some(Err(ParseError::InvalidReading(as_came)));
                        }
                        Line::StreamCmd(x) => {
                            text.push_back(Block::StreamCmd(x));

                            break None;
                        }
                        Line::Text(x) => {
                            if let Some(rest) = x.strip_prefix(':') {
                                text.push_back(Block::Escaped(rest));
                            } else {
                                text.push_back(Block::Text(x));
                            }

                            break None;
                        }
                    }
                };

                lines.next();

                if let Some(ret) = ret {
                    return Some(ret);
                }
            }
        })
    }
}

// [spec:drt:req:cg3.stream.display+1]
impl std::fmt::Display for Block<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Block::Cohort(cohort) => {
                write!(f, "{}", cohort)
            }
            Block::Escaped(text) => writeln!(f, ":{}", text),
            Block::StreamCmd(cmd) => writeln!(f, "{}", cmd),
            Block::Text(text) => writeln!(f, "{}", text),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum TokenizeState {
    None,
    Token,
    InString,
    EndOfString,
}

// [spec:drt:syn:cg3.stream.reading]
// [spec:drt:req:cg3.parse-advances]
fn tokenize_tags(input: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut state = TokenizeState::None;
    let mut cur = 0;

    for (i, c) in input.char_indices() {
        if c == '"' {
            if matches!(state, TokenizeState::None) {
                state = TokenizeState::InString;
                cur = i;
            } else if matches!(state, TokenizeState::InString) {
                state = TokenizeState::EndOfString;
            }
            continue;
        }

        // Whitespace such as U+00A0 is more than one byte long.
        let next = i + c.len_utf8();

        if matches!(state, TokenizeState::EndOfString) && c.is_whitespace() {
            state = TokenizeState::None;
            tokens.push(&input[cur..i]);
            cur = next;
            continue;
        }

        if c.is_whitespace() {
            if matches!(state, TokenizeState::None) {
                cur = next;
            }
            if matches!(state, TokenizeState::Token) {
                tokens.push(&input[cur..i]);
                cur = next;
                state = TokenizeState::None;
            }
            continue;
        } else if matches!(state, TokenizeState::None) {
            state = TokenizeState::Token;
            continue;
        }
    }

    if !matches!(state, TokenizeState::None) {
        tokens.push(&input[cur..]);
    }

    tokens
}

// [spec:drt:sem:cg3.streamcmd]
/// Puts a CG3 stream command line, `<STREAMCMD:key>`, in front of its input,
/// a CG3 stream, for `vislcg3` to act on.
///
/// For `SETVAR` and `REMVAR` the line is `<STREAMCMD:key:value>`, the value
/// coming from the configuration the pipeline runs with, given under the
/// command's id: a string, number or boolean as it is; an array as the JSON
/// of its items, joined with `,`; an object as its entries joined with `,`,
/// each `name=value` for a string, number or boolean, `name=[...]` holding
/// the JSON of an array's items, and the bare `name` for `null` or an object.
/// With no configuration, or an empty array or object, the input passes
/// through unchanged.
#[derive(facet::Facet)]
pub struct StreamCmd {
    #[facet(opaque)]
    _context: Arc<Context>,
    /// The stream command's name, such as `FLUSH` or `SETVAR`.
    key: String,
}

// [spec:drt:sem:cg3.streamcmd]
#[rt_command(
    module = "cg3",
    name = "streamcmd",
    output = "String",
    kind = "cg3",
    args = [key = "String"]
)]
impl StreamCmd {
    async fn new(
        context: Arc<Context>,
        mut kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, super::Error> {
        let key = kwargs
            .remove("key")
            .and_then(|x| x.value)
            .and_then(|x| x.try_as_string())
            .ok_or_else(|| Error::msg("key missing").at("pipeline.json", "/args/key"))?;

        Ok(Arc::new(Self {
            _context: context,
            key,
        }) as _)
    }
}

// [spec:drt:sem:cg3.streamcmd]
// [spec:drt:req:cg3.streamcmd.vars]
#[async_trait]
impl CommandRunner for StreamCmd {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;

        if self.key != "REMVAR" && self.key != "SETVAR" {
            return Ok(format!("<STREAMCMD:{}>\n{input}", self.key).into());
        }

        let value = match &*config {
            serde_json::Value::Null => {
                return Ok(input.into());
            }
            serde_json::Value::Bool(x) => x.to_string(),
            serde_json::Value::Number(x) => x.to_string(),
            serde_json::Value::String(x) => x.to_string(),
            serde_json::Value::Array(values) => {
                if values.is_empty() {
                    return Ok(input.into());
                }
                values
                    .iter()
                    .map(|x| x.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            }
            serde_json::Value::Object(map) => {
                if map.is_empty() {
                    return Ok(input.into());
                }

                map.iter()
                    .map(|(k, v)| {
                        match v {
                            serde_json::Value::Null => k.to_string(),
                            serde_json::Value::Bool(x) => format!("{}={}", k, x),
                            serde_json::Value::Number(x) => format!("{}={}", k, x),
                            serde_json::Value::String(x) => format!("{}={}", k, x),
                            serde_json::Value::Array(arr) => {
                                let arr_str = arr
                                    .iter()
                                    .map(|x| x.to_string())
                                    .collect::<Vec<_>>()
                                    .join(",");
                                format!("{}=[{}]", k, arr_str)
                            }
                            serde_json::Value::Object(_) => {
                                // Nested objects are not supported in this context
                                k.to_string()
                            }
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(",")
            }
        };

        Ok(format!("<STREAMCMD:{}:{value}>\n{input}", self.key).into())
    }

    fn name(&self) -> &'static str {
        "cg3::streamcmd"
    }
}

// [spec:drt:sem:cg3.mwesplit]
/// Splits the multi-word cohorts of a CG3 stream, as `cg-mwesplit` does, and
/// outputs the stream: a cohort whose readings carry wordform tags
/// (`"<form>"`) for its component words becomes a cohort per component word.
/// Outputs an empty string if the splitter fails on an input.
#[derive(facet::Facet)]
pub struct Mwesplit {
    #[facet(opaque)]
    _context: Arc<Context>,
    #[facet(opaque)]
    worker: Worker<String, Option<String>>,
}

// [spec:drt:sem:cg3.mwesplit]
#[rt_command(
    module = "cg3",
    name = "mwesplit",
    output = "String",
    kind = "cg3",
    args = []
)]
impl Mwesplit {
    /// Builds the command, which takes no arguments, and starts the worker
    /// thread the splitter runs on.
    pub async fn new(
        context: Arc<Context>,
        _kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, super::Error> {
        tracing::debug!("Creating mwesplit");

        let worker = Worker::spawn("cg3::mwesplit", || {
            tracing::debug!("init cg3 mwesplit BEFORE");
            let mwesplit = MweSplit::new();
            tracing::debug!("init cg3 mwesplit");

            move |input: String| mwesplit.run(&input)
        })
        .map_err(super::Error::wrap)?;

        Ok(Arc::new(Self {
            _context: context,
            worker,
        }) as _)
    }
}

// [spec:drt:req:cg3.sentences.mode+1]
#[derive(facet::Facet, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
enum SentenceMode {
    #[default]
    SurfaceForm,
    PhonologicalForm,
}

// [spec:drt:req:cg3.sentences.mode+1]
impl FromStr for SentenceMode {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "surface" => Ok(Self::SurfaceForm),
            "phonological" => Ok(Self::PhonologicalForm),
            _ => Err(()),
        }
    }
}

// [spec:drt:sem:cg3.sentences]
/// Splits a CG3 stream into sentences and gives each as its own string, so a
/// command after it, such as `speech.tts`, runs once per sentence.
///
/// A sentence is its cohorts' text joined with spaces, and ends after a
/// cohort whose word form is `.`, `!` or `?` and which has a kept reading
/// tagged `CLB`; what follows the last such cohort is a sentence too.
///
/// The `<DRT-...>` tags `hfst.tokenize` puts on SSML input carry through for
/// `speech.tts`. A cohort tagged `<DRT-BREAK-AFTER:ms>` ends its sentence and
/// is followed by a pause marker, `BREAK:ms` between U+001F characters; one
/// tagged `<DRT-BREAK-BEFORE:ms>` ends the sentence before it and is preceded
/// by one. The other `<DRT-NAME:value>` tags of a sentence's first cohort go
/// in front of the sentence as `OPTS:name=value;...` between U+001F
/// characters, names in lower case, with a `pace` worked out from any
/// `<prosody rate>`.
#[derive(facet::Facet)]
struct Sentences {
    /// The text a cohort gives: `"surface"`, the default, for its word form,
    /// or `"phonological"` for the `"..."phon` tag of its first kept reading,
    /// as `speech.phon` and `speech.normalize` write it, falling back to its
    /// word form. Any other value means the default.
    mode: SentenceMode,
}

// [spec:drt:req:cg3.sentences.mode+1]
// [spec:drt:req:cg3.sentences-mode-optional]
#[rt_command(
    module = "cg3",
    name = "sentences",
    output = "ArrayString",
    args = [mode? = "String"]
)]
impl Sentences {
    pub async fn new(
        _context: Arc<Context>,
        _kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, super::Error> {
        let mode = _kwargs
            .get("mode")
            .and_then(|x| x.value.as_ref())
            .and_then(|x| x.try_as_string())
            .and_then(|x| x.parse::<SentenceMode>().ok())
            .unwrap_or_default();
        Ok(Arc::new(Self { mode }))
    }
}

// [spec:drt:req:cg3.sentences.mode+1]
// [spec:drt:req:cg3.phon-tag]
fn cohort_text<'a>(cohort: &Cohort<'a>, mode: SentenceMode) -> &'a str {
    match mode {
        SentenceMode::SurfaceForm => cohort.word_form,
        SentenceMode::PhonologicalForm => cohort
            .kept()
            .next()
            .and_then(|r| {
                r.tags
                    .iter()
                    .copied()
                    .find_map(crate::modules::cg3_util::phon_text)
            })
            .unwrap_or(cohort.word_form),
    }
}

// [spec:drt:req:cg3.sentences.drt+1]
/// The pause a cohort's kept readings ask for with a tag that starts with
/// `prefix`, `<DRT-BREAK-AFTER:` or `<DRT-BREAK-BEFORE:`.
fn break_ms(cohort: &Cohort<'_>, prefix: &str) -> Option<u32> {
    for r in cohort.kept() {
        for t in &r.tags {
            if let Some(rest) = t.strip_prefix(prefix).and_then(|s| s.strip_suffix('>')) {
                if let Ok(ms) = rest.parse::<u32>() {
                    return Some(ms);
                }
            }
        }
    }
    None
}

// [spec:drt:req:cg3.sentences.drt+1]
/// Walk a cohort's readings and collect every `<DRT-*:V>` tag (except
/// `<DRT-BREAK-AFTER>` and `<DRT-BREAK-BEFORE>`, which are consumed
/// separately). Values are percent-decoded. Keys are lowercased with hyphens
/// preserved (e.g. `DRT-PROSODY-RATE` → `prosody-rate`).
fn cohort_opts(cohort: &Cohort<'_>) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for r in cohort.kept() {
        for t in &r.tags {
            let Some(inner) = t.strip_prefix("<DRT-").and_then(|s| s.strip_suffix('>')) else {
                continue;
            };
            let Some((name, value)) = inner.split_once(':') else {
                continue;
            };
            if matches!(name, "BREAK-AFTER" | "BREAK-BEFORE") {
                continue;
            }
            let key = name.to_ascii_lowercase();
            let decoded = percent_decode(value);
            out.entry(key).or_insert(decoded);
        }
    }
    out
}

// [spec:drt:req:cg3.sentences.drt+1]
/// Percent-decode `%XX` sequences. Invalid sequences pass through verbatim.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

// [spec:drt:req:cg3.sentences.drt+1]
/// SSML 1.1 §3.2.4 `<prosody rate>` → multiplier on the synth's `pace`.
/// Accepts the raw SSML string (e.g. `"fast"`, `"200%"`). Returns None for
/// values we can't make sense of.
fn rate_to_pace_multiplier(rate: &str) -> Option<f32> {
    match rate {
        "x-slow" => Some(0.5),
        "slow" => Some(0.75),
        "medium" | "default" => Some(1.0),
        "fast" => Some(1.25),
        "x-fast" => Some(1.5),
        s if s.ends_with('%') => {
            let pct = s[..s.len() - 1].parse::<f32>().ok()?;
            if pct > 0.0 { Some(pct / 100.0) } else { None }
        }
        _ => None,
    }
}

// [spec:drt:req:cg3.sentences.drt+1]
fn format_sentence(text: String, opts: &std::collections::BTreeMap<String, String>) -> String {
    if opts.is_empty() {
        return text;
    }
    // Synthesise `pace=F` from `prosody-rate` for `speech.tts` to consume.
    // The raw `prosody-rate` is also preserved for fidelity / other consumers.
    let mut kvs: Vec<(String, String)> = Vec::with_capacity(opts.len() + 1);
    if let Some(rate) = opts.get("prosody-rate") {
        if let Some(p) = rate_to_pace_multiplier(rate) {
            kvs.push(("pace".to_string(), p.to_string()));
        }
    }
    for (k, v) in opts {
        kvs.push((k.clone(), v.clone()));
    }
    let body = kvs
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(";");
    format!("\x1FOPTS:{body}\x1F{text}")
}

// [spec:drt:sem:cg3.sentences]
// [spec:drt:req:cg3.sentences.drt+1]
fn extract_sentences(
    input: &str,
    mode: SentenceMode,
    breakers: &std::collections::HashSet<String>,
) -> Vec<String> {
    let output = Output::new(input);
    let mut sentences: Vec<String> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut current_opts: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();

    for block in output.iter().filter_map(Result::ok) {
        if let Block::Cohort(cohort) = block {
            if let Some(ms) = break_ms(&cohort, "<DRT-BREAK-BEFORE:") {
                if !current.is_empty() {
                    sentences.push(format_sentence(current.join(" "), &current_opts));
                    current.clear();
                }
                sentences.push(format!("\x1FBREAK:{ms}\x1F"));
            }
            // Capture the opts from the first cohort of each sentence.
            if current.is_empty() {
                current_opts = cohort_opts(&cohort);
            }
            current.push(cohort_text(&cohort, mode).to_string());
            if let Some(ms) = break_ms(&cohort, "<DRT-BREAK-AFTER:") {
                sentences.push(format_sentence(current.join(" "), &current_opts));
                current.clear();
                current_opts.clear();
                sentences.push(format!("\x1FBREAK:{ms}\x1F"));
                continue;
            }
            if super::cg3_util::is_sentence_boundary(&cohort, breakers) {
                sentences.push(format_sentence(current.join(" "), &current_opts));
                current.clear();
                current_opts.clear();
            }
        }
    }

    if !current.is_empty() {
        sentences.push(format_sentence(current.join(" "), &current_opts));
    }

    sentences
}

// [spec:drt:sem:cg3.sentences]
#[async_trait]
impl CommandRunner for Sentences {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;
        let breakers = super::cg3_util::default_sentence_breakers();
        tracing::debug!("Processing sentences in mode: {:?}", self.mode);
        let sentences = extract_sentences(&input, self.mode, &breakers);
        Ok(sentences.into())
    }

    // fn forward_stream(
    //     self: Arc<Self>,
    //     mut input: PipelineValueRx,
    //     mut output: PipelineValueTx,
    //     config: Arc<serde_json::Value>,
    // ) -> tokio::task::JoinHandle<Result<(), Error>>
    // where
    //     Self: Send + Sync + 'static,
    // {
    //     let this = self.clone();
    //     tokio::spawn(async move {
    //         loop {
    //             let event = input.recv().await.map_err(|e| Error(e.to_string()))?;
    //             let this = this.clone();
    //             match event {
    //                 PipelineEvent::Value(input) => {
    //                     tracing::debug!("INPUT: {:?}", input);
    //                     let event = match this.forward(input, config.clone()).await {
    //                         Ok(event) => event,
    //                         Err(e) => {
    //                             output
    //                                 .send(PipelineEvent::Error(e.clone()))
    //                                 .map_err(|e| Error(e.to_string()))?;
    //                             return Err(e);
    //                         }
    //                     };
    //                     let x = event.try_into_string_array().unwrap();
    //                     for x in x {
    //                         tracing::debug!("SEND OUTPUT: {:?}", x);
    //                         output
    //                             .send(PipelineEvent::Value(PipelineValue::String(x)))
    //                             .map_err(|e| Error(e.to_string()))?;
    //                     }
    //                     output
    //                         .send(PipelineEvent::Finish)
    //                         .map_err(|e| Error(e.to_string()))?;
    //                 }
    //                 PipelineEvent::Finish => {
    //                     output
    //                         .send(PipelineEvent::Finish)
    //                         .map_err(|e| Error(e.to_string()))?;
    //                 }
    //                 PipelineEvent::Error(e) => {
    //                     output
    //                         .send(PipelineEvent::Error(e.clone()))
    //                         .map_err(|e| Error(e.to_string()))?;
    //                     return Err(e);
    //                 }
    //                 PipelineEvent::Close => {
    //                     output
    //                         .send(PipelineEvent::Close)
    //                         .map_err(|e| Error(e.to_string()))?;
    //                     break;
    //                 }
    //             }
    //         }
    //         Ok(())
    //     })
    // }

    fn name(&self) -> &'static str {
        "cg3::sentences"
    }
}

// [spec:drt:sem:cg3.mwesplit]
#[async_trait]
impl CommandRunner for Mwesplit {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;

        let output = self
            .worker
            .call(input)
            .await
            .map_err(|e| Error::msg(format!("cg3::mwesplit: {e}")))?;

        Ok(output.unwrap_or_else(|| "".to_string()).into())
    }

    fn name(&self) -> &'static str {
        "cg3::mwesplit"
    }
}

// [spec:drt:sem:cg3.vislcg3]
/// Runs a Constraint Grammar (CG-3) grammar over its input, a CG3 stream, and
/// outputs the stream as the grammar's rules leave it. Outputs an empty string
/// if the engine fails on an input.
///
/// `model_path` names the grammar in the bundle's assets, textual or binary.
/// `config` sets how it runs.
#[derive(facet::Facet)]
pub struct Vislcg3 {
    #[facet(opaque)]
    _context: Arc<Context>,
    #[facet(opaque)]
    worker: Worker<String, Option<String>>,
}

// [spec:drt:req:cg3.vislcg3.trace]
// [spec:drt:req:cg3.vislcg3-config]
/// How `cg3.vislcg3` runs its grammar.
#[rt_struct(module = "cg3")]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Vislcg3Config {
    /// Whether to trace, as `vislcg3 --trace` does: readings carry a tag for
    /// each rule that touched them, such as `SELECT:12` for a rule on line 12,
    /// and readings a rule removed stay in the output behind a `;`. Off when
    /// there is no `config`, or it leaves `trace` out.
    #[serde(default)]
    trace: bool,
}

// [spec:drt:req:cg3.vislcg3.model]
// [spec:drt:req:cg3.vislcg3.trace]
#[rt_command(
    module = "cg3",
    name = "vislcg3",
    output = "String",
    kind = "cg3",
    args = [
        model_path = "Path",
        config? = "Vislcg3Config",
    ]
)]
impl Vislcg3 {
    /// Builds the command from its `model_path` and optional `config`
    /// arguments, loading the grammar or sharing one already loaded from the
    /// same file, and starts the worker thread it runs on. Fails if
    /// `model_path` is missing, `config` is not a `Vislcg3Config`, or the
    /// grammar does not load.
    pub async fn new(
        context: Arc<Context>,
        mut kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, super::Error> {
        tracing::debug!("Creating vislcg3");

        let model_path = kwargs
            .remove("model_path")
            .and_then(|x| x.value)
            .and_then(|x| x.try_as_string())
            .ok_or_else(|| {
                Error::msg("model_path missing").at("pipeline.json", "/args/model_path")
            })?;

        let config = match kwargs
            .remove("config")
            .and_then(|x| x.value)
            .map(|x| x.try_as_json())
        {
            Some(Ok(c)) => {
                let config: Vislcg3Config = serde_json::from_value(c)
                    .map_err(|e| Error::wrap(e).at("pipeline.json", "/args/config"))?;
                Some(config)
            }
            Some(Err(e)) => {
                return Err(Error::msg(format!("config arg is not valid JSON: {}", e))
                    .at("pipeline.json", "/args/config"));
            }
            None => None,
        };
        let config = config.unwrap_or_default();

        let identity = context.file_identity(&model_path)?;
        let core = match cache_peek(&GRAMMAR_CACHE, &identity) {
            Some(core) => {
                tracing::debug!("CG-3 grammar core shared from cache: {model_path}");
                core
            }
            None => {
                let mapped_model = context.memory_map_file(&model_path).await?;

                // Load before spawning the worker: a grammar that won't parse
                // is a failure of *this* command, and has to surface as one
                // instead of taking down a detached thread whose panic only
                // shows up later as a dead channel in `forward`. The
                // single-flight lookup runs inside the same blocking task, so
                // a racing constructor waits there for the first load instead
                // of repeating it.
                let label = model_path.clone();
                crate::util::spawn_blocking(move || {
                    cache_get_or_load(&GRAMMAR_CACHE, identity, || -> Result<_, Error> {
                        let model_bytes = mapped_model.as_slice().map_err(|e| {
                            Error::msg(format!("could not map CG-3 grammar {label}: {e}"))
                        })?;
                        let core = load_grammar_core(&model_bytes, &label)?;
                        tracing::debug!("loaded CG-3 grammar core: {label}");
                        Ok(core)
                    })
                })
                .await
                .map_err(|e| {
                    Error::msg(format!("grammar load task failed: {e}"))
                        .at("pipeline.json", "/args/model_path")
                })?
                .map_err(|e| e.at("pipeline.json", "/args/model_path"))?
            }
        };

        let applicator = Applicator::from_core(core);
        applicator.set_trace(config.trace);

        let worker = Worker::spawn("cg3::vislcg3", move || {
            move |input: String| applicator.run(&input)
        })
        .map_err(Error::wrap)?;

        Ok(Arc::new(Self {
            _context: context,
            worker,
        }) as _)
    }
}

// [spec:drt:sem:cg3.vislcg3]
#[async_trait]
impl CommandRunner for Vislcg3 {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;

        let output = self
            .worker
            .call(input)
            .await
            .map_err(|e| Error::msg(format!("cg3::vislcg3: {e}")))?;

        Ok(output.unwrap_or_else(|| "".to_string()).into())
    }

    fn name(&self) -> &'static str {
        "cg3::vislcg3"
    }
}

/// Outputs a JSON array with an entry for each line of its input, a CG3
/// stream, that the `CG_LINE` pattern matches: an array of the match's nine
/// capture groups, the whole match first, with `null` for each group that did
/// not take part. The pattern is matched against one line at a time, so no
/// entry runs on into the next line.
#[derive(facet::Facet)]
pub struct ToJson {
    #[facet(opaque)]
    _context: Arc<Context>,
}

#[rt_command(module = "cg3", name = "to_json", output = "Json")]
impl ToJson {
    /// Builds the command, which takes no arguments.
    pub async fn new(
        _context: Arc<Context>,
        _kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, super::Error> {
        Ok(Arc::new(Self { _context }))
    }
}

// [spec:drt:req:cg3.to-json]
#[async_trait]
impl CommandRunner for ToJson {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;

        let results = input
            .lines()
            .filter_map(|line| CG_LINE.captures(line))
            .map(|x| x.iter().map(|x| x.map(|x| x.as_str())).collect::<Vec<_>>())
            .collect::<Vec<_>>();

        Ok(PipelineValue::Json(serde_json::to_value(&results).map_err(Error::wrap)?).into())
    }

    fn name(&self) -> &'static str {
        "cg3::to_json"
    }
}

// [spec:drt:req:cg3.to-json]
/// One whole line of a CG3 stream, without its line break, its kind told by
/// which groups take part: 2 is a cohort's word form; 3, 4 and 5 are a
/// reading's indentation, quoted base form and tags; 6 is a blank's text
/// after the `:`; 7 is `<STREAMCMD:FLUSH>`; and 8 is a reading removed under
/// trace, `;` included. Group 1 is the line. A word-form or reading line
/// that does not parse still matches, the groups of the parts it lacks
/// taking no part.
pub static CG_LINE: Lazy<Regex> = Lazy::<Regex>::new(|| {
    Regex::new(
        r#"(?x)
        ^(
            # The word form runs from the first `"<` to the first `>"`, as
            # `Output::iter` reads it, so none is taken from a line whose
            # first `>"` comes before its `"<`: the text before that `"<`
            # holds no `>"` and does not end in `>`.
            "(?: (?:[^>]|>+[^>"])*? " )?? <(.*?)>" .*
          | ".*
          | (\t+) (?: ("[^"]*"\S*) ((?:\s+\S+)*) \s* | .* )
          | :(.*)
          | (<STREAMCMD:FLUSH>)
          | (;\t+.*)
        )$"#,
    )
    .unwrap()
});

#[cfg(test)]
mod phon_tag_tests;

#[cfg(test)]
mod display_tests;

#[cfg(test)]
mod break_before_tests;

#[cfg(test)]
mod sentences_tests {
    use super::*;

    const SOUTH_SAMI: &str = "\"<Gïelejarngi>\"\n\t\"gïelejarnge\" N Sem/Plc Pl Gen <W:0.0> @>N #1->2 \"gïelejarngi\"phon\n: \n\"<darjomh>\"\n\t\"darjome\" N Sem/Feat Pl Nom <W:0.0> @SUBJ> #2->3 \"darjomh\"phon\n: \n\"<viehkiehtieh>\"\n\t\"viehkiehtidh\" <mv> V TV Ind Prs Pl3 <W:0.0> @FMV #3->0 \"viehkiehtieh\"phon\n: \n\"<saemien>\"\n\t\"saemien\" A Attr <W:0.0> @>N #4->5 \"saemien\"phon\n: \n\"<gïelem>\"\n\t\"gïele\" N Sem/Lang_Tool Sg Acc <W:0.0> @<OBJ #5->3 \"gïelem\"phon\n: \n\"<våajnoes>\"\n\t\"våajnoes\" Adv <W:0.0> @<ADVL #6->3 \"våajnoes\"phon\n: \n\"<darjodh>\"\n\t\"darjodh\" <mv> V TV Inf <W:0.0> @IMV #7->3 \"darjodh\"phon\n: \n\"<voengesne>\"\n\t\"voenge\" N Sem/Plc-abstr Sg Ine <W:0.0> @<ADVL #8->7 \"voengesne\"phon\n\"<.>\"\n\t\".\" CLB <W:0.0> #9->3 \".\"phon\n: \n\"<Gïelejarngh>\"\n\t\"gïelejarnge\" N Sem/Plc Pl Nom <W:0.0> @SUBJ> #1->5 \"gïelejarngh\"phon\n: \n\"<sijjen>\"\n\t\"sijjieh\" Pron Logo Pl3 Gen <W:0.0> @>N #2->3 \"sijjen\"phon\n: \n\"<gïeledajvh>\"\n\t\"gïeledajve\" N Sem/Plc Pl Nom <W:0.0> @SUBJ> #3->5 \"gïeledajvh\"phon\n: \n\"<våaroeminie>\"\n\t\"våarome\" N Sem/Semcon Ess <W:0.0> @ADVL> #4->5 \"våaroeminie\"phon\n: \n\"<utnieh>\"\n\t\"utnedh\" <mv> V <TH-Acc-Any><RO-Ess-Any> TV Ind Prs Pl3 <W:0.0> @FMV #5->0 \"utnieh\"phon\n\"<,>\"\n\t\",\" CLB <W:0.0> #6->7 \",\"phon\n: \n\"<jïh>\"\n\t\"jïh\" CC <W:0.0> @CNP #7->5 \"jïh\"phon\n: \n\"<råajvarimmiejgujmie>\"\n\t\"råajvarimmie\" N Sem/Act Pl Com NoUml <W:0.0> @<ADVL #8->5 \"råajvarimmiejgujmie\"phon\n: \n\"<nierhkieh>\"\n\t\"nïerhkedh\" <mv> V TV Ind Prs Pl3 Uml <W:0.0> @FMV #9->5 \"nierhkieh\"phon\n: \n\"<mah>\"\n\t\"mij\" Pron Interr Pl Nom <W:0.0> @SUBJ> #10->11 \"mah\"phon\n: \n\"<leah>\"\n\t\"lea\" <aux> V IV Ind Prs Pl3 <W:0.0> @FAUX #11->5 \"leah\"phon\n: \n\"<daerpiesvoetide>\"\n\t\"daerpiesvoete\" N Sem/Perc-phys Pl Acc <W:0.0> @OBJ> #12->13 \"daerpiesvoetide\"phon\n: \n\"<sjïehtedamme>\"\n\t\"sjïehtedidh\" v1 <mv> V TV PrfPrc <W:0.0> @IMV #13->11 \"sjïehtedamme\"phon\n: \n\"<dejnie>\"\n\t\"dïhte\" Pron Dem Pl Ine <W:0.0> @>N #14->16 \"dejnie\"phon\n: \n\"<ovmessie>\"\n\t\"ovmessie\" A Attr <W:0.0> @>N #15->16 \"ovmessie\"phon\n: \n\"<dajvine>\"\n\t\"dajve\" N Sem/Plc Pl Ine <W:0.0> @<ADVL #16->13 \"dajvine\"phon\n\"<?>\"\n\t\"?\" CLB <W:0.0> #17->5 \"?\"phon\n";

    // [spec:drt:sem:cg3.sentences/test]
    #[test]
    fn south_sami_splits_into_two_sentences_surface() {
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let sentences = extract_sentences(SOUTH_SAMI, SentenceMode::SurfaceForm, &breakers);
        assert_eq!(
            sentences.len(),
            2,
            "expected 2 sentences (split on . and ?), got: {sentences:#?}"
        );
        assert!(
            sentences[0].ends_with('.'),
            "sentence 1 should retain its boundary '.', got: {:?}",
            sentences[0]
        );
        assert!(
            sentences[1].ends_with('?'),
            "sentence 2 should retain its boundary '?', got: {:?}",
            sentences[1]
        );
        assert!(
            sentences[1].contains(','),
            "comma should be retained mid-sentence, not split on, got: {:?}",
            sentences[1]
        );
    }

    // [spec:drt:req:cg3.sentences.mode+1/test]
    #[test]
    fn south_sami_splits_into_two_sentences_phonological() {
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let sentences = extract_sentences(SOUTH_SAMI, SentenceMode::PhonologicalForm, &breakers);
        assert_eq!(
            sentences.len(),
            2,
            "expected 2 sentences in phonological mode, got: {sentences:#?}"
        );
        assert!(sentences[0].ends_with('.'));
        assert!(sentences[1].ends_with('?'));
    }

    // [spec:drt:req:cg3.sentences.drt+1/test]
    #[test]
    fn break_tag_emits_sentinel() {
        let cg3 = "\"<Hello>\"\n\t\"Hello\" N <W:0.0> <DRT-BREAK-AFTER:500>\n\"<world>\"\n\t\"world\" N <W:0.0>\n\"<.>\"\n\t\".\" CLB <W:0.0>\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let sentences = extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers);
        assert_eq!(
            sentences,
            vec![
                "Hello".to_string(),
                "\x1FBREAK:500\x1F".to_string(),
                "world .".to_string(),
            ],
            "got: {sentences:#?}"
        );
    }

    // [spec:drt:req:cg3.sentences.drt+1/test]
    #[test]
    fn break_tag_without_sentence_punct_still_flushes() {
        let cg3 = "\"<foo>\"\n\t\"foo\" N <W:0.0> <DRT-BREAK-AFTER:250>\n\"<bar>\"\n\t\"bar\" N <W:0.0>\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let sentences = extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers);
        assert_eq!(
            sentences,
            vec![
                "foo".to_string(),
                "\x1FBREAK:250\x1F".to_string(),
                "bar".to_string(),
            ]
        );
    }

    // [spec:drt:req:cg3.sentences.drt+1/test]
    #[test]
    fn break_ms_reads_only_its_tag() {
        // Round-trip a cohort with the break tag and verify extraction.
        let cg3 = "\"<x>\"\n\t\"x\" N <W:0.0> <DRT-BREAK-AFTER:1234>\n";
        let output = Output::new(cg3);
        let cohort = output
            .iter()
            .filter_map(Result::ok)
            .find_map(|b| {
                if let Block::Cohort(c) = b {
                    Some(c)
                } else {
                    None
                }
            })
            .expect("cohort");
        assert_eq!(break_ms(&cohort, "<DRT-BREAK-AFTER:"), Some(1234));
        assert_eq!(break_ms(&cohort, "<DRT-BREAK-BEFORE:"), None);
    }

    // [spec:drt:req:cg3.sentences.drt+1/test]
    #[test]
    fn prosody_rate_synthesises_pace_in_opts() {
        let cg3 = "\"<Hello>\"\n\t\"Hello\" N <W:0.0> <DRT-PROSODY-RATE:fast>\n\"<world>\"\n\t\"world\" N <W:0.0> <DRT-PROSODY-RATE:fast>\n\"<.>\"\n\t\".\" CLB <W:0.0> <DRT-PROSODY-RATE:fast>\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let sentences = extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers);
        assert_eq!(sentences.len(), 1);
        let s = &sentences[0];
        // Both pace=1.25 (computed) and prosody-rate=fast (raw) appear.
        assert!(
            s.starts_with("\x1FOPTS:pace=1.25;prosody-rate=fast\x1F"),
            "got: {s:?}"
        );
        assert!(s.ends_with("Hello world ."), "got: {s:?}");
    }

    // [spec:drt:req:cg3.sentences.drt+1/test]
    #[test]
    fn no_drt_tag_means_no_opts_prefix() {
        let cg3 = "\"<Hello>\"\n\t\"Hello\" N <W:0.0>\n\"<.>\"\n\t\".\" CLB <W:0.0>\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let sentences = extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers);
        assert_eq!(sentences, vec!["Hello .".to_string()]);
    }

    // [spec:drt:req:cg3.sentences.drt+1/test]
    #[test]
    fn prosody_rate_and_break_combine() {
        let cg3 = "\"<Hello>\"\n\t\"Hello\" N <W:0.0> <DRT-PROSODY-RATE:slow> <DRT-BREAK-AFTER:500>\n\"<world>\"\n\t\"world\" N <W:0.0>\n\"<.>\"\n\t\".\" CLB <W:0.0>\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let sentences = extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers);
        assert_eq!(
            sentences,
            vec![
                "\x1FOPTS:pace=0.75;prosody-rate=slow\x1FHello".to_string(),
                "\x1FBREAK:500\x1F".to_string(),
                "world .".to_string(),
            ]
        );
    }

    // [spec:drt:req:cg3.sentences.drt+1/test]
    #[test]
    fn cohort_opts_collects_many_drt_tags() {
        let cg3 = "\"<a>\"\n\t\"a\" N <W:0.0> <DRT-PROSODY-RATE:fast> <DRT-VOICE-GENDER:female> <DRT-EMPHASIS:strong> <DRT-BREAK-AFTER:500>\n";
        let output = Output::new(cg3);
        let cohort = output
            .iter()
            .filter_map(Result::ok)
            .find_map(|b| {
                if let Block::Cohort(c) = b {
                    Some(c)
                } else {
                    None
                }
            })
            .expect("cohort");
        let opts = cohort_opts(&cohort);
        assert_eq!(opts.get("prosody-rate").map(String::as_str), Some("fast"));
        assert_eq!(opts.get("voice-gender").map(String::as_str), Some("female"));
        assert_eq!(opts.get("emphasis").map(String::as_str), Some("strong"));
        // DRT-BREAK-AFTER is consumed separately, not surfaced through cohort_opts.
        assert!(!opts.contains_key("break-after"));
    }

    // [spec:drt:req:cg3.sentences.drt+1/test]
    #[test]
    fn cohort_opts_percent_decodes() {
        let cg3 = "\"<a>\"\n\t\"a\" N <W:0.0> <DRT-PROSODY-CONTOUR:(0%25,+20Hz)%20(50%25,+30Hz)>\n";
        let output = Output::new(cg3);
        let cohort = output
            .iter()
            .filter_map(Result::ok)
            .find_map(|b| {
                if let Block::Cohort(c) = b {
                    Some(c)
                } else {
                    None
                }
            })
            .expect("cohort");
        let opts = cohort_opts(&cohort);
        assert_eq!(
            opts.get("prosody-contour").map(String::as_str),
            Some("(0%,+20Hz) (50%,+30Hz)")
        );
    }

    // [spec:drt:req:cg3.sentences.drt+1/test]
    #[test]
    fn multi_attr_opts_emits_sorted_keys() {
        let cg3 = "\"<Hello>\"\n\t\"Hello\" N <W:0.0> <DRT-VOICE-GENDER:female> <DRT-PROSODY-RATE:fast> <DRT-EMPHASIS:strong>\n\"<.>\"\n\t\".\" CLB <W:0.0>\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let sentences = extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers);
        assert_eq!(sentences.len(), 1);
        // BTreeMap → alphabetical key order, with synthesised `pace` inserted first.
        assert!(
            sentences[0].starts_with(
                "\x1FOPTS:pace=1.25;emphasis=strong;prosody-rate=fast;voice-gender=female\x1F"
            ),
            "got: {:?}",
            sentences[0]
        );
    }

    // [spec:drt:def:cg3.stream/test]
    /// A blank line used to parse as `Block::Text("")` — a null wearing the name
    /// of a pass-through line. Downstream that surfaced as a stray `;` on the end
    /// of blanktag's output, since blanktag marks `Text` as not-part-of-the-stream.
    #[test]
    fn a_blank_line_is_not_a_text_block() {
        let cg3 = "\"<nuvviDspeller>\"\n\t\"x\" ?\n:\\n\n\n";

        let blocks = Output::new(cg3)
            .iter()
            .map(|b| format!("{:?}", b.expect("parse")))
            .collect::<Vec<_>>();

        assert_eq!(blocks.len(), 2, "got: {blocks:#?}");
        assert!(blocks[0].starts_with("Cohort("), "got: {:?}", blocks[0]);
        assert_eq!(blocks[1], r#"Escaped("\\n")"#);
    }

    // [spec:drt:def:cg3.stream.blocks/test]
    // [spec:drt:req:cg3.stream.iter+1/test]
    /// `;\t…` is CG_LINE group 8 — a reading a rule removed under `--trace`,
    /// not a foreign line. It belongs to its cohort, in stream position.
    #[test]
    fn a_traced_removed_reading_belongs_to_its_cohort() {
        let cg3 = concat!(
            "\"<Mun>\"\n",
            "\t\"mun\" Pron Sg1 Nom\n",
            ";\t\"mun\" Pron Sg1 Gen\n",
            "\t\"mun\" Pron Sg1 Acc\n",
        );

        let output = Output::new(cg3);
        let blocks = output.iter().collect::<Result<Vec<_>, _>>().expect("parse");
        assert_eq!(blocks.len(), 1, "got: {blocks:#?}");

        let Block::Cohort(cohort) = &blocks[0] else {
            panic!("got: {blocks:#?}")
        };

        // In position — not deferred past the cohort the way a text block is.
        assert_eq!(
            cohort
                .readings
                .iter()
                .map(|r| (*r.tags.last().unwrap(), r.removed, r.depth))
                .collect::<Vec<_>>(),
            vec![("Nom", false, 1), ("Gen", true, 1), ("Acc", false, 1)]
        );
        assert_eq!(cohort.kept().count(), 2);
    }

    // [spec:drt:def:cg3.stream/test]
    #[test]
    fn a_stream_command_is_not_foreign_text() {
        let output = Output::new("<STREAMCMD:FLUSH>\n");
        let blocks = output.iter().collect::<Result<Vec<_>, _>>().expect("parse");

        assert!(
            matches!(blocks.as_slice(), [Block::StreamCmd("<STREAMCMD:FLUSH>")]),
            "got: {blocks:#?}"
        );
    }

    // [spec:drt:req:cg3.stream.display+1/test]
    /// The point of giving these their own variants: a trace stream survives a
    /// parse/re-emit round trip unchanged, `;` prefixes and flush included.
    #[test]
    fn a_trace_stream_round_trips() {
        let cg3 = concat!(
            "\"<Mun>\"\n",
            "\t\"mun\" Pron Sg1 Nom\n",
            ";\t\"mun\" Pron Sg1 Gen\n",
            ";\t\t\"mun\" Pron Sg1 Ess\n",
            ":\\n\n",
            "<STREAMCMD:FLUSH>\n",
        );

        assert_eq!(Output::new(cg3).to_string(), cg3);
    }

    // [spec:drt:req:cg3.stream.text/test]
    /// A CLB the grammar removed must not still break the sentence — that is
    /// exactly the disambiguation the rule just rejected.
    #[test]
    fn a_removed_clb_does_not_split_the_sentence() {
        let cg3 = concat!(
            "\"<foo>\"\n",
            "\t\"foo\" N Sg Nom\n",
            ": \n",
            "\"<.>\"\n",
            ";\t\".\" CLB\n",
            "\t\".\" N Sg Nom\n",
            ": \n",
            "\"<bar>\"\n",
            "\t\"bar\" N Sg Nom\n",
        );

        let output = Output::new(cg3);
        let sentences = output
            .sentences()
            .collect::<Result<Vec<_>, _>>()
            .expect("parse");

        // Treating the removed CLB as live would split this into two.
        assert_eq!(sentences, vec!["foo . bar"]);
    }

    // [spec:drt:req:cg3.sentences.drt+1/test]
    /// `cohort_opts` is first-wins, so a removed reading's `<DRT-*>` tag could
    /// otherwise shadow the kept reading's value.
    #[test]
    fn a_removed_reading_does_not_shadow_drt_opts() {
        let cg3 = concat!(
            "\"<Hello>\"\n",
            ";\t\"Hello\" N <DRT-PROSODY-RATE:slow>\n",
            "\t\"Hello\" N <W:0.0> <DRT-PROSODY-RATE:fast>\n",
            "\"<.>\"\n",
            "\t\".\" CLB <W:0.0>\n",
        );

        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let sentences = extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers);

        assert_eq!(sentences.len(), 1);
        assert!(
            sentences[0].starts_with("\x1FOPTS:pace=1.25;prosody-rate=fast\x1F"),
            "got: {:?}",
            sentences[0]
        );
    }

    // [spec:drt:def:cg3.stream/test]
    /// Blank lines are dropped wherever they appear, not just at end of stream.
    #[test]
    fn blank_lines_between_cohorts_are_dropped() {
        let cg3 = "\n\"<a>\"\n\t\"a\" N\n\n\n\"<b>\"\n\t\"b\" N\n\n";

        let cohorts = Output::new(cg3)
            .iter()
            .filter_map(Result::ok)
            .map(|b| match b {
                Block::Cohort(c) => format!("cohort:{}", c.word_form),
                Block::Escaped(t) => format!("escaped:{t}"),
                Block::StreamCmd(t) => format!("streamcmd:{t}"),
                Block::Text(t) => format!("text:{t}"),
            })
            .collect::<Vec<_>>();

        assert_eq!(cohorts, vec!["cohort:a", "cohort:b"]);
    }
}

/// A command whose resource runs on a worker thread is shared — one instance
/// behind an `Arc` serves every pipeline handle built from it — so concurrent
/// `forward()` calls must never be handed each other's output. `mwesplit` is
/// the only such command that needs no model file, so it stands in for all of
/// them here; the mechanism itself is tested in `crate::util::worker`.
#[cfg(all(test, feature = "fs"))]
mod worker_attribution_tests {
    use super::*;
    use crate::modules::DataRef;

    fn test_context() -> Arc<Context> {
        Arc::new(Context {
            data: DataRef::Path(std::path::PathBuf::from(".")),
            dev: false,
            base_path: None,
        })
    }

    fn cg3_input(word: &str) -> String {
        format!("\"<{word}>\"\n\t\"{word}\" N <W:0.0>\n")
    }

    // [spec:drt:sem:cg3.mwesplit/test]
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_callers_each_receive_their_own_output() {
        let cmd = Mwesplit::new(test_context(), HashMap::new())
            .await
            .expect("mwesplit command");

        let words: Vec<String> = (0..8).map(|i| format!("cohortnumber{i}")).collect();

        let mut tasks = Vec::new();
        for word in words.clone() {
            let cmd = cmd.clone();
            tasks.push(tokio::spawn(async move {
                let out = cmd
                    .forward(
                        PipelineValue::String(cg3_input(&word)),
                        Arc::new(serde_json::Value::Null),
                    )
                    .await
                    .expect("forward");
                let out = out.into_iter().next().expect("one value");
                (word, out.try_into_string().expect("string output"))
            }));
        }

        for task in tasks {
            let (word, output) = task.await.expect("join");
            assert!(
                output.contains(&format!("\"<{word}>\"")),
                "caller for {word:?} got: {output:?}"
            );
            for other in &words {
                if other != &word {
                    assert!(
                        !output.contains(&format!("\"<{other}>\"")),
                        "caller for {word:?} received {other:?}'s output: {output:?}"
                    );
                }
            }
        }
    }

    // [spec:drt:sem:cg3.mwesplit/test]
    /// A caller that gives up (cancelled forward, dropped stream) after its
    /// input reached the worker must not leave its output behind for whoever
    /// asks next.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn abandoned_forward_does_not_poison_the_next_caller() {
        let cmd = Mwesplit::new(test_context(), HashMap::new())
            .await
            .expect("mwesplit command");

        // Big enough that the worker is still busy when the caller walks away.
        let abandoned_input = (0..4000)
            .map(|i| cg3_input(&format!("abandonedword{i}")))
            .collect::<String>();

        let abandoned = tokio::time::timeout(
            std::time::Duration::from_millis(5),
            cmd.clone().forward(
                PipelineValue::String(abandoned_input),
                Arc::new(serde_json::Value::Null),
            ),
        )
        .await;
        assert!(
            abandoned.is_err(),
            "the first forward should have timed out"
        );

        // Give the worker time to finish the abandoned request.
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;

        let output = cmd
            .clone()
            .forward(
                PipelineValue::String(cg3_input("secondcaller")),
                Arc::new(serde_json::Value::Null),
            )
            .await
            .expect("forward")
            .into_iter()
            .next()
            .expect("one value")
            .try_into_string()
            .expect("string output");

        // Keep the failure message readable: the wrong output here is the
        // 4000-cohort stream.
        let preview = output.chars().take(120).collect::<String>();
        assert!(
            output.contains("\"<secondcaller>\"") && !output.contains("abandonedword"),
            "second caller received the abandoned caller's output, starting: {preview:?}"
        );
    }
}
