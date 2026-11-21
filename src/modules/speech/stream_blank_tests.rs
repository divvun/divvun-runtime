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
fn phon_adds_no_blank_lines() {
    let phon = Phon {
        model: viessu(),
        tag_models: IndexMap::new(),
    };

    assert_eq!(
        phon.process_cg3(STREAM),
        STREAM.replace("\"viessu\" N Sg Nom", "\"viessu\" N Sg Nom \"vieʃʃu\"phon")
    );
}

// [spec:drt:req:speech.stream-blanks/test]
#[test]
fn normalize_writes_unchanged_cohorts_as_they_came() {
    let normalize = Normalize {
        normalizers: IndexMap::new(),
        generator: viessu(),
        analyzer: viessu(),
    };

    assert_eq!(normalize.process_cg3(STREAM), STREAM);
}
