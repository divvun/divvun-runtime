use super::*;

/// One cohort, `a`, with one reading.
const ONE_COHORT: &str = "\"<a>\"\n\t\"a\" N <W:0.0>\n";

/// The attributes of the first `<break>` in `ssml`.
fn parse_break(ssml: &str) -> ssml_parser::elements::BreakAttributes {
    use ssml_parser::ParserEvent;
    use ssml_parser::elements::ParsedElement;
    let parsed = ssml_parser::parse_ssml(ssml).expect("parse");
    for ev in parsed.event_iter() {
        if let ParserEvent::Empty(ParsedElement::Break(attrs)) = ev {
            return attrs;
        }
    }
    panic!("no <break> in {ssml:?}");
}

/// The lines of `out` that `want` lacks, each as a line it should have.
fn missing<'a>(out: &str, want: &[&'a str]) -> Vec<&'a str> {
    (want.iter().copied())
        .filter(|line| !out.contains(line))
        .collect()
}

// [spec:drt:req:hfst.tokenize.ssml.break/test]
#[test]
fn inject_into_last_cohort_only() -> Result<(), String> {
    fn step() -> String {
        let frag = "\"<Hello>\"\n\t\"Hello\" N <W:0.0>\n\"<world>\"\n\t\"world\" N <W:0.0>\n";
        inject_break_after_tag(frag, 500)
    }
    fn assert(out: String) -> Result<(), String> {
        let want = [
            // The first cohort is untouched.
            "\t\"Hello\" N <W:0.0>\n",
            "\t\"world\" N <W:0.0> <DRT-BREAK-AFTER:500>\n",
        ];
        match missing(&out, &want)[..] {
            [] => Ok(()),
            ref lacking => Err(format!("{out:?} lacks {lacking:?}")),
        }
    }
    assert(step())
}

// [spec:drt:req:hfst.tokenize.ssml.break/test]
#[test]
fn inject_with_multiple_readings() -> Result<(), String> {
    fn step() -> String {
        inject_break_after_tag("\"<x>\"\n\t\"x\" N <W:0.0>\n\t\"x\" V <W:0.5>\n", 250)
    }
    fn assert(out: String) -> Result<(), String> {
        let want = [
            "\t\"x\" N <W:0.0> <DRT-BREAK-AFTER:250>\n",
            "\t\"x\" V <W:0.5> <DRT-BREAK-AFTER:250>\n",
        ];
        match missing(&out, &want)[..] {
            [] => Ok(()),
            ref lacking => Err(format!("{out:?} lacks {lacking:?}")),
        }
    }
    assert(step())
}

// [spec:drt:req:hfst.tokenize.ssml.break/test]
#[test]
fn inject_into_empty_fragment_is_passthrough() -> Result<(), String> {
    fn step() -> String {
        inject_break_after_tag("", 500)
    }
    fn assert(out: String) -> Result<(), String> {
        if out.is_empty() {
            Ok(())
        } else {
            Err(format!("gave {out:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:hfst.tokenize.ssml.break/test]
#[test]
fn break_ms_time_only() -> Result<(), String> {
    fn step() -> u32 {
        break_ms(&parse_break("<speak><break time=\"500ms\"/></speak>"))
    }
    fn assert(ms: u32) -> Result<(), String> {
        if ms == 500 {
            Ok(())
        } else {
            Err(format!("{ms} ms"))
        }
    }
    assert(step())
}

// [spec:drt:req:hfst.tokenize.ssml.break/test]
#[test]
fn break_ms_time_fractional_seconds() -> Result<(), String> {
    fn step() -> u32 {
        break_ms(&parse_break("<speak><break time=\"1.5s\"/></speak>"))
    }
    fn assert(ms: u32) -> Result<(), String> {
        if ms == 1500 {
            Ok(())
        } else {
            Err(format!("{ms} ms"))
        }
    }
    assert(step())
}

// [spec:drt:req:hfst.tokenize.ssml.break/test]
#[test]
fn break_ms_strength_only() -> Result<(), String> {
    fn step() -> Vec<u32> {
        ["none", "x-weak", "weak", "medium", "strong", "x-strong"]
            .iter()
            .map(|strength| {
                let ssml = format!("<speak><break strength=\"{strength}\"/></speak>");
                break_ms(&parse_break(&ssml))
            })
            .collect()
    }
    fn assert(ms: Vec<u32>) -> Result<(), String> {
        if ms == [0, 100, 250, 500, 1000, 1500] {
            Ok(())
        } else {
            Err(format!("from none to x-strong, {ms:?} ms"))
        }
    }
    assert(step())
}

// [spec:drt:req:hfst.tokenize.ssml.break/test]
#[test]
fn break_ms_no_attrs_is_medium_default() -> Result<(), String> {
    fn step() -> u32 {
        break_ms(&parse_break("<speak><break/></speak>"))
    }
    fn assert(ms: u32) -> Result<(), String> {
        if ms == 500 {
            Ok(())
        } else {
            Err(format!("{ms} ms"))
        }
    }
    assert(step())
}

// [spec:drt:req:hfst.tokenize.ssml.break/test]
#[test]
fn break_ms_time_wins_over_strength() -> Result<(), String> {
    fn step() -> u32 {
        break_ms(&parse_break(
            "<speak><break time=\"2s\" strength=\"weak\"/></speak>",
        ))
    }
    fn assert(ms: u32) -> Result<(), String> {
        if ms == 2000 {
            Ok(())
        } else {
            Err(format!("{ms} ms"))
        }
    }
    assert(step())
}

// [spec:drt:req:hfst.tokenize.ssml.tags/test]
#[test]
fn inject_opts_prosody_rate() -> Result<(), String> {
    fn step() -> String {
        let frag = "\"<a>\"\n\t\"a\" N <W:0.0>\n\"<b>\"\n\t\"b\" N <W:0.0>\n";
        let frame = SsmlFrame {
            prosody_rate: Some("fast".to_string()),
            ..Default::default()
        };
        inject_opts_tags(frag, &frame)
    }
    fn assert(out: String) -> Result<(), String> {
        let want = [
            "\t\"a\" N <W:0.0> <DRT-PROSODY-RATE:fast>\n",
            "\t\"b\" N <W:0.0> <DRT-PROSODY-RATE:fast>\n",
            // The cohort header is untouched.
            "\"<a>\"\n",
        ];
        match missing(&out, &want)[..] {
            [] => Ok(()),
            ref lacking => Err(format!("{out:?} lacks {lacking:?}")),
        }
    }
    assert(step())
}

// [spec:drt:req:hfst.tokenize.ssml.tags/test]
#[test]
fn inject_opts_multiple_attrs() -> Result<(), String> {
    fn step() -> String {
        let frame = SsmlFrame {
            prosody_rate: Some("fast".to_string()),
            prosody_pitch: Some("high".to_string()),
            voice_gender: Some("female".to_string()),
            voice_age: Some(30),
            emphasis: Some("strong".to_string()),
            ..Default::default()
        };
        inject_opts_tags(ONE_COHORT, &frame)
    }
    fn assert(out: String) -> Result<(), String> {
        let want = [
            "<DRT-PROSODY-RATE:fast>",
            "<DRT-PROSODY-PITCH:high>",
            "<DRT-VOICE-GENDER:female>",
            "<DRT-VOICE-AGE:30>",
            "<DRT-EMPHASIS:strong>",
        ];
        match missing(&out, &want)[..] {
            [] => Ok(()),
            ref lacking => Err(format!("{out:?} lacks {lacking:?}")),
        }
    }
    assert(step())
}

// [spec:drt:req:hfst.tokenize.ssml.tags/test]
#[test]
fn inject_opts_no_overrides_is_passthrough() -> Result<(), String> {
    fn step() -> String {
        inject_opts_tags(ONE_COHORT, &SsmlFrame::default())
    }
    fn assert(out: String) -> Result<(), String> {
        if out == ONE_COHORT {
            Ok(())
        } else {
            Err(format!("gave {out:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:hfst.tokenize.ssml.escape/test]
#[test]
fn encode_tag_value_passthrough_simple() -> Result<(), String> {
    fn step() -> Vec<String> {
        // `Alice,Bob` has no percent sign, so needs no encoding.
        ["fast", "+20Hz", "200", "Alice,Bob"]
            .into_iter()
            .map(|value| encode_tag_value(value).into_owned())
            .collect()
    }
    fn assert(encoded: Vec<String>) -> Result<(), String> {
        if encoded == ["fast", "+20Hz", "200", "Alice,Bob"] {
            Ok(())
        } else {
            Err(format!("encoded as {encoded:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:hfst.tokenize.ssml.escape/test]
#[test]
fn encode_tag_value_escapes_problematic() -> Result<(), String> {
    fn step() -> Vec<String> {
        [
            // Spaces in contour expressions.
            "(0%,+20Hz) (50%,+30Hz)",
            // Angle brackets must not break CG3 tag tokenisation.
            "a<b>c",
            "a\tb",
            // Percent itself must round-trip.
            "200%",
        ]
        .into_iter()
        .map(|value| encode_tag_value(value).into_owned())
        .collect()
    }
    fn assert(encoded: Vec<String>) -> Result<(), String> {
        let want = [
            "(0%25,+20Hz)%20(50%25,+30Hz)",
            "a%3Cb%3Ec",
            "a%09b",
            "200%25",
        ];
        if encoded == want {
            Ok(())
        } else {
            Err(format!("encoded as {encoded:?}, not {want:?}"))
        }
    }
    assert(step())
}
