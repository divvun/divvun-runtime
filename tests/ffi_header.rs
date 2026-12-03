#![cfg(feature = "ffi")]

//! The C header's nullability marks, against what the library accepts.

use divvun_runtime::ffi::DRT_Bundle_fromPath;

const HEADER: &str = include_str!("../bindings/c/divvun_runtime.h");

/// The functions that do nothing with a null handle.
const NULL_HANDLES: [&str; 3] = [
    "DRT_Bundle_drop",
    "DRT_PipelineHandle_drop",
    "DRT_PipelineHandle_cancel",
];

// [spec:drt:req:ffi.abi.nullable/test]
#[test]
fn the_header_marks_nullable_what_takes_null() {
    let mut declarations = 0;
    for line in HEADER.lines() {
        let Some((head, args)) = line.split_once('(') else {
            continue;
        };
        let Some(name) = head
            .split_whitespace()
            .last()
            .filter(|n| n.starts_with("DRT_"))
        else {
            continue;
        };
        declarations += 1;
        let args = args
            .trim_end()
            .strip_suffix(");")
            .expect("one declaration a line");
        for arg in args.split(',').map(str::trim) {
            let mark = match arg.split_whitespace().next() {
                Some("error_callback_t") => "_Nullable",
                // The context, handed to the error callback as it is.
                Some("void") => "_Nullable",
                Some("bundle_handle_t" | "pipeline_handle_t") if NULL_HANDLES.contains(&name) => {
                    "_Nullable"
                }
                Some("bundle_handle_t" | "pipeline_handle_t") => "_Nonnull",
                // A slice is a struct, passed by value.
                _ => continue,
            };
            assert!(arg.contains(mark), "{name} declares `{arg}`, not {mark}");
        }
    }
    assert_eq!(declarations, 14, "the header declares every C-ABI function");
}

// [spec:drt:req:ffi.abi.nullable/test]
#[test]
fn a_null_error_callback_is_not_called() {
    let path = "/nowhere/no-bundle";
    let slice = cffi::Slice {
        data: path.as_ptr().cast_mut(),
        len: path.len(),
    };
    let bundle = unsafe { DRT_Bundle_fromPath(slice, None, std::ptr::null_mut()) };
    assert!(bundle.is_null(), "a bundle that is not there does not load");
}
