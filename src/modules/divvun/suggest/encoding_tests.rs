// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::test_support::{no_messages, plain_suggester};

fn utf_16_or_else_utf_8(reported: Vec<String>) -> Result<(), String> {
    if reported == ["utf-16", "utf-8", "utf-8", "utf-8", "utf-8"] {
        Ok(())
    } else {
        Err(format!("the encodings reported were {reported:?}"))
    }
}

// [spec:drt:req:divvun.suggest-encoding/test]
#[tokio::test]
async fn encoding_names_the_unit_positions_are_in() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let text = "\"<viessu>\"\n\t\"viessu\" N\n";
        let messages = no_messages().await;
        let suggester = plain_suggester(&messages);
        [
            Some("utf-16"),
            Some("utf-8"),
            Some("bytes"),
            Some("utf-32"),
            None,
        ]
        .into_iter()
        .map(|configured| suggester.run(text, configured).encoding)
        .collect()
    }
    utf_16_or_else_utf_8(step().await)
}
