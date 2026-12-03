use super::*;

fn sentences(cg3: &str) -> Vec<String> {
    let breakers = crate::modules::cg3_util::default_sentence_breakers();
    extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
}

// [spec:drt:req:cg3.sentences.break-line/test]
// [spec:drt:sem:cg3.sentences+1/test]
#[test]
fn a_break_line_ends_the_sentence_before_it() {
    let cg3 = "\"<a>\"\n\t\"a\" N <DRT-PROSODY-RATE:fast>\n<DRT-BREAK:300>\n\"<b>\"\n\t\"b\" N\n";

    assert_eq!(
        sentences(cg3),
        [
            "\x1FOPTS:pace=1.25;prosody-rate=fast\x1Fa",
            "\x1FBREAK:300\x1F",
            "b"
        ]
    );
}

// [spec:drt:req:cg3.sentences.break-line/test]
// [spec:drt:sem:cg3.sentences+1/test]
#[test]
fn a_stream_of_break_lines_gives_their_pauses() {
    let cg3 = "<DRT-BREAK:1250>\n";
    assert_eq!(sentences(cg3), ["\x1FBREAK:1250\x1F"]);

    for text in [
        "<DRT-BREAK:x>\n",
        "<DRT-BREAK:-1>\n",
        "<DRT-BREAK:5\n",
        "text\n",
        "",
    ] {
        assert!(sentences(text).is_empty(), "{text:?}");
    }
}
