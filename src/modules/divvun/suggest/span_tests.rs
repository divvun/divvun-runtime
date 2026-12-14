// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::test_support::{no_messages, plain_report, plain_suggester, spans};
use super::{FlushOn, GrammarErr, expand_errs};

fn keeps_unchanged_cohorts(seen: Vec<Vec<Vec<String>>>) -> Result<(), String> {
    let want = vec![
        vec![vec!["ja ja viesut".to_string()]],
        vec![vec!["ja a viesut".to_string()]],
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("suggestions {seen:?}, want {want:?}"))
    }
}

// [spec:drt:req:divvun.suggest-span-cohorts/test]
#[tokio::test]
async fn unchanged_cohorts_keep_their_place_in_suggestions() -> Result<(), String> {
    async fn step() -> Vec<Vec<Vec<String>>> {
        let mut out = Vec::new();
        // The error on the first cohort spans to the third, which alone changes;
        // the second's form occurs in the first's, whole or as a substring.
        for second in ["ja", "a"] {
            let text = format!(
                "\"<ja>\"\n\t\"ja\" CC &err R:RIGHT:3 ID:1\n: \n\
                 \"<{second}>\"\n\t\"{second}\" CC ID:2\n: \n\
                 \"<viessu>\"\n\t\"viessu\" N co&err SUGGESTWF \"viesut\"S ID:3\n"
            );
            let output = plain_report(&text, None).await;
            out.push(output.errors.into_iter().map(|e| e.suggestions).collect());
        }
        out
    }
    keeps_unchanged_cohorts(step().await)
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

fn combines_suggestwf_across_span(seen: Vec<Vec<String>>) -> Result<(), String> {
    let want = vec![
        vec!["”guolli".to_string(), "”golli".to_string()],
        vec!["7,5 miljárdda ruvnnuin".to_string()],
        vec!["id.".to_string()],
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("suggestions {seen:?}, want {want:?}"))
    }
}

// [spec:drt:req:divvun.suggest.suggestwf-span+3/test]
// [spec:drt:req:divvun.suggest.span.alternatives+1/test]
#[tokio::test]
async fn suggestwf_combines_across_span_cohorts() -> Result<(), String> {
    async fn step() -> Vec<Vec<String>> {
        let quote_and_typo = concat!(
            "\"<\\\">\"\n",
            "\t\"\\\"\" PUNCT <firstCohort> &punct-aistton-left ID:1 R:RIGHT:2\n",
            "\t\"\\\"\" PUNCT <firstCohort> \"”\"S SUGGESTWF &punct-aistton-left ID:1 R:RIGHT:2\n",
            "\"<goulli>\"\n",
            "\t\"guolli\" N Sg Nom <W:53.4> <spelled> \"guolli\"S COERROR SUGGESTWF &punct-aistton-left ID:2\n",
            "\t\"golli\" N Sg Nom <W:57.6> <spelled> \"golli\"S COERROR SUGGESTWF &punct-aistton-left ID:2\n",
            "\"<.>\"\n",
            "\t\".\" CLB <LastCohort>\n",
        );
        let central_in_wider_span = concat!(
            "\"<7,5>\"\n",
            "\t\"7,5\" Num Sg Nom ID:1\n",
            ": \n",
            "\"<milljárdda>\"\n",
            "\t\"miljárdda\" N Sg Nom <spelled> \"miljárdda\"S SUGGESTWF &msyn-numphrase-sgcom ID:2 R:LEFT:1 R:RIGHT:3\n",
            ": \n",
            "\"<ruvnnuin>\"\n",
            "\t\"ruvdno\" N Sg Com ID:3\n",
        );
        let split_double_stop = concat!(
            "\"<id>\"\n",
            "\t\"id\" N ABBR Sg Nom \"id\"S SUGGESTWF &punct-double-stop ID:3 R:RIGHT:4\n",
            "\"<..>\"\n",
            "\t\".\" CLB Err/Orth COERROR \".\"S SUGGESTWF &punct-double-stop ID:4\n",
        );

        let mut out = Vec::new();
        for input in [quote_and_typo, central_in_wider_span, split_double_stop] {
            let report = plain_report(input, None).await;
            let suggestions = report
                .errors
                .into_iter()
                .flat_map(|e| e.suggestions)
                .collect();
            out.push(suggestions);
        }
        out
    }
    combines_suggestwf_across_span(step().await)
}

fn added_spacing_and_copycohort(seen: Vec<String>) -> Result<(), String> {
    if seen == ["foo bar", "foo+N"] {
        Ok(())
    } else {
        Err(format!("got {seen:?}"))
    }
}

// [spec:drt:req:divvun.suggest.span.blanks+1/test]
// [spec:drt:req:divvun.suggest.suggestions+2/test]
#[tokio::test]
async fn added_ensures_pre_blank_and_drops_copycohort() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let added_mid = concat!(
            "\"<foo>\"\n",
            "\t\"foo\" N &err ID:1 R:RIGHT:2\n",
            "\"<bar>\"\n",
            "\t\"bar\" N ADDED &err ID:2\n",
        );
        let report = plain_report(added_mid, None).await;
        let suggestion = report
            .errors
            .into_iter()
            .flat_map(|e| e.suggestions)
            .next()
            .unwrap_or_default();

        let reading = crate::modules::cg3::Reading {
            depth: 1,
            base_form: "foo",
            tags: vec!["N", "COPYCOHORT:12:rule", "SUGGEST"],
            removed: false,
            raw_line: "\t\"foo\" N COPYCOHORT:12:rule SUGGEST",
        };
        let parsed = super::proc_subreading(&reading, false);
        vec![suggestion, parsed.ana]
    }
    added_spacing_and_copycohort(step().await)
}
