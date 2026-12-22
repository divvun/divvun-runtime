#![cfg(feature = "mod-cg3")]

use divvun_runtime::modules::cg3::{Block, Output, ParseError};

/// A block `iter` gave as its word form and its readings' tags, and an
/// error as its kind.
fn described(block: Result<Block<'_>, ParseError>) -> String {
    match block {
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
    }
}

/// A block `iter` gave as the depth, base form and tags of each of its
/// readings, and an error as its kind.
fn readings(block: Result<Block<'_>, ParseError>) -> Vec<String> {
    match block {
        Ok(Block::Cohort(cohort)) => cohort
            .readings
            .iter()
            .map(|r| format!("{} {} [{}]", r.depth, r.base_form, r.tags.join("|")))
            .collect(),
        Ok(other) => vec![format!("block {other}")],
        Err(ParseError::InvalidLine(_)) => vec!["invalid line".to_string()],
        Err(ParseError::InvalidReading(_)) => vec!["invalid reading".to_string()],
    }
}

/// What two streams gave, as [`described`], each of which begins with a
/// bad word-form line.
fn one_error_then_the_cohort(reads: Vec<Vec<String>>) -> Result<(), String> {
    let want = ["invalid line", "viessu: N"];
    if reads == [want, want] {
        Ok(())
    } else {
        Err(format!("read {reads:?}"))
    }
}

fn the_reading_after_the_quote(read: Vec<String>) -> Result<(), String> {
    if read == ["invalid reading", "viessu: N Sg"] {
        Ok(())
    } else {
        Err(format!("read {read:?}"))
    }
}

fn both_sentences(sentences: Vec<String>) -> Result<(), String> {
    if sentences == ["Dat .", "Ja"] {
        Ok(())
    } else {
        Err(format!("sentences {sentences:?}"))
    }
}

/// Each block as the `Debug` of its readings' depth, base form, tags and
/// line, or as its own `Debug`.
fn tabs_only_lead(blocks: Vec<String>) -> Result<(), String> {
    let readings = [
        (1, "viessu", vec!["N", "Sg"], "\"viessu\" N\tSg"),
        (2, "sub", vec!["V"], "\"sub\"\tV"),
    ];
    let want = [format!("{readings:?}")];
    if blocks == want {
        Ok(())
    } else {
        Err(format!("read {blocks:?}, not {want:?}"))
    }
}

/// What three streams gave, as [`readings`]: one of two well-formed
/// readings, then a reading line with no cohort, then one whose base form
/// is not first.
fn quoted_base_forms_read(reads: Vec<Vec<String>>) -> Result<(), String> {
    let want = [
        vec!["1 a b [\"form x\"phon|N]", "2 b [V|<W:0>]"],
        vec!["invalid reading"],
        vec!["invalid reading"],
    ];
    if reads == want {
        Ok(())
    } else {
        Err(format!("read {reads:?}"))
    }
}

// [spec:drt:req:cg3.parse-advances/test]
#[test]
fn a_bad_word_form_line_gives_one_error() -> Result<(), String> {
    fn step() -> Vec<Vec<String>> {
        let streams = [
            "\"no form here\n\"<viessu>\"\n\t\"viessu\" N\n",
            "\">\" \"<reversed>\"\n\"<viessu>\"\n\t\"viessu\" N\n",
        ];
        // Bounded, so that a reader that never advances fails the test
        // rather than hanging it.
        (streams.into_iter())
            .map(|stream| Output::new(stream).iter().take(16).map(described).collect())
            .collect()
    }
    one_error_then_the_cohort(step())
}

// [spec:drt:req:cg3.parse-advances/test]
#[test]
fn lone_quotes_and_wide_spaces_do_not_panic() -> Result<(), String> {
    fn step() -> Vec<String> {
        let stream = "\"<viessu>\"\n\t\"\n\t\"viessu\" N\u{a0}Sg\n";
        Output::new(stream).iter().take(16).map(described).collect()
    }
    the_reading_after_the_quote(step())
}

// [spec:drt:req:cg3.parse-advances/test]
#[cfg(feature = "fs")]
#[tokio::test]
async fn sentences_reach_the_end_past_bad_lines() -> Result<(), String> {
    async fn step() -> Vec<String> {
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
        pipe.forward(PipelineValue::String(stream.into()))
            .await
            .take(8)
            .map(|value| value.unwrap().try_into_string().unwrap())
            .collect()
            .await
    }
    both_sentences(step().await)
}

// [spec:drt:req:cg3.reading-depth/test]
#[test]
fn a_later_tab_leaves_depth_and_base_form() -> Result<(), String> {
    fn step() -> Vec<String> {
        let stream = "\"<viessu>\"\n\t\"viessu\" N\tSg\n\t\t\"sub\"\tV\n";
        let output = Output::new(stream);
        (output.iter().take(4))
            .map(|block| match block {
                Ok(Block::Cohort(cohort)) => {
                    let readings: Vec<_> = (cohort.readings.iter())
                        .map(|r| (r.depth, r.base_form, r.tags.clone(), r.raw_line))
                        .collect();
                    format!("{readings:?}")
                }
                other => format!("{other:?}"),
            })
            .collect()
    }
    tabs_only_lead(step())
}

// [spec:drt:syn:cg3.stream.reading+1/test]
#[test]
fn readings_are_a_quoted_base_form_and_tags() -> Result<(), String> {
    fn step() -> Vec<Vec<String>> {
        let streams = [
            "\"<a b>\"\n\t\"a b\" \"form x\"phon  N\n\t\t\"b\" V <W:0>\n",
            "\t\"a\" N\n",
            "\"<a>\"\n\tN \"a\"\n",
        ];
        (streams.into_iter())
            .map(|stream| {
                let output = Output::new(stream);
                output.iter().take(16).flat_map(readings).collect()
            })
            .collect()
    }
    quoted_base_forms_read(step())
}

fn holds_the_quote(read: Vec<String>) -> Result<(), String> {
    if read == ["a>\"b: N", "invalid line"] {
        Ok(())
    } else {
        Err(format!("read {read:?}"))
    }
}

// [spec:drt:syn:cg3.stream.reading+1/test]
#[test]
fn a_word_form_ends_before_whitespace() -> Result<(), String> {
    fn step() -> Vec<String> {
        let stream = "\"<a>\"b>\"\u{a0}<st>\n\t\"a\" N\n\"<a>\"b\n";
        Output::new(stream).iter().take(16).map(described).collect()
    }
    holds_the_quote(step())
}
