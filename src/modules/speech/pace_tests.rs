use super::*;

// [spec:drt:req:speech.tts-pace/test]
#[test]
fn an_ssml_rate_multiplies_the_run_pace() {
    for (sentence, pace) in [
        ("\x1FOPTS:pace=1.25;prosody-rate=fast\x1Fhi", 2.5),
        ("\x1FOPTS:pace=0.5\x1Fhi", 1.0),
        ("\x1FOPTS:pace=fast\x1Fhi", 2.0),
        ("\x1FOPTS:emphasis=strong\x1Fhi", 2.0),
        ("hi", 2.0),
    ] {
        assert_eq!(
            parse_opts_prefix(sentence, 2.0),
            (pace, "hi"),
            "{sentence:?}"
        );
    }
}
