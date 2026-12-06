#![cfg(all(feature = "fs", feature = "mod-cg3"))]

use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use serde_json::json;

/// A bundle whose pipeline is `cg3.vislcg3` alone, with `config` as its
/// `config` argument when given, the grammar selecting the noun.
async fn load(config: Option<serde_json::Value>) -> Result<Bundle, divvun_runtime::bundle::Error> {
    let mut args = json!({ "model_path": { "type": "path", "value": "grammar.cg3" } });
    if let Some(config) = config {
        args["config"] = json!({ "type": "Vislcg3Config", "value": config });
    }
    let pipeline = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "cg" },
        "commands": {
            "cg": {
                "module": "cg3",
                "command": "vislcg3",
                "args": args,
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    });
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("assets")).unwrap();
    std::fs::write(
        dir.path().join("assets/grammar.cg3"),
        "DELIMITERS = \"<.>\" ;\nLIST N = N ;\nSELECT N ;\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("pipeline.json"),
        serde_json::to_vec(&pipeline).unwrap(),
    )
    .unwrap();
    Bundle::from_path(dir.path()).await
}

/// What `bundle` gives, started with `handle_config`, for a cohort with two
/// readings.
async fn run(bundle: &Bundle, handle_config: serde_json::Value) -> String {
    let handle = bundle.create(handle_config).await.expect("a pipeline");
    let stream = "\"<viessu>\"\n\t\"viessu\" N Sg\n\t\"viessut\" V Ind\n";
    let mut values = handle.forward(PipelineValue::String(stream.into())).await;
    match values
        .next()
        .await
        .expect("a value")
        .expect("the input runs")
    {
        PipelineValue::String(s) => s,
        other => panic!("vislcg3 gives a string, not {other}"),
    }
}

async fn disambiguate(config: serde_json::Value) -> String {
    let bundle = load(Some(config)).await.expect("the bundle loads");
    run(&bundle, json!({})).await
}

// [spec:drt:req:cg3.vislcg3.trace/test]
#[tokio::test(flavor = "multi_thread")]
async fn trace_keeps_removed_readings_and_tags_rules() {
    let traced = disambiguate(json!({ "trace": true })).await;
    let expected = "\"<viessu>\"\n\t\"viessu\" N Sg SELECT:3\n;\t\"viessut\" V Ind SELECT:3\n";
    assert_eq!(traced, expected);

    let plain = load(None).await.unwrap();
    let handle_config = json!({ "cg": { "trace": true } });
    assert_eq!(
        run(&plain, handle_config).await,
        "\"<viessu>\"\n\t\"viessu\" N Sg\n"
    );

    let error = load(Some(json!({ "trace": "yes" }))).await.err().unwrap();
    let help = miette::Diagnostic::help(&error).unwrap().to_string();
    assert_eq!(help, "at pipeline.json:/commands/cg/args/config");
}

// [spec:drt:req:cg3.vislcg3-config/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_config_does_not_trace() {
    let output = disambiguate(json!({})).await;
    assert_eq!(output, "\"<viessu>\"\n\t\"viessu\" N Sg\n");

    let traced = disambiguate(json!({ "trace": true })).await;
    assert!(traced.contains("SELECT:3"), "{traced}");
}

// [spec:drt:req:cg3.vislcg3-config/test]
#[test]
fn every_vislcg3_config_field_is_optional_in_typescript() {
    let dir = tempfile::tempdir().unwrap();
    divvun_runtime::ts::generate(dir.path()).unwrap();
    let ts = std::fs::read_to_string(dir.path().join("cg3.ts")).unwrap();
    let fields = ts
        .split("export interface Vislcg3Config {")
        .nth(1)
        .and_then(|rest| rest.split("\n}").next())
        .expect("cg3.ts declares Vislcg3Config");
    let declared: Vec<_> = fields
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("/**"))
        .collect();
    assert_eq!(declared, ["trace?: boolean;"], "{fields}");
}
