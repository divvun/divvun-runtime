//! Writes the JavaScript suite's fixtures to the directory it is given: the
//! bundles the suite loads, and `expected.json`, which holds the outputs the
//! native runtime gives for each input, built without the `fs` feature as the
//! module is, so the suite can check the module gives the same.
//!
//! `js/build.mjs --test` runs it:
//!
//!     cargo run -p divvun-runtime-wasm --example js_fixtures -- <dir>

use std::path::Path;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use serde_json::{Value, json};

const GRAMMAR: &str = "DELIMITERS = \"<.>\" ;\nLIST N = N ;\nSELECT N ;\n";

/// One sentence, whose noun reading the grammar keeps.
const ONE_WORD: &str = "\"<viessu>\"\n\t\"viessu\" N\n\t\"viessu\" V\n";

/// Two sentences, each ended by a full stop the sentences command splits at.
const TWO_SENTENCES: &str = concat!(
    "\"<Mun>\"\n\t\"mun\" Pron Pers Sg1 Nom\n",
    "\"<viessu>\"\n\t\"viessu\" N\n\t\"viessu\" V\n",
    "\"<.>\"\n\t\".\" CLB\n",
    "\"<Don>\"\n\t\"don\" Pron Pers Sg2 Nom\n",
    "\"<.>\"\n\t\".\" CLB\n",
);

fn vislcg3(input: &str, grammar: &str) -> Value {
    json!({
        "module": "cg3",
        "command": "vislcg3",
        "args": { "model_path": { "type": "path", "value": grammar } },
        "input": { "ref": input },
        "returns": "string"
    })
}

/// Two pipelines over one grammar: `disambiguate`, the default, and
/// `sentences`, which also splits what it disambiguates into sentences.
fn grammar_pipelines() -> Value {
    json!({
        "version": 1,
        "default": "disambiguate",
        "pipelines": {
            "disambiguate": {
                "entry": { "value_type": "string" },
                "output": { "ref": "cg" },
                "commands": { "cg": vislcg3("#/entry", "grammar.cg3") }
            },
            "sentences": {
                "entry": { "value_type": "string" },
                "output": { "ref": "split" },
                "commands": {
                    "cg": vislcg3("#/entry", "grammar.cg3"),
                    "split": {
                        "module": "cg3",
                        "command": "sentences",
                        "args": { "mode": { "type": "string", "value": "surface" } },
                        "input": { "ref": "cg" },
                        "returns": "[string]"
                    }
                }
            }
        }
    })
}

/// The count and delay of the `short` trickle pipeline, which waits out each
/// delay, and of the `long` one, which an uncancelled input holds for two
/// seconds.
const SHORT: (u32, u64) = (5, 20);
const LONG: (u32, u64) = (200, 10);

fn trickle((count, delay_ms): (u32, u64)) -> Value {
    json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "trickle" },
        "commands": {
            "trickle": {
                "module": "debug",
                "command": "trickle",
                "args": {
                    "count": { "type": "int", "value": count },
                    "delay_ms": { "type": "int", "value": delay_ms }
                },
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    })
}

fn trickle_pipelines() -> Value {
    json!({
        "version": 1,
        "default": "short",
        "pipelines": { "short": trickle(SHORT), "long": trickle(LONG) }
    })
}

/// A pipeline whose grammar the bundle does not hold.
fn missing_grammar() -> Value {
    json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "cg" },
        "commands": { "cg": vislcg3("#/entry", "absent.cg3") }
    })
}

async fn write_bundle(path: &Path, files: &[(&str, &[u8])]) -> std::io::Result<()> {
    // The writer will not replace an archive, and the last run's is there.
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut writer = BoxFileWriter::create_with_alignment(path, 16).await?;
    for (name, bytes) in files {
        writer
            .insert(
                &CompressionConfig::new(Compression::Stored),
                BoxPath::new(name).map_err(std::io::Error::other)?,
                &mut std::io::Cursor::new(bytes.to_vec()),
                Default::default(),
            )
            .await?;
    }
    writer.finish().await?;
    Ok(())
}

/// What the native runtime gives for `input` through `pipeline` of `bundle`.
async fn outputs(bundle: &Path, pipeline: &str, input: &str) -> Vec<String> {
    let bytes = std::fs::read(bundle).expect("the bundle was just written");
    let bundle = Bundle::from_bytes_named(bytes, pipeline)
        .await
        .expect("the fixture pipeline loads");
    let handle = bundle.create(json!({})).await.expect("a pipeline");
    let mut stream = handle
        .forward(PipelineValue::String(input.to_owned()))
        .await;
    let mut values = Vec::new();
    while let Some(value) = stream.next().await {
        match value.expect("the fixture pipeline runs") {
            PipelineValue::String(s) => values.push(s),
            other => panic!("the fixture pipelines give strings, not {other}"),
        }
    }
    values
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args()
        .nth(1)
        .ok_or("usage: js_fixtures <directory>")?;
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir)?;

    let grammar = dir.join("grammar.drb");
    write_bundle(
        &grammar,
        &[
            ("pipeline.json", &serde_json::to_vec(&grammar_pipelines())?),
            ("grammar.cg3", GRAMMAR.as_bytes()),
        ],
    )
    .await?;
    write_bundle(
        &dir.join("missing-grammar.drb"),
        &[("pipeline.json", &serde_json::to_vec(&missing_grammar())?)],
    )
    .await?;

    let trickle = dir.join("trickle.drb");
    write_bundle(
        &trickle,
        &[("pipeline.json", &serde_json::to_vec(&trickle_pipelines())?)],
    )
    .await?;

    let mut cases = Vec::new();
    for (pipeline, input) in [
        ("disambiguate", ONE_WORD),
        ("disambiguate", TWO_SENTENCES),
        ("sentences", TWO_SENTENCES),
    ] {
        let outputs = outputs(&grammar, pipeline, input).await;
        cases.push(json!({ "pipeline": pipeline, "input": input, "outputs": outputs }));
    }
    let short = outputs(&trickle, "short", "x").await;
    let expected = json!({
        "bundle": "grammar.drb",
        "cases": cases,
        "trickle": {
            "bundle": "trickle.drb",
            "short": { "input": "x", "outputs": short, "count": SHORT.0, "delay_ms": SHORT.1 },
            "long": { "count": LONG.0, "delay_ms": LONG.1 }
        }
    });
    std::fs::write(
        dir.join("expected.json"),
        serde_json::to_string_pretty(&expected)?,
    )?;
    println!("fixtures written to {}", dir.display());
    Ok(())
}
