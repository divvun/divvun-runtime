use super::test_support::plain_report;

// [spec:drt:req:divvun.suggest.blank-lines/test]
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

// [spec:drt:req:divvun.suggest.blank-lines/test]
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
