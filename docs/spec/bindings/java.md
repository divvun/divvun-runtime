# Java bindings

The Java and Kotlin binding over the C ABI: the package `no.divvun.runtime`
under `bindings/java`, which calls the native library through JNA.

## The package

> [spec:drt:def:java+2]
> The Java binding is the package `no.divvun.runtime`. Its API is seven public
> types: `Bundle`, `PipelineHandle`, `PipelineResponse`, `Speller`,
> `SpelledWord`, `CursorContext` and `DivvunRuntimeException`. Behind them are the
> package-private `DivvunRuntimeLibrary` (the C ABI as a JNA interface),
> `ErrorCallback` (the ABI's `error_callback_t`), `Calls` (what every call
> shares), `Json` (reading and writing JSON), `Fields` (typed reads of parsed
> JSON) and `Handle` (a native pointer and the lock that guards it). The
> Android package (`mobile.android`) is built from the same sources. The JNA structure types
> `RustSlice` (the ABI's `rust_slice_t`, `{ data, len }`, passed by value) and
> `SizeT` (`size_t`: unsigned and `Native.SIZE_T_SIZE` wide, so 32 bits on
> 32-bit Android) live in `no.divvun.runtime.internal`. They are public only
> because JNA instantiates them, and the javadoc and Dokka builds leave that
> package out, so it is not part of the API.

> [spec:drt:def:java.bundle+1]
> A `Bundle` owns one native bundle and is `AutoCloseable`. `fromBundle(path)`
> loads the default pipeline of a `.drb` archive (`DRT_Bundle_fromBundle`), and
> `fromPath(path)` that of an unpacked bundle: a directory holding
> `pipeline.json` and `assets/`, or a file in it (`DRT_Bundle_fromPath`).
> `fromBundle(path, pipeline)` loads the pipeline of an archive that it names;
> `fromBox(path, member, pipeline)` that pipeline of the archive which the box
> archive at `path` holds at `member`, and `fromBox(path, member)` its default
> one (`DRT_Bundle_fromArchive`). The
> static `metadata(path, key)` gives the archive's attribute `key` as an
> `Optional<String>`, empty when the attribute is absent or empty, and
> `metadataKeys(path)` the archive's attribute keys; both read only the
> archive's index. `create()` and `create(config)` start the pipeline
> (`DRT_Bundle_create`), and `run(input)` and `run(input, config)` start it,
> forward one input as `PipelineHandle.forward` does, and stop it
> (`DRT_Bundle_runPipeline`). `config` maps command ids to each command's
> configuration and is written as JSON; null means none.
> `errorPreferences(locales)` gives the grammar checker's error titles by error
> id, in the bundle's order (`DRT_Bundle_errorPreferences`). `locales` is a
> list of strings, most preferred first, which may be any strings, not being
> checked as BCP 47 tags; each title is found as `divvun.suggest.preferences`
> finds it, in the first of `locales` that has one, else in `en`, else in any
> locale that has one, else the error id itself. `messageLocales()` gives the
> locales its messages are in; and `isCorrect(word)` asks the speller
> directly, reading the C `bool` as a byte where zero is false.

> [spec:drt:req:java.bundle.null-arguments+1]
> A null `path`, `member`, `pipeline` or `key` given to `fromBundle`,
> `fromBox`, `fromPath`, `metadata` or `metadataKeys`, a null `before` or
> `after` given to `CursorContext.at`, a null `input` given to `run`, a null `locales` given to
> `errorPreferences`, and a null `word` given to `isCorrect` MUST throw
> `NullPointerException`, naming the argument, before the library is called.
> A null `config` is no error: it means none.

> [spec:drt:def:java.pipeline+1]
> A `PipelineHandle` owns one running pipeline and is `AutoCloseable`.
> `forward(input)` runs `input` through it and gives the first value the
> pipeline gives for it, as `DRT_PipelineHandle_forward` does; the rest of that
> input's values are dropped. `forwardLatest(input)` does the same in place of
> every input given before it, which it cancels, as
> `DRT_PipelineHandle_forwardLatest` does, and gives an `Optional`, empty when
> its own input ends without a value, a later call having taken its place or a
> cancel having ended it. `cancel()` cancels every input in flight and
> leaves the pipeline ready for the next. A `PipelineResponse` holds the bytes
> one forward gave: `bytes()` gives a copy of them, `string()` reads them as
> UTF-8, and `json()` and `json(type)` read them as JSON, failing with
> `DivvunRuntimeException` when they are not JSON or do not fit `type`.

> [spec:drt:def:java.speller]
> A `Speller` is `AutoCloseable`, made from a `Bundle` whose loaded pipeline
> gives the output of `spell.suggest`, from a command with the id `speller`,
> and goes on working once that bundle is closed. `check(text)` gives a text's
> words, each a `SpelledWord`, `checkLatest(text)` does so as
> `PipelineHandle.forwardLatest` does, empty when a later call took its place,
> and `cancel()` cancels both. `Suggestions`, which the constructor takes, says
> which words those two look for suggestions of, `ALL`, `INCORRECT`, the
> default, or `NONE`: the command's setting `suggestions`. Its `searchBudget`,
> 30000 unless given, is the command's setting `search_budget`
> (`java.speller.budget`). `isCorrect(text)`
> says whether every word of a text is correct, true for a text of none. A
> `SpelledWord` is what `spell.suggest` gives for one word: its `index()` in
> UTF-8 bytes, the `word()`, `isCorrect()`, read from `is_correct`, and its
> `suggestions()`, each with a `value()` and a `weight()`, in the order the
> speller gives them. Its `startIn(text)` gives the index of the word's first
> `char` in the text the speller was given, or -1 when the text does not hold
> the word at `index()`.

> [spec:drt:req:java.speller.budget]
> A `Speller` MUST pass `spell.suggest` a search budget in every configuration
> it makes, `Speller.DEFAULT_SEARCH_BUDGET` when it is given none, and MUST
> limit it to one search at a time (`max_concurrent_searches`), so that no app
> searches without a limit unless it asks for a larger one: an unlimited search
> of one word can take hundreds of megabytes, and searches that run together
> take as much each.

> [spec:drt:req:java.speller.checks]
> `Speller.isCorrect(text)` MUST ask for no suggestions, and MUST run in a
> pipeline of its own beside the one `check` and `checkLatest` run in, started
> from the same bundle, so that the two share its models, and that neither
> waits for, replaces or cancels the other's work. Closing a `Speller` closes
> both.

> [spec:drt:def:java.cursor-context]
> A `CursorContext` is the words `DRT_cursorContext` finds in the text on each
> side of a cursor, `CursorContext.at(before, after)`: `current()`, empty when
> the cursor is at no word, and `firstBefore()`, `secondBefore()`,
> `firstAfter()` and `secondAfter()`, each an `Optional`.

> [spec:drt:req:java.json]
> Every read and write of JSON MUST go through `Json`'s two methods: `write`,
> which throws `IllegalArgumentException` for a value that JSON cannot hold,
> and `read`, which throws `IOException` for text that is not JSON. The desktop
> package's `Json` uses Jackson. The Android package's uses Android's own
> `android.util.JsonReader` and `JsonWriter`, so that an app carries no JSON
> library for the binding; it reads the same types for `Object` as Jackson
> does, and no class of the app's.

> [spec:drt:req:java.response-pure]
> Reading a `PipelineResponse`, as bytes, text or JSON, MUST NOT load the
> native library.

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

> [spec:drt:req:java.memory+1]
> A string MUST cross to the library as a `RustSlice` over a copy of its UTF-8
> bytes, in JNA `Memory` that lives as long as the slice, and the slice's data
> MUST NOT be null even when the string is empty: the library reads null data as
> no string at all, so an empty string gets a one-byte allocation and a length
> of zero. An absent configuration crosses as a slice whose data is null
> (`RustSlice.none()`), which the library reads as `{}`, and so does an absent
> `member` or `pipeline`, which the library reads as none. Every slice the library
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

> [spec:drt:req:java.close-unmaps]
> Once a `Bundle` and every pipeline started from it are closed, and their
> stages have ended, no memory map of the bundle's files MUST remain, so that
> an app which loads each new version of a bundle holds one version's memory.

> [spec:drt:req:java.close-cancels]
> Closing a `PipelineHandle` while other threads forward through it MUST
> first cancel their inputs, so that the close returns once their forwards
> do. `cancel` and `close` MUST NOT wait on each other.

> [spec:drt:sem:java.concurrency]
> Any number of threads may use one `Bundle` or `PipelineHandle` at once.
> Forwards from several threads through one pipeline run at the same time, each
> getting its own input's value. The pipeline takes up to 16 inputs at a time,
> the runtime's `MAX_INPUTS_IN_FLIGHT`, and a forward beyond that waits for one
> of them to finish. A `cancel()` from another thread makes each forward still
> waiting throw `DivvunRuntimeException`, and the pipeline then takes the next
> input as before.
