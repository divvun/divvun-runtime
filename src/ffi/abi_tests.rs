//! How strings, handles and bytes cross the C ABI.

use std::ptr::null_mut;
use std::result::Result;
use std::sync::Arc;

use serde_json::json;

use super::tests::{Called, calling, forward, loaded, reversing_bundle, run, slice, taken};
use super::*;

/// The text of what a pipeline gave, or the message it failed with.
pub(super) fn text(output: Result<Vec<u8>, String>) -> Result<String, String> {
    output.map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

// [spec:drt:def:ffi.abi/test]
#[test]
fn the_header_declares_what_the_library_exports() -> Result<(), String> {
    fn step() -> Vec<&'static str> {
        let mut exported: Vec<&str> = exports().iter().map(|(name, _)| *name).collect();
        exported.sort();
        exported
    }
    fn assert(exported: Vec<&'static str>) -> Result<(), String> {
        let header = include_str!("../../bindings/c/divvun_runtime.h");
        let mut declared: Vec<&str> = header
            .lines()
            .filter_map(|line| line.split_once('('))
            .filter_map(|(head, _)| head.split_whitespace().last())
            .filter(|name| name.starts_with("DRT_"))
            .collect();
        declared.sort();
        if declared != exported {
            return Err(format!(
                "the header declares {declared:?}; the library exports {exported:?}"
            ));
        }
        if header.contains("char") {
            return Err("the header has a char, but strings cross as rust_slice_t".into());
        }
        let shared = include_str!("../../crates/divvun-runtime-ffi/src/lib.rs");
        if !shared.contains("\npub use divvun_runtime::ffi::*;\n") {
            return Err("crates/divvun-runtime-ffi does not re-export the C ABI".into());
        }
        Ok(())
    }
    assert(step())
}

/// How many references the bundle `bundle` points to has, the caller's
/// among them.
fn references(bundle: *const Bundle) -> usize {
    unsafe { Arc::increment_strong_count(bundle) };
    let counted = unsafe { Arc::from_raw(bundle) };
    Arc::strong_count(&counted) - 1
}

// [spec:drt:def:ffi.abi.handles/test]
#[test]
fn calls_leave_the_callers_handles_theirs() -> Result<(), String> {
    fn step() -> serde_json::Value {
        let dir = reversing_bundle();
        let bundle = loaded(dir.path());
        let loaded_with = references(bundle);

        let created = calling(|e, c| unsafe { DRT_Bundle_create(bundle, slice("{}"), e, c) });
        assert!(!created.returned.is_null(), "{:?}", created.error);
        let pipe = created.returned.cast_mut();
        let ran = text(run(bundle, "ab", "{}"));
        let locales = calling(|e, c| unsafe { DRT_Bundle_messageLocales(bundle, e, c) });
        let called_with = references(bundle);

        let forwarded = [text(forward(pipe, "abc")), text(forward(pipe, "de"))];
        unsafe {
            DRT_PipelineHandle_drop(pipe);
            DRT_Bundle_drop(bundle);
        }
        json!({
            "references": [loaded_with, called_with],
            "ran": ran,
            "messageLocales failed": locales.error.is_some(),
            "forwarded": forwarded,
        })
    }
    fn assert(seen: serde_json::Value) -> Result<(), String> {
        // One reference before the calls and one after: each call let its
        // own go. The second forward shows the first only borrowed the
        // pipeline. The bundle has no suggest command for messageLocales.
        let expected = json!({
            "references": [1, 1],
            "ran": { "Ok": "ba" },
            "messageLocales failed": true,
            "forwarded": [{ "Ok": "cba" }, { "Ok": "ed" }],
        });
        if seen == expected {
            Ok(())
        } else {
            Err(format!("{seen:#}"))
        }
    }
    assert(step())
}

// [spec:drt:req:ffi.abi.strings/test]
#[test]
fn every_string_is_utf8_with_data() -> Result<(), String> {
    fn step() -> serde_json::Value {
        let dir = reversing_bundle();
        let bundle = loaded(dir.path());
        let created = calling(|e, c| unsafe { DRT_Bundle_create(bundle, slice("{}"), e, c) });
        assert!(!created.returned.is_null(), "{:?}", created.error);
        let pipe = created.returned.cast_mut();
        let ok = || slice("[]");
        let null = || cffi::Slice {
            data: null_mut(),
            len: 0,
        };
        let not_utf8 = || cffi::Slice {
            data: b"a\xffb".as_ptr().cast_mut(),
            len: 3,
        };

        type Call<'a> = Box<dyn Fn(cffi::Slice<u8>) -> Option<String> + 'a>;
        let calls: Vec<(&str, Call)> = vec![
            (
                "bundle_path",
                Box::new(|s| calling(|e, c| unsafe { DRT_Bundle_fromBundle(s, e, c) }).error),
            ),
            (
                "path",
                Box::new(|s| calling(|e, c| unsafe { DRT_Bundle_fromPath(s, e, c) }).error),
            ),
            (
                "input",
                Box::new(|s| {
                    calling(|e, c| unsafe { DRT_PipelineHandle_forward(pipe, s, e, c) }).error
                }),
            ),
            (
                "input",
                Box::new(|s| {
                    calling(|e, c| unsafe { DRT_Bundle_runPipeline(bundle, s, ok(), e, c) }).error
                }),
            ),
            (
                "bundle_path",
                Box::new(|s| {
                    calling(|e, c| unsafe { DRT_Bundle_metadataAttr(s, ok(), e, c) }).error
                }),
            ),
            (
                "key",
                Box::new(|s| {
                    let path = slice("/nowhere/bundle.drb");
                    calling(|e, c| unsafe { DRT_Bundle_metadataAttr(path, s, e, c) }).error
                }),
            ),
            (
                "bundle_path",
                Box::new(|s| calling(|e, c| unsafe { DRT_Bundle_metadataKeys(s, e, c) }).error),
            ),
            (
                "locales",
                Box::new(|s| {
                    calling(|e, c| unsafe { DRT_Bundle_errorPreferences(bundle, s, e, c) }).error
                }),
            ),
            (
                "word",
                Box::new(|s| {
                    calling(|e, c| unsafe { DRT_Bundle_isCorrect(bundle, s, e, c) }).error
                }),
            ),
        ];
        let refusals: Vec<serde_json::Value> = (calls.iter())
            .map(|(name, call)| json!([name, call(null()), call(not_utf8())]))
            .collect();

        let configured = calling(|e, c| unsafe { DRT_Bundle_create(bundle, null(), e, c) });
        assert!(!configured.returned.is_null(), "{:?}", configured.error);
        let configured = configured.returned.cast_mut();
        let forwarded = text(forward(configured, "xy"));
        let ran =
            calling(|e, c| unsafe { DRT_Bundle_runPipeline(bundle, slice("xy"), null(), e, c) });
        let ran = text(taken(ran.returned).ok_or(ran.error.unwrap_or_default()));
        let Called { returned, error } =
            calling(|e, c| unsafe { DRT_Bundle_create(bundle, not_utf8(), e, c) });
        let create_refused = json!([returned.is_null(), error]);
        let Called { returned, error } = calling(|e, c| unsafe {
            DRT_Bundle_runPipeline(bundle, slice("xy"), not_utf8(), e, c)
        });
        let run_refused = json!([taken(returned), error]);

        unsafe {
            DRT_PipelineHandle_drop(configured);
            DRT_PipelineHandle_drop(pipe);
            DRT_Bundle_drop(bundle);
        }
        json!({
            "refusals": refusals,
            "forwarded with null config": forwarded,
            "ran with null config": ran,
            "create refused": create_refused,
            "run refused": run_refused,
        })
    }
    fn assert(seen: serde_json::Value) -> Result<(), String> {
        let starts = |value: &serde_json::Value, prefix: &str| {
            value.as_str().is_some_and(|s| s.starts_with(prefix))
        };
        let refusals = seen["refusals"].as_array().map_or(&[][..], Vec::as_slice);
        if refusals.len() != 9 {
            return Err(format!("{seen:#}"));
        }
        for refusal in refusals {
            let name = refusal[0].as_str().unwrap_or_default();
            let null = format!("argument `{name}` is null");
            let not_utf8 = format!("argument `{name}` is not valid UTF-8: ");
            if refusal[1] != null.as_str() || !starts(&refusal[2], &not_utf8) {
                return Err(format!("{refusal}"));
            }
        }
        let yx = json!({ "Ok": "yx" });
        if seen["forwarded with null config"] != yx || seen["ran with null config"] != yx {
            return Err(format!("null config is not {{}}: {seen:#}"));
        }
        let bad_config = "argument `config` is not valid UTF-8: ";
        let create = &seen["create refused"];
        let run = &seen["run refused"];
        if create[0] != true || !starts(&create[1], bad_config) {
            return Err(format!("create took bad UTF-8: {create}"));
        }
        if !run[0].is_null() || !starts(&run[1], bad_config) {
            return Err(format!("run took bad UTF-8: {run}"));
        }
        Ok(())
    }
    assert(step())
}

// [spec:drt:req:ffi.memory/test]
#[test]
fn a_pipeline_outlives_its_freed_bundle() -> Result<(), String> {
    fn step() -> Vec<Result<String, String>> {
        let dir = reversing_bundle();
        let bundle = loaded(dir.path());
        let created = calling(|e, c| unsafe { DRT_Bundle_create(bundle, slice("{}"), e, c) });
        assert!(!created.returned.is_null(), "{:?}", created.error);
        let pipe = created.returned.cast_mut();
        unsafe { DRT_Bundle_drop(bundle) };

        let forwarded = vec![text(forward(pipe, "abc")), text(forward(pipe, "abc"))];
        unsafe { DRT_PipelineHandle_drop(pipe) };
        forwarded
    }
    fn assert(forwarded: Vec<Result<String, String>>) -> Result<(), String> {
        let cba = || Ok("cba".to_string());
        if forwarded == [cba(), cba()] {
            Ok(())
        } else {
            Err(format!("{forwarded:?}"))
        }
    }
    assert(step())
}
