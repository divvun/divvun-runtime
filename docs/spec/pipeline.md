# Pipelines

This concern is the pipeline definition a bundle's `pipeline.json` holds, and
the running pipeline, a `PipelineHandle`, that `Bundle::create` starts from one
and that inputs are forwarded through.

## The pipeline definition

> [spec:drt:def:pipeline.definition+1]
> A pipeline definition (`ast::PipelineDefinition`) is the JSON object of one
> pipeline, with the keys `entry`, `output`, `commands` and, optionally, `dev`.
> `entry` is `{ "value_type": … }`, where the value type (`ast::ValueType`) is
> `string` for text, `bytes` for raw bytes or `json` for a JSON value: what the
> pipeline takes. A definition whose value type is none of them does not
> parse. `output` is a ref naming the command whose output is the
> pipeline's. `commands` is an object of commands by id, kept in the
> order the JSON gives them; the ids are also the keys of the configuration a
> pipeline is started with. `dev` is a boolean, `false` when absent. Keys the
> definition does not name, such as the `type` marks the TypeScript API writes
> on its objects, are ignored.

> [spec:drt:req:pipeline.entry-type]
> An entry's `value_type` MUST say what the pipeline takes, `string`, `bytes`
> or `json`, and forwarding a value of another type MUST fail that input with
> an error naming both. `path` is not a value type, and the TypeScript API has
> no `PathEntry`.

> [spec:drt:def:pipeline.definition.bundle]
> A bundle's `pipeline.json` (`ast::PipelineBundle`) is an object of `version`,
> the format version, `1` so far; `default`, the name of the pipeline loaded
> when none is named; and `pipelines`, an object of pipeline definitions by
> name, kept in the order the JSON gives them. Nothing checks that `default`
> names one of the `pipelines`.

> [spec:drt:req:pipeline.definition.version-check]
> Reading `pipeline.json` MUST refuse a `version` other than `1` with an
> error that names the version it found.

> [spec:drt:req:pipeline.definition.legacy]
> `PipelineBundle::from_json` MUST read JSON that has a `version` key as a
> bundle's `pipeline.json`, and JSON that has none as the older form, a single
> pipeline definition, which becomes the only pipeline, named `default`, of a
> bundle of version `1` whose `default` is `default`. JSON of neither shape MUST
> give the deserialization error rather than panic.

> [spec:drt:req:pipeline.definition.lookup]
> `PipelineBundle::get_pipeline(None)` MUST give the pipeline `default` names,
> and `get_pipeline(Some(name))` the pipeline `name`; either MUST give `None`
> when the bundle has no such pipeline. `PipelineBundle::list_pipelines` MUST
> list the name of every pipeline, in the order of `pipelines`.

> [spec:drt:def:pipeline.definition.command]
> A command (`ast::Command`) is one step of a pipeline. `module` and `command`
> name a command of a runtime module (`hfst` and `tokenize`, say); `args` holds
> its arguments by name, and is empty when absent; `input` is what it runs on;
> `returns` names the type of value it gives; and `kind`, when present, is the
> format of its output for tools that show it, such as `cg3` or `audio`. `input`
> is a ref, `{ "ref": id }` (`InputValue::Single`), or an array of refs
> (`InputValue::Multiple`). A ref's id is the id of a command among the same
> pipeline's `commands`, or `#/entry` for the pipeline's entry.

> [spec:drt:req:pipeline.merge+1]
> The TypeScript API's `merge(...inputs)` MUST NOT make a pipeline that names a
> module the runtime does not have, such as a `std::merge` command: there is no
> `std` module. Until the runtime runs commands with several inputs, calling
> `merge` MUST fail while the pipeline function runs, with an error saying that
> a command cannot yet take several inputs, so that the CLI reports it when it
> reads the pipeline rather than when a bundle is loaded.

> [spec:drt:def:pipeline.definition.arg+1]
> An argument (`ast::Arg`) is `{ "type", "value" }`. `type` is the type the
> runtime reads the value as, such as `string`, `int`, `path` (a file among the
> bundle's assets), `[path]` or `{path}`. `value` is a JSON value
> (`ast::Value`): a number, a boolean, a string, which is also how a path is
> written, an array, or an object. A whole number that fits in an `isize` is an
> `Int`, and any other number, such as `0.5`, a `Float`, an `f64`. A `value`
> that is `null` or absent is no value. An optional `value_type` is read and
> ignored.

> [spec:drt:def:pipeline.definition.dev]
> A development pipeline is one whose `dev` is `true`. The CLI writes one for
> each function of a `pipeline.ts` whose name ends in `_dev`, naming it after
> the function without the suffix, kebab-cased. A development pipeline may name
> files by `@` paths, relative to the directory of its `pipeline.ts`, and is
> left out of the assets a bundle lists and of the `.drb` archives the CLI
> writes.

> [spec:drt:req:pipeline.definition.assets]
> `PipelineDefinition::assets` MUST list the asset paths its commands take, as
> written and unresolved. For each argument whose `type` contains `path`, a
> string value is one path, an array of nothing but strings is a path per
> element, and an object of strings is a path per value; an array with a
> non-string in it, a number, a boolean and no value give none. A path named
> twice is listed twice. `PipelineBundle::assets` MUST list those of every
> pipeline that is not a development pipeline.

> [spec:drt:req:pipeline.assets-map]
> Reading an argument as a map MUST NOT panic on an object whose values are not
> all strings. `Value::try_as_map_path` and `Value::try_as_map_string` MUST give
> `None` for such an object, as `try_as_array_path` and `try_as_array_string`
> do for an array with a non-string in it, and `PipelineDefinition::assets` and
> `PipelineBundle::assets` MUST list no path for such an argument.

## Running a pipeline

> [spec:drt:def:pipeline.handle+1]
> A pipeline handle (`ast::PipelineHandle`) is a running pipeline, which
> `Bundle::create` starts: a stage for each command it wires, joined by
> bounded channels from the entry to the output command, one into each stage,
> which `forward` runs inputs through; and a router, which gives each event
> out of the output command to the stream of the input it belongs to. Each `create` starts a new handle with stages of its own,
> sharing the commands the `Bundle` initialized. A handle keeps the commands it
> runs alive, so it goes on working after its `Bundle` is dropped.

> [spec:drt:def:pipeline.handle.envelope]
> An envelope (`modules::Envelope`) is an event on a channel between stages,
> with the id of the input it belongs to. The events (`modules::PipelineEvent`)
> are `Value`, a value of the input; `Error`, the input failed; `Finish`, the
> input has no more values; `Cancel`, drop the work for the input; and `Close`,
> which tears the pipeline down and belongs to no input. A handle numbers its
> inputs from 1, in the order it takes them; a `Close` carries 0.

> [spec:drt:def:pipeline.handle.stage+1]
> A stage is the task `CommandRunner::forward_stream` spawns for one command of
> a running pipeline. It reads envelopes from a channel of its own, which the
> stage before it, or the entry, fills, through an inbox (`modules::Inbox`),
> and sends its own through a `modules::PipelineValueTx` into the channel of
> each stage that takes its output, and of the handle's router when its command
> is the output, waiting for room in each. The default stage takes the values
> one at a time, in the order they come, runs the command's `forward` on each,
> and sends what it gives with the input's id; every other event goes on as it
> came, after the values before it. An inbox hands back, in order, the events
> read ahead while the stage worked, reading at most `CHANNEL_CAPACITY` ahead
> and then none until the work is done: `Inbox::watch` runs the work for an
> input while reading the channel, and stops it at a `Cancel` for that input or
> at a `Close`, and `Inbox::cancelled` says whether a `Cancel` for an input was
> read ahead.

> [spec:drt:req:pipeline.handle.wiring+1]
> `Pipe::create_stream` MUST wire the commands from the entry outward. In
> passes over `commands`, in order, it wires each command whose input is
> already wired, giving it a channel of its own that the command or entry it
> takes fills, until the command the output names is wired; the rest of that
> pass is not wired. Every channel MUST be made before any stage starts. A pass that wires nothing MUST fail the start with an
> error naming the commands left unwired (`Pipeline stuck: …`), as for an input
> that refers to an id the pipeline has no command for, or a cycle.

> [spec:drt:req:pipeline.multiple-inputs]
> `Bundle::create`, through `Pipe::create_stream`, MUST NOT panic on a pipeline
> with a command that has several inputs (`InputValue::Multiple`). Until the
> runtime can join several inputs, starting such a pipeline MUST fail with an
> error that names the command, so that every caller, a host of the C ABI
> among them, gets the error rather than a panic.

> [spec:drt:req:pipeline.output-entry+2]
> A pipeline whose `output` is its entry (`#/entry`) MUST give back each input
> it is forwarded that is of the type its entry takes, unchanged, as that
> input's one value. Starting it MUST NOT panic, though it starts no command
> and so no command's channel carries its output.

> [spec:drt:req:pipeline.handle.forward+2]
> `PipelineHandle::forward(input)` MUST give a stream of the values the output
> command gives for `input`, and for no other input, however many inputs
> overlap. An input that is not of the type the entry takes is not run: the
> stream yields an error naming both types and ends. Otherwise it takes the
> next input id, has the router give the input's events to the stream before
> it sends anything, so that no value of the input is missed, and sends the
> input's `Value` and then its `Finish` into the entry, waiting for room in
> each channel out of it. The stream yields each `Value`
> of its input, and ends at its input's `Finish` or `Cancel`, or at a `Close`;
> at its input's `Error` it yields the error and ends. If the input cannot be
> sent, the stream yields that error and ends; if the output closes first, it
> yields the error `the pipeline stopped` and ends.

> [spec:drt:req:pipeline.handle.routing]
> Each stream `forward` returns MUST receive only its own input's values,
> from a channel of its own that the handle fills as the last stage gives
> them. A stream that is not read MUST hold up no other input's stream.

> [spec:drt:req:pipeline.handle.drop-stream]
> Dropping a stream `forward` gave before it ends MUST cancel its input, by
> sending a `Cancel` for it into the entry, and MUST leave the other inputs and
> the pipeline running: the next input runs as if the dropped one had ended.

> [spec:drt:req:pipeline.handle.cancel]
> `PipelineHandle::cancel` MUST send a `Cancel` for every input whose stream
> has not ended. Each stage MUST then drop the work in flight for those inputs
> and their values still to come, and pass the `Cancel` on, so that their
> streams end. The pipeline MUST stay usable: an input forwarded after the
> cancel runs to its end.

> [spec:drt:req:pipeline.handle.latest]
> `PipelineHandle::forward_latest(input)` MUST run `input` as
> `PipelineHandle::forward` does, in place of every input given before it by
> either: it MUST cancel each whose stream has not ended, as
> `PipelineHandle::cancel` does, and one still waiting to go into the pipeline
> MUST never go in, its stream ending with no value. Of calls made at once,
> only the one given last runs to its end. An input that is not of the type
> the entry takes fails as `forward`'s does, and cancels nothing.

> [spec:drt:sem:pipeline.handle.failure]
> An input that fails fails alone. When a command's `forward` gives an error
> for an input, its stage sends an `Error` for that input and carries on with
> the next event; the stages after it pass the `Error` on; the input's stream
> yields the error and ends; and the inputs after it run as before.

> [spec:drt:req:pipeline.handle.in-flight+1]
> A handle MUST have at most `MAX_INPUTS_IN_FLIGHT` (16) inputs in flight. A
> `forward` beyond that MUST wait until the stream of one of them ends or is
> dropped, and waiting calls MUST go in in the order they called. Each channel
> between stages holds `CHANNEL_CAPACITY` (256) events, and a stage reads at
> most as many ahead of its work. The limit bounds what the streams hold that
> their callers have not read yet; the channels lose nothing, however many
> inputs are in flight and however many values a stage gives for one.

> [spec:drt:req:pipeline.handle.lossless]
> No event between two stages MAY be lost, however fast a stage gives
> values or however slowly the next one takes them. A stage that gives values
> faster than a stage it feeds takes them MUST wait for room, and that wait
> MUST reach back to `forward`, which waits too. No stage MAY stop because
> another fell behind.

> [spec:drt:sem:pipeline.handle.drop]
> Dropping a handle sends a `Close` into its entry and aborts the task of every
> stage. A stream of the handle that is still running then ends: quietly if the
> `Close` reaches it, or with the error `the pipeline stopped` if the stages are
> gone first.

## Configuration

> [spec:drt:req:pipeline.config]
> The configuration `Bundle::create` takes MUST be read as a JSON object whose
> keys are command ids: each stage MUST give its command's `forward` the value
> under the command's id, or `null` when there is none, for every input. Keys
> that name no command are ignored, `{}` configures no command, and a
> configuration that is not an object configures none, without an error.

> [spec:drt:req:pipeline.config.tap]
> `Bundle::create_with_tap(config, tap)` MUST start the pipeline as `create`
> does, giving each stage the tap with the command's id and its `Command`.
> Before a default stage sends each value a `forward` call gave, it MUST call
> the tap with the id, the command and the value's event; at `TapOutput::Stop`
> it MUST drop that value and the rest of that call's values, and the input's
> stream goes on to its end. Errors, `Finish` and `Cancel` are not tapped, and
> stages that override `forward_stream`, such as `debug::trickle`, do not call
> the tap.
