// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::test_support::plain_report;

/// A cohort whose readings suggest `viesut` at weight 9 and `viessu` at
/// weight 1, in that order, each tagged `extra` besides.
fn weighted(extra: &str) -> String {
    format!(
        "\"<viesu>\"\n\
         \t\"viesut\" N <W:9.0> {extra} \"viesut\"S SUGGESTWF &typo\n\
         \t\"viessu\" N <W:1.0> {extra} \"viessu\"S SUGGESTWF &typo\n"
    )
}

// [spec:drt:req:divvun.suggest.weights/test]
#[tokio::test]
async fn only_the_spellers_weights_order_suggestions() {
    for (extra, order) in [
        ("<WA:1.0> <spelled>", ["viessu", "viesut"]),
        ("@N", ["viesut", "viessu"]),
    ] {
        let report = plain_report(&weighted(extra), None).await;
        let [error] = report.errors.as_slice() else {
            panic!("one error, not {:?}", report.errors);
        };
        assert_eq!(error.suggestions, order, "{extra}");
    }
}
