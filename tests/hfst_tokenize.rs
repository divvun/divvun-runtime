//! `hfst.tokenize` with a pmatch tokenizer the test compiles.

#![cfg(all(feature = "fs", feature = "mod-hfst", feature = "mod-cg3"))]

use std::sync::Arc;

use divvun_runtime_test_fixtures as common;

use divvun_runtime::{
    ast::PipelineBundle,
    bundle::Bundle,
    modules::{PipelineValue, hfst::Tokenize},
};
use futures_util::StreamExt;
use miette::Diagnostic;
use serde_json::json;

/// `cat` with two analyses, weighted 1 and 2, the first given twice.
const CAT: &str = "Define TOP [ {cat} [ 0:%+N::1 | 0:%+V::2 | 0:%+N::1 ] ] ;\n";

/// Loads, from a bundle directory holding `assets/tok.pmhfst` compiled from
/// [`CAT`], a pipeline whose entry takes `value_type` and tokenizes it with
/// `args`.
async fn load(
    value_type: &str,
    args: serde_json::Value,
) -> (
    tempfile::TempDir,
    Result<Bundle, divvun_runtime::bundle::Error>,
) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    common::tokenizer(&dir.path().join("assets/tok.pmhfst"), CAT);
    std::fs::write(dir.path().join("assets/not.pmhfst"), "not a tokenizer").unwrap();
    let definition = PipelineBundle::from_json(json!({
        "entry": { "value_type": value_type },
        "output": { "ref": "tok" },
        "commands": {
            "tok": {
                "module": "hfst",
                "command": "tokenize",
                "args": args,
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    }))
    .unwrap();
    let bundle = Bundle::from_definition(definition, dir.path(), None).await;
    (dir, bundle)
}

fn model(path: &str) -> serde_json::Value {
    json!({ "model_path": { "type": "path", "value": path } })
}

/// What the tokenizer gave, as `Debug`: for `cat dog\0cat.` through
/// the fixtures' pipeline; then, through a pipeline of its own, the kind of
/// its command, what `cat` gave twice, and what the bytes `cat` gave.
fn cohorts_of_weighted_analyses(gave: Vec<String>) -> Result<(), String> {
    let cohort = "\"<cat>\"\n\t\"cat\"+N <W:1.0>\n\t\"cat\"+V <W:2.0>\n";
    let stream = format!("{cohort}: dog\n:\\0\n<STREAMCMD:FLUSH>\n{cohort}:.\n");
    let value = format!("{:?}", PipelineValue::String(cohort.into()));
    let refused = "Could not convert input to string".to_string();
    let want = [
        format!("{:?}", [[stream]]),
        format!("{:?}", Some("cg3")),
        value.clone(),
        value,
        format!("{:?}", Err::<PipelineValue, _>(refused)),
    ];
    if gave == want {
        Ok(())
    } else {
        Err(format!("gave {gave:?}, not {want:?}"))
    }
}

/// The message and help of each failure to build, with no `model_path`,
/// a file that is not there, and a file that is no tokenizer.
fn each_failure_names_the_model(failures: Vec<[String; 2]>) -> Result<(), String> {
    let [
        [_, missing],
        [_, missing_direct],
        [m1, h1],
        [m1d, h1d],
        [not_tokenizer, _],
        [not_tokenizer_direct, _],
    ] = &failures[..]
    else {
        return Err(format!("failed with {failures:?}"));
    };
    if missing != "at pipeline.json:/commands/tok/args/model_path" {
        return Err(format!("no model_path is located at {missing:?}"));
    }
    if missing_direct != "at pipeline.json:/args/model_path" {
        return Err(format!(
            "direct no model_path is located at {missing_direct:?}"
        ));
    }
    for (m, h) in [(m1, h1), (m1d, h1d)] {
        if !format!("{m} {h}").contains("nowhere.pmhfst") {
            return Err(format!("{m} {h}"));
        }
    }
    for msg in [not_tokenizer, not_tokenizer_direct] {
        if !msg.contains("not.pmhfst") {
            return Err(msg.clone());
        }
    }
    Ok(())
}

// [spec:drt:sem:hfst.tokenize+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn tokens_become_cohorts_of_weighted_analyses() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let out = common::tokenize(CAT, "tok", &["cat dog\u{0}cat."]).await;
        let mut gave = vec![format!("{out:?}")];

        let (_dir, bundle) = load("string", model("tok.pmhfst")).await;
        let bundle = bundle.unwrap();
        let kind = bundle.definition().commands["tok"].kind.clone();
        gave.push(format!("{kind:?}"));
        let handle = bundle.create(json!({})).await.unwrap();
        for _ in 0..2 {
            let mut stream = handle.forward(PipelineValue::String("cat".into())).await;
            let value = stream.next().await.unwrap().unwrap();
            gave.push(format!("{value:?}"));
        }

        let (_dir, bundle) = load("bytes", model("tok.pmhfst")).await;
        let handle = bundle.unwrap().create(json!({})).await.unwrap();
        let mut stream = handle.forward(PipelineValue::Bytes(b"cat".to_vec())).await;
        let value = stream.next().await.unwrap().map_err(|e| e.to_string());
        gave.push(format!("{value:?}"));
        gave
    }
    cohorts_of_weighted_analyses(step().await)
}

// [spec:drt:req:hfst.tokenize.model+2/test]
#[tokio::test(flavor = "multi_thread")]
async fn building_fails_on_a_missing_or_bad_model() -> Result<(), String> {
    async fn step() -> Vec<[String; 2]> {
        let (_dir, good) = load("string", model("tok.pmhfst")).await;
        let context = Arc::clone(good.unwrap().context());
        let mut failures = Vec::new();
        for args in [json!({}), model("nowhere.pmhfst"), model("not.pmhfst")] {
            let (_dir, result) = load("string", args.clone()).await;
            let error = result.err().expect("building fails");
            let help = error.help().map(|h| h.to_string()).unwrap_or_default();
            failures.push([error.to_string(), help]);
            let direct = Tokenize::new(Arc::clone(&context), serde_json::from_value(args).unwrap())
                .await
                .err()
                .expect("Tokenize::new fails");
            let direct_help = direct.help().map(|h| h.to_string()).unwrap_or_default();
            failures.push([direct.to_string(), direct_help]);
        }
        failures
    }
    each_failure_names_the_model(step().await)
}

/// The stream of a blank with what escapes hold, of one that ends lines, and
/// of a token with a `\\` and one with a newline.
fn every_character_is_in_the_stream(streams: Vec<String>) -> Result<(), String> {
    let want = [
        r":\\ \[x\]\: ",
        ":\\r\\n\n:\\v\\f\\L\\P",
        "\"<a\\\\b>\"\n\t\"a\\\\b\"+N <W:0.0>",
        "\"<c\\n>\"\n\t\"c\\n\"+N <W:0.0>",
    ]
    .map(|lines| format!("{lines}\n"));
    if streams == want {
        Ok(())
    } else {
        Err(format!("gave {streams:#?}, not {want:#?}"))
    }
}

// [spec:drt:sem:hfst.tokenize+1/test]
// [spec:drt:req:cg3.stream.text/test]
#[tokio::test(flavor = "multi_thread")]
async fn what_ends_a_line_or_blank_is_escaped() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let script = "Define TOP [ [ {a} %\\ {b} | {c} Whitespace ] 0:%+N ] ;\n";
        let write = |assets: &std::path::Path| common::tokenizer(&assets.join("t.pmhfst"), script);
        let host = common::load_with_assets("string", "example.reverse", json!({}), write);
        let (_dir, host) = host.await;
        let args = serde_json::from_value(model("t.pmhfst")).unwrap();
        let context = Arc::clone(host.unwrap().context());
        let tokenizer = Tokenize::new(context, args).await.unwrap();
        let mut streams = Vec::new();
        let blanks = ["\\ [x]: ", "\r\n\u{b}\u{c}\u{2028}\u{2029}"];
        for text in [blanks[0], blanks[1], "a\\b", "c\n"] {
            let input = PipelineValue::String(text.into());
            let output = Arc::clone(&tokenizer).forward(input, Arc::default()).await;
            streams.push(output.unwrap().0.remove(0).try_into_string().unwrap());
        }
        streams
    }
    every_character_is_in_the_stream(step().await)
}

fn each_is_located_at_the_limit(helps: Vec<String>) -> Result<(), String> {
    let located = "at pipeline.json:/args/max_word_length";
    if helps.len() == 3 && helps.iter().all(|help| help == located) {
        Ok(())
    } else {
        Err(format!("the helps were {helps:?}"))
    }
}

// [spec:drt:req:hfst.tokenize.max-word-length/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_word_length_is_a_number_above_0() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let (_dir, bundle) = load("string", model("tok.pmhfst")).await;
        let context = Arc::clone(bundle.unwrap().context());
        let mut helps = Vec::new();
        for (kind, value) in [
            ("int", json!(0)),
            ("int", json!(-1)),
            ("string", json!("9")),
        ] {
            let mut args = model("tok.pmhfst");
            args["max_word_length"] = json!({ "type": kind, "value": value });
            let built = Tokenize::new(Arc::clone(&context), serde_json::from_value(args).unwrap());
            let error = built.await.err().expect("building fails");
            helps.push(error.help().map(|h| h.to_string()).unwrap_or_default());
        }
        helps
    }
    each_is_located_at_the_limit(step().await)
}
