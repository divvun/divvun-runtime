//! How strings, handles and bytes cross the C ABI.

use std::ptr::null_mut;
use std::sync::Arc;

use super::tests::{calling, forward, loaded, reversing_bundle, run, slice, taken};
use super::*;

/// The functions the rule `ffi.abi` says the C ABI is, each with its address
/// in this library.
fn exported() -> [(&'static str, usize); 14] {
    [
        (
            "DRT_Bundle_fromBundle",
            DRT_Bundle_fromBundle as *const () as usize,
        ),
        (
            "DRT_Bundle_fromPath",
            DRT_Bundle_fromPath as *const () as usize,
        ),
        ("DRT_Bundle_drop", DRT_Bundle_drop as *const () as usize),
        ("DRT_Bundle_create", DRT_Bundle_create as *const () as usize),
        (
            "DRT_Bundle_runPipeline",
            DRT_Bundle_runPipeline as *const () as usize,
        ),
        (
            "DRT_Bundle_metadataAttr",
            DRT_Bundle_metadataAttr as *const () as usize,
        ),
        (
            "DRT_Bundle_metadataKeys",
            DRT_Bundle_metadataKeys as *const () as usize,
        ),
        (
            "DRT_Bundle_errorPreferences",
            DRT_Bundle_errorPreferences as *const () as usize,
        ),
        (
            "DRT_Bundle_messageLocales",
            DRT_Bundle_messageLocales as *const () as usize,
        ),
        (
            "DRT_Bundle_isCorrect",
            DRT_Bundle_isCorrect as *const () as usize,
        ),
        (
            "DRT_PipelineHandle_forward",
            DRT_PipelineHandle_forward as *const () as usize,
        ),
        (
            "DRT_PipelineHandle_cancel",
            DRT_PipelineHandle_cancel as *const () as usize,
        ),
        (
            "DRT_PipelineHandle_drop",
            DRT_PipelineHandle_drop as *const () as usize,
        ),
        ("DRT_Vec_drop", DRT_Vec_drop as *const () as usize),
    ]
}

// [spec:drt:def:ffi.abi/test]
#[test]
fn the_header_declares_what_the_library_exports() {
    let header = include_str!("../../bindings/c/divvun_runtime.h");
    let mut declared: Vec<&str> = header
        .lines()
        .filter_map(|line| line.split_once('('))
        .filter_map(|(head, _)| head.split_whitespace().last())
        .filter(|name| name.starts_with("DRT_"))
        .collect();
    declared.sort();
    let mut exported: Vec<&str> = exported().iter().map(|(name, _)| *name).collect();
    exported.sort();
    assert_eq!(declared, exported);
    assert!(!header.contains("char"), "strings cross as rust_slice_t");

    let shared = include_str!("../../crates/divvun-runtime-ffi/src/lib.rs");
    assert!(shared.contains("\npub use divvun_runtime::ffi::*;\n"));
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
fn calls_leave_the_callers_handles_theirs() {
    let dir = reversing_bundle();
    let bundle = loaded(dir.path());
    assert_eq!(references(bundle), 1);

    let (pipe, error) = calling(|e, c| unsafe { DRT_Bundle_create(bundle, slice("{}"), e, c) });
    assert!(!pipe.is_null(), "{error:?}");
    let pipe = pipe.cast_mut();
    assert_eq!(run(bundle, "ab", "{}").as_deref(), Ok(&b"ba"[..]));
    let (_, error) = calling(|e, c| unsafe { DRT_Bundle_messageLocales(bundle, e, c) });
    assert!(error.is_some(), "the bundle has no suggest command");
    assert_eq!(references(bundle), 1, "each call let its own reference go");

    assert_eq!(forward(pipe, "abc").as_deref(), Ok(&b"cba"[..]));
    assert_eq!(
        forward(pipe, "de").as_deref(),
        Ok(&b"ed"[..]),
        "a forward borrows the pipeline"
    );
    unsafe {
        DRT_PipelineHandle_drop(pipe);
        DRT_Bundle_drop(bundle);
    }
}

// [spec:drt:req:ffi.abi.strings/test]
#[test]
fn every_string_is_utf8_with_data() {
    let dir = reversing_bundle();
    let bundle = loaded(dir.path());
    let (pipe, error) = calling(|e, c| unsafe { DRT_Bundle_create(bundle, slice("{}"), e, c) });
    assert!(!pipe.is_null(), "{error:?}");
    let pipe = pipe.cast_mut();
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
            Box::new(|s| calling(|e, c| unsafe { DRT_Bundle_fromBundle(s, e, c) }).1),
        ),
        (
            "path",
            Box::new(|s| calling(|e, c| unsafe { DRT_Bundle_fromPath(s, e, c) }).1),
        ),
        (
            "input",
            Box::new(|s| calling(|e, c| unsafe { DRT_PipelineHandle_forward(pipe, s, e, c) }).1),
        ),
        (
            "input",
            Box::new(|s| {
                calling(|e, c| unsafe { DRT_Bundle_runPipeline(bundle, s, ok(), e, c) }).1
            }),
        ),
        (
            "bundle_path",
            Box::new(|s| calling(|e, c| unsafe { DRT_Bundle_metadataAttr(s, ok(), e, c) }).1),
        ),
        (
            "key",
            Box::new(|s| {
                let path = slice("/nowhere/bundle.drb");
                calling(|e, c| unsafe { DRT_Bundle_metadataAttr(path, s, e, c) }).1
            }),
        ),
        (
            "bundle_path",
            Box::new(|s| calling(|e, c| unsafe { DRT_Bundle_metadataKeys(s, e, c) }).1),
        ),
        (
            "locales",
            Box::new(|s| calling(|e, c| unsafe { DRT_Bundle_errorPreferences(bundle, s, e, c) }).1),
        ),
        (
            "word",
            Box::new(|s| calling(|e, c| unsafe { DRT_Bundle_isCorrect(bundle, s, e, c) }).1),
        ),
    ];
    for (name, call) in &calls {
        assert_eq!(
            call(null()).as_deref(),
            Some(format!("argument `{name}` is null").as_str())
        );
        let refused = call(not_utf8()).unwrap_or_else(|| panic!("{name} took bad UTF-8"));
        let expected = format!("argument `{name}` is not valid UTF-8: ");
        assert!(refused.starts_with(&expected), "{refused}");
    }

    let (configured, error) = calling(|e, c| unsafe { DRT_Bundle_create(bundle, null(), e, c) });
    assert!(!configured.is_null(), "{error:?}");
    let configured = configured.cast_mut();
    assert_eq!(forward(configured, "xy").as_deref(), Ok(&b"yx"[..]));
    let (output, error) =
        calling(|e, c| unsafe { DRT_Bundle_runPipeline(bundle, slice("xy"), null(), e, c) });
    assert_eq!(taken(output).as_deref(), Some(&b"yx"[..]), "{error:?}");
    let bad_config = "argument `config` is not valid UTF-8: ";
    let (refused, error) = calling(|e, c| unsafe { DRT_Bundle_create(bundle, not_utf8(), e, c) });
    assert!(refused.is_null());
    assert!(error.unwrap_or_default().starts_with(bad_config));
    let (refused, error) =
        calling(|e, c| unsafe { DRT_Bundle_runPipeline(bundle, slice("xy"), not_utf8(), e, c) });
    assert_eq!(taken(refused), None);
    assert!(error.unwrap_or_default().starts_with(bad_config));

    unsafe {
        DRT_PipelineHandle_drop(configured);
        DRT_PipelineHandle_drop(pipe);
        DRT_Bundle_drop(bundle);
    }
}

// [spec:drt:req:ffi.memory/test]
#[test]
fn a_pipeline_outlives_its_freed_bundle() {
    let dir = reversing_bundle();
    let bundle = loaded(dir.path());
    let (pipe, error) = calling(|e, c| unsafe { DRT_Bundle_create(bundle, slice("{}"), e, c) });
    assert!(!pipe.is_null(), "{error:?}");
    let pipe = pipe.cast_mut();
    unsafe { DRT_Bundle_drop(bundle) };

    assert_eq!(forward(pipe, "abc").as_deref(), Ok(&b"cba"[..]));
    assert_eq!(forward(pipe, "abc").as_deref(), Ok(&b"cba"[..]));
    unsafe { DRT_PipelineHandle_drop(pipe) };
}
