// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::test_support::plain_report;

// [spec:drt:req:divvun.suggest.blank-lines+1/test]
#[tokio::test]
async fn each_blank_line_is_unescaped_on_its_own() {
    for (blanks, text) in [
        (":: \n::\\n\n", "a \nb"),
        (":x:y\n:z:w\n", "axyzwb"),
        // A `\` that ends a line escapes nothing on the next.
        (":x\\\n:n\n", "axnb"),
    ] {
        let input = format!("\"<a>\"\n\t\"a\" N\n{blanks}\"<b>\"\n\t\"b\" N\n");
        assert_eq!(plain_report(&input, None).await.text, text, "{blanks:?}");
    }
}

// [spec:drt:req:divvun.suggest.blank-lines+1/test]
#[tokio::test]
async fn suggestions_take_blanks_unescaped_line_by_line() {
    let text = "\"<ja>\"\n\t\"ja\" CC &err R:RIGHT:2 ID:1\n:: \n::\\n\n\
                \"<viessu>\"\n\t\"viessu\" N co&err SUGGESTWF \"viesut\"S ID:2\n";
    let output = plain_report(text, None).await;
    let suggestions: Vec<&[String]> = output
        .errors
        .iter()
        .map(|e| e.suggestions.as_slice())
        .collect();
    assert_eq!(suggestions, [["ja viesut".to_string()]]);
}

/// `a`, a comma the grammar added, then `b`, with a blank before and after
/// the comma; `b`'s reading is `b_reading`.
fn added_comma(b_reading: &str) -> String {
    format!(
        "\"<a>\"\n\t\"a\" N\n: \n\"<,>\"\n\t\",\" CLB &ADDED ID:1\n:x \n\
         \"<b>\"\n\t{b_reading}\n"
    )
}

// [spec:drt:req:divvun.suggest.added-blank/test]
#[tokio::test]
async fn the_blank_after_an_added_cohort_is_text() {
    let output = plain_report(&added_comma("\"b\" N"), None).await;
    assert_eq!(output.text, "a x b");
}

// [spec:drt:req:divvun.suggest.added-blank/test]
#[tokio::test]
async fn error_over_added_cohort_covers_its_blank() {
    let b = "\"b\" N &err R:LEFT:1 SUGGESTWF \"B\"S ID:2";
    let output = plain_report(&added_comma(b), None).await;
    let errors: Vec<_> = output
        .errors
        .iter()
        .map(|e| (e.form.as_str(), e.start, e.end))
        .collect();
    assert_eq!(errors, [("x b", 2, 5)]);
}
