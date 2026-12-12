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
async fn leading_break_tags_the_first_cohort() {
    let stream = run("tok", "<speak><break time=\"1s\"/>hello world</speak>").await;
    assert_eq!(
        stream,
        [
            "\"<hello>\"\n\t\"hello\" <W:0.0> <DRT-BREAK-BEFORE:1000>\n: \n\"<world>\"\n\t\"world\" <W:0.0>\n"
        ]
    );
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
#[tokio::test(flavor = "multi_thread")]
async fn sentences_pause_before_a_leading_break() {
    let sentences = run(
        "sentences",
        "<speak><break time=\"1s\"/>hello world</speak>",
    )
    .await;
    assert_eq!(sentences, [BREAK_1S, "hello world"]);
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
async fn leading_break_before_a_sub_alias() {
    let sentences = run(
        "sentences",
        "<speak><break time=\"1s\"/><sub alias=\"hello\">hi</sub> world</speak>",
    )
    .await;
    assert_eq!(sentences, [BREAK_1S, "hello world"]);
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
// The tokenizer knows no word in `xyz`, so its run gives a text line and no
// cohort: the pause waits for `hello`'s.
#[tokio::test(flavor = "multi_thread")]
async fn leading_break_waits_for_a_cohort() {
    let sentences = run(
        "sentences",
        "<speak><break time=\"1s\"/><s>xyz</s><s>hello</s><break time=\"1s\"/></speak>",
    )
    .await;
    assert_eq!(sentences, [BREAK_1S, "hello", BREAK_1S]);
}

fn keeps_the_breaks_in_order(sentences: Vec<String>) -> Result<(), String> {
    if sentences == [BREAK_1S, "hello", "\x1FBREAK:250\x1F", "world"] {
        Ok(())
    } else {
        Err(format!("{sentences:?}"))
    }
}
