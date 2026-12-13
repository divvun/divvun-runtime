# The playground

This concern is the desktop playground in `playground/`, as far as it opens
pipelines: what it reads to load one, and what it writes.

## Opening a pipeline

> [spec:drt:req:playground.typescript]
> The playground MUST open a TypeScript pipeline, a `.ts` file or a directory
> holding `pipeline.ts`, as `divvun-runtime run` does, through the shared
> `ts::pipeline::definition` of the `deno` feature: the bindings written to
> `.divvun-rt` beside the pipeline, the pipeline type-checked with `deno
> check`, and its definition built in memory by running it through Deno, then
> loaded with `Bundle::from_definition`, the directory of the pipeline's
> source giving its assets and the base of its `@` paths. It MUST NOT read or
> write a `pipeline.json` beside a TypeScript pipeline, and a pipeline that
> has none MUST open. A directory with no `pipeline.ts` is an unpacked bundle,
> read from its `pipeline.json`, and a `.drb` file a bundle archive. A
> pipeline that fails to type-check or to run through Deno MUST fail to
> open, with Deno's message.
