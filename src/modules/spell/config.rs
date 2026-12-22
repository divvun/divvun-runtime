//! The speller configuration `spell.suggest` and `divvun.cgspell` both take.

use divvun_runtime_macros::rt_struct;
use serde::{Deserialize, Serialize};

use crate::{ast, modules::Error};

/// configurable extra penalties for edit distance: weight added to a
/// suggestion according to where in the word its edits fall
// Field names are kebab-case to match `divvun_fst::speller::ReweightingConfig`,
// which is what the values are actually deserialized into. This mirror only
// exists to generate the TypeScript type, so a mismatch here does not fail:
// serde fills the default and the setting is silently ignored.
// [spec:drt:req:divvun.cgspell-config]
#[rt_struct(module = "divvun", module = "spell")]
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
// `divvun_fst::speller::SpellerConfig`, which is kebab-case.
// [spec:drt:req:divvun.cgspell-config]
// [spec:drt:def:divvun.cgspell.config]
// [spec:drt:req:spell.suggest.config]
#[rt_struct(module = "divvun", module = "spell")]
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

// [spec:drt:def:divvun.cgspell.config]
// [spec:drt:req:divvun.cgspell.config-errors]
// [spec:drt:req:divvun.cgspell-config]
// [spec:drt:req:spell.suggest.config]
/// Reads a command's `config` argument, giving the speller's defaults when
/// there is none. Fails, at `/args/config`, when it does not read as a speller
/// configuration.
///
/// A setting may be named in snake_case, as the generated TypeScript types
/// name it, or in the speller's kebab-case: the speller knows some settings,
/// such as `boundary-edit-weight`, by their kebab-case name alone, so every
/// name is read with its `_`s as `-`s.
pub(crate) fn speller_config(
    value: Option<ast::Value>,
) -> Result<divvun_fst::speller::SpellerConfig, Error> {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// `config` as a command's `config` argument gives it.
    fn config_arg(config: serde_json::Value) -> Option<ast::Value> {
        let arg: ast::Arg =
            serde_json::from_value(serde_json::json!({ "type": "SpellerConfig", "value": config }))
                .expect("the argument parses");
        arg.value
    }

    // [spec:drt:req:divvun.cgspell-config/test]
    #[test]
    fn every_snake_case_setting_takes_effect() -> Result<(), String> {
        fn step() -> Vec<String> {
            let snake = speller_config(config_arg(serde_json::json!({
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
            })))
            .expect("the config reads");
            let kebab = speller_config(config_arg(serde_json::json!({
                "boundary-edit-weight": 1.5,
                "initial-case-weight": 0.5,
            })))
            .expect("the config reads");
            let reweight = (snake.reweight.as_ref())
                .map(|r| (r.start_penalty, r.end_penalty, r.mid_penalty, r.curve));
            vec![
                format!("n_best {:?}", snake.n_best),
                format!("max_weight {:?}", snake.max_weight),
                format!("beam {:?}", snake.beam),
                format!("reweight {reweight:?}"),
                format!("completion_marker {:?}", snake.completion_marker),
                format!("recase {}", snake.recase),
                format!("search_budget {:?}", snake.search_budget),
                format!("word_split_weight {:?}", snake.word_split_weight),
                format!("boundary_edit_weight {:?}", snake.boundary_edit_weight),
                format!("initial_case_weight {:?}", snake.initial_case_weight),
                format!("astar_lookahead {}", snake.astar_lookahead),
                format!("search_dedup {}", snake.search_dedup),
                format!("mutator_subsets {}", snake.mutator_subsets),
                format!("boundary-edit-weight {:?}", kebab.boundary_edit_weight),
                format!("initial-case-weight {:?}", kebab.initial_case_weight),
            ]
        }
        fn assert(read: Vec<String>) -> Result<(), String> {
            let want = [
                "n_best Some(3)",
                "max_weight Some(Weight(40.5))",
                "beam Some(Weight(15.5))",
                "reweight Some((2.5, 10.0, 5.0, Some(3.0)))",
                "completion_marker Some(\"#\")",
                "recase false",
                "search_budget Some(1000)",
                "word_split_weight Some(Weight(2.5))",
                "boundary_edit_weight Some(Weight(1.5))",
                "initial_case_weight Some(Weight(0.5))",
                "astar_lookahead true",
                "search_dedup false",
                "mutator_subsets false",
                "boundary-edit-weight Some(Weight(1.5))",
                "initial-case-weight Some(Weight(0.5))",
            ];
            if read == want {
                Ok(())
            } else {
                Err(format!("read {read:#?}, want {want:#?}"))
            }
        }
        assert(step())
    }

    fn no_required_fields(required: Vec<String>) -> Result<(), String> {
        if required.is_empty() {
            Ok(())
        } else {
            Err(format!("required fields: {required:?}"))
        }
    }

    /// The fields the TypeScript of `module` declares for each of the two
    /// types.
    fn generated_types(module: &str) -> [(&'static str, String); 2] {
        let dir = tempfile::tempdir().expect("tempdir");
        crate::ts::generate(dir.path()).expect("ts generate");
        let file = format!("{module}.ts");
        let ts = std::fs::read_to_string(dir.path().join(&file)).expect("read the module's file");
        [
            <SpellerConfig as facet::Facet>::SHAPE.type_identifier,
            <ReweightingConfig as facet::Facet>::SHAPE.type_identifier,
        ]
        .map(|name| {
            let fields = ts
                .split(&format!("export interface {name} {{"))
                .nth(1)
                .and_then(|rest| rest.split("\n}").next())
                .unwrap_or_else(|| panic!("{file} declares {name}"));
            (name, fields.to_string())
        })
    }

    // [spec:drt:req:divvun.cgspell-config/test]
    #[test]
    fn every_generated_config_field_is_optional() -> Result<(), String> {
        fn step() -> Vec<String> {
            generated_types("spell")
                .into_iter()
                .flat_map(|(name, fields)| {
                    fields
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty() && !line.starts_with("/**"))
                        .filter(|line| !line.split(':').next().unwrap_or("").ends_with('?'))
                        .map(move |line| format!("{name}: {line}"))
                        .collect::<Vec<_>>()
                })
                .collect()
        }
        no_required_fields(step())
    }

    /// What `config`'s type is in the options of `spell.ts`'s `suggest`, and
    /// then the types `spell.ts` and `divvun.ts` declare for it.
    #[cfg(feature = "mod-divvun")]
    type Declared = (String, [[(&'static str, String); 2]; 2]);

    // [spec:drt:req:spell.suggest.config/test]
    #[cfg(feature = "mod-divvun")]
    #[test]
    fn both_modules_declare_the_same_config() -> Result<(), String> {
        fn step() -> Declared {
            let dir = tempfile::tempdir().expect("tempdir");
            crate::ts::generate(dir.path()).expect("ts generate");
            let ts = std::fs::read_to_string(dir.path().join("spell.ts")).expect("read spell.ts");
            let config = (ts.split("export interface SuggestOptions {").nth(1))
                .and_then(|options| options.lines().find(|line| line.contains("config")))
                .unwrap_or_default();
            let types = ["spell", "divvun"].map(generated_types);
            (config.trim().to_string(), types)
        }
        fn assert((config, [spell, divvun]): Declared) -> Result<(), String> {
            if config != "config?: SpellerConfig;" {
                return Err(format!("suggest takes {config:?}"));
            }
            if spell != divvun {
                return Err(format!("{spell:#?} in spell.ts, {divvun:#?} in divvun.ts"));
            }
            Ok(())
        }
        assert(step())
    }

    fn no_missing_config_keys(missing: Vec<String>) -> Result<(), String> {
        if missing.is_empty() {
            Ok(())
        } else {
            Err(format!("keys a pipeline could set and lose: {missing:?}"))
        }
    }

    // [spec:drt:def:divvun.cgspell.config/test]
    /// Every key the speller's own config carries must survive this mirror.
    ///
    /// The mirror exists to generate the TypeScript type; serde drops what it
    /// does not declare, so a field missing here is a setting a pipeline can
    /// write and never get.
    #[test]
    fn the_mirror_declares_every_speller_config_key() -> Result<(), String> {
        fn step() -> Vec<String> {
            let real = serde_json::to_value(divvun_fst::speller::SpellerConfig::default())
                .expect("the speller config serializes");
            let real_keys = real.as_object().expect("a JSON object");

            let mirrored = serde_json::to_value(
                SpellerConfig::try_from(divvun_fst::speller::SpellerConfig::default())
                    .expect("the mirror accepts the speller's own config"),
            )
            .expect("the mirror serializes");
            let mirrored_keys = mirrored.as_object().expect("a JSON object");

            real_keys
                .keys()
                .filter(|k| *k != "verbose" && !mirrored_keys.contains_key(*k))
                .cloned()
                .collect()
        }
        no_missing_config_keys(step())
    }
}
