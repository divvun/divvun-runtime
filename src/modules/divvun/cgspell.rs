use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    sync::Arc,
};

use crate::modules::cg3::{self, Block};
use async_trait::async_trait;
use divvun_fst::{
    speller::{HfstSpeller, Speller, suggestion::Suggestion},
    transducer::{Transducer as _, hfst::HfstTransducer},
};
use divvun_runtime_macros::{rt_command, rt_struct};
use rayon::iter::{IntoParallelRefIterator as _, ParallelIterator as _};
use serde::{Deserialize, Serialize};

use crate::{ast, modules::Error};

use super::super::{CommandRunner, Context, PipelineValue, PipelineValues};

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
/// words, and `err_model_path` the error model; both are HFST transducers in
/// the bundle's assets.
#[derive(facet::Facet)]
pub struct Cgspell {
    #[facet(opaque)]
    _context: Arc<Context>,
    #[facet(opaque)]
    speller: Arc<dyn Speller + Send + Sync>,
    #[facet(opaque)]
    analyzer: Arc<dyn Speller + Send + Sync>,
    /// Settings for the suggestion search. Any left out keep their defaults.
    #[facet(opaque)]
    config: Option<divvun_fst::speller::SpellerConfig>,
    #[facet(opaque)]
    tags: TagSymbols,
    /// Whether the acceptor's alphabet has a space, i.e. whether it can hold
    /// multi-word entries at all.
    lexicon_has_space: bool,
}

/// The acceptor's multi-character symbols, i.e. its CG tags.
///
/// An analysis reaches us as one joined string ("viessu N Sg Nom"), so the only
/// reliable way to tell a tag from literal lemma text is to check it against
/// the transducer's own symbol table. This mirrors divvun-gramcheck's
/// `is_cg_tag`, which treats every symbol longer than one codepoint as a tag
/// and everything else as lemma material.
#[derive(Debug)]
struct TagSymbols {
    symbols: HashSet<String>,
    /// Longest symbol in bytes, so lookups only probe plausible slices.
    max_len: usize,
    /// Byte values a symbol can start with, to skip positions cheaply.
    first_bytes: [bool; 256],
}

impl TagSymbols {
    fn new<'a>(key_table: impl IntoIterator<Item = &'a str>) -> Self {
        let symbols: HashSet<String> = key_table
            .into_iter()
            .filter(|sym| sym.chars().count() > 1)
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

    // [spec:drt:req:divvun.cgspell.readings]
    /// Split an analysis into its lemma and its trailing tags.
    ///
    /// Tags only ever follow the lemma, so the lemma ends at the first position
    /// from which the rest of the analysis parses entirely as tag symbols.
    /// Lemmas may themselves contain spaces (multiword entries), which is why
    /// this can't just split on whitespace (#50).
    fn split_lemma<'a>(&self, analysis: &'a str) -> (&'a str, Vec<&'a str>) {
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

/// configurable extra penalties for edit distance: weight added to a
/// suggestion according to where in the word its edits fall
// Field names are kebab-case to match `divvun_fst::speller::ReweightingConfig`,
// which is what the values are actually deserialized into. This mirror only
// exists to generate the TypeScript type, so a mismatch here does not fail:
// serde fills the default and the setting is silently ignored.
#[rt_struct(module = "divvun")]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct ReweightingConfig {
    /// weight added when a suggestion changes the first letter of the word;
    /// 10 by default
    #[serde(default)]
    start_penalty: Option<f32>,
    /// weight added when a suggestion changes the last letter of the word; 10
    /// by default
    #[serde(default)]
    end_penalty: Option<f32>,
    /// weight added for each change between the first and last letters; 5 by
    /// default
    #[serde(default)]
    mid_penalty: Option<f32>,
    /// how sharply the start and end penalties fall away into the word
    #[serde(default)]
    curve: Option<f32>,
}

/// finetuning configuration of the spelling correction algorithms
// Kebab-case for the same reason as `ReweightingConfig`: this mirror feeds
// the generated TypeScript type, while the values land in
// `divvun_fst::speller::SpellerConfig`, which is kebab-case. While the two
// disagreed, every hyphenated option a pipeline set was dropped on the floor
// -- `n-best` fell back to 10 where the pipeline asked for 100 -- and only
// single-word keys like `beam` and `recase` ever took effect.
#[rt_struct(module = "divvun")]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct SpellerConfig {
    /// upper limit for suggestions given; 10 by default
    #[serde(default)]
    pub n_best: Option<usize>,
    /// upper limit for weight of any suggestion; 10000 by default
    #[serde(default)]
    pub max_weight: Option<f64>,
    /// weight distance between best suggestion and worst; unlimited by default
    #[serde(default)]
    pub beam: Option<f64>,
    /// extra penalties for different edit distance type errors
    #[serde(default)]
    pub reweight: Option<ReweightingConfig>,
    /// used when suggesting unfinished word parts
    #[serde(default)]
    pub completion_marker: Option<String>,
    /// whether we try to recase mispelt word before other suggestions; on by
    /// default
    #[serde(default)]
    pub recase: bool,
    /// how many nodes the suggestion search may pop before it settles for what
    /// it has found
    ///
    /// Unset means unlimited, and a word with no correction anywhere near it
    /// never fills the n-best heap, so nothing tightens the cutoff and the
    /// search sweeps everything the two transducers can reach between them.
    /// That is seconds for a single word, in a pipeline that runs
    /// interactively.
    #[serde(default)]
    pub search_budget: Option<u64>,
    /// weight charged for splitting a run-together word into two; unset, the
    /// default, offers no splits
    #[serde(default)]
    pub word_split_weight: Option<f64>,
    /// weight charged for an edit at a word boundary; unset, the default,
    /// switches this off
    #[serde(default)]
    pub boundary_edit_weight: Option<f64>,
    /// weight charged for starting a capitalised lexicon form from a
    /// lower-case letter; unset, the default, switches this off
    #[serde(default)]
    pub initial_case_weight: Option<f64>,
    /// whether the suggestion search orders itself by the A* heuristic; off by
    /// default. It changes how long the search takes, not what it finds.
    #[serde(default)]
    pub astar_lookahead: bool,
    /// whether the suggestion search keeps only the cheapest of the paths that
    /// reach the same state; on by default. It changes how long the search
    /// takes, not what it finds.
    #[serde(default)]
    pub search_dedup: bool,
    /// whether the suggestion search merges the error model's routes that
    /// carry the same labels as it goes; on by default. It changes how long
    /// the search takes, not what it finds.
    #[serde(default)]
    pub mutator_subsets: bool,
}

impl TryFrom<divvun_fst::speller::SpellerConfig> for SpellerConfig {
    type Error = serde_json::Error;

    fn try_from(value: divvun_fst::speller::SpellerConfig) -> Result<Self, Self::Error> {
        let json = serde_json::to_value(value)?;
        let config: SpellerConfig = serde_json::from_value(json)?;
        Ok(config)
    }
}

#[rt_command(
    module = "divvun",
    name = "cgspell",
    output = "String",
    kind = "cg3",
    args = [err_model_path = "Path", acc_model_path = "Path", config? = "SpellerConfig"]
)]
impl Cgspell {
    // [spec:drt:req:divvun.cgspell.models-errors]
    // [spec:drt:req:divvun.cgspell.config-errors]
    // [spec:drt:def:divvun.cgspell.models]
    // [spec:drt:def:divvun.cgspell.config]
    /// Builds the command from its `acc_model_path`, `err_model_path` and
    /// optional `config` arguments, loading the speller or sharing one already
    /// loaded from the same two files. Fails if a path is missing, a model does
    /// not load, or `config` is not a speller configuration.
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

        // Enable verbose mode so each suggestion carries its weight breakdown
        // (lexicon/mutator/reweight). The lexicon component feeds the <WA:> tag
        // instead of a bogus re-analysis weight (#73).
        config.verbose = true;
        let config = Some(config);

        let cache_key = format!(
            "{}|{}",
            context.file_identity(&acc_model_path)?,
            context.file_identity(&err_model_path)?
        );
        let speller =
            crate::util::asset_cache::cache_get_or_load(&SPELLER_CACHE, cache_key, || {
                let lexicon = context.load_fst::<HfstTransducer>(&acc_model_path)?;
                let mutator = context.load_fst::<HfstTransducer>(&err_model_path)?;
                tracing::debug!("loaded speller: {acc_model_path} + {err_model_path}");
                Ok(HfstSpeller::new(mutator, lexicon))
            })?;
        let key_table = speller.lexicon().alphabet().key_table();
        let lexicon_has_space = key_table.iter().any(|sym| &**sym == " ");
        let tags = TagSymbols::new(key_table.iter().map(|sym| &**sym));

        Ok(Arc::new(Self {
            _context: context,
            analyzer: speller.clone(),
            speller,
            config,
            tags,
            lexicon_has_space,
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
        if !may_be_entry(word, self.lexicon_has_space) {
            return Ok(false);
        }
        Ok(match &self.config {
            Some(config) => self.speller.clone().is_correct_with_config(word, config),
            None => self.speller.clone().is_correct(word),
        })
    }
}

// [spec:drt:def:divvun.cgspell.config]
// [spec:drt:req:divvun.cgspell.config-errors]
// [spec:drt:req:divvun.cgspell-config]
/// Reads `divvun.cgspell`'s `config` argument, giving the speller's defaults
/// when there is none. Fails, at `/args/config`, when it does not read as a
/// speller configuration.
///
/// A setting may be named in snake_case, as the generated TypeScript types
/// name it, or in the speller's kebab-case: the speller knows some settings,
/// such as `boundary-edit-weight`, by their kebab-case name alone, so every
/// name is read with its `_`s as `-`s.
fn speller_config(value: Option<ast::Value>) -> Result<divvun_fst::speller::SpellerConfig, Error> {
    let Some(value) = value else {
        return Ok(divvun_fst::speller::SpellerConfig::default());
    };
    let mut json = value.try_as_json().map_err(|e| {
        Error::msg(format!("config arg is not valid JSON: {e}")).at("pipeline.json", "/args/config")
    })?;
    if let Some(settings) = json.as_object_mut() {
        *settings = std::mem::take(settings)
            .into_iter()
            .map(|(name, value)| (name.replace('_', "-"), value))
            .collect();
    }
    serde_json::from_value(json).map_err(|e| {
        Error::msg(format!("config arg is not valid SpellerConfig: {e}"))
            .at("pipeline.json", "/args/config")
    })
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
static SPELLER_CACHE: std::sync::LazyLock<
    crate::util::asset_cache::AssetCache<HfstSpeller<HfstTransducer, HfstTransducer>>,
> = std::sync::LazyLock::new(Default::default);

// [spec:drt:req:divvun.cgspell.readings]
fn do_cgspell(
    speller: Arc<dyn Speller + Sync + Send>,
    analyzer: Arc<dyn Speller + Sync + Send>,
    word: &str,
    config: Option<&divvun_fst::speller::SpellerConfig>,
    tags: &TagSymbols,
) -> String {
    tracing::debug!("cgspell processing word: {}", word);
    let suggestions = match config {
        Some(cfg) => speller.clone().suggest_with_config(word, cfg),
        None => speller.clone().suggest(word),
    };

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
            let mut analyses = analyzer.clone().analyze_input(&sugg.value);
            if analyses.is_empty() {
                // The acceptor holds lower-case forms only, so a recased
                // suggestion ("Juohkehaš" at the start of a sentence) has no
                // lexicon-only analysis and would lose every reading -- which
                // deletes the suggestion outright. Retry de-capitalised.
                if let Some(lowered) = decapitalise(&sugg.value) {
                    analyses = analyzer.clone().analyze_input(&lowered);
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

// [spec:drt:req:divvun.cgspell.readings]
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

// [spec:drt:req:divvun.cgspell.readings]
fn print_readings(analyses: &[Suggestion], sugg: &Suggestion, tags: &TagSymbols) -> String {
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

// [spec:drt:sem:divvun.cgspell]
/// Rewrite a CG stream, replacing the readings of unknown cohorts with whatever
/// `spell` produces for their word form. Every emitted line is newline
/// terminated exactly once, so cohorts stay flush against the blank that follows
/// them, as in the incoming stream.
///
/// `spell` is a parameter so the stream layout can be tested without a speller.
fn render_stream(input: &str, mut spell: impl FnMut(&str) -> String) -> Result<String, Error> {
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

// [spec:drt:sem:divvun.cgspell]
#[async_trait]
impl CommandRunner for Cgspell {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;

        let out = render_stream(&input, |word_form| {
            do_cgspell(
                self.speller.clone(),
                self.analyzer.clone(),
                word_form,
                self.config.as_ref(),
                &self.tags,
            )
        })?;

        Ok(out.into())
    }

    fn name(&self) -> &'static str {
        "divvun::cgspell"
    }
}

#[cfg(all(test, feature = "fs"))]
pub(crate) mod is_correct_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use divvun_fst::types::Weight;

    /// Tags as a Giella acceptor stores them: the leading space is part of the
    /// symbol.
    fn tags() -> TagSymbols {
        TagSymbols::new([
            "@_EPSILON_SYMBOL_@",
            " N",
            " V",
            " IV",
            " Sg",
            " Nom",
            " Acc",
            " Sem/Hum",
            " Sem/Lang",
            " NomAg",
            "+N",
            "+Sg",
            "+Nom",
            "a",
            "b",
            " ",
        ])
    }

    fn sugg(value: &str, weight: f32) -> Suggestion {
        Suggestion::new(value.into(), Weight(weight), None)
    }

    fn read_config(config: serde_json::Value) -> divvun_fst::speller::SpellerConfig {
        let arg: ast::Arg =
            serde_json::from_value(serde_json::json!({ "type": "SpellerConfig", "value": config }))
                .expect("the argument parses");
        speller_config(arg.value).expect("the config reads")
    }

    // [spec:drt:req:divvun.cgspell-config/test]
    #[test]
    fn every_snake_case_setting_takes_effect() {
        let config = read_config(serde_json::json!({
            "n_best": 3,
            "max_weight": 40.5,
            "beam": 15.5,
            "reweight": { "start_penalty": 2.5, "curve": 3.0 },
            "completion_marker": "#",
            "recase": false,
            "search_budget": 1000,
            "word_split_weight": 2.5,
            "boundary_edit_weight": 1.5,
            "initial_case_weight": 0.5,
            "astar_lookahead": true,
            "search_dedup": false,
            "mutator_subsets": false,
        }));
        assert_eq!(config.n_best, Some(3));
        assert_eq!(config.max_weight, Some(Weight(40.5)));
        assert_eq!(config.beam, Some(Weight(15.5)));
        let reweight = config.reweight.expect("a reweighting");
        assert_eq!(
            (
                reweight.start_penalty,
                reweight.end_penalty,
                reweight.mid_penalty
            ),
            (2.5, 10.0, 5.0)
        );
        assert_eq!(reweight.curve, Some(3.0));
        assert_eq!(config.completion_marker.as_deref(), Some("#"));
        assert!(!config.recase);
        assert_eq!(config.search_budget, Some(1000));
        assert_eq!(config.word_split_weight, Some(Weight(2.5)));
        assert_eq!(config.boundary_edit_weight, Some(Weight(1.5)));
        assert_eq!(config.initial_case_weight, Some(Weight(0.5)));
        assert!(config.astar_lookahead);
        assert!(!config.search_dedup);
        assert!(!config.mutator_subsets);

        let config = read_config(serde_json::json!({
            "boundary-edit-weight": 1.5,
            "initial-case-weight": 0.5,
        }));
        assert_eq!(config.boundary_edit_weight, Some(Weight(1.5)));
        assert_eq!(config.initial_case_weight, Some(Weight(0.5)));
    }

    // [spec:drt:req:divvun.cgspell-config/test]
    #[test]
    fn every_generated_config_field_is_optional() {
        let dir = tempfile::tempdir().unwrap();
        crate::ts::generate(dir.path()).unwrap();
        let ts = std::fs::read_to_string(dir.path().join("divvun.ts")).unwrap();
        for name in ["SpellerConfig", "ReweightingConfig"] {
            let fields = ts
                .split(&format!("export interface {name} {{"))
                .nth(1)
                .and_then(|rest| rest.split("\n}").next())
                .unwrap_or_else(|| panic!("divvun.ts declares {name}"));
            let required: Vec<_> = fields
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with("/**"))
                .filter(|line| !line.split(':').next().unwrap_or("").ends_with('?'))
                .collect();
            assert!(required.is_empty(), "{name} requires {required:?}");
        }
    }

    // [spec:drt:sem:divvun.cgspell/test]
    /// A cohort used to get a trailing newline of its own on top of the one that
    /// ends its last reading, so every cohort in the stream was followed by a
    /// blank line that the rest of the pipeline then carried all the way to the
    /// output.
    #[test]
    fn cohorts_are_not_followed_by_a_blank_line() {
        let input = concat!(
            "\"<Mån>\"\n",
            "\t\"mån\" Pron Sg1 Nom\n",
            ": \n",
            "\"<nuvviDspeller>\"\n",
            "\t\"nuvviDspeller\" ?\n",
            ":\\n\n",
        );

        assert_eq!(
            render_stream(input, |wf| format!("\t\"{wf}\" N <spelled>\n")).unwrap(),
            concat!(
                "\"<Mån>\"\n",
                "\t\"mån\" Pron Sg1 Nom\n",
                ": \n",
                "\"<nuvviDspeller>\"\n",
                "\t\"nuvviDspeller\" N <spelled>\n",
                ":\\n\n",
            )
        );
    }

    // [spec:drt:sem:divvun.cgspell/test]
    /// An unknown word the speller has nothing for keeps its own readings (#43),
    /// and still gets no blank line after it.
    #[test]
    fn unspellable_cohort_keeps_readings_without_a_blank_line() {
        let input = "\"<xyzzy>\"\n\t\"xyzzy\" ?\n:\\n\n";

        assert_eq!(
            render_stream(input, |_| String::new()).unwrap(),
            "\"<xyzzy>\"\n\t\"xyzzy\" ?\n:\\n\n"
        );
    }

    // [spec:drt:sem:divvun.cgspell/test]
    /// A `--trace` removed reading keeps its `;` through cgspell. The re-emit
    /// path used to rebuild reading lines by hand, which would have silently
    /// promoted it to a kept reading.
    #[test]
    fn traced_removed_readings_keep_their_marker() {
        let input = concat!(
            "\"<Mån>\"\n",
            "\t\"mån\" Pron Sg1 Nom\n",
            ";\t\"mån\" Pron Sg1 Gen\n",
            ":\\n\n",
        );

        assert_eq!(render_stream(input, |_| String::new()).unwrap(), input);
    }

    // [spec:drt:sem:divvun.cgspell/test]
    /// `is_unknown` must not fire on a `?` the grammar already removed.
    #[test]
    fn a_removed_unknown_reading_does_not_trigger_the_speller() {
        let input = concat!(
            "\"<Mån>\"\n",
            ";\t\"mån\" ?\n",
            "\t\"mån\" Pron Sg1 Nom\n",
            ":\\n\n",
        );

        assert_eq!(
            render_stream(input, |wf| format!("\t\"{wf}\" N <spelled>\n")).unwrap(),
            input
        );
    }

    // [spec:drt:req:divvun.cgspell.is-correct+1/test]
    #[test]
    fn a_space_needs_one_in_the_alphabet() {
        assert!(may_be_entry("okta", false));
        assert!(!may_be_entry("okta okta", false));
        assert!(may_be_entry("okta okta", true));
    }

    // [spec:drt:req:divvun.cgspell.is-correct+1/test]
    #[test]
    fn other_whitespace_is_never_an_entry() {
        for word in [
            "okta\tokta",
            "okta\u{a0}okta",
            "okta\nokta",
            "okta\u{2009}okta",
        ] {
            assert!(!may_be_entry(word, true), "{word:?}");
        }
    }

    // [spec:drt:req:divvun.cgspell.readings/test]
    #[test]
    fn splits_lemma_from_tags() {
        assert_eq!(
            tags().split_lemma("boahtti N NomAg Sem/Hum Sg Acc"),
            ("boahtti", vec![" N", " NomAg", " Sem/Hum", " Sg", " Acc"])
        );
    }

    // [spec:drt:req:divvun.cgspell.readings/test]
    #[test]
    fn keeps_multiword_lemma_intact() {
        // #50: " N" is a tag, but the space before "Northern" is literal, so the
        // tail has to fail to parse as tags and stay part of the lemma.
        assert_eq!(
            tags().split_lemma("Divvun speller for Northern Sami"),
            ("Divvun speller for Northern Sami", vec![])
        );
    }

    // [spec:drt:req:divvun.cgspell.readings/test]
    #[test]
    fn splits_multiword_lemma_from_its_tags() {
        assert_eq!(
            tags().split_lemma("Northern Sami N Sem/Lang Sg Nom"),
            ("Northern Sami", vec![" N", " Sem/Lang", " Sg", " Nom"])
        );
    }

    // [spec:drt:req:divvun.cgspell.readings/test]
    #[test]
    fn handles_tags_without_a_leading_space() {
        assert_eq!(
            tags().split_lemma("viessu+N+Sg+Nom"),
            ("viessu", vec!["+N", "+Sg", "+Nom"])
        );
    }

    // [spec:drt:req:divvun.cgspell.readings/test]
    #[test]
    fn treats_everything_as_lemma_without_a_symbol_table() {
        let tags = TagSymbols::new(["a", "b"]);
        assert_eq!(
            tags.split_lemma("Built using HFST 3.17.1"),
            ("Built using HFST 3.17.1", vec![])
        );
    }

    // [spec:drt:req:divvun.cgspell.readings/test]
    #[test]
    fn splits_on_multibyte_boundaries() {
        assert_eq!(
            tags().split_lemma("sámegiella N Sem/Lang Sg Nom"),
            ("sámegiella", vec![" N", " Sem/Lang", " Sg", " Nom"])
        );
    }

    // [spec:drt:req:divvun.cgspell.readings/test]
    #[test]
    fn prints_reading_with_multiword_lemma() {
        let form = sugg("Divvun speller for Northern Sami", 1.0);
        let analyses = [form.clone()];

        assert_eq!(
            print_readings(&analyses, &form, &tags()),
            "\t\"Divvun speller for Northern Sami\" <W:1> <WA:1> <spelled> \
             \"Divvun speller for Northern Sami\"S\n"
        );
    }

    // [spec:drt:req:divvun.cgspell.readings/test]
    #[test]
    fn prints_subreadings_deepest_first() {
        let form = sugg("boazodoallu", 2.0);
        let analyses = [sugg("boazu N Sg Nom#doallu N Sg Nom", 3.0)];

        assert_eq!(
            print_readings(&analyses, &form, &tags()),
            "\t\"doallu\" N Sg Nom <W:2> <WA:3> <spelled> \"boazodoallu\"S\n\
             \t\t\"boazu\" N Sg Nom\n"
        );
    }

    // [spec:drt:def:divvun.cgspell.config/test]
    /// Every key the speller's own config carries must survive this mirror.
    ///
    /// The mirror exists to generate the TypeScript type; serde drops what it
    /// does not declare, so a field missing here is a setting a pipeline can
    /// write and never get. `completion-marker` was spelled `continuation-marker`
    /// and `boundary-edit-weight` was absent, so both were silently discarded
    /// from every grammar checker.
    #[test]
    fn the_mirror_declares_every_speller_config_key() {
        let real = serde_json::to_value(divvun_fst::speller::SpellerConfig::default())
            .expect("the speller config serializes");
        let real_keys = real.as_object().expect("a JSON object");

        let mirrored = serde_json::to_value(
            SpellerConfig::try_from(divvun_fst::speller::SpellerConfig::default())
                .expect("the mirror accepts the speller's own config"),
        )
        .expect("the mirror serializes");
        let mirrored_keys = mirrored.as_object().expect("a JSON object");

        let missing: Vec<&String> = real_keys
            .keys()
            .filter(|k| *k != "verbose" && !mirrored_keys.contains_key(*k))
            .collect();
        assert!(
            missing.is_empty(),
            "keys a pipeline could set and lose: {missing:?}"
        );
    }
}
