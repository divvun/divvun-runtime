//! A text as a tokenizer's CG-3 stream, in the format of `hfst-tokenize
//! --giella-cg` with every character of the text kept.

use std::fmt::Write as _;

use hfst::hfst_data_types::Symbol;
use hfst::pmatch::{Location, PmatchContainer};
use hfst::pmatch_tokenize::{
    TokenizeSettings, UNANALYSED_WEIGHT, dedupe_locations, keep_n_best_weight,
    print_location_vector,
};
use hfst::transducer::INFINITE_WEIGHT;

use crate::util::cg_text::{escape_blank, line_end_letter};

/// What `locate` calls the text between the tokens.
const NONMATCHING: &str = "@_NONMATCHING_@";

// [spec:drt:sem:hfst.tokenize+1]
// [spec:drt:req:hfst.tokenize.abandoned]
// [spec:drt:req:hfst.tokenize.max-word-length]
/// The stream of `text`, matched a line at a time, with every run of more than
/// `max_word_length` characters without whitespace left as a blank. It ends
/// before the first line that starts when `awaited` says that nobody waits for
/// it.
pub(super) fn tokenize(
    container: &mut PmatchContainer,
    settings: &TokenizeSettings,
    max_word_length: usize,
    text: &str,
    awaited: &dyn Fn() -> bool,
) -> String {
    let mut stream = String::new();
    let lines = text.split_inclusive(['\n', '\0']);
    for line in lines.take_while(|_| awaited()) {
        let (line, flushes) = match line.strip_suffix('\0') {
            Some(line) => (line, true),
            None => (line, false),
        };
        for (part, overlong) in parts(line, max_word_length) {
            if overlong {
                // The flush keeps a rule from an error over the words on
                // either side, which would be one over this too.
                let blank = escape_blank(part);
                let _ = writeln!(stream, ":{blank}\n<STREAMCMD:FLUSH>");
            } else {
                tokenize_part(container, settings, part, &mut stream);
            }
        }
        if flushes {
            stream.push_str(":\\0\n<STREAMCMD:FLUSH>\n");
        }
    }
    stream
}

// [spec:drt:req:hfst.tokenize.max-word-length]
/// `line` in parts: each run of more than `max` characters without
/// whitespace, with true, and what lies before, between and after those.
fn parts(line: &str, max: usize) -> Vec<(&str, bool)> {
    let mut parts = Vec::new();
    let (mut rest_from, mut at) = (0, 0);
    for piece in line.split_inclusive(char::is_whitespace) {
        let run = piece.trim_end_matches(char::is_whitespace);
        if run.chars().nth(max).is_some() {
            parts.extend([(&line[rest_from..at], false), (run, true)]);
            rest_from = at + run.len();
        }
        at += piece.len();
    }
    parts.push((&line[rest_from..], false));
    parts.retain(|(part, _)| !part.is_empty());
    parts
}

// [spec:drt:sem:hfst.tokenize+1]
// [spec:drt:req:cg3.stream.text]
/// Adds the cohorts and blanks of `part`, all or some of a line, to `stream`.
fn tokenize_part(
    container: &mut PmatchContainer,
    settings: &TokenizeSettings,
    part: &str,
    stream: &mut String,
) {
    let mut token_number = 1;
    for readings in container.locate(part, settings.time_cutoff, INFINITE_WEIGHT) {
        if let [blank] = readings.as_slice()
            && blank.output == NONMATCHING
        {
            let _ = writeln!(stream, ":{}", escape_blank(&blank.input));
            continue;
        }
        let mut readings = keep_n_best_weight(&dedupe_locations(&readings, settings), settings);
        // A token the tokenizer found but has no analysis for comes with
        // that alone, or beside its analyses.
        if readings.iter().any(|r| r.weight < UNANALYSED_WEIGHT) {
            readings.retain(|r| r.weight < UNANALYSED_WEIGHT);
        }
        let newline = hide_newlines(&mut readings);
        let mut cohort = Vec::new();
        print_location_vector(container, &readings, &mut cohort, token_number, settings);
        token_number += 1;
        // hfst writes a `\` of the token as `\\`, and any other character as it
        // is.
        for c in String::from_utf8_lossy(&cohort).chars() {
            match line_end_letter(c) {
                _ if Some(c) == newline => stream.push_str("\\n"),
                Some(letter) if c != '\n' => stream.extend(['\\', letter]),
                _ => stream.push(c),
            }
        }
    }
}

/// Puts a character that `readings`, one token's, do not hold in place of
/// every newline in them, and gives that character, so that the newlines of
/// the token can be told from those that end the lines of its cohort. `None`
/// when they hold no newline.
fn hide_newlines(readings: &mut [Location]) -> Option<char> {
    if !readings.iter().any(|r| r.input.contains('\n')) {
        return None;
    }
    let hidden = ('\u{fdd0}'..='\u{fdef}').find(|c| {
        !readings
            .iter()
            .any(|r| r.input.contains(*c) || r.output.contains(*c))
    })?;
    let hide = |text: &str| text.replace('\n', hidden.encode_utf8(&mut [0; 4]));
    for reading in readings {
        reading.input = hide(&reading.input);
        reading.output = hide(&reading.output);
        for symbols in [
            &mut reading.input_symbol_strings,
            &mut reading.output_symbol_strings,
        ] {
            for symbol in symbols.iter_mut().filter(|s| s.contains('\n')) {
                *symbol = Symbol::new(hide(symbol));
            }
        }
    }
    Some(hidden)
}
