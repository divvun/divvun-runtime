//! Starting pipelines through the C ABI, forwarding through them and
//! cancelling them.

use std::result::Result;
use std::time::{Duration, Instant};

use serde_json::json;

use super::tests::{Called, bundle_of, calling, loaded, reversing_bundle, run, slice, taken};
use super::*;

/// A cohort of one reading, as a grammar checker's CG stream gives it.
const COHORT: &str = "\"<viessu>\"\n\t\"viessu\" N Sg\n";

/// The pipeline the bundle `bundle` starts with `config`, through
/// [`DRT_Bundle_create`], or the error it fails with.
fn created(bundle: *const Bundle, config: &str) -> Result<usize, String> {
    let Called { returned, error } =
        calling(|e, c| unsafe { DRT_Bundle_create(bundle, slice(config), e, c) });
    match returned.is_null() {
        false => Ok(returned as usize),
        true => Err(error.unwrap()),
    }
}

/// What the pipeline at the address `pipe` gives for `input`.
fn forward(pipe: usize, input: &str) -> Result<Vec<u8>, String> {
    super::tests::forward(pipe as *mut PipelineHandle, input)
}

/// The unit, `utf-8` or `utf-16`, that the positions of the suggest report
/// `output` holds are in.
fn encoding(output: Result<Vec<u8>, String>) -> String {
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

/// What a pipeline gave for two inputs forwarded one after the other, and
/// how long the forward the test timed waited.
struct Timed {
    first: Result<Vec<u8>, String>,
    then: Result<Vec<u8>, String>,
    waited: Duration,
}

// [spec:drt:sem:ffi.pipeline/test]
#[test]
fn pipelines_start_with_their_json_configuration() -> Result<(), String> {
    fn step() -> serde_json::Value {
        let dir = tempfile::tempdir().unwrap();
        crate::modules::divvun::suggest::fixture_tests::write_suggest_bundle(dir.path());
        let bundle = loaded(dir.path());
        let utf16 = r#"{ "suggest": { "encoding": "utf-16" } }"#;

        let mut encodings = Vec::new();
        for config in [utf16, "{}"] {
            let pipe = created(bundle, config).unwrap();
            encodings.push(encoding(forward(pipe, COHORT)));
            unsafe { DRT_PipelineHandle_drop(pipe as *mut PipelineHandle) };
        }
        encodings.push(encoding(run(bundle, COHORT, utf16)));
        encodings.push(encoding(run(bundle, COHORT, "{}")));

        let not_json =
            calling(|e, c| unsafe { DRT_Bundle_create(bundle, slice("{ suggest"), e, c) });
        let refused = [not_json.error, run(bundle, COHORT, "{ suggest").err()];
        unsafe { DRT_Bundle_drop(bundle) };
        json!({ "encodings": encodings, "refused": refused })
    }
    fn assert(seen: serde_json::Value) -> Result<(), String> {
        if seen["encodings"] != json!(["utf-16", "utf-8", "utf-16", "utf-8"]) {
            return Err(format!("{seen:#}"));
        }
        let not_json = "the configuration is not JSON: ";
        for refused in seen["refused"].as_array().map_or(&[][..], Vec::as_slice) {
            if !refused.as_str().is_some_and(|e| e.starts_with(not_json)) {
                return Err(format!("{seen:#}"));
            }
        }
        Ok(())
    }
    assert(step())
}

// [spec:drt:sem:ffi.pipeline/test]
#[test]
fn threads_forward_through_one_pipeline_at_once() -> Result<(), String> {
    /// Each input forwarded, by whichever thread, and what it gave.
    fn step() -> Vec<(String, Called<Option<Vec<u8>>>)> {
        let dir = reversing_bundle();
        let bundle = loaded(dir.path());
        let pipe = created(bundle, "{}").unwrap();

        let threads: Vec<_> = (0..8)
            .map(|thread| {
                std::thread::spawn(move || {
                    (0..20)
                        .map(|n| {
                            let input = format!("{thread}-{n}");
                            let Called { returned, error } = calling(|e, c| unsafe {
                                let pipe = pipe as *mut PipelineHandle;
                                DRT_PipelineHandle_forward(pipe, slice(&input), e, c)
                            });
                            let returned = taken(returned);
                            (input, Called { returned, error })
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let outputs = threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect();
        unsafe {
            DRT_PipelineHandle_drop(pipe as *mut PipelineHandle);
            DRT_Bundle_drop(bundle);
        }
        outputs
    }
    fn assert(outputs: Vec<(String, Called<Option<Vec<u8>>>)>) -> Result<(), String> {
        if outputs.len() != 8 * 20 {
            return Err(format!("{} outputs", outputs.len()));
        }
        for (input, Called { returned, error }) in outputs {
            let reversed: String = input.chars().rev().collect();
            if returned != Some(reversed.into_bytes()) {
                return Err(format!("{input}: {returned:?}, {error:?}"));
            }
        }
        Ok(())
    }
    assert(step())
}

// [spec:drt:req:ffi.pipeline.first-value/test]
#[test]
fn a_forward_gives_the_first_value_as_bytes() -> Result<(), String> {
    fn step() -> serde_json::Value {
        let dir = reversing_bundle();
        let bundle = loaded(dir.path());
        let pipe = created(bundle, "{}").unwrap();
        let reversed = forward(pipe, "åbc");
        unsafe { DRT_PipelineHandle_drop(pipe as *mut PipelineHandle) };
        unsafe { DRT_Bundle_drop(bundle) };

        let dir = tempfile::tempdir().unwrap();
        crate::modules::divvun::suggest::fixture_tests::write_suggest_bundle(dir.path());
        let bundle = loaded(dir.path());
        let ran = calling(|e, c| unsafe {
            DRT_Bundle_runPipeline(bundle, slice(COHORT), slice("{}"), e, c)
        });
        let report = taken(ran.returned).unwrap_or_else(|| panic!("{:?}", ran.error));
        let report: serde_json::Value = serde_json::from_slice(&report).expect("JSON as its text");
        unsafe { DRT_Bundle_drop(bundle) };
        json!({ "reversed": reversed, "report": report })
    }
    fn assert(seen: serde_json::Value) -> Result<(), String> {
        if seen["reversed"] != json!({ "Ok": "cbå".as_bytes() }) {
            return Err(format!("{}", seen["reversed"]));
        }
        if seen["report"]["errors"] != json!([]) {
            return Err(format!("{}", seen["report"]));
        }
        Ok(())
    }
    assert(step())
}

// [spec:drt:req:ffi.pipeline.first-value/test]
#[test]
fn an_error_or_no_value_fails_the_forward() -> Result<(), String> {
    fn step() -> Vec<Called<Option<Vec<u8>>>> {
        let json_entry = bundle_of(json!({
            "entry": { "value_type": "json" },
            "output": { "ref": "#/entry" },
            "commands": {}
        }));
        let silent = trickling(0, 0);
        [json_entry, silent]
            .iter()
            .map(|dir| {
                let bundle = loaded(dir.path());
                let Called { returned, error } = calling(|e, c| unsafe {
                    DRT_Bundle_runPipeline(bundle, slice("abc"), slice("{}"), e, c)
                });
                unsafe { DRT_Bundle_drop(bundle) };
                Called {
                    returned: taken(returned),
                    error,
                }
            })
            .collect()
    }
    fn assert(failed: Vec<Called<Option<Vec<u8>>>>) -> Result<(), String> {
        let expected = [
            "the pipeline takes json, but was given string",
            "the pipeline gave no output",
        ];
        if failed.len() != expected.len() {
            return Err(format!("{} runs", failed.len()));
        }
        for (Called { returned, error }, expected) in failed.into_iter().zip(expected) {
            if returned.is_some() || error.as_deref() != Some(expected) {
                return Err(format!("{returned:?}, {error:?}, not {expected:?}"));
            }
        }
        Ok(())
    }
    assert(step())
}

// [spec:drt:req:ffi.pipeline.first-value/test]
#[test]
fn a_forward_cancels_the_values_after_its_first() -> Result<(), String> {
    fn step() -> Timed {
        let dir = trickling(10, 200);
        let bundle = loaded(dir.path());
        let pipe = created(bundle, "{}").unwrap();

        let first = forward(pipe, "a");
        let started = Instant::now();
        let Called { returned, error } = calling(|e, c| unsafe {
            DRT_PipelineHandle_forward(pipe as *mut PipelineHandle, slice("b"), e, c)
        });
        let waited = started.elapsed();
        unsafe {
            DRT_PipelineHandle_drop(pipe as *mut PipelineHandle);
            DRT_Bundle_drop(bundle);
        }
        Timed {
            first,
            then: taken(returned).ok_or(error.unwrap_or_default()),
            waited,
        }
    }
    fn assert(
        Timed {
            first,
            then,
            waited,
        }: Timed,
    ) -> Result<(), String> {
        let gave = |output: &Result<Vec<u8>, String>, prefix: &[u8]| {
            output.as_ref().is_ok_and(|bytes| bytes.starts_with(prefix))
        };
        if !gave(&first, b"a#") || !gave(&then, b"b#") {
            return Err(format!("{first:?}, then {then:?}"));
        }
        // Had the nine values after the first gone on, they would hold the
        // trickle 1.8 s before it took the next input.
        if waited >= Duration::from_millis(1200) {
            return Err(format!("the next input waited {waited:?}"));
        }
        Ok(())
    }
    assert(step())
}

// [spec:drt:req:ffi.pipeline.cancel/test]
#[test]
fn cancel_fails_waiting_forwards_but_keeps_pipelines() -> Result<(), String> {
    fn step() -> Timed {
        let dir = trickling(1, 1500);
        let bundle = loaded(dir.path());
        let pipe = created(bundle, "{}").unwrap();

        let waiting = std::thread::spawn(move || {
            let started = Instant::now();
            (forward(pipe, "a"), started.elapsed())
        });
        std::thread::sleep(Duration::from_millis(300));
        unsafe { DRT_PipelineHandle_cancel(pipe as *const PipelineHandle) };
        let (first, waited) = waiting.join().unwrap();

        let then = forward(pipe, "b");
        unsafe {
            DRT_PipelineHandle_drop(pipe as *mut PipelineHandle);
            DRT_Bundle_drop(bundle);
        }
        Timed {
            first,
            then,
            waited,
        }
    }
    fn assert(
        Timed {
            first,
            then,
            waited,
        }: Timed,
    ) -> Result<(), String> {
        if first != Err("the pipeline gave no output".to_string()) {
            return Err(format!("the cancelled forward gave {first:?}"));
        }
        if waited >= Duration::from_millis(1200) {
            return Err(format!("the cancelled forward waited {waited:?}"));
        }
        if !then.as_ref().is_ok_and(|bytes| bytes.starts_with(b"b#")) {
            return Err(format!("after cancelling, {then:?}"));
        }
        Ok(())
    }
    assert(step())
}

// [spec:drt:req:ffi.pipeline.latest/test]
#[test]
fn a_replaced_input_ends_without_output_or_error() -> Result<(), String> {
    /// What two inputs gave, the second in the place of the first, then one
    /// that is cancelled, then one whose output is empty.
    fn step() -> Vec<Called<Option<Vec<u8>>>> {
        fn latest(pipe: usize, input: &str) -> Called<Option<Vec<u8>>> {
            let pipe = pipe as *mut PipelineHandle;
            let Called { returned, error } = calling(|e, c| unsafe {
                DRT_PipelineHandle_forwardLatest(pipe, slice(input), e, c)
            });
            Called {
                returned: taken(returned),
                error,
            }
        }
        let wait = || std::thread::sleep(Duration::from_millis(300));
        let dir = trickling(1, 1000);
        let bundle = loaded(dir.path());
        let pipe = created(bundle, "{}").unwrap();
        let first = std::thread::spawn(move || latest(pipe, "a"));
        wait();
        let second = latest(pipe, "ab");
        let third = std::thread::spawn(move || latest(pipe, "abc"));
        wait();
        unsafe { DRT_PipelineHandle_cancel(pipe as *const PipelineHandle) };
        let mut called = vec![first.join().unwrap(), second, third.join().unwrap()];
        unsafe {
            DRT_PipelineHandle_drop(pipe as *mut PipelineHandle);
            DRT_Bundle_drop(bundle);
        }

        let dir = reversing_bundle();
        let bundle = loaded(dir.path());
        let pipe = created(bundle, "{}").unwrap();
        called.push(latest(pipe, ""));
        unsafe {
            DRT_PipelineHandle_drop(pipe as *mut PipelineHandle);
            DRT_Bundle_drop(bundle);
        }
        called
    }
    fn assert(called: Vec<Called<Option<Vec<u8>>>>) -> Result<(), String> {
        let gave: Vec<Option<String>> = called
            .iter()
            .map(|c| (c.returned.as_ref()).map(|b| String::from_utf8_lossy(b).into_owned()))
            .collect();
        let expected = [None, Some("ab#0".to_string()), None, Some(String::new())];
        if gave != expected {
            return Err(format!("{gave:?}"));
        }
        match called.into_iter().find_map(|c| c.error) {
            Some(error) => Err(format!("the error callback was called: {error}")),
            None => Ok(()),
        }
    }
    assert(step())
}
