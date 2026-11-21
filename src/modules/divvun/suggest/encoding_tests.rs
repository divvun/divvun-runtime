use super::*;

// [spec:drt:req:divvun.suggest-encoding/test]
#[tokio::test]
async fn encoding_names_the_unit_positions_are_in() {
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
    let text = "\"<viessu>\"\n\t\"viessu\" N\n";

    for (configured, reported) in [
        (Some("utf-16"), "utf-16"),
        (Some("utf-8"), "utf-8"),
        (Some("bytes"), "utf-8"),
        (Some("utf-32"), "utf-8"),
        (None, "utf-8"),
    ] {
        let output = suggester.run(text, configured);
        assert_eq!(output.encoding, reported, "configured {configured:?}");
    }
}
