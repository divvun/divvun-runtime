// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::FlushOn;
use super::test_support::{no_messages, plain_suggester, spans};

fn unescaped_one_by_one(texts: Vec<String>) -> Result<(), String> {
    let escaped = "a[x]:y\r\0\u{b}\u{c}\u{2028}\u{2029}b";
    if texts == ["a \nb", "axyzwb", "axnb", escaped] {
        Ok(())
    } else {
        Err(format!("the texts were {texts:?}"))
    }
}

// [spec:drt:req:divvun.suggest.blank-lines+2/test]
#[tokio::test]
async fn each_blank_line_is_unescaped_on_its_own() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let messages = no_messages().await;
        let suggester = plain_suggester(&messages);
        [
            ":: \n::\\n\n",
            ":x:y\n:z:w\n",
            // A `\` that ends a line escapes nothing on the next.
            ":x\\\n:n\n",
            ":\\[x\\]\\::y\\r\\0\\v\\f\\L\\P\n",
        ]
        .into_iter()
        .map(|blanks| {
            let input = format!("\"<a>\"\n\t\"a\" N\n{blanks}\"<b>\"\n\t\"b\" N\n");
            suggester.run_sentence(&input, FlushOn::Nul).text
        })
        .collect()
    }
    unescaped_one_by_one(step().await)
}

fn suggested_over_the_blanks(suggestions: Vec<Vec<String>>) -> Result<(), String> {
    if suggestions == [["ja viesut"]] {
        Ok(())
    } else {
        Err(format!("the suggestions were {suggestions:?}"))
    }
}

// [spec:drt:req:divvun.suggest.blank-lines+2/test]
#[tokio::test]
async fn suggestions_take_blanks_unescaped_line_by_line() -> Result<(), String> {
    async fn step() -> Vec<Vec<String>> {
        let text = "\"<ja>\"\n\t\"ja\" CC &err R:RIGHT:2 ID:1\n:: \n::\\n\n\
                    \"<viessu>\"\n\t\"viessu\" N co&err SUGGESTWF \"viesut\"S ID:2\n";
        let messages = no_messages().await;
        let sentence = plain_suggester(&messages).run_sentence(text, FlushOn::Nul);
        sentence.errs.into_iter().map(|e| e.suggestions).collect()
    }
    suggested_over_the_blanks(step().await)
}

/// `a`, a comma the grammar added, then `b`, with a blank before and after
/// the comma; `b`'s reading is `b_reading`.
fn added_comma(b_reading: &str) -> String {
    format!(
        "\"<a>\"\n\t\"a\" N\n: \n\"<,>\"\n\t\",\" CLB &ADDED ID:1\n:x \n\
         \"<b>\"\n\t{b_reading}\n"
    )
}

fn the_blank_is_text(text: String) -> Result<(), String> {
    if text == "a x b" {
        Ok(())
    } else {
        Err(format!("the text was {text:?}"))
    }
}

// [spec:drt:req:divvun.suggest.added-blank/test]
#[tokio::test]
async fn the_blank_after_an_added_cohort_is_text() -> Result<(), String> {
    async fn step() -> String {
        let messages = no_messages().await;
        let suggester = plain_suggester(&messages);
        suggester
            .run_sentence(&added_comma("\"b\" N"), FlushOn::Nul)
            .text
    }
    the_blank_is_text(step().await)
}

fn covers_the_blank(spans: Vec<String>) -> Result<(), String> {
    if spans == [r#""x b" 2..5"#] {
        Ok(())
    } else {
        Err(format!("the errors covered {spans:?}"))
    }
}

// [spec:drt:req:divvun.suggest.added-blank/test]
#[tokio::test]
async fn error_over_added_cohort_covers_its_blank() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let b = "\"b\" N &err R:LEFT:1 SUGGESTWF \"B\"S ID:2";
        let messages = no_messages().await;
        let sentence = plain_suggester(&messages).run_sentence(&added_comma(b), FlushOn::Nul);
        spans(&sentence.errs)
    }
    covers_the_blank(step().await)
}

const BLANKS_AT_ENDS: &str = ": \u{a0}\n\"<a>\"\n\t\"a\" N\n: \t\n";

fn are_whole(stream: String) -> Result<(), String> {
    if stream == BLANKS_AT_ENDS {
        Ok(())
    } else {
        Err(format!("the stream was {stream:?}"))
    }
}

// [spec:drt:req:divvun.suggest.cg-format+1/test]
#[tokio::test]
async fn cg_output_keeps_the_blanks_at_its_ends() -> Result<(), String> {
    async fn step() -> String {
        let messages = no_messages().await;
        plain_suggester(&messages).run_cg(BLANKS_AT_ENDS)
    }
    are_whole(step().await)
}
