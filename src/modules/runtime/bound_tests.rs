use std::sync::{Arc, Weak};

use serde_json::{Value, json};

use super::{Forward, KEPT_PIPELINES};
use crate::{
    ast::PipelineHandle,
    bundle::Bundle,
    modules::{CommandRunner, PipelineValue},
};

/// A `runtime.forward` to a bundle in a directory whose pipeline is
/// `example.upper`.
async fn forward_to_upper(dir: &std::path::Path) -> Arc<Forward> {
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let inner = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "upper" },
        "commands": {
            "upper": {
                "module": "example",
                "command": "upper",
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    });
    std::fs::write(dir.join("pipeline.json"), inner.to_string()).unwrap();
    Arc::new(Forward {
        bundle: Bundle::from_path(dir).await.expect("it loads"),
        pipelines: Default::default(),
        starting: Default::default(),
    })
}

fn kept(forward: &Forward) -> Vec<Value> {
    let pipelines = forward.lock();
    pipelines
        .kept
        .iter()
        .map(|kept| kept.config.clone())
        .collect()
}

fn pipeline_of(forward: &Forward, config: &Value) -> Weak<PipelineHandle> {
    let pipelines = forward.lock();
    let kept = pipelines.kept.iter().find(|kept| kept.config == *config);
    Arc::downgrade(&kept.expect("a pipeline is kept for it").handle)
}

fn configs(n: usize) -> Vec<Value> {
    (0..n).map(|n| json!({ "upper": { "n": n } })).collect()
}

fn closes_the_least_recently_used(seen: Vec<String>) -> Result<(), String> {
    let configs = configs(KEPT_PIPELINES + 1);
    let mut last = configs[1..=KEPT_PIPELINES].to_vec();
    last.retain(|config| *config != configs[2]);
    last.push(configs[0].clone());
    let want = [
        format!("values {:?}", vec![1; KEPT_PIPELINES + 3]),
        format!("kept {}", Value::from(configs[1..=KEPT_PIPELINES].to_vec())),
        "first closed: true".to_string(),
        "third closed: true".to_string(),
        format!("kept {}", Value::from(last)),
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("saw {seen:#?}, want {want:#?}"))
    }
}

// [spec:drt:req:runtime.forward.bound/test]
// [spec:drt:req:runtime.forward.reuse+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn one_configuration_too_many_closes_the_first() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let forward = forward_to_upper(dir.path()).await;
        let configs = configs(KEPT_PIPELINES + 1);
        let run = |config: &Value| {
            let input = PipelineValue::String("viessu".into());
            forward.clone().forward(input, Arc::new(config.clone()))
        };
        let mut values = Vec::new();
        for config in &configs[..KEPT_PIPELINES] {
            values.push(run(config).await.expect("the input runs").0.len());
        }
        let first = pipeline_of(&forward, &configs[0]);
        values.push(
            run(&configs[KEPT_PIPELINES])
                .await
                .expect("the input runs")
                .0
                .len(),
        );
        let kept_then = Value::from(kept(&forward));
        let first_closed = first.upgrade().is_none();

        // Running the second again leaves the third least recently used, so
        // it is the one that closes when the first starts again.
        values.push(run(&configs[1]).await.expect("the input runs").0.len());
        let third = pipeline_of(&forward, &configs[2]);
        values.push(run(&configs[0]).await.expect("the input runs").0.len());
        let third_closed = third.upgrade().is_none();
        Vec::from([
            format!("values {values:?}"),
            format!("kept {kept_then}"),
            format!("first closed: {first_closed}"),
            format!("third closed: {third_closed}"),
            format!("kept {}", Value::from(kept(&forward))),
        ])
    }
    closes_the_least_recently_used(step().await)
}

fn keeps_what_is_mid_input(seen: Vec<String>) -> Result<(), String> {
    let values = format!("values {:?}", vec![1; KEPT_PIPELINES * 2]);
    let with_extra = format!("{} kept with the extra", KEPT_PIPELINES + 1);
    match seen.as_slice() {
        [ran, first_kept, extra, busy, after, still_kept]
            if *ran == values
                && first_kept == "first kept: true"
                && *extra == with_extra
                && busy.strip_prefix("busy ").is_some_and(|busy| {
                    after.strip_prefix("kept after it ended ") == Some(busy)
                })
                && still_kept == "first kept: true" =>
        {
            Ok(())
        }
        _ => Err(format!("saw {seen:#?}")),
    }
}

// [spec:drt:req:runtime.forward.bound/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_pipeline_mid_input_is_never_closed() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let forward = forward_to_upper(dir.path()).await;
        let configs = configs(KEPT_PIPELINES * 2 + 2);
        let run = |config: &Value| {
            let input = PipelineValue::String("viessu".into());
            forward.clone().forward(input, Arc::new(config.clone()))
        };

        // The hold is what an input keeps on its pipeline until it ends.
        let mid_input = forward.hold(&configs[0]).await.expect("it starts");
        let first = Arc::downgrade(&mid_input.handle);
        let mut values = Vec::new();
        for config in &configs[1..=KEPT_PIPELINES * 2] {
            values.push(run(config).await.expect("the input runs").0.len());
        }
        let first_kept = pipeline_of(&forward, &configs[0]).ptr_eq(&first);

        // With every pipeline mid-input, another starts all the same, and
        // closes once its input ends, the only one then with none in flight.
        let mut holds = Vec::from([mid_input]);
        for config in &kept(&forward)[1..] {
            holds.push(forward.hold(config).await.expect("it is kept"));
        }
        let busy = Value::from(kept(&forward));
        let extra = forward.hold(&configs[KEPT_PIPELINES * 2 + 1]).await;
        let extra = extra.expect("it starts");
        let with_extra = kept(&forward).len();
        drop(extra);
        let after = Value::from(kept(&forward));
        let still_kept = pipeline_of(&forward, &configs[0]).ptr_eq(&first);
        drop(holds);
        Vec::from([
            format!("values {values:?}"),
            format!("first kept: {first_kept}"),
            format!("{with_extra} kept with the extra"),
            format!("busy {busy}"),
            format!("kept after it ended {after}"),
            format!("first kept: {still_kept}"),
        ])
    }
    keeps_what_is_mid_input(step().await)
}
