# The C ABI

This concern is the C ABI the `ffi` feature exports, which the Swift and Java
bindings call: how strings, bytes, handles and errors cross it, and what each
`DRT_*` function does.

## The interface

> [spec:drt:def:ffi.abi+1]
> The C ABI is the set of functions `bindings/c/divvun_runtime.h` declares:
> `DRT_Bundle_fromBundle`, `DRT_Bundle_fromPath`, `DRT_Bundle_fromArchive`,
> `DRT_Bundle_drop`, `DRT_Bundle_create`, `DRT_Bundle_runPipeline`,
> `DRT_Bundle_metadataAttr`, `DRT_Bundle_metadataKeys`,
> `DRT_Bundle_errorPreferences`, `DRT_Bundle_messageLocales`,
> `DRT_Bundle_isCorrect`, `DRT_PipelineHandle_forward`,
> `DRT_PipelineHandle_forwardLatest`, `DRT_PipelineHandle_cancel`,
> `DRT_PipelineHandle_drop`, `DRT_cursorContext` and `DRT_Vec_drop`. The `ffi` feature of
> `divvun-runtime` exports them from its static library, and
> `crates/divvun-runtime-ffi` re-exports them from the shared library
> `divvun_runtime`. Strings go in, and bytes come out, as a `rust_slice_t`,
> `{ data, len }`; a string is UTF-8 and never NUL-terminated.

> [spec:drt:req:ffi.abi.unsafe]
> Every C-ABI function that dereferences a pointer it is given MUST be an
> `unsafe extern "C"` function whose doc comment states what its pointers must
> be, so that clippy's `not_unsafe_ptr_arg_deref` need not be allowed.

> [spec:drt:req:ffi.abi.documented]
> Every C-ABI function's doc comment MUST reach rustdoc, and the `ffi`
> module MUST NOT allow `missing_docs`.

> [spec:drt:def:ffi.abi.handles]
> A bundle handle (`bundle_handle_t`) is an `Arc<Bundle>` given to the caller as
> a pointer, and a pipeline handle (`pipeline_handle_t`) is a
> `Box<PipelineHandle>`. A call that takes a bundle holds a reference of its own
> to it until the call returns; a call that takes a pipeline borrows it.

> [spec:drt:req:ffi.abi.nullable]
> The header MUST mark nullable exactly the arguments the library accepts
> null for, the handles the drop and cancel functions take among them, and
> non-null the rest.

> [spec:drt:req:ffi.abi.strings+1]
> Each string argument MUST be a slice of valid UTF-8 whose data is not null; a
> call given one that is not MUST fail through its error callback. Only these
> MAY have null data: the `config` of `DRT_Bundle_create` and
> `DRT_Bundle_runPipeline`, which then means `{}`, and the `member` and
> `pipeline` of `DRT_Bundle_fromArchive`, which then name none.

> [spec:drt:req:ffi.errors+1]
> Each function that can fail MUST end with two arguments: an error callback,
> `void (*)(const uint8_t *message, uintptr_t length, void *context)`, and a
> `void *context`, which it MUST hand to the callback untouched, null or not, so
> that a callback, which captures nothing, can reach the caller's state. On
> failure it MUST call the callback once, on the calling thread and before it
> returns, with a UTF-8 message that is valid only during that call, and then
> return null for a bundle or a pipeline, a slice with null data and length 0
> for bytes, or false for `DRT_Bundle_isCorrect`. The message of a runtime
> error is its text, followed, when the error knows where it lies, by that
> place in parentheses, as in `(at pipeline.json:/commands/tok)`. A null
> callback is not called, and the call returns the same.

> [spec:drt:req:ffi.errors.arguments+1]
> An argument the library cannot read MUST reach the error callback as a
> message that names it as the header does, not as Rust's debug output:
> ``argument `path` is null`` for a null handle, or for null data where a
> string is required, and ``argument `path` is not valid UTF-8: `` followed by
> where its bytes stop being UTF-8, for a string that is not.

> [spec:drt:req:ffi.panics]
> A panic inside a C-ABI call MUST NOT abort the host process: it MUST reach
> the call's error callback as `panicked: ` followed by the panic's message,
> and the call MUST then return what it returns on any other failure. The
> host goes on running and may make further calls. The static and the shared
> library are therefore built to unwind on panic: the workspace's `release`
> profile, which `./x build-lib` and the bindings' builds use, MUST set
> `panic = "unwind"`. Only the WebAssembly build, whose target cannot unwind,
> aborts.

> [spec:drt:req:ffi.memory]
> Bytes a function returns MUST belong to the caller, who frees them once,
> unchanged, with `DRT_Vec_drop`. A bundle MUST be freed with
> `DRT_Bundle_drop`, and a pipeline with `DRT_PipelineHandle_drop`. Freeing a
> bundle leaves the pipelines created from it running; freeing a pipeline
> stops its stages.

> [spec:drt:req:ffi.memory.exact]
> Bytes the library returns MUST be freed as the allocation they came
> from: a returned buffer's capacity MUST equal its length when it is handed
> out, whatever the allocator did with `shrink_to_fit`.

> [spec:drt:req:ffi.memory.drop]
> `DRT_Bundle_drop`, `DRT_PipelineHandle_drop`, `DRT_PipelineHandle_cancel` and
> `DRT_Vec_drop` MUST take exactly the arguments the header declares, with no
> error callback, and each MUST do nothing when given null, or for
> `DRT_Vec_drop` a slice with null data.

> [spec:drt:req:ffi.threads]
> Every C-ABI call MUST drive the runtime on one Tokio runtime that every
> calling thread shares, rather than on a runtime of each calling thread's own.
> A pipeline MUST go on running after the thread that created it exits, and
> threads that call the C ABI MUST NOT each start a pool of worker threads.

## Bundles

> [spec:drt:sem:ffi.bundle]
> `DRT_Bundle_fromBundle(path)` loads the default pipeline of the bundle
> archive at `path`, as `Bundle::from_bundle` does, and
> `DRT_Bundle_fromPath(path)` that of the unpacked bundle at `path`, a
> directory or a file in it, as `Bundle::from_path` does. Each gives a bundle
> handle, or fails with the error loading gave.

> [spec:drt:req:ffi.bundle.archive]
> `DRT_Bundle_fromArchive(path, member, pipeline)` MUST load the pipeline
> `pipeline` of the bundle archive at `path`, or the default one when
> `pipeline` has null data, and MUST load no other pipeline of the bundle, so
> that a host can use a small pipeline of a bundle whose default one is large.
> When `member` has data, the file at `path` is a box archive, and the bundle
> archive is the one it holds at `member`, read in place as
> `Bundle::from_embedded_bundle` reads it. It gives a bundle handle, or fails
> with the error loading gave.

> [spec:drt:req:ffi.bundle.metadata]
> `DRT_Bundle_metadataAttr(path, key)` MUST give the bytes of the metadata
> attribute `key` of the bundle archive at `path`, or an empty slice when it has
> none, and `DRT_Bundle_metadataKeys(path)` MUST give a JSON array of its
> attribute keys. Both MUST read only the archive's metadata, loading no
> pipeline, so that a host can scan every bundle it has; a file that is not a
> bundle archive fails.

> [spec:drt:req:ffi.bundle.commands]
> `DRT_Bundle_errorPreferences`, `DRT_Bundle_messageLocales` and
> `DRT_Bundle_isCorrect` MUST ask the bundle's commands directly, without
> running its pipeline. The first two ask its first `divvun::suggest` command:
> `errorPreferences(bundle, locales)` takes a JSON array of strings, the
> locales wanted, most preferred first, which may be any strings, not being
> checked as BCP 47 tags, and fails on anything else
> (`the locales are not a JSON array of strings: …`). It gives a JSON object
> from each error id, in the order of `errors.json`, to its title, found as
> `divvun.suggest.preferences` finds it: in the first of those locales that
> has one, else in `en`, else in any locale that has one, else the error id
> itself. `messageLocales(bundle)` gives a sorted JSON array of the locales
> the grammar checker has messages for. `isCorrect(bundle, word)` asks the acceptor of the first
> `divvun::cgspell` command whether `word` is a single entry; a string with a
> space in it is one only as a multi-word entry. Each MUST fail when the
> pipeline has no such command (`the bundle has no suggest command`,
> `the bundle has no cgspell command`).

## Pipelines

> [spec:drt:sem:ffi.pipeline]
> `DRT_Bundle_create(bundle, config)` starts the bundle's pipeline, as
> `Bundle::create` does, with `config` parsed as JSON, and gives a pipeline
> handle; text that is not JSON fails (`the configuration is not JSON: …`).
> `DRT_PipelineHandle_forward(handle, input)` runs `input`, as a string,
> through the pipeline and gives its first value as bytes, and several threads
> may forward through one pipeline at once. `DRT_Bundle_runPipeline(bundle,
> input, config)` starts the pipeline with `config`, forwards `input` through
> it as `DRT_PipelineHandle_forward` does, and stops it.

> [spec:drt:req:ffi.pipeline.first-value]
> A forward through the C ABI MUST give the first value the pipeline gives for
> the input, as bytes: a string as its UTF-8, bytes as they are, JSON as its
> text, and audio as a WAV file. It MUST then drop the input's stream, which
> cancels the input's other values. An input whose stream yields an error first
> MUST fail with that error, and one that gives no value MUST fail with
> `the pipeline gave no output`.

> [spec:drt:req:ffi.pipeline.latest]
> `DRT_PipelineHandle_forwardLatest(handle, input)` MUST run `input` as
> `PipelineHandle::forward_latest` does and give its first value as
> `ffi.pipeline.first-value` says, but an input that ends without a value, as
> one does when a later call takes its place or a cancel ends it, is not a
> failure: the slice's data is then null, and the error callback MUST NOT be
> called. The data of a slice that holds an output is never null, even when
> the output is empty.

> [spec:drt:req:ffi.pipeline.cancel]
> `DRT_PipelineHandle_cancel(handle)` MUST cancel every input of the pipeline
> still in flight, as `PipelineHandle::cancel` does, so that a
> `DRT_PipelineHandle_forward` waiting for its first value on another thread
> fails (`the pipeline gave no output`). The pipeline MUST stay usable.

## Text at a cursor

> [spec:drt:req:ffi.cursor-context]
> `DRT_cursorContext(before, after)` MUST give, for a text whose cursor has
> `before` on one side and `after` on the other, the words divvun-fst's
> `cursor_context` finds, as a JSON object: `current`, the word the cursor is
> in or beside, its two sides joined, or empty when there is none; and
> `first_before`, `second_before`, `first_after` and `second_after`, the two
> words nearest it on each side, each null when there is none. It needs no
> bundle.
