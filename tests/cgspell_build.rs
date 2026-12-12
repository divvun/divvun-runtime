//! What building `divvun.cgspell` refuses.

#![cfg(all(feature = "fs", feature = "mod-divvun"))]

use divvun_runtime_test_fixtures as common;

use serde_json::json;

fn path(value: &str) -> serde_json::Value {
    json!({ "type": "path", "value": value })
}

async fn build(args: serde_json::Value) -> (String, String) {
    let write = |assets: &std::path::Path| std::fs::write(assets.join("not.hfstol"), "no").unwrap();
    let (_dir, bundle) = common::load_with_assets("string", "divvun.cgspell", args, write).await;
    common::load_error(bundle)
}

// [spec:drt:req:divvun.cgspell.models-errors/test]
#[tokio::test]
async fn building_fails_on_missing_or_bad_models() {
    let number = json!({ "type": "int", "value": 1 });
    for (args, name) in [
        (
            json!({ "err_model_path": path("e.hfstol") }),
            "acc_model_path",
        ),
        (
            json!({ "acc_model_path": number, "err_model_path": path("e.hfstol") }),
            "acc_model_path",
        ),
        (
            json!({ "acc_model_path": path("a.hfstol") }),
            "err_model_path",
        ),
    ] {
        let (_, help) = build(args).await;
        assert_eq!(help, format!("at pipeline.json:/commands/c/args/{name}"));
    }
    for file in ["nowhere.hfstol", "not.hfstol"] {
        for (acc, err) in [(file, "not.hfstol"), ("not.hfstol", file)] {
            let args = json!({ "acc_model_path": path(acc), "err_model_path": path(err) });
            let (message, help) = build(args).await;
            assert!(
                format!("{message} {help}").contains(file),
                "{message} {help}"
            );
        }
    }
}

// [spec:drt:req:divvun.cgspell.config-errors/test]
#[tokio::test]
async fn a_bad_config_fails_before_models_load() {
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
        let (_, help) = build(args).await;
        assert_eq!(help, "at pipeline.json:/commands/c/args/config");
    }
}
