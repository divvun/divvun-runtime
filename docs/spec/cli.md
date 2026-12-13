# The command-line interface

`divvun-runtime`, the CLI in `cli/`: it writes and checks the TypeScript
pipelines are written in, bundles them, and runs pipelines and bundles.

## Commands

> [spec:drt:def:cli]
> `divvun-runtime` has the subcommands `init`, `bundle`, `sync`, `run`, `list`,
> `playground` (also `play`) and `test`, and a hidden `dump-ast`. `-V` prints
> the version line and exits without running a subcommand, and `-VV` adds the
> build's full version information. `--theme`, or `DRT_THEME`, picks the syntax
> highlighting theme, which is otherwise guessed from the terminal's background
> when standard error is a terminal. Logs go to standard error, at `info` unless
> `RUST_LOG` says otherwise, and are coloured only when standard error is a
> terminal.

> [spec:drt:req:cli.no-command]
> `divvun-runtime` given neither a subcommand nor `-V` MUST fail with
> `No command specified`.

> [spec:drt:def:cli.ast+1]
> The CLI reads a TypeScript pipeline's definition by running it under Deno,
> `deno run --allow-read` in the pipeline's directory, through a wrapper that
> imports the pipeline and the `.divvun-rt/mod.ts` beside it by file URL, so
> that both share one `_current`; it regenerates `.divvun-rt` first. A
> pipeline file that is a link is read from where the link points, and its
> `.divvun-rt` is written there, since its imports resolve there. For each
> exported function that has a name, the wrapper clears `_current`, calls the
> function with a new `StringEntry`, turns each recorded command's input into
> `Ref`s, and records the pipeline under the function's name in kebab case,
> less a `_dev` suffix, which marks it `dev`. The default pipeline is the
> default export's, or else the first; a module that exports no function fails.
> The definition is `{ version: 1, default, pipelines }`, each pipeline
> `{ entry, output, commands, dev }`.

## Running a pipeline

> [spec:drt:req:cli.run+3]
> `run` MUST load `--path`, by default the current directory, as an archive when
> it ends in `.drb`, and otherwise read the pipeline's definition as
> `cli.pipeline-json` says, regenerating `.divvun-rt` beside a TypeScript
> pipeline and running `deno check` on it unless `--skip-check`. `--pipeline`
> picks a pipeline other than the default.
> Given an input, it forwards it once, as a value of the type the pipeline's
> entry takes (`cli.run.entry-type`); given none, it starts the REPL
> (`cli.repl`).

> [spec:drt:req:cli.run.stdin]
> When standard input is not a terminal, `run` MUST read all of it as the
> input, in place of the positional input.

> [spec:drt:req:cli.run.print]
> A one-shot `run` MUST print each value the pipeline gives for its input,
> until the input ends or fails, highlighted only when standard output is a
> terminal or `FORCE_COLOR` is set, and ending each with a newline unless it
> ends in one already.

> [spec:drt:req:cli.pipeline-json+1]
> `run` and `list` MUST read a pipeline's definition from the pipeline's own
> directory. When the path names a `.ts` file, or a directory that holds
> `pipeline.ts`, or a file in one, they MUST build the definition from that
> TypeScript file in memory each time, as `dump-ast` gives it, and read the
> pipeline's assets from that file's directory, where it lies once any link
> to it is followed. When the directory holds only `pipeline.json`, as an
> unpacked bundle does, they MUST read that file as it is. They MUST NOT write
> `pipeline.json` anywhere.

> [spec:drt:req:cli.run.entry-type]
> `run` and the REPL MUST forward an input as a value of the type the
> pipeline's entry takes (`pipeline.entry-type`): for `string`, the input as
> text, which fails when it is not UTF-8; for `bytes`, the input's bytes as
> they are, those of standard input never decoded as text; and for `json`, the
> input parsed as JSON. An input that is not JSON, for an entry that takes
> JSON, MUST fail `run` with an error that says the input is not JSON, and the
> REPL MUST report that error and read the next line. The REPL's input is
> each line, without its line ending.

> [spec:drt:req:cli.run-errors]
> A `run` of one input whose pipeline fails MUST print the pipeline's error
> and exit with a non-zero status.

> [spec:drt:req:cli.run.config]
> Each `-c key=value` MUST set the configuration of the command whose id is
> `key` to `value` read as JSON, and `run` starts the pipeline with the object
> they make together, `{}` when there are none. An argument without `=`, or
> whose value is not JSON, is an error.

> [spec:drt:req:cli.run.break-after]
> `--break-after <step>` MUST name a command id of the loaded pipeline, or `run`
> fails, listing the ids the pipeline has, sorted. It starts the pipeline with a
> tap that keeps the first value `step` gives and stops the input there, runs
> the input through, and prints only that value, as it came; if `step` gave
> none, `run` fails.

> [spec:drt:req:cli.run.output-command]
> `--output-path` and `--command` MUST act in a one-shot `run` as they do in
> the REPL.

## The REPL

> [spec:drt:sem:cli.repl+2]
> `run` without an input starts the REPL. It prints
> `Divvun Runtime v<version> - type :help for commands`, starts the pipeline
> with the `-c` configuration and a tap, and reads lines at the prompt `>> `,
> keeping their history in `repl_history` in the user's data directory for
> `Divvun Runtime`, which it creates; the history is read when the REPL
> starts and written when it ends, at the end of its input, at an interrupt
> or at `:exit`. A line that starts with `:` is a REPL command, and any other
> is forwarded to the pipeline as a value of the type its entry takes
> (`cli.run.entry-type`). As each command gives a value, the
> tap prints `[<id>] <command>`, the command as `module::command(args)`, and
> then the value, highlighted as `run` highlights a result, and keeps both as
> part of the line's run. Each value the pipeline gives is printed after a
> blank line and `[result]`, as `run` prints it; an error the pipeline gives
> is logged, and the REPL reads the next line. With a theme, the REPL prints
> on the theme's background, and prints commands in the theme's colours.

> [spec:drt:req:cli.repl.output]
> With `--output-path`, the REPL MUST write each value the pipeline gives to
> that file, replacing what it held: a string or bytes as they are, JSON
> pretty-printed, and audio as a WAV file. With `--command` as well, it MUST
> then run `<command> <path>` through `sh -c`, or `pwsh -c` on Windows, and
> wait for it to end.

> [spec:drt:sem:cli.repl.commands+1]
> A REPL command is named by the first word of its line. `:help` lists the
> commands. `:exit` ends the REPL, as the end of its input does. `:list` prints
> each command of the pipeline, in the definition's order, as `<id>: <command>`.
> `:ast` prints the pipeline's definition, and `:config` the configuration as
> `:set` has left it, as JSON, highlighted. Any other name is reported as
> `Unknown command: <name>`, and the REPL reads the next line.

> [spec:drt:req:cli.repl.set]
> `:set <id> <value>` MUST set the configuration of the command whose id is
> `<id>`, which need not be a command of the pipeline, to the rest of the
> line, its words joined by single spaces, read as JSON, and MUST then start
> the pipeline afresh with the new configuration for the lines that follow.
> Without an id it MUST report `Missing id name`, and with a value that is
> not JSON `Failed to parse value`, changing nothing.

> [spec:drt:req:cli.repl.step]
> `:step` MUST turn stepping on when it is off, and off when it is on,
> reporting `Stepping enabled` or `Stepping disabled`. While stepping, after
> the tap prints each value of a command other than the breakpoint's
> (`cli.repl.breakpoint`), it MUST print
> `[<id>] <-> [Any to continue, Esc to stop]` and wait for a key, reading one
> byte of standard input in raw mode: Esc stops the input there, as
> `TapOutput::Stop` does, and any other key lets it go on.

> [spec:drt:req:cli.repl.breakpoint]
> `:breakpoint <id>` MUST set the REPL's one breakpoint at the command
> `<id>`, which MUST be a command of the pipeline: else it reports
> `Command '<id>' not found` and leaves the breakpoint as it was.
> `:breakpoint` alone and `:breakpoint clear` MUST clear it. When the command
> at the breakpoint gives a value, the tap MUST print the value and then
> `[<id>] <-> [Breakpoint hit]`, and stop the input there, as
> `TapOutput::Stop` does, whether or not stepping is on.

> [spec:drt:req:cli.repl.save]
> `:save [file]` MUST write the last run, that of the last line whose run the
> tap saw a value of, to `file`, by default `pipeline_debug.md` in the current
> directory, as Markdown: a `# Pipeline Debug Report` heading; under
> `## PipelineValue`, the line in a fenced block; and under
> `## Pipeline Execution`, for each value the tap kept, in order, a
> `<details>` element whose summary is `<code>[<id>]</code>` and the command
> in `<code>`, and whose body is the value in a fenced block, as `{:#}`
> formats it, bytes and audio summarised. ANSI colour codes MUST be left out
> of both. With no run yet, it MUST report `No pipeline run to export` and
> write nothing.

> [spec:drt:req:cli.repl.help]
> The REPL's `:help` MUST describe each command as it behaves: `:list`
> lists the pipeline's commands.

> [spec:drt:req:cli.repl.history-exit]
> `:exit` MUST save the REPL's history, as the end of input and an interrupt
> do.

## Highlighting

> [spec:drt:sem:cli.highlight]
> The CLI highlights text with the `syntax-highlight` crate, over syntect. A
> syntax named `cg3` is the crate's own VISL CG3 grammar, and any other name
> is one of syntect's default syntaxes, found by file extension and then by
> name, as `json` is; text whose syntax is not found is left as it is. The
> theme is the one of syntect's default themes named, else
> `base16-mocha.dark`; the CLI's guess from the terminal's background is
> `base16-mocha.dark` for a dark one and `base16-ocean.light` for a light
> one. For a terminal, each token gets its style as 24-bit ANSI colours and
> the text ends with a reset; given a background, each line has it to its
> end. In a CG-3 stream a line whose first character other than whitespace
> is `:`, text between cohorts, gets a green background of its own, in the
> terminal and in the HTML `highlight_to_html` makes for the playground,
> which escapes the text. `supports_color` holds never with `NO_COLOR` set;
> else always with `FORCE_COLOR` set; else when `COLORTERM` is `truecolor`
> or `24bit`, when `TERM` holds `color`, `256`, `xterm`, `screen`, `tmux` or
> `ansi`, or when `WT_SESSION` or `TERM_PROGRAM` is set. The shell
> highlights what it prints to standard output or standard error only when
> `supports_color` holds and the stream is a terminal, and prints the text
> as it is otherwise.

## Writing pipelines and bundles

> [spec:drt:req:cli.sync+1]
> `sync` MUST write the pipeline-authoring API to `<path>/.divvun-rt`, by
> default in the current directory, with `ts::generate`, which leaves what is
> already right there as it is, then fail unless `deno --version` runs. `init`
> runs `sync` and then writes an example `pipeline.ts` there, replacing any,
> that runs `example.reverse` and then `example.upper`. `run`, `bundle` and
> `list` write `.divvun-rt` beside the pipeline the same way before they
> type-check or read it. None of them deletes `.divvun-rt`.

> [spec:drt:req:cli.concurrent]
> Any number of `run`, `list`, `sync` and `dump-ast` processes MUST be able to
> use one pipeline at once, none waiting on another, and they MUST NOT write
> anything that a concurrent one can find missing or read half written.
> In particular none deletes `.divvun-rt` or writes `pipeline.json`, and each
> file `ts::generate` replaces appears whole, as `ts-api.generate` says.

> [spec:drt:req:cli.bundle+1]
> `bundle` MUST package the pipeline at `--pipeline-path`, by default
> `./pipeline.ts`, and the files under `--assets-path`, by default `./assets`,
> as `./bundle.drb`, replacing any there. It regenerates `.divvun-rt` and
> type-checks the pipeline unless `--skip-check`.

> [spec:drt:req:cli.bundle.dev]
> `bundle` MUST leave the dev pipelines out of the archive, with a note naming
> them, fail when none is left, and make the first pipeline left the default
> when the default was a dev one.

> [spec:drt:req:cli.bundle.missing-assets]
> `bundle` MUST fail, listing them, when files the pipelines name are missing
> from the assets directory.

> [spec:drt:req:cli.bundle.archive]
> The archive `bundle` writes MUST hold `pipeline.json` and every file under
> the assets directory at its path there, in path order, all stored
> uncompressed at 16-byte alignment so that they can be memory-mapped. A
> missing default assets directory adds no files, but a missing one that was
> named is an error.

> [spec:drt:req:cli.bundle.attributes]
> `bundle`'s `--type`, `--name`, `--vers` and `--locales` MUST set the archive
> attributes `drb.type`, `drb.name`, `drb.version` and `drb.locales`, the
> locales trimmed, with empty ones dropped, and joined with commas.

> [spec:drt:req:cli.bundle.missing-pipeline]
> `bundle` MUST report a missing pipeline file, by its path, before it
> generates or checks anything.

> [spec:drt:sem:cli.list+1]
> `list` shows a bundle's pipelines, marking the default one and the dev ones.
> For a `.drb` it also shows the archive's `drb.type`, `drb.name`,
> `drb.version` and `drb.locales`, and notes that an archive holds no dev
> pipelines. For a TypeScript pipeline it shows the pipelines of the
> definition `cli.pipeline-json` says it builds.

## Other programs

> [spec:drt:sem:cli.external+1]
> `test` runs the given `.ts` files and those under each given directory, or
> those under `tests/` when none is given, with
> `deno test --hide-stacktraces --parallel --allow-ffi --allow-env --no-check`,
> setting `LIB_PATH` to the CLI's own executable, whose C ABI the tests load. Arguments after `--`
> go to the tests; `test` fails when it finds no test file, and exits with
> Deno's status when Deno fails. `playground` opens a path, by default the
> current directory, in the playground found at `DRT_PLAYGROUND`, then on macOS
> at `/Applications/Divvun Runtime Playground.app`, then as
> `divvun-rt-playground` on the `PATH`, and fails when there is none or it
> fails.
