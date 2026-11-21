# ``DivvunRuntime``

Load a pipeline bundle, start its pipeline, and run text through it.

## Overview

Divvun Runtime runs language processing pipelines: spell checking, grammar
checking and more, each defined by a bundle. This package calls the
runtime's C library, `libdivvun_runtime`.

```swift
import DivvunRuntime

let bundle = try PipelineBundle.fromBundle("/path/to/se.drb")
let pipeline = try bundle.create()
let output = try pipeline.forward("Mun leat dás.")
print(output.string)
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

### Errors

- ``DivvunRuntimeError``
