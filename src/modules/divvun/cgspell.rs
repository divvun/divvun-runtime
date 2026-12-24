use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    path::Path,
    sync::{Arc, LazyLock},
};

use crate::modules::cg3::{self, Block};
use async_trait::async_trait;
use divvun_fst::{
    speller::{HfstSpeller, Speller, SpellerConfig, suggestion::Suggestion},
    transducer::{
        ErrorModel, Transducer as _, TransducerError, TransducerLoader as _, hfst::HfstTransducer,
    },
    vfs::Filesystem,
};
use divvun_runtime_macros::rt_command;
use rayon::iter::{IntoParallelRefIterator as _, ParallelIterator as _};
use regex::Regex;

use crate::util::cg_text::unescape_form;
use crate::{ast, modules::Error, modules::spell::config::speller_config};

use super::super::{CommandRunner, Context, FstLoader, PipelineValue, PipelineValues};

/// Spell-checks a CG3 stream: replaces the readings of each cohort the
/// analyser did not know (one with a kept reading tagged `?` or `+?`) with
/// readings for the speller's suggestions for its word form, and outputs the
/// stream.
///
/// Each suggestion gives a reading for each analysis the acceptor has for it
/// (or, failing that, for it de-capitalised), ending in
/// `<W:total> <WA:lexicon> <spelled> "suggestion"S`: the suggestion's weight,
/// the acceptor's share of that weight, and the suggestion itself. A compound
/// analysis, its parts joined with `#`, gives a reading for its last part and
/// subreadings for the others. A cohort this gives no readings for keeps its
/// own.
///
/// `acc_model_path` names the acceptor, the lexicon that analyses correct
/// words, an HFST transducer in the bundle's assets, and `err_model_path` the
/// error model, an HFST or a DHFST one.
///
/// With `check_first`, an unknown word the speller accepts gets one reading,
/// `"word" <correct>`, and no suggestions, for a pipeline whose tokenizer
/// gives every word as unknown.
#[derive(facet::Facet)]
pub struct Cgspell {
    #[facet(opaque)]
    _context: Arc<Context>,
    #[facet(opaque)]
    speller: Arc<LoadedSpeller>,
    /// Settings for the suggestion search. Any left out keep their defaults.
    #[facet(opaque)]
    config: SpellerConfig,
    /// Whether an unknown word the speller accepts is said to be correct
    /// rather than given suggestions; false by default.
    check_first: bool,
}

/// An acceptor and an error model loaded as one speller, with what the
/// command reads off the acceptor's alphabet.
struct LoadedSpeller {
    speller: Arc<dyn Speller + Send + Sync>,
    tags: TagSymbols,
    /// Whether the acceptor's alphabet has a space, i.e. whether it can hold
    /// multi-word entries at all.
    lexicon_has_space: bool,
}

impl LoadedSpeller {
    // [spec:drt:req:divvun.cgspell.error-model]
    fn new(acceptor: HfstTransducer, error_model: ErrorModel) -> LoadedSpeller {
        // Read before `HfstSpeller::new`, which adds the error model's symbols
        // to the acceptor's alphabet.
        let key_table = acceptor.alphabet().key_table();
        let lexicon_has_space = key_table.iter().any(|sym| &**sym == " ");
        let tags = TagSymbols::new(key_table.iter().map(|sym| &**sym));
        let speller: Arc<dyn Speller + Send + Sync> = match error_model {
            ErrorModel::Hfst(error_model) => HfstSpeller::new(error_model, acceptor),
            ErrorModel::Dhfst(error_model) => HfstSpeller::new(error_model, acceptor),
        };
        LoadedSpeller {
            speller,
            tags,
            lexicon_has_space,
        }
    }
}

// [spec:drt:def:divvun.cgspell.models+1]
impl FstLoader for HfstTransducer {
    fn from_files<FS: Filesystem>(files: &FS, path: &Path) -> Result<Self, TransducerError> {
        HfstTransducer::from_path(files, path)
    }
}

// [spec:drt:req:divvun.cgspell.error-model]
impl FstLoader for ErrorModel {
    fn from_files<FS: Filesystem>(files: &FS, path: &Path) -> Result<Self, TransducerError> {
        ErrorModel::from_path(files, path)
    }
}

/// The acceptor's multi-character symbols, i.e. its CG tags.
///
/// An analysis reaches us as one joined string ("viessu N Sg Nom"), so the only
/// reliable way to tell a tag from literal lemma text is to check it against
/// the transducer's own symbol table. divvun-gramcheck's `is_cg_tag` takes
/// every symbol longer than one codepoint for a tag, but some lexicons spell
/// words with such symbols: Ter Sami's `е̄`, Yup'ik's `ng`. A tag has a
/// separator in it (" Sg", "+Sg"), so a symbol of letters and marks alone is
/// lemma material.
#[derive(Debug)]
pub(super) struct TagSymbols {
    symbols: HashSet<String>,
    /// Longest symbol in bytes, so lookups only probe plausible slices.
    max_len: usize,
    /// Byte values a symbol can start with, to skip positions cheaply.
    first_bytes: [bool; 256],
}

impl TagSymbols {
    pub(super) fn new<'a>(key_table: impl IntoIterator<Item = &'a str>) -> Self {
        static LETTERS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^[\p{L}\p{M}]+$").expect("the pattern is valid"));

        let symbols: HashSet<String> = key_table
            .into_iter()
            .filter(|sym| sym.chars().count() > 1 && !LETTERS.is_match(sym))
            .map(str::to_string)
            .collect();

        let max_len = symbols.iter().map(String::len).max().unwrap_or(0);
        let mut first_bytes = [false; 256];
        for sym in symbols.iter() {
            first_bytes[sym.as_bytes()[0] as usize] = true;
        }

        Self {
            symbols,
            max_len,
            first_bytes,
        }
    }

    // [spec:drt:req:divvun.cgspell.readings+1]
    /// Split an analysis into its lemma and its trailing tags.
    ///
    /// Tags only ever follow the lemma, so the lemma ends at the first position
    /// from which the rest of the analysis parses entirely as tag symbols.
    /// Lemmas may themselves contain spaces (multiword entries), which is why
    /// this can't just split on whitespace (#50).
    pub(super) fn split_lemma<'a>(&self, analysis: &'a str) -> (&'a str, Vec<&'a str>) {
        let len = analysis.len();
        if self.symbols.is_empty() || len == 0 {
            return (analysis, Vec::new());
        }

        // is_tail[i] == "analysis[i..] is nothing but tags"
        let mut is_tail = vec![false; len + 1];
        is_tail[len] = true;
        let mut lemma_end = len;

        for start in (0..len).rev() {
            if !self.starts_symbol(analysis, start) {
                continue;
            }
            if self.match_symbol(analysis, start, &is_tail).is_some() {
                is_tail[start] = true;
                lemma_end = start;
            }
        }

        let mut tags = Vec::new();
        let mut pos = lemma_end;
        while let Some(end) = self.match_symbol(analysis, pos, &is_tail) {
            tags.push(&analysis[pos..end]);
            pos = end;
        }

        (&analysis[..lemma_end], tags)
    }

    fn starts_symbol(&self, analysis: &str, start: usize) -> bool {
        analysis.is_char_boundary(start) && self.first_bytes[analysis.as_bytes()[start] as usize]
    }

    /// Longest symbol at `start` whose end also begins a pure-tag tail.
    fn match_symbol(&self, analysis: &str, start: usize, is_tail: &[bool]) -> Option<usize> {
        if start >= analysis.len() {
            return None;
        }
        let limit = (start + self.max_len).min(analysis.len());
        (start + 1..=limit).rev().find(|&end| {
            is_tail[end]
                && analysis.is_char_boundary(end)
                && self.symbols.contains(&analysis[start..end])
        })
    }
}

#[rt_command(
    module = "divvun",
    name = "cgspell",
    output = "String",
    kind = "cg3",
    args = [err_model_path = "Path", acc_model_path = "Path", config? = "SpellerConfig", check_first? = "Bool"]
)]
impl Cgspell {
    // [spec:drt:req:divvun.cgspell.models-errors+1]
    // [spec:drt:req:divvun.cgspell.config-errors]
    // [spec:drt:def:divvun.cgspell.models+1]
    // [spec:drt:req:divvun.cgspell.error-model]
    // [spec:drt:def:divvun.cgspell.config]
    // [spec:drt:req:divvun.cgspell.check-first]
    /// Builds the command from its `acc_model_path`, `err_model_path` and
    /// optional `config` and `check_first` arguments, loading the speller or
    /// sharing one already loaded from the same two files. Fails if a path is
    /// missing, a model does not load, `config` is not a speller configuration,
    /// or `check_first` is not a boolean.
    pub async fn new(
        context: Arc<Context>,
        mut kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, Error> {
        let acc_model_path = kwargs
            .remove("acc_model_path")
            .and_then(|x| x.value)
            .and_then(|x| x.try_as_string())
            .ok_or_else(|| {
                Error::msg("acc_model_path missing").at("pipeline.json", "/args/acc_model_path")
            })?;
        let err_model_path = kwargs
            .remove("err_model_path")
            .and_then(|x| x.value)
            .and_then(|x| x.try_as_string())
            .ok_or_else(|| {
                Error::msg("err_model_path missing").at("pipeline.json", "/args/err_model_path")
            })?;
        let mut config = speller_config(kwargs.remove("config").and_then(|x| x.value))?;
        let check_first = match kwargs.remove("check_first").and_then(|x| x.value) {
            None => false,
            Some(value) => value.try_as_bool().ok_or_else(|| {
                Error::msg("check_first is neither true nor false")
                    .at("pipeline.json", "/args/check_first")
            })?,
        };

        // Enable verbose mode so each suggestion carries its weight breakdown
        // (lexicon/mutator/reweight). The lexicon component feeds the <WA:> tag
        // instead of a bogus re-analysis weight (#73).
        config.verbose = true;

        let cache_key = format!(
            "{}|{}",
            context.file_identity(&acc_model_path)?,
            context.file_identity(&err_model_path)?
        );
        let speller =
            crate::util::asset_cache::cache_get_or_load(&SPELLER_CACHE, cache_key, || {
                let acceptor = context.load_fst::<HfstTransducer>(&acc_model_path)?;
                let error_model = context.load_fst::<ErrorModel>(&err_model_path)?;
                tracing::debug!(
                    "loaded speller: {acc_model_path} + {err_model_path} ({})",
                    error_model.format()
                );
                Ok::<_, Error>(Arc::new(LoadedSpeller::new(acceptor, error_model)))
            })?;

        Ok(Arc::new(Self {
            _context: context,
            speller,
            config,
            check_first,
        }) as _)
    }

    // [spec:drt:req:divvun.cgspell.is-correct+1]
    // [spec:drt:req:divvun.cgspell.is-correct-input]
    /// Whether the acceptor holds `word` as a single entry, looked up directly
    /// without running the pipeline. A string with a space in it is accepted
    /// only as a multi-word entry, and one with no letter in it, such as a
    /// number or punctuation, is accepted, as the speller checks words alone.
    /// Fails on the empty string.
    pub fn is_correct(&self, word: &str) -> Result<bool, Error> {
        if word.is_empty() {
            return Err(Error::msg("the word to check is empty"));
        }
        if !may_be_entry(word, self.speller.lexicon_has_space) {
            return Ok(false);
        }
        let speller = Arc::clone(&self.speller.speller);
        Ok(speller.is_correct_with_config(word, &self.config))
    }
}

// [spec:drt:req:divvun.cgspell.is-correct+1]
/// Whether `word` could be an entry of an acceptor, judging by its whitespace
/// alone. Characters outside the alphabet fall back to its unknown symbol, or
/// to epsilon when it has none, so a space could otherwise match where the
/// acceptor has no space at all. Entries are joined with a plain space, never
/// any other whitespace.
fn may_be_entry(word: &str, lexicon_has_space: bool) -> bool {
    word.chars().all(|c| {
        if c == ' ' {
            lexicon_has_space
        } else {
            !c.is_whitespace()
        }
    })
}

/// Process-wide cache of loaded spellers, keyed by the identities of both
/// model files. Sibling of the tokenizer core cache in modules::hfst.
static SPELLER_CACHE: std::sync::LazyLock<crate::util::asset_cache::AssetCache<LoadedSpeller>> =
    std::sync::LazyLock::new(Default::default);

// [spec:drt:req:divvun.cgspell.readings+1]
fn do_cgspell(loaded: &LoadedSpeller, word: &str, config: &SpellerConfig) -> String {
    tracing::debug!("cgspell processing word: {}", word);
    let LoadedSpeller { speller, tags, .. } = loaded;
    let suggestions = Arc::clone(speller).suggest_with_config(word, config);

    tracing::debug!(
        "speller.suggest('{}') returned {} suggestions",
        word,
        suggestions.len()
    );

    suggestions
        .par_iter()
        .map(|sugg| {
            // Upstream libdivvun calls `speller->analyseSymbols(corrform, true)`,
            // which runs `Speller::analyseSymbols` -> `mode = Lookup`, a
            // lexicon-only traversal. `analyze_output` is `suggest(..)` with
            // tags, i.e. lexicon o errmodel, so it returns analyses of the
            // suggestion's spelling NEIGHBOURS as well as its own. Those leaked
            // readings are then tagged with this suggestion's "form"S, which
            // makes the CG stream claim e.g. that *cilgegohtet is an infinitive.
            let mut analyses = Arc::clone(speller).analyze_input(&sugg.value);
            if analyses.is_empty() {
                // The acceptor holds lower-case forms only, so a recased
                // suggestion ("Juohkehaš" at the start of a sentence) has no
                // lexicon-only analysis and would lose every reading -- which
                // deletes the suggestion outright. Retry de-capitalised.
                if let Some(lowered) = decapitalise(&sugg.value) {
                    analyses = Arc::clone(speller).analyze_input(&lowered);
                }
            }
            tracing::debug!(
                "  suggestion '{}' (weight: {}, details: {:?}) -> {} analyses",
                sugg.value,
                sugg.weight,
                sugg.weight_details,
                analyses.len()
            );
            print_readings(&analyses, sugg, tags)
        })
        .collect::<Vec<String>>()
        .join("")
}

// [spec:drt:req:divvun.cgspell.readings+1]
/// Lower-case the first character, or the whole string when it is all upper
/// case. Returns `None` when the form is already lower case.
fn decapitalise(form: &str) -> Option<String> {
    let mut chars = form.chars();
    let first = chars.next()?;
    if !first.is_uppercase() {
        return None;
    }
    let rest: String = chars.collect();
    if !rest.is_empty() && rest.chars().all(|c| !c.is_lowercase()) {
        return Some(form.to_lowercase());
    }
    Some(first.to_lowercase().collect::<String>() + &rest)
}

// [spec:drt:req:divvun.cgspell.readings+1]
pub(super) fn print_readings(
    analyses: &[Suggestion],
    sugg: &Suggestion,
    tags: &TagSymbols,
) -> String {
    let mut ret = String::new();
    let form = sugg.value.as_str();
    let weight = sugg.weight.0;
    // <WA:> is the suggestion's lexicon (acceptor) weight, taken from the
    // speller's own weight breakdown. Fall back to the per-analysis weight if
    // the breakdown is unavailable (e.g. verbose disabled) (#73).
    let analysis_weight = |fallback: f32| {
        sugg.weight_details
            .as_ref()
            .map(|d| d.lexicon_weight.0)
            .unwrap_or(fallback)
    };

    for analysis in analyses {
        let segments: Vec<&str> = analysis.value.split('#').collect();

        for (idx_from_end, segment) in segments.iter().rev().enumerate() {
            let depth = idx_from_end + 1;
            if segment.is_empty() {
                continue;
            }
            let (lemma, reading_tags) = tags.split_lemma(segment);

            ret.push_str(&"\t".repeat(depth));
            ret.push('"');
            ret.push_str(lemma);
            ret.push('"');
            // Symbols carry their own separator (" Sg" or "+Sg"), so they're
            // written back verbatim.
            for tag in reading_tags {
                ret.push_str(tag);
            }
            if depth == 1 {
                write!(
                    &mut ret,
                    " <W:{}> <WA:{}> <spelled> \"{}\"S",
                    weight,
                    analysis_weight(analysis.weight.0),
                    form
                )
                .unwrap();
            }
            ret.push('\n');
        }
    }

    ret
}

// [spec:drt:sem:divvun.cgspell+1]
/// Rewrite a CG stream, replacing the readings of unknown cohorts with whatever
/// `spell` produces for their word form. Every emitted line is newline
/// terminated exactly once, so cohorts stay flush against the blank that follows
/// them, as in the incoming stream.
///
/// `spell` is a parameter so the stream layout can be tested without a speller.
pub(super) fn render_stream(
    input: &str,
    mut spell: impl FnMut(&str) -> String,
) -> Result<String, Error> {
    let output = cg3::Output::new(input);
    let mut out = String::new();

    for thing in output.iter() {
        match thing.map_err(Error::wrap)? {
            Block::Cohort(c) => {
                writeln!(&mut out, "\"<{}>\"", c.word_form).map_err(Error::wrap)?;

                let is_unknown = c
                    .kept()
                    .any(|x| x.tags.contains(&"+?") || x.tags.contains(&"?"));

                let spelled = if is_unknown {
                    spell(c.word_form)
                } else {
                    String::new()
                };

                if is_unknown && !spelled.trim().is_empty() {
                    out.push_str(&spelled);
                } else {
                    // Known word, or an unknown word the speller produced no
                    // suggestions for: keep the original readings so the cohort
                    // doesn't silently lose its (unknown) analysis (#43).
                    // Display re-emits the `;` prefix for --trace removed
                    // readings; hand-rebuilding the line here would promote
                    // them to kept ones.
                    for x in &c.readings {
                        writeln!(&mut out, "{}", x).map_err(Error::wrap)?;
                    }
                }
            }
            Block::Escaped(x) => {
                out.push(':');
                out.push_str(x);
                out.push('\n');
            }
            Block::StreamCmd(x) | Block::Text(x) => {
                out.push_str(x);
                out.push('\n');
            }
        }
    }

    Ok(out)
}

// [spec:drt:sem:divvun.cgspell+1]
// [spec:drt:req:divvun.cgspell.check-first]
// [spec:drt:req:cg3.stream.text]
// [spec:drt:req:divvun.cgspell.abandoned]
// [spec:drt:req:module.blocking-errors]
#[async_trait]
impl CommandRunner for Cgspell {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;

        // Dropped with this future, which tells the words still to come that
        // nobody waits for them.
        let caller = Arc::new(());
        let waiting = Arc::downgrade(&caller);
        let out = crate::util::spawn_blocking_for("divvun::cgspell", move || {
            render_stream(&input, |word_form| {
                let word = unescape_form(word_form);
                let awaited = || waiting.strong_count() > 0;
                if self.check_first && awaited() && self.is_correct(&word).unwrap_or(false) {
                    format!("\t\"{word_form}\" <correct>\n")
                } else if awaited() {
                    do_cgspell(&self.speller, &word, &self.config)
                } else {
                    String::new()
                }
            })
        })
        .await??;
        drop(caller);

        Ok(out.into())
    }

    fn name(&self) -> &'static str {
        "divvun::cgspell"
    }
}

#[cfg(test)]
#[cfg(feature = "fs")]
mod abandoned_tests;

#[cfg(test)]
#[cfg(feature = "fs")]
pub(crate) mod is_correct_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// A cohort whose `?` reading the grammar removed.
    const REMOVED_UNKNOWN: &str = concat!(
        "\"<Mån>\"\n",
        ";\t\"mån\" ?\n",
        "\t\"mån\" Pron Sg1 Nom\n",
        ":\\n\n",
    );

    // [spec:drt:sem:divvun.cgspell+1/test]
    /// `is_unknown` must not fire on a `?` the grammar already removed.
    #[test]
    fn a_removed_unknown_reading_does_not_trigger_the_speller() -> Result<(), String> {
        fn step() -> Result<String, String> {
            render_stream(REMOVED_UNKNOWN, |wf| format!("\t\"{wf}\" N <spelled>\n"))
                .map_err(|e| e.to_string())
        }
        fn assert(rendered: Result<String, String>) -> Result<(), String> {
            match rendered {
                Ok(output) if output == REMOVED_UNKNOWN => Ok(()),
                other => Err(format!("rendered {other:?}, not {REMOVED_UNKNOWN:?}")),
            }
        }
        assert(step())
    }

    // [spec:drt:req:divvun.cgspell.is-correct+1/test]
    #[test]
    fn a_space_needs_one_in_the_alphabet() -> Result<(), String> {
        fn step() -> [bool; 3] {
            [
                may_be_entry("okta", false),
                may_be_entry("okta okta", false),
                may_be_entry("okta okta", true),
            ]
        }
        fn assert([word, spaced, spaced_in_alphabet]: [bool; 3]) -> Result<(), String> {
            if word && !spaced && spaced_in_alphabet {
                Ok(())
            } else {
                Err(format!(
                    "a word may be an entry: {word}; with a space, without one in the \
                     alphabet: {spaced}; with one: {spaced_in_alphabet}"
                ))
            }
        }
        assert(step())
    }

    // [spec:drt:req:divvun.cgspell.is-correct+1/test]
    #[test]
    fn other_whitespace_is_never_an_entry() -> Result<(), String> {
        fn step() -> Vec<String> {
            [
                "okta\tokta",
                "okta\u{a0}okta",
                "okta\nokta",
                "okta\u{2009}okta",
            ]
            .into_iter()
            .filter(|word| may_be_entry(word, true))
            .map(String::from)
            .collect()
        }
        fn assert(entries: Vec<String>) -> Result<(), String> {
            if entries.is_empty() {
                Ok(())
            } else {
                Err(format!("{entries:?} may be entries"))
            }
        }
        assert(step())
    }
}
