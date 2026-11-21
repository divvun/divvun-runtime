use super::*;

// [spec:drt:req:cg3.stream.display-total/test]
// [spec:drt:req:cg3.stream.display+1/test]
#[test]
fn bad_lines_are_written_back_as_they_came() {
    let cg3 = concat!(
        "\"no form here\n",
        "\t\t\"orphan\" N\n",
        ";\t\"removed orphan\" N\n",
        "\">\" \"<reversed>\"\n",
        "\"<viessu>\"\n",
        "\t\"viessu\" N\n",
    );

    assert_eq!(Output::new(cg3).to_string(), cg3);
}

// [spec:drt:req:cg3.stream.display-total/test]
// [spec:drt:req:cg3.stream.display+1/test]
// [spec:drt:req:cg3.stream.iter+1/test]
#[test]
fn a_bad_reading_comes_before_its_open_cohort() {
    let cg3 = "\"<viessu>\"\n\t\"viessu\" N\n;\t\tunquoted Sg\n\t\"viessu\" V\n";

    let errors = Output::new(cg3)
        .iter()
        .filter_map(Result::err)
        .map(|error| error.to_string())
        .collect::<Vec<_>>();
    assert_eq!(errors, ["Invalid reading: ;\t\tunquoted Sg"]);
    assert_eq!(
        Output::new(cg3).to_string(),
        ";\t\tunquoted Sg\n\"<viessu>\"\n\t\"viessu\" N\n\t\"viessu\" V\n"
    );
}
