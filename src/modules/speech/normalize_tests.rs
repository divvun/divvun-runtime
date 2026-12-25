//! `speech.normalize` with transducers the test writes.

use std::path::Path;

use serde_json::json;

use super::test_support::{AttPath, chars, load_with_assets, one_string, path, run, write_paths};
use super::*;

/// `Num` expands `3` to `three`, `4` to `four` and `5.` to `five`, and `Clock`,
/// which comes before it, expands `4` to `clockfour` only. The
/// generator spells `three+Num+Sg` as `THREE`, which the analyser reads as
/// `three+Num+Sg`; it knows no form of `four` or `five`, which the analyser
/// reads with no tags.
fn models(assets: &Path) {
    let write = |name: &str, paths: &[AttPath]| write_paths(&assets.join(name), paths);
    write(
        "num.hfstol",
        &[
            (chars("3"), vec![("three", 0.0)]),
            (chars("4"), vec![("four", 0.0)]),
            (chars("5."), vec![("five", 0.0)]),
        ],
    );
    write("clock.hfstol", &[(chars("4"), vec![("clockfour", 0.0)])]);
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

// [spec:drt:sem:speech.normalize+1/test]
// [spec:drt:req:speech.normalize.expansion+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_tagged_reading_is_expanded_and_regenerated() -> Result<(), String> {
    /// What each stream gives through the pipeline, then from a command
    /// built with `Normalize::new` on the bundle's context; then, for each
    /// stream, what expanding each reading with a normalizer tag gives.
    async fn step() -> Vec<String> {
        let args = json!({
            "normalizers": { "type": "{path}", "value": {
                "Clock": "clock.hfstol", "Num": "num.hfstol"
            } },
            "generator": path("gen.hfstol"),
            "analyzer": path("ana.hfstol")
        });
        let (_dir, bundle) = load_with_assets("speech.normalize", args.clone(), models).await;
        let bundle = bundle.expect("it loads");
        let streams = [
            "\"<3>\"\n\t\"3\" Num Sg\n: \n",
            "\"<4>\"\n\t\"4\" N\n\t\"4\" Num Sg\n",
            "\"<5>\"\n\t\"5\" Num Sg\n",
            "\"<x>\"\n\t\"x\" N Sg\n",
            "\"<3>\"\n\t\"3\" Num Clock Sg\n",
            "\"<4>\"\n\t\"4\" Num Clock Sg\n",
        ];
        let mut seen = Vec::new();
        for stream in streams {
            let values = run(&bundle, PipelineValue::String(stream.into())).await;
            seen.push(one_string(&values.expect("the input runs")));
        }
        let built = Normalize::new(
            Arc::clone(bundle.context()),
            serde_json::from_value(args).unwrap(),
        )
        .await;
        let normalize = built.expect("it builds");
        for stream in streams {
            let input = PipelineValue::String(stream.into());
            let given = Arc::clone(&normalize).forward(input, Arc::new(json!(null)));
            seen.push(one_string(&given.await.expect("the input runs").0));
        }
        let (_, normalize) = bundle.command::<Normalize>(Some("c")).expect("a normalize");
        for stream in streams {
            let mut expanded = Vec::new();
            for block in cg3::Output::new(stream).iter().filter_map(Result::ok) {
                let cg3::Block::Cohort(cohort) = block else {
                    continue;
                };
                for reading in &cohort.readings {
                    let normalizers = normalize.normalizers_for(reading);
                    if normalizers.is_empty() {
                        continue;
                    }
                    let text = normalize.extract_surface_form(&cohort, reading);
                    let result = normalize.process_expansion(&normalizers, text, reading);
                    expanded.push(result.map_or("not expanded".into(), |r| r.to_cg3_format()));
                }
            }
            seen.push(expanded.join("\n"));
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
        "\"<3>\"\n\t\"three\" Num Sg \"THREE\"phon \"3\"oldlemma\n",
        "\"<4>\"\n\t\"clockfour\" Num Sg \"clockfour\"phon \"4\"oldlemma\n",
    ];
    let readings = [
        "\t\"three\" Num Sg \"THREE\"phon \"3\"oldlemma",
        "\t\"four\" Num Sg \"four\"phon \"4\"oldlemma",
        "\t\"five\" Num Sg \"five\"phon \"5\"oldlemma",
        "",
        "\t\"three\" Num Sg \"THREE\"phon \"3\"oldlemma",
        "\t\"clockfour\" Num Sg \"clockfour\"phon \"4\"oldlemma",
    ];
    let want: Vec<&str> = (expected.iter().chain(&expected).chain(&readings))
        .copied()
        .collect();
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}
