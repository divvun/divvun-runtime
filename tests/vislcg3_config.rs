#![cfg(all(feature = "fs", feature = "mod-cg3"))]

use std::sync::Arc;

use divvun_runtime::{
    bundle::Bundle,
    modules::{PipelineValue, cg3::Vislcg3},
};
use futures_util::StreamExt;
use serde_json::json;

fn vislcg3_args(config: Option<serde_json::Value>) -> serde_json::Value {
    let mut args = json!({ "model_path": { "type": "path", "value": "grammar.cg3" } });
    if let Some(config) = config {
        args["config"] = json!({ "type": "Vislcg3Config", "value": config });
    }
    args
}

/// A bundle whose pipeline is `cg3.vislcg3` alone, with `config` as its
/// `config` argument when given, the grammar selecting the noun.
async fn load(
    config: Option<serde_json::Value>,
) -> (
    tempfile::TempDir,
    Result<Bundle, divvun_runtime::bundle::Error>,
) {
    let args = vislcg3_args(config);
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
    let bundle = Bundle::from_path(dir.path()).await;
    (dir, bundle)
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
    let (_dir, bundle) = load(Some(config)).await;
    let bundle = bundle.expect("the bundle loads");
    run(&bundle, json!({})).await
}

// [spec:drt:req:cg3.vislcg3.trace/test]
#[tokio::test(flavor = "multi_thread")]
async fn trace_keeps_removed_readings_and_tags_rules() -> Result<(), String> {
    /// What a traced run gives, then a run configured to trace only by its
    /// handle, then the help of building with a `trace` that is not a
    /// boolean, in a loaded bundle and by itself.
    async fn step() -> Vec<String> {
        let traced = disambiguate(json!({ "trace": true })).await;
        let (_dir, plain) = load(None).await;
        let plain = plain.unwrap();
        let handle_config = json!({ "cg": { "trace": true } });
        let untraced = run(&plain, handle_config).await;

        let not_a_boolean = Some(json!({ "trace": "yes" }));
        let (_bad_dir, error) = load(not_a_boolean.clone()).await;
        let error = error.err().unwrap();
        let loaded = miette::Diagnostic::help(&error).map(|h| h.to_string());
        let args = serde_json::from_value(vislcg3_args(not_a_boolean)).unwrap();
        let built = Vislcg3::new(Arc::clone(plain.context()), args).await;
        let direct = built
            .err()
            .and_then(|e| miette::Diagnostic::help(&e).map(|h| h.to_string()));
        vec![
            traced,
            untraced,
            loaded.unwrap_or_default(),
            direct.unwrap_or_default(),
        ]
    }
    traces_only_when_configured(step().await)
}

// [spec:drt:req:cg3.vislcg3-config/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_config_does_not_trace() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let output = disambiguate(json!({})).await;
        let traced = disambiguate(json!({ "trace": true })).await;
        let (_dir, bundle) = load(None).await;
        let bundle = bundle.expect("the bundle loads");
        let args = serde_json::from_value(vislcg3_args(Some(json!({})))).unwrap();
        let direct = Vislcg3::new(Arc::clone(bundle.context()), args)
            .await
            .expect("empty config builds");
        let stream = "\"<viessu>\"\n\t\"viessu\" N Sg\n\t\"viessut\" V Ind\n";
        let values = direct
            .forward(PipelineValue::String(stream.into()), Arc::new(json!({})))
            .await
            .expect("the input runs");
        let direct_out = match values.0.into_iter().next().expect("a value") {
            PipelineValue::String(s) => s,
            other => format!("{other}"),
        };
        vec![output, traced, direct_out]
    }
    empty_config_does_not_trace(step().await)
}

// [spec:drt:req:cg3.vislcg3-config/test]
#[test]
fn every_vislcg3_config_field_is_optional_in_typescript() -> Result<(), String> {
    fn step() -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        divvun_runtime::ts::generate(dir.path()).unwrap();
        let ts = std::fs::read_to_string(dir.path().join("cg3.ts")).unwrap();
        let fields = ts
            .split("export interface Vislcg3Config {")
            .nth(1)
            .and_then(|rest| rest.split("\n}").next())
            .expect("cg3.ts declares Vislcg3Config");
        fields
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("/**"))
            .map(str::to_string)
            .collect()
    }
    vislcg3_config_fields_are_optional(step())
}

fn empty_config_does_not_trace(seen: Vec<String>) -> Result<(), String> {
    let [output, traced, direct] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    let untraced = "\"<viessu>\"\n\t\"viessu\" N Sg\n";
    if output != untraced || direct != untraced {
        return Err(format!("untraced outputs were {output:?} and {direct:?}"));
    }
    if !traced.contains("SELECT:3") {
        return Err(traced.clone());
    }
    Ok(())
}

fn vislcg3_config_fields_are_optional(declared: Vec<String>) -> Result<(), String> {
    if declared == ["trace?: boolean;"] {
        Ok(())
    } else {
        Err(format!("{declared:?}"))
    }
}

fn traces_only_when_configured(seen: Vec<String>) -> Result<(), String> {
    let want = [
        "\"<viessu>\"\n\t\"viessu\" N Sg SELECT:3\n;\t\"viessut\" V Ind SELECT:3\n",
        "\"<viessu>\"\n\t\"viessu\" N Sg\n",
        "at pipeline.json:/commands/cg/args/config",
        "at pipeline.json:/args/config",
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}
