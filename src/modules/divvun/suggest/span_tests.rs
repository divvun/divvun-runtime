// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::test_support::{no_messages, plain_report, plain_suggester, spans};
use super::{FlushOn, GrammarErr, expand_errs};

// [spec:drt:req:divvun.suggest-span-cohorts/test]
#[tokio::test]
async fn unchanged_cohorts_keep_their_place_in_suggestions() {
    // The error on the first cohort spans to the third, which alone changes;
    // the second's form occurs in the first's, whole or as a substring.
    for (second, suggestion) in [("ja", "ja ja viesut"), ("a", "ja a viesut")] {
        let text = format!(
            "\"<ja>\"\n\t\"ja\" CC &err R:RIGHT:3 ID:1\n: \n\
             \"<{second}>\"\n\t\"{second}\" CC ID:2\n: \n\
             \"<viessu>\"\n\t\"viessu\" N co&err SUGGESTWF \"viesut\"S ID:3\n"
        );
        let output = plain_report(&text, None).await;
        let suggestions: Vec<&[String]> = output
            .errors
            .iter()
            .map(|e| e.suggestions.as_slice())
            .collect();
        assert_eq!(suggestions, [[suggestion.to_string()]], "{second:?}");
    }
}

/// The errors the suggester finds in `text`, as each cohort holds them
/// before they are widened over each other, and the text they lie in.
async fn found(text: &str) -> (Vec<GrammarErr>, String) {
    let messages = no_messages().await;
    let sentence = plain_suggester(&messages).run_sentence(text, FlushOn::Nul);
    let errs = (sentence.cohorts.iter())
        .flat_map(|c| c.errs.iter().cloned())
        .collect();
    (errs, sentence.text)
}

fn widened_over_each_other(spans: Vec<String>) -> Result<(), String> {
    let whole = r#""a b c" 0..5"#;
    if spans == [whole, whole] {
        Ok(())
    } else {
        Err(format!("the errors covered {spans:?}"))
    }
}

// [spec:drt:req:divvun.suggest.overlap/test]
#[tokio::test]
async fn overlapping_errors_are_widened_over_each_other() -> Result<(), String> {
    async fn step() -> Vec<String> {
        // `a b` and `b c` share `b`.
        let text = "\"<a>\"\n\t\"a\" N &one R:RIGHT:2 ID:1\n: \n\
                    \"<b>\"\n\t\"b\" N &two R:RIGHT:3 ID:2\n: \n\
                    \"<c>\"\n\t\"c\" N ID:3\n";
        let (mut errs, text) = found(text).await;
        expand_errs(&mut errs, &text);
        spans(&errs)
    }
    widened_over_each_other(step().await)
}

fn keep_their_own_spans(spans: Vec<String>) -> Result<(), String> {
    if spans == [r#""ja" 0..2"#, r#""." 2..3"#] {
        Ok(())
    } else {
        Err(format!("the errors covered {spans:?}"))
    }
}

// [spec:drt:req:divvun.suggest.overlap/test]
#[tokio::test]
async fn errors_that_only_touch_keep_their_own_spans() -> Result<(), String> {
    async fn step() -> Vec<String> {
        // A word and the full stop right after it, with no blank between.
        let text = "\"<ja>\"\n\t\"ja\" N &word\n\"<.>\"\n\t\".\" CLB &punct\n";
        let (mut errs, text) = found(text).await;
        expand_errs(&mut errs, &text);
        spans(&errs)
    }
    keep_their_own_spans(step().await)
}
