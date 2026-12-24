+++
order 3
+++

# Java and Kotlin

The Java package is `no.divvun:divvun-runtime`, built from
`bindings/java`, for Java 11 or later. It calls
`libdivvun_runtime` through JNA; `bindings/java/README.md` says how JNA
finds the library. For Android 8 or later there is
`no.divvun:divvun-runtime-android`, with the runtime built in, which
`./x build-android` builds from the same sources: `bindings/android/README.md`.

```kotlin
dependencies {
    implementation("no.divvun:divvun-runtime:0.4.1")
}
```

```java
import no.divvun.runtime.Bundle;
import no.divvun.runtime.PipelineHandle;

try (Bundle bundle = Bundle.fromBundle("/path/to/se.drb");
     PipelineHandle pipeline = bundle.create()) {
    System.out.println(pipeline.forward("Mun leat dás.").string());
}
```

```kotlin
import no.divvun.runtime.Bundle

Bundle.fromBundle("/path/to/se.drb").use { bundle ->
    bundle.create(mapOf("suggest" to mapOf("locales" to listOf("se")))).use { pipeline ->
        println(pipeline.forward("Mun leat dás.").json())
    }
}
```

- `Bundle.fromBundle` loads a `.drb` and `Bundle.fromPath` an unpacked
  bundle directory.
- `Bundle.fromBundle(path, pipeline)` loads a pipeline other than the default
  one, and `Bundle.fromBox` reads the `.drb` in place inside another box
  archive, such as an installed package's.
- `create` starts the pipeline, a `PipelineHandle`, and `run` runs one
  input through a pipeline it starts and stops.
- `forward` blocks until the pipeline gives its first value for the input,
  and returns it as a `PipelineResponse`: `bytes()`, `string()`, or
  `json()` and `json(Class)` for JSON output. `forwardLatest` cancels the
  inputs before it, and gives nothing if a later call replaces it in turn.
- A `Speller` takes a bundle loaded with its `speller` pipeline, and gives
  each word of a text as a `SpelledWord`: `check`, `checkLatest` for a word as
  it is typed, and `isCorrect`, which looks for no suggestions.
- `CursorContext.at` gives the word at a cursor and those around it.
- A grammar checker's bundle has `errorPreferences` and `messageLocales`,
  and a speller's `isCorrect`, which throws a `DivvunRuntimeException` for
  the empty string and accepts a string with no letter in it, such as a
  number or punctuation, as the speller checks words alone.
  `Bundle.metadata` reads an archive's metadata without loading it.

Bundles and pipelines hold native memory until they are closed, and any
number of threads may use one at once. A pipeline's `cancel()` cancels its
inputs in flight, whose forwards throw, and leaves it open; `close()`
cancels them too, and frees the pipeline once their forwards have
returned. Neither waits on the other. A forward that begins once its
pipeline is closing, and any other call on a closed bundle or pipeline,
throws `IllegalStateException`. A failure the runtime reports, a panic
inside it among them (`panicked: …`), throws a `DivvunRuntimeException`
with the runtime's message, and the app goes on.
