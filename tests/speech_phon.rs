//! `speech.phon` with transducers the test writes, and what building
//! `speech.phon` and `speech.tts` refuses.

#![cfg(all(feature = "fs", feature = "mod-speech"))]

use divvun_runtime_test_fixtures as common;

use std::path::Path;

use divvun_runtime::modules::PipelineValue;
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

async fn phon(stream: &str) -> String {
    let args = phon_args("model.hfstol", json!({ "Prop": "prop.hfstol" }));
    let (_dir, bundle) = common::load_with_assets("string", "speech.phon", args, models).await;
    let values = common::run(&bundle.unwrap(), PipelineValue::String(stream.into()))
        .await
        .unwrap();
    match &values[..] {
        [PipelineValue::String(s)] => s.clone(),
        other => panic!("one string, not {other:?}"),
    }
}

// [spec:drt:sem:speech.phon/test]
// [spec:drt:def:speech.phon.models/test]
#[tokio::test(flavor = "multi_thread")]
async fn the_first_kept_reading_gets_its_phonetic_form() {
    let cases = [
        (
            "\"<abc>\"\n;\t\"abc\" X\n\t\"abc\" N Sg\n\t\t\"sub\" N\n\t\"abc\" V\n: \n",
            "\"<abc>\"\n\t\"abc\" N Sg \"ABC\"phon\n: \n",
        ),
        (
            "\"<q>\"\n\t\"q\" N \"xyz\"phon \"abc\"phon Sg\n",
            "\"<q>\"\n\t\"q\" N Sg \"XYZ\"phon\n",
        ),
        (
            "\"<q>\"\n\t\"q\" N \"<xyz>\" Sg\n",
            "\"<q>\"\n\t\"q\" N \"<xyz>\" Sg \"XYZ\"phon\n",
        ),
        (
            "\"<abc>\"\n\t\"abc\" Prop\n",
            "\"<abc>\"\n\t\"abc\" Prop \"PROP\"phon\n",
        ),
        (
            "\"<no>\"\n\t\"no\" N\n\t\"no\" V\n<STREAMCMD:FLUSH>\ntext\n\tbad reading\n",
            "\"<no>\"\n\t\"no\" N\n\t\"no\" V\n<STREAMCMD:FLUSH>\ntext\n",
        ),
    ];
    for (stream, expected) in cases {
        assert_eq!(phon(stream).await, expected, "{stream}");
    }

    let args = phon_args("model.hfstol", json!({}));
    let (_dir, bundle) = common::load_with_assets("string", "speech.phon", args, models).await;
    let stream = "\"<abc>\"\n\t\"abc\" Prop\n";
    let values = common::run(&bundle.unwrap(), PipelineValue::String(stream.into())).await;
    let tagged = "\"<abc>\"\n\t\"abc\" Prop \"ABC\"phon\n";
    assert!(matches!(&values.unwrap()[..], [PipelineValue::String(s)] if s == tagged));
}

// [spec:drt:req:speech.phon.models-errors/test]
#[tokio::test(flavor = "multi_thread")]
async fn building_phon_fails_on_bad_models() {
    let number = json!({ "type": "int", "value": 1 });
    let tag_models = json!({ "type": "{path}", "value": {} });
    for (args, name) in [
        (json!({ "tag_models": tag_models }), "model"),
        (
            json!({ "model": number, "tag_models": tag_models }),
            "model",
        ),
        (json!({ "model": path("model.hfstol") }), "tag_models"),
        (
            json!({ "model": path("model.hfstol"), "tag_models": number }),
            "tag_models",
        ),
    ] {
        let (_dir, bundle) = common::load_with_assets("string", "speech.phon", args, models).await;
        let (_, help) = common::load_error(bundle);
        assert_eq!(help, format!("at pipeline.json:/commands/c/args/{name}"));
    }
    for file in ["nowhere.hfstol", "not.hfstol"] {
        for args in [
            phon_args(file, json!({})),
            phon_args("model.hfstol", json!({ "N": file })),
        ] {
            let (_dir, bundle) =
                common::load_with_assets("string", "speech.phon", args, models).await;
            let (message, help) = common::load_error(bundle);
            assert!(
                format!("{message} {help}").contains(file),
                "{message} {help}"
            );
        }
    }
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

// [spec:drt:req:speech.tts.args-errors/test]
#[tokio::test(flavor = "multi_thread")]
async fn building_tts_fails_on_bad_arguments_or_models() {
    for name in ["voice_model", "vocoder_model", "speaker", "language"] {
        for value in [None, Some(json!({ "type": "string", "value": "x" }))] {
            let mut args = tts_args();
            match value {
                Some(value) if !name.ends_with("model") => args[name] = value,
                Some(_) => args[name] = json!({ "type": "int", "value": 1 }),
                None => drop(args.as_object_mut().unwrap().remove(name)),
            }
            let (_dir, bundle) =
                common::load_with_assets("string", "speech.tts", args, garbage_models).await;
            let (message, help) = common::load_error(bundle);
            assert_eq!(message, format!("Missing {name}"));
            assert_eq!(help, format!("at pipeline.json:/commands/c/args/{name}"));
        }
    }

    let (_dir, bundle) = common::load_with_assets("string", "speech.tts", tts_args(), |_| {}).await;
    let (message, help) = common::load_error(bundle);
    assert!(
        format!("{message} {help}").contains("voice.pte"),
        "{message} {help}"
    );
    let (_dir, bundle) =
        common::load_with_assets("string", "speech.tts", tts_args(), garbage_models).await;
    assert!(bundle.is_err(), "garbage loads as a voice");

    let bytes = common::drb(&[
        (
            "pipeline.json",
            &common::pipeline_json("speech.tts", tts_args()),
        ),
        ("voice.pte", b"not a voice"),
        ("vocoder.pte", b"not a vocoder"),
    ])
    .await;
    let in_memory = divvun_runtime::bundle::Bundle::from_bytes(bytes).await;
    let (message, help) = common::load_error(in_memory);
    let expected =
        "speech models load only from a bundle on the file system, not one held in memory";
    assert_eq!(
        (message.as_str(), help.as_str()),
        (expected, "at voice.pte")
    );
}
