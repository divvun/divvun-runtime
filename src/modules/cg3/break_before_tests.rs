use super::*;

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn break_before_ends_the_sentence_before_it() -> Result<(), String> {
    fn step() -> Vec<String> {
        let cg3 =
            "\"<a>\"\n\t\"a\" N\n\"<b>\"\n\t\"b\" N <DRT-BREAK-BEFORE:300>\n\"<c>\"\n\t\"c\" N\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
    }
    the_pause_comes_between(step())
}

fn the_pause_comes_between(sentences: Vec<String>) -> Result<(), String> {
    let want = ["a", "\x1FBREAK:300\x1F", "b c"];
    if sentences == want {
        Ok(())
    } else {
        Err(format!("got {sentences:?}, want {want:?}"))
    }
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn break_before_is_not_an_option() -> Result<(), String> {
    fn step() -> Vec<String> {
        let cg3 = "\"<a>\"\n\t\"a\" N <DRT-PROSODY-RATE:fast> <DRT-BREAK-BEFORE:300> <DRT-BREAK-AFTER:200>\n\"<b>\"\n\t\"b\" N\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
    }
    both_pauses_and_only_the_rate(step())
}

fn both_pauses_and_only_the_rate(sentences: Vec<String>) -> Result<(), String> {
    let want = [
        "\x1FBREAK:300\x1F",
        "\x1FOPTS:pace=1.25;prosody-rate=fast\x1Fa",
        "\x1FBREAK:200\x1F",
        "b",
    ];
    if sentences == want {
        Ok(())
    } else {
        Err(format!("got {sentences:?}, want {want:?}"))
    }
}
