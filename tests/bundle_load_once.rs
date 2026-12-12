#![cfg(all(unix, feature = "fs"))]

use std::{process::Command, time::Duration};

use divvun_runtime::bundle::Bundle;
use serde_json::json;

/// The loaded bundle's pipelines, as `Debug`, and how many commands its
/// pipeline has; or how loading failed.
fn loads_its_one_pipeline(loaded: Result<[String; 2], String>) -> Result<(), String> {
    let [pipelines, commands] = loaded?;
    if (pipelines.as_str(), commands.as_str()) == (r#"["check"]"#, "0") {
        Ok(())
    } else {
        Err(format!("pipelines {pipelines}, with {commands} commands"))
    }
}

// [spec:drt:req:bundle.load+1/test]
/// The bundle's `pipeline.json` is a FIFO, which gives its contents to one
/// reader only: a load that opened it a second time would wait there for a
/// writer that never comes.
#[tokio::test(flavor = "multi_thread")]
async fn loading_a_bundle_reads_pipeline_json_once() -> Result<(), String> {
    async fn step() -> Result<[String; 2], String> {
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
        let made = Command::new("mkfifo").arg(&fifo).status();
        assert!(made.expect("mkfifo runs").success());
        let writer = std::thread::spawn({
            let fifo = fifo.clone();
            move || std::fs::write(fifo, serde_json::to_vec(&pipeline).unwrap())
        });

        let loaded =
            tokio::time::timeout(Duration::from_secs(10), Bundle::from_path(dir.path())).await;
        writer
            .join()
            .unwrap()
            .expect("the bundle's reader takes the contents");
        let Ok(loaded) = loaded else {
            // Opening the FIFO to write lets the waiting read see its end, so the
            // runtime's blocking thread finishes and the test can end.
            drop(std::fs::OpenOptions::new().write(true).open(&fifo));
            return Err("loading the bundle read pipeline.json more than once".into());
        };
        let bundle = loaded.map_err(|e| format!("the bundle fails to load: {e}"))?;
        let pipelines = bundle.list_pipelines();
        let commands = bundle.definition().commands.len();
        Ok([format!("{pipelines:?}"), commands.to_string()])
    }
    loads_its_one_pipeline(step().await)
}
