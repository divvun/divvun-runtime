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

fn reads_version_one(read: String) -> Result<(), String> {
    match read.as_str() {
        "version 1 lists [\"default\"]" => Ok(()),
        _ => Err(read),
    }
}

fn names_each_version(errors: Vec<String>) -> Result<(), String> {
    let named = ["version 2", "version 0", "version \"1\"", "version null"];
    if errors.len() != named.len() {
        return Err(format!("{errors:?} for {} versions", named.len()));
    }
    for (err, named) in errors.iter().zip(named) {
        if !err.contains(named) {
            return Err(format!("{err} does not name {named}"));
        }
    }
    Ok(())
}

// [spec:drt:req:pipeline.definition.version-check/test]
#[test]
fn version_one_is_read() -> Result<(), String> {
    fn step() -> String {
        let bundle = PipelineBundle::from_json(bundle_json(json!(1))).expect("version 1 reads");
        let pipelines = bundle.list_pipelines();
        format!("version {} lists {pipelines:?}", bundle.version)
    }
    reads_version_one(step())
}

// [spec:drt:req:pipeline.definition.version-check/test]
#[test]
fn other_versions_are_refused_by_name() -> Result<(), String> {
    fn step() -> Vec<String> {
        let versions = [json!(2), json!(0), json!("1"), json!(null)];
        (versions.into_iter())
            .map(
                |version| match PipelineBundle::from_json(bundle_json(version)) {
                    Ok(_) => "read".to_string(),
                    Err(err) => err.to_string(),
                },
            )
            .collect()
    }
    names_each_version(step())
}
