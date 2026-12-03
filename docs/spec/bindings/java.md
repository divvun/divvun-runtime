# Java bindings

The Java and Kotlin binding over the C ABI: the package `no.divvun.runtime`
under `bindings/java`, which calls the native library through JNA.

## The package

> [spec:drt:def:java+1]
> The Java binding is the package `no.divvun.runtime`. Its API is four public
> types: `Bundle`, `PipelineHandle`, `PipelineResponse` and
> `DivvunRuntimeException`. Behind them are the package-private
> `DivvunRuntimeLibrary` (the C ABI as a JNA interface), `ErrorCallback` (the
> ABI's `error_callback_t`), `Calls` (what every call shares), `Json` (the one
> Jackson `ObjectMapper`) and `Handle` (a native pointer and the lock that
> guards it). The JNA structure types
> `RustSlice` (the ABI's `rust_slice_t`, `{ data, len }`, passed by value) and
> `SizeT` (`size_t`: unsigned and `Native.SIZE_T_SIZE` wide, so 32 bits on
> 32-bit Android) live in `no.divvun.runtime.internal`. They are public only
> because JNA instantiates them, and the javadoc and Dokka builds leave that
> package out, so it is not part of the API.

> [spec:drt:def:java.bundle]
> A `Bundle` owns one native bundle and is `AutoCloseable`. `fromBundle(path)`
> loads the default pipeline of a `.drb` archive (`DRT_Bundle_fromBundle`), and
> `fromPath(path)` that of an unpacked bundle: a directory holding
> `pipeline.json` and `assets/`, or a file in it (`DRT_Bundle_fromPath`). The
> static `metadata(path, key)` gives the archive's attribute `key` as an
> `Optional<String>`, empty when the attribute is absent or empty, and
> `metadataKeys(path)` the archive's attribute keys; both read only the
> archive's index. `create()` and `create(config)` start the pipeline
> (`DRT_Bundle_create`), and `run(input)` and `run(input, config)` start it,
> forward one input as `PipelineHandle.forward` does, and stop it
> (`DRT_Bundle_runPipeline`). `config` maps command ids to each command's
> configuration and is written as JSON with Jackson; null means none.
> `errorPreferences(locales)` gives the grammar checker's error titles by error
> id, in the bundle's order (`DRT_Bundle_errorPreferences`). `locales` is a
> list of strings, most preferred first, which may be any strings, not being
> checked as BCP 47 tags; each title is found as `divvun.suggest.preferences`
> finds it, in the first of `locales` that has one, else in `en`, else in any
> locale that has one, else the error id itself. `messageLocales()` gives the
> locales its messages are in; and `isCorrect(word)` asks the speller
> directly, reading the C `bool` as a byte where zero is false.

> [spec:drt:req:java.bundle.null-arguments]
> A null `path` or `key` given to `fromBundle`, `fromPath`, `metadata` or
> `metadataKeys`, a null `input` given to `run`, a null `locales` given to
> `errorPreferences`, and a null `word` given to `isCorrect` MUST throw
> `NullPointerException`, naming the argument, before the library is called.
> A null `config` is no error: it means none.

> [spec:drt:def:java.pipeline]
> A `PipelineHandle` owns one running pipeline and is `AutoCloseable`.
> `forward(input)` runs `input` through it and gives the first value the
> pipeline gives for it, as `DRT_PipelineHandle_forward` does; the rest of that
> input's values are dropped. `cancel()` cancels every input in flight and
> leaves the pipeline ready for the next. A `PipelineResponse` holds the bytes
> one forward gave: `bytes()` gives a copy of them, `string()` reads them as
> UTF-8, and `json()` and `json(type)` read them with Jackson, failing with
> `DivvunRuntimeException` when they are not JSON or do not fit `type`.

## Loading the library

> [spec:drt:req:java.library]
> The binding MUST load the native library through JNA by its bare name,
> `Native.load("divvun_runtime", …)`, so that JNA adds the platform's prefix and
> suffix (`libdivvun_runtime.so`, `libdivvun_runtime.dylib`,
> `divvun_runtime.dll`) and looks in `jna.library.path` before the system's
> library path. It MUST NOT load it before it is used: the library is the
> static `DivvunRuntimeLibrary.INSTANCE`, which only `Calls` reads, so it loads
> when `Calls` is first initialised.

## Errors

> [spec:drt:req:java.errors+1]
> Every failure the runtime reports MUST reach the caller as a
> `DivvunRuntimeException` whose message is the runtime's, read as UTF-8, or
> `unknown error` when the runtime gives none. Every call passes the one
> `ErrorCallback`, held in a static field so that JNA never frees it, and a
> null context. The library calls it on the calling thread before it returns,
> and it keeps the message in a thread-local, which `Calls.call` clears before the call and
> throws after it. A null pointer from the library with no error reported is
> also a `DivvunRuntimeException`, as is JSON from the library that the binding
> cannot read. The binding's own refusals are not: a call on a closed object is
> an `IllegalStateException`, and a configuration Jackson cannot write is an
> `IllegalArgumentException`.

## Memory

> [spec:drt:req:java.memory]
> A string MUST cross to the library as a `RustSlice` over a copy of its UTF-8
> bytes, in JNA `Memory` that lives as long as the slice, and the slice's data
> MUST NOT be null even when the string is empty: the library reads null data as
> no string at all, so an empty string gets a one-byte allocation and a length
> of zero. An absent configuration crosses as a slice whose data is null
> (`RustSlice.none()`), which the library reads as `{}`. Every slice the library
> returns MUST be copied into a `byte[]` and then freed with `DRT_Vec_drop`
> exactly once, even when copying fails.

## Closing and threads

> [spec:drt:req:java.close]
> Each `Bundle` and `PipelineHandle` MUST hold its pointer in a `Handle` guarded
> by a read-write lock: every call holds the read lock while it uses the
> pointer, and `close()` takes the write lock, so the pointer is freed only once
> no other thread is in a call with it. `close()` MUST free the pointer once,
> with `DRT_Bundle_drop` or `DRT_PipelineHandle_drop`, and do nothing when
> called again. Any other call on a closed object MUST throw
> `IllegalStateException`, and `isClosed()` is true once `close()` has
> returned. Closing a bundle leaves the pipelines started from it running.

> [spec:drt:sem:java.concurrency]
> Any number of threads may use one `Bundle` or `PipelineHandle` at once.
> Forwards from several threads through one pipeline run at the same time, each
> getting its own input's value. The pipeline takes up to 16 inputs at a time,
> the runtime's `MAX_INPUTS_IN_FLIGHT`, and a forward beyond that waits for one
> of them to finish. A `cancel()` from another thread makes each forward still
> waiting throw `DivvunRuntimeException`, and the pipeline then takes the next
> input as before.

## Defects to fix

> [spec:drt:req:java.close-cancels]
> Closing a `PipelineHandle` while other threads forward through it MUST
> first cancel their inputs, so that the close returns once their forwards
> do. `cancel` and `close` MUST NOT wait on each other.

## More defects to fix

> [spec:drt:req:java.response-pure]
> Reading a `PipelineResponse`, as bytes, text or JSON, MUST NOT load the
> native library.
