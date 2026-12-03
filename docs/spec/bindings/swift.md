# Swift bindings

The Swift binding over the C ABI: the Swift package under `bindings/swift`,
for macOS and iOS.

## The package

> [spec:drt:def:swift+1]
> The Swift binding is the package `DivvunRuntime`, for macOS 10.15 and iOS 13
> and later. Its system-library target `CDivvunRuntime` is a module map over
> `include/divvun_runtime.h` that links `divvun_runtime`, which pkg-config finds
> as `divvun-runtime`. Its library target `DivvunRuntime` has four public types,
> `PipelineBundle`, `PipelineHandle`, `PipelineResponse` and
> `DivvunRuntimeError`, over
> the internal helpers of `Calls.swift`: `call`, `withSlice`, `withConfig`,
> `json`, `take` and `decode`.

> [spec:drt:def:swift.bundle+1]
> A `PipelineBundle` is a final class, `@unchecked Sendable`, holding one
> native bundle. `fromBundle(_:)` loads the default pipeline of a `.drb` archive, and
> `fromPath(_:)` that of an unpacked bundle: a directory holding
> `pipeline.json` and `assets/`, or a file in it. The static
> `metadata(ofBundleAt:key:)` gives the archive's attribute `key`, nil when it
> is absent or empty, and `metadataKeys(ofBundleAt:)` the archive's attribute
> keys, both without loading the pipeline. `create(config:)` starts the
> pipeline, and `run(_:config:)` starts it, forwards one input as
> `PipelineHandle.forward(_:)` does, and stops it; `config`, empty by default,
> maps command ids to each command's configuration. `errorPreferences(locales:)`
> gives the grammar checker's error titles by error id
> (`DRT_Bundle_errorPreferences`). `locales` is a list of strings, most
> preferred first, which may be any strings, not being checked as BCP 47
> tags; each title is found as `divvun.suggest.preferences` finds it, in the
> first of `locales` that has one, else in `en`, else in any locale that has
> one, else the error id itself. `messageLocales()` gives the locales its
> messages are in; and `isCorrect(_:)` asks the speller directly.

> [spec:drt:def:swift.pipeline]
> A `PipelineHandle` is a final class, `@unchecked Sendable`, holding one
> running pipeline. `forward(_:)` blocks until the pipeline gives its first
> value for the input, and returns it; the rest of that input's values are
> dropped. `cancel()` cancels every input in flight and leaves the pipeline
> ready for the next. A `PipelineResponse` is a `Sendable` struct holding the
> output's `data`: `string` reads it as UTF-8, with U+FFFD in place of bytes
> that are not, `json()` reads it with `JSONSerialization`, fragments allowed,
> and `decode(_:using:)` decodes it with a `JSONDecoder`.

## Errors

> [spec:drt:req:swift.errors+1]
> Every failure the runtime reports MUST be thrown as a `DivvunRuntimeError`
> whose `message` is the runtime's, or `unknown error` when the runtime gives
> none; its `errorDescription` and `description` are that message. The error
> callback is a C function pointer, which captures nothing, so `call(_:)` MUST
> pass each call a context of its own, an unretained `Unmanaged` reference to
> an object that lives until the call returns, and the callback MUST leave the
> message in the object the context it is handed refers to. `call(_:)` throws
> when, after the call, the object holds a message. No message passes through
> state that other calls share. A null bundle or pipeline from the
> library with no error reported, JSON from the library that does not decode,
> and a configuration `JSONSerialization` cannot write are
> `DivvunRuntimeError`s too, the last thrown before the library is called.

## Memory and lifetime

> [spec:drt:req:swift.memory]
> `withSlice(_:_:)` MUST pass a string as a slice of its UTF-8 bytes that lives
> for the call, and the slice's data MUST NOT be null even for an empty string,
> which gets one zero byte and a length of zero: the library reads null data as
> no string at all. An empty configuration MUST cross as a slice whose data is
> null, which the library reads as `{}`. `take(_:)` MUST copy the bytes the
> library returns into `Data` and free them with `DRT_Vec_drop` exactly once,
> whether or not there were any.

> [spec:drt:req:swift.lifetime]
> A `Bundle` or `PipelineHandle` MUST free its native object in `deinit`, with
> `DRT_Bundle_drop` or `DRT_PipelineHandle_drop`, and nowhere else: there is no
> `close()`. An object lives while any method runs on it, so its pointer is
> never freed while another thread is in a call with it. A pipeline keeps
> running after the last reference to its bundle goes.

> [spec:drt:req:swift.c-module]
> Every source file that uses the C module MUST import it with
> `@_implementationOnly`, so that no C type appears in the binding's public
> interface and importing `DivvunRuntime` does not import `CDivvunRuntime`. The
> public types hold the native objects as `UnsafeMutableRawPointer`, and take
> and give only Swift and Foundation types.

## Threads

> [spec:drt:sem:swift.concurrency]
> Any number of threads may use one `Bundle` or `PipelineHandle` at once.
> Forwards from several threads through one pipeline run at the same time, each
> getting its own input's value. The pipeline takes up to 16 inputs at a time,
> the runtime's `MAX_INPUTS_IN_FLIGHT`, and a forward beyond that waits for one
> of them to finish. A `cancel()` from another thread makes each forward still
> waiting throw `DivvunRuntimeError`, and the pipeline then takes the next input
> as before.

## More defects to fix

> [spec:drt:req:swift.names]
> No public type of the Swift package MAY share its name with a Foundation
> type, so an app that imports both never has to qualify one.
