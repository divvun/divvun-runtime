use super::*;

fn cohorts<'a>(output: &'a Output<'a>) -> Vec<Cohort<'a>> {
    (output.iter().filter_map(Result::ok))
        .filter_map(|block| match block {
            Block::Cohort(cohort) => Some(cohort),
            Block::Escaped(..) | Block::StreamCmd(..) | Block::Text(..) => None,
        })
        .collect()
}

fn same(seen: Vec<Vec<String>>, want: [&[&str]; 2]) -> Result<(), String> {
    if seen == want {
        Ok(())
    } else {
        Err(format!("got {seen:?}, want {want:?}"))
    }
}

// [spec:drt:req:cg3.phon-tag/test]
#[test]
fn a_bare_phon_tag_gives_the_word_form() -> Result<(), String> {
    fn step() -> Vec<Vec<String>> {
        let cg3 = "\"<viessu>\"\n\t\"viessu\" N \"phon\n\"<.>\"\n\t\".\" CLB\n";
        let output = Output::new(cg3);
        let texts = (cohorts(&output).iter())
            .map(|cohort| cohort_text(cohort, SentenceMode::PhonologicalForm).to_string())
            .collect();
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let sentences = extract_sentences(cg3, SentenceMode::PhonologicalForm, &breakers);
        vec![texts, sentences]
    }
    the_word_form_is_read(step())
}

fn the_word_form_is_read(seen: Vec<Vec<String>>) -> Result<(), String> {
    same(seen, [&["viessu", "."], &["viessu ."]])?;
    Ok(())
}

// [spec:drt:req:cg3.phon-tag/test]
#[test]
fn an_unreadable_phon_tag_is_passed_over() -> Result<(), String> {
    fn step() -> Vec<Vec<String>> {
        let cg3 = "\"<viessu>\"\n\t\"viessu\" N á\"phon \"vieˈssu\"phon\n\"<.>\"\n\t\".\" CLB\n";
        let output = Output::new(cg3);
        let texts = (cohorts(&output).iter())
            .map(|cohort| cohort_text(cohort, SentenceMode::PhonologicalForm).to_string())
            .collect();
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        let sentences = extract_sentences(cg3, SentenceMode::PhonologicalForm, &breakers);
        vec![texts, sentences]
    }
    the_next_phon_tag_is_read(step())
}

fn the_next_phon_tag_is_read(seen: Vec<Vec<String>>) -> Result<(), String> {
    same(seen, [&["vieˈssu", "."], &["vieˈssu ."]])?;
    Ok(())
}
