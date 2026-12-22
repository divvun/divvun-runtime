//! How a text is written into a CG-3 stream and read back out of it.
//!
//! A stream is lines, and `vislcg3` reads a line as ending at more characters
//! than a newline, so text that holds one of them is escaped. What a tokenizer
//! finds between its tokens is a *blank*, a line that starts with `:`. In one,
//! as Apertium's superblanks and libdivvun have it, a bare `[` or `]` is not
//! text, nor is the first bare `:`, so those are escaped too.

/// The characters that end a line for `vislcg3` or a CG-3 reader, or the input
/// for a C program, each with the letter that stands for it behind a `\`.
const LINE_ENDS: [(char, char); 7] = [
    ('\n', 'n'),
    ('\r', 'r'),
    ('\0', '0'),
    ('\u{b}', 'v'),
    ('\u{c}', 'f'),
    ('\u{2028}', 'L'),
    ('\u{2029}', 'P'),
];

/// The letter that stands for `c` behind a `\`, if it ends lines.
pub(crate) fn line_end_letter(c: char) -> Option<char> {
    let (_, letter) = LINE_ENDS.iter().find(|(end, _)| *end == c)?;
    Some(*letter)
}

/// The character that `letter` stands for behind a `\`, if it is a line end's.
#[cfg(feature = "mod-divvun")]
fn line_end(letter: char) -> Option<char> {
    let (end, _) = LINE_ENDS.iter().find(|(_, l)| *l == letter)?;
    Some(*end)
}

// [spec:drt:req:cg3.stream.text]
/// `text`, found between tokens, as the line of a stream that holds it, with
/// neither the `:` that starts the line nor the newline that ends it.
pub(crate) fn escape_blank(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    for c in text.chars() {
        match line_end_letter(c) {
            Some(letter) => line.extend(['\\', letter]),
            None if matches!(c, '\\' | '[' | ']' | ':') => line.extend(['\\', c]),
            None => line.push(c),
        }
    }
    line
}

// [spec:drt:req:cg3.stream.text]
// [spec:drt:req:divvun.suggest.blank-lines+2]
/// The text of a blank, given its line after the `:` that starts it.
#[cfg(feature = "mod-divvun")]
pub(crate) fn unescape_blank(line: &str) -> String {
    let mut text = String::with_capacity(line.len());
    let mut colon_dropped = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => text.extend(chars.next().map(|c| line_end(c).unwrap_or(c))),
            '[' | ']' => {}
            ':' if !colon_dropped => colon_dropped = true,
            c => text.push(c),
        }
    }
    text
}

// [spec:drt:req:cg3.stream.text]
/// The text a word form stands for: `\\` is a `\`, and a line end's letter
/// behind a `\` is that line end. Any other `\` is itself.
#[cfg(feature = "mod-divvun")]
pub(crate) fn unescape_form(form: &str) -> String {
    let mut text = String::with_capacity(form.len());
    let mut chars = form.chars().peekable();
    while let Some(c) = chars.next() {
        let escaped = match (c, chars.peek()) {
            ('\\', Some('\\')) => Some('\\'),
            ('\\', Some(letter)) => line_end(*letter),
            _ => None,
        };
        if escaped.is_some() {
            chars.next();
        }
        text.push(escaped.unwrap_or(c));
    }
    text
}

// [spec:drt:sem:divvun.blanktag+1]
/// A blank's line as `hfst-tokenize` writes it, which whitespace analysers
/// are made for: a newline and a carriage return escaped, every other
/// character of the text bare, and no NUL.
#[cfg(feature = "mod-divvun")]
pub(crate) fn blank_for_analyser(line: &str) -> String {
    let mut text = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            text.push(c);
            continue;
        }
        match chars.next() {
            Some('0') => {}
            Some(letter @ ('n' | 'r')) => text.extend(['\\', letter]),
            Some(letter) => text.push(line_end(letter).unwrap_or(letter)),
            None => text.push(c),
        }
    }
    text
}
