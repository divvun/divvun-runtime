use super::*;
use crate::modules::hfst::att_tests::from_att;

/// From `12` to `tolv`, and nothing else.
fn twelve() -> Arc<AnyTransducer> {
    Arc::new(AnyTransducer::OlW(from_att(
        "0\t1\t1\tt\t0\n1\t2\t2\to\t0\n2\t3\t@0@\tl\t0\n3\t4\t@0@\tv\t0\n4\t0\n",
    )))
}

/// Accepts nothing that the tests give it, so that neither generating nor
/// analysing finds anything, and an expansion is its own `phon`.
fn nothing() -> Arc<AnyTransducer> {
    Arc::new(AnyTransducer::OlW(from_att("0\t1\tq\tq\t0\n1\t0\n")))
}

fn normalize() -> Normalize {
    Normalize {
        normalizers: IndexMap::from([("Num".to_string(), twelve())]),
        generator: nothing(),
        analyzer: nothing(),
    }
}

fn keeps_expanded_drt_tags(out: String) -> Result<(), String> {
    let want = concat!(
        "\"<12>\"\n",
        "\t\"tolv\" Num Sg <DRT-BREAK-BEFORE:200> <DRT-PROSODY-RATE:slow> ",
        "<DRT-BREAK-AFTER:500> \"tolv\"phon \"12\"oldlemma\n",
    );
    if out == want {
        Ok(())
    } else {
        Err(format!("got {out:?}, want {want:?}"))
    }
}

// [spec:drt:req:speech.normalize.drt-tags/test]
#[test]
fn an_expanded_reading_keeps_its_drt_tags() -> Result<(), String> {
    fn step() -> String {
        let stream = concat!(
            "\"<12>\"\n",
            "\t\"12\" Num Sg <DRT-BREAK-BEFORE:200> <DRT-PROSODY-RATE:slow> <DRT-BREAK-AFTER:500>\n",
        );
        normalize().process_cg3(stream)
    }
    keeps_expanded_drt_tags(step())
}

fn keeps_compound_drt_tags(out: String) -> Result<(), String> {
    let want = concat!(
        "\"<12x>\"\n",
        "\t\"x\" N Sg <DRT-LANG:se> \"tolvx\"phon \"x\"oldlemma\n",
        "\t\t\"12\" Num <DRT-LANG:nb> <DRT-PROSODY-RATE:fast> \"tolvx\"phon \"12\"oldlemma\n",
    );
    if out == want {
        Ok(())
    } else {
        Err(format!("got {out:?}, want {want:?}"))
    }
}

// [spec:drt:req:speech.normalize.drt-tags/test]
#[test]
fn compound_parts_keep_their_own_drt_tags() -> Result<(), String> {
    fn step() -> String {
        let stream = concat!(
            "\"<12x>\"\n",
            "\t\"x\" N Sg <DRT-LANG:se>\n",
            "\t\t\"12\" Num <DRT-LANG:nb> <DRT-PROSODY-RATE:fast>\n",
        );
        normalize().process_cg3(stream)
    }
    keeps_compound_drt_tags(step())
}
