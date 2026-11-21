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
/// The output is the text of a JSON array with an object for each piece:
/// `index`, its byte offset in the input; `word`, the piece; and
/// `suggestions`, each an object with the suggested `value` and its `weight`,
/// lower being better. `lexicon_path` and `mutator_path` name the speller's
/// lexicon and error model, THFST transducers in the bundle's assets.
#[derive(facet::Facet)]
struct Suggest {
    #[facet(opaque)]
    _context: Arc<Context>,
    #[facet(opaque)]
    worker: Worker<String, String>,
}

// [spec:drt:req:spell.suggest.models]
#[rt_command(
    module = "spell",
    name = "suggest",
    input = [String],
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

        let model_context = context.clone();
        let worker = Worker::spawn("spell::suggest", move || {
            let lexicon = model_context.load_fst::<Thfst>(&lexicon_path).unwrap();
            let mutator = model_context.load_fst::<Thfst>(&mutator_path).unwrap();
            let speller = divvun_fst::speller::HfstSpeller::new(mutator, lexicon);

            move |input: String| {
                let results = input
                    .word_bound_indices()
                    .map(|(pos, word)| {
                        let results = speller.clone().suggest(&word);
                        serde_json::json!({ "index": pos, "word": word, "suggestions": results })
                    })
                    .collect::<Vec<_>>();

                serde_json::to_string(&results).unwrap()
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

        Ok(value.into())
    }

    fn name(&self) -> &'static str {
        "spell::suggest"
    }
}
