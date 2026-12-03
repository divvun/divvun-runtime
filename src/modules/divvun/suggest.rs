use super::super::{CommandRunner, Context, PipelineValue, PipelineValues};
use crate::modules::cg3;
use crate::{ast, modules::Error, util::fluent_loader::FluentLoader};
use async_trait::async_trait;
use divvun_runtime_macros::{rt_command, rt_struct};
use fluent_bundle::FluentArgs;
use hfst::hfst_transducer::AnyTransducer;
use indexmap::IndexMap;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::hash::Hash;
use std::ops::Deref;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

// [spec:drt:req:divvun.suggest.messages+1]
/// Look up an error tag's Fluent message, tolerating both identifier
/// conventions found in the wild.
///
/// The tag is looked up verbatim first, then via [`encode_unicode_identifier`].
/// The encoded form predates the forked parser gaining Unicode-identifier
/// support, so `.ftl` files declare ids like `msyn-Sg3-ConNeg` and
/// `msyn-gen-numeral-jahkasaš` literally. Encoding unconditionally made every
/// tag containing an uppercase or non-ASCII character unresolvable, silently
/// degrading it to the raw tag.
fn localized_message(
    fluent_loader: &FluentLoader,
    language_tags: &[&str],
    key: &str,
    args: Option<&FluentArgs>,
) -> Option<(String, String)> {
    if let Some(msg) = fluent_loader.get_message_localized(language_tags, key, args) {
        return Some(msg);
    }

    let encoded = encode_unicode_identifier(key);
    if encoded == key {
        return None;
    }

    fluent_loader.get_message_localized(language_tags, &encoded, args)
}

// [spec:drt:req:divvun.suggest.messages+1]
fn encode_unicode_identifier(s: &str) -> String {
    let mut result = String::new();

    for ch in s.chars() {
        match ch {
            'a'..='z' => result.push(ch),
            'A'..='Z' => result.push(ch.to_ascii_lowercase()),
            '0'..='9' => result.push(ch),
            '-' => result.push(ch),
            ' ' => result.push('-'),
            c if c.is_ascii_punctuation() => result.push('_'),
            c => {
                let code_point = c as u32;
                if code_point <= 0xFFFF {
                    result.push_str(&format!("_u{:04X}", code_point));
                } else {
                    result.push_str(&format!("_U{:06X}", code_point));
                }
            }
        }
    }

    result
}

#[derive(Deserialize)]
struct ErrorJsonEntry {
    id: Option<String>,
    re: Option<String>,
}

// [spec:drt:req:divvun.suggest.errors-json]
async fn load_error_mappings(context: &Arc<Context>) -> Result<IndexMap<String, Vec<Id>>, Error> {
    let Some(content) = context.load_file_optional("errors.json").await? else {
        tracing::debug!("No errors.json found, using empty error mappings");
        return Ok(IndexMap::new());
    };

    let raw_mappings: IndexMap<String, Vec<ErrorJsonEntry>> = serde_json::from_slice(&content)
        .map_err(|e| {
            Error::msg(format!("Failed to parse errors.json: {}", e)).at_file("errors.json")
        })?;

    let mut mappings = IndexMap::new();

    for (key, entries) in raw_mappings {
        let mut ids = Vec::new();
        for entry in entries {
            if let Some(explicit_id) = entry.id {
                ids.push(Id::Explicit(explicit_id));
            } else if let Some(regex_pattern) = entry.re {
                match Regex::new(&regex_pattern) {
                    Ok(regex) => ids.push(Id::Regex(regex)),
                    Err(e) => {
                        tracing::error!(
                            "Invalid regex pattern '{}' for key '{}': {}",
                            regex_pattern,
                            key,
                            e
                        );
                        continue;
                    }
                }
            }
        }
        mappings.insert(key, ids);
    }

    tracing::debug!("Loaded {} error mappings from errors.json", mappings.len());
    Ok(mappings)
}

#[derive(Debug, Clone)]
pub enum Id {
    Explicit(String),
    Regex(Regex),
}

impl PartialEq for Id {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Id::Explicit(a), Id::Explicit(b)) => a == b,
            (Id::Regex(a), Id::Regex(b)) => a.as_str() == b.as_str(),
            _ => false,
        }
    }
}

impl Eq for Id {}

impl Hash for Id {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        match self {
            Id::Explicit(value) => value.hash(state),
            Id::Regex(regex) => regex.as_str().hash(state),
        }
    }
}

impl Id {
    // [spec:drt:req:divvun.suggest.errors-json]
    pub fn matches(&self, tag: &str) -> bool {
        match self {
            Id::Explicit(value) => value == tag,
            Id::Regex(regex) => regex.is_match(tag),
        }
    }
}

// [spec:drt:def:divvun.suggest.config]
/// The configuration `divvun.suggest` runs with, given under its command id
/// when the pipeline runs. A configuration that does not parse is ignored
/// entirely, as if none were given.
#[rt_struct(module = "divvun")]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SuggestConfig {
    /// Locales to take the error messages from, most preferred first, as named
    /// by the bundle's `errors-<locale>.ftl` files. A message none of them has
    /// comes from `en`, then from the first, in sorted order, of the locales
    /// that have it, and failing that is the error's id.
    #[serde(default)]
    pub locales: Option<Vec<String>>,
    /// `"utf-16"` to give error positions in UTF-16 code units; anything else,
    /// or nothing, gives them as byte offsets into the UTF-8 text. The
    /// output's `encoding` names the unit they are in, `utf-16` or `utf-8`.
    #[serde(default)]
    pub encoding: Option<String>,
    /// Keys of the bundle's `errors.json` whose errors to leave out. An error
    /// is left out when its tag (the `name` of its `&name`), not its id,
    /// equals one of the tags or matches one of the patterns listed under
    /// those keys; a key `errors.json` lacks leaves nothing out.
    #[serde(default)]
    pub ignore: Option<Vec<String>>,
    /// `"cg"` to output the input CG3 stream, with each `SUGGEST` analysis
    /// followed by a line holding the analysis, a tab, and the forms generated
    /// from it joined with `,`. Anything else, or nothing, outputs the JSON
    /// report.
    #[serde(default)]
    pub format: Option<String>,
}

// [spec:drt:sem:divvun.suggest+3]
/// Turns a grammar checker's CG3 stream, after its grammar has marked the
/// errors, into a report of the errors with their messages and suggested
/// corrections, and outputs it as JSON (a `GrammarOutput`).
///
/// Each error tag (`&tag`) on a cohort's readings gives an error over the
/// cohort's word form, widened by `LEFT`, `RIGHT` and `DELETE` relations to
/// the cohorts they point at. Its corrections come from readings tagged
/// `SUGGEST`, generated from their analysis with the generator, and from
/// readings tagged `SUGGESTWF`, taken from their `"form"S` tag; those the
/// speller gave a weight, the `<W:...>` of a reading `cgspell` tagged
/// `<spelled>`, go cheapest first. The error's id is the key the bundle's
/// `errors.json` maps its tag to, or else the tag. Its title is that id's
/// message in the bundle's `errors-<locale>.ftl` Fluent files and its
/// description the message's `.desc` attribute, with `{$1}` filled in as the
/// cohort's word form, `{$2}` and up as the forms of the cohorts that `$2`,
/// `$3`... relations point at, and `€1`, `€2`... as the suggestions.
///
/// `model_path` names the generator, an HFST transducer in the bundle's
/// assets. The configuration the pipeline runs with, a `SuggestConfig`, picks
/// the message locales, the unit of error positions and errors to leave out,
/// and can ask for CG3 output instead.
#[derive(facet::Facet)]
pub struct Suggest {
    #[facet(opaque)]
    _context: Arc<Context>,
    #[facet(opaque)]
    generator: Arc<AnyTransducer>,
    #[facet(opaque)]
    fluent_loader: FluentLoader,
    #[facet(opaque)]
    error_mappings: Arc<IndexMap<String, Vec<Id>>>,
}

#[rt_command(
    module = "divvun",
    name = "suggest",
    output = "Json",
    args = [model_path = "Path"],
    kind = "suggest",
    schema = "GrammarOutput",
    config = "SuggestConfig",
    // assets = [
    //     required("errors.json"),
    //     required(r"errors-.*\.ftl")
    // ]
)]
impl Suggest {
    /// Builds the command from its `model_path` argument, loading the generator
    /// (or sharing one already loaded from the same file), the bundle's
    /// `errors-*.ftl` message files, and its `errors.json` if it has one. Fails
    /// if the argument is missing, the generator or a message file does not
    /// load, or `errors.json` is not valid. A pattern in `errors.json` that is
    /// not a valid regex is skipped, with an error logged.
    pub async fn new(
        context: Arc<Context>,
        mut kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, Error> {
        tracing::debug!("Creating suggest");
        let model_path = kwargs
            .remove("model_path")
            .and_then(|x| x.value)
            .and_then(|x| x.try_as_string())
            .ok_or_else(|| {
                Error::msg("model_path missing").at("pipeline.json", "/args/model_path")
            })?;

        let generator = crate::modules::hfst::load_lookup(&context, &model_path).await?;

        // Always use errors-*.ftl pattern for loading Fluent files
        let fluent_loader = FluentLoader::new(context.clone(), "errors-*.ftl", "en").await?;

        // Load error mappings from errors.json
        let error_mappings = Arc::new(load_error_mappings(&context).await?);

        Ok(Arc::new(Self {
            _context: context,
            generator,
            fluent_loader,
            error_mappings,
        }) as _)
    }

    // [spec:drt:req:divvun.suggest.errors-json]
    /// The bundle's `errors.json`: each error id, in file order, with the tags
    /// and tag patterns that map to it. Empty if the bundle has none.
    pub fn error_mappings(&self) -> &Arc<IndexMap<String, Vec<Id>>> {
        &self.error_mappings
    }

    // [spec:drt:req:divvun.suggest.preferences]
    /// Locales the bundle has an `errors-<lang>.ftl` message file for, sorted.
    pub fn message_locales(&self) -> Vec<String> {
        self.fluent_loader.locales()
    }

    // [spec:drt:req:divvun.suggest.preferences]
    /// Pairs each error id in `errors.json`, in file order, with its title in
    /// the first of `language_tags` that has one, then in `en`, then in any
    /// locale that has one; an id no locale has a message for is its own
    /// title.
    pub fn error_preferences(&self, language_tags: &[&str]) -> IndexMap<String, String> {
        let mut prefs = IndexMap::new();

        for key in self.error_mappings.keys() {
            // Message lookup falls back across `language_tags`, then the default
            // locale, then every loaded locale in sorted order, before finally
            // using the raw key.
            let title = localized_message(&self.fluent_loader, language_tags, key, None)
                .map(|(title, _)| title)
                .unwrap_or_else(|| key.clone());
            prefs.insert(key.clone(), title);
        }

        prefs
    }
}

// [spec:drt:sem:divvun.suggest+3]
// [spec:drt:def:divvun.suggest.config]
// [spec:drt:req:module.blocking-errors]
// [spec:drt:req:divvun.suggest-ignore]
#[async_trait]
impl CommandRunner for Suggest {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;

        // Parse typed config
        let config: SuggestConfig = serde_json::from_value((*config).clone()).unwrap_or_default();

        // Requested locales in priority order; message lookup falls back across
        // these, then the default locale, then every loaded locale in sorted
        // order.
        let locales = config.locales.clone().unwrap_or_default();

        let fluent_loader = self.fluent_loader.clone();
        let generator = self.generator.clone();
        let error_mappings = self.error_mappings.clone();
        let encoding = config.encoding.clone();
        let ignore_tags = config.ignore.clone();
        let cg_output = config.format.as_deref() == Some("cg");

        let output = crate::util::spawn_blocking_for("divvun::suggest", move || {
            let ignores = if let Some(ignore_list) = ignore_tags {
                let ignore_tags = ignore_list
                    .iter()
                    .filter_map(|s| error_mappings.get(s.as_str()))
                    .flat_map(|ids| ids.clone())
                    .collect::<HashSet<Id>>();
                Some(ignore_tags)
            } else {
                None
            };

            let suggester = Suggester::new(
                generator,
                locales,
                false,
                &fluent_loader,
                error_mappings,
                ignores.map(IdSet),
            );

            if cg_output {
                SuggestOutput::Cg(suggester.run_cg(&input))
            } else {
                SuggestOutput::Json(suggester.run(&input, encoding.as_deref()))
            }
        })
        .await?;

        match output {
            SuggestOutput::Cg(s) => Ok(s.into()),
            SuggestOutput::Json(go) => {
                let value: serde_json::Value = serde_json::to_value(go).unwrap();
                Ok(value.into())
            }
        }
    }

    fn name(&self) -> &'static str {
        "divvun::suggest"
    }
}

static DELETE_REL: Lazy<Regex> = Lazy::new(|| Regex::new(r#"^DELETE[0-9]*$"#).unwrap());

static LEFT_RIGHT_DELETE_REL: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"^(LEFT|RIGHT|DELETE[0-9]*)$"#).unwrap());

// Relation names that fill numbered message-template placeholders ($2, $3, ...).
// $1 is always the error cohort's own form.
static MSG_TEMPLATE_REL: Lazy<Regex> = Lazy::new(|| Regex::new(r#"^\$[0-9]+$"#).unwrap());

// [spec:drt:req:divvun.suggest.relations-multi]
#[derive(Debug, Default, Clone)]
struct Reading {
    suggest: bool,
    ana: String,                 // for generating suggestions from this reading
    errtypes: HashSet<String>,   // the error tag(s) (without leading ampersand)
    coerrtypes: HashSet<String>, // the COERROR error tag(s) (without leading ampersand)
    sforms: Vec<String>,
    // (relname, target.id), each pair once: a name can have several targets.
    rels: Vec<(String, u32)>,
    id: u32,    // id is 0 if unset, otherwise the relation id of this word
    wf: String, // tag of type "wordform"S for use with &SUGGESTWF
    suggestwf: bool,
    coerror: bool, // cohorts that are not the "core" of the underline never become Err's; message template offsets refer to the cohort of the Err
    added: AddedStatus,
    fixedcase: bool,      // don't change casing on suggestions if we have this tag
    drop_pre_blank: bool, // whether to drop the pre-blank of this cohort
    line: String,         // The (unchanged) input lines which created this Reading
    // <W:...>, the speller's total weight for this suggestion, on a reading
    // cgspell tagged <spelled>. None for any other reading: an analyser puts
    // a <W:> on every reading, on a scale that is not the speller's.
    weight: Option<f64>,
}

#[derive(Debug, Default, Clone)]
struct Cohort {
    form: String,
    pos: usize, // position in text
    id: u32,    // CG relation id
    readings: Vec<Reading>,
    errtypes: HashSet<String>, // the error tag(s) of all readings (without leading ampersand)
    coerrtypes: HashSet<String>, // the COERROR error tag(s) of all readings (without leading ampersand)
    added: AddedStatus,
    pre_blank: String, // blank before cohort, each of its lines unescaped by clean_blank
    errs: Vec<GrammarErr>,
}

impl Cohort {
    fn is_empty(&self) -> bool {
        self.form.is_empty()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
enum AddedStatus {
    #[default]
    NotAdded,
    AddedAfterBlank,
    AddedBeforeBlank,
}

// [spec:drt:def:divvun.suggest.error-tags+1]
// [spec:drt:req:divvun.suggest.suggestions+1]
// [spec:drt:req:divvun.suggest.weights]
fn proc_subreading(reading: &cg3::Reading, generate_all_readings: bool) -> Reading {
    let mut r = Reading::default();
    tracing::debug!("Subreading: {:?}", reading);

    let mut gentags: Vec<String> = Vec::new(); // tags we generate with
    r.id = 0; // CG-3 id's start at 1, should be safe. Want sum types :-/
    r.wf = String::new();
    r.suggest = false || generate_all_readings;
    r.suggestwf = false;
    r.added = AddedStatus::NotAdded;
    r.coerror = false;
    r.fixedcase = false;
    let mut delete_self = false; // may be changed by DELETE tag

    for tag in reading.tags.iter() {
        tracing::debug!("Processing tag: {}", tag);
        if *tag == "&LINK" || *tag == "&COERROR" || *tag == "COERROR" {
            // &LINK and COERROR kept for backward-compatibility
            r.coerror = true;
        } else if *tag == "DROP-PRE-BLANK" {
            r.drop_pre_blank = true;
        } else if *tag == "&SUGGEST" || *tag == "SUGGEST" || *tag == "@SUGGEST" {
            // &SUGGEST kept for backward-compatibility
            r.suggest = true;
            tracing::debug!("Set r.suggest = true for tag: {}", tag);
        } else if *tag == "&SUGGESTWF" || *tag == "SUGGESTWF" || *tag == "@SUGGESTWF" {
            // &SUGGESTWF kept for backward-compatibility
            r.suggestwf = true;
        } else if *tag == "&ADDED" || *tag == "ADDED" {
            r.added = AddedStatus::AddedAfterBlank; // C++ uses AddedEnsureBlanks, but we'll use AddedAfterBlank
        } else if *tag == "&ADDED-AFTER-BLANK" || *tag == "ADDED-AFTER-BLANK" {
            r.added = AddedStatus::AddedAfterBlank;
        } else if *tag == "&ADDED-BEFORE-BLANK" || *tag == "ADDED-BEFORE-BLANK" {
            r.added = AddedStatus::AddedBeforeBlank;
        } else if *tag == "DELETE" {
            // Shorthand: the tag DELETE means R:DELETE:id_of_this_cohort
            delete_self = true;
        } else if tag.starts_with("ID:") {
            if let Ok(id) = tag[3..].parse::<u32>() {
                r.id = id;
            } else {
                tracing::warn!("Couldn't parse ID integer: {}", tag);
            }
        } else if tag.starts_with("R:") {
            let parts: Vec<&str> = tag[2..].split(':').collect();
            if parts.len() >= 2 {
                if let Ok(target) = parts[1].parse::<u32>() {
                    r.rels.push((parts[0].to_string(), target));
                } else {
                    tracing::warn!("Couldn't parse relation target integer: {}", tag);
                }
            }
        } else if tag.starts_with("\"") && tag.ends_with("\"S") && tag.len() > 2 {
            // Reading word-form: "form"S
            r.wf = tag[1..tag.len() - 2].to_string();
        } else if *tag == "<fixedcase>" {
            r.fixedcase = true;
        } else if tag.starts_with("<W:") && tag.ends_with('>') {
            match tag[3..tag.len() - 1].parse::<f64>() {
                Ok(w) => r.weight = Some(w),
                Err(_) => tracing::warn!("Couldn't parse weight from tag: {}", tag),
            }
        } else if tag.starts_with("\"<") && tag.ends_with(">\"") && tag.len() > 3 {
            // Broken word-form from MWE-split: "<form>"
            r.wf = tag[2..tag.len() - 2].to_string();
        } else if tag.starts_with("co&")
            || tag.starts_with("cO&")
            || tag.starts_with("Co&")
            || tag.starts_with("CO&")
        {
            // COERROR errtype (case insensitive)
            r.coerrtypes.insert(tag[3..].to_string());
        } else if tag.starts_with("&") {
            // Regular errtype
            r.errtypes.insert(tag[1..].to_string());
        } else if tag.starts_with("#")
            || tag.starts_with("@")
            || tag.starts_with("Sem/")
            || tag.starts_with("§")
            || tag.starts_with("<")
            || tag.starts_with("ADD:")
            || tag.starts_with("PROTECT:")
            || tag.starts_with("UNPROTECT:")
            || tag.starts_with("MAP:")
            || tag.starts_with("REPLACE:")
            || tag.starts_with("SELECT:")
            || tag.starts_with("REMOVE:")
            || tag.starts_with("IFF:")
            || tag.starts_with("APPEND:")
            || tag.starts_with("SUBSTITUTE:")
            || tag.starts_with("REMVARIABLE:")
            || tag.starts_with("SETVARIABLE:")
            || tag.starts_with("DELIMIT:")
            || tag.starts_with("MATCH:")
            || tag.starts_with("SETPARENT:")
            || tag.starts_with("SETCHILD:")
            || tag.starts_with("ADDRELATION")
            || tag.starts_with("SETRELATION")
            || tag.starts_with("REMRELATION")
            || tag.starts_with("ADDRELATIONS")
            || tag.starts_with("SETRELATIONS")
            || tag.starts_with("REMRELATIONS")
            || tag.starts_with("MOVE:")
            || tag.starts_with("MOVE-AFTER:")
            || tag.starts_with("MOVE-BEFORE:")
            || tag.starts_with("SWITCH:")
            || tag.starts_with("REMCOHORT:")
            || tag.starts_with("UNMAP:")
            || tag.starts_with("COPY:")
            || tag.starts_with("ADDCOHORT")
            || tag.starts_with("EXTERNAL")
            || tag.starts_with("REOPEN-MAPPINGS:")
        {
            // These are CG meta-tags that don't go into the generator
            // Skip them
        } else {
            // Regular morphological tag - add to generator tags
            gentags.push(tag.to_string());
        }
    }

    if delete_self {
        r.rels.push(("DELETE".to_string(), r.id));
    }
    let spelled = reading.tags.contains(&"<spelled>");
    r.weight = r.weight.filter(|_| spelled);

    let tagsplus = gentags.join("+");
    r.ana = format!("{}+{}", reading.base_form, tagsplus);
    tracing::debug!("Built analysis: {}", r.ana);
    tracing::debug!("r.suggest = {}, r.suggestwf = {}", r.suggest, r.suggestwf);
    if r.suggestwf {
        r.sforms.push(r.wf.clone());
    }
    r
}

// [spec:drt:def:divvun.suggest.error-tags+1]
// [spec:drt:req:divvun.suggest.suggestions+1]
// [spec:drt:req:divvun.suggest.per-reading]
// [spec:drt:req:divvun.suggest.relations-multi]
// [spec:drt:req:divvun.suggest.weights]
/// One analysis of a cohort, the readings `group` indexes (a depth-1 reading
/// and its compound parts, `subs` holding what each says), as one `Reading`
/// with the tags and forms of the parts that are kept, deepest first, and the
/// generator's forms when one of them is tagged `SUGGEST`. `None` when the
/// grammar removed them all.
fn proc_reading(
    generator: &AnyTransducer,
    cohort: &cg3::Cohort,
    subs: &[Reading],
    group: &[usize],
) -> Option<Reading> {
    let mut parts: Vec<usize> = group
        .iter()
        .copied()
        .filter(|&i| !cohort.readings[i].removed)
        .collect();
    parts.sort_by(|&a, &b| cohort.readings[b].depth.cmp(&cohort.readings[a].depth));
    let mut r = Reading::default();
    for &i in &parts {
        let sub = &subs[i];
        r.errtypes.extend(sub.errtypes.iter().cloned());
        r.coerrtypes.extend(sub.coerrtypes.iter().cloned());
        for rel in &sub.rels {
            if !r.rels.contains(rel) {
                r.rels.push(rel.clone());
            }
        }
        if r.id == 0 {
            r.id = sub.id;
        }
        r.suggest |= sub.suggest;
        r.suggestwf |= sub.suggestwf;
        r.coerror |= sub.coerror;
        if r.added == AddedStatus::NotAdded {
            r.added = sub.added;
        }
        r.sforms.extend(sub.sforms.iter().cloned());
        if r.wf.is_empty() {
            r.wf = sub.wf.clone();
        }
        r.fixedcase |= sub.fixedcase;
        r.drop_pre_blank |= sub.drop_pre_blank;
        r.weight = r.weight.or(sub.weight);
    }
    let first = *parts.last()?;
    r.line = cohort.readings[first].to_string();
    if r.suggest {
        let (ana, forms) = generate_group(generator, cohort, subs, group);
        tracing::debug!("Generated {} form(s) for analysis {}", forms.len(), ana);
        r.ana = ana;
        r.sforms.extend(forms);
    }
    dedup_keep_first(&mut r.sforms);
    Some(r)
}

// [spec:drt:req:divvun.suggest.suggestions+1]
// [spec:drt:req:divvun.suggest.cg-format]
/// Group a cohort's flat, depth-tagged readings into analyses: a depth-1
/// reading starts a new analysis, deeper readings are its compound parts.
/// Returns indices into `cohort.readings` (parallel to the `subs` vector).
/// `--trace` removed readings keep their slot so callers can re-emit the cohort
/// verbatim; callers doing analysis must skip them.
fn group_readings(cohort: &cg3::Cohort) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, reading) in cohort.readings.iter().enumerate() {
        if reading.depth <= 1 || groups.is_empty() {
            groups.push(vec![i]);
        } else {
            groups.last_mut().unwrap().push(i);
        }
    }
    groups
}

// [spec:drt:req:divvun.suggest.suggestions+1]
// [spec:drt:req:divvun.suggest.cg-format]
/// Build a group's full (possibly compound) analysis — innermost compound part
/// first, head last, joined with '#' — and generate its surface forms. Returns
/// the analysis string and the generated forms (#31).
fn generate_group(
    generator: &AnyTransducer,
    cohort: &cg3::Cohort,
    subs: &[Reading],
    group: &[usize],
) -> (String, Vec<String>) {
    let mut ordered = group.to_vec();
    ordered.retain(|&i| !cohort.readings[i].removed);
    ordered.sort_by(|&a, &b| cohort.readings[b].depth.cmp(&cohort.readings[a].depth));
    let ana = ordered
        .iter()
        .map(|&i| subs[i].ana.as_str())
        .collect::<Vec<_>>()
        .join("#");

    // If the analysis contains "?" (unknown), fall back to the base form only.
    let mut paths = crate::modules::hfst::lookup_tags(generator, &ana, false);
    if paths.is_empty() && ana.contains("+?") {
        if let Some(pos) = ana.find('+') {
            paths = crate::modules::hfst::lookup_tags(generator, &ana[..pos], false);
        }
    }
    (ana, paths)
}
// [spec:drt:def:divvun.suggest.report]
/// An error `divvun.suggest` found: where it is in the text, its messages, and
/// the corrections it suggests.
#[rt_struct(module = "divvun")]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GrammarErr {
    /// The text the error covers.
    pub form: String,
    /// Where the error starts in the text: an offset in UTF-16 code units if
    /// the output's `encoding` is `utf-16`, and in bytes otherwise.
    pub start: usize,
    /// Where the error ends in the text, exclusive, in the same units as
    /// `start`.
    pub end: usize,
    /// The key the bundle's `errors.json` maps the error's tag to, or else the
    /// tag.
    pub error_id: String,
    /// The error's message, or its id if no locale has one.
    pub title: String,
    /// The message's `.desc` attribute, or the title if it has none.
    pub description: String,
    /// Replacements for `form`, with any that would not change it left out.
    pub suggestions: Vec<String>,
}

impl GrammarErr {
    // [spec:drt:def:divvun.suggest.report]
    /// Create GrammarErr with UTF-16 positions
    fn into_utf16(mut self, text: &str) -> Self {
        self.start = byte_to_utf16_offset(text, self.start);
        self.end = byte_to_utf16_offset(text, self.end);
        self
    }
}

#[derive(Debug, Default, Clone)]
struct Sentence {
    cohorts: Vec<Cohort>,
    ids_cohorts: HashMap<u32, usize>, // mapping from cohort relation id's to their position in Sentence.cohort vector
    text: String,
    // runstate: RunState,
    errs: Vec<GrammarErr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlushOn {
    Nul,
    NulAndDelimiters,
}

// Default value for Suggest.delimiters:
fn default_delimiters() -> HashSet<String> {
    crate::modules::cg3_util::default_sentence_breakers()
}

fn rel_on_match<F>(rels: &[(String, u32)], name: &Regex, sentence: &Sentence, mut fn_: F)
where
    F: FnMut(&str, usize, &Cohort),
{
    for (rel_name, target_id) in rels.iter() {
        if name.is_match(rel_name) {
            if let Some(&i_t) = sentence.ids_cohorts.get(target_id) {
                if i_t < sentence.cohorts.len() {
                    fn_(rel_name, i_t, &sentence.cohorts[i_t]);
                } else {
                    tracing::debug!(
                        "WARNING: Couldn't find relation target for {}:{}",
                        rel_name,
                        target_id
                    );
                }
            } else {
                tracing::debug!(
                    "WARNING: Couldn't find relation target for {}:{}",
                    rel_name,
                    target_id
                );
            }
        }
    }
}

// [spec:drt:req:divvun.suggest.span+3]
/**
 * Calculate the left/right bounds of the error underline, as indices into sentence.
 */
fn squiggle_bounds(
    rels: &[(String, u32)],
    sentence: &Sentence,
    i_fallback: usize,
) -> (usize, usize) {
    let mut left = i_fallback;
    let mut right = i_fallback;
    // If we have several relation targets, prefer leftmost if LEFT, rightmost if RIGHT:
    rel_on_match(
        rels,
        &LEFT_RIGHT_DELETE_REL,
        sentence,
        |_relname, i_trg, trg| {
            if trg.id == 0 {
                return; // unexpected, CG should always give id's to relation targets
            }
            if i_trg < left {
                left = i_trg;
            }
            if i_trg > right {
                right = i_trg;
            }
        },
    );
    if right >= sentence.cohorts.len() {
        tracing::debug!(
            "WARNING: Right underline relation target {} out of bounds",
            right
        );
        right = sentence.cohorts.len() - 1;
    }
    (left, right)
}

// [spec:drt:req:divvun.suggest.span.alternatives]
/**
 * Return the readings of Cohort trg that have ErrId err_id and apply
 * some change; fallback to all the readings if no match.
 */
fn readings_with_errtype(trg: &Cohort, err_id: &str, applies_deletion: bool) -> Vec<Reading> {
    let filtered: Vec<Reading> = trg
        .readings
        .iter()
        .filter(|tr| {
            let has_our_errtag = tr.errtypes.contains(err_id) || tr.coerrtypes.contains(err_id);
            let applies_change =
                tr.added != AddedStatus::NotAdded || !tr.sforms.is_empty() || applies_deletion;
            has_our_errtag && applies_change
        })
        .cloned()
        .collect();
    if filtered.is_empty() {
        let not_just_other_errtype: Vec<Reading> = trg
            .readings
            .iter()
            .filter(|tr| {
                let has_our_errtag = tr.errtypes.contains(err_id) || tr.coerrtypes.contains(err_id);
                let no_errtags = tr.errtypes.is_empty() && tr.coerrtypes.is_empty();
                no_errtags || has_our_errtag
            })
            .cloned()
            .collect();
        not_just_other_errtype
    } else {
        filtered
    }
}

// [spec:drt:req:divvun.suggest.span.alternatives]
/**
 * CG relations unfortunately go from Cohort to Cohort. But we may
 * have several readings on one cohort with different error tags, only
 * one of which should apply the R:DELETE1 relation. We check the
 * target of the delete relation, if it has the same error tag, then
 * the relation applies. (If there's no ambiguity, we can always
 * delete).
 */
fn do_delete(
    trg: &Cohort,
    err_id: &str,
    src_errtypes: &HashSet<String>,
    deletions: &HashSet<u32>,
) -> bool {
    if !deletions.contains(&trg.id) {
        // There is no deletion of this target cohort
        return false;
    }
    if src_errtypes.len() < 2 {
        // Just one error type, no need to disambiguate which one has the relation
        return true;
    }
    // There are several err_id's on src; we should only delete
    // trg in err_id replacement if trg has err_id
    for tr in &trg.readings {
        if tr.errtypes.contains(err_id) || tr.coerrtypes.contains(err_id) {
            return true;
        }
    }
    // But what if source and target have no matching errtypes at all?
    let trg_errtypes_w_co: HashSet<String> = trg.errtypes.union(&trg.coerrtypes).cloned().collect();
    let errtypes_isect: HashSet<_> = trg_errtypes_w_co
        .intersection(src_errtypes)
        .cloned()
        .collect();
    if errtypes_isect.is_empty() {
        // No matching err types at all on trg, we can't filter on errtype, allow deletion
        return true;
    } else {
        // Not found with this errtype, but there is another possible match, don't allow deletion:
        return false;
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Casing {
    Lower,
    Title,
    Upper,
    Mixed,
}

// [spec:drt:req:divvun.suggest.suggestions+1]
fn get_casing(input: &str) -> Casing {
    if input.is_empty() {
        return Casing::Mixed;
    }

    let mut seen_upper = false;
    let mut seen_lower = false;
    let mut fst_upper = false;
    let mut non_fst_upper = false;

    for c in input.chars() {
        if c.is_uppercase() {
            if seen_lower || seen_upper {
                non_fst_upper = true;
            } else {
                fst_upper = true;
            }
            seen_upper = true;
        }
        if c.is_lowercase() {
            seen_lower = true;
        }
    }

    if !seen_upper && !seen_lower {
        Casing::Mixed // No letters found, preserve original casing
    } else if !seen_upper {
        Casing::Lower
    } else if !seen_lower {
        Casing::Upper
    } else if fst_upper && !non_fst_upper {
        Casing::Title
    } else {
        Casing::Mixed
    }
}

// [spec:drt:req:divvun.suggest.suggestions+1]
// [spec:drt:req:divvun.suggest.span.tidy]
/// Drop repeated suggestions, keeping the first occurrence in place.
///
/// `Vec::dedup` collapses only *consecutive* repeats, which is not what these
/// lists need. Suggestions are gathered from several analysis groups, and
/// syncretism routinely has two of them generate one and the same surface form
/// with something else in between: `hálidit` analyses as Inf, Prs Pl1, Prs Pl3
/// and Prt Sg2 of one lemma, two of which generate `háliidit`, so the user is
/// shown it twice with `háliidat` in between.
fn dedup_keep_first(items: &mut Vec<String>) {
    let mut seen = HashSet::new();
    items.retain(|item| seen.insert(item.clone()));
}

// [spec:drt:req:divvun.suggest.weights]
/// Put suggestions in ascending weight order, cheapest first.
///
/// cgspell writes each speller suggestion's total weight as `<W:...>`, and a CG
/// rule can rewrite that tag. Respecting it here is what makes ordering
/// steerable from the grammar: CG3 has no reorder operation of its own, so
/// changing a weight is the only way a rule can move a suggestion rather than
/// drop it.
///
/// Entries with no weight are left exactly where they are. `&SUGGEST` forms
/// come from the generator, and `&SUGGESTWF` ones the speller did not give
/// are literal word-forms; they are not on the speller's scale, so sorting
/// them against it would be comparing nothing to nothing. Only weighted
/// entries move, and only among themselves.
fn order_by_weight<T: Clone>(items: &mut [(Option<f64>, T)]) {
    let slots: Vec<usize> = (0..items.len()).filter(|&i| items[i].0.is_some()).collect();
    if slots.len() < 2 {
        return;
    }
    let mut picked: Vec<(Option<f64>, T)> = slots.iter().map(|&i| items[i].clone()).collect();
    // Stable, so equal weights keep the order cgspell emitted them in.
    picked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    for (slot, val) in slots.into_iter().zip(picked) {
        items[slot] = val;
    }
}

// [spec:drt:req:divvun.suggest.suggestions+1]
fn with_casing(fixedcase: bool, input_casing: Casing, input: &str) -> String {
    if fixedcase {
        return input.to_string();
    }
    match input_casing {
        Casing::Title => {
            let mut chars: Vec<char> = input.chars().collect();
            if let Some(first_alpha_pos) = chars.iter().position(|c| c.is_alphabetic()) {
                chars[first_alpha_pos] = chars[first_alpha_pos]
                    .to_uppercase()
                    .next()
                    .unwrap_or(chars[first_alpha_pos]);
            }
            chars.into_iter().collect()
        }
        Casing::Upper => input.to_uppercase(),
        Casing::Lower | Casing::Mixed => input.to_string(),
    }
}

// [spec:drt:req:divvun.suggest.span+3]
// [spec:drt:req:divvun.suggest.span.alternatives]
// [spec:drt:req:divvun.suggest.span.blanks]
// [spec:drt:req:divvun.suggest.span.tidy]
// [spec:drt:req:divvun.suggest-span-cohorts]
// [spec:drt:req:divvun.suggest.suggestwf-span+2]
// [spec:drt:req:divvun.suggest.blank-lines+1]
fn build_squiggle_replacement(
    r: &Reading,
    err_id: &str,
    i_c: usize,
    src: &Cohort,
    sentence: &Sentence,
    orig_beg: usize,
    orig_end: usize,
    i_left: usize,
    i_right: usize,
) -> Option<((usize, usize), Vec<String>)> {
    let mut beg = orig_beg;
    let mut end = orig_end;
    let mut deletions = HashSet::new();
    let mut src_applies_deletion = false;
    rel_on_match(&r.rels, &DELETE_REL, sentence, |_relname, _i_t, trg| {
        deletions.insert(trg.id);
        if trg.errtypes.contains(err_id) || trg.coerrtypes.contains(err_id) {
            src_applies_deletion = true;
        }
    });

    // let mut add = HashMap::new();
    tracing::trace!("=== err_id=\t{} ===", err_id);
    tracing::trace!("r.id=\t{}", r.id);
    tracing::trace!("src.id=\t{}", src.id);
    tracing::trace!("i_c=\t{}", i_c);
    tracing::trace!("left=\t{}", i_left);
    tracing::trace!("right=\t{}", i_right);

    let mut reps = vec![String::new()];
    // The SUGGESTWF forms of the error's own cohort, each a correction of the
    // whole span: when there are any, they are the suggestions, not `reps`.
    let mut reps_suggestwf = vec![];
    let mut prev_added_before_blank = String::new();
    for i in i_left..=i_right {
        let trg = &sentence.cohorts[i];
        let casing = get_casing(&trg.form);
        tracing::debug!("Form: '{}' detected casing: {:?}", trg.form, casing);

        tracing::trace!("i=\t{}", i);
        tracing::trace!("trg.form=\t'{}'", trg.form);
        tracing::trace!("trg.id=\t{}", trg.id);
        tracing::trace!("trg.pre_blank=\t'{}'", trg.pre_blank);

        let mut rep_this_trg = vec![];
        let del = do_delete(trg, err_id, &src.errtypes, &deletions);
        if del {
            rep_this_trg.push(String::new());
            tracing::trace!("\t\tdelete=\t{}", trg.form);
        }
        let mut added_before_blank = false;
        let applies_deletion = trg.id == src.id && src_applies_deletion;
        let mut trg_beg = trg.pos;
        let mut trg_end = trg.pos + trg.form.len();
        // Collected with their reading's <W:> so the list can be put in weight
        // order below (see order_by_weight), and whether it is SUGGESTWF's.
        let mut weighted: Vec<(Option<f64>, (String, bool))> = vec![];
        for tr in readings_with_errtype(trg, err_id, applies_deletion) {
            tracing::trace!("tr.line=\t{}", tr.line);

            if tr.added == AddedStatus::AddedBeforeBlank {
                if i == 0 {
                    tracing::warn!("Saw &ADDED-BEFORE-BLANK on initial word, ignoring");
                    continue;
                }
                let pretrg = &sentence.cohorts[i - 1];
                trg_beg = pretrg.pos + pretrg.form.len();
                added_before_blank = true;
            }
            added_before_blank |= tr.drop_pre_blank;
            if tr.added != AddedStatus::NotAdded {
                trg_end = trg_beg;
            }

            tracing::trace!("r.wf='{}'", tr.wf);
            tracing::trace!("r.coerror={}", tr.coerror);
            tracing::trace!("r.suggestwf={}", tr.suggestwf);
            tracing::trace!("r.suggest={}\t{}", tr.suggest, tr.line);

            if !del {
                tracing::debug!("tr.sforms has {} suggestions", tr.sforms.len());
                for sf in &tr.sforms {
                    tracing::debug!(
                        "Original suggestion: '{}', casing: {:?}, fixedcase: {}",
                        sf,
                        casing,
                        tr.fixedcase
                    );
                    // SUGGESTWF replacements are literal word-forms whose casing is
                    // already authoritative (e.g. a speller correction that only
                    // changes initial case, keskitalo -> Keskitalo); don't re-case
                    // them back to match the input, or the case-only fix is lost (#44).
                    let form_with_casing =
                        with_casing(tr.fixedcase || tr.suggestwf, casing.clone(), sf);
                    tracing::debug!("After casing: '{}'", form_with_casing);
                    weighted.push((tr.weight, (form_with_casing, tr.suggestwf)));

                    tracing::trace!("\t\tsform=\t'{}'", sf);
                }
            }
        }
        order_by_weight(&mut weighted);
        for (_, (form, suggestwf)) in weighted {
            if suggestwf && i == i_c {
                reps_suggestwf.push(form.clone());
            } else if suggestwf {
                tracing::warn!("Saw SUGGESTWF on non-central (co-)cohort, ignoring");
            }
            rep_this_trg.push(form);
        }
        beg = std::cmp::min(beg, trg_beg);
        end = std::cmp::max(end, trg_end);
        let mut reps_next = vec![];
        for rep in &reps {
            // Prepend blank unless at left edge or we have a drop_pre_blank/added_before_blank condition
            let pre_blank = if i == i_left || added_before_blank {
                String::new()
            } else {
                format!("{}{}", prev_added_before_blank, trg.pre_blank)
            };
            if rep_this_trg.is_empty() {
                reps_next.push(format!(
                    "{}{}{}",
                    rep,
                    pre_blank,
                    trg.form.trim_end_matches('"')
                ));
            } else {
                for form in &rep_this_trg {
                    reps_next.push(format!("{}{}{}", rep, pre_blank, form));
                }
            }
        }
        reps = reps_next;
        prev_added_before_blank = if added_before_blank {
            trg.pre_blank.clone()
        } else {
            String::new()
        };
    }

    tracing::debug!("Reps: {:?}", reps);
    for rep in &mut reps {
        *rep = rep.split_whitespace().collect::<Vec<&str>>().join(" ");
        rep.truncate(rep.trim_end().len());
        let trimmed_start = rep.trim_start();
        let trim_amount = rep.len() - trimmed_start.len();
        rep.drain(..trim_amount);
    }
    for sf in &reps {
        tracing::debug!("reps sf=\t'{}'\t{},{}", sf, beg, end);
    }
    if reps_suggestwf.is_empty() {
        Some(((beg, end), reps))
    } else {
        Some(((beg, end), reps_suggestwf))
    }
}

// [spec:drt:req:divvun.suggest.blank-lines+1]
/// The text of one blank line, given its text after the `:` that begins it,
/// unescaped as libdivvun's `clean_blank` unescapes it. A blank of several
/// lines is each of its lines unescaped on its own, put together.
fn clean_blank(raw: &str) -> String {
    let mut escaped = false;
    let mut bol = true; // at beginning of line
    let mut text = String::new();
    for c in raw.chars() {
        if bol && c == ':' {
            bol = false; // skip initial :
        } else if escaped {
            if c == 'n' {
                text.push('\n');
            } else {
                text.push(c);
            }
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c != '[' && c != ']' {
            text.push(c);
            escaped = false;
        } else if c == '\n' {
            text.push(c);
            bol = true;
        }
    }
    text
}

// [spec:drt:def:divvun.suggest.error-tags+1]
fn demote_error_to_coerror(
    source: &Cohort,
    target_errtypes: &mut HashSet<String>,
    target_coerrtypes: &mut HashSet<String>,
) {
    for errtype in &source.errtypes {
        if target_errtypes.remove(errtype) {
            target_coerrtypes.insert(errtype.clone());
        }
    }
}

// [spec:drt:req:divvun.suggest.overlap]
fn expand_errs(errs: &mut Vec<GrammarErr>, text: &str) {
    if errs.len() < 2 {
        return;
    }
    // First expand "backwards" towards errors with lower beg's:
    errs.sort_unstable_by_key(|e| e.start);
    for i in 1..errs.len() {
        let (left, right) = errs.split_at_mut(i);
        let e = &mut right[0];
        for f in left.iter().rev() {
            if f.start < e.start && f.end >= e.start {
                let len = e.start - f.start;
                let add = &text[f.start..e.start];
                e.form = format!("{}{}", add, e.form);
                e.start -= len;
                e.suggestions
                    .iter_mut()
                    .for_each(|r| *r = format!("{}{}", add, r));
            }
        }
    }
    // Then expand "forwards" towards errors with higher end's:
    errs.sort_unstable_by_key(|e| e.end);
    for i in (0..errs.len() - 1).rev() {
        let (left, right) = errs.split_at_mut(i + 1);
        let e = &mut left[i];
        for f in right.iter() {
            if f.end > e.end && f.start <= e.end {
                let len = f.end - e.end;
                let add = &text[e.end..f.end];
                e.form = format!("{}{}", e.form, add);
                e.end += len;
                e.suggestions
                    .iter_mut()
                    .for_each(|r| *r = format!("{}{}", r, add));
            }
        }
    }
}

// [spec:drt:def:divvun.suggest.report]
/// Convert a byte offset to a UTF-16 code unit offset
fn byte_to_utf16_offset(text: &str, byte_offset: usize) -> usize {
    text[..byte_offset].encode_utf16().count()
}

#[repr(transparent)]
#[derive(Default)]
struct IdSet(pub HashSet<Id>);

impl Deref for IdSet {
    type Target = HashSet<Id>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl IdSet {
    fn matches(&self, id_str: &str) -> bool {
        self.0.iter().any(|x| x.matches(id_str))
    }
}

struct Suggester<'a> {
    pub locales: Vec<String>, // requested locales in priority order
    pub fluent_loader: &'a FluentLoader,

    generator: Arc<AnyTransducer>,
    error_mappings: Arc<IndexMap<String, Vec<Id>>>,
    ignores: IdSet,
    delimiters: HashSet<String>, // run_sentence(NulAndDelimiters) will return after seeing a cohort with one of these forms
    hard_limit: usize, // run_sentence(NulAndDelimiters) will always flush after seeing this many cohorts
    generate_all_readings: bool,
}

// [spec:drt:def:divvun.suggest.report]
/// What `divvun.suggest` outputs: the text it checked and the errors it found
/// in it.
#[rt_struct(module = "divvun")]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GrammarOutput {
    /// The text, rebuilt from the stream's word forms and the blanks before,
    /// between and after them, leaving out the forms of cohorts tagged as
    /// added (`&ADDED` and its variants) but not the blanks after them.
    pub text: String,
    /// The errors found. Errors that overlap are each widened to cover the
    /// other, with their suggestions widened to match.
    pub errors: Vec<GrammarErr>,
    /// The unit of the errors' positions: `utf-16` for UTF-16 code units, as
    /// a configured `encoding` of `utf-16` asks for, and `utf-8` for byte
    /// offsets into the UTF-8 text, whatever else was configured.
    pub encoding: String,
}

/// What `suggest`'s `forward()` produces, depending on the `format` config.
enum SuggestOutput {
    Json(GrammarOutput),
    Cg(String),
}

impl<'a> Suggester<'a> {
    pub fn new(
        generator: Arc<AnyTransducer>,
        locales: Vec<String>,
        generate_all_readings: bool,
        fluent_loader: &'a FluentLoader,
        error_mappings: Arc<IndexMap<String, Vec<Id>>>,
        ignores: Option<IdSet>,
    ) -> Self {
        Suggester {
            locales,
            generator,
            error_mappings,
            delimiters: default_delimiters(),
            generate_all_readings,
            hard_limit: 1000,
            ignores: ignores.unwrap_or_default(),
            fluent_loader,
        }
    }

    // [spec:drt:req:divvun.suggest.errors-json]
    fn find_error_id_for_tag(&self, tag: &str) -> Option<&str> {
        for (error_id, ids) in self.error_mappings.iter() {
            for id in ids {
                if id.matches(tag) {
                    return Some(error_id.as_str());
                }
            }
        }
        None
    }

    // [spec:drt:def:divvun.suggest.report]
    // [spec:drt:req:divvun.suggest-encoding]
    fn run(&self, text: &str, encoding: Option<&str>) -> GrammarOutput {
        tracing::debug!("run with input: {:?}", text);
        let sentence = self.run_sentence(text, FlushOn::Nul);

        tracing::debug!(
            "Final sentence: cohorts={}, text={:?}, errs={}",
            sentence.cohorts.len(),
            sentence.text,
            sentence.errs.len()
        );

        let utf16 = encoding == Some("utf-16");
        let output_errs: Vec<GrammarErr> = if utf16 {
            sentence
                .errs
                .into_iter()
                .map(|err| err.into_utf16(&sentence.text))
                .collect()
        } else {
            sentence.errs
        };

        GrammarOutput {
            text: sentence.text,
            errors: output_errs,
            encoding: if utf16 { "utf-16" } else { "utf-8" }.to_string(),
        }
    }

    // [spec:drt:req:divvun.suggest.cg-format]
    /// Re-emit the input CG3 stream with generated suggestions appended to each
    /// cohort, for linguist-readable output (#29). The stream is round-tripped
    /// through cg3-rs (so readings and blanks are preserved verbatim); the
    /// suggestions are generated with the same `generate_group` path as the JSON
    /// output, so the dynamic-compound handling from #31 applies here too.
    fn run_cg(&self, text: &str) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        let input = cg3::Output::new(text.trim());
        for block in input.iter() {
            let Ok(block) = block else { continue };
            match &block {
                cg3::Block::Cohort(cohort) => {
                    let _ = writeln!(out, "\"<{}>\"", cohort.word_form);
                    let subs: Vec<Reading> = cohort
                        .readings
                        .iter()
                        .map(|r| proc_subreading(r, self.generate_all_readings))
                        .collect();
                    for group in group_readings(cohort) {
                        // The reading (and any compound sub-readings), verbatim.
                        for &i in &group {
                            let _ = writeln!(out, "{}", cohort.readings[i]);
                        }
                        // After a SUGGEST analysis, append "<ana>\t<form,form,...>",
                        // exactly like divvun-suggest's run_cg.
                        if group
                            .iter()
                            .any(|&i| !cohort.readings[i].removed && subs[i].suggest)
                        {
                            let (ana, mut forms) =
                                generate_group(&self.generator, cohort, &subs, &group);
                            dedup_keep_first(&mut forms);
                            let _ = writeln!(out, "{}\t{}", ana, forms.join(","));
                        }
                    }
                }
                // Blanks / superblanks / text, verbatim.
                _ => {
                    let _ = write!(out, "{}", block);
                }
            }
        }
        out
    }

    // [spec:drt:req:divvun.suggest.messages+1]
    // [spec:drt:req:divvun.suggest.span+3]
    // [spec:drt:req:divvun.suggest.span.tidy]
    // [spec:drt:req:divvun.suggest-ignore]
    fn cohort_errs(
        &self,
        err_id: &str,
        cg3_tag: &str,
        i_c: usize,
        c: &Cohort,
        sentence: &Sentence,
        text: &str,
    ) -> Option<GrammarErr> {
        tracing::debug!("COHORT ERRS: {text:?}");
        if c.is_empty()
            || matches!(
                c.added,
                AddedStatus::AddedAfterBlank | AddedStatus::AddedBeforeBlank
            )
        {
            return None;
        } else if self.ignores.matches(cg3_tag) {
            return None;
        }

        // Build message-template args:
        //   {$1}  -> the error cohort's own form
        //   {$2}+ -> wordform(s) of cohorts related via a relation named "$N"
        //           (matched by MSG_TEMPLATE_REL), multiple targets joined with
        //           ", ", across the readings carrying this error tag or none.
        let mut args = FluentArgs::new();
        args.set("1", c.form.as_str());

        let mut template_args: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for r in &c.readings {
            if !r.errtypes.is_empty() && !r.errtypes.contains(cg3_tag) {
                continue;
            }
            for (rel_name, target_id) in &r.rels {
                // $1 is reserved for the error form, even if a "$1" relation exists.
                if rel_name == "$1" || !MSG_TEMPLATE_REL.is_match(rel_name) {
                    continue;
                }
                let Some(&i_t) = sentence.ids_cohorts.get(target_id) else {
                    continue;
                };
                let Some(target) = sentence.cohorts.get(i_t) else {
                    continue;
                };
                // Relation "$2" fills Fluent variable "2".
                let arg_key = rel_name.trim_start_matches('$').to_string();
                template_args
                    .entry(arg_key)
                    .or_default()
                    .push(target.form.clone());
            }
        }
        for (key, forms) in &template_args {
            args.set(key.clone(), forms.join(", "));
        }

        let locale_refs: Vec<&str> = self.locales.iter().map(String::as_str).collect();
        let mut msg = localized_message(self.fluent_loader, &locale_refs, err_id, Some(&args))
            .unwrap_or_else(|| {
                tracing::debug!("WARNING: No Fluent message for \"{}\"", err_id);
                (err_id.to_string(), err_id.to_string())
            });
        // End set msg
        // Begin set beg, end, form, rep:
        let mut start = c.pos;
        let mut end = c.pos + c.form.len();
        let mut suggestions = Vec::new();
        for r in &c.readings {
            if !r.errtypes.contains(cg3_tag) {
                continue; // Only process readings with the CG3 error tag
            }
            // If there are LEFT/RIGHT added relations, add suggestions with those concatenated to our form
            // TODO: What about our current suggestions of the same error tag? Currently just using wordform
            let squiggle = squiggle_bounds(&r.rels, sentence, i_c);
            if let Some((bounds, sforms)) = build_squiggle_replacement(
                r, cg3_tag, i_c, c, sentence, start, end, squiggle.0, squiggle.1,
            ) {
                start = bounds.0;
                end = bounds.1;
                suggestions.extend(sforms);
            }
        }

        // Avoid unchanging replacements:
        let form = &text[start..end];
        suggestions.retain(|r| r != form);
        // No duplicates:
        dedup_keep_first(&mut suggestions);
        // Suggestion placeholders: €1, €2, ... -> 1st, 2nd, ... suggestion.
        for (i, suggestion) in suggestions.iter().enumerate() {
            let placeholder = format!("€{}", i + 1);
            msg.0 = msg.0.replace(&placeholder, suggestion);
            msg.1 = msg.1.replace(&placeholder, suggestion);
        }
        Some(GrammarErr {
            form: form.to_string(),
            start,
            end,
            error_id: err_id.to_string(),
            title: msg.0,
            description: msg.1,
            suggestions,
        })
    }

    // [spec:drt:def:divvun.suggest.error-tags+1]
    // [spec:drt:req:divvun.suggest.errors-json]
    // [spec:drt:req:divvun.suggest.per-reading]
    fn mk_errs(&self, sentence: &mut Sentence) {
        tracing::debug!("mk_errs {:?}", sentence.text);
        let text = &sentence.text;

        // Preprocessing, demote target &error to co&error:
        // Sometimes input has &errortag on relation targets instead of
        // co&errortag. We allow that, but we should then treat it as a
        // co&errortag (since the relation source is the "main" error):

        // Collect all the relation targets that need error demotion
        let mut targets_to_demote = Vec::new();
        for i_c in 0..sentence.cohorts.len() {
            for reading in &sentence.cohorts[i_c].readings {
                for (rel_name, target_id) in &reading.rels {
                    if LEFT_RIGHT_DELETE_REL.is_match(rel_name) {
                        if let Some(&i_t) = sentence.ids_cohorts.get(target_id) {
                            if i_t < sentence.cohorts.len() && i_t != i_c {
                                targets_to_demote.push((i_t, i_c));
                            }
                        }
                    }
                }
            }
        }

        // Now apply the demotions
        for (i_t, i_c) in targets_to_demote {
            let (source_cohorts, target_cohorts) =
                sentence.cohorts.split_at_mut(std::cmp::max(i_t, i_c));
            let (source, target) = if i_c < i_t {
                (
                    &source_cohorts[i_c],
                    &mut target_cohorts[i_t - source_cohorts.len()],
                )
            } else {
                (
                    &target_cohorts[i_c - source_cohorts.len()],
                    &mut source_cohorts[i_t],
                )
            };

            demote_error_to_coerror(source, &mut target.errtypes, &mut target.coerrtypes);
            for reading in &mut target.readings {
                demote_error_to_coerror(source, &mut reading.errtypes, &mut reading.coerrtypes);
            }
        }

        // Now actually find and mark up all the errors and suggestions:
        let mut errs = vec![];
        let s = sentence.clone();
        for (i_c, c) in sentence.cohorts.iter_mut().enumerate() {
            let mut c_errtypes = HashSet::new();
            for r in &c.readings {
                if r.coerror {
                    // Needed for backwards-compatibility with `COERROR &errtag` readings
                    continue;
                }
                c_errtypes.extend(r.errtypes.iter());
            }
            for errtype in c_errtypes {
                if errtype.is_empty() {
                    continue;
                }

                // Find the mapped error ID for this CG3 tag
                let err_id = self.find_error_id_for_tag(errtype).unwrap_or(errtype);

                tracing::debug!("CG3 tag '{}' maps to error ID '{}'", errtype, err_id);

                let err = self.cohort_errs(err_id, errtype, i_c, c, &s, text);
                if let Some(err) = err {
                    c.errs.push(err.clone());
                    errs.push(err);
                }
            }
        }
        sentence.errs.extend(errs);
        // Postprocessing for overlapping errors:
        expand_errs(&mut sentence.errs, &text);
    }

    // [spec:drt:sem:divvun.suggest+3]
    // [spec:drt:req:divvun.suggest.libdivvun-parity+1]
    // [spec:drt:req:divvun.suggest.blank-lines+1]
    // [spec:drt:req:divvun.suggest.added-blank]
    fn run_sentence(&self, reader: &str, flush_on: FlushOn) -> Sentence {
        let input = cg3::Output::new(reader);
        let mut sentence = Sentence::default();
        let mut pos = 0;
        let mut blank = String::new(); // Accumulated blank for next cohort, unescaped
        let mut current_cohort: Option<Cohort> = None; // Current cohort being built (delayed save pattern)

        tracing::debug!("run_sentence with reader length: {}", reader.len());

        for block in input.iter() {
            let block = match block {
                Ok(b) => b,
                Err(e) => {
                    tracing::warn!("Error parsing CG3 output: {}", e);
                    continue;
                }
            };

            match block {
                cg3::Block::Cohort(cg_cohort) => {
                    tracing::debug!("Processing cohort: {:?}", cg_cohort.word_form);

                    if current_cohort.is_none() {
                        // The blank before the first cohort is text too, so
                        // that positions count from the start of the input.
                        sentence.text.push_str(&blank);
                        pos += blank.len();
                    }
                    // Save the previous cohort if we have one (delayed save pattern)
                    if let Some(mut cohort) = current_cohort.take() {
                        cohort.pos = pos;

                        // An added cohort's form is not in the text, but
                        // the blank after it is, as in libdivvun.
                        if cohort.added == AddedStatus::NotAdded {
                            sentence.text.push_str(&cohort.form);
                            pos += cohort.form.len();
                        }
                        sentence.text.push_str(&blank);
                        pos += blank.len();

                        // Track ID mapping before pushing
                        if cohort.id != 0 {
                            sentence
                                .ids_cohorts
                                .insert(cohort.id, sentence.cohorts.len());
                        }
                        sentence.cohorts.push(cohort);
                    }

                    // The accumulated blank belongs *before* the cohort we're about to
                    // build (pre_blank), not after the one we just saved.
                    let pre_blank = std::mem::take(&mut blank);
                    current_cohort = Some(self.process_cohort(&cg_cohort, pos, pre_blank));

                    // Check for flushing conditions
                    if flush_on == FlushOn::NulAndDelimiters {
                        if crate::modules::cg3_util::is_sentence_boundary(
                            &cg_cohort,
                            &self.delimiters,
                        ) {
                            break;
                        }
                        if sentence.cohorts.len() >= self.hard_limit {
                            tracing::warn!(
                                "Hard limit of {} cohorts reached - forcing break.",
                                self.hard_limit
                            );
                            break;
                        }
                    }
                }
                cg3::Block::StreamCmd(_text) | cg3::Block::Text(_text) => {
                    // tracing::debug!("Accumulating text block: {:?}", text);
                    // raw_blank.push_str(&text);

                    // // Add to sentence text and update position
                    // let clean = clean_blank(&text);
                    // sentence.text.push_str(&clean);
                    // pos += clean.len();
                }
                cg3::Block::Escaped(escaped) => {
                    tracing::debug!("Accumulating escaped block: {:?}", escaped);
                    blank.push_str(&clean_blank(escaped));
                }
            }
        }

        // The blank still accumulated here trails the last cohort, or is all
        // the input when it has no cohort.
        if let Some(mut cohort) = current_cohort {
            cohort.pos = pos;

            // Nothing is positioned after the last cohort, so unlike the loop
            // above this does not advance `pos`.
            if cohort.added == AddedStatus::NotAdded {
                sentence.text.push_str(&cohort.form);
            }

            // Track ID mapping before pushing
            if cohort.id != 0 {
                sentence
                    .ids_cohorts
                    .insert(cohort.id, sentence.cohorts.len());
            }
            sentence.cohorts.push(cohort);
        }
        sentence.text.push_str(&blank);

        self.mk_errs(&mut sentence);
        sentence
    }

    // [spec:drt:def:divvun.suggest.error-tags+1]
    // [spec:drt:req:divvun.suggest.per-reading]
    fn process_cohort(&self, cg_cohort: &cg3::Cohort, pos: usize, pre_blank: String) -> Cohort {
        let mut cohort = Cohort {
            form: cg_cohort.word_form.to_string(),
            pos,
            pre_blank,
            ..Default::default()
        };
        let subs: Vec<Reading> = cg_cohort
            .readings
            .iter()
            .map(|r| proc_subreading(r, self.generate_all_readings))
            .collect();
        for group in group_readings(cg_cohort) {
            let Some(reading) = proc_reading(&self.generator, cg_cohort, &subs, &group) else {
                continue;
            };
            cohort.errtypes.extend(reading.errtypes.iter().cloned());
            cohort.coerrtypes.extend(reading.coerrtypes.iter().cloned());
            if reading.id != 0 {
                cohort.id = reading.id;
            }
            if reading.added != AddedStatus::NotAdded {
                cohort.added = reading.added;
            }
            cohort.readings.push(reading);
        }
        cohort
    }
}

#[cfg(test)]
mod order_by_weight_tests {
    use super::order_by_weight;

    fn forms(items: &[(Option<f64>, String)]) -> Vec<&str> {
        items.iter().map(|(_, f)| f.as_str()).collect()
    }

    fn row(w: Option<f64>, f: &str) -> (Option<f64>, String) {
        (w, f.to_string())
    }

    #[test]
    fn sorts_weighted_cheapest_first() {
        let mut items = vec![
            row(Some(9.0), "expensive"),
            row(Some(1.0), "cheap"),
            row(Some(5.0), "middling"),
        ];
        order_by_weight(&mut items);
        assert_eq!(forms(&items), ["cheap", "middling", "expensive"]);
    }

    #[test]
    fn leaves_unweighted_entries_pinned() {
        // &SUGGEST/&SUGGESTWF forms carry no speller weight and must not be
        // shuffled against one: "grammar" stays at index 1 while the weighted
        // entries around it swap.
        let mut items = vec![
            row(Some(9.0), "expensive"),
            row(None, "grammar"),
            row(Some(1.0), "cheap"),
        ];
        order_by_weight(&mut items);
        assert_eq!(forms(&items), ["cheap", "grammar", "expensive"]);
    }

    #[test]
    fn equal_weights_keep_emitted_order() {
        let mut items = vec![
            row(Some(2.0), "first"),
            row(Some(2.0), "second"),
            row(Some(1.0), "cheapest"),
        ];
        order_by_weight(&mut items);
        assert_eq!(forms(&items), ["cheapest", "first", "second"]);
    }

    #[test]
    fn single_weighted_entry_is_untouched() {
        let mut items = vec![row(None, "a"), row(Some(3.0), "b"), row(None, "c")];
        order_by_weight(&mut items);
        assert_eq!(forms(&items), ["a", "b", "c"]);
    }
}

#[cfg(test)]
mod dedup_tests {
    use super::dedup_keep_first;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    // [spec:drt:req:divvun.suggest.suggestions+1/test]
    #[test]
    fn drops_non_adjacent_repeats() {
        // The real shape: two analysis groups of one lemma generate the same
        // form with a third form between them. Vec::dedup keeps both.
        let mut items = v(&["háliidat", "háliidit", "háliidedjet", "háliidit"]);
        dedup_keep_first(&mut items);
        assert_eq!(items, v(&["háliidat", "háliidit", "háliidedjet"]));
    }

    // [spec:drt:req:divvun.suggest.suggestions+1/test]
    #[test]
    fn keeps_first_occurrence_position() {
        let mut items = v(&["b", "a", "b", "c"]);
        dedup_keep_first(&mut items);
        assert_eq!(items, v(&["b", "a", "c"]));
    }

    // [spec:drt:req:divvun.suggest.suggestions+1/test]
    #[test]
    fn leaves_a_list_without_repeats_alone() {
        let mut items = v(&["a", "b", "c"]);
        dedup_keep_first(&mut items);
        assert_eq!(items, v(&["a", "b", "c"]));
    }
}

#[cfg(test)]
mod blank_tests;

#[cfg(test)]
mod encoding_tests;

#[cfg(all(test, feature = "fs"))]
mod fixture_tests;

#[cfg(test)]
mod ignore_tests;

#[cfg(test)]
mod relations_tests;

#[cfg(test)]
mod span_tests;

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod weights_tests;
