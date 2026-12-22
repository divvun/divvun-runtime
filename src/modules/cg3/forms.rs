//! The whitespace of word forms, which the engine does not keep: it reads any
//! run of it as one space, which is what a grammar matches and what it writes.
//! A no-break space in a number is text, though, and so are two spaces.

use std::borrow::Cow;

use ::cg3::inlines::isspace;

use super::Cohort;

// [spec:drt:req:cg3.stream.text]
/// `output`, what a grammar made of `input`, with each word form as `input`
/// has it. A cohort a rule added is left as it is, and one a rule removed is
/// passed over.
pub(super) fn after_grammar(input: &str, output: String) -> String {
    if !word_forms(input).any(is_squeezed) {
        return output;
    }
    let mut spaced = word_forms(input).filter(|form| form.contains(isspace));
    let mut kept = String::with_capacity(output.len());
    for line in output.split_inclusive('\n') {
        let mut ahead = spaced.clone();
        let form = word_form(line).filter(|form| form.contains(' '));
        let whole = form.and_then(|form| ahead.find(|w| matched(w, form) == Some(w.len())));
        if let (Some(form), Some(whole)) = (form, whole) {
            spaced = ahead;
            kept.extend(["\"<", whole, &line[2 + form.len()..]]);
        } else {
            kept.push_str(line);
        }
    }
    kept
}

// [spec:drt:req:cg3.stream.text]
/// `output`, what the splitter made of `input`, with the text of each word
/// form of `input` in the word forms and blanks it was split into.
pub(super) fn after_split(input: &str, output: String) -> String {
    if !word_forms(input).any(is_squeezed) {
        return output;
    }
    let mut forms = word_forms(input);
    // The part of a word form that no line has held yet.
    let mut open = "";
    let mut kept = String::with_capacity(output.len());
    for line in output.split_inclusive('\n') {
        let part = match (word_form(line), line.strip_prefix(':')) {
            (Some(form), _) => {
                if open.is_empty() {
                    open = forms.next().unwrap_or_default();
                }
                Some((2, form))
            }
            (None, Some(blank)) if !open.is_empty() => Some((1, blank.trim_end_matches('\n'))),
            _ => None,
        };
        let Some((start, part)) = part else {
            kept.push_str(line);
            continue;
        };
        let Some(length) = matched(open, part) else {
            return output;
        };
        let (whole, rest) = open.split_at(length);
        open = rest;
        kept.extend([&line[..start], whole, &line[start + part.len()..]]);
    }
    kept
}

// [spec:drt:syn:cg3.stream.reading+1]
/// Where a word-form line's `>"` is: the first that whitespace or the end of
/// the line follows, as `vislcg3` reads it, as a word form may hold others.
pub(super) fn form_end(line: &str) -> Option<usize> {
    line.match_indices(">\"")
        .map(|(at, _)| at)
        .find(|at| line[at + 2..].chars().next().is_none_or(isspace))
}

/// The word forms of `stream`, as it has them.
fn word_forms(stream: &str) -> impl Iterator<Item = &str> + Clone {
    stream.split('\n').filter_map(word_form)
}

/// The word form of `line`, if it is a word-form line.
fn word_form(line: &str) -> Option<&str> {
    line.strip_prefix("\"<")?;
    line.get(2..form_end(line)?)
}

impl<'a> Cohort<'a> {
    // [spec:drt:req:cg3.stream.text]
    /// The word form as a grammar reads it, each run of whitespace in it one
    /// space.
    pub(crate) fn plain_form(&self) -> Cow<'a, str> {
        if !is_squeezed(self.word_form) {
            return self.word_form.into();
        }
        let mut plain = String::with_capacity(self.word_form.len());
        for c in self.word_form.chars() {
            if !isspace(c) {
                plain.push(c);
            } else if !plain.ends_with(' ') {
                plain.push(' ');
            }
        }
        plain.into()
    }
}

/// Whether the engine writes `form` otherwise than it is.
fn is_squeezed(form: &str) -> bool {
    let mut after_space = false;
    form.chars().any(|c| {
        let squeezed = isspace(c) && (c != ' ' || after_space);
        after_space = isspace(c);
        squeezed
    })
}

/// How much of the start of `text` the engine writes as `squeezed`.
fn matched(text: &str, squeezed: &str) -> Option<usize> {
    let mut rest = text;
    for c in squeezed.chars() {
        rest = match c {
            ' ' => rest.strip_prefix(isspace)?.trim_start_matches(isspace),
            c => rest.strip_prefix(c)?,
        };
    }
    Some(text.len() - rest.len())
}
