//! `speech.phon` with transducers the test writes, and what building
//! `speech.phon` and `speech.tts` refuses.

#![cfg(all(feature = "fs", feature = "mod-speech"))]

use divvun_runtime_test_fixtures as common;

use std::{collections::HashMap, path::Path, sync::Arc};

use divvun_runtime::{
    ast::{Arg, PipelineBundle},
    bundle::Bundle,
    modules::{
        Context, PipelineValue,
        speech::{Phon, Tts},
    },
};
use serde_json::json;

fn chars(text: &str) -> Vec<String> {
    text.chars().map(String::from).collect()
}

/// `model.hfstol` gives `abc` two results and `xyz` one; `prop.hfstol`, for
/// readings tagged `Prop`, gives `abc` its own.
fn models(assets: &Path) {
    let model = common::att(&[
        (chars("abc"), vec![("@P.x.y@ ABC", 1.0), ("ACB", 2.0)]),
        (chars("xyz"), vec![("XYZ", 0.0)]),
    ]);
    common::hfstol(&assets.join("model.hfstol"), &model);
    let prop = common::att(&[(chars("abc"), vec![("PROP", 0.0)])]);
    common::hfstol(&assets.join("prop.hfstol"), &prop);
    std::fs::write(assets.join("not.hfstol"), "no").unwrap();
}

fn path(value: &str) -> serde_json::Value {
    json!({ "type": "path", "value": value })
}

fn phon_args(model: &str, tag_models: serde_json::Value) -> serde_json::Value {
    json!({ "model": path(model), "tag_models": { "type": "{path}", "value": tag_models } })
}

fn arg_map(args: serde_json::Value) -> HashMap<String, Arg> {
    serde_json::from_value(args).unwrap()
}

fn described(error: impl miette::Diagnostic) -> String {
    let help = error.help().map(|h| h.to_string()).unwrap_or_default();
    format!("{error} {help}")
}

fn one_string(values: &[PipelineValue]) -> String {
    match values {
        [PipelineValue::String(s)] => s.clone(),
        other => format!("{other:?}"),
    }
}

/// The CG-3 streams the phonetic forms are looked up for.
const STREAMS: [&str; 5] = [
    "\"<abc>\"\n;\t\"abc\" X\n\t\"abc\" N Sg\n\t\t\"sub\" N\n\t\"abc\" V\n: \n",
    "\"<q>\"\n\t\"q\" N \"xyz\"phon \"abc\"phon Sg\n",
    "\"<q>\"\n\t\"q\" N \"<xyz>\" Sg\n",
    "\"<abc>\"\n\t\"abc\" Prop\n",
    "\"<no>\"\n\t\"no\" N\n\t\"no\" V\n<STREAMCMD:FLUSH>\ntext\n\tbad reading\n",
];

// [spec:drt:sem:speech.phon/test]
// [spec:drt:def:speech.phon.models/test]
#[tokio::test(flavor = "multi_thread")]
async fn the_first_kept_reading_gets_its_phonetic_form() -> Result<(), String> {
    /// What each stream gives through the pipeline, then from the built
    /// command's `process_cg3`; then what a `Prop` reading gives with no
    /// tag models, through a pipeline and from a command built with
    /// `Phon::new`.
    async fn step() -> Vec<String> {
        let args = phon_args("model.hfstol", json!({ "Prop": "prop.hfstol" }));
        let (_dir, bundle) = common::load_with_assets("string", "speech.phon", args, models).await;
        let bundle = bundle.expect("it loads");
        let mut seen = Vec::new();
        for stream in STREAMS {
            let values = common::run(&bundle, PipelineValue::String(stream.into())).await;
            seen.push(one_string(&values.expect("the input runs")));
        }
        let (_, phon) = bundle.command::<Phon>(Some("c")).expect("a speech.phon");
        seen.extend(STREAMS.map(|stream| phon.process_cg3(stream)));

        let untagged = phon_args("model.hfstol", json!({}));
        let (_dir, plain) =
            common::load_with_assets("string", "speech.phon", untagged.clone(), models).await;
        let prop = PipelineValue::String(STREAMS[3].into());
        let values = common::run(&plain.expect("it loads"), prop.clone()).await;
        seen.push(one_string(&values.expect("the input runs")));
        let built = Phon::new(Arc::clone(bundle.context()), arg_map(untagged)).await;
        let given = built
            .expect("it builds")
            .forward(prop, Arc::new(json!(null)));
        seen.push(one_string(&given.await.expect("the input runs").0));
        seen
    }
    gives_each_phonetic_form(step().await)
}

// [spec:drt:req:speech.phon.models-errors/test]
#[tokio::test(flavor = "multi_thread")]
async fn building_phon_fails_on_bad_models() -> Result<(), String> {
    /// For each set of arguments missing a model or giving one that is not
    /// a path, the help of loading the command and then the message and
    /// help of building it with `Phon::new`; then, for each model that is
    /// missing or no transducer, the message and help loading fails with.
    async fn step() -> Vec<String> {
        let good = phon_args("model.hfstol", json!({}));
        let (_dir, bundle) = common::load_with_assets("string", "speech.phon", good, models).await;
        let context = Arc::clone(bundle.expect("it loads").context());
        let number = json!({ "type": "int", "value": 1 });
        let tag_models = json!({ "type": "{path}", "value": {} });
        let mut seen = Vec::new();
        for args in [
            json!({ "tag_models": tag_models }),
            json!({ "model": number, "tag_models": tag_models }),
            json!({ "model": path("model.hfstol") }),
            json!({ "model": path("model.hfstol"), "tag_models": number }),
        ] {
            let (_dir, bundle) =
                common::load_with_assets("string", "speech.phon", args.clone(), models).await;
            seen.push(common::load_error(bundle).1);
            let built = Phon::new(Arc::clone(&context), arg_map(args)).await;
            seen.push(built.err().map(described).unwrap_or_default());
        }
        for file in ["nowhere.hfstol", "not.hfstol"] {
            for args in [
                phon_args(file, json!({})),
                phon_args("model.hfstol", json!({ "N": file })),
            ] {
                let (_dir, bundle) =
                    common::load_with_assets("string", "speech.phon", args, models).await;
                let (message, help) = common::load_error(bundle);
                seen.push(format!("{message} {help}"));
            }
        }
        seen
    }
    refuses_each_bad_model(step().await)
}

fn tts_args() -> serde_json::Value {
    let int = |n: i64| json!({ "type": "int", "value": n });
    json!({
        "voice_model": path("voice.pte"),
        "vocoder_model": path("vocoder.pte"),
        "speaker": int(0),
        "language": int(0)
    })
}

fn garbage_models(assets: &Path) {
    std::fs::write(assets.join("voice.pte"), "not a voice").unwrap();
    std::fs::write(assets.join("vocoder.pte"), "not a vocoder").unwrap();
}

/// The context of a bundle whose pipeline runs no command, with the
/// assets `assets` writes.
async fn context_with(assets: impl FnOnce(&Path)) -> (tempfile::TempDir, Arc<Context>) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    assets(&dir.path().join("assets"));
    let definition = PipelineBundle::from_json(json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "#/entry" },
        "commands": {}
    }))
    .unwrap();
    let bundle = Bundle::from_definition(definition, dir.path(), None).await;
    let context = Arc::clone(bundle.expect("it loads").context());
    (dir, context)
}

// [spec:drt:req:speech.tts.args-errors/test]
#[tokio::test(flavor = "multi_thread")]
async fn building_tts_fails_on_bad_arguments_or_models() -> Result<(), String> {
    /// For each argument left out and then given as the wrong type, the
    /// message and help of loading the command and then of building it with
    /// `Tts::new`; then the message and help of loading it with no models,
    /// whether it loads with garbage for models, and the message and help of
    /// loading it from a bundle in memory.
    async fn step() -> Vec<String> {
        let (_dir, context) = context_with(garbage_models).await;
        let mut seen = Vec::new();
        for name in ["voice_model", "vocoder_model", "speaker", "language"] {
            for value in [None, Some(json!({ "type": "string", "value": "x" }))] {
                let mut args = tts_args();
                match value {
                    Some(value) if !name.ends_with("model") => args[name] = value,
                    Some(_) => args[name] = json!({ "type": "int", "value": 1 }),
                    None => drop(args.as_object_mut().unwrap().remove(name)),
                }
                let (_dir, bundle) =
                    common::load_with_assets("string", "speech.tts", args.clone(), garbage_models)
                        .await;
                let (message, help) = common::load_error(bundle);
                seen.push(format!("{message} {help}"));
                let built = Tts::new(Arc::clone(&context), arg_map(args)).await;
                seen.push(built.err().map(described).unwrap_or_default());
            }
        }

        let (_dir, bundle) =
            common::load_with_assets("string", "speech.tts", tts_args(), |_| {}).await;
        let (message, help) = common::load_error(bundle);
        seen.push(format!("{message} {help}"));
        let (_dir, bundle) =
            common::load_with_assets("string", "speech.tts", tts_args(), garbage_models).await;
        seen.push(format!("garbage loads: {}", bundle.is_ok()));

        let bytes = common::drb(&[
            (
                "pipeline.json",
                &common::pipeline_json("speech.tts", tts_args()),
            ),
            ("voice.pte", b"not a voice"),
            ("vocoder.pte", b"not a vocoder"),
        ])
        .await;
        let in_memory = Bundle::from_bytes(bytes).await;
        let (message, help) = common::load_error(in_memory);
        seen.push(format!("{message} {help}"));
        seen
    }
    refuses_each_bad_argument(step().await)
}

fn gives_each_phonetic_form(seen: Vec<String>) -> Result<(), String> {
    let expected = [
        "\"<abc>\"\n\t\"abc\" N Sg \"ABC\"phon\n: \n",
        "\"<q>\"\n\t\"q\" N Sg \"XYZ\"phon\n",
        "\"<q>\"\n\t\"q\" N \"<xyz>\" Sg \"XYZ\"phon\n",
        "\"<abc>\"\n\t\"abc\" Prop \"PROP\"phon\n",
        "\"<no>\"\n\t\"no\" N\n\t\"no\" V\n<STREAMCMD:FLUSH>\ntext\n",
    ];
    let tagged = "\"<abc>\"\n\t\"abc\" Prop \"ABC\"phon\n";
    let want: Vec<&str> = (expected.iter().chain(&expected).copied())
        .chain([tagged, tagged])
        .collect();
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}

fn refuses_each_bad_model(seen: Vec<String>) -> Result<(), String> {
    let (located, files) = seen.split_at(seen.len().min(8));
    let names = ["model", "model", "tag_models", "tag_models"];
    for (pair, name) in located.chunks(2).zip(names) {
        let [loaded, built] = pair else {
            return Err(format!("{pair:?}"));
        };
        if *loaded != format!("at pipeline.json:/commands/c/args/{name}") {
            return Err(format!("loading without a good {name} fails {loaded}"));
        }
        if !built.ends_with(&format!(" at pipeline.json:/args/{name}")) {
            return Err(format!("building without a good {name} fails {built}"));
        }
    }
    let named = [
        "nowhere.hfstol",
        "nowhere.hfstol",
        "not.hfstol",
        "not.hfstol",
    ];
    if located.len() != 8 || files.len() != named.len() {
        return Err(format!("{seen:#?}"));
    }
    for (refusal, file) in files.iter().zip(named) {
        if !refusal.contains(file) {
            return Err(format!("{refusal} does not name {file}"));
        }
    }
    Ok(())
}

fn refuses_each_bad_argument(seen: Vec<String>) -> Result<(), String> {
    let names = ["voice_model", "vocoder_model", "speaker", "language"];
    let (located, rest) = seen.split_at(seen.len().min(16));
    if located.len() != 16 {
        return Err(format!("{seen:#?}"));
    }
    for (refusals, name) in located.chunks(4).zip(names) {
        let loaded = format!("Missing {name} at pipeline.json:/commands/c/args/{name}");
        let built = format!("Missing {name} at pipeline.json:/args/{name}");
        if refusals != [loaded.clone(), built.clone(), loaded, built] {
            return Err(format!("{refusals:?} for {name}"));
        }
    }
    let [no_models, garbage, in_memory] = rest else {
        return Err(format!("{seen:#?}"));
    };
    if !no_models.contains("voice.pte") {
        return Err(format!("loading with no models fails {no_models}"));
    }
    if garbage != "garbage loads: false" {
        return Err("garbage loads as a voice".into());
    }
    let expected =
        "speech models load only from a bundle on the file system, not one held in memory";
    if *in_memory != format!("{expected} at voice.pte") {
        return Err(format!("a bundle in memory fails {in_memory}"));
    }
    Ok(())
}
