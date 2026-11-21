use super::*;

// [spec:drt:req:cg3.phon-tag/test]
#[test]
fn a_bare_phon_tag_gives_the_word_form() {
    let cg3 = "\"<viessu>\"\n\t\"viessu\" N \"phon\n\"<.>\"\n\t\".\" CLB\n";
    let breakers = crate::modules::cg3_util::default_sentence_breakers();
    let sentences = extract_sentences(cg3, SentenceMode::PhonologicalForm, &breakers);
    assert_eq!(sentences, ["viessu ."]);
}

// [spec:drt:req:cg3.phon-tag/test]
#[test]
fn an_unreadable_phon_tag_is_passed_over() {
    let cg3 = "\"<viessu>\"\n\t\"viessu\" N á\"phon \"vieˈssu\"phon\n\"<.>\"\n\t\".\" CLB\n";
    let breakers = crate::modules::cg3_util::default_sentence_breakers();
    let sentences = extract_sentences(cg3, SentenceMode::PhonologicalForm, &breakers);
    assert_eq!(sentences, ["vieˈssu ."]);
}
