+++
title "Embedding"
order 7
+++

# Embedding the Runtime

The CLI runs pipelines for development. An app runs them by embedding the
runtime, through one of these:

| Language | Package | Guide |
| --- | --- | --- |
| Rust | the `divvun-runtime` crate | [Rust](./rust.md) |
| Swift | the `DivvunRuntime` package, in `bindings/swift` for macOS and `bindings/ios` for iOS | [Swift](./swift.md) |
| Java and Kotlin | `no.divvun:divvun-runtime`, in `bindings/java`, and `no.divvun:divvun-runtime-android`, in `bindings/android` | [Java and Kotlin](./java.md) |
| JavaScript and TypeScript | `@divvun/runtime`, in `js/runtime` | [JavaScript](./javascript.md) |

Each works the same way:

1. **Load a bundle**: a `.drb` archive, as `divvun-runtime bundle` writes
   one, or, outside JavaScript, an unpacked bundle directory,
   `pipeline.json` beside an `assets` directory of the files it names.
   The bundle's default pipeline is the one loaded, unless the app names
   another; no other is.
2. **Start its pipeline** with a configuration: a JSON object whose keys
   name the pipeline's commands, each with that command's configuration,
   as the [configuration reference](../reference/configuration.md)
   describes. The same object is what the CLI's `-c` options build.
3. **Forward input** through the pipeline, as many times as needed. The
   input is a string, bytes or JSON, whichever the pipeline's entry takes;
   Swift and Java forward strings alone. A running pipeline takes up to 16
   inputs at a time, from any number of threads, and a call beyond that
   waits for one of them to finish.

On a computer, Swift and Java call the runtime's shared library,
`libdivvun_runtime`,
which `crates/divvun-runtime-ffi` builds (`./x build-lib`), through the C
ABI that `bindings/c/divvun_runtime.h` declares. The iOS and Android packages
have it built in, with the `spell` module alone unless they are built with
`--grammar`. The JavaScript package
carries the runtime as WebAssembly, without the `speech` and `runtime`
modules.
