#![cfg(all(
    feature = "fs",
    feature = "mod-hfst",
    feature = "mod-cg3",
    feature = "mod-ssml"
))]

use divvun_runtime_test_fixtures as common;

use divvun_runtime::modules::PipelineValue;
use futures_util::StreamExt;

const SCRIPT: &str = "Define TOP {hello} ;\n";

/// Runs each of `inputs` through a pipeline that tokenizes it, and gives
/// the strings of `output`, `tok` or `sentences`.
async fn run(output: &str, inputs: &[&str]) -> Vec<Vec<String>> {
    common::tokenize(SCRIPT, output, inputs).await
}

// [spec:drt:req:hfst.tokenize.ssml.breaks-only/test]
#[tokio::test(flavor = "multi_thread")]
async fn breaks_alone_end_the_stream_on_a_line() -> Result<(), String> {
    async fn step() -> Vec<Vec<String>> {
        run(
            "tok",
            &[
                "<speak><break time=\"1s\"/><break strength=\"weak\"/></speak>",
                "<speak><break time=\"1s\"/><s>xyz</s></speak>",
                "<speak><break time=\"1s\"/>hello</speak>",
                "<speak><break strength=\"none\"/></speak>",
                "<speak></speak>",
            ],
        )
        .await
    }
    ends_the_stream_on_a_line(step().await)
}

// [spec:drt:req:speech.tts.ssml.breaks-only/test]
// [spec:drt:req:cg3.sentences.break-line/test]
// The pause marker is what speech.tts gives one audio value of silence for.
#[tokio::test(flavor = "multi_thread")]
async fn breaks_alone_give_one_pause() -> Result<(), String> {
    async fn step() -> Vec<Vec<String>> {
        let (_dir, handle) = common::integration_b::tokenizing(SCRIPT, "sentences").await;
        let mut sentences = Vec::new();
        for document in [
            "<speak><break time=\"1s\"/><break strength=\"weak\"/></speak>",
            "<speak><break time=\"1s\"/><s>xyz</s><break time=\"1s\"/></speak>",
            "<speak><break strength=\"none\"/></speak>",
            "<speak></speak>",
        ] {
            let stream = handle.forward(PipelineValue::String(document.into())).await;
            sentences.push(
                (stream.map(|value| match value.expect("the input runs") {
                    PipelineValue::String(s) => s,
                    other => format!("{other:?}"),
                }))
                .collect()
                .await,
            );
        }
        sentences
    }
    gives_one_pause(step().await)
}

fn ends_the_stream_on_a_line(streams: Vec<Vec<String>>) -> Result<(), String> {
    let [breaks, text, word, none, empty] = streams.as_slice() else {
        return Err(format!("{streams:?}"));
    };
    if breaks != &["<DRT-BREAK:1250>\n"] || text != &[":xyz\n<DRT-BREAK:1000>\n"] {
        return Err(format!("breaks/text: {breaks:?} / {text:?}"));
    }
    if word != &["\"<hello>\"\n\t\"hello\" <W:0.0> <DRT-BREAK-BEFORE:1000>\n"] {
        return Err(format!("word: {word:?}"));
    }
    if none != &[""] || empty != &[""] {
        return Err(format!("none/empty: {none:?} / {empty:?}"));
    }
    Ok(())
}

fn gives_one_pause(sentences: Vec<Vec<String>>) -> Result<(), String> {
    let want: [&[&str]; 4] = [&["\x1FBREAK:1250\x1F"], &["\x1FBREAK:2000\x1F"], &[], &[]];
    if sentences == want {
        Ok(())
    } else {
        Err(format!("{sentences:?}"))
    }
}
