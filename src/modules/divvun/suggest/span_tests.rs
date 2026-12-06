// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::test_support::plain_report;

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

/// Each error's form and span in the report for `text`.
async fn spans(text: &str) -> Vec<(String, usize, usize)> {
    let output = plain_report(text, None).await;
    output
        .errors
        .iter()
        .map(|e| (e.form.clone(), e.start, e.end))
        .collect()
}

// [spec:drt:req:divvun.suggest.overlap/test]
#[tokio::test]
async fn overlapping_errors_are_widened_over_each_other() {
    // `a b` and `b c` share `b`.
    let text = "\"<a>\"\n\t\"a\" N &one R:RIGHT:2 ID:1\n: \n\
                \"<b>\"\n\t\"b\" N &two R:RIGHT:3 ID:2\n: \n\
                \"<c>\"\n\t\"c\" N ID:3\n";
    let whole = ("a b c".to_string(), 0, 5);
    assert_eq!(spans(text).await, [whole.clone(), whole]);
}

// [spec:drt:req:divvun.suggest.overlap/test]
#[tokio::test]
async fn errors_that_only_touch_keep_their_own_spans() {
    // A word and the full stop right after it, with no blank between.
    let text = "\"<ja>\"\n\t\"ja\" N &word\n\"<.>\"\n\t\".\" CLB &punct\n";
    let expected = [("ja".to_string(), 0, 2), (".".to_string(), 2, 3)];
    assert_eq!(spans(text).await, expected);
}
