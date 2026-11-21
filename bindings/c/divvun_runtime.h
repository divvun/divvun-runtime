#ifndef DIVVUN_RUNTIME_FFI_H
#define DIVVUN_RUNTIME_FFI_H

#ifdef __cplusplus
extern "C" {
#endif

#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>

#ifndef __APPLE__
#define _Nonnull
#define _Nullable
#endif

typedef uintptr_t rust_usize_t;

// Rust slice type for passing strings
typedef struct rust_slice_s {
    void *_Nullable data;
    rust_usize_t len;
} rust_slice_t;

// Error callback function type. A function that fails calls it with the
// message, unless it is null.
typedef void (*error_callback_t)(void *_Nullable error_ptr, rust_usize_t error_len);

// Opaque handle types
typedef void* bundle_handle_t;
typedef void* pipeline_handle_t;

// Bundle functions
bundle_handle_t _Nullable DRT_Bundle_fromBundle(rust_slice_t bundle_path, error_callback_t _Nullable error_callback);
bundle_handle_t _Nullable DRT_Bundle_fromPath(rust_slice_t path, error_callback_t _Nullable error_callback);
// Frees a bundle. Null does nothing.
void DRT_Bundle_drop(bundle_handle_t _Nullable bundle);

// Pipeline functions
pipeline_handle_t _Nullable DRT_Bundle_create(bundle_handle_t _Nonnull bundle, rust_slice_t config, error_callback_t _Nullable error_callback);
// Frees a pipeline and stops it. Null does nothing.
void DRT_PipelineHandle_drop(pipeline_handle_t _Nullable handle);

// Forward function returns a rust_slice_t with the output data
rust_slice_t DRT_PipelineHandle_forward(pipeline_handle_t _Nonnull handle, rust_slice_t input, error_callback_t _Nullable error_callback);

// Cancels every forward in progress on the pipeline. Null does nothing.
void DRT_PipelineHandle_cancel(pipeline_handle_t _Nullable handle);

// Runs the bundle's default pipeline once on the input and returns its output.
// config is a JSON object; pass a slice with a null data pointer for none.
rust_slice_t DRT_Bundle_runPipeline(bundle_handle_t _Nonnull bundle, rust_slice_t input, rust_slice_t config, error_callback_t _Nullable error_callback);

// Returns a JSON blob describing the bundle's error categories localized
// against the given list of preferred locales (JSON array of BCP-47 tags).
rust_slice_t DRT_Bundle_errorPreferences(bundle_handle_t _Nonnull bundle, rust_slice_t locales, error_callback_t _Nullable error_callback);

// Returns a JSON array of the locale codes the bundle's grammar checker has
// messages (errors-<lang>.ftl) for, sorted, e.g. ["en","nb","se"]. Fails if
// the bundle has no suggest command. Free with DRT_Vec_drop.
rust_slice_t DRT_Bundle_messageLocales(bundle_handle_t _Nonnull bundle, error_callback_t _Nullable error_callback);

// Whether the bundle's speller accepts the word as a single entry, looked up
// in the cgspell acceptor directly without running the pipeline. A string with
// a space is true only for a multi-word entry; any other whitespace is false.
// A string with no letter in it, such as a number or punctuation, is true, as
// the speller checks words alone. Fails (and returns false) if the word is
// empty, or if the bundle has no cgspell command.
bool DRT_Bundle_isCorrect(bundle_handle_t _Nonnull bundle, rust_slice_t word, error_callback_t _Nullable error_callback);

// Bundle metadata, read off the archive by path without loading its pipeline.
// Keys: "drb.type", "drb.name", "drb.version", "drb.locales" (comma-separated
// BCP-47 tags the bundle serves; absent on bundles built before it existed).
// metadataAttr returns an empty slice for an absent key; free with DRT_Vec_drop.
rust_slice_t DRT_Bundle_metadataAttr(rust_slice_t bundle_path, rust_slice_t key, error_callback_t _Nullable error_callback);
rust_slice_t DRT_Bundle_metadataKeys(rust_slice_t bundle_path, error_callback_t _Nullable error_callback);

// Memory management for Rust-allocated vectors
void DRT_Vec_drop(rust_slice_t vec);

#ifdef __cplusplus
}
#endif

#endif // DIVVUN_RUNTIME_FFI_H