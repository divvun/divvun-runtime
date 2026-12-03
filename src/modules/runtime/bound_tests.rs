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

async fn run(forward: &Arc<Forward>, config: &Value) {
    let input = PipelineValue::String("viessu".into());
    let values = forward
        .clone()
        .forward(input, Arc::new(config.clone()))
        .await
        .expect("the input runs");
    assert_eq!(values.0.len(), 1);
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

// [spec:drt:req:runtime.forward.bound/test]
// [spec:drt:req:runtime.forward.reuse+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn one_configuration_too_many_closes_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let forward = forward_to_upper(dir.path()).await;
    let configs = configs(KEPT_PIPELINES + 1);

    for config in &configs[..KEPT_PIPELINES] {
        run(&forward, config).await;
    }
    let first = pipeline_of(&forward, &configs[0]);
    run(&forward, &configs[KEPT_PIPELINES]).await;
    assert_eq!(kept(&forward), configs[1..=KEPT_PIPELINES]);
    assert!(first.upgrade().is_none(), "the first pipeline is closed");

    // Running the second again leaves the third least recently used, so it
    // is the one that closes when the first starts again.
    run(&forward, &configs[1]).await;
    let third = pipeline_of(&forward, &configs[2]);
    run(&forward, &configs[0]).await;
    assert!(third.upgrade().is_none(), "the third pipeline is closed");
    let mut expected = configs[1..=KEPT_PIPELINES].to_vec();
    expected.retain(|config| *config != configs[2]);
    expected.push(configs[0].clone());
    assert_eq!(kept(&forward), expected);
}

// [spec:drt:req:runtime.forward.bound/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_pipeline_mid_input_is_never_closed() {
    let dir = tempfile::tempdir().unwrap();
    let forward = forward_to_upper(dir.path()).await;
    let configs = configs(KEPT_PIPELINES * 2 + 2);

    // The hold is what an input keeps on its pipeline until it ends.
    let mid_input = forward.hold(&configs[0]).await.expect("it starts");
    let first = Arc::downgrade(&mid_input.handle);
    for config in &configs[1..=KEPT_PIPELINES * 2] {
        run(&forward, config).await;
    }
    let kept_first = pipeline_of(&forward, &configs[0]);
    assert!(kept_first.ptr_eq(&first), "the first pipeline is kept");

    // With every pipeline mid-input, another starts all the same, and closes
    // once its input ends, the only one then with none in flight.
    let mut holds = vec![mid_input];
    for config in &kept(&forward)[1..] {
        holds.push(forward.hold(config).await.expect("it is kept"));
    }
    let busy = kept(&forward);
    let extra = forward.hold(&configs[KEPT_PIPELINES * 2 + 1]).await;
    let extra = extra.expect("it starts");
    assert_eq!(kept(&forward).len(), KEPT_PIPELINES + 1);
    drop(extra);
    assert_eq!(kept(&forward), busy);
    let kept_first = pipeline_of(&forward, &configs[0]);
    assert!(kept_first.ptr_eq(&first), "the first pipeline is kept");
    drop(holds);
}
