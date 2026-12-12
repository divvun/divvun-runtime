use super::*;

// [spec:drt:def:cg3.stream/test]
/// A blank line is no `Block::Text("")`, a null wearing the name of a
/// pass-through line: blanktag marks `Text` as not part of the stream, so
/// such a block shows as a stray `;` on the end of its output.
#[test]
fn a_blank_line_is_not_a_text_block() -> Result<(), String> {
    fn step() -> Vec<String> {
        let output = Output::new("\"<nuvviDspeller>\"\n\t\"x\" ?\n:\\n\n\n");
        (output.iter())
            .map(|b| format!("{:?}", b.expect("parse")))
            .collect()
    }
    a_cohort_and_a_blank(step())
}

fn a_cohort_and_a_blank(blocks: Vec<String>) -> Result<(), String> {
    match blocks.as_slice() {
        [cohort, blank] if cohort.starts_with("Cohort(") && blank == r#"Escaped("\\n")"# => Ok(()),
        other => Err(format!("got: {other:#?}")),
    }
}

// [spec:drt:def:cg3.stream/test]
#[test]
fn a_stream_command_is_not_foreign_text() -> Result<(), String> {
    fn step() -> Vec<String> {
        let output = Output::new("<STREAMCMD:FLUSH>\n");
        let blocks = output.iter().collect::<Result<Vec<_>, _>>().expect("parse");
        blocks.iter().map(|block| format!("{block:?}")).collect()
    }
    a_stream_command(step())
}

fn a_stream_command(blocks: Vec<String>) -> Result<(), String> {
    if blocks == [r#"StreamCmd("<STREAMCMD:FLUSH>")"#] {
        Ok(())
    } else {
        Err(format!("got: {blocks:#?}"))
    }
}

// [spec:drt:def:cg3.stream/test]
/// Blank lines are dropped wherever they appear, not just at end of stream.
#[test]
fn blank_lines_between_cohorts_are_dropped() -> Result<(), String> {
    fn step() -> Vec<String> {
        let output = Output::new("\n\"<a>\"\n\t\"a\" N\n\n\n\"<b>\"\n\t\"b\" N\n\n");
        (output.iter().filter_map(Result::ok))
            .map(|b| match b {
                Block::Cohort(c) => format!("cohort:{}", c.word_form),
                Block::Escaped(t) => format!("escaped:{t}"),
                Block::StreamCmd(t) => format!("streamcmd:{t}"),
                Block::Text(t) => format!("text:{t}"),
            })
            .collect()
    }
    only_the_cohorts(step())
}

fn only_the_cohorts(blocks: Vec<String>) -> Result<(), String> {
    if blocks == ["cohort:a", "cohort:b"] {
        Ok(())
    } else {
        Err(format!("got: {blocks:#?}"))
    }
}
