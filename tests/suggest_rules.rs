//! `divvun.suggest`'s report, its configuration, `errors.json`, messages and
//! CG-3 output, with a generator the test writes.

#![cfg(all(feature = "fs", feature = "mod-divvun"))]

use divvun_runtime_test_fixtures as common;

use std::sync::Arc;

use divvun_runtime::{
    ast::PipelineHandle,
    modules::{Error, PipelineValue},
    util::fluent_loader::FluentLoader,
};
use futures_util::{Stream, StreamExt};
use serde_json::{Value, json};

/// `ä` is an error, `&err`, with a suggestion generated from `b+N`.
const STREAM: &str = "\"<ö>\"\n\t\"ö\" N\n: \n\"<ä>\"\n\t\"ä\" N &err\n\t\"b\" N &err &SUGGEST\n: \n\"<c>\"\n\t\"c\" V\n";

/// A cohort `"<form>"` whose one reading has the error tag `tag`.
fn error(form: &str, tag: &str) -> String {
    format!("\"<{form}>\"\n\t\"{form}\" N &{tag}\n: \n")
}

/// Loads `divvun.suggest` over a generator of `b+N` as `bee`, with the
/// assets `files` besides.
async fn load(
    files: &[(&str, &str)],
) -> (
    tempfile::TempDir,
    Result<divvun_runtime::bundle::Bundle, divvun_runtime::bundle::Error>,
) {
    let symbols = "b+N".chars().map(String::from).collect();
    let att = common::att(&[(symbols, vec![("bee", 0.0)])]);
    let model = json!({ "model_path": { "type": "path", "value": "gen.hfstol" } });
    common::load_with_assets("string", "divvun.suggest", model, |assets| {
        common::hfstol(&assets.join("gen.hfstol"), &att);
        for (name, text) in files {
            std::fs::write(assets.join(name), text).unwrap();
        }
    })
    .await
}

async fn start(files: &[(&str, &str)], config: Value) -> (tempfile::TempDir, PipelineHandle) {
    let (dir, bundle) = load(files).await;
    let bundle = bundle.expect("the bundle loads");
    (dir, bundle.create(json!({ "c": config })).await.unwrap())
}

async fn one(stream: impl Stream<Item = Result<PipelineValue, Error>>) -> PipelineValue {
    let mut values: Vec<_> = stream.map(|v| v.expect("the input runs")).collect().await;
    assert_eq!(values.len(), 1);
    values.remove(0)
}

fn report_in(value: PipelineValue) -> Value {
    match value {
        PipelineValue::Json(report) => report,
        other => panic!("a report, not {other:?}"),
    }
}

async fn suggest(files: &[(&str, &str)], config: Value, stream: &str) -> PipelineValue {
    let (_dir, handle) = start(files, config).await;
    one(handle.forward(PipelineValue::String(stream.into())).await).await
}

async fn report(files: &[(&str, &str)], config: Value, stream: &str) -> Value {
    report_in(suggest(files, config, stream).await)
}

/// Each error's `error_id`, `title` and `description`, in order.
fn messages(report: &Value) -> Vec<(String, String, String)> {
    let errors = report["errors"].as_array().unwrap();
    let field = |e: &Value, name: &str| e[name].as_str().unwrap().to_string();
    errors
        .iter()
        .map(|e| {
            (
                field(e, "error_id"),
                field(e, "title"),
                field(e, "description"),
            )
        })
        .collect()
}

const MESSAGE: (&str, &str) = ("errors-en.ftl", "err = The error\n    .desc = Described\n");

// [spec:drt:def:divvun.suggest.report/test]
#[tokio::test(flavor = "multi_thread")]
async fn positions_are_bytes_unless_utf_16() -> Result<(), String> {
    async fn step() -> Vec<Value> {
        let mut reports = Vec::new();
        for config in [
            json!({}),
            json!({ "encoding": "UTF-16" }),
            json!({ "encoding": "utf-16" }),
        ] {
            reports.push(report(&[MESSAGE], config, STREAM).await);
        }
        reports
    }
    positions_match_encoding(step().await)
}

// [spec:drt:def:divvun.suggest.config/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_config_that_does_not_parse_is_ignored() -> Result<(), String> {
    /// The report with a configuration that does not parse, then with none,
    /// then with one that ignores the error, with `errors.json` naming it.
    async fn step() -> Vec<Value> {
        let errors = ("errors.json", r#"{ "err": [{ "id": "err" }] }"#);
        let good = json!({ "ignore": ["err"], "locales": ["se"], "encoding": "utf-16" });
        let mut reports = Vec::new();
        for (files, config) in [
            (
                vec![MESSAGE],
                json!({ "format": "cg", "encoding": 5, "ignore": ["err"] }),
            ),
            (vec![MESSAGE], json!(null)),
            (vec![MESSAGE, errors], good),
        ] {
            let (_dir, handle) = start(&files, config).await;
            let report = handle.forward(PipelineValue::String(STREAM.into())).await;
            reports.push(report_in(one(report).await));
        }
        reports
    }
    ignores_a_bad_config(step().await)
}

// [spec:drt:req:divvun.suggest.errors-json/test]
#[tokio::test(flavor = "multi_thread")]
async fn errors_json_names_tags_by_their_first_match() -> Result<(), String> {
    async fn step() -> Vec<Vec<String>> {
        let errors = r#"{
            "bad": [{ "re": "(" }, {}],
            "first": [{ "re": "^x-" }],
            "second": [{ "id": "x-tag" }],
            "both": [{ "id": "y-tag", "re": "^z" }]
        }"#;
        let stream = ["x-tag", "y-tag", "z-tag", "lone"]
            .iter()
            .enumerate()
            .map(|(i, tag)| error(&format!("w{i}"), tag))
            .collect::<String>();
        let report = report(&[("errors.json", errors)], json!({}), &stream).await;
        let ids: Vec<_> = messages(&report).into_iter().map(|(id, _, _)| id).collect();
        let without = report_ids(&[], &stream).await;
        let mut rejected = Vec::new();
        for not_a_map in ["[]", "{\"a\": 1}", "not json"] {
            let (_dir, bundle) = load(&[("errors.json", not_a_map)]).await;
            rejected.push(format!("{not_a_map}: {}", bundle.is_err()));
        }
        vec![ids, without, rejected]
    }
    names_tags_by_first_match(step().await)
}

async fn report_ids(files: &[(&str, &str)], stream: &str) -> Vec<String> {
    let report = report(files, json!({}), stream).await;
    messages(&report).into_iter().map(|(id, _, _)| id).collect()
}

// [spec:drt:req:divvun.suggest.locale-fallback/test]
#[tokio::test(flavor = "multi_thread")]
async fn each_message_falls_back_on_its_own() -> Result<(), String> {
    /// For each list of locales, the titles of the errors `a` to `d` in the
    /// report, then the titles the bundle's messages give for them, or
    /// `none`.
    async fn step() -> Vec<Vec<String>> {
        let files = [
            ("errors-en.ftl", "a = A en\nb = B en\n"),
            (
                "errors-se.ftl",
                "a = A se\nc =\n    .desc = only an attribute\n",
            ),
            ("errors-fi.ftl", "c = C fi\n"),
        ];
        let stream = ["a", "b", "c", "d"].map(|tag| error(tag, tag)).concat();
        let (_dir, bundle) = load(&files).await;
        let bundle = bundle.expect("the bundle loads");
        let loader = FluentLoader::new(Arc::clone(bundle.context()), "errors-*.ftl", "en")
            .await
            .expect("the messages load");
        let mut seen = Vec::new();
        for locales in [vec!["se"], vec!["se-NO"], vec!["fi", "se"]] {
            let config = json!({ "c": { "locales": locales } });
            let handle = bundle.create(config).await.unwrap();
            let report = handle.forward(PipelineValue::String(stream.clone())).await;
            let report = report_in(one(report).await);
            seen.push(
                messages(&report)
                    .into_iter()
                    .map(|(_, title, _)| title)
                    .collect(),
            );

            let mut titles = Vec::new();
            for id in ["a", "b", "c", "d"] {
                let found = loader.get_message_localized(&locales, id, None);
                titles.push(found.map_or("none".to_string(), |(title, _)| title));
            }
            seen.push(titles);
        }
        seen
    }
    falls_back_per_message(step().await)
}

// [spec:drt:req:divvun.suggest.cg-format+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn cg_format_adds_the_generated_forms() -> Result<(), String> {
    async fn step() -> String {
        let stream = format!("{STREAM};\t\"c\" N\n\tnot a reading\n\n\n");
        let config = json!({ "format": "cg", "encoding": "utf-16", "ignore": ["err"] });
        let PipelineValue::String(cg) = suggest(&[MESSAGE], config, &stream).await else {
            panic!("a CG-3 stream");
        };
        cg
    }
    adds_the_generated_forms(step().await)
}

fn positions_match_encoding(reports: Vec<Value>) -> Result<(), String> {
    let found = |start: u64, end: u64, encoding: &str| {
        json!({
            "text": "ö ä c",
            "errors": [{
                "form": "ä",
                "start": start,
                "end": end,
                "error_id": "err",
                "title": "The error",
                "description": "Described",
                "suggestions": ["bee"]
            }],
            "encoding": encoding
        })
    };
    let want = [
        found(3, 5, "utf-8"),
        found(3, 5, "utf-8"),
        found(2, 3, "utf-16"),
    ];
    if reports == want {
        Ok(())
    } else {
        Err(format!("{reports:#?}"))
    }
}

fn names_tags_by_first_match(seen: Vec<Vec<String>>) -> Result<(), String> {
    let [ids, without, rejected] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if ids != &["first", "both", "z-tag", "lone"] {
        return Err(format!("ids: {ids:?}"));
    }
    if without != &["x-tag", "y-tag", "z-tag", "lone"] {
        return Err(format!("without: {without:?}"));
    }
    if rejected != &["[]: true", "{\"a\": 1}: true", "not json: true"] {
        return Err(format!("rejected: {rejected:?}"));
    }
    Ok(())
}

fn adds_the_generated_forms(cg: String) -> Result<(), String> {
    let expected = "\"<ö>\"\n\t\"ö\" N\n: \n\"<ä>\"\n\t\"ä\" N &err\n\t\"b\" N &err &SUGGEST\nb+N\tbee\n: \n\"<c>\"\n\t\"c\" V\n;\t\"c\" N\n";
    if cg == expected {
        Ok(())
    } else {
        Err(format!("{cg:?}"))
    }
}

fn ignores_a_bad_config(reports: Vec<Value>) -> Result<(), String> {
    let [ignored, unconfigured, applied] = reports.as_slice() else {
        return Err(format!("{reports:?}"));
    };
    if ignored != unconfigured {
        return Err(format!("{ignored} is not {unconfigured}"));
    }
    let errors = |report: &Value| report["errors"].as_array().map(Vec::len);
    if (ignored["encoding"].as_str(), errors(ignored)) != (Some("utf-8"), Some(1)) {
        return Err(format!("a bad configuration gave {ignored}"));
    }
    match (applied["encoding"].as_str(), errors(applied)) {
        (Some("utf-16"), Some(0)) => Ok(()),
        _ => Err(format!("a good configuration gave {applied}")),
    }
}

fn falls_back_per_message(seen: Vec<Vec<String>>) -> Result<(), String> {
    let want = [
        ["A se", "B en", "C fi", "d"],
        ["A se", "B en", "C fi", "none"],
        ["A en", "B en", "C fi", "d"],
        ["A en", "B en", "C fi", "none"],
        ["A se", "B en", "C fi", "d"],
        ["A se", "B en", "C fi", "none"],
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}
