use super::*;

// [spec:drt:req:cg3.sentences.break-line/test]
// [spec:drt:sem:cg3.sentences+1/test]
#[test]
fn a_break_line_ends_the_sentence_before_it() -> Result<(), String> {
    fn step() -> Vec<String> {
        let cg3 =
            "\"<a>\"\n\t\"a\" N <DRT-PROSODY-RATE:fast>\n<DRT-BREAK:300>\n\"<b>\"\n\t\"b\" N\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
    }
    the_line_pauses_between(step())
}

fn the_line_pauses_between(sentences: Vec<String>) -> Result<(), String> {
    let want = [
        "\x1FOPTS:pace=1.25;prosody-rate=fast\x1Fa",
        "\x1FBREAK:300\x1F",
        "b",
    ];
    if sentences == want {
        Ok(())
    } else {
        Err(format!("got {sentences:?}, want {want:?}"))
    }
}

// [spec:drt:req:cg3.sentences.break-line/test]
// [spec:drt:sem:cg3.sentences+1/test]
#[test]
fn a_stream_of_break_lines_gives_their_pauses() -> Result<(), String> {
    fn step() -> Vec<Vec<String>> {
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let streams = [
            "<DRT-BREAK:1250>\n",
            "<DRT-BREAK:x>\n",
            "<DRT-BREAK:-1>\n",
            "<DRT-BREAK:5\n",
            "text\n",
            "",
        ];
        (streams.into_iter())
            .map(|cg3| extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers))
            .collect()
    }
    only_a_whole_pause_is_given(step())
}

fn only_a_whole_pause_is_given(sentences: Vec<Vec<String>>) -> Result<(), String> {
    let want: [&[&str]; 6] = [&["\x1FBREAK:1250\x1F"], &[], &[], &[], &[], &[]];
    if sentences == want {
        Ok(())
    } else {
        Err(format!("got {sentences:?}, want {want:?}"))
    }
}
