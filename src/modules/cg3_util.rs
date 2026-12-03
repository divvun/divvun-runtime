use std::collections::HashSet;

use crate::modules::cg3;

// [spec:drt:sem:cg3.sentences+1]
pub fn default_sentence_breakers() -> HashSet<String> {
    [".", "!", "?"].iter().map(|s| s.to_string()).collect()
}

// [spec:drt:sem:cg3.sentences+1]
pub fn is_sentence_boundary(cohort: &cg3::Cohort<'_>, breakers: &HashSet<String>) -> bool {
    if !breakers.contains(cohort.word_form) {
        return false;
    }
    cohort.kept().any(|r| r.tags.iter().any(|t| *t == "CLB"))
}

// [spec:drt:req:cg3.phon-tag]
/// The text between the quotes of a `"text"phon` tag, or `None` for any other
/// tag, among them one that ends in `"phon` with no opening quote before it.
pub fn phon_text(tag: &str) -> Option<&str> {
    tag.strip_suffix("\"phon")?.strip_prefix('"')
}

#[cfg(test)]
mod tests {
    use super::*;

    // [spec:drt:req:cg3.phon-tag/test]
    #[test]
    fn phon_text_reads_only_a_quoted_phon_tag() {
        assert_eq!(phon_text("\"viessu\"phon"), Some("viessu"));
        assert_eq!(phon_text("\"\"phon"), Some(""));
        assert_eq!(phon_text("\"phon"), None);
        assert_eq!(phon_text("á\"phon"), None);
        assert_eq!(phon_text("\"viessu\"oldlemma"), None);
    }

    fn with_first_cohort<F: FnOnce(&cg3::Cohort<'_>)>(cg: &str, f: F) {
        let output = cg3::Output::new(cg);
        for block in output.iter().filter_map(Result::ok) {
            if let cg3::Block::Cohort(c) = block {
                f(&c);
                return;
            }
        }
        panic!("no cohort parsed from {cg:?}");
    }

    // [spec:drt:sem:cg3.sentences+1/test]
    #[test]
    fn period_with_clb_is_boundary() {
        with_first_cohort("\"<.>\"\n\t\".\" CLB <W:0.0>\n", |c| {
            assert!(is_sentence_boundary(c, &default_sentence_breakers()));
        });
    }

    // [spec:drt:sem:cg3.sentences+1/test]
    #[test]
    fn comma_with_clb_is_not_boundary() {
        with_first_cohort("\"<,>\"\n\t\",\" CLB <W:0.0>\n", |c| {
            assert!(!is_sentence_boundary(c, &default_sentence_breakers()));
        });
    }

    // [spec:drt:sem:cg3.sentences+1/test]
    #[test]
    fn period_without_clb_is_not_boundary() {
        with_first_cohort("\"<.>\"\n\t\".\" PUNCT <W:0.0>\n", |c| {
            assert!(!is_sentence_boundary(c, &default_sentence_breakers()));
        });
    }

    // [spec:drt:sem:cg3.sentences+1/test]
    #[test]
    fn question_mark_respects_custom_whitelist() {
        with_first_cohort("\"<?>\"\n\t\"?\" CLB <W:0.0>\n", |c| {
            let only_period: HashSet<String> = [".".to_string()].into_iter().collect();
            assert!(!is_sentence_boundary(c, &only_period));
        });
    }

    // [spec:drt:sem:cg3.sentences+1/test]
    #[test]
    fn bang_with_clb_is_boundary() {
        with_first_cohort("\"<!>\"\n\t\"!\" CLB <W:0.0>\n", |c| {
            assert!(is_sentence_boundary(c, &default_sentence_breakers()));
        });
    }
}
