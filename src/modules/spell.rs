use std::{collections::HashMap, sync::Arc};

use async_trait::async_trait;
use divvun_fst::speller::Speller;
use divvun_runtime_macros::rt_command;

use crate::ast;
use crate::util::worker::Worker;

use super::{CommandRunner, Context, Error, PipelineValue, PipelineValues};

// [spec:drt:req:spell.suggest.models]
/// The speller's transducer: memory-mapped where there are files, and read
/// in place from the bundle's bytes where there are not.
#[cfg(feature = "fs")]
type Thfst = divvun_fst::transducer::thfst::MmapThfstTransducer;
// [spec:drt:req:spell.suggest.models]
#[cfg(not(feature = "fs"))]
type Thfst = divvun_fst::transducer::thfst::BytesThfstTransducer;

// [spec:drt:sem:spell.suggest]
/// Splits the input text at word boundaries and gives the speller's
/// suggestions for every piece, spaces and punctuation included.
///
/// The output is a JSON array with an object for each piece:
/// `index`, its byte offset in the input; `word`, the piece; and
/// `suggestions`, each an object with the suggested `value` and its `weight`,
/// lower being better. `lexicon_path` and `mutator_path` name the speller's
/// lexicon and error model, THFST transducers in the bundle's assets.
#[derive(facet::Facet)]
struct Suggest {
    #[facet(opaque)]
    _context: Arc<Context>,
    #[facet(opaque)]
    worker: Worker<String, serde_json::Value>,
}

// [spec:drt:req:spell.suggest.models]
// [spec:drt:req:spell.suggest-output]
#[rt_command(
    module = "spell",
    name = "suggest",
    output = "Json",
    args = [lexicon_path = "Path", mutator_path = "Path"]
)]
impl Suggest {
    pub async fn new(
        context: Arc<Context>,
        mut kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, Error> {
        use divvun_fst::tokenizer::Tokenize as _;

        let lexicon_path = kwargs
            .remove("lexicon_path")
            .and_then(|x| x.value)
            .and_then(|x| x.try_as_string())
            .ok_or_else(|| {
                Error::msg("lexicon_path missing").at("pipeline.json", "/args/lexicon_path")
            })?;
        let mutator_path = kwargs
            .remove("mutator_path")
            .and_then(|x| x.value)
            .and_then(|x| x.try_as_string())
            .ok_or_else(|| {
                Error::msg("mutator_path missing").at("pipeline.json", "/args/mutator_path")
            })?;

        let lexicon = context.load_fst::<Thfst>(&lexicon_path)?;
        let mutator = context.load_fst::<Thfst>(&mutator_path)?;
        let speller = divvun_fst::speller::HfstSpeller::new(mutator, lexicon);

        let worker = Worker::spawn("spell::suggest", move || {
            move |input: String| {
                let results = input
                    .word_bound_indices()
                    .map(|(pos, word)| {
                        let results = speller.clone().suggest(word);
                        serde_json::json!({ "index": pos, "word": word, "suggestions": results })
                    })
                    .collect();

                serde_json::Value::Array(results)
            }
        })
        .map_err(Error::wrap)?;

        Ok(Arc::new(Self {
            _context: context,
            worker,
        }) as _)
    }
}

// [spec:drt:sem:spell.suggest]
// [spec:drt:req:spell.suggest-output]
#[async_trait]
impl CommandRunner for Suggest {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, crate::modules::Error> {
        let input = input.try_into_string()?;

        let value = self
            .worker
            .call(input)
            .await
            .map_err(|e| Error::msg(format!("spell::suggest: {e}")))?;

        Ok(PipelineValue::Json(value).into())
    }

    fn name(&self) -> &'static str {
        "spell::suggest"
    }
}

#[cfg(test)]
#[cfg(feature = "fs")]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::bundle::Bundle;

    const ALPHABET: [&str; 5] = ["@_EPSILON_SYMBOL_@", "c", "a", "t", "k"];

    /// An arc of a transducer: input and output symbol, the state it goes
    /// to, and its weight.
    type Edge = (u16, u16, u32, f32);

    /// Writes a THFST transducer over `ALPHABET` into the directory `dir`:
    /// each state its final weight, if it is final, and its arcs, those on
    /// one input symbol next to each other.
    fn write_thfst(dir: &Path, states: &[(Option<f32>, &[Edge])]) {
        const TARGET_TABLE: u32 = 0x8000_0000;
        let entry = |buf: &mut Vec<u8>, symbol: u16, target: u32| {
            buf.extend(symbol.to_le_bytes());
            buf.extend(0u16.to_le_bytes());
            buf.extend(target.to_le_bytes());
        };
        let width = ALPHABET.len() as u32 + 1;
        let (mut index, mut transitions, mut arcs) = (Vec::new(), Vec::new(), 0);
        for (final_weight, state_arcs) in states {
            entry(
                &mut index,
                0xFFFF,
                final_weight.map_or(u32::MAX, f32::to_bits),
            );
            for symbol in 0..ALPHABET.len() as u16 {
                match state_arcs.iter().position(|arc| arc.0 == symbol) {
                    Some(at) => entry(&mut index, symbol, TARGET_TABLE + arcs + at as u32),
                    None => entry(&mut index, 0xFFFF, u32::MAX),
                }
            }
            for (input, output, target, weight) in state_arcs.iter() {
                transitions.extend(input.to_le_bytes());
                transitions.extend(output.to_le_bytes());
                transitions.extend((target * width).to_le_bytes());
                transitions.extend(weight.to_bits().to_le_bytes());
            }
            arcs += state_arcs.len() as u32;
        }
        let alphabet = serde_json::json!({
            "key_table": ALPHABET,
            "initial_symbol_count": ALPHABET.len(),
            "flag_state_size": 0,
            "length": ALPHABET.len(),
            "string_to_symbol": { "c": 1, "a": 2, "t": 3, "k": 4 },
            "operations": {},
            "identity_symbol": null,
            "unknown_symbol": null,
        });
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("alphabet"), alphabet.to_string()).unwrap();
        std::fs::write(dir.join("index"), index).unwrap();
        std::fs::write(dir.join("transition"), transitions).unwrap();
    }

    /// A bundle directory whose assets are a lexicon of the one word `cat`
    /// and an error model that keeps every letter and may make a `k` a `c`.
    fn speller_bundle() -> (tempfile::TempDir, Arc<Context>) {
        let dir = tempfile::tempdir().unwrap();
        let assets = dir.path().join("assets");
        write_thfst(
            &assets.join("lexicon.thfst"),
            &[
                (None, &[(1, 1, 1, 0.0)]),
                (None, &[(2, 2, 2, 0.0)]),
                (None, &[(3, 3, 3, 0.0)]),
                (Some(0.0), &[]),
            ],
        );
        let mutator: [Edge; 5] = [
            (1, 1, 0, 0.0),
            (2, 2, 0, 0.0),
            (3, 3, 0, 0.0),
            (4, 4, 0, 0.0),
            (4, 1, 0, 5.0),
        ];
        write_thfst(&assets.join("mutator.thfst"), &[(Some(0.0), &mutator)]);
        let context = Arc::new(Context {
            data: crate::modules::DataRef::Path(dir.path().to_path_buf()),
            dev: false,
            base_path: None,
        });
        (dir, context)
    }

    fn args(lexicon: &str, mutator: &str) -> HashMap<String, ast::Arg> {
        let path = |value: &str| ast::Arg {
            r#type: "path".into(),
            value_type: None,
            value: Some(ast::Value::String(value.into())),
        };
        HashMap::from([
            ("lexicon_path".to_string(), path(lexicon)),
            ("mutator_path".to_string(), path(mutator)),
        ])
    }

    fn suggests_cat_for_kat(report: Result<serde_json::Value, String>) -> Result<(), String> {
        let json = report?;
        let first = &json[0];
        if first["index"] == 0
            && first["word"] == "kat"
            && first["suggestions"][0]["value"] == "cat"
        {
            Ok(())
        } else {
            Err(format!("the report was {json}"))
        }
    }

    // [spec:drt:req:spell.suggest-output/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn suggestions_come_as_a_json_array() -> Result<(), String> {
        async fn step() -> Result<serde_json::Value, String> {
            let (_dir, context) = speller_bundle();
            let suggest = Suggest::new(context, args("lexicon.thfst", "mutator.thfst"))
                .await
                .expect("the speller loads");
            let values = suggest
                .forward("kat".to_string().into(), Arc::new(serde_json::Value::Null))
                .await
                .expect("the input runs");
            match values.0.as_slice() {
                [PipelineValue::Json(json)] => Ok(json.clone()),
                _ => Err(format!("one JSON value, not {values:?}")),
            }
        }
        suggests_cat_for_kat(step().await)
    }

    fn names_the_absent_model(helps: Vec<String>) -> Result<(), String> {
        if helps.len() == 2 && helps.iter().all(|help| help.ends_with("absent.thfst")) {
            Ok(())
        } else {
            Err(format!("the errors' helps were {helps:?}"))
        }
    }

    // [spec:drt:req:spell.suggest-output/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_model_that_does_not_load_fails_building() -> Result<(), String> {
        async fn step() -> Vec<String> {
            let (_dir, context) = speller_bundle();
            let mut helps = Vec::new();
            for (lexicon, mutator) in [
                ("absent.thfst", "mutator.thfst"),
                ("lexicon.thfst", "absent.thfst"),
            ] {
                helps.push(
                    match Suggest::new(context.clone(), args(lexicon, mutator)).await {
                        Ok(_) => format!("{lexicon} and {mutator} both loaded"),
                        Err(error) => match miette::Diagnostic::help(&error) {
                            Some(help) => help.to_string(),
                            None => format!("{error}, with no help"),
                        },
                    },
                );
            }
            helps
        }
        names_the_absent_model(step().await)
    }

    fn needs_both_models(seen: Vec<String>) -> Result<(), String> {
        let [lexicon, lexicon_built, mutator, mutator_built] = seen.as_slice() else {
            return Err(format!("{seen:?}"));
        };
        for (loaded, built, name) in [
            (lexicon, lexicon_built, "lexicon_path"),
            (mutator, mutator_built, "mutator_path"),
        ] {
            if *loaded != format!("at pipeline.json:/commands/c/args/{name}") {
                return Err(format!("loading without {name} fails {loaded}"));
            }
            if !built.ends_with(&format!(" at pipeline.json:/args/{name}")) {
                return Err(format!("building without {name} fails {built}"));
            }
        }
        Ok(())
    }

    // [spec:drt:req:spell.suggest.models/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn building_needs_both_models() -> Result<(), String> {
        /// For each model left out, the help of loading the command, and then
        /// the message and help of building it with `Suggest::new`.
        async fn step() -> Vec<String> {
            let (dir, _) = speller_bundle();
            let path = |value: &str| serde_json::json!({ "type": "path", "value": value });
            let models = serde_json::json!({
                "lexicon_path": path("lexicon.thfst"),
                "mutator_path": path("mutator.thfst")
            });
            let load = |args: &serde_json::Value| {
                let input = serde_json::json!({ "ref": "#/entry" });
                let c = serde_json::json!({ "module": "spell", "command": "suggest", "args": args, "input": input, "returns": "string" });
                let pipeline = serde_json::json!({ "entry": { "value_type": "string" }, "output": { "ref": "c" }, "commands": { "c": c } });
                std::fs::write(dir.path().join("pipeline.json"), pipeline.to_string()).unwrap();
                Bundle::from_path(dir.path())
            };
            let context = Arc::clone(load(&models).await.expect("it loads").context());
            let mut seen = Vec::new();
            for name in ["lexicon_path", "mutator_path"] {
                let mut args = models.clone();
                args.as_object_mut().unwrap().remove(name);
                let loaded = load(&args).await.err().expect("loading fails");
                let help = miette::Diagnostic::help(&loaded).map(|h| h.to_string());
                seen.push(help.unwrap_or_default());
                let args: HashMap<String, ast::Arg> = serde_json::from_value(args).unwrap();
                let built = Suggest::new(Arc::clone(&context), args).await;
                let refused = built.err().map(|e| {
                    let help = miette::Diagnostic::help(&e).map(|h| h.to_string());
                    format!("{e} {}", help.unwrap_or_default())
                });
                seen.push(refused.unwrap_or_default());
            }
            seen
        }
        needs_both_models(step().await)
    }
}
