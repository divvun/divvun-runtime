#![cfg(all(
    feature = "fs",
    feature = "mod-hfst",
    feature = "mod-cg3",
    feature = "mod-ssml"
))]

use divvun_runtime_test_fixtures as common;

use divvun_runtime::modules::PipelineValue;
use futures_util::StreamExt;

const SCRIPT: &str = "Define TOP [ {hello} | {world} ] ;\n";

/// Runs `input` through a pipeline that tokenizes it, and gives the strings
/// of `output`, `tok` or `sentences`.
async fn run(output: &str, input: &str) -> Vec<String> {
    common::tokenize(SCRIPT, output, &[input]).await.remove(0)
}

const BREAK_1S: &str = "\x1FBREAK:1000\x1F";

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
#[tokio::test(flavor = "multi_thread")]
async fn leading_break_tags_the_first_cohort() -> Result<(), String> {
    async fn step() -> Vec<String> {
        run("tok", "<speak><break time=\"1s\"/>hello world</speak>").await
    }
    tags_the_first_cohort(step().await)
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
#[tokio::test(flavor = "multi_thread")]
async fn sentences_pause_before_a_leading_break() -> Result<(), String> {
    async fn step() -> Vec<String> {
        run(
            "sentences",
            "<speak><break time=\"1s\"/>hello world</speak>",
        )
        .await
    }
    pauses_before_hello_world(step().await)
}

// [spec:drt:req:hfst.tokenize.ssml+1/test]
// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
#[tokio::test(flavor = "multi_thread")]
async fn leading_break_stays_before_later_breaks() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let (_dir, handle) = common::integration_b::tokenizing(SCRIPT, "sentences").await;
        let document = "<speak><break time=\"1s\"/>hello<break time=\"250ms\"/>world</speak>";
        let stream = handle.forward(PipelineValue::String(document.into())).await;
        (stream.map(|value| match value.expect("the input runs") {
            PipelineValue::String(s) => s,
            other => format!("{other:?}"),
        }))
        .collect()
        .await
    }
    keeps_the_breaks_in_order(step().await)
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
// [spec:drt:req:hfst.tokenize.ssml.sub/test]
#[tokio::test(flavor = "multi_thread")]
async fn leading_break_before_a_sub_alias() -> Result<(), String> {
    async fn step() -> Vec<String> {
        run(
            "sentences",
            "<speak><break time=\"1s\"/><sub alias=\"hello\">hi</sub> world</speak>",
        )
        .await
    }
    pauses_before_hello_world(step().await)
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
// The tokenizer knows no word in `xyz`, so its run gives a text line and no
// cohort: the pause waits for `hello`'s.
#[tokio::test(flavor = "multi_thread")]
async fn leading_break_waits_for_a_cohort() -> Result<(), String> {
    async fn step() -> Vec<String> {
        run(
            "sentences",
            "<speak><break time=\"1s\"/><s>xyz</s><s>hello</s><break time=\"1s\"/></speak>",
        )
        .await
    }
    waits_for_hello_cohort(step().await)
}

fn tags_the_first_cohort(stream: Vec<String>) -> Result<(), String> {
    let [cohort] = stream.as_slice() else {
        return Err(format!("{stream:?}"));
    };
    let expected = "\"<hello>\"\n\t\"hello\" <W:0.0> <DRT-BREAK-BEFORE:1000>\n: \n\"<world>\"\n\t\"world\" <W:0.0>\n";
    if cohort == expected {
        Ok(())
    } else {
        Err(format!("first cohort stream was {cohort:?}"))
    }
}

fn pauses_before_hello_world(sentences: Vec<String>) -> Result<(), String> {
    let [pause, text] = sentences.as_slice() else {
        return Err(format!("{sentences:?}"));
    };
    if pause != BREAK_1S || text != "hello world" {
        return Err(format!(
            "expected pause then hello world, got {sentences:?}"
        ));
    }
    Ok(())
}

fn waits_for_hello_cohort(sentences: Vec<String>) -> Result<(), String> {
    let [before, word, after] = sentences.as_slice() else {
        return Err(format!("{sentences:?}"));
    };
    if before != BREAK_1S || word != "hello" || after != BREAK_1S {
        return Err(format!("expected break-hello-break, got {sentences:?}"));
    }
    Ok(())
}

fn keeps_the_breaks_in_order(sentences: Vec<String>) -> Result<(), String> {
    if sentences == [BREAK_1S, "hello", "\x1FBREAK:250\x1F", "world"] {
        Ok(())
    } else {
        Err(format!("{sentences:?}"))
    }
}
