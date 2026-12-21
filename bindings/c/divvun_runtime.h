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

// Error callback function type. A function that can fail ends with an
// error_callback and a context. If it fails, it calls error_callback once,
// unless it is null, on the calling thread and before it returns, with the
// UTF-8 message, which is valid only during the call, and its length, and with
// the context it was given, untouched. A C function pointer captures nothing,
// so the context, which may be null, is how the callback finds where the
// caller wants the message.
typedef void (*error_callback_t)(const uint8_t *_Nullable message, rust_usize_t length, void *_Nullable context);

// Opaque handle types
typedef void* bundle_handle_t;
typedef void* pipeline_handle_t;

// Bundle functions
bundle_handle_t _Nullable DRT_Bundle_fromBundle(rust_slice_t bundle_path, error_callback_t _Nullable error_callback, void *_Nullable context);
bundle_handle_t _Nullable DRT_Bundle_fromPath(rust_slice_t path, error_callback_t _Nullable error_callback, void *_Nullable context);
// Loads one pipeline of a bundle archive (.drb), and no other: the one named,
// or the default one if pipeline's data is null. If member's data is not null,
// the file at path is a box archive holding the bundle at member, stored
// uncompressed, and the bundle is read in place there.
bundle_handle_t _Nullable DRT_Bundle_fromArchive(rust_slice_t path, rust_slice_t member, rust_slice_t pipeline, error_callback_t _Nullable error_callback, void *_Nullable context);
// Frees a bundle. Null does nothing.
void DRT_Bundle_drop(bundle_handle_t _Nullable bundle);

// Pipeline functions
pipeline_handle_t _Nullable DRT_Bundle_create(bundle_handle_t _Nonnull bundle, rust_slice_t config, error_callback_t _Nullable error_callback, void *_Nullable context);
// Frees a pipeline and stops it. Null does nothing.
void DRT_PipelineHandle_drop(pipeline_handle_t _Nullable handle);

// Forward function returns a rust_slice_t with the output data
rust_slice_t DRT_PipelineHandle_forward(pipeline_handle_t _Nonnull handle, rust_slice_t input, error_callback_t _Nullable error_callback, void *_Nullable context);

// Forwards the input in place of every input given before it: those still in
// flight are cancelled. Data is null, with no call to error_callback, if the
// input ends without an output, as when a later call takes its place.
rust_slice_t DRT_PipelineHandle_forwardLatest(pipeline_handle_t _Nonnull handle, rust_slice_t input, error_callback_t _Nullable error_callback, void *_Nullable context);

// Cancels every forward in progress on the pipeline. Null does nothing.
void DRT_PipelineHandle_cancel(pipeline_handle_t _Nullable handle);

// Runs the bundle's default pipeline once on the input and returns its output.
// config is a JSON object; pass a slice with a null data pointer for none.
rust_slice_t DRT_Bundle_runPipeline(bundle_handle_t _Nonnull bundle, rust_slice_t input, rust_slice_t config, error_callback_t _Nullable error_callback, void *_Nullable context);

// Returns a JSON blob describing the bundle's error categories localized
// against the given list of preferred locales (JSON array of BCP-47 tags).
rust_slice_t DRT_Bundle_errorPreferences(bundle_handle_t _Nonnull bundle, rust_slice_t locales, error_callback_t _Nullable error_callback, void *_Nullable context);

// Returns a JSON array of the locale codes the bundle's grammar checker has
// messages (errors-<lang>.ftl) for, sorted, e.g. ["en","nb","se"]. Fails if
// the bundle has no suggest command. Free with DRT_Vec_drop.
rust_slice_t DRT_Bundle_messageLocales(bundle_handle_t _Nonnull bundle, error_callback_t _Nullable error_callback, void *_Nullable context);

// Whether the bundle's speller accepts the word as a single entry, looked up
// in the cgspell acceptor directly without running the pipeline. A string with
// a space is true only for a multi-word entry; any other whitespace is false.
// A string with no letter in it, such as a number or punctuation, is true, as
// the speller checks words alone. Fails (and returns false) if the word is
// empty, or if the bundle has no cgspell command.
bool DRT_Bundle_isCorrect(bundle_handle_t _Nonnull bundle, rust_slice_t word, error_callback_t _Nullable error_callback, void *_Nullable context);

// Bundle metadata, read off the archive by path without loading its pipeline.
// Keys: "drb.type", "drb.name", "drb.version", "drb.locales" (comma-separated
// BCP-47 tags the bundle serves; absent on bundles built before it existed).
// metadataAttr returns an empty slice for an absent key; free with DRT_Vec_drop.
rust_slice_t DRT_Bundle_metadataAttr(rust_slice_t bundle_path, rust_slice_t key, error_callback_t _Nullable error_callback, void *_Nullable context);
rust_slice_t DRT_Bundle_metadataKeys(rust_slice_t bundle_path, error_callback_t _Nullable error_callback, void *_Nullable context);

// The word at a cursor and the words around it, given the text on each side
// of the cursor, as a JSON object: "current", empty if there is no word there,
// and "first_before", "second_before", "first_after" and "second_after", null
// where there is none. Free with DRT_Vec_drop.
rust_slice_t DRT_cursorContext(rust_slice_t before, rust_slice_t after, error_callback_t _Nullable error_callback, void *_Nullable context);

// Memory management for Rust-allocated vectors
void DRT_Vec_drop(rust_slice_t vec);

#ifdef __cplusplus
}
#endif

#endif // DIVVUN_RUNTIME_FFI_H