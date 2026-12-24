# Divvun Runtime for Swift

Swift bindings to Divvun Runtime: load a pipeline bundle, start its
pipeline, and run text through it, on macOS 10.15 and iOS 13 or later.

```swift
import DivvunRuntime

let bundle = try PipelineBundle.fromBundle("/path/to/se.drb")
let pipeline = try bundle.create()
print(try pipeline.forward("Mun leat dás.").string)
```

An iOS app takes the package `bindings/ios` builds from these sources, which
has the runtime built in and needs nothing below. This one is for macOS, and
is built by Swift 6 (Xcode 16) or later.

## The native library

The package links `libdivvun_runtime`, which `crates/divvun-runtime-ffi`
builds:

```sh
./x build-lib                       # every module, into target/release
./x build-lib --target <triple>     # into target/<triple>/release
cargo build -p divvun-runtime-ffi --release --no-default-features
                                    # without speech, as the tests use it
```

Its C module, `CDivvunRuntime`, is a system library that finds the library
through pkg-config, as `divvun-runtime`. Nothing in this repository writes
that `.pc` file; one in a directory on `PKG_CONFIG_PATH` reads:

```
libdir=/path/to/divvun-runtime/target/release

Name: divvun-runtime
Description: Divvun Runtime
Version: 0.4.1
Libs: -L${libdir} -ldivvun_runtime
```

Without one, pass the library's directory to the linker, and, for a
dynamic library, to the loader:

```sh
LIB=/path/to/divvun-runtime/target/release
swift build -Xlinker -L$LIB -Xlinker -rpath -Xlinker $LIB
```

In Xcode, add the directory to Library Search Paths, and embed the library
or link the static `libdivvun_runtime.a` instead.

## Use

A `PipelineBundle` is a loaded bundle: a `.drb` archive
(`PipelineBundle.fromBundle`) or an unpacked bundle directory
(`PipelineBundle.fromPath`). `fromBundle(_:pipeline:)` loads a pipeline other
than the default one, and `fromBundle(_:member:pipeline:)` reads an archive
in place inside another, such as a package's box. `create(config:)` starts
its pipeline, a `PipelineHandle`, and `forward` runs an input through it;
`forwardLatest` does so in place of the inputs before it. Both are freed
when the last reference to them goes, and both may be used from any number
of threads at once. A `Speller` is a proofing bundle's `speller` pipeline
with typed answers, and a `CursorContext` the words around a cursor. Every failure the runtime reports is a
`DivvunRuntimeError`, with the runtime's message.

`create(config:)` takes each command's configuration by the command's name
in the pipeline. `PipelineBundle.run(_:config:)` starts the pipeline for one
input. Bundles with a grammar checker or a speller have `errorPreferences`,
`messageLocales` and `isCorrect`. `PipelineBundle.metadata(ofBundleAt:key:)`
and `PipelineBundle.metadataKeys(ofBundleAt:)` read an archive's metadata
without loading it.

## Testing

The tests load the bundles in `bindings/fixtures`.

```sh
cargo build -p divvun-runtime-ffi --release --no-default-features
cd bindings/swift
swift test -Xlinker -L../../target/release -Xlinker -rpath -Xlinker $PWD/../../target/release
```
