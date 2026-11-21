use divvun_runtime::ast::PipelineBundle;
use serde_json::json;

fn bundle_json(version: serde_json::Value) -> serde_json::Value {
    json!({
        "version": version,
        "default": "default",
        "pipelines": {
            "default": {
                "entry": { "value_type": "string" },
                "output": { "ref": "#/entry" },
                "commands": {}
            }
        }
    })
}

// [spec:drt:req:pipeline.definition.version-check/test]
#[test]
fn version_one_is_read() {
    let bundle = PipelineBundle::from_json(bundle_json(json!(1))).unwrap();
    assert_eq!(bundle.version, 1);
    assert_eq!(bundle.list_pipelines(), vec!["default"]);
}

// [spec:drt:req:pipeline.definition.version-check/test]
#[test]
fn other_versions_are_refused_by_name() {
    for (version, named) in [
        (json!(2), "version 2"),
        (json!(0), "version 0"),
        (json!("1"), "version \"1\""),
        (json!(null), "version null"),
    ] {
        let err = PipelineBundle::from_json(bundle_json(version)).unwrap_err();
        assert!(
            err.to_string().contains(named),
            "{err} does not name {named}"
        );
    }
}
