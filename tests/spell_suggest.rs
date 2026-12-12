//! `spell.suggest` with a speller the test writes.

#![cfg(feature = "fs")]

use divvun_runtime_test_fixtures as common;

use std::{collections::HashMap, path::Path, sync::Arc};

use divvun_fst::transducer::{
    TransducerLoader, convert::ConvertFile, hfst::HfstTransducer, thfst::MmapThfstTransducer,
};
use divvun_runtime::{
    ast::Arg,
    modules::{PipelineValue, spell::Suggest},
};
use futures_util::StreamExt;
use serde_json::json;

const LETTERS: &str = "vieus";

/// Writes `<name>.thfst` into `assets`, from the AT&T text `att`.
fn thfst(assets: &Path, name: &str, att: &str) {
    let hfstol = assets.join(format!("{name}.hfstol"));
    common::hfstol(&hfstol, att);
    let transducer = HfstTransducer::from_path(&divvun_fst::vfs::Fs, &hfstol).unwrap();
    MmapThfstTransducer::convert_file(&transducer, &hfstol).unwrap();
}

/// The lexicon, `viessu` alone, and an error model that keeps each letter
/// and may insert one `s`, at a weight of 1.
fn speller(assets: &Path) {
    let lexicon = "viessu"
        .chars()
        .enumerate()
        .fold(String::new(), |att, (i, c)| {
            att + &format!("{i}\t{}\t{c}\t{c}\t0\n", i + 1)
        })
        + "6\t0\n";
    let mut mutator = String::new();
    for state in [0, 1] {
        for c in LETTERS.chars() {
            mutator += &format!("{state}\t{state}\t{c}\t{c}\t0\n");
        }
        mutator += &format!("{state}\t0\n");
    }
    mutator += "0\t1\t@0@\ts\t1\n";
    thfst(assets, "lexicon", &lexicon);
    thfst(assets, "mutator", &mutator);
}

fn path(value: &str) -> serde_json::Value {
    json!({ "type": "path", "value": value })
}

fn models() -> serde_json::Value {
    json!({ "lexicon_path": path("lexicon.thfst"), "mutator_path": path("mutator.thfst") })
}

// [spec:drt:sem:spell.suggest/test]
#[tokio::test(flavor = "multi_thread")]
async fn every_piece_gets_its_suggestions() -> Result<(), String> {
    /// What a text gives, then what bytes give: each JSON value, any other
    /// as its debug form, and an error as `error: <message>`.
    async fn step() -> Vec<Vec<serde_json::Value>> {
        let mut seen = Vec::new();
        for (value_type, input) in [
            ("string", PipelineValue::String("viesu viessu, x".into())),
            ("bytes", PipelineValue::Bytes(b"viesu".to_vec())),
        ] {
            let (_dir, bundle) =
                common::load_with_assets(value_type, "spell.suggest", models(), speller).await;
            let handle = bundle.unwrap().create(json!({})).await.unwrap();
            let stream = handle.forward(input).await;
            seen.push(
                (stream.map(|value| match value {
                    Ok(PipelineValue::Json(json)) => json,
                    Ok(other) => json!(format!("{other:?}")),
                    Err(e) => json!(format!("error: {e}")),
                }))
                .collect()
                .await,
            );
        }
        seen
    }
    suggests_for_each_piece(step().await)
}

fn suggests_for_each_piece(seen: Vec<Vec<serde_json::Value>>) -> Result<(), String> {
    let suggestion = |weight: f64| json!([{ "value": "viessu", "weight": weight }]);
    let expected = json!([
        { "index": 0, "word": "viesu", "suggestions": suggestion(1.0) },
        { "index": 5, "word": " ", "suggestions": [] },
        { "index": 6, "word": "viessu", "suggestions": suggestion(0.0) },
        { "index": 12, "word": ",", "suggestions": [] },
        { "index": 13, "word": " ", "suggestions": [] },
        { "index": 14, "word": "x", "suggestions": [] }
    ]);
    let want = [
        vec![expected],
        vec![json!("error: Could not convert input to string")],
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}

// [spec:drt:req:spell.suggest.models/test]
#[tokio::test(flavor = "multi_thread")]
async fn building_needs_both_models() -> Result<(), String> {
    /// For each model left out, the help of loading the command, and then
    /// the message and help of building it with `Suggest::new`.
    async fn step() -> Vec<String> {
        let (_dir, bundle) =
            common::load_with_assets("string", "spell.suggest", models(), speller).await;
        let context = Arc::clone(bundle.expect("it loads").context());
        let mut seen = Vec::new();
        for name in ["lexicon_path", "mutator_path"] {
            let mut args = models();
            args.as_object_mut().unwrap().remove(name);
            let (_dir, bundle) =
                common::load_with_assets("string", "spell.suggest", args.clone(), speller).await;
            seen.push(common::load_error(bundle).1);
            let args: HashMap<String, Arg> = serde_json::from_value(args).unwrap();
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
