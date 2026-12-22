use super::cgspell::render_stream;

/// An unknown word the speller has nothing for.
const UNSPELLABLE: &str = "\"<xyzzy>\"\n\t\"xyzzy\" ?\n:\\n\n";

/// A cohort with a reading `--trace` marks removed.
const TRACED: &str = concat!(
    "\"<Mån>\"\n",
    "\t\"mån\" Pron Sg1 Nom\n",
    ";\t\"mån\" Pron Sg1 Gen\n",
    ":\\n\n",
);

// [spec:drt:sem:divvun.cgspell+1/test]
/// A cohort used to get a trailing newline of its own on top of the one that
/// ends its last reading, so every cohort in the stream was followed by a
/// blank line that the rest of the pipeline then carried all the way to the
/// output.
#[test]
fn cohorts_are_not_followed_by_a_blank_line() -> Result<(), String> {
    fn step() -> Result<String, String> {
        let input = concat!(
            "\"<Mån>\"\n",
            "\t\"mån\" Pron Sg1 Nom\n",
            ": \n",
            "\"<nuvviDspeller>\"\n",
            "\t\"nuvviDspeller\" ?\n",
            ":\\n\n",
        );
        render_stream(input, |wf| format!("\t\"{wf}\" N <spelled>\n")).map_err(|e| e.to_string())
    }
    fn assert(rendered: Result<String, String>) -> Result<(), String> {
        let want = concat!(
            "\"<Mån>\"\n",
            "\t\"mån\" Pron Sg1 Nom\n",
            ": \n",
            "\"<nuvviDspeller>\"\n",
            "\t\"nuvviDspeller\" N <spelled>\n",
            ":\\n\n",
        );
        match rendered {
            Ok(output) if output == want => Ok(()),
            other => Err(format!("rendered {other:?}, not {want:?}")),
        }
    }
    assert(step())
}

// [spec:drt:sem:divvun.cgspell+1/test]
/// An unknown word the speller has nothing for keeps its own readings (#43),
/// and still gets no blank line after it.
#[test]
fn unspellable_cohort_keeps_readings_without_a_blank_line() -> Result<(), String> {
    fn step() -> Result<String, String> {
        render_stream(UNSPELLABLE, |_| String::new()).map_err(|e| e.to_string())
    }
    fn assert(rendered: Result<String, String>) -> Result<(), String> {
        match rendered {
            Ok(output) if output == UNSPELLABLE => Ok(()),
            other => Err(format!("rendered {other:?}, not {UNSPELLABLE:?}")),
        }
    }
    assert(step())
}

// [spec:drt:sem:divvun.cgspell+1/test]
/// A `--trace` removed reading keeps its `;` through cgspell. The re-emit
/// path used to rebuild reading lines by hand, which would have silently
/// promoted it to a kept reading.
#[test]
fn traced_removed_readings_keep_their_marker() -> Result<(), String> {
    fn step() -> Result<String, String> {
        render_stream(TRACED, |_| String::new()).map_err(|e| e.to_string())
    }
    fn assert(rendered: Result<String, String>) -> Result<(), String> {
        match rendered {
            Ok(output) if output == TRACED => Ok(()),
            other => Err(format!("rendered {other:?}, not {TRACED:?}")),
        }
    }
    assert(step())
}
