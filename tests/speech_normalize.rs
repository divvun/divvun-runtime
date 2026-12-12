//! `speech.normalize` with transducers the test writes.

#![cfg(all(feature = "fs", feature = "mod-speech"))]

use divvun_runtime_test_fixtures as common;

use std::{collections::HashMap, path::Path, sync::Arc};

use divvun_runtime::{
    ast::Arg,
    modules::{PipelineValue, speech::Normalize},
};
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

fn one_string(values: &[PipelineValue]) -> String {
    match values {
        [PipelineValue::String(s)] => s.clone(),
        other => format!("{other:?}"),
    }
}

// [spec:drt:sem:speech.normalize+1/test]
// [spec:drt:req:speech.normalize.expansion/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_tagged_reading_is_expanded_and_regenerated() -> Result<(), String> {
    /// What each stream gives through the pipeline, then from a command
    /// built with `Normalize::new` on the bundle's context.
    async fn step() -> Vec<String> {
        let path = |p: &str| json!({ "type": "path", "value": p });
        let args = json!({
            "normalizers": { "type": "{path}", "value": { "Num": "num.hfstol" } },
            "generator": path("gen.hfstol"),
            "analyzer": path("ana.hfstol")
        });
        let (_dir, bundle) =
            common::load_with_assets("string", "speech.normalize", args.clone(), models).await;
        let bundle = bundle.expect("it loads");
        let streams = [
            "\"<3>\"\n\t\"3\" Num Sg\n: \n",
            "\"<4>\"\n\t\"4\" N\n\t\"4\" Num Sg\n",
            "\"<5>\"\n\t\"5\" Num Sg\n",
            "\"<x>\"\n\t\"x\" N Sg\n",
        ];
        let mut seen = Vec::new();
        for stream in streams {
            let values = common::run(&bundle, PipelineValue::String(stream.into())).await;
            seen.push(one_string(&values.expect("the input runs")));
        }
        let args: HashMap<String, Arg> = serde_json::from_value(args).unwrap();
        let built = Normalize::new(Arc::clone(bundle.context()), args).await;
        let normalize = built.expect("it builds");
        for stream in streams {
            let input = PipelineValue::String(stream.into());
            let given = Arc::clone(&normalize).forward(input, Arc::new(json!(null)));
            seen.push(one_string(&given.await.expect("the input runs").0));
        }
        seen
    }
    expands_and_regenerates(step().await)
}

fn expands_and_regenerates(seen: Vec<String>) -> Result<(), String> {
    let expected = [
        "\"<3>\"\n\t\"three\" Num Sg \"THREE\"phon \"3\"oldlemma\n: \n",
        "\"<4>\"\n\t\"four\" Num Sg \"four\"phon \"4\"oldlemma\n",
        "\"<5>\"\n\t\"five\" Num Sg \"five\"phon \"5\"oldlemma\n",
        "\"<x>\"\n\t\"x\" N Sg\n",
    ];
    let want: Vec<&str> = expected.iter().chain(&expected).copied().collect();
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}
