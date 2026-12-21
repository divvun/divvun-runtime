//! How strings, handles and bytes cross the C ABI.

use std::ptr::null_mut;
use std::result::Result;
use std::sync::Arc;

use serde_json::json;

use super::tests::{
    Called, calling, context, forward, keep_error, loaded, reversing_bundle, run, slice, taken,
};
use super::*;

/// The text of what a pipeline gave, or the message it failed with.
pub(super) fn text(output: Result<Vec<u8>, String>) -> Result<String, String> {
    output.map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

// [spec:drt:def:ffi.abi+1/test]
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

// [spec:drt:req:ffi.abi.strings+1/test]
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

fn doc_block_for<'a>(lines: &'a [&'a str], name: &str) -> Vec<&'a str> {
    let decl = lines
        .iter()
        .position(|line| {
            line.contains(&format!("fn {name}("))
                && (line.starts_with("pub ") || line.starts_with("pub("))
        })
        .unwrap_or_else(|| panic!("declaration for {name} in src/ffi.rs"));
    let mut start = decl;
    while start > 0 {
        let prev = lines[start - 1].trim();
        if prev.starts_with("///") || prev.starts_with("#[") || prev.starts_with("//") {
            start -= 1;
        } else {
            break;
        }
    }
    lines[start..decl].to_vec()
}

fn module_denies_missing_docs(findings: Vec<String>) -> Result<(), String> {
    if findings == ["#![deny(missing_docs)]"] {
        Ok(())
    } else {
        Err(format!("missing_docs findings: {findings:?}"))
    }
}

// [spec:drt:req:ffi.abi.documented/test]
#[test]
fn the_module_denies_undocumented_functions() -> Result<(), String> {
    fn step() -> Vec<String> {
        let src = include_str!("../ffi.rs");
        let lines: Vec<&str> = src.lines().collect();
        let mut findings: Vec<String> = lines
            .iter()
            .filter(|line| line.starts_with("#![") && line.contains("missing_docs"))
            .map(|line| (*line).to_string())
            .collect();
        for (name, _) in exports() {
            let has_doc = doc_block_for(&lines, name)
                .iter()
                .any(|line| line.trim().starts_with("///"));
            if !has_doc {
                findings.push(format!("undocumented: {name}"));
            }
        }
        findings
    }
    module_denies_missing_docs(step())
}

fn every_export_unsafe_and_documented(issues: Vec<String>) -> Result<(), String> {
    if issues.is_empty() {
        Ok(())
    } else {
        Err(format!("unsafe ABI issues: {issues:?}"))
    }
}

// [spec:drt:req:ffi.abi.unsafe/test]
#[test]
fn c_abi_functions_are_unsafe_with_safety_docs() -> Result<(), String> {
    fn step() -> Vec<String> {
        let mut issues = Vec::new();
        let bundle = unsafe { DRT_Bundle_fromPath(slice("/nowhere"), None, null_mut()) };
        if !bundle.is_null() {
            issues.push("DRT_Bundle_fromPath loaded /nowhere".into());
        }
        let src = include_str!("../ffi.rs");
        let lines: Vec<&str> = src.lines().collect();
        for (name, _) in exports() {
            let has_safety = doc_block_for(&lines, name)
                .iter()
                .any(|line| line.trim() == "/// # Safety");
            if !has_safety {
                issues.push(format!("{name} lacks # Safety doc"));
            }
        }
        if src.contains("not_unsafe_ptr_arg_deref") {
            issues.push("src/ffi.rs mentions not_unsafe_ptr_arg_deref".into());
        }
        if !src.contains("```compile_fail") {
            issues.push("src/ffi.rs lacks compile_fail doctest for unsafe call".into());
        }
        issues
    }
    every_export_unsafe_and_documented(step())
}

/// A C-ABI function made as every `DRT_*` one is, whose work panics with
/// `message` inside the runtime the library's calls block on.
#[marshal(return_marshaler = BoolResultMarshaler)]
fn DRT_test_panics(#[marshal(cffi::StrMarshaler)] message: &str) -> super::Result<bool> {
    RT.block_on(async { panic!("{message}") })
}

fn panic_caught_and_host_continues(seen: serde_json::Value) -> Result<(), String> {
    let want = json!({
        "returned": 0,
        "panic_error": "panicked: boom",
        "run_error": null,
        "bytes": "cba",
    });
    if seen == want {
        Ok(())
    } else {
        Err(format!("got {seen:#}, want {want:#}"))
    }
}

// [spec:drt:req:ffi.panics/test]
#[test]
fn a_panicking_call_fails_and_the_host_continues() -> Result<(), String> {
    fn step() -> serde_json::Value {
        let mut error = None;
        let returned =
            unsafe { DRT_test_panics(slice("boom"), Some(keep_error), context(&mut error)) };
        let panic_error = error.take();

        let dir = reversing_bundle();
        let path = slice(dir.path().to_str().unwrap());
        let bundle = unsafe { DRT_Bundle_fromPath(path, Some(keep_error), context(&mut error)) };
        assert!(!bundle.is_null(), "{error:?}");
        let output = unsafe {
            DRT_Bundle_runPipeline(
                bundle,
                slice("abc"),
                slice("{}"),
                Some(keep_error),
                context(&mut error),
            )
        };
        let bytes = unsafe { Vec::from_raw_parts(output.data, output.len, output.len) };
        unsafe { DRT_Bundle_drop(bundle) };
        json!({
            "returned": returned,
            "panic_error": panic_error,
            "run_error": error,
            "bytes": String::from_utf8_lossy(&bytes),
        })
    }
    panic_caught_and_host_continues(step())
}

fn only_wasm_aborts(panics: Vec<[String; 2]>) -> Result<(), String> {
    let want = [
        ["release".to_string(), "\"unwind\"".to_string()],
        ["wasm-release".to_string(), "\"abort\"".to_string()],
    ];
    if panics == want {
        Ok(())
    } else {
        Err(format!("got {panics:?}, want {want:?}"))
    }
}

// [spec:drt:req:ffi.panics/test]
/// The test harness unwinds whatever the profile says, so the test above
/// shows what a release build does only while the release profile unwinds
/// too.
#[test]
fn release_builds_unwind_and_only_wasm_aborts() -> Result<(), String> {
    fn step() -> Vec<[String; 2]> {
        let mut profile = "";
        let mut panics = Vec::new();
        for line in include_str!("../../Cargo.toml").lines() {
            if line.starts_with('[') {
                profile = line
                    .strip_prefix("[profile.")
                    .and_then(|rest| rest.strip_suffix(']'))
                    .unwrap_or("");
            } else if let Some(strategy) = line.strip_prefix("panic = ") {
                panics.push([profile.to_string(), strategy.to_string()]);
            }
        }
        panics
    }
    only_wasm_aborts(step())
}
