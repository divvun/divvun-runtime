//! `speech.normalize` with transducers the test writes.

#![cfg(all(feature = "fs", feature = "mod-speech"))]

use divvun_runtime_test_fixtures as common;

use std::path::Path;

use divvun_runtime::modules::PipelineValue;
use serde_json::json;

fn chars(text: &str) -> Vec<String> {
    text.chars().map(String::from).collect()
}

/// `Num` expands `3` to `three`, `4` to `four` and `5.` to `five`. The
/// generator spells `three+Num+Sg` as `THREE`, which the analyser reads as
/// `three+Num+Sg`; it knows no form of `four` or `five`, which the analyser
/// reads with no tags.
fn models(assets: &Path) {
    let write = |name: &str, paths: &[common::AttPath]| {
        common::hfstol(&assets.join(name), &common::att(paths));
    };
    write(
        "num.hfstol",
        &[
            (chars("3"), vec![("three", 0.0)]),
            (chars("4"), vec![("four", 0.0)]),
            (chars("5."), vec![("five", 0.0)]),
        ],
    );
    write(
        "gen.hfstol",
        &[(chars("three+Num+Sg"), vec![("THREE", 0.0)])],
    );
    write(
        "ana.hfstol",
        &[
            (chars("THREE"), vec![("three + N u m + S g", 0.0)]),
            (chars("four"), vec![("four", 0.0)]),
            (chars("five"), vec![("five", 0.0)]),
        ],
    );
}

async fn normalize(stream: &str) -> String {
    let path = |p: &str| json!({ "type": "path", "value": p });
    let args = json!({
        "normalizers": { "type": "{path}", "value": { "Num": "num.hfstol" } },
        "generator": path("gen.hfstol"),
        "analyzer": path("ana.hfstol")
    });
    let (_dir, bundle) = common::load_with_assets("string", "speech.normalize", args, models).await;
    let values = common::run(&bundle.unwrap(), PipelineValue::String(stream.into()))
        .await
        .unwrap();
    match &values[..] {
        [PipelineValue::String(s)] => s.clone(),
        other => panic!("one string, not {other:?}"),
    }
}

// [spec:drt:sem:speech.normalize+1/test]
// [spec:drt:req:speech.normalize.expansion/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_tagged_reading_is_expanded_and_regenerated() {
    let cases = [
        (
            "\"<3>\"\n\t\"3\" Num Sg\n: \n",
            "\"<3>\"\n\t\"three\" Num Sg \"THREE\"phon \"3\"oldlemma\n: \n",
        ),
        (
            "\"<4>\"\n\t\"4\" N\n\t\"4\" Num Sg\n",
            "\"<4>\"\n\t\"four\" Num Sg \"four\"phon \"4\"oldlemma\n",
        ),
        (
            "\"<5>\"\n\t\"5\" Num Sg\n",
            "\"<5>\"\n\t\"five\" Num Sg \"five\"phon \"5\"oldlemma\n",
        ),
        ("\"<x>\"\n\t\"x\" N Sg\n", "\"<x>\"\n\t\"x\" N Sg\n"),
    ];
    for (stream, expected) in cases {
        assert_eq!(normalize(stream).await, expected, "{stream}");
    }
}
