+++
order 2
+++

# Swift

The Swift package is `bindings/swift`, for macOS 10.15 and iOS 13 or
later. It links `libdivvun_runtime`; `bindings/swift/README.md` says how to
build it and make it findable.

```swift
import DivvunRuntime

let bundle = try PipelineBundle.fromBundle("/path/to/se.drb")
let pipeline = try bundle.create(config: ["suggest": ["locales": ["se"]]])
let output = try pipeline.forward("Mun leat dás.")
print(output.string)
```

- `PipelineBundle.fromBundle(_:)` loads a `.drb` and
  `PipelineBundle.fromPath(_:)` an unpacked bundle directory.
- `create(config:)` starts the pipeline, a `PipelineHandle`, and
  `run(_:config:)` runs one input through a pipeline it starts and stops.
- `forward(_:)` blocks until the pipeline gives its first value for the
  input, and returns it as a `PipelineResponse`: its `data`, its `string`,
  or `json()` and `decode(_:using:)` for JSON output.
- A grammar checker's bundle has `errorPreferences(locales:)` and
  `messageLocales()`, and a speller's `isCorrect(_:)`, which throws a
  `DivvunRuntimeError` for the empty string and accepts a string with no
  letter in it, such as a number or punctuation, as the speller checks
  words alone.
  `PipelineBundle.metadata(ofBundleAt:key:)` reads an archive's metadata
  without loading it.

Bundles and pipelines are freed when the last reference to them goes, and
any number of threads may use one at once. A pipeline's `cancel()` cancels
its inputs in flight, whose forwards throw, and leaves it ready for the
next. A failure the runtime reports, a panic inside it among them
(`panicked: …`), throws a `DivvunRuntimeError` with the runtime's message,
and the app goes on.
