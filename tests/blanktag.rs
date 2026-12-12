//! `divvun.blanktag` with a whitespace analyser the test writes.

#![cfg(all(feature = "fs", feature = "mod-divvun"))]

use divvun_runtime_test_fixtures as common;

use divvun_runtime::modules::PipelineValue;
use serde_json::json;

const BOS: &str = "__DIVVUN_BOS__";
const EOS: &str = "__DIVVUN_EOS__";

/// The analyser's symbols for `text`: a character each, the markers whole.
fn symbols(text: &str) -> Vec<String> {
    let mut symbols = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let marker = [BOS, EOS].into_iter().find(|m| rest.starts_with(m));
        let taken = marker.map_or(c.len_utf8(), str::len);
        symbols.push(match &rest[..taken] {
            " " => "@_SPACE_@".to_string(),
            symbol => symbol.to_string(),
        });
        rest = &rest[taken..];
    }
    symbols
}

/// Runs `stream` through `divvun.blanktag` with an analyser that knows only
/// `lookups`, each with its results and their weights.
async fn blanktag(lookups: &[(&str, Vec<(&'static str, f32)>)], stream: &str) -> String {
    let paths: Vec<_> = lookups
        .iter()
        .map(|(text, results)| (symbols(text), results.clone()))
        .collect();
    let att = common::att(&paths);
    let (_dir, bundle) =
        common::load_with_assets("string", "divvun.blanktag", model("ws.hfstol"), |assets| {
            common::hfstol(&assets.join("ws.hfstol"), &att)
        })
        .await;
    let values = common::run(&bundle.unwrap(), PipelineValue::String(stream.into()))
        .await
        .unwrap();
    match &values[..] {
        [PipelineValue::String(s)] => s.clone(),
        other => panic!("one string, not {other:?}"),
    }
}

fn model(path: &str) -> serde_json::Value {
    json!({ "model_path": { "type": "path", "value": path } })
}

// [spec:drt:sem:divvun.blanktag/test]
// [spec:drt:def:divvun.blanktag.model/test]
#[tokio::test(flavor = "multi_thread")]
async fn each_kept_reading_gets_the_blanks_results() {
    let lookup = format!("{BOS}\"<a>\"{EOS}");
    let results = vec![("<B>", 2.0), ("<A>", 1.0)];
    let stream = "\"<a>\"\n\t\"a\" N\n\t\t\"b\" V\n;\t\"c\" X\n";
    let tagged = "\"<a>\"\n\t\"a\" N <A> <B>\n\t\t\"b\" V <A> <B>\n;\t\"c\" X\n";
    assert_eq!(blanktag(&[(&lookup, results)], stream).await, tagged);

    let first = format!("{BOS}\"<b>\" xtext");
    let second = format!(" xtext\"<c>\"\\n{EOS}");
    let lookups = [
        (&first[..], vec![("<first>", 0.0)]),
        (&second[..], vec![("<second>", 0.0)]),
    ];
    let stream = "<STREAMCMD:FLUSH>\n\"<b>\"\n\t\"b\" N\n: x\ntext\n\"<c>\"\n\t\"c\" N\n:\\n\n";
    let tagged = "<STREAMCMD:FLUSH>\n\"<b>\"\n\t\"b\" N <first>\n: x\n;text\n\"<c>\"\n\t\"c\" N <second>\n:\\n\n";
    assert_eq!(blanktag(&lookups, stream).await, tagged);
}

// [spec:drt:req:divvun.blanktag.stream/test]
#[tokio::test(flavor = "multi_thread")]
async fn other_lines_stay_where_they_were() {
    let stream = "<STREAMCMD:FLUSH>\n\"<b>\"\n\t\"b\" N\n\tnot a reading\n: x\ntext\n";
    let kept = "<STREAMCMD:FLUSH>\n\"<b>\"\n\t\"b\" N\n: x\n;text\n";
    assert_eq!(blanktag(&[], stream).await, kept);
    assert_eq!(blanktag(&[], ": only\n").await, ": only\n");
}

// [spec:drt:req:divvun.blanktag.model-errors/test]
#[tokio::test(flavor = "multi_thread")]
async fn building_fails_on_a_missing_or_bad_model() {
    let write = |assets: &std::path::Path| std::fs::write(assets.join("not.hfstol"), "no").unwrap();
    for args in [
        json!({}),
        json!({ "model_path": { "type": "int", "value": 1 } }),
    ] {
        let (_dir, bundle) =
            common::load_with_assets("string", "divvun.blanktag", args, write).await;
        let (_, help) = common::load_error(bundle);
        assert_eq!(help, "at pipeline.json:/commands/c/args/model_path");
    }
    for file in ["nowhere.hfstol", "not.hfstol"] {
        let (_dir, bundle) =
            common::load_with_assets("string", "divvun.blanktag", model(file), write).await;
        let (message, help) = common::load_error(bundle);
        assert!(
            format!("{message} {help}").contains(file),
            "{message} {help}"
        );
    }
}
