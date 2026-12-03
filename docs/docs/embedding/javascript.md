+++
order 4
+++

# JavaScript

`@divvun/runtime`, in `js/runtime`, is the runtime as WebAssembly, for Web
Workers in browsers and in Deno. It runs every module but `speech` and
`runtime`.

The runtime's threads are Web Workers of its own, which share the
module's memory, so:

- import the package in a Web Worker; the worker that calls `init()`
  starts every other thread, so it must never block;
- on the web, serve the page cross-origin isolated
  (`Cross-Origin-Opener-Policy: same-origin` and
  `Cross-Origin-Embedder-Policy: require-corp`), or there is no shared
  memory.

```ts
import { Bundle, init } from "@divvun/runtime";

await init();
const bundle = await Bundle.load(new URL("./se.drb", import.meta.url));
const pipeline = await bundle.create();
for await (const value of pipeline.forward("Mun leat dás.")) {
  console.log(value); // a string, bytes, or a value parsed from JSON
}
pipeline.free();
bundle.free();
```

Each call that waits for the runtime returns a promise.
`bundle.create(name, config)` loads the pipeline `name`, or the default
one, with each command's configuration by the command's name. Inputs to
one pipeline may overlap, each `forward` yields its own input's values,
and leaving a `for await` loop early cancels its input. Errors are
`DivvunRuntimeError`s, whose `code` is one of
`DIVVUN_RUNTIME_ERROR_CODES`. A panic or trap on any of the module's
threads poisons it: every call in flight and every later call fails with
`poisoned`, naming the first panic or trap and, for a panic, the thread it
was on. Start the worker again to recover. `js/runtime/README.md` says how
to build and test the package.
