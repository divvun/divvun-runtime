use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Weak},
};

use async_trait::async_trait;
use divvun_fst::{
    speller::{HfstSpeller, Speller, SpellerConfig, suggestion::Suggestion},
    tokenizer::Tokenize as _,
    transducer::{
        TransducerError, TransducerLoader,
        dhfst::{DhfstTransducer, acceptor::DhfstAcceptor},
    },
    vfs::Filesystem,
};
use divvun_runtime_macros::{rt_command, rt_struct};
use serde::{Deserialize, Serialize};
use tokio::{sync::Semaphore, task::JoinHandle};

use crate::ast;

use super::{
    CommandRunner, Context, Error, FstLoader, PipelineValue, PipelineValueRx, PipelineValueTx,
    PipelineValues, Tap,
};

pub(crate) mod config;

// [spec:drt:req:spell.suggest.models+1]
/// A THFST model: memory-mapped where there are files, and read in place
/// from the bundle's bytes where there are not.
#[cfg(feature = "fs")]
type Thfst = divvun_fst::transducer::thfst::MmapThfstTransducer;
// [spec:drt:req:spell.suggest.models+1]
#[cfg(not(feature = "fs"))]
type Thfst = divvun_fst::transducer::thfst::BytesThfstTransducer;

// [spec:drt:req:spell.suggest.formats]
/// One of the speller's two models: a THFST directory, or the single file of
/// a DHFST model, whose reader for that model is `Dhfst`.
enum Model<Dhfst> {
    Thfst(Box<Thfst>),
    Dhfst(Dhfst),
}

impl<Dhfst> Model<Dhfst> {
    // [spec:drt:req:spell.suggest.formats]
    /// The DHFST reader refuses, naming the file and what it holds, every file
    /// that is not a model of its own type.
    fn detect<FS>(files: &FS, path: &Path) -> Result<Model<Dhfst>, TransducerError>
    where
        FS: Filesystem,
        Dhfst: TransducerLoader<FS::File>,
    {
        if files.open_file(path.join("alphabet")).is_ok() {
            let thfst = Thfst::from_path(files, path)?;
            Ok(Model::Thfst(Box::new(thfst)))
        } else {
            Dhfst::from_path(files, path).map(Model::Dhfst)
        }
    }
}

// [spec:drt:req:spell.suggest.formats]
impl FstLoader for Model<DhfstAcceptor> {
    fn from_files<FS: Filesystem>(files: &FS, path: &Path) -> Result<Self, TransducerError> {
        Model::detect(files, path)
    }
}

// [spec:drt:req:spell.suggest.formats]
impl FstLoader for Model<DhfstTransducer> {
    fn from_files<FS: Filesystem>(files: &FS, path: &Path) -> Result<Self, TransducerError> {
        Model::detect(files, path)
    }
}

// [spec:drt:sem:spell.suggest+1]
/// Checks the spelling of each word of the input text, and gives the
/// speller's suggestions for it. Spaces and punctuation are not words: a word
/// is a piece between word boundaries that holds a letter or a digit.
///
/// The output is a JSON array with an object for each word:
/// `index`, its byte offset in the input; `word`, the word; `is_correct`,
/// whether the speller accepts it; and `suggestions`, given for a correct word
/// too, each an object with the suggested `value` and its `weight`, lower
/// being better. The configuration the pipeline runs with, a
/// `SpellSuggestConfig`, may leave out the suggestions, which take far longer
/// than the check, or limit the search for them.
///
/// `lexicon_path` and `mutator_path` name the speller's lexicon and error
/// model, each a THFST or a DHFST transducer in the bundle's assets. `config`
/// holds the settings for the check and the search, the same as
/// `divvun.cgspell`'s; any left out keep their defaults.
#[derive(facet::Facet)]
struct Suggest {
    #[facet(opaque)]
    _context: Arc<Context>,
    #[facet(opaque)]
    speller: Arc<dyn Speller + Send + Sync>,
    /// Settings for the check and the suggestion search. Any left out keep
    /// their defaults.
    #[facet(opaque)]
    config: SpellerConfig,
}

// [spec:drt:req:spell.suggest.suggestions]
// [spec:drt:req:spell.suggest.search-budget]
// [spec:drt:req:spell.suggest.searches]
/// How a pipeline runs `spell.suggest`, given under the command's id when the
/// pipeline is started, e.g. `{"speller": {"suggestions": "incorrect"}}`.
#[rt_struct(module = "spell")]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpellSuggestConfig {
    /// Which words to give suggestions for: `"all"`, the default;
    /// `"incorrect"`, those the speller does not accept; or `"none"`. A word
    /// that gets none has an empty `suggestions`. Finding suggestions takes
    /// far longer than checking a word.
    #[serde(default)]
    pub suggestions: Option<String>,
    /// How many nodes the suggestion search may pop before it settles for what
    /// it has found, in place of the command's own `search_budget`. A smaller
    /// budget takes less memory and time and finds fewer suggestions.
    #[serde(default, alias = "search-budget")]
    pub search_budget: Option<u64>,
    /// How many searches for suggestions may run at once for this pipeline;
    /// unlimited by default. The search of a cancelled input runs to its end,
    /// so inputs cancelled one after another can leave many running.
    #[serde(default, alias = "max-concurrent-searches")]
    pub max_concurrent_searches: Option<usize>,
}

// [spec:drt:req:spell.suggest.suggestions]
#[derive(Clone, Copy)]
enum Suggestions {
    All,
    Incorrect,
    None,
}

/// A word of an input, as the speller finds it.
struct Word {
    /// Its byte offset in the input.
    index: usize,
    text: String,
    is_correct: bool,
    suggestions: Vec<Suggestion>,
}

impl Word {
    // [spec:drt:sem:spell.suggest+1]
    fn into_json(self) -> serde_json::Value {
        let suggestions: Vec<_> = (self.suggestions.into_iter())
            .map(|s| serde_json::json!({ "value": s.value, "weight": s.weight }))
            .collect();
        serde_json::json!({
            "index": self.index,
            "word": self.text,
            "is_correct": self.is_correct,
            "suggestions": suggestions,
        })
    }
}

/// The speller as one pipeline uses it.
struct Checker {
    speller: Arc<dyn Speller + Send + Sync>,
    config: SpellerConfig,
    suggestions: Suggestions,
    /// A permit for each search that may run at once, if they are limited.
    searches: Option<Arc<Semaphore>>,
}

impl Checker {
    // [spec:drt:req:spell.suggest.suggestions]
    // [spec:drt:req:spell.suggest.search-budget]
    // [spec:drt:req:spell.suggest.searches]
    /// `command`'s speller under the configuration `given` to a pipeline.
    fn new(command: &Suggest, given: &serde_json::Value) -> Result<Checker, Error> {
        let refused =
            |why: String| Error::msg(format!("spell::suggest: configuration {given}: {why}"));
        let given = Option::<SpellSuggestConfig>::deserialize(given)
            .map_err(|e| refused(e.to_string()))?
            .unwrap_or_default();
        let suggestions = match given.suggestions.as_deref() {
            None | Some("all") => Suggestions::All,
            Some("incorrect") => Suggestions::Incorrect,
            Some("none") => Suggestions::None,
            Some(_) => {
                let allowed = r#"`suggestions` must be "all", "incorrect" or "none""#;
                return Err(refused(allowed.into()));
            }
        };
        let searches = match given.max_concurrent_searches {
            Some(0) => {
                return Err(refused(
                    "`max_concurrent_searches` must be 1 or more".into(),
                ));
            }
            limit => limit.map(|n| Arc::new(Semaphore::new(n.min(Semaphore::MAX_PERMITS)))),
        };
        let mut config = command.config.clone();
        if given.search_budget.is_some() {
            config.search_budget = given.search_budget;
        }
        Ok(Checker {
            speller: Arc::clone(&command.speller),
            config,
            suggestions,
            searches,
        })
    }

    // [spec:drt:sem:spell.suggest+1]
    // [spec:drt:req:spell.suggest.config]
    // [spec:drt:req:spell.suggest.shared]
    /// Checks the words of `input`, for as long as `caller` lives.
    fn check(&self, input: &str, caller: &Weak<()>) -> Vec<Word> {
        input
            .word_indices()
            .take_while(|_| caller.strong_count() > 0)
            .map(|(index, word)| Word {
                index,
                text: word.to_string(),
                is_correct: Arc::clone(&self.speller).is_correct_with_config(word, &self.config),
                suggestions: Vec::new(),
            })
            .collect()
    }

    // [spec:drt:req:spell.suggest.suggestions]
    fn wants_suggestions(&self, word: &Word) -> bool {
        match self.suggestions {
            Suggestions::All => true,
            Suggestions::Incorrect => !word.is_correct,
            Suggestions::None => false,
        }
    }

    // [spec:drt:sem:spell.suggest+1]
    // [spec:drt:req:spell.suggest.config]
    // [spec:drt:req:spell.suggest.shared]
    /// Searches for the suggestions of the `words` that want them, starting
    /// no search once `caller` is gone.
    fn search(&self, words: &mut [Word], caller: &Weak<()>) {
        for word in words {
            if self.wants_suggestions(word) && caller.strong_count() > 0 {
                word.suggestions =
                    Arc::clone(&self.speller).suggest_with_config(&word.text, &self.config);
            }
        }
    }
}

/// The command as one pipeline runs it: its [`Checker`], or the error every
/// input fails with when the pipeline's configuration does not read.
struct Run(Result<Arc<Checker>, Error>);

impl Run {
    fn new(command: &Suggest, given: &serde_json::Value) -> Arc<Run> {
        Arc::new(Run(Checker::new(command, given).map(Arc::new)))
    }
}

// [spec:drt:sem:spell.suggest+1]
// [spec:drt:req:spell.suggest-output]
// [spec:drt:req:spell.suggest.shared]
// [spec:drt:req:spell.suggest.searches]
#[async_trait]
impl CommandRunner for Run {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, Error> {
        let input = input.try_into_string()?;
        let checker = self.0.as_ref().map_err(Error::clone)?;

        // Dropped with this future, which tells the words still to come that
        // nobody waits for them.
        let caller = Arc::new(());
        let (checking, waiting) = (Arc::clone(checker), Arc::downgrade(&caller));
        let mut words = crate::util::spawn_blocking_for("spell::suggest", move || {
            checking.check(&input, &waiting)
        })
        .await?;

        if words.iter().any(|word| checker.wants_suggestions(word)) {
            let turn = match &checker.searches {
                Some(searches) => {
                    let turn = Arc::clone(searches).acquire_owned().await;
                    Some(turn.map_err(Error::wrap)?)
                }
                None => None,
            };
            let (searching, waiting) = (Arc::clone(checker), Arc::downgrade(&caller));
            words = crate::util::spawn_blocking_for("spell::suggest", move || {
                searching.search(&mut words, &waiting);
                // Kept until the search has ended, though its input may have
                // been cancelled long before.
                drop(turn);
                words
            })
            .await?;
        }
        drop(caller);

        let words = words.into_iter().map(Word::into_json).collect();
        Ok(PipelineValue::Json(words).into())
    }

    fn name(&self) -> &'static str {
        "spell::suggest"
    }
}

// [spec:drt:req:spell.suggest.models+1]
// [spec:drt:req:spell.suggest.formats]
// [spec:drt:req:spell.suggest.config]
// [spec:drt:req:spell.suggest-output]
#[rt_command(
    module = "spell",
    name = "suggest",
    output = "Json",
    config = "SpellSuggestConfig",
    args = [lexicon_path = "Path", mutator_path = "Path", config? = "SpellerConfig"]
)]
impl Suggest {
    pub async fn new(
        context: Arc<Context>,
        mut kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, Error> {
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
        let config = config::speller_config(kwargs.remove("config").and_then(|x| x.value))?;

        let lexicon = context.load_fst::<Model<DhfstAcceptor>>(&lexicon_path)?;
        let mutator = context.load_fst::<Model<DhfstTransducer>>(&mutator_path)?;
        let speller: Arc<dyn Speller + Send + Sync> = match (mutator, lexicon) {
            (Model::Thfst(mutator), Model::Thfst(lexicon)) => HfstSpeller::new(*mutator, *lexicon),
            (Model::Thfst(mutator), Model::Dhfst(lexicon)) => HfstSpeller::new(*mutator, lexicon),
            (Model::Dhfst(mutator), Model::Thfst(lexicon)) => HfstSpeller::new(mutator, *lexicon),
            (Model::Dhfst(mutator), Model::Dhfst(lexicon)) => HfstSpeller::new(mutator, lexicon),
        };

        Ok(Arc::new(Self {
            _context: context,
            speller,
            config,
        }) as _)
    }
}

// [spec:drt:req:spell.suggest.searches]
#[async_trait]
impl CommandRunner for Suggest {
    async fn forward(
        self: Arc<Self>,
        input: PipelineValue,
        config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, Error> {
        Run::new(&self, &config).forward(input, config).await
    }

    /// The default stage, over a [`Run`] of this pipeline's own.
    fn forward_stream(
        self: Arc<Self>,
        input: PipelineValueRx,
        output: PipelineValueTx,
        tap: Option<Tap>,
        config: Arc<serde_json::Value>,
    ) -> JoinHandle<Result<(), Error>> {
        Run::new(&self, &config).forward_stream(input, output, tap, config)
    }

    fn name(&self) -> &'static str {
        "spell::suggest"
    }
}

#[cfg(test)]
#[cfg(feature = "fs")]
pub(crate) mod shared_tests;

#[cfg(test)]
#[cfg(feature = "fs")]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::bundle::Bundle;
    use crate::modules::DataRef;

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

    /// Writes the DHFST models that hold what `assets`' THFST ones do.
    fn write_dhfst(assets: &Path) {
        use divvun_fst::transducer::dhfst::{acceptor_writer, writer};

        let names = ALPHABET.map(String::from);
        let load = |name| Thfst::from_path(&divvun_fst::vfs::Fs, assets.join(name)).unwrap();
        let options = acceptor_writer::AcceptorOptions::default();
        let lexicon =
            acceptor_writer::write_acceptor(&load("lexicon.thfst"), &names, &options).unwrap();
        std::fs::write(assets.join("lexicon.dhfst"), lexicon.bytes).unwrap();
        let mutator =
            writer::SourceModel::from_transducer(&load("mutator.thfst"), names.to_vec()).unwrap();
        let mutator = writer::write(&mutator, &writer::WriteOptions::default()).unwrap();
        std::fs::write(assets.join("mutator.dhfst"), mutator.bytes).unwrap();
    }

    /// A bundle directory whose assets are a lexicon of the one word `cat`
    /// and an error model that keeps every letter and may make a `k` a `c`,
    /// each in both formats.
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
        write_dhfst(&assets);
        let context = context(DataRef::Path(dir.path().to_path_buf()));
        (dir, context)
    }

    fn context(data: DataRef) -> Arc<Context> {
        Arc::new(Context {
            data,
            dev: false,
            base_path: None,
        })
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

    /// What `kat` gives through the command built with `args`.
    async fn kat(context: Arc<Context>, args: HashMap<String, ast::Arg>) -> String {
        let suggest = Suggest::new(context, args)
            .await
            .expect("the speller loads");
        let input = "kat".to_string().into();
        let values = suggest.forward(input, Arc::default()).await;
        match values.expect("the input runs").0.remove(0) {
            PipelineValue::Json(json) => json[0]["suggestions"].to_string(),
            other => format!("{other:?}"),
        }
    }

    /// Writes at `path` a box archive of the `members` of the directory
    /// `assets`.
    async fn write_drb(path: &Path, assets: &Path, members: &[String]) {
        use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};

        let writer = BoxFileWriter::create_with_alignment(path, 16).await;
        let mut writer = writer.unwrap();
        for member in members {
            let at = BoxPath::new(member).unwrap();
            if let Some(parent) = at.parent() {
                let parent = parent.into_owned();
                writer.mkdir_all(parent, Default::default()).unwrap();
            }
            let mut bytes = std::io::Cursor::new(std::fs::read(assets.join(member)).unwrap());
            let stored = CompressionConfig::new(Compression::Stored);
            let inserted = writer.insert(&stored, at, &mut bytes, Default::default());
            inserted.await.unwrap();
        }
        writer.finish().await.unwrap();
    }

    fn all_suggest_cat(seen: Vec<String>) -> Result<(), String> {
        let cat = r#"[{"value":"cat","weight":15.0}]"#;
        if seen.len() == 12 && seen.iter().all(|suggestions| suggestions == cat) {
            Ok(())
        } else {
            Err(format!("{seen:?}"))
        }
    }

    // [spec:drt:req:spell.suggest.formats/test]
    // [spec:drt:req:spell.suggest.models+1/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn every_pairing_of_the_formats_suggests_the_same() -> Result<(), String> {
        /// What `kat` gives for each pairing, the models' names saying nothing
        /// of their formats, read from a directory, from an archive file and
        /// from an archive in memory.
        async fn step() -> Vec<String> {
            let (dir, directory) = speller_bundle();
            let assets = dir.path().join("assets");
            let mut members = Vec::new();
            for model in ["lexicon", "mutator"] {
                for (format, name) in [("thfst", "one"), ("dhfst", "other")] {
                    let named = |suffix: &str| assets.join(format!("{model}.{suffix}"));
                    std::fs::rename(named(format), named(name)).unwrap();
                }
                for file in ["one/alphabet", "one/index", "one/transition", "other"] {
                    members.push(format!("{model}.{file}"));
                }
            }
            let drb = dir.path().join("bundle.drb");
            write_drb(&drb, &assets, &members).await;
            let archive = crate::modules::archive::Archive::open(&drb).unwrap();
            let bytes = std::fs::read(&drb).unwrap();
            let memory = crate::modules::MemoryBundle::new(bytes).unwrap();
            let mut seen = Vec::new();
            for context in [
                directory,
                context(DataRef::BoxFile(Box::new(archive))),
                context(DataRef::Memory(Arc::new(memory))),
            ] {
                for lexicon in ["lexicon.one", "lexicon.other"] {
                    for mutator in ["mutator.one", "mutator.other"] {
                        seen.push(kat(Arc::clone(&context), args(lexicon, mutator)).await);
                    }
                }
            }
            seen
        }
        all_suggest_cat(step().await)
    }

    /// The message and help of the error building the command with `args`
    /// fails with.
    async fn refusal(context: &Arc<Context>, args: HashMap<String, ast::Arg>) -> String {
        match Suggest::new(Arc::clone(context), args).await {
            Ok(_) => "it was built".into(),
            Err(error) => {
                let help = miette::Diagnostic::help(&error).map(|help| help.to_string());
                format!("{error} {}", help.unwrap_or_default())
            }
        }
    }

    fn each_names_the_file_and_what_it_holds(refusals: Vec<(&str, String)>) -> Result<(), String> {
        let holds = [
            "HFST optimized lookup",
            r#"header starts "text""#,
            "is an error model (type 1)",
            "HFST optimized lookup",
            r#"header starts "text""#,
            "is an acceptor (type 2)",
        ];
        if refusals.len() != holds.len() {
            return Err(format!("{refusals:#?}"));
        }
        for ((file, refusal), held) in refusals.iter().zip(holds) {
            if !refusal.contains(held) || !refusal.ends_with(&format!("assets/{file}")) {
                return Err(format!(
                    "{refusal:?} names no {file}, or not that it {held}"
                ));
            }
        }
        Ok(())
    }

    // [spec:drt:req:spell.suggest.formats/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_of_another_kind_is_refused() -> Result<(), String> {
        /// The file that is not the model it is given as, and the refusal.
        async fn step() -> Vec<(&'static str, String)> {
            let (dir, context) = speller_bundle();
            let assets = dir.path().join("assets");
            std::fs::write(assets.join("hfst"), b"HFST\0 and so on").unwrap();
            std::fs::write(assets.join("text"), "text").unwrap();
            let (lexicon, mutator) = ("lexicon.dhfst", "mutator.dhfst");
            let mut refusals = Vec::new();
            for wrong in ["hfst", "text", mutator] {
                refusals.push((wrong, refusal(&context, args(wrong, mutator)).await));
            }
            for wrong in ["hfst", "text", lexicon] {
                refusals.push((wrong, refusal(&context, args(lexicon, wrong)).await));
            }
            refusals
        }
        each_names_the_file_and_what_it_holds(step().await)
    }

    fn located_at_the_config(refusal: String) -> Result<(), String> {
        if refusal.ends_with("at pipeline.json:/args/config") {
            Ok(())
        } else {
            Err(refusal)
        }
    }

    // [spec:drt:req:spell.suggest.config/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_bad_config_fails_before_the_models_load() -> Result<(), String> {
        async fn step() -> String {
            let (_dir, context) = speller_bundle();
            let mut args = args("absent", "absent");
            let config =
                serde_json::json!({ "type": "SpellerConfig", "value": { "n_best": "many" } });
            args.insert("config".into(), serde_json::from_value(config).unwrap());
            refusal(&context, args).await
        }
        located_at_the_config(step().await)
    }

    fn only_the_first_finds_cat([without, with]: [String; 2]) -> Result<(), String> {
        if without.contains("cat") && with == "[]" {
            Ok(())
        } else {
            Err(format!("{without} without a config, {with} with one"))
        }
    }

    // [spec:drt:req:spell.suggest.config/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn the_command_searches_under_its_config() -> Result<(), String> {
        /// The suggestions with no config, and with one that allows only
        /// lighter ones.
        async fn step() -> [String; 2] {
            let (_dir, context) = speller_bundle();
            let models = args("lexicon.dhfst", "mutator.dhfst");
            let without = kat(Arc::clone(&context), models.clone()).await;
            let config =
                serde_json::json!({ "type": "SpellerConfig", "value": { "max_weight": 1 } });
            let mut configured = models;
            configured.insert("config".into(), serde_json::from_value(config).unwrap());
            [without, kat(context, configured).await]
        }
        only_the_first_finds_cat(step().await)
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

    // [spec:drt:req:spell.suggest.models+1/test]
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
