#![cfg(feature = "ffi")]

//! The C header's nullability marks, against what the library accepts.

use divvun_runtime::ffi::{
    DRT_Bundle_drop, DRT_Bundle_fromPath, DRT_PipelineHandle_cancel, DRT_PipelineHandle_drop,
};

const HEADER: &str = include_str!("../bindings/c/divvun_runtime.h");

/// The functions that do nothing with a null handle.
const NULL_HANDLES: [&str; 3] = [
    "DRT_Bundle_drop",
    "DRT_PipelineHandle_drop",
    "DRT_PipelineHandle_cancel",
];

/// Each declaration's name, then its arguments, of the C-ABI functions the
/// header declares.
fn each_marked_as_it_takes_null(declarations: Vec<Vec<String>>) -> Result<(), String> {
    if declarations.len() != 14 {
        return Err(format!(
            "the header declares {} C-ABI functions, not every one",
            declarations.len()
        ));
    }
    for declaration in declarations {
        let [name, args @ ..] = &declaration[..] else {
            return Err("a declaration with no name".into());
        };
        for arg in args {
            let mark = match arg.split_whitespace().next() {
                Some("error_callback_t") => "_Nullable",
                // The context, handed to the error callback as it is.
                Some("void") => "_Nullable",
                Some("bundle_handle_t" | "pipeline_handle_t")
                    if NULL_HANDLES.contains(&name.as_str()) =>
                {
                    "_Nullable"
                }
                Some("bundle_handle_t" | "pipeline_handle_t") => "_Nonnull",
                // A slice is a struct, passed by value.
                _ => continue,
            };
            if !arg.contains(mark) {
                return Err(format!("{name} declares `{arg}`, not {mark}"));
            }
        }
    }
    Ok(())
}

fn not_loaded(null: bool) -> Result<(), String> {
    if null {
        Ok(())
    } else {
        Err("a bundle that is not there loads".into())
    }
}

// [spec:drt:req:ffi.abi.nullable/test]
#[test]
fn the_header_marks_nullable_what_takes_null() -> Result<(), String> {
    fn step() -> Vec<Vec<String>> {
        unsafe {
            DRT_Bundle_drop(std::ptr::null());
            DRT_PipelineHandle_drop(std::ptr::null_mut());
            DRT_PipelineHandle_cancel(std::ptr::null());
        }
        let mut declarations = Vec::new();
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
            let args = args
                .trim_end()
                .strip_suffix(");")
                .expect("one declaration a line");
            let args = args.split(',').map(|arg| arg.trim().to_string());
            declarations.push(std::iter::once(name.to_string()).chain(args).collect());
        }
        declarations
    }
    each_marked_as_it_takes_null(step())
}

// [spec:drt:req:ffi.abi.nullable/test]
#[test]
fn a_null_error_callback_is_not_called() -> Result<(), String> {
    fn step() -> bool {
        let path = "/nowhere/no-bundle";
        let slice = cffi::Slice {
            data: path.as_ptr().cast_mut(),
            len: path.len(),
        };
        let bundle = unsafe { DRT_Bundle_fromPath(slice, None, std::ptr::null_mut()) };
        bundle.is_null()
    }
    not_loaded(step())
}
