//! What the suggest tests share.

// The context `no_messages` reads its bundle through is a directory.
#![cfg(feature = "fs")]

use super::*;

/// The messages of a bundle that has none.
pub(super) async fn no_messages() -> FluentLoader {
    let dir = tempfile::tempdir().unwrap();
    let context = Arc::new(Context {
        data: crate::modules::DataRef::Path(dir.path().into()),
        dev: false,
        base_path: None,
    });
    FluentLoader::new(context, "errors-*.ftl", "en")
        .await
        .unwrap()
}

/// A `Suggester` with `fluent_loader`'s messages, no `errors.json`, and a
/// generator that generates nothing.
pub(super) fn plain_suggester(fluent_loader: &FluentLoader) -> Suggester<'_> {
    let generator = Arc::new(AnyTransducer::OlW(
        hfst::hfst_transducer::HfstTransducer::new(),
    ));
    Suggester::new(
        generator,
        vec![],
        false,
        fluent_loader,
        Arc::new(IndexMap::new()),
        None,
    )
}

/// The report a `Suggester` gives for `text`, with positions in `encoding`,
/// when the bundle has no messages and no `errors.json` and the generator
/// generates nothing.
pub(super) async fn plain_report(text: &str, encoding: Option<&str>) -> GrammarOutput {
    plain_suggester(&no_messages().await).run(text, encoding)
}

/// Each error's form and the span it covers, as `"<form>" <start>..<end>`.
pub(super) fn spans(errs: &[GrammarErr]) -> Vec<String> {
    (errs.iter())
        .map(|e| format!("{:?} {}..{}", e.form, e.start, e.end))
        .collect()
}
