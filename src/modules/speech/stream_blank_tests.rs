use super::*;
use crate::modules::hfst::att_tests::from_att;

const STREAM: &str = concat!(
    "\"<viessu>\"\n",
    "\t\"viessu\" N Sg Nom\n",
    ": \n",
    "\"<dállu>\"\n",
    "\t\"dállu\" N Sg Nom\n",
    ":\\n\n",
    "<STREAMCMD:FLUSH>\n",
);

/// From `viessu` to `vieʃʃu`, and nothing else.
fn viessu() -> Arc<AnyTransducer> {
    Arc::new(AnyTransducer::OlW(from_att(
        "0\t1\tv\tv\t0\n1\t2\ti\ti\t0\n2\t3\te\te\t0\n3\t4\ts\tʃ\t0\n\
         4\t5\ts\tʃ\t0\n5\t6\tu\tu\t0\n6\t0\n",
    )))
}

// [spec:drt:req:speech.stream-blanks/test]
#[test]
fn phon_adds_no_blank_lines() -> Result<(), String> {
    fn step() -> String {
        let phon = Phon {
            model: viessu(),
            tag_models: IndexMap::new(),
        };
        phon.process_cg3(STREAM)
    }
    fn assert(out: String) -> Result<(), String> {
        let want = STREAM.replace("\"viessu\" N Sg Nom", "\"viessu\" N Sg Nom \"vieʃʃu\"phon");
        if out == want {
            Ok(())
        } else {
            Err(format!("wrote {out:?}, not {want:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.stream-blanks/test]
#[test]
fn normalize_writes_unchanged_cohorts_as_they_came() -> Result<(), String> {
    fn step() -> String {
        let normalize = Normalize {
            normalizers: IndexMap::new(),
            generator: viessu(),
            analyzer: viessu(),
        };
        normalize.process_cg3(STREAM)
    }
    fn assert(out: String) -> Result<(), String> {
        if out == STREAM {
            Ok(())
        } else {
            Err(format!("wrote {out:?}, not {STREAM:?}"))
        }
    }
    assert(step())
}
