//! A pipeline handle's inputs: each stream gets its own input's values
//! however inputs overlap, a stream dropped early cancels its input without
//! touching the next, and an input that fails leaves the pipeline running.

use std::sync::Arc;
use std::time::{Duration, Instant};

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::{
    ast::PipelineHandle,
    bundle::Bundle,
    modules::{Error, PipelineValue},
};
use futures_util::{Stream, StreamExt};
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

/// The strings `stream` gives, each value of which must be one.
async fn strings(
    mut stream: impl Stream<Item = Result<PipelineValue, Error>> + Unpin,
) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(value) = stream.next().await {
        match value.expect("the input runs") {
            PipelineValue::String(s) => out.push(s),
            other => panic!("trickle gives strings, not {other}"),
        }
    }
    out
}

/// What a cancelled input gave, how long after its cancel it took to end,
/// and what the input after it gave.
struct Cancelled {
    cancelled: Vec<String>,
    took: Option<Duration>,
    next: Vec<String>,
}

// [spec:drt:req:pipeline.handle.forward+2/test]
#[tokio::test(flavor = "multi_thread")]
async fn inputs_that_overlap_each_get_their_own_values() -> Result<(), String> {
    async fn step() -> Vec<Vec<String>> {
        let (_bundle, handle) = trickle(5, 5).await;
        let run = async |input: &str| {
            let stream = handle.forward(PipelineValue::String(input.into())).await;
            strings(stream).await
        };
        let (a, b, c) = tokio::join!(run("a"), run("b"), run("c"));
        vec![a, b, c]
    }
    each_gets_its_five_values(step().await)
}

// [spec:drt:req:pipeline.handle.drop-stream/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_stream_dropped_early_cancels_its_input_and_spares_the_next() -> Result<(), String> {
    /// The first value of an input whose stream is then dropped, how long
    /// the next input took to give three values, and those values.
    async fn step() -> Cancelled {
        // Uncancelled, the first input would hold the stage for two seconds.
        let (_bundle, handle) = trickle(100, 20).await;
        let mut first = handle.forward(PipelineValue::String("first".into())).await;
        let value = match first.next().await.expect("a value").expect("no error") {
            PipelineValue::String(s) => s,
            other => format!("{other:?}"),
        };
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
        Cancelled {
            cancelled: vec![value],
            took: Some(started.elapsed()),
            next: got,
        }
    }
    spares_the_next(step().await)
}

// [spec:drt:req:pipeline.handle.cancel/test]
#[tokio::test(flavor = "multi_thread")]
async fn cancel_ends_the_inputs_in_flight_and_the_pipeline_runs_on() -> Result<(), String> {
    /// The values an input gave after its cancel, how long it took to end,
    /// if it ended within a second, and what the input after it gave.
    async fn step() -> Cancelled {
        let (_bundle, handle) = trickle(100, 20).await;
        let mut stream = handle.forward(PipelineValue::String("long".into())).await;
        stream.next().await.expect("a value").expect("no error");
        let started = Instant::now();
        handle.cancel().await;
        let mut rest = Vec::new();
        let ended = tokio::time::timeout(Duration::from_secs(1), async {
            while let Some(value) = stream.next().await {
                rest.push(format!("{value:?}"));
            }
        })
        .await;
        let took = ended.ok().map(|()| started.elapsed());
        let after = handle.forward(PipelineValue::String("after".into())).await;
        Cancelled {
            cancelled: rest,
            took,
            next: strings(after).await,
        }
    }
    cancel_ends_its_input_soon(step().await)
}

// [spec:drt:sem:pipeline.handle.failure/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_input_that_fails_leaves_the_pipeline_running() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let (_bundle, handle) = trickle_taking("json", 3, 1).await;
        let mut stream = handle
            .forward(PipelineValue::Json(json!({ "not": "a string" })))
            .await;
        let first_err = stream.next().await.expect("an item").is_err();
        let ended = stream.next().await.is_none();

        let mut stream = handle
            .forward(PipelineValue::Json(json!({ "still": "running" })))
            .await;
        let second = match stream.next().await.expect("an item") {
            Ok(value) => format!("ok: {value}"),
            Err(error) => error.to_string(),
        };
        vec![
            format!("first err: {first_err}"),
            format!("ended: {ended}"),
            second,
        ]
    }
    leaves_the_pipeline_running(step().await)
}

// [spec:drt:req:pipeline.handle.in-flight+1/test]
// [spec:drt:req:pipeline.handle.forward+2/test]
#[tokio::test(flavor = "multi_thread")]
async fn many_overlapping_inputs_each_get_their_values() -> Result<(), String> {
    async fn step() -> Vec<Vec<String>> {
        let (_bundle, handle) = trickle(1, 0).await;
        let inputs: Vec<String> = (0..64).map(|i| format!("input{i}")).collect();
        let outputs = inputs.iter().map(async |input| {
            let stream = handle.forward(PipelineValue::String(input.clone())).await;
            strings(stream).await
        });
        futures_util::future::join_all(outputs).await
    }
    each_of_64_gets_its_value(step().await)
}

// [spec:drt:req:pipeline.handle.lossless/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_reader_gets_all_10000_values() -> Result<(), String> {
    async fn step() -> Vec<String> {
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
        got
    }
    loses_none_of_10000(step().await)
}

// [spec:drt:req:pipeline.handle.lossless/test]
// [spec:drt:req:pipeline.handle.routing/test]
#[tokio::test(flavor = "multi_thread")]
async fn overlapping_inputs_read_slowly_each_get_their_own() -> Result<(), String> {
    async fn step() -> Vec<Vec<String>> {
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
        let outputs = inputs.iter().map(async |input| {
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
        });
        futures_util::future::join_all(outputs).await
    }
    each_of_64_gets_its_20_values(step().await)
}

// [spec:drt:req:pipeline.handle.routing/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_stream_never_read_holds_up_no_other() -> Result<(), String> {
    /// What each of 30 inputs gave while one stream went unread, then what
    /// the unread one gave.
    async fn step() -> Vec<Vec<String>> {
        let (_bundle, handle) = trickle(300, 0).await;
        let unread = handle.forward(PipelineValue::String("unread".into())).await;
        let others: Vec<String> = (0..30).map(|i| format!("other{i}")).collect();
        let others = others.iter().map(async |input| {
            let stream = handle.forward(PipelineValue::String(input.clone())).await;
            strings(stream).await
        });
        let mut outputs = tokio::time::timeout(
            Duration::from_secs(10),
            futures_util::future::join_all(others),
        )
        .await
        .expect("the other inputs end while one stream goes unread");
        outputs.push(strings(unread).await);
        outputs
    }
    none_waits_for_the_unread(step().await)
}

// [spec:drt:req:pipeline.handle.cancel/test]
#[tokio::test(flavor = "multi_thread")]
async fn cancel_is_prompt_with_inputs_queued_behind() -> Result<(), String> {
    /// What an input and the 15 queued behind it gave after their cancel,
    /// how long they took to end, if they did within a second, and what
    /// the input after them gave.
    async fn step() -> Cancelled {
        let (_bundle, handle) = trickle(100, 20).await;
        let mut long = handle.forward(PipelineValue::String("long".into())).await;
        long.next().await.expect("a value").expect("no error");
        let mut queued = vec![long];
        for i in 0..15 {
            let input = PipelineValue::String(format!("queued{i}"));
            queued.push(handle.forward(input).await);
        }
        let started = Instant::now();
        handle.cancel().await;
        let mut rest = Vec::new();
        let ended = tokio::time::timeout(Duration::from_secs(1), async {
            for stream in &mut queued {
                while let Some(value) = stream.next().await {
                    rest.push(format!("{value:?}"));
                }
            }
        })
        .await;
        let took = ended.ok().map(|()| started.elapsed());
        let after = handle.forward(PipelineValue::String("after".into())).await;
        Cancelled {
            cancelled: rest,
            took,
            next: strings(after).await,
        }
    }
    cancel_ends_the_queued_soon(step().await)
}

/// The input that ran to its end, those it took the place of, and how long
/// all of them took to end, if they did within five seconds.
struct Latest {
    replaced: Vec<Vec<String>>,
    latest: Vec<String>,
    took: Option<Duration>,
}

// [spec:drt:req:pipeline.handle.latest/test]
#[tokio::test(flavor = "multi_thread")]
async fn the_latest_input_replaces_all_before_it() -> Result<(), String> {
    /// 16 inputs in flight, as many as there may be, and one waiting to go
    /// in, then the latest.
    async fn step() -> Latest {
        // Left to run, the inputs before the latest would take eight seconds.
        let (_bundle, handle) = trickle(5, 100).await;
        let handle = Arc::new(handle);
        let mut before = Vec::new();
        for i in 0..16 {
            let input = PipelineValue::String(format!("in flight {i}"));
            before.push(tokio::spawn(strings(handle.forward(input).await)));
        }
        let waiting = Arc::clone(&handle);
        before.push(tokio::spawn(async move {
            let input = PipelineValue::String("waiting".into());
            strings(waiting.forward(input).await).await
        }));
        tokio::time::sleep(Duration::from_millis(50)).await;

        let started = Instant::now();
        let ran = tokio::time::timeout(Duration::from_secs(5), async {
            let input = PipelineValue::String("latest".into());
            let latest = strings(handle.forward_latest(input).await).await;
            let mut replaced = Vec::new();
            for input in before {
                replaced.push(input.await.unwrap());
            }
            (replaced, latest)
        })
        .await;
        let took = ran.is_ok().then(|| started.elapsed());
        let (replaced, latest) = ran.unwrap_or_default();
        Latest {
            replaced,
            latest,
            took,
        }
    }
    only_the_latest_ran(step().await)
}

// [spec:drt:req:pipeline.handle.latest/test]
#[tokio::test(flavor = "multi_thread")]
async fn calls_at_once_leave_the_last_one_running() -> Result<(), String> {
    /// 100 inputs, given one after another from tasks that overlap, each
    /// taking the place of those before it.
    async fn step() -> Latest {
        // Left to run, each input would take a second.
        let (_bundle, handle) = trickle(5, 200).await;
        let handle = Arc::new(handle);
        let started = Instant::now();
        let mut given = Vec::new();
        for i in 0..100 {
            let handle = Arc::clone(&handle);
            given.push(tokio::spawn(async move {
                let input = PipelineValue::String(format!("{i}"));
                strings(handle.forward_latest(input).await).await
            }));
        }
        let ran = tokio::time::timeout(
            Duration::from_secs(5),
            futures_util::future::join_all(given),
        )
        .await;
        let took = ran.is_ok().then(|| started.elapsed());
        let mut outputs: Vec<Vec<String>> = (ran.into_iter().flatten())
            .map(|output| output.unwrap())
            .collect();
        outputs.sort_by_key(Vec::len);
        let latest = outputs.pop().unwrap_or_default();
        Latest {
            replaced: outputs,
            latest,
            took,
        }
    }
    one_ran_to_its_end(step().await)
}

// [spec:drt:req:pipeline.handle.latest/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_input_of_another_type_replaces_nothing() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let (_bundle, handle) = trickle(3, 20).await;
        let running = handle.forward(PipelineValue::String("a".into())).await;
        let mut refused = handle.forward_latest(PipelineValue::Json(json!(1))).await;
        let error = refused.next().await.expect("an item").unwrap_err();
        let mut seen = strings(running).await;
        seen.push(error.to_string());
        seen
    }
    refused_and_the_other_ran(step().await)
}

fn only_the_latest_ran(
    Latest {
        replaced,
        latest,
        took,
    }: Latest,
) -> Result<(), String> {
    let Some(took) = took else {
        return Err("the inputs did not end within five seconds".into());
    };
    if latest != values("latest", 5) {
        return Err(format!("the latest input gave {latest:?}"));
    }
    let Some((waiting, in_flight)) = replaced.split_last() else {
        return Err("no input came before the latest".into());
    };
    if !waiting.is_empty() {
        return Err(format!("the input still waiting ran: {waiting:?}"));
    }
    if let Some(ended) = in_flight.iter().find(|output| output.len() == 5) {
        return Err(format!("{ended:?} ran to its end"));
    }
    if took > Duration::from_millis(1500) {
        return Err(format!("the latest input took {took:?}"));
    }
    Ok(())
}

fn one_ran_to_its_end(
    Latest {
        replaced,
        latest,
        took,
    }: Latest,
) -> Result<(), String> {
    let Some(took) = took else {
        return Err("the inputs did not end within five seconds".into());
    };
    if latest.len() != 5 || replaced.len() != 99 {
        return Err(format!("{latest:?} ran, in place of {}", replaced.len()));
    }
    if let Some(ended) = replaced.iter().find(|output| output.len() == 5) {
        return Err(format!("{ended:?} ran to its end too"));
    }
    if took > Duration::from_millis(3000) {
        return Err(format!("the last input took {took:?}"));
    }
    Ok(())
}

fn refused_and_the_other_ran(seen: Vec<String>) -> Result<(), String> {
    let mut want = values("a", 3);
    want.push("the pipeline takes string, but was given json".into());
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:?}"))
    }
}

fn each_gets_its_five_values(outputs: Vec<Vec<String>>) -> Result<(), String> {
    let want = [values("a", 5), values("b", 5), values("c", 5)];
    if outputs == want {
        Ok(())
    } else {
        Err(format!("{outputs:?}"))
    }
}

fn spares_the_next(
    Cancelled {
        cancelled,
        took,
        next,
    }: Cancelled,
) -> Result<(), String> {
    if cancelled != ["first#0"] {
        return Err(format!("the first input gave {cancelled:?}"));
    }
    if next != values("next", 3) {
        return Err(format!("only the next input's values, not {next:?}"));
    }
    match took {
        Some(took) if took < Duration::from_millis(800) => Ok(()),
        _ => Err(format!(
            "the next input waited {took:?}, so the first was not cancelled"
        )),
    }
}

fn cancel_ends_its_input_soon(
    Cancelled {
        cancelled,
        took,
        next,
    }: Cancelled,
) -> Result<(), String> {
    let Some(took) = took else {
        return Err("the stream did not end within a second of cancel".into());
    };
    if cancelled.len() >= 5 {
        return Err(format!("{} values came after the cancel", cancelled.len()));
    }
    if took >= Duration::from_millis(500) {
        return Err(format!("the stream ended {took:?} after the cancel"));
    }
    if next != values("after", 100) {
        return Err(format!("the pipeline did not run on: {next:?}"));
    }
    Ok(())
}

fn cancel_ends_the_queued_soon(
    Cancelled {
        cancelled,
        took,
        next,
    }: Cancelled,
) -> Result<(), String> {
    match took {
        Some(took) if took < Duration::from_millis(500) => {}
        _ => {
            return Err(format!(
                "the streams ended {took:?} after cancel, giving {cancelled:?}"
            ));
        }
    }
    if next != values("after", 100) {
        return Err(format!("the pipeline did not run on: {next:?}"));
    }
    Ok(())
}

fn leaves_the_pipeline_running(seen: Vec<String>) -> Result<(), String> {
    let [first_err, ended, second] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if first_err != "first err: true" {
        return Err("a JSON input to a string command should fail".into());
    }
    if ended != "ended: true" {
        return Err("the failed input's stream should end".into());
    }
    if !second.contains("Could not convert input to string") {
        return Err(format!(
            "the next input reaches the command, not a stopped pipeline: {second}"
        ));
    }
    Ok(())
}

fn each_of_64_gets_its_value(outputs: Vec<Vec<String>>) -> Result<(), String> {
    let want: Vec<Vec<String>> = (0..64).map(|i| values(&format!("input{i}"), 1)).collect();
    if outputs == want {
        Ok(())
    } else {
        Err(format!("{outputs:?}"))
    }
}

fn loses_none_of_10000(got: Vec<String>) -> Result<(), String> {
    if got == values("many", 10_000) {
        Ok(())
    } else {
        Err(format!("{} values, ending {:?}", got.len(), got.last()))
    }
}

fn each_of_64_gets_its_20_values(outputs: Vec<Vec<String>>) -> Result<(), String> {
    let want = (0..64).map(|i| {
        (0..20)
            .map(move |n| format!("input{i}#{n}#0"))
            .collect::<Vec<_>>()
    });
    for (output, want) in outputs.iter().zip(want) {
        if *output != want {
            return Err(format!("{output:?} is not {want:?}"));
        }
    }
    match outputs.len() {
        64 => Ok(()),
        n => Err(format!("{n} outputs for 64 inputs")),
    }
}

fn none_waits_for_the_unread(outputs: Vec<Vec<String>>) -> Result<(), String> {
    let want = (0..30)
        .map(|i| values(&format!("other{i}"), 300))
        .chain([values("unread", 300)]);
    for (output, want) in outputs.iter().zip(want) {
        if *output != want {
            return Err(format!("{} values, not {want:?}", output.len()));
        }
    }
    match outputs.len() {
        31 => Ok(()),
        n => Err(format!("{n} outputs for 31 inputs")),
    }
}
