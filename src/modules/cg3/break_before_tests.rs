use super::*;

fn sentences(cg3: &str) -> Vec<String> {
    let breakers = crate::modules::cg3_util::default_sentence_breakers();
    extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn break_before_ends_the_sentence_before_it() {
    let cg3 = "\"<a>\"\n\t\"a\" N\n\"<b>\"\n\t\"b\" N <DRT-BREAK-BEFORE:300>\n\"<c>\"\n\t\"c\" N\n";

    assert_eq!(sentences(cg3), ["a", "\x1FBREAK:300\x1F", "b c"]);
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn break_before_is_not_an_option() {
    let cg3 = "\"<a>\"\n\t\"a\" N <DRT-PROSODY-RATE:fast> <DRT-BREAK-BEFORE:300> <DRT-BREAK-AFTER:200>\n\"<b>\"\n\t\"b\" N\n";

    assert_eq!(
        sentences(cg3),
        [
            "\x1FBREAK:300\x1F",
            "\x1FOPTS:pace=1.25;prosody-rate=fast\x1Fa",
            "\x1FBREAK:200\x1F",
            "b"
        ]
    );
}
