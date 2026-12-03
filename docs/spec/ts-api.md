# The pipeline-authoring API

The TypeScript that pipelines are written in: `src/ts.rs` generates it from
the modules and commands of the build, and `src/init.ts` is its core, which
every generated module file imports as `mod.ts`.

## Generating the API

> [spec:drt:def:ts-api+1]
> The pipeline-authoring API is a directory of TypeScript, `.divvun-rt/` beside
> a pipeline. It holds `mod.ts`, which is `src/init.ts` as the build includes
> it, less the lines that hold nothing but one of the runtime's own spec
> annotations, and one `<module>.ts` per module of the build, with the module's
> interfaces and a function per command. Each module file begins
> `import { Arg, Command, PipelineValue } from './mod.ts';`, and a pipeline
> imports `mod.ts` and each module it uses as a namespace of its own, such as
> `import * as hfst from "./.divvun-rt/hfst.ts"`. `MODULES` holds every command
> of the build, by its module's name and then its own.

> [spec:drt:req:ts-api.generate+1]
> `generate(dir)` MUST create `dir` and write `mod.ts` and every module's file
> into it, and fail with an I/O error when it cannot. It MUST NOT delete `dir`
> or any file it writes. A file whose content is already what it would write
> MUST be left untouched; any other MUST be written to a new file in `dir` and
> renamed over the old one, so that a reader finds each file whole, with its
> old content or its new. It MUST then remove every other file directly in
> `dir`, but not the new files a concurrent `generate` is still writing. Every
> name a module file imports from `./mod.ts` MUST be one that `init.ts`
> exports, or `deno check` fails on every synced pipeline.

> [spec:drt:def:ts-api.command-fn+2]
> Each command becomes an exported function of its name with two overloads,
> `(id: string, input: PipelineValue, …)` and `(input: PipelineValue, …)`, told
> apart by whether the first argument is a string. A command with arguments also
> takes `options: <Name>Options`, or `options?: <Name>Options` when every
> argument is optional, and leaving it out then is giving `{}`. `<Name>Options`
> is an exported interface named for the command with its first letter in upper
> case, with a property per argument, optional (`?`) when the argument is, and
> typed by the argument's type: `string` for a path or a string, `any` for
> JSON, `Uint8Array` for bytes, `number` for an int, `string[]` and
> `Uint8Array[]` for arrays, `Record<string, string>` for a map of paths or
> strings, `Record<string, Uint8Array>` for a map of bytes, a struct's own
> name, and `unknown` for `any`. The function returns
> `new Command({ id, module, command, input, returns, … })`, with the command's
> runtime return type, its `schema`, `config` and `kind` when it has them, and
> each argument as `new Arg("<runtime type>", options.<name>)`. Each struct a
> module declares becomes an exported interface of its fields.

> [spec:drt:req:ts-api.jsdoc]
> Doc comments MUST carry over from the Rust facet shapes. A command struct's
> doc comment MUST become the JSDoc of the command's function, a ` *` line per
> line, and the doc comment of the struct field an argument is read from MUST
> become the JSDoc of that argument's property, its lines trimmed and joined
> with spaces on one line. A module struct's doc comment, and its fields', become
> the JSDoc of its interface and of their properties. Nothing without a doc
> comment gets JSDoc.

> [spec:drt:req:ts-api.package+2]
> `generate_package(dir, version)` MUST write the API as a package that
> documentation tools can read: `mod.ts` and the module files, each as
> `generate` writes it; an `index.ts` with a module JSDoc that exports what
> `mod.ts` exports, `export * from "./mod.ts"`, and then, in the order of the
> modules' names, each module file as a namespace of the module's name, with a
> JSDoc of its own, `export * as <module> from "./<module>.ts"`, as a pipeline
> imports it; a `tsconfig.json`; and a private `package.json` named
> `@divvun/runtime-pipeline` at `version`. `index.ts` MUST NOT also `export *`
> a module file, because two modules export the same names (`divvun` and
> `spell` both have `suggest`).

> [spec:drt:req:ts-api.package.tsconfig]
> The package's `tsconfig.json` MUST check `index.ts` and what it imports
> strictly, with `noEmit`, `allowImportingTsExtensions`, target and lib ES2022
> and the DOM lib, and MUST be one that both `deno check`, run in the
> package's directory, and Fieldbook's TypeScript producer accept. Its `module`
> MUST be `ESNext`, with `moduleResolution` `bundler`: Deno reads a `module` it
> does not take, such as `ES2022`, as `NodeNext`, and then refuses `bundler`
> resolution.

## The core

> [spec:drt:def:ts-api.core+1]
> `mod.ts` exports what pipelines are built from. An `Entry` is a pipeline's
> input, `{ type: "entry", value_type }`, where the `ValueType` is `string`,
> `bytes` or `json`, and a `StringEntry` is an entry of `string`.
> An `InputSingle` is a `Command`, an `Entry` or a `Ref`, and a `PipelineValue`
> is one of them or an array of them. An `Arg` is a command's argument,
> `{ type, value }`, where `type` is the type the runtime reads the value as. A
> `Command` is one step of a pipeline,
> `{ type: "command", module, command, input, returns }`, with `config`, `args`
> and `kind` when it has them. `_current` is the registry of every command made
> while a pipeline function runs, by id, which the CLI clears before it calls
> the function and reads afterwards.

> [spec:drt:req:ts-api.core.registry]
> Making a `Command` MUST record it in `_current` under its `id`, or under a
> random hexadecimal id when it has none or an empty one. An id already
> recorded MUST be given the first free numeric suffix, `<id>_1`, `<id>_2` and
> so on, with a warning on standard error naming both ids. The command keeps
> `config`, `args` and `kind` only when they are given, and never keeps
> `schema`.

> [spec:drt:def:ts-api.core.ref]
> A `Ref` is a reference in a pipeline's JSON, `{ type: "ref", ref }`. Made from
> a `Command`, its `ref` is the id `_current` records the command under, and
> making one from a command `_current` does not hold throws. Made from a `Ref`,
> it is that ref's `ref`; made from an `Entry`, it is `#/entry`.

## More defects to fix

> [spec:drt:req:ts-api.command-fn.optional-options]
> A command function whose every option is optional MUST take its options
> argument optionally, so `cg3.sentences(input)` type-checks.

> [spec:drt:req:ts-api.generate.no-annotations]
> The `mod.ts` that `generate` writes MUST NOT carry the runtime's own spec
> annotations.
