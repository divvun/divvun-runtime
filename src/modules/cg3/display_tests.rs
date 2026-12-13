use super::*;

const BAD_LINES: &str = concat!(
    "\"no form here\n",
    "\t\t\"orphan\" N\n",
    ";\t\"removed orphan\" N\n",
    "\">\" \"<reversed>\"\n",
    "\"<viessu>\"\n",
    "\t\"viessu\" N\n",
);

// [spec:drt:req:cg3.stream.display-total/test]
// [spec:drt:req:cg3.stream.display+1/test]
#[test]
fn bad_lines_are_written_back_as_they_came() -> Result<(), String> {
    fn step() -> String {
        let output = Output::new(BAD_LINES);
        std::fmt::from_fn(|f| std::fmt::Display::fmt(&output, f)).to_string()
    }
    written_as_they_came(step())
}

fn written_as_they_came(written: String) -> Result<(), String> {
    if written == BAD_LINES {
        Ok(())
    } else {
        Err(format!("wrote {written:?}"))
    }
}

// [spec:drt:req:cg3.stream.display-total/test]
// [spec:drt:req:cg3.stream.display+1/test]
// [spec:drt:req:cg3.stream.iter+1/test]
#[test]
fn a_bad_reading_comes_before_its_open_cohort() -> Result<(), String> {
    fn step() -> Vec<String> {
        let output =
            Output::new("\"<viessu>\"\n\t\"viessu\" N\n;\t\tunquoted Sg\n\t\"viessu\" V\n");
        let mut seen: Vec<String> = (output.iter().filter_map(Result::err))
            .map(|error| error.to_string())
            .collect();
        seen.push(std::fmt::from_fn(|f| std::fmt::Display::fmt(&output, f)).to_string());
        seen
    }
    the_bad_reading_comes_first(step())
}

fn the_bad_reading_comes_first(seen: Vec<String>) -> Result<(), String> {
    let want = [
        "Invalid reading: ;\t\tunquoted Sg",
        ";\t\tunquoted Sg\n\"<viessu>\"\n\t\"viessu\" N\n\t\"viessu\" V\n",
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("got {seen:?}, want {want:?}"))
    }
}
