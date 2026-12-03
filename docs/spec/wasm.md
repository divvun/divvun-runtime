# WebAssembly

`@divvun/runtime`, the runtime built for `wasm32-unknown-unknown` with shared
memory: the wasm-bindgen glue in `crates/divvun-runtime-wasm`, the Web Worker
threads in `src/util/thread`, and the TypeScript package in `js/runtime` that
wraps them.

## The module

> [spec:drt:def:wasm+1]
> `divvun-runtime-wasm` is the cdylib behind `@divvun/runtime`, and is never
> published itself. It builds the runtime with `mod-hfst`, `mod-cg3`,
> `mod-divvun`, `mod-ssml` and `mod-jq`, without speech and without a file
> system: bundles load from their bytes. Its wasm-bindgen exports are `install`,
> `startRuntime`, `setLogLevel`, `version`, `readBundle`, the class `Bundle`
> (`pipelines`, `defaultPipeline`, `create`), the class `Pipeline`
> (`forwardString`, `forwardBytes`, `forwardJson`) and the class `Output`
> (`next`). They are not a public API: only the wrapper in `js/runtime` calls
> them. A build with the `test-hooks` feature, which only `js/build.mjs --test`
> turns on, adds `testPanic`, `testThreadPanics`, `testLog` and
> `testThreadLog` (`wasm.test-hooks`). The module has threads, so it needs
> shared memory: built for wasm without the `atomics` target feature, the crate
> does not compile. `version()` gives the
> crate's version, which is the npm package's: `js/runtime/package.json` has
> the same.

> [spec:drt:sem:wasm.test-hooks+1]
> The `test-hooks` exports let the package's tests make the module panic and
> log, and the published package never carries them: `js/build.mjs --test`
> writes its build to `target/js-test`, and the release build fails if its
> glue has them. `testPanic(message)` panics with `message` on the thread that
> calls it, the host. `testThreadPanics(messages)` starts a thread of its own
> for each of `messages`, and each, once every one of them is running, panics
> with its message, so that they panic together; the host learns of their traps
> afterwards. It fails with `thread-failed` when a thread cannot be started.
> `testLog(level, message)` logs `message` on the host, and
> `testThreadLog(level, message)` on a thread of its own (failing as
> `testThreadPanics` does), under the target
> `divvun_runtime_wasm::test_hooks`, at `level` in the wrapper's numbering:
> 1 or less is error, 2 warn, 3 info, 4 debug, and 5 and up trace. The
> testing entry module, `js/runtime/testing.ts`, gives them to the tests as
> `testing`, each called through the package's `Core`.

> [spec:drt:req:wasm.host+1]
> On the web every thread is a Web Worker, and a Web Worker does not start while
> the thread that created it is blocked, so every one MUST be created by the
> host: the thread that called `util::thread::start_host`, which never blocks.
> Any thread may ask for one: `spawn` queues the request, and the host serves
> the queue.

> [spec:drt:req:wasm.host.start]
> `spawn` before `start_host` MUST fail (`NotFound`), and a second
> `start_host` MUST fail (`AlreadyExists`).

> [spec:drt:req:wasm.host.worker]
> Each worker MUST run `worker.js` from a blob URL: it imports the glue from
> the host's `glue_url`, instantiates the module over the shared memory, and
> runs the closure it was sent, exactly once. A closure that never runs,
> because its worker could not be made, could not be sent it, or could not
> join the module, MUST be dropped, and the failure logged.

> [spec:drt:req:wasm.host.pool]
> Threads MUST be pooled: one that finishes its job waits for the next.
> `execute` queues a job only when more threads are idle than jobs are
> queued, and otherwise starts a thread whose first job it is; `start(n)`
> starts `n` threads and waits until each is running. `spawn_blocking` runs
> its work on a pooled thread, and, built without threads, in place.

> [spec:drt:req:wasm.sleep]
> `util::time::sleep` MUST wait on tokio's timer on every target but
> `wasm32-unknown-unknown`. Built with Web Worker threads, it MUST wait on a
> timer the host sets, since a thread that waits is blocked in tokio and its own
> event loop never runs a timer: it sends the duration to the host, which sets
> a `gloo_timers` timer and answers when it is up. Before `start_host` there is
> no host to set one, and it returns at once, as it does on
> `wasm32-unknown-unknown` built without threads.

> [spec:drt:req:wasm.runtime-thread]
> The runtime blocks the thread it runs on whenever it waits, and the host may
> never block, so `startRuntime(glueUrl)` MUST make its thread the host and start
> the runtime on a thread of its own: a current-thread tokio runtime without
> timers (tokio's clock is std's, which `wasm32-unknown-unknown` does not have),
> which runs for the life of the module. Every export that waits for the runtime
> MUST start its work on that thread and return a promise of the result, so the
> host stays free to start the threads the work asks for. A call before
> `startRuntime` fails with `internal`, a second `startRuntime` fails with
> `thread-failed`, and a pipeline the wrapper frees is dropped on the runtime's
> thread, where its tasks run.

> [spec:drt:def:wasm.errors]
> A `GlueError` is a code and a message. Every export that can fail fails with
> one, and it reaches JavaScript as a plain object, `{ code, message }`. The
> codes are `invalid-argument` (a pipeline name the bundle does not have, or a
> configuration or input that is not JSON), `invalid-bundle` (bytes that are not
> a bundle archive, or whose `pipeline.json` does not describe its pipelines),
> `load-failed` (a pipeline whose commands could not be built), `run-failed` (a
> pipeline that failed on its input, or gave audio), `thread-failed` (a thread
> that could not be started, or a call the runtime dropped) and `internal`. An
> error of the runtime's keeps where it points: its message is followed by its
> diagnostic's help in parentheses, such as
> `(at pipeline.json:/args/model_path)`. `js/runtime/errors.ts` lists every
> code.

> [spec:drt:sem:wasm.output]
> `readBundle(bytes)` reads an archive whose members are stored uncompressed,
> and keeps its bytes for as long as the bundle or a pipeline made from it
> lives. `Bundle.create(name, config)` loads the pipeline `name`, or the default
> one, with `config` given as JSON text. A `Pipeline`'s forward starts the input
> on the runtime's thread and gives an `Output` at once. The input's values pass
> through a channel in the order the pipeline gives them, each as
> `{ type, value }`, where `type` is `string`, `bytes` or `json` and JSON comes
> as its text; `Output.next()` resolves to the next, or to `undefined` once
> there are no more. A failure is the last value sent, and `next()` rejects with
> it. Inputs to one pipeline may overlap, each `Output` giving only its own
> input's values. Dropping an `Output` gives its input up: the task sees the
> channel close and drops the input's stream, which cancels the input in every
> stage.

> [spec:drt:req:wasm.sink+1]
> Only the host may call into JavaScript unasked: each thread imports its own
> copy of `sink.js`, and only the host's is given the wrapper's sink.
> `install(sink, level)` MUST run on the host, once (a second call fails with
> `internal`): it makes its thread the host, sets the log level, and installs a
> panic hook and a global tracing subscriber. A panic on the host MUST reach
> `sink.panic` before it aborts into a trap. Every other thread is a Web Worker
> the host numbered as it created it, from 1 (`util::thread::thread_number`),
> and `worker.js` hands the worker its number. A panic on another thread is
> held under that thread's number until the thread traps, and the host then
> reports the two together through `sink.trap` (`thread N panicked: …`); a trap
> with no panic behind it is reported with the browser's message
> (`thread N trapped: …`). Tracing events
> at or above the level, in the wrapper's numbering (0 is off, then 1 error to 5
> trace), MUST reach `sink.log(level, target, message)`: from the host at once,
> and from other threads through a channel the host drains. The message is the
> event's message followed by its other fields as ` name=value`. Spans are never
> enabled, and an event below the level costs one cached check, which
> `setLogLevel` rebuilds.

> [spec:drt:req:wasm.sink.panics]
> Every panic's message MUST reach the host, with the thread it happened on:
> two threads that panic close together MUST each have their own message
> reported.

## The package

> [spec:drt:def:wasm.package]
> `@divvun/runtime` is the TypeScript wrapper in `js/runtime` over the glue, and
> the only public API of the module: `init`, `version`, `setLogger`,
> `setLogLevel`, the classes `Bundle`, `Pipeline`, `Outputs` and
> `DivvunRuntimeError`, `DIVVUN_RUNTIME_ERROR_CODES`, and their types. It is an
> ES module for Web Workers, in browsers and Deno. The package makes exactly one
> module instance, a `Core` over the generated glue, the `.wasm` beside it and
> the glue's URL, and every call into the module goes through it. The module it
> ships carries none of the runtime's compilers (regex, lexc, twolc, pmatch,
> xfst, foma, BHFST packing), its file I/O, its speech or its syntax
> highlighting: `js/build.mjs` refuses a module whose name section names a
> function from any of them, or that has no names it can check.

> [spec:drt:def:wasm.package.glue]
> `js/runtime/glue.ts` declares the glue as the wrapper uses it: `Glue`, the
> module's exports (the generated init function, `install`, `startRuntime`,
> `setLogLevel`, `version` and `readBundle`); `BundleGlue`, `PipelineGlue` and
> `OutputGlue`, the objects they hand out, each a `GlueObject` that owns module
> memory until its `free()`; `GlueValue`, one value a pipeline gave
> (`wasm.output`); and `GlueSink`, what the module calls back into
> (`wasm.sink`). The wrapper reaches the module only through these types: tsc
> checks the generated module against them where `binding.ts` hands it to the
> package's `Core`, and the unit tests run the wrapper on a fake glue of the
> same shape. `js/runtime/package-core.ts` holds that `Core` for the calls
> that reach the module without being handed one, such as `Bundle.load`:
> `binding.ts` sets it as it makes it, and asking for it before then fails
> with `internal`.

> [spec:drt:req:wasm.package.init]
> `init(source?)` MUST be called, and have resolved, before any other call:
> until then a call throws `not-initialised`. It fails with `init-failed`,
> before loading anything, where the module cannot run: without
> `SharedArrayBuffer` (on a page that is not cross-origin isolated), on a page's
> main thread (where `document` is defined), or without `Worker`. Otherwise it
> loads the module from `source`, a URL (a string is read as one), a `Response`,
> the module's bytes or a `WebAssembly.Module`, by default the `.wasm` beside the
> package, failing with `init-failed` on an HTTP error or a module that does not
> start; installs the sink at the `warn` level; and starts the runtime's thread
> with the glue's URL, which every other thread imports. Every later call MUST
> return the first call's promise, whatever its argument, so there is only ever
> one instance; a start that fails before the module is instantiated lets the
> next call try again.

> [spec:drt:def:wasm.package.errors]
> Every error the package raises for the runtime is a `DivvunRuntimeError`, an
> `Error` named `DivvunRuntimeError` with a `code` from
> `DIVVUN_RUNTIME_ERROR_CODES`, which do not change between releases. The
> wrapper raises `not-initialised`, `init-failed`, `poisoned` and `freed`; the
> module raises `invalid-argument`, `invalid-bundle`, `load-failed`,
> `run-failed`, `thread-failed` and `internal`. A plain `{ code, message }`
> object the glue throws becomes a `DivvunRuntimeError` with that code and
> message, and one whose code the package does not know becomes `internal`, its
> message naming the code.

> [spec:drt:req:wasm.package.poison+1]
> The first trap on any thread MUST poison the instance for good: a
> `WebAssembly.RuntimeError` out of a call, a panic the sink reports
> (`the module panicked on the host: …`), or a trap the sink reports from
> another thread. Every call in flight MUST then reject with `poisoned`, and
> every later call MUST throw `poisoned` without entering the module, its
> message naming the first trap and saying to start the worker again. Each
> panic or trap the sink reports after the first MUST reach the logger as an
> `error` event under the target `divvun_runtime_wasm::sink`, so that none is
> lost. A call during which the instance was poisoned, as by a logger that
> called back in, MUST NOT give its result. Once the instance is poisoned no
> glue object is freed: each is kept for the life of the worker, so that
> wasm-bindgen's finalizers never enter the module.

> [spec:drt:req:wasm.package.free+1]
> Every object that owns module memory (`Bundle`, `Pipeline`, `Outputs`) MUST
> release it on `free()` or `[Symbol.dispose]()`, so that a `using` declaration
> frees it. Freeing it again does nothing, and any other call on a freed object
> MUST throw `freed`, except an `Outputs`'s `return()`, which frees it and
> resolves to `{ done: true }`, and its `next()` once it has freed itself, which
> resolves to `{ done: true }` too (`wasm.package.outputs-done`). An object dropped without `free()` MUST be freed once it
> has been garbage collected, by the package's own `FinalizationRegistry`, which
> holds the glue object so that wasm-bindgen's registry never frees it first. A
> finalizer never throws.

> [spec:drt:req:wasm.package.outputs-done]
> Calling `next()` on an `Outputs` whose values have ended MUST resolve to
> `{ done: true }` again, as every async iterator does, and MUST NOT reject.

> [spec:drt:sem:wasm.package.forward]
> `Bundle.load(source)` reads a bundle from a URL (a string is read as one), a
> `Response` or its bytes, failing with `invalid-argument` when the fetch fails
> or answers an HTTP error, and gives a `Bundle` whose `pipelines`, frozen and
> in `pipeline.json`'s order, and `defaultPipeline` are read once.
> `create(name?, config = {})` loads a pipeline, with `config` written as JSON.
> `Pipeline.forward(input)` sends a string as a string, a `Uint8Array` as bytes
> and anything else as JSON, an input JSON cannot hold being `invalid-argument`,
> and gives an `Outputs`: an async iterator of the input's values in order,
> strings and bytes as they came and JSON parsed. Inputs may overlap, each
> `Outputs` yielding only its own input's values. An `Outputs` frees itself when
> its values run out, when the input fails, after rejecting with the failure,
> and when a loop leaves early, which cancels the input.

> [spec:drt:req:wasm.package.logging]
> The runtime's log events, from every thread, MUST reach one logger: by
> default `consoleLogger`, which writes `target: message` to the console method
> for the event's level, `debug` and `trace` both to `console.debug`.
> `setLogger(logger)` replaces it, `null` puts the default back, and anything
> else that is not a function is `invalid-argument`. `setLogLevel(level)` takes
> `off`, `error`, `warn`, `info`, `debug` or `trace`, each taking in the levels
> before it, and the module sends only the events at those levels; any other
> value is `invalid-argument`, and the default is `warn`. A logger that throws
> MUST NOT throw into the module: its error goes to `console.error`. An event
> level the package does not know reads as `trace`.
