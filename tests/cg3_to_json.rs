#![cfg(all(feature = "fs", feature = "mod-cg3"))]

use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use serde_json::{Value, json};

/// What a pipeline of `cg3.to_json` alone gives for `stream`.
async fn to_json(stream: &str) -> Value {
    let pipeline = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "json" },
        "commands": {
            "json": {
                "module": "cg3",
                "command": "to_json",
                "input": { "ref": "#/entry" },
                "returns": "json"
            }
        }
    });
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("pipeline.json"),
        serde_json::to_vec(&pipeline).unwrap(),
    )
    .unwrap();
    let bundle = Bundle::from_path(dir.path())
        .await
        .expect("the bundle loads");
    let handle = bundle.create(json!({})).await.expect("a pipeline");
    let mut values = handle.forward(PipelineValue::String(stream.into())).await;
    let value = values
        .next()
        .await
        .expect("a value")
        .expect("the input runs");
    assert!(values.next().await.is_none(), "one value");
    match value {
        PipelineValue::Json(json) => json,
        other => panic!("to_json gives JSON, not {other}"),
    }
}

// [spec:drt:req:cg3.to-json/test]
#[tokio::test]
async fn an_ordinary_stream_gives_every_line() {
    let stream = concat!(
        "\"<Dat>\"\n",
        "\t\"dat\" Pron Dem Sg Nom\n",
        "\t\t\"sub\"\tV  \n",
        ";\t\"dat\" CC REMOVE:12\n",
        ": \n",
        "\n",
        "\"<.>\"\n",
        "\t\".\" CLB\n",
        "<STREAMCMD:FLUSH>\n",
        "<STREAMCMD:SETVAR:x>\n",
        "some text\n",
        ":\\n",
    );
    assert_eq!(
        to_json(stream).await,
        json!([
            [
                "\"<Dat>\"",
                "\"<Dat>\"",
                "Dat",
                null,
                null,
                null,
                null,
                null,
                null
            ],
            [
                "\t\"dat\" Pron Dem Sg Nom",
                "\t\"dat\" Pron Dem Sg Nom",
                null,
                "\t",
                "\"dat\"",
                " Pron Dem Sg Nom",
                null,
                null,
                null
            ],
            [
                "\t\t\"sub\"\tV  ",
                "\t\t\"sub\"\tV  ",
                null,
                "\t\t",
                "\"sub\"",
                "\tV",
                null,
                null,
                null
            ],
            [
                ";\t\"dat\" CC REMOVE:12",
                ";\t\"dat\" CC REMOVE:12",
                null,
                null,
                null,
                null,
                null,
                null,
                ";\t\"dat\" CC REMOVE:12"
            ],
            [": ", ": ", null, null, null, null, " ", null, null],
            [
                "\"<.>\"", "\"<.>\"", ".", null, null, null, null, null, null
            ],
            [
                "\t\".\" CLB",
                "\t\".\" CLB",
                null,
                "\t",
                "\".\"",
                " CLB",
                null,
                null,
                null
            ],
            [
                "<STREAMCMD:FLUSH>",
                "<STREAMCMD:FLUSH>",
                null,
                null,
                null,
                null,
                null,
                "<STREAMCMD:FLUSH>",
                null
            ],
            [":\\n", ":\\n", null, null, null, null, "\\n", null, null],
        ])
    );
}

// [spec:drt:req:cg3.to-json/test]
#[tokio::test]
async fn no_entry_runs_onto_the_next_line() {
    let stream = "\"<a\n\t\"b\n\t\"c\"\n\"d>\" \"<e>\"\n\"f \"<g>\" h>\"\r\n";
    let lines: Vec<_> = to_json(stream)
        .await
        .as_array()
        .expect("an array")
        .iter()
        .map(|entry| (entry[1].clone(), entry[2].clone(), entry[4].clone()))
        .collect();
    let null = Value::Null;
    assert_eq!(
        lines,
        [
            (json!("\"<a"), null.clone(), null.clone()),
            (json!("\t\"b"), null.clone(), null.clone()),
            (json!("\t\"c\""), null.clone(), json!("\"c\"")),
            (json!("\"d>\" \"<e>\""), null.clone(), null.clone()),
            (json!("\"f \"<g>\" h>\""), json!("g"), null.clone()),
        ]
    );
}
