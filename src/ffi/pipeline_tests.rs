//! Starting pipelines through the C ABI, forwarding through them and
//! cancelling them.

use std::time::{Duration, Instant};

use serde_json::json;

use super::tests::{bundle_of, calling, loaded, reversing_bundle, run, slice};
use super::*;

/// A cohort of one reading, as a grammar checker's CG stream gives it.
const COHORT: &str = "\"<viessu>\"\n\t\"viessu\" N Sg\n";

/// The pipeline the bundle `bundle` starts with `config`, through
/// [`DRT_Bundle_create`], or the error it fails with.
fn created(bundle: *const Bundle, config: &str) -> std::result::Result<usize, String> {
    let (pipe, error) = calling(|e, c| unsafe { DRT_Bundle_create(bundle, slice(config), e, c) });
    match pipe.is_null() {
        false => Ok(pipe as usize),
        true => Err(error.unwrap()),
    }
}

/// What the pipeline at the address `pipe` gives for `input`.
fn forward(pipe: usize, input: &str) -> std::result::Result<Vec<u8>, String> {
    super::tests::forward(pipe as *mut PipelineHandle, input)
}

/// The unit, `utf-8` or `utf-16`, that the positions of the suggest report
/// `output` holds are in.
fn encoding(output: std::result::Result<Vec<u8>, String>) -> String {
    let report: serde_json::Value = serde_json::from_slice(&output.unwrap()).unwrap();
    report["encoding"].as_str().unwrap().to_string()
}

/// A bundle whose pipeline is `debug.trickle` alone, giving `count` values
/// `delay_ms` apart.
fn trickling(count: i64, delay_ms: i64) -> tempfile::TempDir {
    bundle_of(json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "trickle" },
        "commands": {
            "trickle": {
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
    }))
}

// [spec:drt:sem:ffi.pipeline/test]
#[test]
fn pipelines_start_with_their_json_configuration() {
    let dir = tempfile::tempdir().unwrap();
    crate::modules::divvun::suggest::fixture_tests::write_suggest_bundle(dir.path());
    let bundle = loaded(dir.path());
    let utf16 = r#"{ "suggest": { "encoding": "utf-16" } }"#;

    let pipe = created(bundle, utf16).unwrap();
    assert_eq!(encoding(forward(pipe, COHORT)), "utf-16");
    unsafe { DRT_PipelineHandle_drop(pipe as *mut PipelineHandle) };
    let pipe = created(bundle, "{}").unwrap();
    assert_eq!(encoding(forward(pipe, COHORT)), "utf-8");
    unsafe { DRT_PipelineHandle_drop(pipe as *mut PipelineHandle) };
    assert_eq!(encoding(run(bundle, COHORT, utf16)), "utf-16");
    assert_eq!(encoding(run(bundle, COHORT, "{}")), "utf-8");

    let not_json = "the configuration is not JSON: ";
    let error = created(bundle, "{ suggest").unwrap_err();
    assert!(error.starts_with(not_json), "{error}");
    let error = run(bundle, COHORT, "{ suggest").unwrap_err();
    assert!(error.starts_with(not_json), "{error}");
    unsafe { DRT_Bundle_drop(bundle) };
}

// [spec:drt:sem:ffi.pipeline/test]
#[test]
fn threads_forward_through_one_pipeline_at_once() {
    let dir = reversing_bundle();
    let bundle = loaded(dir.path());
    let pipe = created(bundle, "{}").unwrap();

    let threads: Vec<_> = (0..8)
        .map(|thread| {
            std::thread::spawn(move || {
                for n in 0..20 {
                    let input = format!("{thread}-{n}");
                    let reversed: String = input.chars().rev().collect();
                    assert_eq!(forward(pipe, &input), Ok(reversed.into_bytes()));
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    unsafe {
        DRT_PipelineHandle_drop(pipe as *mut PipelineHandle);
        DRT_Bundle_drop(bundle);
    }
}

// [spec:drt:req:ffi.pipeline.first-value/test]
#[test]
fn a_forward_gives_the_first_value_as_bytes() {
    let dir = reversing_bundle();
    let bundle = loaded(dir.path());
    let pipe = created(bundle, "{}").unwrap();
    assert_eq!(forward(pipe, "åbc"), Ok("cbå".as_bytes().to_vec()));
    unsafe { DRT_PipelineHandle_drop(pipe as *mut PipelineHandle) };
    unsafe { DRT_Bundle_drop(bundle) };

    let dir = tempfile::tempdir().unwrap();
    crate::modules::divvun::suggest::fixture_tests::write_suggest_bundle(dir.path());
    let bundle = loaded(dir.path());
    let report = run(bundle, COHORT, "{}").unwrap();
    let report: serde_json::Value = serde_json::from_slice(&report).expect("JSON as its text");
    assert_eq!(report["errors"], json!([]));
    unsafe { DRT_Bundle_drop(bundle) };
}

// [spec:drt:req:ffi.pipeline.first-value/test]
#[test]
fn an_error_or_no_value_fails_the_forward() {
    let json_entry = bundle_of(json!({
        "entry": { "value_type": "json" },
        "output": { "ref": "#/entry" },
        "commands": {}
    }));
    let bundle = loaded(json_entry.path());
    let error = run(bundle, "abc", "{}").unwrap_err();
    assert_eq!(error, "the pipeline takes json, but was given string");
    unsafe { DRT_Bundle_drop(bundle) };

    let silent = trickling(0, 0);
    let bundle = loaded(silent.path());
    assert_eq!(
        run(bundle, "abc", "{}"),
        Err("the pipeline gave no output".to_string())
    );
    unsafe { DRT_Bundle_drop(bundle) };
}

// [spec:drt:req:ffi.pipeline.first-value/test]
#[test]
fn a_forward_cancels_the_values_after_its_first() {
    let dir = trickling(10, 200);
    let bundle = loaded(dir.path());
    let pipe = created(bundle, "{}").unwrap();

    let first = forward(pipe, "a").unwrap();
    assert!(first.starts_with(b"a#"), "{first:?}");
    // Had the nine values after the first gone on, they would hold the
    // trickle 1.8 s before it took the next input.
    let started = Instant::now();
    let next = forward(pipe, "b").unwrap();
    assert!(next.starts_with(b"b#"), "{next:?}");
    let waited = started.elapsed();
    assert!(waited < Duration::from_millis(1200), "{waited:?}");
    unsafe {
        DRT_PipelineHandle_drop(pipe as *mut PipelineHandle);
        DRT_Bundle_drop(bundle);
    }
}

// [spec:drt:req:ffi.pipeline.cancel/test]
#[test]
fn cancel_fails_waiting_forwards_but_keeps_pipelines() {
    let dir = trickling(1, 1500);
    let bundle = loaded(dir.path());
    let pipe = created(bundle, "{}").unwrap();

    let waiting = std::thread::spawn(move || {
        let started = Instant::now();
        (forward(pipe, "a"), started.elapsed())
    });
    std::thread::sleep(Duration::from_millis(300));
    unsafe { DRT_PipelineHandle_cancel(pipe as *const PipelineHandle) };
    let (cancelled, waited) = waiting.join().unwrap();
    assert_eq!(cancelled, Err("the pipeline gave no output".to_string()));
    assert!(waited < Duration::from_millis(1200), "{waited:?}");

    let after = forward(pipe, "b").unwrap();
    assert!(after.starts_with(b"b#"), "{after:?}");
    unsafe {
        DRT_PipelineHandle_drop(pipe as *mut PipelineHandle);
        DRT_Bundle_drop(bundle);
    }
}
