# Swift bindings

The Swift binding over the C ABI: the Swift package under `bindings/swift`,
for macOS and iOS.

## The package

> [spec:drt:def:swift+2]
> The Swift binding is the package `DivvunRuntime`, for macOS 10.15 and iOS 13
> and later, built by Swift 6 or later. Its system-library target
> `CDivvunRuntime` is a module map over
> `include/divvun_runtime.h` that links `divvun_runtime`, which pkg-config finds
> as `divvun-runtime`. Its library target `DivvunRuntime` has seven public types,
> `PipelineBundle`, `PipelineHandle`, `PipelineResponse`, `Speller`,
> `SpelledWord`, `CursorContext` and `DivvunRuntimeError`, over
> the internal helpers of `Calls.swift`: `call`, `withSlice`,
> `withOptionalSlice`, `withConfig`, `json`, `take` and `decode`. The iOS
> package (`mobile.ios`) is built from the same sources.

> [spec:drt:def:swift.bundle+2]
> A `PipelineBundle` is a final class, `@unchecked Sendable`, holding one
> native bundle. `fromBundle(_:)` loads the default pipeline of a `.drb` archive, and
> `fromPath(_:)` that of an unpacked bundle: a directory holding
> `pipeline.json` and `assets/`, or a file in it. `fromBundle(_:pipeline:)`
> loads the pipeline of an archive that it names, and
> `fromBundle(_:member:pipeline:)` that pipeline, or the default one for nil,
> of the archive which the box archive at the path holds at `member`, each as
> `DRT_Bundle_fromArchive` does. The static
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

> [spec:drt:def:swift.pipeline+1]
> A `PipelineHandle` is a final class, `@unchecked Sendable`, holding one
> running pipeline. `forward(_:)` blocks until the pipeline gives its first
> value for the input, and returns it; the rest of that input's values are
> dropped. `forwardLatest(_:)` does the same in place of every input given
> before it, which it cancels, as `DRT_PipelineHandle_forwardLatest` does, and
> returns nil when its own input ends without a value, a later call having
> taken its place or a cancel having ended it. `cancel()` cancels every input
> in flight and leaves the pipeline ready for the next. A `PipelineResponse` is a `Sendable` struct holding the
> output's `data`: `string` reads it as UTF-8, with U+FFFD in place of bytes
> that are not, `json()` reads it with `JSONSerialization`, fragments allowed,
> and `decode(_:using:)` decodes it with a `JSONDecoder`.

> [spec:drt:def:swift.speller]
> A `Speller` is a final class, `Sendable`, over a `PipelineBundle` whose loaded
> pipeline gives the output of `spell.suggest`, from a command with the id
> `speller`. `check(_:)` gives a text's words, each a `SpelledWord`,
> `checkLatest(_:)` does so as `PipelineHandle.forwardLatest(_:)` does, nil when
> a later call took its place, and `cancel()` cancels both. `Suggestions`,
> which `init(_:suggestions:)` takes, says which words those two look for
> suggestions of, `all`, `incorrect`, the default, or `none`: the command's
> setting `suggestions`. Its `searchBudget`, 30000 unless given, is the
> command's setting `search_budget` (`swift.speller.budget`).
> `isCorrect(_:)` says whether every word of a text is correct,
> true for a text of none. A `SpelledWord` is a `Decodable`, `Equatable` and
> `Sendable` struct of what `spell.suggest` gives for one word: its `index` in
> UTF-8 bytes, the `word`, `isCorrect`, read from `is_correct`, and its
> `suggestions`, each with a `value` and a `weight`, in the order the speller
> gives them. Its `range(in:)` gives the word's range in the text the speller
> was given, or nil when the text does not hold the word at `index`.

> [spec:drt:req:swift.speller.budget]
> A `Speller` MUST pass `spell.suggest` a search budget in every configuration
> it makes, `Speller.defaultSearchBudget` when it is given none, and MUST limit
> it to one search at a time (`max_concurrent_searches`), so that no app
> searches without a limit unless it asks for a larger one: an unlimited search
> of one word can take hundreds of megabytes, searches that run together take
> as much each, and iOS ends a keyboard that takes much less.

> [spec:drt:req:swift.speller.checks]
> `Speller.isCorrect(_:)` MUST ask for no suggestions, and MUST run in a
> pipeline of its own beside the one `check(_:)` and `checkLatest(_:)` run in,
> started from the same bundle, so that the two share its models, and that
> neither waits for, replaces or cancels the other's work.

> [spec:drt:def:swift.cursor-context]
> A `CursorContext` is a struct of the words `DRT_cursorContext` finds in the
> text on each side of a cursor, `CursorContext(before:after:)`: `current`,
> empty when the cursor is at no word, and the optional `firstBefore`,
> `secondBefore`, `firstAfter` and `secondAfter`.

> [spec:drt:req:swift.names]
> No public type of the Swift package MAY share its name with a Foundation
> type, so an app that imports both never has to qualify one.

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

> [spec:drt:req:swift.memory+1]
> `withSlice(_:_:)` MUST pass a string as a slice of its UTF-8 bytes that lives
> for the call, and the slice's data MUST NOT be null even for an empty string,
> which gets one zero byte and a length of zero: the library reads null data as
> no string at all. An empty configuration MUST cross as a slice whose data is
> null, which the library reads as `{}`, and so MUST a `member` or `pipeline`
> that is nil, which the library reads as none (`withOptionalSlice(_:_:)`). `take(_:)` MUST copy the bytes the
> library returns into `Data` and free them with `DRT_Vec_drop` exactly once,
> whether or not there were any.

> [spec:drt:req:swift.lifetime+2]
> A `PipelineBundle` or `PipelineHandle` MUST free its native object in `deinit`, with
> `DRT_Bundle_drop` or `DRT_PipelineHandle_drop`, and nowhere else: there is no
> `close()`. An object lives while any method runs on it, so its pointer is
> never freed while another thread is in a call with it. A pipeline keeps
> running after the last reference to its bundle goes. Once the last reference
> to a bundle and to every pipeline started from it has gone, and their stages
> have ended, no memory map of the bundle's files MUST remain, so that an app
> which loads each new version of a bundle holds one version's memory.

> [spec:drt:req:swift.c-module+2]
> Every source file that uses the C module MUST import it with
> `internal import CDivvunRuntime`, so that the module interface of a build
> that writes one names no C module. No C type MAY appear in the binding's public
> interface: the public types hold the native objects as
> `UnsafeMutableRawPointer`, and take and give only Swift and Foundation types.

## Threads

> [spec:drt:sem:swift.concurrency+1]
> Any number of threads may use one `PipelineBundle` or `PipelineHandle` at
> once.
> Forwards from several threads through one pipeline run at the same time, each
> getting its own input's value. The pipeline takes up to 16 inputs at a time,
> the runtime's `MAX_INPUTS_IN_FLIGHT`, and a forward beyond that waits for one
> of them to finish. A `cancel()` from another thread makes each forward still
> waiting throw `DivvunRuntimeError`, and the pipeline then takes the next input
> as before.
