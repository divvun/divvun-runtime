# ``DivvunRuntime``

Load a pipeline bundle, start its pipeline, and run text through it.

## Overview

Divvun Runtime runs language processing pipelines: spell checking, grammar
checking and more, each defined by a bundle.

```swift
import DivvunRuntime

let bundle = try PipelineBundle.fromBundle("/path/to/se.drb")
let pipeline = try bundle.create()
let output = try pipeline.forward("Mun leat dás.")
print(output.string)
```

A keyboard loads the `speller` pipeline of the proofing bundle in an
installed package, and asks it about each word as it is typed:

```swift
let speller = try Speller(
    .fromBundle(box, member: "share/divvun/proofing/se.drb", pipeline: "speller"))
let word = try CursorContext(before: before, after: after).current
if let spelled = try speller.checkLatest(word)?.first {
    show(spelled.isCorrect, spelled.suggestions.map(\.value))
}
```

A ``PipelineBundle`` and a ``PipelineHandle`` hold native memory until the
last reference to them goes. Both may be used from any number of threads at
once. A pipeline takes up to 16 inputs at a time, and a call beyond that
waits for one of them to finish. Every failure the runtime reports is a
``DivvunRuntimeError``.

## Topics

### Loading a bundle

- ``PipelineBundle``

### Running a pipeline

- ``PipelineHandle``
- ``PipelineResponse``

### Spelling

- ``Speller``
- ``SpelledWord``
- ``CursorContext``

### Errors

- ``DivvunRuntimeError``
