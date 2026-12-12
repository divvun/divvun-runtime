use super::*;

fn rate_times_run_pace(read: Vec<String>) -> Result<(), String> {
    let want = [
        "2.5 \"hi\"",
        "1.0 \"hi\"",
        "2.0 \"hi\"",
        "2.0 \"hi\"",
        "2.0 \"hi\"",
    ];
    if read == want {
        Ok(())
    } else {
        Err(format!("read {read:?}, not {want:?}"))
    }
}

// [spec:drt:req:speech.tts-pace/test]
#[test]
fn an_ssml_rate_multiplies_the_run_pace() -> Result<(), String> {
    /// The pace and the text each sentence reads as at a run pace of 2.
    fn step() -> Vec<String> {
        [
            "\x1FOPTS:pace=1.25;prosody-rate=fast\x1Fhi",
            "\x1FOPTS:pace=0.5\x1Fhi",
            "\x1FOPTS:pace=fast\x1Fhi",
            "\x1FOPTS:emphasis=strong\x1Fhi",
            "hi",
        ]
        .into_iter()
        .map(|sentence| {
            let (pace, text) = parse_opts_prefix(sentence, 2.0);
            format!("{pace:?} {text:?}")
        })
        .collect()
    }
    rate_times_run_pace(step())
}
