//! `divvun.cgspell` asked to check a word before it searches for suggestions,
//! and what the steps after it make of the words it says are correct.

use std::sync::Arc;

use serde_json::json;

use super::cgspell_error_model_tests::{build, bundle, models};
use crate::modules::cg3::Vislcg3;
use crate::modules::hfst::att_tests::write_hfstol;
use crate::modules::{CommandRunner, PipelineValue};

/// An unknown word the acceptor has, one it has in another case, one without a
/// letter, one it does not have, and a word that is not unknown.
const STREAM: &str = concat!(
    "\"<viessu>\"\n\t\"viessu\" ?\n: \n",
    "\"<Viessu>\"\n\t\"Viessu\" ?\n\t\"other\" ?\n: \n",
    "\"<12>\"\n\t\"12\" ?\n: \n",
    "\"<viesu>\"\n\t\"viesu\" ?\n: \n",
    "\"<viessu>\"\n\t\"viessu\" N\n",
);

/// What `STREAM` becomes with `check_first` given as each of `values`.
async fn streams(values: Vec<serde_json::Value>) -> Vec<String> {
    let (_dir, context) = bundle();
    let mut streams = Vec::new();
    for value in values {
        let mut args = models("acceptor.hfst", "one");
        args["check_first"] = json!({ "type": "bool", "value": value });
        let cgspell = build(&context, args).await.unwrap();
        let output = cgspell.forward(STREAM.to_string().into(), Arc::default());
        streams.push(match output.await.unwrap().0.remove(0) {
            PipelineValue::String(stream) => stream,
            other => format!("{other:?}"),
        });
    }
    streams
}

fn says_which_are_correct(streams: Vec<String>) -> Result<(), String> {
    let want = concat!(
        "\"<viessu>\"\n\t\"viessu\" <correct>\n: \n",
        "\"<Viessu>\"\n\t\"Viessu\" <correct>\n: \n",
        "\"<12>\"\n\t\"12\" <correct>\n: \n",
        "\"<viesu>\"\n\t\"viessu\" N Sg <W:3> <WA:2> <spelled> \"viessu\"S\n: \n",
        "\"<viessu>\"\n\t\"viessu\" N\n",
    );
    if streams == [want] {
        Ok(())
    } else {
        Err(format!("{streams:#?}"))
    }
}

// [spec:drt:req:divvun.cgspell.check-first/test]
#[tokio::test]
async fn an_accepted_unknown_word_is_said_correct() -> Result<(), String> {
    async fn step() -> Vec<String> {
        streams(vec![json!(true)]).await
    }
    says_which_are_correct(step().await)
}

fn suggests_for_each_unknown_word(streams: Vec<String>) -> Result<(), String> {
    let want = concat!(
        "\"<viessu>\"\n\t\"viessu\" N Sg <W:2> <WA:2> <spelled> \"viessu\"S\n: \n",
        "\"<Viessu>\"\n\t\"viessu\" N Sg <W:2> <WA:2> <spelled> \"Viessu\"S\n: \n",
        "\"<12>\"\n\t\"12\" ?\n: \n",
        "\"<viesu>\"\n\t\"viessu\" N Sg <W:3> <WA:2> <spelled> \"viessu\"S\n: \n",
        "\"<viessu>\"\n\t\"viessu\" N\n",
    );
    if streams == [want, want] {
        Ok(())
    } else {
        Err(format!("{streams:#?}"))
    }
}

// [spec:drt:req:divvun.cgspell.check-first/test]
#[tokio::test]
async fn words_are_not_checked_first_by_default() -> Result<(), String> {
    async fn step() -> Vec<String> {
        streams(vec![json!(null), json!(false)]).await
    }
    suggests_for_each_unknown_word(step().await)
}

fn located_at_the_argument(help: String) -> Result<(), String> {
    if help == "at pipeline.json:/args/check_first" {
        Ok(())
    } else {
        Err(format!("located {help:?}"))
    }
}

// [spec:drt:req:divvun.cgspell.check-first/test]
#[tokio::test]
async fn check_first_must_be_true_or_false() -> Result<(), String> {
    async fn step() -> String {
        let (_dir, context) = bundle();
        let mut args = models("acceptor.hfst", "one");
        args["check_first"] = json!({ "type": "bool", "value": "yes" });
        let error = build(&context, args).await.err().expect("it is refused");
        let help = miette::Diagnostic::help(&error).map(|help| help.to_string());
        help.unwrap_or_default()
    }
    located_at_the_argument(step().await)
}

/// The grammar of a speller's own pipeline: every unknown or respelled word is
/// a typo.
const SPELLING: &str = "MAPPING-PREFIX = & ;\n\
                        DELIMITERS = \"<.>\" ;\n\
                        ADD:spelled (&typo &SUGGESTWF) (<spelled>) ;\n\
                        ADD:unknown (&typo) (?) ;\n";

/// What `command` gives for `value`.
async fn through(
    command: Arc<dyn CommandRunner + Send + Sync>,
    value: PipelineValue,
) -> PipelineValue {
    let values = command.forward(value, Arc::default()).await;
    values.unwrap().0.remove(0)
}

// [spec:drt:req:divvun.cgspell.check-first/test]
#[tokio::test(flavor = "multi_thread")]
async fn later_steps_report_only_rejected_words() -> Result<(), String> {
    /// The text of the report, and each error's form and suggestions.
    async fn step() -> Vec<String> {
        let (dir, context) = bundle();
        std::fs::write(dir.path().join("assets/spelling.cg3"), SPELLING).unwrap();
        let mut args = models("acceptor.hfst", "one");
        args["check_first"] = json!({ "type": "bool", "value": true });
        let cgspell = build(&context, args).await.unwrap();
        let model = |path: &str| {
            let args = json!({ "model_path": { "type": "path", "value": path } });
            serde_json::from_value(args).unwrap()
        };
        let grammar = Vislcg3::new(Arc::clone(&context), model("spelling.cg3")).await;
        let suggest = super::Suggest::new(Arc::clone(&context), model("acceptor.hfst")).await;
        let mut value = PipelineValue::String(STREAM.into());
        for command in [cgspell, grammar.unwrap(), suggest.unwrap()] {
            value = through(command, value).await;
        }
        let report = value.try_into_json().unwrap();
        let mut seen = vec![report["text"].to_string()];
        for error in report["errors"].as_array().unwrap() {
            seen.push(format!("{} {}", error["form"], error["suggestions"]));
        }
        seen
    }
    reports_the_rejected_word(step().await)
}

fn reports_the_rejected_word(seen: Vec<String>) -> Result<(), String> {
    let want = [
        r#""viessu Viessu 12 viesu viessu""#,
        r#""viesu" ["viessu"]"#,
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}

fn is_an_entry(stream: String) -> Result<(), String> {
    if stream == "\"<v\\\\u>\"\n\t\"v\\\\u\" <correct>\n" {
        Ok(())
    } else {
        Err(format!("the stream was {stream:?}"))
    }
}

// [spec:drt:req:cg3.stream.text/test]
#[tokio::test]
async fn a_word_is_checked_as_its_text() -> Result<(), String> {
    async fn step() -> String {
        let (dir, context) = bundle();
        let acceptor = "0\t1\tv\tv\t0\n1\t2\t\\\t\\\t0\n2\t3\tu\tu\t0\n3\t0\n";
        write_hfstol(&dir.path().join("assets/slash.hfst"), acceptor);
        let mut args = models("slash.hfst", "one");
        args["check_first"] = json!({ "type": "bool", "value": true });
        let cgspell = build(&context, args).await.unwrap();
        let stream = "\"<v\\\\u>\"\n\t\"v\\\\u\" ?\n".to_string();
        let output = cgspell.forward(stream.into(), Arc::default()).await;
        output.unwrap().0.remove(0).try_into_string().unwrap()
    }
    is_an_entry(step().await)
}
