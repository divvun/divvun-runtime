use super::*;

// [spec:drt:req:cg3.sentences.rate/test]
#[test]
fn a_signed_percentage_changes_the_pace() {
    for (rate, multiplier) in [
        ("+10%", 1.1),
        ("-10%", 0.9),
        ("+0%", 1.0),
        ("-0%", 1.0),
        ("-50%", 0.5),
        ("+100%", 2.0),
        ("-99.5%", 0.005),
    ] {
        let found = rate_to_pace_multiplier(rate).unwrap_or_else(|| panic!("{rate}"));
        assert!((found - multiplier).abs() < 1e-6, "{rate}: {found}");
    }
}

// [spec:drt:req:cg3.sentences.rate/test]
#[test]
fn an_unsigned_percentage_is_the_pace_multiplier() {
    for (rate, multiplier) in [("200%", 2.0), ("50%", 0.5), ("100%", 1.0), ("10%", 0.1)] {
        let found = rate_to_pace_multiplier(rate).unwrap_or_else(|| panic!("{rate}"));
        assert!((found - multiplier).abs() < 1e-6, "{rate}: {found}");
    }
}

// [spec:drt:req:cg3.sentences.rate/test]
#[test]
fn a_rate_of_no_positive_pace_is_ignored() {
    for rate in [
        "-100%", "-150%", "0%", "inf%", "+inf%", "NaN%", "%", "10", "+10", "fastest",
    ] {
        assert_eq!(rate_to_pace_multiplier(rate), None, "{rate}");
    }
}

// [spec:drt:req:cg3.sentences.rate/test]
#[test]
fn a_sentence_takes_its_signed_rate_as_pace() {
    let breakers = crate::modules::cg3_util::default_sentence_breakers();
    for (encoded, pace, rate) in [
        ("+10%25", "1.1", "+10%"),
        ("-10%25", "0.9", "-10%"),
        ("200%25", "2", "200%"),
    ] {
        let cg3 = format!("\"<a>\"\n\t\"a\" N <DRT-PROSODY-RATE:{encoded}>\n");
        let sentences = extract_sentences(&cg3, SentenceMode::SurfaceForm, &breakers);
        assert_eq!(
            sentences,
            [format!("\x1FOPTS:pace={pace};prosody-rate={rate}\x1Fa")],
            "{rate}"
        );
    }
    let cg3 = "\"<a>\"\n\t\"a\" N <DRT-PROSODY-RATE:-100%25>\n";
    let sentences = extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers);
    assert_eq!(sentences, ["\x1FOPTS:prosody-rate=-100%\x1Fa"]);
}
