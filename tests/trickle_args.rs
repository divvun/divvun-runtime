#![cfg(feature = "fs")]

use std::{collections::HashMap, sync::Arc};

use divvun_runtime::{
    ast::{Arg, PipelineBundle},
    bundle::Bundle,
    modules::{Context, debug::Trickle},
};
use serde_json::json;

fn trickle_args(count: i64, delay_ms: i64) -> serde_json::Value {
    json!({
        "count": { "type": "int", "value": count },
        "delay_ms": { "type": "int", "value": delay_ms }
    })
}

async fn load_trickle(count: i64, delay_ms: i64) -> Result<Bundle, divvun_runtime::bundle::Error> {
    let pipeline = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "t" },
        "commands": {
            "t": {
                "module": "debug",
                "command": "trickle",
                "args": trickle_args(count, delay_ms),
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    });
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("pipeline.json"),
        serde_json::to_vec(&pipeline).unwrap(),
    )
    .unwrap();
    Bundle::from_path(dir.path()).await
}

/// The context of a bundle whose pipeline runs no command, to build
/// `debug.trickle` in.
async fn context() -> Arc<Context> {
    let definition = PipelineBundle::from_json(json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "#/entry" },
        "commands": {}
    }))
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let bundle = Bundle::from_definition(definition, dir.path(), None).await;
    Arc::clone(bundle.expect("it loads").context())
}

fn args(count: i64, delay_ms: i64) -> HashMap<String, Arg> {
    serde_json::from_value(trickle_args(count, delay_ms)).unwrap()
}

fn refusal(error: Option<impl miette::Diagnostic>) -> Option<(String, String)> {
    let error = error?;
    let help = error.help().map(|h| h.to_string()).unwrap_or_default();
    Some((error.to_string(), help))
}

/// How building `debug.trickle` failed, by itself and in a loaded bundle,
/// or `None` where it built.
struct Built {
    direct: Option<(String, String)>,
    loaded: Option<(String, String)>,
}

// [spec:drt:req:debug.trickle.args/test]
#[tokio::test]
async fn negative_count_is_refused_at_count() -> Result<(), String> {
    async fn step() -> Built {
        let direct = Trickle::new(context().await, args(-1, 0)).await;
        Built {
            direct: refusal(direct.err()),
            loaded: refusal(load_trickle(-1, 0).await.err()),
        }
    }
    refused_at_count(step().await)
}

// [spec:drt:req:debug.trickle.args/test]
#[tokio::test]
async fn negative_delay_is_refused_at_delay_ms() -> Result<(), String> {
    async fn step() -> Built {
        let direct = Trickle::new(context().await, args(1, -5)).await;
        Built {
            direct: refusal(direct.err()),
            loaded: refusal(load_trickle(1, -5).await.err()),
        }
    }
    refused_at_delay_ms(step().await)
}

// [spec:drt:req:debug.trickle.args/test]
#[tokio::test]
async fn zero_count_and_delay_are_built() -> Result<(), String> {
    async fn step() -> Built {
        let direct = Trickle::new(context().await, args(0, 0)).await;
        Built {
            direct: refusal(direct.err()),
            loaded: refusal(load_trickle(0, 0).await.err()),
        }
    }
    built(step().await)
}

fn refused_at_count(Built { direct, loaded }: Built) -> Result<(), String> {
    for (refusal, at) in [(direct, "/args/count"), (loaded, "/commands/t/args/count")] {
        match refusal {
            Some((message, help))
                if message.contains("-1") && help == format!("at pipeline.json:{at}") => {}
            other => return Err(format!("a count of -1 was refused with {other:?}")),
        }
    }
    Ok(())
}

fn refused_at_delay_ms(Built { direct, loaded }: Built) -> Result<(), String> {
    for (refusal, at) in [
        (direct, "/args/delay_ms"),
        (loaded, "/commands/t/args/delay_ms"),
    ] {
        match refusal {
            Some((message, help))
                if message.contains("-5") && help == format!("at pipeline.json:{at}") => {}
            other => return Err(format!("a delay of -5 was refused with {other:?}")),
        }
    }
    Ok(())
}

fn built(Built { direct, loaded }: Built) -> Result<(), String> {
    match (direct, loaded) {
        (None, None) => Ok(()),
        refused => Err(format!("zero is a count and a delay, but {refused:?}")),
    }
}
