# @divvun/runtime

Divvun Runtime for Web Workers. It loads pipeline bundles (`.drb`, as
`divvun-runtime bundle` writes them) and runs their pipelines: CG-3, HFST
tokenisers and lookup, spellers, jq and the divvun grammar-checker commands.
Speech is not in the module.

The runtime's threads are Web Workers of its own, which share the module's
memory. So:

- Import the package in a **Web Worker**, in a browser or in Deno. The worker
  that calls `init()` starts every other thread, so it must never block. A
  page's main thread cannot host it.
- On the web, serve the page **cross-origin isolated** (`Cross-Origin-Opener-Policy: same-origin`
  and `Cross-Origin-Embedder-Policy: require-corp`), or there is no shared
  memory.

```ts
import { Bundle, init } from "@divvun/runtime";

await init();
const bundle = await Bundle.load(new URL("./grammar.drb", import.meta.url));
console.log(bundle.pipelines, bundle.defaultPipeline);

const pipeline = await bundle.create(); // or create("name", { command: config })
for await (const value of pipeline.forward("Mun leat")) {
  console.log(value); // a string, bytes, or a value parsed from JSON
}
pipeline.free();
bundle.free();
```

Each call that waits for the runtime returns a promise, and the worker stays
free while the work runs. Pipelines run at once, and so may inputs to one
pipeline: each `forward` yields its own input's values, while one stage
works on an input and the next stage on the one before. Leaving a
`for await` loop early cancels its input, and an input that fails leaves
the pipeline running for the next. Commands that wait, such as
`debug::trickle`, keep time with the worker's own timers. Errors are
`DivvunRuntimeError`s, whose `code` is one of `DIVVUN_RUNTIME_ERROR_CODES`.
A trap on any thread poisons the module: every later call, and every call
in flight, rejects with `poisoned`, naming the first trap and, for a panic,
the thread it was on. Each panic or trap after the first goes to the logger
as an error.

## Building

```sh
node js/build.mjs          # js/runtime/dist
node js/build.mjs --test   # and the test build, in target/js-test
```

The build needs a nightly toolchain with `rust-src` (std is rebuilt with
atomics), the `wasm32-unknown-unknown` target, the wasm-bindgen CLI at the
version `crates/divvun-runtime-wasm` pins, and `npx`; `wasm-opt` is used
when it is on `PATH`.

## Testing

```sh
cd js && deno check && deno test runtime/            # unit tests, no build needed
node js/build.mjs --test
cd js && deno test --allow-read test/                # the scenario under Deno
node js/test/browser.mjs                             # the scenario in headless Chrome
```

The scenario runs the fixture bundles that
`crates/divvun-runtime-wasm/examples/js_fixtures.rs` writes, and checks the
module gives what the native runtime gives for each input.
