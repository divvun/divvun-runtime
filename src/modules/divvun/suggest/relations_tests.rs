// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::*;

// [spec:drt:req:divvun.suggest.relations-multi/test]
// [spec:drt:req:divvun.suggest.messages+1/test]
#[tokio::test]
async fn every_target_of_a_relation_counts() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    std::fs::write(
        dir.path().join("assets/errors-en.ftl"),
        "agr = {$1} after {$2}\n",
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
        error_mappings: Arc::new(IndexMap::new()),
        generator: Arc::new(AnyTransducer::OlW(
            hfst::hfst_transducer::HfstTransducer::new(),
        )),
        _context: context,
    });
    let text = concat!(
        "\"<dá>\"\n\t\"dát\" Pron co&agr SUGGESTWF \"dán\"S ID:1\n: \n",
        "\"<guokta>\"\n\t\"guokta\" Num co&agr SUGGESTWF \"guovtti\"S ID:2\n: \n",
        "\"<ássjijda>\"\n\t\"ássje\" N &agr ID:3 R:$2:1 R:$2:2 R:LEFT:1 R:LEFT:2\n",
    );

    let output = suggest
        .forward(
            PipelineValue::String(text.into()),
            Arc::new(serde_json::json!({})),
        )
        .await
        .unwrap();
    let PipelineValue::Json(report) = output.0.into_iter().next().unwrap() else {
        panic!("suggest gives a JSON report");
    };
    let report: GrammarOutput = serde_json::from_value(report).unwrap();
    let [error] = report.errors.as_slice() else {
        panic!("one error, not {:?}", report.errors);
    };
    assert_eq!(error.form, "dá guokta ássjijda");
    assert_eq!(error.title, "ássjijda after dá, guokta");
    assert_eq!(error.suggestions, ["dán guovtti ássjijda"]);
}
