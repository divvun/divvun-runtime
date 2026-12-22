//! What building `divvun.cgspell` refuses.

#![cfg(all(feature = "fs", feature = "mod-divvun"))]

use std::sync::Arc;

use divvun_runtime::modules::divvun::Cgspell;
use divvun_runtime_test_fixtures as common;

use miette::Diagnostic;
use serde_json::json;

fn path(value: &str) -> serde_json::Value {
    json!({ "type": "path", "value": value })
}

async fn build(args: serde_json::Value) -> [[String; 2]; 2] {
    let write = |assets: &std::path::Path| std::fs::write(assets.join("not.hfstol"), "no").unwrap();
    let (_dir, bundle) =
        common::load_with_assets("string", "divvun.cgspell", args.clone(), write).await;
    let (message, help) = common::load_error(bundle);
    let (_dir, host) =
        common::load_with_assets("string", "example.reverse", json!({}), write).await;
    let direct = Cgspell::new(
        Arc::clone(host.unwrap().context()),
        serde_json::from_value(args).unwrap(),
    )
    .await
    .err()
    .expect("Cgspell::new fails");
    let direct_help = direct.help().map(|h| h.to_string()).unwrap_or_default();
    [[message, help], [direct.to_string(), direct_help]]
}

/// The message and help of each failure to build: with no `acc_model_path`,
/// a number for it, and no `err_model_path`; then with a file that is not
/// there, and then one that is no transducer, as each model in turn.
fn each_model_failure_located(failures: Vec<[[String; 2]; 2]>) -> Result<(), String> {
    let located = ["acc_model_path", "acc_model_path", "err_model_path"];
    let named = [
        "nowhere.hfstol",
        "nowhere.hfstol",
        "not.hfstol",
        "not.hfstol",
    ];
    let want = located.len() + named.len();
    if failures.len() != want {
        return Err(format!("{} failures, not {want}", failures.len()));
    }
    let (args, files) = failures.split_at(located.len());
    for ([[message, help], [d_message, d_help]], name) in args.iter().zip(located) {
        let at = format!("at pipeline.json:/commands/c/args/{name}");
        let direct_at = format!("at pipeline.json:/args/{name}");
        if *help != at {
            return Err(format!("{message}, {help}, not {at}"));
        }
        if *d_help != direct_at {
            return Err(format!("{d_message}, {d_help}, not {direct_at}"));
        }
    }
    for ([[message, help], [d_message, d_help]], file) in files.iter().zip(named) {
        for (m, h) in [(message, help), (d_message, d_help)] {
            let failure = format!("{m} {h}");
            if !failure.contains(file) {
                return Err(failure);
            }
        }
    }
    Ok(())
}

fn each_config_failure_located(helps: Vec<[String; 2]>) -> Result<(), String> {
    let located = "at pipeline.json:/commands/c/args/config";
    let direct_located = "at pipeline.json:/args/config";
    if !helps.is_empty()
        && helps
            .iter()
            .all(|[help, d_help]| help == located && d_help == direct_located)
    {
        Ok(())
    } else {
        Err(format!("located at {helps:?}"))
    }
}

// [spec:drt:req:divvun.cgspell.models-errors+1/test]
#[tokio::test]
async fn building_fails_on_missing_or_bad_models() -> Result<(), String> {
    async fn step() -> Vec<[[String; 2]; 2]> {
        let number = json!({ "type": "int", "value": 1 });
        let mut cases = vec![
            json!({ "err_model_path": path("e.hfstol") }),
            json!({ "acc_model_path": number, "err_model_path": path("e.hfstol") }),
            json!({ "acc_model_path": path("a.hfstol") }),
        ];
        for file in ["nowhere.hfstol", "not.hfstol"] {
            for (acc, err) in [(file, "not.hfstol"), ("not.hfstol", file)] {
                cases.push(json!({ "acc_model_path": path(acc), "err_model_path": path(err) }));
            }
        }
        let mut failures = Vec::new();
        for args in cases {
            failures.push(build(args).await);
        }
        failures
    }
    each_model_failure_located(step().await)
}

// [spec:drt:req:divvun.cgspell.config-errors/test]
#[tokio::test]
async fn a_bad_config_fails_before_models_load() -> Result<(), String> {
    async fn step() -> Vec<[String; 2]> {
        let mut helps = Vec::new();
        for config in [
            json!({ "n_best": "many" }),
            json!({ "beam": [1] }),
            json!("beam"),
        ] {
            let args = json!({
                "acc_model_path": path("nowhere.hfstol"),
                "err_model_path": path("nowhere.hfstol"),
                "config": { "type": "SpellerConfig", "value": config }
            });
            let [[_, help], [_, direct_help]] = build(args).await;
            helps.push([help, direct_help]);
        }
        helps
    }
    each_config_failure_located(step().await)
}
