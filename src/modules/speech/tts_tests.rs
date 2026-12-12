use super::*;

/// What `parse_opts_prefix` gave: the pace, and the text after the prefix.
struct Opts {
    pace: f32,
    text: String,
}

impl Opts {
    fn of((pace, text): (f32, &str)) -> Opts {
        Opts {
            pace,
            text: text.to_string(),
        }
    }
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn sentinel_round_trip() -> Result<(), String> {
    fn step() -> Vec<Option<u32>> {
        Vec::from([
            parse_break_sentinel("\x1FBREAK:500\x1F"),
            parse_break_sentinel("\x1FBREAK:0\x1F"),
            parse_break_sentinel("\x1FBREAK:1500\x1F"),
        ])
    }
    fn assert(ms: Vec<Option<u32>>) -> Result<(), String> {
        if ms == [Some(500), Some(0), Some(1500)] {
            Ok(())
        } else {
            Err(format!("read {ms:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn sentinel_rejects_non_matches() -> Result<(), String> {
    fn step() -> Vec<Option<u32>> {
        Vec::from([
            parse_break_sentinel("hello"),
            parse_break_sentinel("BREAK:500"),
            parse_break_sentinel("\x1FBREAK:abc\x1F"),
            parse_break_sentinel("\x1FBREAK:500"),
            parse_break_sentinel("BREAK:500\x1F"),
        ])
    }
    fn assert(ms: Vec<Option<u32>>) -> Result<(), String> {
        if ms.iter().all(Option::is_none) {
            Ok(())
        } else {
            Err(format!("read {ms:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn silence_sample_count() -> Result<(), String> {
    fn step() -> Vec<usize> {
        [500, 0, 1000]
            .into_iter()
            .map(|ms| silence_samples(ms).len())
            .collect()
    }
    // SAMPLE_RATE is a const u32 — half a second of silence is half that many
    // samples.
    fn assert(samples: Vec<usize>) -> Result<(), String> {
        let rate = SAMPLE_RATE as usize;
        if samples == [rate / 2, 0, rate] {
            Ok(())
        } else {
            Err(format!("{samples:?} samples at {rate} a second"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn opts_prefix_extracted() -> Result<(), String> {
    fn step() -> Opts {
        Opts::of(parse_opts_prefix("\x1FOPTS:pace=1.25\x1FHello world.", 1.0))
    }
    fn assert(Opts { pace, text }: Opts) -> Result<(), String> {
        if pace == 1.25 && text == "Hello world." {
            Ok(())
        } else {
            Err(format!("pace {pace}, text {text:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn opts_prefix_absent_passes_through() -> Result<(), String> {
    fn step() -> Opts {
        Opts::of(parse_opts_prefix("Hello world.", 1.5))
    }
    fn assert(Opts { pace, text }: Opts) -> Result<(), String> {
        if pace == 1.5 && text == "Hello world." {
            Ok(())
        } else {
            Err(format!("pace {pace}, text {text:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn opts_prefix_unknown_keys_ignored() -> Result<(), String> {
    fn step() -> Opts {
        Opts::of(parse_opts_prefix(
            "\x1FOPTS:pace=2.0;unknown=foo\x1Fhi",
            1.0,
        ))
    }
    fn assert(Opts { pace, text }: Opts) -> Result<(), String> {
        if pace == 2.0 && text == "hi" {
            Ok(())
        } else {
            Err(format!("pace {pace}, text {text:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn opts_prefix_malformed_passes_through() -> Result<(), String> {
    fn step() -> Opts {
        // Missing closing \x1F → treat as plain text.
        Opts::of(parse_opts_prefix("\x1FOPTS:pace=2.0 no closer", 1.5))
    }
    fn assert(Opts { pace, text }: Opts) -> Result<(), String> {
        if pace == 1.5 && text == "\x1FOPTS:pace=2.0 no closer" {
            Ok(())
        } else {
            Err(format!("pace {pace}, text {text:?}"))
        }
    }
    assert(step())
}
