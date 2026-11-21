//! libdivvun's suggest regression fixtures (its `test/suggest`), run through
//! `divvun.suggest`, whose errors are compared with those libdivvun's
//! `divvun-suggest --json` gives for them. The texts are not compared:
//! libdivvun's keeps the blanks before the first cohort and after the last.
//! Its `errors.xml` is in the fixtures as `errors.json` and
//! `errors-<locale>.ftl`, and its generator as the `generator.strings` it is
//! compiled from, in tests/fixtures/suggest.

use std::path::Path;

use futures_util::StreamExt;
use regex::Regex;
use serde_json::{Value, json};

use crate::bundle::Bundle;
use crate::modules::PipelineValue;
use crate::modules::hfst::att_tests::write_hfstol;

/// The fixtures run: those whose errors agree with libdivvun's.
const AGREEING: &[&str] = &[
    "addcohort-comma",
    "addcohort-intervening",
    "addcohort-right",
    "badjel",
    "blank-order",
    "coerror-suggest",
    "controlchars",
    "defaults-id",
    "defaults-re",
    "dollar2",
    "fiinna",
    "flushing",
    "html-in-msg",
    "left-intervening",
    "left-normspace",
    "same-as-form",
    "semroles",
    "subreadings",
    "suggestwf-spaces",
    "tabs",
    "taopp-case-left",
    "taopp-left",
    "taopp-right",
];

/// The text of the fixture file `name`.
fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/suggest");
    std::fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The lines of `generator.strings`, `analysis:form`, as AT&T text: one
/// symbol per character, the shorter side padded with epsilons at its end,
/// as `hfst-strings2fst` compiles them.
fn generator_att(strings: &str) -> String {
    let mut att = String::new();
    let mut state = 0;
    for line in strings.lines().filter(|line| !line.is_empty()) {
        let (analysis, form) = line.split_once(':').unwrap();
        let analysis: Vec<char> = analysis.chars().collect();
        let form: Vec<char> = form.chars().collect();
        let mut from = 0;
        for i in 0..analysis.len().max(form.len()) {
            let a = analysis.get(i).map_or("@0@".into(), char::to_string);
            let b = form.get(i).map_or("@0@".into(), char::to_string);
            state += 1;
            att.push_str(&format!("{from}\t{state}\t{a}\t{b}\t0\n"));
            from = state;
        }
        att.push_str(&format!("{from}\t0\n"));
    }
    att
}

/// Writes into `dir` a bundle whose one command, `suggest`, is
/// `divvun.suggest` with the fixtures' generator, `errors.json` and
/// messages.
fn write_suggest_bundle(dir: &Path) {
    let assets = dir.join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    write_hfstol(
        &assets.join("generator.hfstol"),
        &generator_att(&fixture("generator.strings")),
    );
    for name in ["errors.json", "errors-en.ftl", "errors-se.ftl"] {
        std::fs::write(assets.join(name), fixture(name)).unwrap();
    }
    let pipeline = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "suggest" },
        "commands": {
            "suggest": {
                "module": "divvun",
                "command": "suggest",
                "args": {
                    "model_path": { "type": "path", "value": "generator.hfstol" }
                },
                "input": { "ref": "#/entry" },
                "returns": "json"
            }
        }
    });
    std::fs::write(dir.join("pipeline.json"), pipeline.to_string()).unwrap();
}

/// The id `divvun.suggest` gives an error with tag `tag`: the first key of
/// `errors.json` with an entry that matches the tag, else the tag. libdivvun
/// gives the tag, and takes the message of a `<default>` for it.
fn error_id(errors: &serde_json::Map<String, Value>, tag: &str) -> String {
    let matches = |entry: &Value| match (entry.get("id"), entry.get("re")) {
        (Some(id), _) => id == tag,
        (None, Some(re)) => Regex::new(re.as_str().unwrap()).unwrap().is_match(tag),
        (None, None) => false,
    };
    errors
        .iter()
        .find(|(_, entries)| entries.as_array().unwrap().iter().any(matches))
        .map_or(tag, |(key, _)| key.as_str())
        .to_string()
}

/// The errors of `report`, a `GrammarOutput`, as libdivvun's `--json` writes
/// them, `[form, start, end, id, description, suggestions, title]`, sorted as
/// libdivvun's test sorts them.
fn errs(report: &Value) -> Vec<Value> {
    let mut errs: Vec<Value> = report["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            json!([
                e["form"],
                e["start"],
                e["end"],
                e["error_id"],
                e["description"],
                e["suggestions"],
                e["title"]
            ])
        })
        .collect();
    errs.sort_by_key(|e| e.to_string());
    errs
}

#[tokio::test(flavor = "multi_thread")]
async fn libdivvun_fixtures_give_libdivvun_results() {
    let dir = tempfile::tempdir().unwrap();
    write_suggest_bundle(dir.path());
    let bundle = Bundle::from_path(dir.path()).await.unwrap();
    let config = json!({ "suggest": { "encoding": "utf-16", "locales": ["se"] } });
    let handle = bundle.create(config).await.unwrap();
    let errors: Value = serde_json::from_str(&fixture("errors.json")).unwrap();
    let errors = errors.as_object().unwrap();

    let mut differing = Vec::new();
    for name in AGREEING {
        let input = fixture(&format!("input.{name}.cg"));
        let outputs: Vec<_> = handle
            .forward(PipelineValue::String(input))
            .await
            .collect()
            .await;
        let [Ok(PipelineValue::Json(report))] = outputs.as_slice() else {
            panic!("{name}: suggest gives one report, not {outputs:?}");
        };
        let expected: Value =
            serde_json::from_str(&fixture(&format!("expected.{name}.json"))).unwrap();
        let mut expected: Vec<Value> = expected["errs"].as_array().unwrap().clone();
        for err in &mut expected {
            err[3] = error_id(errors, err[3].as_str().unwrap()).into();
        }
        expected.sort_by_key(|e| e.to_string());
        let given = errs(report);
        if given != expected {
            differing.push(format!(
                "{name}:\n  gives    {}\n  expected {}",
                Value::from(given),
                Value::from(expected)
            ));
        }
    }
    assert!(differing.is_empty(), "{}", differing.join("\n"));
}
