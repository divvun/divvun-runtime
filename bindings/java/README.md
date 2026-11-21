# Divvun Runtime for Java and Kotlin

Java bindings to Divvun Runtime: load a pipeline bundle, start its pipeline,
and run text through it. They call the runtime's native library through
[JNA](https://github.com/java-native-access/jna), and run on Java 11 or
later and on Android.

```kotlin
dependencies {
    implementation("no.divvun:divvun-runtime:0.4.0")
}
```

The version is the runtime crate's, read from the root `Cargo.toml`. The
package is `no.divvun.runtime`.

## The native library

The binding loads `divvun_runtime`, which `crates/divvun-runtime-ffi`
builds: `libdivvun_runtime.so` on Linux and Android,
`libdivvun_runtime.dylib` on macOS, and `divvun_runtime.dll` on Windows.

```sh
./x build-lib                       # every module, into target/release
./x build-lib --target <triple>     # into target/<triple>/release
cargo build -p divvun-runtime-ffi --release --no-default-features
                                    # without speech, as the tests use it
```

JNA looks for it, the first time the binding is used, in the directories
of the `jna.library.path` system property, then in the system's library
path (`java.library.path`, `LD_LIBRARY_PATH`, `DYLD_LIBRARY_PATH` or
`PATH`):

```sh
java -Djna.library.path=/path/to/divvun-runtime/target/release -jar app.jar
```

## Android

JNA's jar carries no Android libraries; its AAR does. Swap one for the
other:

```kotlin
dependencies {
    implementation("no.divvun:divvun-runtime:0.4.0") {
        exclude(group = "net.java.dev.jna", module = "jna")
    }
    implementation("net.java.dev.jna:jna:5.19.1@aar")
}
```

Then put a `libdivvun_runtime.so` for each ABI the app ships in
`src/main/jniLibs/<abi>/`:

| ABI | Target |
| --- | --- |
| `arm64-v8a` | `aarch64-linux-android` |
| `armeabi-v7a` | `armv7-linux-androideabi` |
| `x86_64` | `x86_64-linux-android` |
| `x86` | `i686-linux-android` |

`./x build-lib --target aarch64-linux-android` builds one with
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk).

## Use

A `Bundle` is a loaded bundle: a `.drb` archive (`Bundle.fromBundle`) or an
unpacked bundle directory (`Bundle.fromPath`). `create()` starts its
pipeline, a `PipelineHandle`, and `forward` runs an input through it. Both
hold native memory until they are closed, and both may be used from any
number of threads at once. Every failure the runtime reports is a
`DivvunRuntimeException`, with the runtime's message.

Java:

```java
import no.divvun.runtime.Bundle;
import no.divvun.runtime.PipelineHandle;

import java.util.List;
import java.util.Map;

try (Bundle bundle = Bundle.fromBundle("/path/to/se.drb");
     PipelineHandle pipeline = bundle.create(Map.of("suggest", Map.of("locales", List.of("se"))))) {
    Object errors = pipeline.forward("Mun leat dás.").json();
    System.out.println(errors);
}
```

Kotlin:

```kotlin
import no.divvun.runtime.Bundle

Bundle.fromBundle("/path/to/se.drb").use { bundle ->
    bundle.create().use { pipeline ->
        println(pipeline.forward("Mun leat dás.").string())
    }
}
```

`create` takes each command's configuration by the command's name in the
pipeline. `Bundle.run` starts the pipeline for one input. Bundles with a
grammar checker or a speller have `errorPreferences`, `messageLocales` and
`isCorrect`. `Bundle.metadata` and `Bundle.metadataKeys` read an archive's
metadata without loading it.

## Building

The build is Gradle's, through its wrapper, and needs JDK 17 or later to
run. The library is compiled for Java 11.

```sh
cargo build -p divvun-runtime-ffi --release --no-default-features
bindings/java/gradlew -p bindings/java build
```

`build` compiles, checks the Javadoc, and runs the tests, which load the
native library from `target/release` and the bundles in
`bindings/fixtures`. `-Pdivvun.libraryDir=<dir>` loads the library from
somewhere else.
