# Divvun Runtime for Android

Spell checking with a Divvun proofing bundle, in Kotlin or Java, for Android 8
(API level 26) and later on arm64-v8a. The library holds the runtime itself:
there is nothing else to install.

```kotlin
dependencies {
    implementation("no.divvun:divvun-runtime-android:0.4.1")
}
```

```kotlin
import no.divvun.runtime.Bundle as ProofingBundle
import no.divvun.runtime.CursorContext
import no.divvun.runtime.Speller

// The bundle stays in the package's box: its models are memory-mapped there.
val speller = ProofingBundle.fromBox(boxPath, "share/divvun/proofing/se.drb", "speller")
    .use { Speller(it) }

val word = CursorContext.at(before, after).current()
speller.checkLatest(word).ifPresent { words ->
    words.firstOrNull()?.let { println("${it.isCorrect} ${it.suggestions().map { s -> s.value() }}") }
}
```

- `Speller.check` gives the words of a text, each a `SpelledWord`.
  `checkLatest` does so in place of the text before it, for a word as it is
  typed: a call that a later one replaces gives an empty `Optional`. Both
  block, so call them off the main thread.
- `Speller.isCorrect` only checks, on whatever thread, without waiting for the
  suggestions of another.
- `Speller(bundle, suggestions)` takes which words get suggestions:
  `Speller.Suggestions.INCORRECT`, the default, `ALL` or `NONE`.
- `Speller(bundle, suggestions, searchBudget)` limits the search for one
  word's suggestions, to `Speller.DEFAULT_SEARCH_BUDGET` steps, 30000, unless
  told otherwise. A larger limit finds more suggestions far from the word, and
  takes more memory: without one, a search can take hundreds of megabytes.
- `CursorContext.at` gives the word at the cursor and the two on each side of
  it.
- Every failure the runtime reports is a `DivvunRuntimeException`.

Name the pipeline. Without one, the bundle's default pipeline is loaded, which
for many languages is a whole grammar checker.

A speller holds its bundle's models, mapped from the box, until `close()`. To
take a new version of a package, make a speller of it and close the old one;
closing waits for the checks still running, and cancels those it can.

The library holds the runtime's `spell` module. One built with
`./x build-android --grammar` runs grammar checkers' pipelines as well.

## Notices

`Notice.all()` gives everything linked into the library, and JNA, with the
licence each is used under and that licence's text, for the app to show: most
of those licences ask for that.

```kotlin
for (notice in Notice.all()) {
    println("${notice.name()} ${notice.version().orElse("")}: ${notice.licence()}")
}
```

The same list is the Java resource `/no/divvun/runtime/notices.json`, an array
of objects with `name`, `version`, `licence`, `url` and `text`.

## What it depends on

JNA's Android library, `net.java.dev.jna:jna`, alone. The rules R8 needs come
with the library. The API is that of `bindings/java`, whose sources this
builds, with one difference: JSON is read with Android's own classes, not
Jackson, so `PipelineResponse.json(Class)` takes only the classes `json()`
gives, such as `Map` and `List`.

## Building

```sh
./x build-android   # target/android/divvun-runtime-android-<version>.aar
./x test-android    # and test it on the connected device or emulator
```

Both need the Android SDK (`ANDROID_HOME`) with an NDK of version 28 or later,
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk), JDK 17 or later, the Rust
target `aarch64-linux-android`, and the component `rust-src`, which has the
standard library's licences. To publish the library to a Maven repository
of the machine's own, which an app can then depend on:

```sh
bindings/java/gradlew -p bindings/android publishToMavenLocal
```
