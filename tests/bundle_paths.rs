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

// [spec:drt:req:bundle.path-errors+1/test]
#[tokio::test]
async fn an_empty_path_is_an_error() {
    assert!(Bundle::from_path("").await.is_err());
    assert!(Bundle::metadata_from_path("").await.is_err());
}

// [spec:drt:req:bundle.path-errors+1/test]
#[tokio::test]
async fn a_pipeline_json_directory_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bundle.drb");
    archive(&path, &[], &["pipeline.json"]).await;

    for error in [
        Bundle::from_bundle(&path).await.err(),
        Bundle::metadata_from_bundle(&path).await.err(),
    ] {
        let error = error.expect("a directory is not a pipeline.json");
        assert_eq!(error.to_string(), "Not a file");
    }
}

// [spec:drt:req:bundle.path-errors+1/test]
#[tokio::test]
async fn an_asset_directory_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bundle.drb");
    archive(&path, &[("pipeline.json", upper_pipeline())], &["models"]).await;

    let bundle = Bundle::from_bundle(&path).await.expect("the bundle loads");
    let error = bundle
        .context()
        .load_file("models")
        .await
        .expect_err("a directory is not a file");
    assert_eq!(error.to_string(), "Not a file");
}
