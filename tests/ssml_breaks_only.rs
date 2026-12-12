#![cfg(all(
    feature = "fs",
    feature = "mod-hfst",
    feature = "mod-cg3",
    feature = "mod-ssml"
))]

use divvun_runtime_test_fixtures as common;

/// Runs each of `inputs` through a pipeline that tokenizes it, and gives
/// the strings of `output`, `tok` or `sentences`.
async fn run(output: &str, inputs: &[&str]) -> Vec<Vec<String>> {
    common::tokenize("Define TOP {hello} ;\n", output, inputs).await
}

// [spec:drt:req:hfst.tokenize.ssml.breaks-only/test]
#[tokio::test(flavor = "multi_thread")]
async fn breaks_alone_end_the_stream_on_a_line() {
    let streams = run(
        "tok",
        &[
            "<speak><break time=\"1s\"/><break strength=\"weak\"/></speak>",
            "<speak><break time=\"1s\"/><s>xyz</s></speak>",
            "<speak><break time=\"1s\"/>hello</speak>",
            "<speak><break strength=\"none\"/></speak>",
            "<speak></speak>",
        ],
    )
    .await;
    assert_eq!(
        streams,
        [
            vec!["<DRT-BREAK:1250>\n".to_string()],
            vec![":xyz\n<DRT-BREAK:1000>\n".to_string()],
            vec!["\"<hello>\"\n\t\"hello\" <W:0.0> <DRT-BREAK-BEFORE:1000>\n".to_string()],
            vec![String::new()],
            vec![String::new()],
        ]
    );
}

// [spec:drt:req:speech.tts.ssml.breaks-only/test]
// [spec:drt:req:cg3.sentences.break-line/test]
// The pause marker is what speech.tts gives one audio value of silence for.
#[tokio::test(flavor = "multi_thread")]
async fn breaks_alone_give_one_pause() {
    let sentences = run(
        "sentences",
        &[
            "<speak><break time=\"1s\"/><break strength=\"weak\"/></speak>",
            "<speak><break time=\"1s\"/><s>xyz</s><break time=\"1s\"/></speak>",
            "<speak><break strength=\"none\"/></speak>",
            "<speak></speak>",
        ],
    )
    .await;
    assert_eq!(
        sentences,
        [
            vec!["\x1FBREAK:1250\x1F"],
            vec!["\x1FBREAK:2000\x1F"],
            vec![],
            vec![],
        ]
    );
}
