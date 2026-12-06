#![cfg(feature = "mod-cg3")]

use divvun_runtime::modules::cg3::{Block, Output, ParseError};

/// What `iter` gives for `stream`, a block as its word form and an error as
/// its kind, bounded so that a reader that never advances fails the test
/// rather than hanging it.
fn read(stream: &str) -> Vec<String> {
    Output::new(stream)
        .iter()
        .take(16)
        .map(|block| match block {
            Ok(Block::Cohort(cohort)) => {
                let tags = cohort.readings.iter().map(|r| r.tags.join(" "));
                format!(
                    "{}: {}",
                    cohort.word_form,
                    tags.collect::<Vec<_>>().join("; ")
                )
            }
            Ok(other) => format!("block {other}"),
            Err(ParseError::InvalidLine(_)) => "invalid line".to_string(),
            Err(ParseError::InvalidReading(_)) => "invalid reading".to_string(),
        })
        .collect()
}

// [spec:drt:req:cg3.parse-advances/test]
#[test]
fn a_bad_word_form_line_gives_one_error() {
    let stream = "\"no form here\n\"<viessu>\"\n\t\"viessu\" N\n";
    assert_eq!(read(stream), ["invalid line", "viessu: N"]);

    let stream = "\">\" \"<reversed>\"\n\"<viessu>\"\n\t\"viessu\" N\n";
    assert_eq!(read(stream), ["invalid line", "viessu: N"]);
}

// [spec:drt:req:cg3.parse-advances/test]
#[test]
fn lone_quotes_and_wide_spaces_do_not_panic() {
    let stream = "\"<viessu>\"\n\t\"\n\t\"viessu\" N\u{a0}Sg\n";
    assert_eq!(read(stream), ["invalid reading", "viessu: N Sg"]);
}

// [spec:drt:req:cg3.parse-advances/test]
#[cfg(feature = "fs")]
#[tokio::test]
async fn sentences_reach_the_end_past_bad_lines() {
    use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
    use futures_util::StreamExt;

    let dir = tempfile::tempdir().unwrap();
    let pipeline = serde_json::json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "sentences" },
        "commands": {
            "sentences": {
                "module": "cg3",
                "command": "sentences",
                "input": { "ref": "#/entry" },
                "returns": "[string]"
            }
        }
    });
    std::fs::write(
        dir.path().join("pipeline.json"),
        serde_json::to_vec(&pipeline).unwrap(),
    )
    .unwrap();
    let pipe = Bundle::from_path(dir.path())
        .await
        .unwrap()
        .create(serde_json::json!({}))
        .await
        .unwrap();

    let stream =
        "\"broken\n\"<Dat>\"\n\t\"dat\" Pron\n\"<.>\"\n\t\".\" CLB\n\"<Ja>\"\n\t\"ja\" CC\n";
    let sentences: Vec<_> = pipe
        .forward(PipelineValue::String(stream.into()))
        .await
        .take(8)
        .map(|value| value.unwrap().try_into_string().unwrap())
        .collect()
        .await;
    assert_eq!(sentences, ["Dat .", "Ja"]);
}

// [spec:drt:req:cg3.reading-depth/test]
#[test]
fn a_later_tab_leaves_depth_and_base_form() {
    let stream = "\"<viessu>\"\n\t\"viessu\" N\tSg\n\t\t\"sub\"\tV\n";
    let output = Output::new(stream);
    let blocks: Vec<_> = output.iter().take(4).collect();
    let [Ok(Block::Cohort(cohort))] = blocks.as_slice() else {
        panic!("one cohort, not {blocks:?}");
    };
    let readings: Vec<_> = cohort
        .readings
        .iter()
        .map(|r| (r.depth, r.base_form, r.tags.clone(), r.raw_line))
        .collect();
    assert_eq!(
        readings,
        [
            (1, "viessu", vec!["N", "Sg"], "\"viessu\" N\tSg"),
            (2, "sub", vec!["V"], "\"sub\"\tV"),
        ]
    );
}

/// The readings `stream` gives: depth, base form and tags, or the error.
fn readings(stream: &str) -> Vec<String> {
    Output::new(stream)
        .iter()
        .take(16)
        .flat_map(|block| match block {
            Ok(Block::Cohort(cohort)) => cohort
                .readings
                .iter()
                .map(|r| format!("{} {} [{}]", r.depth, r.base_form, r.tags.join("|")))
                .collect(),
            Ok(other) => vec![format!("block {other}")],
            Err(ParseError::InvalidLine(_)) => vec!["invalid line".to_string()],
            Err(ParseError::InvalidReading(_)) => vec!["invalid reading".to_string()],
        })
        .collect()
}

// [spec:drt:syn:cg3.stream.reading/test]
#[test]
fn readings_are_a_quoted_base_form_and_tags() {
    let stream = "\"<a b>\"\n\t\"a b\" \"form x\"phon  N\n\t\t\"b\" V <W:0>\n";
    assert_eq!(
        readings(stream),
        ["1 a b [\"form x\"phon|N]", "2 b [V|<W:0>]"]
    );
    assert_eq!(readings("\t\"a\" N\n"), ["invalid reading"]);
    assert_eq!(readings("\"<a>\"\n\tN \"a\"\n"), ["invalid reading"]);
}
