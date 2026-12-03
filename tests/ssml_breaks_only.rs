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

/// Writes at `path` a pmatch tokenizer that knows `hello`.
fn tokenizer(path: &Path) {
    let mut compiler = Pmatch2FstOptions::default().compiler();
    let mut definitions =
        compile_ruleset(&mut compiler, "Define TOP {hello} ;\n").expect("the script compiles");
    let mut out = HfstOutputStream::new_filename(
        path.to_str().unwrap(),
        ImplementationType::HFST_OLW_TYPE,
        true,
    )
    .unwrap();
    write_ruleset(&mut definitions, &mut out, false, &mut std::io::sink()).unwrap();
    out.close();
}

/// Runs each of `inputs` through a directory bundle whose pipeline tokenizes
/// it and gives the result of `output`, `tok` or `sentences`.
async fn run(output: &str, inputs: &[&str]) -> Vec<Vec<String>> {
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
    std::fs::write(dir.path().join("pipeline.json"), pipeline.to_string()).unwrap();
    let bundle = Bundle::from_path(dir.path()).await.expect("it loads");
    let pipe = bundle.create(json!({})).await.unwrap();
    let mut outputs = Vec::new();
    for input in inputs {
        let values = pipe
            .forward(PipelineValue::String(input.to_string()))
            .await
            .map(|value| match value.expect("the input runs") {
                PipelineValue::String(s) => s,
                other => panic!("not a string: {other:?}"),
            })
            .collect()
            .await;
        outputs.push(values);
    }
    outputs
}

// [spec:drt:req:hfst.tokenize.ssml.breaks-only/test]
#[tokio::test(flavor = "multi_thread")]
async fn breaks_alone_end_the_stream_on_a_line() {
    let streams = run(
        "tok",
        &[
            "<speak><break time=\"1s\"/><break strength=\"weak\"/></speak>",
            "<speak><break time=\"1s\"/><s>xyz</s></speak>",
            "<speak><break time=\"1s\"/>hello</speak>",
            "<speak><break strength=\"none\"/></speak>",
            "<speak></speak>",
        ],
    )
    .await;
    assert_eq!(
        streams,
        [
            vec!["<DRT-BREAK:1250>\n".to_string()],
            vec![":xyz\n<DRT-BREAK:1000>\n".to_string()],
            vec!["\"<hello>\"\n\t\"hello\" <W:0.0> <DRT-BREAK-BEFORE:1000>\n".to_string()],
            vec![String::new()],
            vec![String::new()],
        ]
    );
}

// [spec:drt:req:speech.tts.ssml.breaks-only/test]
// [spec:drt:req:cg3.sentences.break-line/test]
// The pause marker is what speech.tts gives one audio value of silence for.
#[tokio::test(flavor = "multi_thread")]
async fn breaks_alone_give_one_pause() {
    let sentences = run(
        "sentences",
        &[
            "<speak><break time=\"1s\"/><break strength=\"weak\"/></speak>",
            "<speak><break time=\"1s\"/><s>xyz</s><break time=\"1s\"/></speak>",
            "<speak><break strength=\"none\"/></speak>",
            "<speak></speak>",
        ],
    )
    .await;
    assert_eq!(
        sentences,
        [
            vec!["\x1FBREAK:1250\x1F"],
            vec!["\x1FBREAK:2000\x1F"],
            vec![],
            vec![],
        ]
    );
}
