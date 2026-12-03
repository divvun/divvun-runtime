#![cfg(all(
    feature = "fs",
    feature = "mod-hfst",
    feature = "mod-cg3",
    feature = "mod-ssml"
))]

use std::path::Path;

use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use hfst::hfst_data_types::ImplementationType;
use hfst::hfst_output_stream::HfstOutputStream;
use hfst::tools::pmatch2fst::{Pmatch2FstOptions, compile_ruleset, write_ruleset};
use serde_json::json;

/// Writes at `path` a pmatch tokenizer that knows `hello` and `world`.
fn tokenizer(path: &Path) {
    let mut compiler = Pmatch2FstOptions::default().compiler();
    let mut definitions = compile_ruleset(&mut compiler, "Define TOP [ {hello} | {world} ] ;\n")
        .expect("the script compiles");
    let mut out = HfstOutputStream::new_filename(
        path.to_str().unwrap(),
        ImplementationType::HFST_OLW_TYPE,
        true,
    )
    .unwrap();
    write_ruleset(&mut definitions, &mut out, false, &mut std::io::sink()).unwrap();
    out.close();
}

/// Runs `input` through a directory bundle whose pipeline tokenizes it and
/// gives the result of `output`, `tok` or `sentences`.
async fn run(output: &str, input: &str) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("assets")).unwrap();
    tokenizer(&dir.path().join("assets/tok.pmhfst"));
    let pipeline = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": output },
        "commands": {
            "tok": {
                "module": "hfst",
                "command": "tokenize",
                "args": { "model_path": { "type": "path", "value": "tok.pmhfst" } },
                "input": { "ref": "#/entry" },
                "returns": "string"
            },
            "sentences": {
                "module": "cg3",
                "command": "sentences",
                "input": { "ref": "tok" },
                "returns": "[string]"
            }
        }
    });
    std::fs::write(
        dir.path().join("pipeline.json"),
        serde_json::to_vec(&pipeline).unwrap(),
    )
    .unwrap();
    let bundle = Bundle::from_path(dir.path()).await.expect("it loads");
    let pipe = bundle.create(json!({})).await.unwrap();
    let mut stream = pipe.forward(PipelineValue::String(input.into())).await;
    let mut values = Vec::new();
    while let Some(value) = stream.next().await {
        match value.unwrap() {
            PipelineValue::String(s) => values.push(s),
            other => panic!("not a string: {other:?}"),
        }
    }
    values
}

const BREAK_1S: &str = "\x1FBREAK:1000\x1F";

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
#[tokio::test(flavor = "multi_thread")]
async fn leading_break_tags_the_first_cohort() {
    let stream = run("tok", "<speak><break time=\"1s\"/>hello world</speak>").await;
    assert_eq!(
        stream,
        [
            "\"<hello>\"\n\t\"hello\" <W:0.0> <DRT-BREAK-BEFORE:1000>\n: \n\"<world>\"\n\t\"world\" <W:0.0>\n"
        ]
    );
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
#[tokio::test(flavor = "multi_thread")]
async fn sentences_pause_before_a_leading_break() {
    let sentences = run(
        "sentences",
        "<speak><break time=\"1s\"/>hello world</speak>",
    )
    .await;
    assert_eq!(sentences, [BREAK_1S, "hello world"]);
}

// [spec:drt:req:hfst.tokenize.ssml+1/test]
// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
#[tokio::test(flavor = "multi_thread")]
async fn leading_break_stays_before_later_breaks() {
    let sentences = run(
        "sentences",
        "<speak><break time=\"1s\"/>hello<break time=\"250ms\"/>world</speak>",
    )
    .await;
    assert_eq!(sentences, [BREAK_1S, "hello", "\x1FBREAK:250\x1F", "world"]);
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
// [spec:drt:req:hfst.tokenize.ssml.sub/test]
#[tokio::test(flavor = "multi_thread")]
async fn leading_break_before_a_sub_alias() {
    let sentences = run(
        "sentences",
        "<speak><break time=\"1s\"/><sub alias=\"hello\">hi</sub> world</speak>",
    )
    .await;
    assert_eq!(sentences, [BREAK_1S, "hello world"]);
}

// [spec:drt:req:hfst.tokenize.ssml.leading-break/test]
// The tokenizer knows no word in `xyz`, so its run gives a text line and no
// cohort: the pause waits for `hello`'s.
#[tokio::test(flavor = "multi_thread")]
async fn leading_break_waits_for_a_cohort() {
    let sentences = run(
        "sentences",
        "<speak><break time=\"1s\"/><s>xyz</s><s>hello</s><break time=\"1s\"/></speak>",
    )
    .await;
    assert_eq!(sentences, [BREAK_1S, "hello", BREAK_1S]);
}
