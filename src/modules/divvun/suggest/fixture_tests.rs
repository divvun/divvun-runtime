//! libdivvun's suggest regression fixtures (its `test/suggest`), run through
//! `divvun.suggest`, whose text and errors are compared with those
//! libdivvun's `divvun-suggest --json` gives for them. Its `errors.xml` is in
//! the fixtures as `errors.json` and `errors-<locale>.ftl`, and its generator
//! as the `generator.strings` it is compiled from. Its one `--generate-all`
//! fixture is not here: `divvun.suggest` has no such mode.

use std::collections::BTreeMap;
use std::path::Path;

use futures_util::StreamExt;
use regex::Regex;
use serde_json::{Value, json};

use crate::bundle::Bundle;
use crate::modules::PipelineValue;
use crate::modules::hfst::att_tests::write_hfstol;

/// Where the fixtures are: each `input.<name>.cg` with libdivvun's
/// `expected.<name>.json`.
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/suggest");

/// The fixtures `divvun.suggest` gives other errors for than libdivvun on
/// purpose, each expected as its `deliberate.<name>.json` has them:
///
/// - `casing`: a `SUGGESTWF` form keeps the casing it is written in
///   (`divvun.suggest.suggestions`), where libdivvun recases it.
/// - `multiple-alternatives-crossing`: `soaitá` and `boađán` point at each
///   other with error tags both have, so `soaitá`'s, the first, make
///   `boađán`'s co-error tags (`divvun.suggest.error-tags`), as later
///   versions of libdivvun do; `boađán` gives no error of its own.
const DELIBERATE: &[&str] = &["casing", "multiple-alternatives-crossing"];

/// The text of the fixture file `name`.
fn fixture(name: &str) -> String {
    let path = Path::new(FIXTURES).join(name);
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The fixtures' names, the `<name>` of each `input.<name>.cg`, sorted.
fn fixture_names() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(FIXTURES)
        .unwrap()
        .filter_map(|entry| {
            let file = entry.unwrap().file_name().into_string().unwrap();
            let name = file.strip_prefix("input.")?.strip_suffix(".cg")?;
            Some(name.to_string())
        })
        .collect();
    names.sort();
    names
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
pub(crate) fn write_suggest_bundle(dir: &Path) {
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

/// `report`, a `GrammarOutput`, as libdivvun's `--json` writes it, each
/// error `[form, start, end, id, description, suggestions, title]`, with its
/// errors sorted as libdivvun's test sorts them.
fn as_libdivvun(report: &Value) -> Value {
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
    json!({ "errs": errs, "text": report["text"] })
}

/// What fixture `name` is expected to give, as `as_libdivvun` writes it,
/// with each libdivvun id mapped through `errors`, the fixtures'
/// `errors.json`.
fn expected(name: &str, errors: &serde_json::Map<String, Value>) -> Value {
    let file = if DELIBERATE.contains(&name) {
        format!("deliberate.{name}.json")
    } else {
        format!("expected.{name}.json")
    };
    let mut expected: Value = serde_json::from_str(&fixture(&file)).unwrap();
    let errs = expected["errs"].as_array_mut().unwrap();
    for err in errs.iter_mut() {
        err[3] = error_id(errors, err[3].as_str().unwrap()).into();
    }
    errs.sort_by_key(|e| e.to_string());
    expected
}

/// Passes if `given` has a report for each of libdivvun's 41 fixtures, and
/// each is the one `expected` gives.
fn gives_libdivvun_results(given: BTreeMap<String, Value>) -> Result<(), String> {
    let errors: Value = serde_json::from_str(&fixture("errors.json")).unwrap();
    let errors = errors.as_object().unwrap();
    if given.len() != 41 {
        return Err(format!(
            "libdivvun has 41 suggest fixtures, not {}",
            given.len()
        ));
    }
    let differing: Vec<String> = (given.iter())
        .filter_map(|(name, given)| {
            let expected = expected(name, errors);
            (*given != expected)
                .then(|| format!("{name}:\n  gives    {given}\n  expected {expected}"))
        })
        .collect();
    if differing.is_empty() {
        Ok(())
    } else {
        Err(differing.join("\n"))
    }
}

// [spec:drt:req:divvun.suggest.libdivvun-parity+1/test]
// [spec:drt:sem:divvun.suggest+3/test]
// [spec:drt:req:divvun.suggest.per-reading/test]
// [spec:drt:req:divvun.suggest.relations-multi/test]
// [spec:drt:def:divvun.suggest.error-tags+1/test]
// [spec:drt:req:divvun.suggest.messages+1/test]
// [spec:drt:req:divvun.suggest.span+3/test]
// [spec:drt:req:divvun.suggest.span.alternatives/test]
// [spec:drt:req:divvun.suggest.span.blanks/test]
// [spec:drt:req:divvun.suggest.span.tidy/test]
// [spec:drt:req:divvun.suggest.suggestwf-span+2/test]
// [spec:drt:req:divvun.suggest.suggestions+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn libdivvun_fixtures_give_libdivvun_results() -> Result<(), String> {
    /// Each fixture's report, as `as_libdivvun` writes it, by the fixture's
    /// name.
    async fn step() -> BTreeMap<String, Value> {
        let dir = tempfile::tempdir().unwrap();
        write_suggest_bundle(dir.path());
        let bundle = Bundle::from_path(dir.path()).await.unwrap();
        let config = json!({ "suggest": { "encoding": "utf-16", "locales": ["se"] } });
        let handle = bundle.create(config).await.unwrap();
        let mut given = BTreeMap::new();
        for name in fixture_names() {
            let input = fixture(&format!("input.{name}.cg"));
            let outputs: Vec<_> = handle
                .forward(PipelineValue::String(input))
                .await
                .collect()
                .await;
            let report = match outputs.as_slice() {
                [Ok(PipelineValue::Json(report))] => as_libdivvun(report),
                _ => json!(format!("suggest gives one report, not {outputs:?}")),
            };
            given.insert(name, report);
        }
        given
    }
    gives_libdivvun_results(step().await)
}
