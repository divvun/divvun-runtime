# The runtime module

`runtime.forward`, which runs its input through the pipeline of another
bundle. The module is in builds with `fs`.

> [spec:drt:req:runtime.forward+1]
> `runtime.forward` takes one argument it cannot do without,
> `pipeline_path`, of type `path`: the path of another bundle's `.drb`
> archive among the calling bundle's assets. It MUST be read as every
> command reads its models, through the calling bundle's `Context`: under
> `assets/` for a bundle read from a directory, from the root of a bundle
> archive, in a file or in memory, or by an `@` path relative to the
> bundle's directory in a dev pipeline; and `divvun-runtime bundle` checks
> it is there, as it checks every `path` argument.

> [spec:drt:req:runtime.forward.load]
> Building `runtime.forward` MUST open the bundle `pipeline_path` names and
> load its default pipeline. A missing `pipeline_path`, or a bundle that does
> not open or whose pipeline does not load, MUST fail building the command
> with an error located at `/args/pipeline_path`.

> [spec:drt:req:runtime.forward.run]
> Running `runtime.forward` on a string MUST run the string through the other
> bundle's pipeline as one input, with the command's configuration as that
> pipeline's configuration, and give the values that pipeline gives for it,
> in order. An error the other pipeline gives for the input MUST fail the
> input with that error.

> [spec:drt:req:runtime.forward.output]
> `runtime.forward` MUST declare that it gives whatever the other bundle's
> pipeline gives, not a string, so the TypeScript API and the CLI describe its
> output truthfully.

> [spec:drt:req:runtime.forward.reuse+1]
> `runtime.forward` MUST run every input given one configuration through the
> one pipeline of the other bundle that it keeps for that configuration, and
> start that pipeline only when it keeps none for it: for the first input
> given that configuration, or the first after the pipeline was closed.
> Configurations are the same when they are equal as JSON values, whatever
> the order of an object's keys.

> [spec:drt:req:runtime.forward.bound]
> `runtime.forward` MUST keep at most four of the other bundle's pipelines,
> except while more than four configurations each have an input in flight.
> After it starts a pipeline, and after an input ends or is given up, it
> closes the least recently used of its pipelines that have no input in
> flight, until it keeps four or none of them is idle. A pipeline is used
> when an input is given to it and when one ends. A pipeline with an input in
> flight is never closed.
