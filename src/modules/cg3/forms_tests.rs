use super::*;

/// A word form with a no-break space, one a rule removes, one with a tab, and
/// one with two spaces, before which a rule adds a cohort.
const SPACED: &str = concat!(
    "\"<10\u{a0}000>\" <st>\n\t\"10 000\" Num\n: \n",
    "\"<gone \u{a0}away>\"\n\t\"gone\" V\n:\u{a0}\n",
    "\"<vuosttaš\tnuppi>\"\n\t\"vuosttaš\" A\n",
    "\"<ja  nu>\"\n\t\"ja nu\" CC\n",
);

const RULES: &str = concat!(
    "DELIMITERS = \"<.>\" ;\n",
    "ADD (&number) TARGET (\"<10 000>\") ;\n",
    "REMCOHORT (\"<gone away>\") ;\n",
    "ADDCOHORT (\"<new one>\" \"new\" A) BEFORE (\"<ja nu>\") ;\n",
);

// [spec:drt:req:cg3.stream.text/test]
#[test]
fn a_grammar_leaves_word_forms_as_they_came() -> Result<(), String> {
    fn step() -> Option<String> {
        let includes = ::cg3::embed::FileResolver;
        let applicator = Applicator::from_bytes(RULES.as_bytes(), "rules.cg3", includes);
        applicator.unwrap().run(SPACED)
    }
    the_kept_forms_have_their_spaces(step())
}

fn the_kept_forms_have_their_spaces(stream: Option<String>) -> Result<(), String> {
    let want = concat!(
        "\"<10\u{a0}000>\" <st>\n\t\"10 000\" Num &number\n: \n:\u{a0}\n",
        "\"<vuosttaš\tnuppi>\"\n\t\"vuosttaš\" A\n",
        "\"<new one>\"\n\t\"new\" A\n",
        "\"<ja  nu>\"\n\t\"ja nu\" CC\n",
    );
    if stream.as_deref() == Some(want) {
        Ok(())
    } else {
        Err(format!("the stream was {stream:?}"))
    }
}

// [spec:drt:req:cg3.stream.text/test]
#[test]
fn a_split_word_form_keeps_its_spaces() -> Result<(), String> {
    fn step() -> Option<String> {
        let whole = "\"<a\u{a0}b>\"\n\t\"a b\" N\n: \n";
        let split = "\"<a\u{a0}b\t c>\"\n\t\"c\" N \"< c>\"\n\t\t\"b\" N \"< b>\"\n\t\t\t\"a\" N \"<a>\"\n: \n";
        MweSplit::new().run(&format!("{whole}{split}\"<a>\"\n\t\"a\" N\n"))
    }
    the_parts_have_the_spaces(step())
}

fn the_parts_have_the_spaces(stream: Option<String>) -> Result<(), String> {
    let want = concat!(
        "\"<a\u{a0}b>\"\n\t\"a b\" N\n: \n",
        "\"<a>\"\n\t\"a\" N\n:\u{a0}\n\"<b>\"\n\t\"b\" N\n:\t \n\"<c>\"\n\t\"c\" N\n: \n",
        "\"<a>\"\n\t\"a\" N\n\n",
    );
    if stream.as_deref() == Some(want) {
        Ok(())
    } else {
        Err(format!("the stream was {stream:?}"))
    }
}
