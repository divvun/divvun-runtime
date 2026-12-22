# Divvun Runtime for iOS

Spell checking with a Divvun proofing bundle, in Swift, for iOS 26 and later.
The package holds the runtime itself, for devices and the simulator (arm64):
there is nothing else to install or link.

```swift
import DivvunRuntime

// The bundle stays in the package's box: its models are memory-mapped there.
let speller = try Speller(
    .fromBundle(boxPath, member: "share/divvun/proofing/se.drb", pipeline: "speller"))

let word = try CursorContext(before: before, after: after).current
if let spelled = try speller.checkLatest(word)?.first {
    print(spelled.isCorrect, spelled.suggestions.map(\.value))
}
```

- `Speller.check(_:)` gives the words of a text, each a `SpelledWord`.
  `checkLatest(_:)` does so in place of the text before it, for a word as it
  is typed: a call that a later one replaces returns nil. Both block, so call
  them off the main thread.
- `Speller.isCorrect(_:)` only checks, on whatever thread, without waiting for
  the suggestions of another.
- `Speller(_:suggestions:)` takes which words get suggestions: `.incorrect`,
  the default, `.all` or `.none`.
- `Speller(_:searchBudget:)` limits the search for one word's suggestions, to
  30000 steps unless told otherwise. A larger limit finds more suggestions far
  from the word, and takes more memory: without one, a search can take
  hundreds of megabytes, and iOS ends a keyboard that takes much less.
- `CursorContext(before:after:)` gives the word at the cursor and the two on
  each side of it.
- Every failure is a `DivvunRuntimeError` with the runtime's message.

Name the pipeline. Without one, the bundle's default pipeline is loaded, which
for many languages is a whole grammar checker.

A speller, bundle or pipeline is freed when the last reference to it goes, and
the files it mapped with it. To take a new version of a package, make a speller
of it and let go of the old one; checks still running keep the old one until
they end.

The package holds the runtime's `spell` module. One built with
`./x build-ios --grammar` runs grammar checkers' pipelines as well.

## Notices

`Notice.all()` gives everything linked into the package, with the licence it
is used under and that licence's text, for the app to show: most of those
licences ask for that.

```swift
List(try Notice.all()) { notice in
    NavigationLink(notice.id) { ScrollView { Text(notice.text) } }
}
```

The same list is `notices.json` in the framework, an array of objects with
`name`, `version`, `licence`, `url` and `text`.

## In an app with a keyboard extension

Make the app's own target depend on the package as well as the extension's,
even if the app's code does not use it. Xcode then puts one copy of the
framework in the app, which both use. When the extension's target alone
depends on it, Xcode puts it nowhere, and the keyboard fails to start.

## Building

```sh
./x build-ios   # target/ios/DivvunRuntime, and its archive for a registry
./x test-ios    # and test it on a simulator
```

Both need Xcode 26 or later, the Rust targets `aarch64-apple-ios` and
`aarch64-apple-ios-sim`, and the component `rust-src`, which has the standard
library's licences. An app can depend on `target/ios/DivvunRuntime` by its
path. The API is that of `bindings/swift`, whose sources this builds.
