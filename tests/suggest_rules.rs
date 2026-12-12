//! `divvun.suggest`'s report, its configuration, `errors.json`, messages and
//! CG-3 output, with a generator the test writes.

#![cfg(all(feature = "fs", feature = "mod-divvun"))]

use divvun_runtime_test_fixtures as common;

use divvun_runtime::modules::PipelineValue;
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

/// What `divvun.suggest`, over `files`, gives for `stream` with `config`.
async fn suggest(files: &[(&str, &str)], config: Value, stream: &str) -> PipelineValue {
    let (_dir, bundle) = load(files).await;
    let bundle = bundle.expect("the bundle loads");
    let handle = bundle.create(json!({ "c": config })).await.unwrap();
    let mut values = common::run_handle(&handle, PipelineValue::String(stream.into())).await;
    assert_eq!(values.len(), 1);
    values.remove(0)
}

async fn report(files: &[(&str, &str)], config: Value, stream: &str) -> Value {
    match suggest(files, config, stream).await {
        PipelineValue::Json(report) => report,
        other => panic!("a report, not {other:?}"),
    }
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
async fn positions_are_bytes_unless_utf_16() {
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
    for (config, expected) in [
        (json!({}), found(3, 5, "utf-8")),
        (json!({ "encoding": "UTF-16" }), found(3, 5, "utf-8")),
        (json!({ "encoding": "utf-16" }), found(2, 3, "utf-16")),
    ] {
        assert_eq!(report(&[MESSAGE], config, STREAM).await, expected);
    }
}

// [spec:drt:def:divvun.suggest.config/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_config_that_does_not_parse_is_ignored() {
    let bad = json!({ "format": "cg", "encoding": 5, "ignore": ["err"] });
    let ignored = report(&[MESSAGE], bad, STREAM).await;
    assert_eq!(ignored, report(&[MESSAGE], json!(null), STREAM).await);
    assert_eq!(ignored["encoding"], "utf-8");
    assert_eq!(ignored["errors"].as_array().unwrap().len(), 1);

    let good = json!({ "ignore": ["err"], "locales": ["se"], "encoding": "utf-16" });
    let errors = ("errors.json", r#"{ "err": [{ "id": "err" }] }"#);
    let applied = report(&[MESSAGE, errors], good, STREAM).await;
    assert_eq!(
        (
            applied["encoding"].as_str(),
            applied["errors"].as_array().unwrap().len()
        ),
        (Some("utf-16"), 0)
    );
}

// [spec:drt:req:divvun.suggest.errors-json/test]
#[tokio::test(flavor = "multi_thread")]
async fn errors_json_names_tags_by_their_first_match() {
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
    assert_eq!(ids, ["first", "both", "z-tag", "lone"]);

    let without = report_ids(&[], &stream).await;
    assert_eq!(without, ["x-tag", "y-tag", "z-tag", "lone"]);

    for not_a_map in ["[]", "{\"a\": 1}", "not json"] {
        let (_dir, bundle) = load(&[("errors.json", not_a_map)]).await;
        assert!(bundle.is_err(), "{not_a_map}");
    }
}

async fn report_ids(files: &[(&str, &str)], stream: &str) -> Vec<String> {
    let report = report(files, json!({}), stream).await;
    messages(&report).into_iter().map(|(id, _, _)| id).collect()
}

// [spec:drt:req:divvun.suggest.locale-fallback/test]
#[tokio::test(flavor = "multi_thread")]
async fn each_message_falls_back_on_its_own() {
    let files = [
        ("errors-en.ftl", "a = A en\nb = B en\n"),
        (
            "errors-se.ftl",
            "a = A se\nc =\n    .desc = only an attribute\n",
        ),
        ("errors-fi.ftl", "c = C fi\n"),
    ];
    let stream = ["a", "b", "c", "d"].map(|tag| error(tag, tag)).concat();
    let titles = |locales: Value| {
        let stream = stream.clone();
        async move {
            let report = report(&files, json!({ "locales": locales }), &stream).await;
            messages(&report)
                .into_iter()
                .map(|(_, title, _)| title)
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(titles(json!(["se"])).await, ["A se", "B en", "C fi", "d"]);
    assert_eq!(
        titles(json!(["se-NO"])).await,
        ["A en", "B en", "C fi", "d"]
    );
    assert_eq!(
        titles(json!(["fi", "se"])).await,
        ["A se", "B en", "C fi", "d"]
    );
}

// [spec:drt:req:divvun.suggest.cg-format/test]
#[tokio::test(flavor = "multi_thread")]
async fn cg_format_adds_the_generated_forms() {
    let stream = format!("{STREAM};\t\"c\" N\n\tnot a reading\n\n\n");
    let config = json!({ "format": "cg", "encoding": "utf-16", "ignore": ["err"] });
    let PipelineValue::String(cg) = suggest(&[MESSAGE], config, &stream).await else {
        panic!("a CG-3 stream");
    };
    let expected = "\"<ö>\"\n\t\"ö\" N\n: \n\"<ä>\"\n\t\"ä\" N &err\n\t\"b\" N &err &SUGGEST\nb+N\tbee\n: \n\"<c>\"\n\t\"c\" V\n;\t\"c\" N\n";
    assert_eq!(cg, expected);
}
