# Bundles

This concern is loading a bundle, a `pipeline.json` and the assets its
pipelines name, from a `.drb` archive, an unpacked directory, or an archive's
bytes in memory, into a `Bundle` whose commands are initialized, and how those
commands read the bundle's assets.

## Bundles and where they lie

> [spec:drt:def:bundle]
> A bundle is a `pipeline.json` and the assets its pipelines name. It lies in
> one of three forms: a bundle archive, a `.drb` box archive holding
> `pipeline.json` and the assets at its root; an unpacked bundle, a directory
> holding `pipeline.json` and an `assets` subdirectory of the assets; or a
> bundle archive's bytes held in memory (`modules::MemoryBundle`). A `Bundle`
> (`bundle::Bundle`) is one pipeline of a bundle, loaded: its definition, each
> of its commands initialized, and the context those commands read the
> bundle's assets through.

> [spec:drt:def:bundle.context]
> A context (`modules::Context`) is a bundle as its commands see it: where the
> bundle lies (an archive file, a directory, or an archive in memory), whether
> the pipeline loaded from it is a development pipeline, and, for an unpacked
> bundle, the bundle's directory, which `@` paths are relative to. Every
> command of a `Bundle` is initialized with the same context.

## Loading

> [spec:drt:req:bundle.archive]
> `Bundle::from_bundle(path)` MUST open the bundle archive at `path` and load
> its default pipeline, and `Bundle::from_bundle_named(path, name)` MUST load
> its pipeline `name`, failing when it has none (`Pipeline 'name' not found`).
> A file that is not a box archive MUST fail with the archive's open error.
> Both need the `fs` feature.

> [spec:drt:req:bundle.archive.embedded]
> `Bundle::from_embedded_bundle(path, member, name)` MUST load the pipeline
> `name`, or else the default one, of the bundle archive that the box archive
> at `path` holds as its file `member`, such as a `.drb` in a package's box.
> The bundle archive and its members MUST be read in place, through one memory
> map of the file at `path`: nothing is extracted, and no asset is copied that
> would not be from a bundle archive of its own. The embedded archive ends
> where its member's data ends, so its index MUST be read from those bytes
> alone, whatever the outer archive holds after them. `member` is read
> lexically, as an asset path is. Loading MUST fail, with an error located at
> `member`, when the outer archive has no file there, when that file is stored
> compressed, and when it is not a box archive. What `bundle.archive.held` and
> `bundle.archive.changed` say of a bundle archive file holds of the file at
> `path`. It needs the `fs` feature.

> [spec:drt:req:bundle.archive.held]
> A context over a bundle archive file MUST hold the archive open for as long
> as it lives, and read the archive's index and every member through that one
> handle: by `load_file`, `load_file_optional`, `memory_map_file` and
> `load_files_glob`, by the models a command loads, and by the `INCLUDE`s of a
> grammar. An archive written to another path and renamed or moved over the
> archive's path while a context has it open leaves that context reading the
> archive it opened, and `file_identity` gives its members the identity of that
> archive (`bundle.assets.identity`).

> [spec:drt:req:bundle.archive.changed]
> Each read of an open bundle archive (`bundle.archive.held`), and
> `file_identity`, MUST first check that the archive's length and
> modification time are still those it had when it was opened. When either
> differs, as when the archive is rewritten in place, it MUST fail with an
> error saying that the bundle archive, which it names, changed while it was
> open, as the error of the asset it was reading, and read nothing through the
> index it opened with.

> [spec:drt:req:bundle.directory]
> `Bundle::from_path(path)` MUST load the default pipeline of an unpacked
> bundle, and `Bundle::from_path_named(path, name)` its pipeline `name`. When
> `path` is a directory it is the bundle's directory; otherwise the bundle's
> directory is the one `path` is in, so the path of the bundle's
> `pipeline.json` or `pipeline.ts` works as well. That directory MUST be the
> base of the pipeline's `@` paths. Both need the `fs` feature.

> [spec:drt:req:bundle.definition]
> `Bundle::from_definition(definition, path, name)` MUST load the pipeline
> `name`, or else the default one, of `definition`, a bundle's definition
> already parsed, as `bundle.load` says, and MUST NOT read any `pipeline.json`.
> The bundle's directory is the one `path` gives, as for `Bundle::from_path`:
> its `assets` subdirectory holds the assets, and it is the base of the
> pipeline's `@` paths. It needs the `fs` feature.

> [spec:drt:req:bundle.memory]
> `Bundle::from_bytes(bytes)` MUST load the default pipeline of the bundle
> archive `bytes`, held in memory, and `Bundle::from_bytes_named(bytes, name)`
> its pipeline `name`; `Bundle::from_memory(archive, name)` MUST do the same
> for an archive already opened as a `MemoryBundle`, and the pipelines loaded
> from one `MemoryBundle` share the models they have in common. These MUST
> work without the `fs` feature, as on `wasm32-unknown-unknown`.
> `MemoryBundle::new` MUST fail on bytes that are not a box archive. The
> archive's members are read in place, so a member stored compressed fails only
> when it is read.

> [spec:drt:req:bundle.load+1]
> Loading a pipeline MUST read and parse the bundle's `pipeline.json`, failing
> with an error located at it when it is missing or malformed, unless it is
> given the bundle's definition already parsed (`bundle.definition`); take
> the named pipeline, or else the default one, failing when there is none
> (`Pipeline 'name' not found`, `No default pipeline found`); give each
> command that has no `kind` the kind its command registered; mark the context
> as a development one when the pipeline is one; and initialize every command,
> in the order of `commands`, loading its models. A command whose module or
> command this build does not have MUST fail the load (`Module m not found`,
> `Module m, command c not found`), and so MUST a command that fails to
> initialize, with its error located at `/commands/<id>`.

> [spec:drt:req:bundle.metadata]
> `Bundle::metadata_from_bundle(path)`, `metadata_from_path(path)`,
> `metadata_from_bytes(bytes)` and `metadata_from_memory(archive)` MUST give
> the bundle's parsed `pipeline.json` without initializing any command, so
> that no model is loaded. `metadata_from_path` takes a directory, or a file in
> it, as `from_path` does. The first two need the `fs` feature.

> [spec:drt:req:bundle.pipelines]
> A `Bundle` MUST give the name of every pipeline of its bundle, the loaded one
> among them, from `list_pipelines`, in the order of `pipeline.json`; every
> pipeline from `bundle`; and the loaded pipeline's definition, its kinds
> filled in, from `definition`. `Bundle::command::<T>(Some(id))` MUST give the
> initialized command with that id when it is a `T`, and
> `Bundle::command::<T>(None)` the first command that is a `T` in the order of
> `commands`, each with its id.

> [spec:drt:req:bundle.path-errors+1]
> A path that cannot name a bundle, or a member of one, MUST make loading fail
> with an error, never panic: an empty path given to `Bundle::from_path` or
> `Bundle::metadata_from_path`, and a `.drb` whose `pipeline.json` or asset
> path names a directory where a file is expected.

## Assets

> [spec:drt:def:bundle.assets+1]
> An asset path is how a command names a file of its bundle: a path relative to
> the bundle's assets, which are the root of a bundle archive, in a file or in
> memory, and the `assets` directory of an unpacked bundle. It is read
> lexically, its components being what `/` separates: empty ones and `.` are
> dropped, and each `..` takes away the component before it. An asset path
> can name nothing outside the assets (`bundle.assets.confined`). A path that
> starts with `@` is a development path, relative to the bundle's directory
> instead, and joined to it as written.

> [spec:drt:req:bundle.assets.confined+1]
> An asset path MUST name nothing but one of the bundle's assets, alike in a
> directory, an archive file and memory, and in a directory whatever links it
> leads through (`bundle.assets.links`). One that is absolute, starts with a
> Windows drive (`C:`) or `~`, holds a backslash, or has a `..` that climbs out
> of the assets MUST be refused before anything is read: by every `Context`
> method that takes a path (`load_file`, `load_file_optional`,
> `memory_map_file`, `file_identity`, the models a command loads, and
> `load_files_glob`, for a pattern that is not an `@` one), with an error
> naming the path as its file. A command's argument of a type that holds paths
> (`path`, `[path]`, `{path}`) that gives such a path, or an `@` path in a
> pipeline that is not a development one, MUST fail loading the pipeline
> before the command is initialized, with an error naming the argument and the
> path, located at the argument (`/commands/<id>/args/<name>`, and the index or
> key within it) in `pipeline.json`. A path whose `..`s stay within the assets,
> such as `a/../b.hfst`, names the asset it reads as, here `b.hfst`.

> [spec:drt:req:bundle.assets.links]
> In a bundle's directory, an asset path that leads through a link to anything
> outside the real path of the `assets` directory MUST be refused before
> anything is read through it: by every `Context` method that takes a path
> (`load_file`, `load_file_optional`, `memory_map_file`, `file_identity` and
> the models a command loads), by the `INCLUDE`s of a grammar, and by
> `load_files_glob`, for a match and for a directory its walk would enter.
> The error MUST name the asset path as its file, and say which link, by its
> asset path, leads where. A link whose real path stays within the assets is
> followed, and an `@` path in a development pipeline is not confined.

> [spec:drt:req:bundle.assets.dev-paths]
> A context MUST resolve an `@` path only for a development pipeline, as the
> path after the `@` relative to the bundle's directory, and MUST fail any
> other pipeline's `@` path (`@ prefix paths are only allowed in dev
> pipelines`). A development pipeline loaded from an archive has no bundle
> directory, so its `@` paths fail as well.

> [spec:drt:req:bundle.assets.read]
> `Context::load_file(path)` MUST give the whole of the asset at `path`, and
> fail when there is none. `Context::load_file_optional(path)` MUST give `None`
> instead when there is none, and fail only when the asset cannot be read.
> `Context::memory_map_file(path)` MUST give the asset's bytes without copying
> them: a memory map of a file or of an archive member, or a window onto an
> archive in memory. An asset missing from an archive in memory fails with
> `not found in the bundle`. A path that is not valid UTF-8 fails with
> `Invalid path`, and an `@` path with no bundle directory to resolve it
> against (`bundle.assets.dev-paths`) with `base_path not set for dev
> context`, neither naming a file; every other failure names the file, as its
> error's file.

> [spec:drt:req:bundle.assets.glob+3]
> `Context::load_files_glob(pattern)` MUST give every asset whose path matches
> `pattern`, each with its asset path, sorted by path. `pattern` is a glob of
> the components `/` separates, empty ones and `.` left out: in a component,
> `*` matches any run of characters and `?` any one, a component that is `**`
> matches any number of components, none among them, and everything else
> matches itself. A pattern that starts with `@` matches, in the same way, the
> files that `@` paths name, and gives each as an `@` path; it fails where an
> `@` path does (`bundle.assets.dev-paths`). In a bundle's directory, links
> are followed as far as they stay within the assets (`bundle.assets.links`),
> and a file is matched under each path that reaches it
> (`bundle.assets.glob.links`).

> [spec:drt:req:bundle.assets.glob.links]
> In a bundle's directory, and for `@` paths, `Context::load_files_glob` MUST
> give a file that more than one path reaches, through links to directories,
> under each of those paths that matches, so that the same files give the same
> matches on every run, whatever order the file system lists a directory in.
> A walk MUST NOT enter a directory it is already within, by whichever path it
> came there, so a walk round a loop of links ends.

> [spec:drt:req:bundle.assets.glob-uniform]
> Matching a glob against a bundle's assets MUST accept the same patterns,
> and give each match as the same path relative to the assets, whether the
> bundle is an archive on disk, an archive in memory or a directory, and a dev
> pipeline's `@` paths MUST take the same patterns.

> [spec:drt:sem:bundle.assets.identity+2]
> Each asset has a process-wide identity, `Context::file_identity`, that the
> asset caches of the modules key loaded models by: `mem:<n>:<path>` for an
> archive in memory, where `n` tells `MemoryBundle`s apart;
> `box:<archive path>:<length>:<mtime>:<path>` for an archive file, with the
> archive's length and modification time;
> `box:<outer path>:<length>:<mtime>:<member>:<path>` for an archive embedded
> in another at `member`, with the outer file's; and
> `fs:<path>:<length>:<mtime>` for a file on the host. So two contexts over one bundle share a model, and
> an edited model file reads as a different file
> (`bundle.assets.identity.rebuilt`).

> [spec:drt:req:bundle.assets.identity.rebuilt]
> An archive file rebuilt at the same path, with a different length or
> modification time, MUST give each of its members an identity other than the
> old archive's, so that a context that opens it reads its models and grammars
> anew, in the same process, while those loaded from the old archive stay with
> the commands that hold them.
