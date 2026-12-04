// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::test_support::plain_report;

// [spec:drt:req:divvun.suggest-encoding/test]
#[tokio::test]
async fn encoding_names_the_unit_positions_are_in() {
    let text = "\"<viessu>\"\n\t\"viessu\" N\n";

    for (configured, reported) in [
        (Some("utf-16"), "utf-16"),
        (Some("utf-8"), "utf-8"),
        (Some("bytes"), "utf-8"),
        (Some("utf-32"), "utf-8"),
        (None, "utf-8"),
    ] {
        let output = plain_report(text, configured).await;
        assert_eq!(output.encoding, reported, "configured {configured:?}");
    }
}
