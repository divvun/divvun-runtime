// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::*;

// [spec:drt:req:divvun.suggest-ignore/test]
#[tokio::test]
async fn ignore_leaves_errors_out_by_tag() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    std::fs::write(
        dir.path().join("assets/errors.json"),
        r#"{
            "ignored": [{ "id": "dupe" }, { "re": "^agr-" }],
            "dupe": [{ "id": "kept-tag" }]
        }"#,
    )
    .unwrap();
    let context = Arc::new(Context {
        data: crate::modules::DataRef::Path(dir.path().into()),
        dev: false,
        base_path: None,
    });
    let suggest = Arc::new(Suggest {
        fluent_loader: FluentLoader::new(context.clone(), "errors-*.ftl", "en")
            .await
            .unwrap(),
        error_mappings: Arc::new(load_error_mappings(&context).await.unwrap()),
        generator: Arc::new(AnyTransducer::OlW(
            hfst::hfst_transducer::HfstTransducer::new(),
        )),
        _context: context,
    });
    // `dupe` and `agr-num` map to `ignored`; `kept-tag` maps to `dupe`, a tag
    // `ignored` lists; `other` is in no key.
    let text = concat!(
        "\"<a>\"\n\t\"a\" N &dupe\n: \n",
        "\"<b>\"\n\t\"b\" N &agr-num\n: \n",
        "\"<c>\"\n\t\"c\" N &kept-tag\n: \n",
        "\"<d>\"\n\t\"d\" N &other\n",
    );

    for (ignore, reported) in [
        (vec!["ignored", "missing"], vec!["c:dupe", "d:other"]),
        (
            vec!["missing"],
            vec!["a:ignored", "b:ignored", "c:dupe", "d:other"],
        ),
    ] {
        let output = suggest
            .clone()
            .forward(
                PipelineValue::String(text.into()),
                Arc::new(serde_json::json!({ "ignore": ignore })),
            )
            .await
            .unwrap();
        let PipelineValue::Json(report) = output.0.into_iter().next().unwrap() else {
            panic!("suggest gives a JSON report");
        };
        let report: GrammarOutput = serde_json::from_value(report).unwrap();
        let mut errors: Vec<String> = report
            .errors
            .iter()
            .map(|e| format!("{}:{}", e.form, e.error_id))
            .collect();
        errors.sort();
        assert_eq!(errors, reported, "ignore {ignore:?}");
    }
}
