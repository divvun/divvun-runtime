# The runtime module

`runtime.forward`, which runs its input through the pipeline of another
bundle. The module is in builds with `fs`.

## Fixes

This states behaviour the code does not have yet.

> [spec:drt:req:runtime.forward]
> `runtime.forward` takes one argument it cannot do without,
> `pipeline_path`, of type `path`: the path of another bundle's `.drb`
> archive among the calling bundle's assets. It is read as every command
> reads its models, through the calling bundle's `Context`: under `assets/`
> for a bundle read from a directory, from the root of a bundle archive, or
> by an `@` path relative to the bundle's directory in a dev pipeline; and
> `divvun-runtime bundle` checks it is there, as it checks every `path`
> argument. Building the command MUST open that bundle and load its default
> pipeline. A missing `pipeline_path`, or a bundle that does not open or
> whose pipeline does not load, is an error that fails building the
> command, located at `/args/pipeline_path`. Running the command on a
> string MUST run the string through the other bundle's pipeline as one input,
> with the command's configuration as that pipeline's configuration, and
> give the values that pipeline gives for it, in order; an error the other
> pipeline gives for the input fails the input with that error.

## More defects to fix

> [spec:drt:req:runtime.forward.output]
> `runtime.forward` MUST declare that it gives whatever the other bundle's
> pipeline gives, not a string, so the TypeScript API and the CLI describe its
> output truthfully.

> [spec:drt:req:runtime.forward.reuse]
> `runtime.forward` MUST start the other bundle's pipeline once for each
> configuration it is run with, and run every input given that configuration
> through that one pipeline.
