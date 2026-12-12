use super::*;

fn near(found: &[Option<f32>], want: &[(&str, f32)]) -> Result<(), String> {
    if found.len() != want.len() {
        return Err(format!(
            "{} multipliers for {} rates",
            found.len(),
            want.len()
        ));
    }
    for (found, (rate, multiplier)) in found.iter().zip(want) {
        if !found.is_some_and(|found| (found - multiplier).abs() < 1e-6) {
            return Err(format!("{rate}: {found:?}"));
        }
    }
    Ok(())
}

// [spec:drt:req:cg3.sentences.rate/test]
#[test]
fn a_signed_percentage_changes_the_pace() -> Result<(), String> {
    fn step() -> Vec<Option<f32>> {
        let rates = ["+10%", "-10%", "+0%", "-0%", "-50%", "+100%", "-99.5%"];
        let mut found = Vec::new();
        for rate in rates {
            found.push(rate_to_pace_multiplier(rate));
        }
        found
    }
    changed_by_the_percentage(step())
}

fn changed_by_the_percentage(found: Vec<Option<f32>>) -> Result<(), String> {
    let want = [
        ("+10%", 1.1),
        ("-10%", 0.9),
        ("+0%", 1.0),
        ("-0%", 1.0),
        ("-50%", 0.5),
        ("+100%", 2.0),
        ("-99.5%", 0.005),
    ];
    near(&found, &want)?;
    Ok(())
}

// [spec:drt:req:cg3.sentences.rate/test]
#[test]
fn an_unsigned_percentage_is_the_pace_multiplier() -> Result<(), String> {
    fn step() -> Vec<Option<f32>> {
        let rates = ["200%", "50%", "100%", "10%"];
        let mut found = Vec::new();
        for rate in rates {
            found.push(rate_to_pace_multiplier(rate));
        }
        found
    }
    the_percentage_is_the_multiplier(step())
}

fn the_percentage_is_the_multiplier(found: Vec<Option<f32>>) -> Result<(), String> {
    near(
        &found,
        &[("200%", 2.0), ("50%", 0.5), ("100%", 1.0), ("10%", 0.1)],
    )?;
    Ok(())
}

// [spec:drt:req:cg3.sentences.rate/test]
#[test]
fn a_rate_of_no_positive_pace_is_ignored() -> Result<(), String> {
    fn step() -> Vec<Option<f32>> {
        let rates = [
            "-100%", "-150%", "0%", "inf%", "+inf%", "NaN%", "%", "10", "+10", "fastest",
        ];
        let mut found = Vec::new();
        for rate in rates {
            found.push(rate_to_pace_multiplier(rate));
        }
        found
    }
    none_give_a_pace(step())
}

fn none_give_a_pace(found: Vec<Option<f32>>) -> Result<(), String> {
    if found.len() == 10 && found.iter().all(Option::is_none) {
        Ok(())
    } else {
        Err(format!("got {found:?}, not 10 rates with no pace"))
    }
}

// [spec:drt:req:cg3.sentences.rate/test]
#[test]
fn a_sentence_takes_its_signed_rate_as_pace() -> Result<(), String> {
    fn step() -> Vec<(Vec<String>, Option<f32>)> {
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let rates = [
            ("+10%25", "+10%"),
            ("-10%25", "-10%"),
            ("200%25", "200%"),
            ("-100%25", "-100%"),
        ];
        (rates.into_iter())
            .map(|(encoded, rate)| {
                let cg3 = format!("\"<a>\"\n\t\"a\" N <DRT-PROSODY-RATE:{encoded}>\n");
                let sentences = extract_sentences(&cg3, SentenceMode::SurfaceForm, &breakers);
                (sentences, rate_to_pace_multiplier(rate))
            })
            .collect()
    }
    the_pace_is_the_rate_multiplier(step())
}

fn the_pace_is_the_rate_multiplier(seen: Vec<(Vec<String>, Option<f32>)>) -> Result<(), String> {
    let want = [
        ("\x1FOPTS:pace=1.1;prosody-rate=+10%\x1Fa", Some(1.1)),
        ("\x1FOPTS:pace=0.9;prosody-rate=-10%\x1Fa", Some(0.9)),
        ("\x1FOPTS:pace=2;prosody-rate=200%\x1Fa", Some(2.0)),
        ("\x1FOPTS:prosody-rate=-100%\x1Fa", None),
    ];
    if seen.len() != want.len() {
        return Err(format!("{} streams read, not {}", seen.len(), want.len()));
    }
    for ((sentences, found), (sentence, multiplier)) in seen.iter().zip(want) {
        let paced = match (found, multiplier) {
            (Some(found), Some(multiplier)) => (found - multiplier).abs() < 1e-6,
            (found, multiplier) => found.is_none() && multiplier.is_none(),
        };
        if sentences != &[sentence] || !paced {
            return Err(format!(
                "{sentences:?} at {found:?}, want {sentence:?} at {multiplier:?}"
            ));
        }
    }
    Ok(())
}
