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
    cohort.kept().any(|r| r.tags.contains(&"CLB"))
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
    fn phon_text_reads_only_a_quoted_phon_tag() -> Result<(), String> {
        fn step() -> Vec<Option<&'static str>> {
            let tags = [
                "\"viessu\"phon",
                "\"\"phon",
                "\"phon",
                "á\"phon",
                "\"viessu\"oldlemma",
            ];
            tags.into_iter().map(|tag| phon_text(tag)).collect()
        }
        only_quoted_phon_tags_read(step())
    }

    fn only_quoted_phon_tags_read(read: Vec<Option<&'static str>>) -> Result<(), String> {
        let want = [Some("viessu"), Some(""), None, None, None];
        if read == want {
            Ok(())
        } else {
            Err(format!("read {read:?}, want {want:?}"))
        }
    }

    fn first_cohort<'a>(output: &'a cg3::Output<'a>) -> cg3::Cohort<'a> {
        (output.iter().filter_map(Result::ok))
            .find_map(|block| match block {
                cg3::Block::Cohort(cohort) => Some(cohort),
                cg3::Block::Escaped(..) | cg3::Block::StreamCmd(..) | cg3::Block::Text(..) => None,
            })
            .expect("a cohort")
    }

    fn a_boundary(boundary: bool) -> Result<(), String> {
        if boundary {
            Ok(())
        } else {
            Err("not a sentence boundary".into())
        }
    }

    fn no_boundary(boundary: bool) -> Result<(), String> {
        if boundary {
            Err("a sentence boundary".into())
        } else {
            Ok(())
        }
    }

    // [spec:drt:sem:cg3.sentences+1/test]
    #[test]
    fn period_with_clb_is_boundary() -> Result<(), String> {
        fn step() -> bool {
            let output = cg3::Output::new("\"<.>\"\n\t\".\" CLB <W:0.0>\n");
            is_sentence_boundary(&first_cohort(&output), &default_sentence_breakers())
        }
        a_boundary(step())
    }

    // [spec:drt:sem:cg3.sentences+1/test]
    #[test]
    fn comma_with_clb_is_not_boundary() -> Result<(), String> {
        fn step() -> bool {
            let output = cg3::Output::new("\"<,>\"\n\t\",\" CLB <W:0.0>\n");
            is_sentence_boundary(&first_cohort(&output), &default_sentence_breakers())
        }
        no_boundary(step())
    }

    // [spec:drt:sem:cg3.sentences+1/test]
    #[test]
    fn period_without_clb_is_not_boundary() -> Result<(), String> {
        fn step() -> bool {
            let output = cg3::Output::new("\"<.>\"\n\t\".\" PUNCT <W:0.0>\n");
            is_sentence_boundary(&first_cohort(&output), &default_sentence_breakers())
        }
        no_boundary(step())
    }

    // [spec:drt:sem:cg3.sentences+1/test]
    #[test]
    fn question_mark_respects_custom_whitelist() -> Result<(), String> {
        fn step() -> bool {
            let output = cg3::Output::new("\"<?>\"\n\t\"?\" CLB <W:0.0>\n");
            let only_period: HashSet<String> = [".".to_string()].into_iter().collect();
            is_sentence_boundary(&first_cohort(&output), &only_period)
        }
        no_boundary(step())
    }

    // [spec:drt:sem:cg3.sentences+1/test]
    #[test]
    fn bang_with_clb_is_boundary() -> Result<(), String> {
        fn step() -> bool {
            let output = cg3::Output::new("\"<!>\"\n\t\"!\" CLB <W:0.0>\n");
            is_sentence_boundary(&first_cohort(&output), &default_sentence_breakers())
        }
        a_boundary(step())
    }
}
