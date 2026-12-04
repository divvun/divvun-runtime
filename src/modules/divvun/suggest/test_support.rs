//! What the suggest tests share.

// The context `plain_report` reads its bundle through is a directory.
#![cfg(feature = "fs")]

use super::*;

/// The report a `Suggester` gives for `text`, with positions in `encoding`,
/// when the bundle has no messages and no `errors.json` and the generator
/// generates nothing.
pub(super) async fn plain_report(text: &str, encoding: Option<&str>) -> GrammarOutput {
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
    );
    suggester.run(text, encoding)
}
