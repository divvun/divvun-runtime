# Divvun Runtime for Swift

Swift bindings to Divvun Runtime: load a pipeline bundle, start its
pipeline, and run text through it, on macOS 10.15 and iOS 13 or later.

```swift
import DivvunRuntime

let bundle = try DivvunRuntime.Bundle.fromBundle("/path/to/se.drb")
let pipeline = try bundle.create()
print(try pipeline.forward("Mun leat dás.").string)
```

Foundation has a `Bundle` too, so where both are imported, name this one
`DivvunRuntime.Bundle`.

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
Version: 0.4.0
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

A `Bundle` is a loaded bundle: a `.drb` archive (`Bundle.fromBundle`) or an
unpacked bundle directory (`Bundle.fromPath`). `create(config:)` starts its
pipeline, a `PipelineHandle`, and `forward` runs an input through it. Both
are freed when the last reference to them goes, and both may be used from
any number of threads at once. Every failure the runtime reports is a
`DivvunRuntimeError`, with the runtime's message.

`create(config:)` takes each command's configuration by the command's name
in the pipeline. `Bundle.run(_:config:)` starts the pipeline for one input.
Bundles with a grammar checker or a speller have `errorPreferences`,
`messageLocales` and `isCorrect`. `Bundle.metadata(ofBundleAt:key:)` and
`Bundle.metadataKeys(ofBundleAt:)` read an archive's metadata without
loading it.

## Testing

The tests load the bundles in `bindings/fixtures`.

```sh
cargo build -p divvun-runtime-ffi --release --no-default-features
cd bindings/swift
swift test -Xlinker -L../../target/release -Xlinker -rpath -Xlinker $PWD/../../target/release
```
