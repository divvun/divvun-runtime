# Modules and commands

The modules a build of the runtime has, the commands each one registers,
what a command declares about its input, output, arguments and
configuration, and the errors commands fail with.

## Modules

> [spec:drt:def:module]
> A *module* is a named group of commands, such as `hfst` or `cg3`: the
> `module` a pipeline's command gives. `get_modules` lists the modules of a
> build, sorted by name, each with its commands in no particular order. It
> gathers them on its first call from every command `#[rt_command]`
> registered in the build, grouping the commands by the module they name, so
> a module is in a build exactly when one of its commands is, and the list
> does not change after that first call.

> [spec:drt:req:module.features+1]
> A module's commands MUST be compiled into a build only when the build has
> the module's feature: `cg3` with `mod-cg3`; `hfst` with `mod-hfst`;
> `divvun` with `mod-divvun`, which brings `mod-cg3` and `mod-hfst`;
> `speech` with `mod-speech`, which brings `mod-hfst`, `mod-cg3` and `fs`;
> `ssml` with `mod-ssml`; `jq` with `mod-jq`; and `runtime` with `fs`.
> `all-mods` turns on all six `mod-*` features. `ffi` brings `fs`, and no
> `mod-*` feature: the shared library `crates/divvun-runtime-ffi` builds
> takes `mod-divvun` itself, in every build of it, and the CLI takes it with
> its own `ffi`. `debug`, `example` and
> `spell` have no feature and are in every build. A pipeline with a command whose module, or whose command in
> that module, is not in the build fails to load, naming what it could not
> find.

## Commands

> [spec:drt:def:module.command+1]
> A *command* is one kind of pipeline step, named by its module and its own
> name, such as `hfst` and `tokenize`. Its `CommandDef` records: its `name`
> and `module`; `args`, the arguments a pipeline definition gives it; `init`,
> which builds it; `returns`, the type of value it gives; `kind`, the
> format of its output for tools that show it, such as `cg3` for a CG-3
> stream, `audio` or `suggest`, which loading a pipeline copies onto each
> command whose definition gives none; `schema`, the name of the
> `#[rt_struct]` type its JSON output has; `config`, the name of the
> `#[rt_struct]` type of the configuration it reads; and `shape` and
> `config_shape`, the `facet` shapes of the command's type and of its
> configuration's type, whose doc comments document them in the TypeScript
> API and the playground.

> [spec:drt:req:module.register+2]
> A command MUST be registered by putting `#[rt_command(...)]` on an
> inherent `impl` block of its type, in this crate: the attribute keeps the
> block, adds a static `CommandDef` for the type, and submits it to the
> `inventory` that `get_modules` reads. The attribute's items are
> `key = value`, separated by commas. `module`, `name`, `output`, `kind`,
> `schema` and `config` take a string literal, and `args` a bracketed list
> of `name = "Type"`, or `name? = "Type"` for an optional argument.
> `module`, `name` and `output` MUST be given. A missing one, an unknown
> key, or an `output` type other than `String`, `Bytes`, `Json`, `Path`,
> `Int`, `ArrayString`, `ArrayBytes`, `MapPath`, `MapString`, `MapBytes` and
> `Any` MUST fail the build with a compile error. The type MUST
> implement `facet::Facet` and have an `async fn new(Arc<Context>,
> HashMap<String, ast::Arg>)` giving
> `Result<Arc<dyn CommandRunner + Send + Sync>, Error>`, which becomes the
> command's `init`; a `config` type MUST implement `facet::Facet` too.

> [spec:drt:def:module.arg+3]
> An *argument* of a command is declared by an `Arg`: its `name`, its type
> `ty`, and whether it is `optional`, a pipeline being free to leave it out.
> In `#[rt_command]` an argument's type is `Bool` or one of the eleven names
> `output` takes, read as the `Ty` of that name, or any other name, read as
> `Ty::Struct` of it, which names an `#[rt_struct]` type. A pipeline's
> definition gives each argument under its name as
> `{ "type": <tag>, "value": <value> }`, the tag being the type's tag. The
> runtime does not check what a pipeline gives against the declared
> arguments: each command's `init` reads the arguments it uses by name, and
> the declarations are what the TypeScript API and the playground are made
> from.

## Types

> [spec:drt:def:module.ty+3]
> A `Ty` is the type of a command's output or of one of its arguments:
> `Path`, the path of an asset of the bundle, given as a string; `String`,
> text; `Json`, a JSON value; `Bytes`, raw bytes; `Int`, a whole number;
> `Bool`, true or false, which only an argument may be; `ArrayString` and
> `ArrayBytes`, lists of strings and of byte strings; `MapPath`, `MapString`
> and `MapBytes`, maps from strings to asset paths, strings and byte
> strings; `Struct(name)`, the `#[rt_struct]` type `name`; and `Any`, a value
> of any of these types, known only when the pipeline runs, such as what
> another bundle's pipeline gives. Each type has a name, its *tag*, which
> `as_dr_type` gives: `path`, `string`, `json`, `bytes`, `int`, `bool`,
> `[string]`, `[bytes]`, `{path}`, `{string}` and `{bytes}`, a struct's own
> name, and `any`.

> [spec:drt:def:module.struct]
> `#[rt_struct(module = "m")]` on a struct with named fields derives
> `facet::Facet` for it and registers a `StructDef`, which `get_structs`
> lists and from which the TypeScript API declares an interface: its
> `name`, the type's own; the `module` whose TypeScript file declares it;
> its `fields`; and its `facet` shape. Each field has its name, its
> TypeScript type, and whether it is optional, which it is when its type is
> an `Option<T>`, the TypeScript type then being `T`'s, or when the field
> has a `#[serde(...)]` attribute of its own that mentions `default`.
> TypeScript types follow the Rust ones: `String`, `&str` and `str` are
> `string`; `f32`, `f64`, `i32`, `i64`, `u32`, `u64`, `usize` and `isize`
> are `number`; `bool` is `boolean`; `Vec<T>` is `T[]`; `HashMap<K, V>` is
> `Record<K, V>`; and any other type keeps its Rust name, as another
> interface. A struct with unnamed fields, or an attribute without
> `module`, fails the build.

> [spec:drt:def:module.struct.shared]
> A struct that commands of several modules take names each of them,
> `#[rt_struct(module = "m", module = "n")]`, and registers a `StructDef`
> for each, alike but for its `module`, so that every one of those modules'
> TypeScript files declares the interface. One for a module the build does
> not have declares nothing.

## Building and running a command

> [spec:drt:req:module.init]
> A command's `init` MUST build it from the bundle's `Context` and the
> arguments its pipeline definition gives it, keyed by name, giving the
> built command or an error. Loading a pipeline runs it once for each
> command of the pipeline, and every handle started from the pipeline
> shares what it built. A command MUST read each argument it uses from that
> map, its value as the type it declared, and MUST fail when an argument it
> cannot do without is missing or is not of that type, with an error
> located at `pipeline.json` and `/args/<name>`. It MAY ignore arguments it
> does not use, and MAY give an argument it can do without a default.

> [spec:drt:sem:module.forward]
> A built command is a `CommandRunner`. Its `forward` runs it on one value
> and gives the values it makes of it, in order: one for most commands, and
> none or several for some, such as `cg3.sentences`. `forward` is also given
> the command's configuration: its entry, under the command's id, in the
> JSON object the pipeline handle was created with, or `null` when there is
> none; the `config` of the `CommandDef` names the type a command expects
> there. A value of a variant the command does not take fails, as
> `try_into_string` and its siblings fail, with nothing converted, and an
> error from `forward` fails that one input. The default `forward` gives its
> input back unchanged, and `name` gives the command's name as
> `module::command`, for logs. A command that gives its values over time
> replaces the default `forward_stream`, which runs `forward` as a pipeline
> stage, as `debug.trickle` does.

## Errors

> [spec:drt:def:module.error]
> A command's `Error` is a message, of its own (`Error::msg`) or another
> error's (`Error::wrap`, shared so that the error can be cloned), and an
> `ErrorLocation`: the `file` of the bundle the error lies in, such as
> `pipeline.json` or an asset's path, and a JSON `path` within it, such as
> `/commands/tok/args/model_path`, either of which may be empty. `at_file`,
> `at_path` and `at` set them. The error's text is its message alone; the
> location is its `miette` help, `at <file>` when only the file is known and
> `at <file>:<path>` when the path is too, and an error with neither has no
> help.

> [spec:drt:req:module.error.location+1]
> An error building a command MUST be located at the command's entry in the
> pipeline's definition, unless it lies in another file, such as one of the
> command's assets: loading a pipeline passes each error `init` gives
> through `in_command` with the command's id, which sets the file to
> `pipeline.json` when it has none and, for an error at `pipeline.json`, puts
> `/commands/<id>` in front of the path. An error at another file it leaves
> as it is. A command MUST locate an error about one of its arguments at
> `pipeline.json` and `/args/<name>`, so that it reads
> `pipeline.json:/commands/<id>/args/<name>`.

> [spec:drt:req:module.error.asset-location]
> An error about one of a command's assets MUST name one place: the asset
> file, or `pipeline.json` at the command's JSON path. It MUST NOT name the
> asset file with a JSON path, which belongs to `pipeline.json`.

## Workers

> [spec:drt:def:module.worker+1]
> A *worker* (`util::worker::Worker`) is a handler a command keeps on a
> thread of its own, for what is not `Send` or cannot be entered twice at
> once, such as a tokenizer's run state or a grammar's applicator.
> `Worker::spawn(name, init)` starts the thread, named `name`, and runs
> `init` on it to make the handler, so that the handler may hold what cannot
> cross threads and keeps it from one request to the next; it fails when the
> thread cannot start. `call(req)` hands the handler `req` and waits for its
> answer. The thread ends once the worker is dropped. `hfst.tokenize`,
> `cg3.vislcg3` and `cg3.mwesplit` each keep one.

> [spec:drt:req:module.worker.reply]
> A worker's answer to a request MUST reach only the caller that made it,
> however many callers share the worker: each request carries a reply
> channel of its own. When a caller stops waiting before its answer comes,
> as when its future is dropped, the answer MUST be thrown away, never given
> to a later caller.

> [spec:drt:req:module.worker.abandoned]
> A worker MUST NOT start on a request whose caller has stopped waiting: it
> throws the request away and takes the next. `Worker::spawn_watching` starts
> a worker whose handler takes, beside each request, a function that says
> whether its caller still waits, so that it can stop when it does not. A
> caller whose handler runs in place waits for as long as it runs.

> [spec:drt:req:module.worker.serial]
> A worker MUST give its handler one request at a time, never two at once.
> With a thread of its own, it takes the next request only once it has
> answered the one before, holding at most one more in waiting, and a caller
> that cannot hand its request over yet waits without blocking its thread.

> [spec:drt:req:module.worker.in-place]
> Where no thread can start, in a wasm build without shared memory, a worker
> MUST run its handler in place, on the thread of whoever calls it: `spawn`
> runs `init` on the calling thread before it returns, and `call` runs the
> handler behind a lock, so that it still takes one request at a time. The
> handler, and so what it holds, MUST then be `Send`.

> [spec:drt:req:module.worker.gone]
> A worker MUST fail a `call` it can no longer answer with `WorkerGone`,
> "worker thread is no longer running", rather than leave the caller
> waiting or panic it. Where a panic unwinds, a handler that panicked MUST
> fail every later request so, and, on a thread of its own, the request it
> panicked on too; run in place, that panic unwinds through the caller whose
> request it was.

> [spec:drt:req:module.blocking-errors]
> A command whose blocking work panics, or cannot be started, MUST fail the
> input it was working on with an error, and its stage MUST keep running for
> the next input.

## Asset caches

> [spec:drt:def:module.asset-cache]
> An *asset cache* (`util::asset_cache::AssetCache`) is a process-wide map
> from a key made of asset identities (`bundle.assets.identity`) to what was
> loaded from those assets, through which the commands built over the same
> files, in every pipeline handle, share one load. There is one for
> `hfst.tokenize`'s tokenizers; one for the lookup transducers of
> `divvun.blanktag`, `divvun.suggest` and the `speech` commands; one for
> `cg3.vislcg3`'s grammars; and one for `divvun.cgspell`'s spellers, keyed by
> both of a speller's models. `cache_get_or_load(cache, key, load)` gives
> what is cached under `key`, running `load` when nothing is.
> `cache_peek(cache, key)` gives it only when it is cached, never loading and
> never waiting for a load in flight, so that a caller can skip what it
> would do only to load, such as memory mapping the file.

> [spec:drt:req:module.asset-cache.weak]
> An asset cache MUST hold what it caches weakly: a loaded model stays
> cached exactly as long as something outside the cache holds it, and a
> lookup after the last holder dropped it loads it afresh. A key whose model
> is gone, and that no caller is loading, MUST be dropped from the map at the
> next `cache_get_or_load` of any key, so that the map does not keep every
> file ever loaded.

> [spec:drt:req:module.asset-cache.single-flight]
> Callers that ask an asset cache for one key at once MUST share one load:
> the first runs `load` under the key's own lock, and the others wait for it
> and take what it loaded, rather than each loading a copy of their own.
> Waiting on one key MUST NOT hold up a load of another. The wait blocks the
> thread, so callers run it where the load itself could run, off the
> pipeline's async threads or in a constructor already loading in place.

> [spec:drt:req:module.asset-cache.retry]
> A load that fails, or panics, MUST leave nothing cached under its key:
> the failure goes to the caller that ran it, and the next caller for the
> key, one that was waiting among them, runs its own `load` rather than
> taking the failure.
