# Module Divvun Runtime for Java

Java and Kotlin bindings to Divvun Runtime, which runs language processing
pipelines: spell checking, grammar checking and more. Load a bundle with
`Bundle.fromBundle`, start its pipeline with `Bundle.create`, and run text
through it with `PipelineHandle.forward`.

# Package no.divvun.runtime

Load a pipeline bundle, start its pipeline, and run text through it. Every
failure the runtime reports is a `DivvunRuntimeException`.
