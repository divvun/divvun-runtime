#![cfg(feature = "fs")]

use std::path::Path;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::bundle::Bundle;
use serde_json::json;

async fn archive(path: &Path, files: &[(&str, Vec<u8>)], dirs: &[&str]) {
    let mut writer = BoxFileWriter::create_with_alignment(path, 16)
        .await
        .unwrap();
    for dir in dirs {
        writer
            .mkdir(BoxPath::new(dir).unwrap(), Default::default())
            .unwrap();
    }
    for (name, bytes) in files {
        writer
            .insert(
                &CompressionConfig::new(Compression::Stored),
                BoxPath::new(name).unwrap(),
                &mut std::io::Cursor::new(bytes.clone()),
                Default::default(),
            )
            .await
            .unwrap();
    }
    writer.finish().await.unwrap();
}

fn upper_pipeline() -> Vec<u8> {
    serde_json::to_vec(&json!({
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
    }))
    .unwrap()
}

/// The message of each load's error, `None` for a load that did not fail.
fn each_fails(errors: Vec<Option<String>>) -> Result<(), String> {
    if errors.iter().all(Option::is_some) {
        Ok(())
    } else {
        Err(format!("failed with {errors:?}"))
    }
}

fn each_not_a_file(errors: Vec<Option<String>>) -> Result<(), String> {
    if errors.iter().all(|e| e.as_deref() == Some("Not a file")) {
        Ok(())
    } else {
        Err(format!("failed with {errors:?}"))
    }
}

// [spec:drt:req:bundle.path-errors+1/test]
#[tokio::test]
async fn an_empty_path_is_an_error() -> Result<(), String> {
    async fn step() -> Vec<Option<String>> {
        vec![
            Bundle::from_path("").await.err().map(|e| e.to_string()),
            (Bundle::metadata_from_path("").await.err()).map(|e| e.to_string()),
        ]
    }
    each_fails(step().await)
}

// [spec:drt:req:bundle.path-errors+1/test]
#[tokio::test]
async fn a_pipeline_json_directory_is_an_error() -> Result<(), String> {
    async fn step() -> Vec<Option<String>> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bundle.drb");
        archive(&path, &[], &["pipeline.json"]).await;
        vec![
            Bundle::from_bundle(&path)
                .await
                .err()
                .map(|e| e.to_string()),
            (Bundle::metadata_from_bundle(&path).await.err()).map(|e| e.to_string()),
        ]
    }
    each_not_a_file(step().await)
}

// [spec:drt:req:bundle.path-errors+1/test]
#[tokio::test]
async fn an_asset_directory_is_an_error() -> Result<(), String> {
    async fn step() -> Vec<Option<String>> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bundle.drb");
        archive(&path, &[("pipeline.json", upper_pipeline())], &["models"]).await;
        let bundle = Bundle::from_bundle(&path).await.expect("the bundle loads");
        let models = bundle.context().load_file("models").await;
        vec![models.err().map(|e| e.to_string())]
    }
    each_not_a_file(step().await)
}
