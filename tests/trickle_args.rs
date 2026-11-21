#![cfg(feature = "fs")]

use divvun_runtime::bundle::Bundle;
use serde_json::json;

async fn load_trickle(count: i64, delay_ms: i64) -> Result<Bundle, divvun_runtime::bundle::Error> {
    let pipeline = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "t" },
        "commands": {
            "t": {
                "module": "debug",
                "command": "trickle",
                "args": {
                    "count": { "type": "int", "value": count },
                    "delay_ms": { "type": "int", "value": delay_ms }
                },
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    });
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("pipeline.json"),
        serde_json::to_vec(&pipeline).unwrap(),
    )
    .unwrap();
    Bundle::from_path(dir.path()).await
}

fn refusal(result: Result<Bundle, divvun_runtime::bundle::Error>) -> (String, Option<String>) {
    match result {
        Ok(_) => panic!("debug.trickle was built with a negative argument"),
        Err(error) => (
            error.to_string(),
            miette::Diagnostic::help(&error).map(|h| h.to_string()),
        ),
    }
}

// [spec:drt:req:debug.trickle.args/test]
#[tokio::test]
async fn negative_count_is_refused_at_count() {
    let (message, help) = refusal(load_trickle(-1, 0).await);
    assert!(message.contains("-1"), "{message}");
    assert_eq!(
        help.as_deref(),
        Some("at pipeline.json:/commands/t/args/count")
    );
}

// [spec:drt:req:debug.trickle.args/test]
#[tokio::test]
async fn negative_delay_is_refused_at_delay_ms() {
    let (message, help) = refusal(load_trickle(1, -5).await);
    assert!(message.contains("-5"), "{message}");
    assert_eq!(
        help.as_deref(),
        Some("at pipeline.json:/commands/t/args/delay_ms")
    );
}

// [spec:drt:req:debug.trickle.args/test]
#[tokio::test]
async fn zero_count_and_delay_are_built() {
    load_trickle(0, 0)
        .await
        .expect("zero is a count and a delay");
}
