//! `divvun.blanktag` with a whitespace analyser the test writes.

#![cfg(all(feature = "fs", feature = "mod-divvun"))]

use std::sync::Arc;

use divvun_runtime_test_fixtures as common;

use divvun_runtime::modules::{PipelineValue, divvun::Blanktag};
use miette::Diagnostic;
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
    let args = model("ws.hfstol");
    let (_dir, bundle) =
        common::load_with_assets("string", "divvun.blanktag", args.clone(), |assets| {
            common::hfstol(&assets.join("ws.hfstol"), &att)
        })
        .await;
    let bundle = bundle.unwrap();
    let values = common::run(&bundle, PipelineValue::String(stream.into()))
        .await
        .unwrap();
    let through_bundle = match &values[..] {
        [PipelineValue::String(s)] => s.clone(),
        other => panic!("one string, not {other:?}"),
    };
    let built = Blanktag::new(
        Arc::clone(bundle.context()),
        serde_json::from_value(args).unwrap(),
    )
    .await
    .unwrap();
    let direct = built
        .forward(PipelineValue::String(stream.into()), Arc::new(json!(null)))
        .await
        .unwrap();
    let through_new = match &direct.0[..] {
        [PipelineValue::String(s)] => s.clone(),
        other => panic!("one string, not {other:?}"),
    };
    assert_eq!(through_bundle, through_new);
    through_bundle
}

fn model(path: &str) -> serde_json::Value {
    json!({ "model_path": { "type": "path", "value": path } })
}

/// What blanktag gave for a cohort whose blanks the analyser gives two
/// weighted results, then for a stream whose two cohorts' blanks it gives one
/// each, and for a cohort whose blank holds each kind of escape.
fn tagged_as_analysed(outputs: Vec<String>) -> Result<(), String> {
    let want = [
        "\"<a>\"\n\t\"a\" N <A> <B>\n\t\t\"b\" V <A> <B>\n;\t\"c\" X\n",
        "<STREAMCMD:FLUSH>\n\"<b>\"\n\t\"b\" N <first>\n: x\n;text\n\"<c>\"\n\t\"c\" N <second>\n:\\n\n",
        "\"<d>\"\n\t\"d\" N <bare>\n:\\[\\:\\\\\\]\\0\\r\\n\n",
    ];
    if outputs == want {
        Ok(())
    } else {
        Err(format!("tagged {outputs:?}"))
    }
}

/// What blanktag gave, with an analyser that knows nothing, for a stream of
/// each kind of line, then for an escaped line alone.
fn kept_in_place(outputs: Vec<String>) -> Result<(), String> {
    let want = [
        "<STREAMCMD:FLUSH>\n\"<b>\"\n\t\"b\" N\n: x\n;text\n",
        ": only\n",
    ];
    if outputs == want {
        Ok(())
    } else {
        Err(format!("gave {outputs:?}"))
    }
}

/// The message and help of each failure to build, with no `model_path`, a
/// number for it, a file that is not there, and a file that is no
/// transducer.
fn each_failure_located(failures: Vec<[String; 2]>) -> Result<(), String> {
    let located = "at pipeline.json:/commands/c/args/model_path";
    let direct_located = "at pipeline.json:/args/model_path";
    let [
        [_, missing],
        [_, missing_direct],
        [_, number],
        [_, number_direct],
        [m1, h1],
        [m1d, h1d],
        [m2, h2],
        [m2d, h2d],
    ] = &failures[..]
    else {
        return Err(format!("failed with {failures:?}"));
    };
    if [missing, number] != [located, located] {
        return Err(format!("located at {missing:?} and {number:?}"));
    }
    if [missing_direct, number_direct] != [direct_located, direct_located] {
        return Err(format!(
            "direct located at {missing_direct:?} and {number_direct:?}"
        ));
    }
    for (file, failure) in [
        ("nowhere.hfstol", [m1, h1]),
        ("nowhere.hfstol", [m1d, h1d]),
        ("not.hfstol", [m2, h2]),
        ("not.hfstol", [m2d, h2d]),
    ] {
        let [message, help] = failure;
        if !format!("{message} {help}").contains(file) {
            return Err(format!("{file}: {message} {help}"));
        }
    }
    Ok(())
}

// [spec:drt:sem:divvun.blanktag+1/test]
// [spec:drt:def:divvun.blanktag.model/test]
#[tokio::test(flavor = "multi_thread")]
async fn each_kept_reading_gets_the_blanks_results() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let lookup = format!("{BOS}\"<a>\"{EOS}");
        let results = vec![("<B>", 2.0), ("<A>", 1.0)];
        let stream = "\"<a>\"\n\t\"a\" N\n\t\t\"b\" V\n;\t\"c\" X\n";
        let weighted = blanktag(&[(&lookup, results)], stream).await;

        let first = format!("{BOS}\"<b>\" xtext");
        let second = format!(" xtext\"<c>\"\\n{EOS}");
        let lookups = [
            (&first[..], vec![("<first>", 0.0)]),
            (&second[..], vec![("<second>", 0.0)]),
        ];
        let stream = "<STREAMCMD:FLUSH>\n\"<b>\"\n\t\"b\" N\n: x\ntext\n\"<c>\"\n\t\"c\" N\n:\\n\n";
        let around = blanktag(&lookups, stream).await;

        let lookup = format!("{BOS}\"<d>\"[:\\]\\r\\n{EOS}");
        let stream = "\"<d>\"\n\t\"d\" N\n:\\[\\:\\\\\\]\\0\\r\\n\n";
        let escaped = blanktag(&[(&lookup, vec![("<bare>", 0.0)])], stream).await;
        vec![weighted, around, escaped]
    }
    tagged_as_analysed(step().await)
}

// [spec:drt:req:divvun.blanktag.stream/test]
#[tokio::test(flavor = "multi_thread")]
async fn other_lines_stay_where_they_were() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let stream = "<STREAMCMD:FLUSH>\n\"<b>\"\n\t\"b\" N\n\tnot a reading\n: x\ntext\n";
        let kinds = blanktag(&[], stream).await;
        let escaped = blanktag(&[], ": only\n").await;
        vec![kinds, escaped]
    }
    kept_in_place(step().await)
}

// [spec:drt:req:divvun.blanktag.model-errors/test]
#[tokio::test(flavor = "multi_thread")]
async fn building_fails_on_a_missing_or_bad_model() -> Result<(), String> {
    async fn step() -> Vec<[String; 2]> {
        let write =
            |assets: &std::path::Path| std::fs::write(assets.join("not.hfstol"), "no").unwrap();
        let (_dir, host) =
            common::load_with_assets("string", "example.reverse", json!({}), write).await;
        let context = Arc::clone(host.unwrap().context());
        let mut failures = Vec::new();
        for args in [
            json!({}),
            json!({ "model_path": { "type": "int", "value": 1 } }),
            model("nowhere.hfstol"),
            model("not.hfstol"),
        ] {
            let (_dir, bundle) =
                common::load_with_assets("string", "divvun.blanktag", args.clone(), write).await;
            let (message, help) = common::load_error(bundle);
            failures.push([message, help]);
            let direct = Blanktag::new(Arc::clone(&context), serde_json::from_value(args).unwrap())
                .await
                .err()
                .expect("Blanktag::new fails");
            let direct_help = direct.help().map(|h| h.to_string()).unwrap_or_default();
            failures.push([direct.to_string(), direct_help]);
        }
        failures
    }
    each_failure_located(step().await)
}
