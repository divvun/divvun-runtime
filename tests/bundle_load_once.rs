#![cfg(all(unix, feature = "fs"))]

use std::{process::Command, time::Duration};

use divvun_runtime::bundle::Bundle;
use serde_json::json;

// [spec:drt:req:bundle.load+1/test]
/// The bundle's `pipeline.json` is a FIFO, which gives its contents to one
/// reader only: a load that opened it a second time would wait there for a
/// writer that never comes.
#[tokio::test(flavor = "multi_thread")]
async fn loading_a_bundle_reads_pipeline_json_once() {
    let pipeline = json!({
        "version": 1,
        "default": "check",
        "pipelines": {
            "check": {
                "entry": { "value_type": "string" },
                "output": { "ref": "#/entry" },
                "commands": {}
            }
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("pipeline.json");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo runs")
            .success()
    );
    let writer = std::thread::spawn({
        let fifo = fifo.clone();
        move || std::fs::write(fifo, serde_json::to_vec(&pipeline).unwrap())
    });

    let loaded = tokio::time::timeout(Duration::from_secs(10), Bundle::from_path(dir.path())).await;
    writer
        .join()
        .unwrap()
        .expect("the bundle's reader takes the contents");
    let Ok(loaded) = loaded else {
        // Opening the FIFO to write lets the waiting read see its end, so the
        // runtime's blocking thread finishes and the test can end.
        drop(std::fs::OpenOptions::new().write(true).open(&fifo));
        panic!("loading the bundle read pipeline.json more than once");
    };
    let bundle = loaded.expect("the bundle loads");
    assert_eq!(bundle.list_pipelines(), ["check"]);
    assert!(bundle.definition().commands.is_empty());
}
