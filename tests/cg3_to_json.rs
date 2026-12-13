#![cfg(all(feature = "fs", feature = "mod-cg3"))]

use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tempfile::TempDir;

/// A pipeline of `cg3.to_json` alone, loaded from the directory it gives.
async fn to_json() -> (TempDir, Bundle) {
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
    (dir, bundle)
}

/// Fails unless a stream gave exactly one value, and that value JSON.
fn one_json(values: Vec<Result<PipelineValue, String>>) -> Result<Value, String> {
    match <[_; 1]>::try_from(values) {
        Ok([Ok(PipelineValue::Json(json))]) => Ok(json),
        Ok([other]) => Err(format!("to_json gives JSON, not {other:?}")),
        Err(values) => Err(format!("one value, not {values:?}")),
    }
}

fn every_line(values: Vec<Result<PipelineValue, String>>) -> Result<(), String> {
    let want = json!([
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
    ]);
    let json = one_json(values)?;
    if json == want {
        Ok(())
    } else {
        Err(format!("gave {json}"))
    }
}

/// Compares, for each entry, its whole line, word form and base form.
fn each_entry_one_line(values: Vec<Result<PipelineValue, String>>) -> Result<(), String> {
    let json = one_json(values)?;
    let entries = json.as_array().ok_or(format!("not an array: {json}"))?;
    let lines: Vec<_> = (entries.iter())
        .map(|entry| (entry[1].clone(), entry[2].clone(), entry[4].clone()))
        .collect();
    let null = Value::Null;
    let want = [
        (json!("\"<a"), null.clone(), null.clone()),
        (json!("\t\"b"), null.clone(), null.clone()),
        (json!("\t\"c\""), null.clone(), json!("\"c\"")),
        (json!("\"d>\" \"<e>\""), null.clone(), null.clone()),
        (json!("\"f \"<g>\" h>\""), json!("g"), null.clone()),
    ];
    if lines == want {
        Ok(())
    } else {
        Err(format!("gave {lines:?}"))
    }
}

// [spec:drt:req:cg3.to-json/test]
#[tokio::test]
async fn an_ordinary_stream_gives_every_line() -> Result<(), String> {
    async fn step() -> Vec<Result<PipelineValue, String>> {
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
        let (_dir, bundle) = to_json().await;
        let handle = bundle.create(json!({})).await.expect("a pipeline");
        (handle.forward(PipelineValue::String(stream.into())).await)
            .map(|value| value.map_err(|e| e.to_string()))
            .collect()
            .await
    }
    every_line(step().await)
}

// [spec:drt:req:cg3.to-json/test]
#[tokio::test]
async fn no_entry_runs_onto_the_next_line() -> Result<(), String> {
    async fn step() -> Vec<Result<PipelineValue, String>> {
        let stream = "\"<a\n\t\"b\n\t\"c\"\n\"d>\" \"<e>\"\n\"f \"<g>\" h>\"\r\n";
        let (_dir, bundle) = to_json().await;
        let handle = bundle.create(json!({})).await.expect("a pipeline");
        (handle.forward(PipelineValue::String(stream.into())).await)
            .map(|value| value.map_err(|e| e.to_string()))
            .collect()
            .await
    }
    each_entry_one_line(step().await)
}
