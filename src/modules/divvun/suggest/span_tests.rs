use super::*;

// [spec:drt:req:divvun.suggest-span-cohorts/test]
#[tokio::test]
async fn unchanged_cohorts_keep_their_place_in_suggestions() {
    let dir = tempfile::tempdir().unwrap();
    let context = Arc::new(Context {
        data: crate::modules::DataRef::Path(dir.path().into()),
        dev: false,
        base_path: None,
    });
    let fluent_loader = FluentLoader::new(context, "errors-*.ftl", "en")
        .await
        .unwrap();
    let generator = Arc::new(AnyTransducer::OlW(
        hfst::hfst_transducer::HfstTransducer::new(),
    ));
    let suggester = Suggester::new(
        generator,
        vec![],
        false,
        &fluent_loader,
        Arc::new(IndexMap::new()),
        None,
        None,
    );

    // The error on the first cohort spans to the third, which alone changes;
    // the second's form occurs in the first's, whole or as a substring.
    for (second, suggestion) in [("ja", "ja ja viesut"), ("a", "ja a viesut")] {
        let text = format!(
            "\"<ja>\"\n\t\"ja\" CC &err R:RIGHT:3 ID:1\n: \n\
             \"<{second}>\"\n\t\"{second}\" CC ID:2\n: \n\
             \"<viessu>\"\n\t\"viessu\" N co&err SUGGESTWF \"viesut\"S ID:3\n"
        );
        let output = suggester.run(&text, None);
        let suggestions: Vec<&[String]> = output
            .errors
            .iter()
            .map(|e| e.suggestions.as_slice())
            .collect();
        assert_eq!(suggestions, [[suggestion.to_string()]], "{second:?}");
    }
}
