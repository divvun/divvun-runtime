//! A pipeline handle's inputs: each stream gets its own input's values
//! however inputs overlap, a stream dropped early cancels its input without
//! touching the next, and an input that fails leaves the pipeline running.

use std::time::{Duration, Instant};

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::{ast::PipelineHandle, bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use serde_json::json;

/// A bundle whose one pipeline trickles `count` values out of each input,
/// `delay_ms` apart.
async fn trickle(count: u32, delay_ms: u64) -> (Bundle, PipelineHandle) {
    trickle_taking("string", count, delay_ms).await
}

async fn trickle_taking(value_type: &str, count: u32, delay_ms: u64) -> (Bundle, PipelineHandle) {
    start(json!({
        "entry": { "value_type": value_type },
        "output": { "ref": "trickle" },
        "commands": { "trickle": trickle_command("#/entry", count, delay_ms) }
    }))
    .await
}

/// A `debug.trickle` command as `pipeline.json` gives it, giving `count`
/// values, `delay_ms` apart, for each value of the command or entry `input`.
fn trickle_command(input: &str, count: u32, delay_ms: u64) -> serde_json::Value {
    json!({
        "module": "debug",
        "command": "trickle",
        "args": {
            "count": { "type": "int", "value": count },
            "delay_ms": { "type": "int", "value": delay_ms }
        },
        "input": { "ref": input },
        "returns": "string"
    })
}

/// Loads a bundle in memory whose one pipeline is `pipeline`, and starts it.
async fn start(pipeline: serde_json::Value) -> (Bundle, PipelineHandle) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("trickle.drb");
    let mut writer = BoxFileWriter::create_with_alignment(&path, 16)
        .await
        .unwrap();
    writer
        .insert(
            &CompressionConfig::new(Compression::Stored),
            BoxPath::new("pipeline.json").unwrap(),
            &mut std::io::Cursor::new(serde_json::to_vec(&pipeline).unwrap()),
            Default::default(),
        )
        .await
        .unwrap();
    writer.finish().await.unwrap();
    let bundle = Bundle::from_bytes(std::fs::read(&path).unwrap())
        .await
        .expect("the bundle loads");
    let handle = bundle.create(json!({})).await.expect("a pipeline");
    (bundle, handle)
}

fn values(input: &str, count: u32) -> Vec<String> {
    (0..count).map(|i| format!("{input}#{i}")).collect()
}

async fn collect(handle: &PipelineHandle, input: &str) -> Vec<String> {
    let mut stream = handle.forward(PipelineValue::String(input.into())).await;
    let mut out = Vec::new();
    while let Some(value) = stream.next().await {
        match value.expect("the input runs") {
            PipelineValue::String(s) => out.push(s),
            other => panic!("trickle gives strings, not {other}"),
        }
    }
    out
}

// [spec:drt:req:pipeline.handle.forward+2/test]
#[tokio::test(flavor = "multi_thread")]
async fn inputs_that_overlap_each_get_their_own_values() {
    let (_bundle, handle) = trickle(5, 5).await;
    let (a, b, c) = tokio::join!(
        collect(&handle, "a"),
        collect(&handle, "b"),
        collect(&handle, "c")
    );
    assert_eq!(a, values("a", 5));
    assert_eq!(b, values("b", 5));
    assert_eq!(c, values("c", 5));
}

// [spec:drt:req:pipeline.handle.drop-stream/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_stream_dropped_early_cancels_its_input_and_spares_the_next() {
    // Uncancelled, the first input would hold the stage for two seconds.
    let (_bundle, handle) = trickle(100, 20).await;
    let mut first = handle.forward(PipelineValue::String("first".into())).await;
    let value = first.next().await.expect("a value").expect("no error");
    assert!(matches!(value, PipelineValue::String(ref s) if s == "first#0"));
    drop(first);

    let started = Instant::now();
    let mut next = handle.forward(PipelineValue::String("next".into())).await;
    let mut got = Vec::new();
    while got.len() < 3 {
        match next.next().await.expect("a value").expect("no error") {
            PipelineValue::String(s) => got.push(s),
            other => panic!("trickle gives strings, not {other}"),
        }
    }
    assert_eq!(got, values("next", 3), "only the next input's values");
    assert!(
        started.elapsed() < Duration::from_millis(800),
        "the next input waited {:?}, so the first was not cancelled",
        started.elapsed()
    );
}

// [spec:drt:req:pipeline.handle.cancel/test]
#[tokio::test(flavor = "multi_thread")]
async fn cancel_ends_the_inputs_in_flight_and_the_pipeline_runs_on() {
    let (_bundle, handle) = trickle(100, 20).await;
    let mut stream = handle.forward(PipelineValue::String("long".into())).await;
    stream.next().await.expect("a value").expect("no error");
    let started = Instant::now();
    handle.cancel().await;
    let rest = tokio::time::timeout(Duration::from_secs(1), async {
        let mut rest = 0;
        while stream.next().await.is_some() {
            rest += 1;
        }
        rest
    })
    .await
    .expect("the stream ends soon after cancel");
    assert!(rest < 5, "{rest} values came after the cancel");
    assert!(started.elapsed() < Duration::from_millis(500));

    assert_eq!(collect(&handle, "after").await, values("after", 100));
}

// [spec:drt:sem:pipeline.handle.failure/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_input_that_fails_leaves_the_pipeline_running() {
    let (_bundle, handle) = trickle_taking("json", 3, 1).await;
    let mut stream = handle
        .forward(PipelineValue::Json(json!({ "not": "a string" })))
        .await;
    let error = stream.next().await.expect("an item");
    assert!(error.is_err(), "a JSON input to a string command fails");
    assert!(
        stream.next().await.is_none(),
        "the failed input's stream ends"
    );
    let mut stream = handle
        .forward(PipelineValue::Json(json!({ "still": "running" })))
        .await;
    let error = match stream.next().await.expect("an item") {
        Ok(value) => panic!("trickle took JSON and gave {value}"),
        Err(error) => error.to_string(),
    };
    assert!(
        error.contains("Could not convert input to string"),
        "the next input reaches the command, not a stopped pipeline: {error}"
    );
}

// [spec:drt:req:pipeline.handle.in-flight+1/test]
// [spec:drt:req:pipeline.handle.forward+2/test]
#[tokio::test(flavor = "multi_thread")]
async fn many_overlapping_inputs_each_get_their_values() {
    let (_bundle, handle) = trickle(1, 0).await;
    let inputs: Vec<String> = (0..64).map(|i| format!("input{i}")).collect();
    let outputs =
        futures_util::future::join_all(inputs.iter().map(|input| collect(&handle, input))).await;
    for (input, output) in inputs.iter().zip(outputs) {
        assert_eq!(output, values(input, 1));
    }
}

// [spec:drt:req:pipeline.handle.lossless/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_reader_gets_all_10000_values() {
    let (_bundle, handle) = trickle(10_000, 0).await;
    let mut stream = handle.forward(PipelineValue::String("many".into())).await;
    let mut got = Vec::new();
    while let Some(value) = stream.next().await {
        match value.expect("no value is lost") {
            PipelineValue::String(s) => got.push(s),
            other => panic!("trickle gives strings, not {other}"),
        }
        if got.len() == 1 {
            // The stage gives the rest meanwhile.
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    assert_eq!(got, values("many", 10_000));
}

// [spec:drt:req:pipeline.handle.lossless/test]
// [spec:drt:req:pipeline.handle.routing/test]
#[tokio::test(flavor = "multi_thread")]
async fn overlapping_inputs_read_slowly_each_get_their_own() {
    let (_bundle, handle) = start(json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "suffix" },
        "commands": {
            "many": trickle_command("#/entry", 20, 0),
            "suffix": trickle_command("many", 1, 0)
        }
    }))
    .await;
    let inputs: Vec<String> = (0..64).map(|i| format!("input{i}")).collect();
    let outputs = futures_util::future::join_all(inputs.iter().map(async |input| {
        let mut stream = handle.forward(PipelineValue::String(input.clone())).await;
        let mut out = Vec::new();
        while let Some(value) = stream.next().await {
            match value.expect("no value is lost") {
                PipelineValue::String(s) => out.push(s),
                other => panic!("trickle gives strings, not {other}"),
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        out
    }))
    .await;
    for (input, output) in inputs.iter().zip(outputs) {
        let expected: Vec<String> = (0..20).map(|i| format!("{input}#{i}#0")).collect();
        assert_eq!(output, expected);
    }
}

// [spec:drt:req:pipeline.handle.routing/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_stream_never_read_holds_up_no_other() {
    let (_bundle, handle) = trickle(300, 0).await;
    let mut unread = handle.forward(PipelineValue::String("unread".into())).await;
    let others: Vec<String> = (0..30).map(|i| format!("other{i}")).collect();
    let outputs = tokio::time::timeout(
        Duration::from_secs(10),
        futures_util::future::join_all(others.iter().map(|input| collect(&handle, input))),
    )
    .await
    .expect("the other inputs end while one stream goes unread");
    for (input, output) in others.iter().zip(outputs) {
        assert_eq!(output, values(input, 300));
    }

    let mut got = Vec::new();
    while let Some(value) = unread.next().await {
        match value.expect("no value is lost") {
            PipelineValue::String(s) => got.push(s),
            other => panic!("trickle gives strings, not {other}"),
        }
    }
    assert_eq!(got, values("unread", 300));
}

// [spec:drt:req:pipeline.handle.cancel/test]
#[tokio::test(flavor = "multi_thread")]
async fn cancel_is_prompt_with_inputs_queued_behind() {
    let (_bundle, handle) = trickle(100, 20).await;
    let mut long = handle.forward(PipelineValue::String("long".into())).await;
    long.next().await.expect("a value").expect("no error");
    let mut queued = Vec::new();
    for i in 0..15 {
        queued.push(
            handle
                .forward(PipelineValue::String(format!("queued{i}")))
                .await,
        );
    }
    let started = Instant::now();
    handle.cancel().await;
    let ends = tokio::time::timeout(Duration::from_secs(1), async {
        while long.next().await.is_some() {}
        for stream in &mut queued {
            while stream.next().await.is_some() {}
        }
    })
    .await;
    assert!(ends.is_ok(), "the streams did not end soon after cancel");
    assert!(started.elapsed() < Duration::from_millis(500));

    assert_eq!(collect(&handle, "after").await, values("after", 100));
}
