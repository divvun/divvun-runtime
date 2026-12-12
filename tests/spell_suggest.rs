//! `spell.suggest` with a speller the test writes.

#![cfg(feature = "fs")]

use divvun_runtime_test_fixtures as common;

use std::path::Path;

use divvun_fst::transducer::{
    TransducerLoader, convert::ConvertFile, hfst::HfstTransducer, thfst::MmapThfstTransducer,
};
use divvun_runtime::modules::PipelineValue;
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
async fn every_piece_gets_its_suggestions() {
    let (_dir, bundle) =
        common::load_with_assets("string", "spell.suggest", models(), speller).await;
    let bundle = bundle.unwrap();
    let out = common::run(&bundle, PipelineValue::String("viesu viessu, x".into())).await;
    let suggestion = |weight: f64| json!([{ "value": "viessu", "weight": weight }]);
    let expected = json!([
        { "index": 0, "word": "viesu", "suggestions": suggestion(1.0) },
        { "index": 5, "word": " ", "suggestions": [] },
        { "index": 6, "word": "viessu", "suggestions": suggestion(0.0) },
        { "index": 12, "word": ",", "suggestions": [] },
        { "index": 13, "word": " ", "suggestions": [] },
        { "index": 14, "word": "x", "suggestions": [] }
    ]);
    assert!(matches!(&out.unwrap()[..], [PipelineValue::Json(json)] if *json == expected));

    let (_dir, bundle) =
        common::load_with_assets("bytes", "spell.suggest", models(), speller).await;
    let error = common::run(&bundle.unwrap(), PipelineValue::Bytes(b"viesu".to_vec())).await;
    assert_eq!(
        error.unwrap_err().to_string(),
        "Could not convert input to string"
    );
}

// [spec:drt:req:spell.suggest.models/test]
#[tokio::test(flavor = "multi_thread")]
async fn building_needs_both_models() {
    for name in ["lexicon_path", "mutator_path"] {
        let mut args = models();
        args.as_object_mut().unwrap().remove(name);
        let (_dir, bundle) =
            common::load_with_assets("string", "spell.suggest", args, speller).await;
        let (_, help) = common::load_error(bundle);
        assert_eq!(help, format!("at pipeline.json:/commands/c/args/{name}"));
    }
}
