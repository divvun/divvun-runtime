+++
order 5
+++

# CLI Reference

All `divvun-runtime` commands.

## init

Initialize a new pipeline project.

```bash
divvun-runtime init [path]
```

Creates `pipeline.ts` and generates type definitions in `.divvun-rt/`.

## sync

Generate TypeScript type definitions.

```bash
divvun-runtime sync [path]
```

Writes them to `.divvun-rt/` in `path`, by default the current directory, then
checks that Deno runs. A file there is replaced whole, and only when its
content has changed, and `.divvun-rt/` is never deleted, so `sync` can run
while `run`, `list` or another `sync` uses the pipeline. `run`, `list` and
`bundle` write the `.divvun-rt/` beside a TypeScript pipeline the same way.

Run after changing Cargo features or updating Divvun Runtime.

## bundle

Create a `.drb` bundle for distribution.

```bash
divvun-runtime bundle [OPTIONS]
```

**Options**:
- `-a, --assets-path <PATH>` - Assets directory (default: `./assets`)
- `-p, --pipeline-path <PATH>` - Pipeline file (default: `./pipeline.ts`)
- `--skip-check` - Skip TypeScript type checking
- `--type <TYPE>` - Bundle type metadata (e.g. `grammar`, `spellcheck`, `tts`)
- `--name <NAME>` - Bundle name metadata
- `--vers <VERSION>` - Bundle version metadata
- `--locales <TAGS>` - BCP-47 tags the bundle serves, comma-separated (e.g.
  `se-NO,se-SE`), recorded as `drb.locales`

Writes `bundle.drb` in the current directory. Dev pipelines (functions ending
in `_dev`) are left out. A pipeline file that does not exist fails `bundle`,
naming its path, before anything is generated or checked.

## run

Execute a pipeline.

```bash
divvun-runtime run [OPTIONS] [input]
```

**Path**: `-p, --path <PATH>` takes a `.drb` bundle, a `.ts` pipeline file, a
directory containing `pipeline.ts`, or an unpacked bundle, a directory with
`pipeline.json` and no `pipeline.ts`. It defaults to the current directory.
A TypeScript pipeline's definition is built afresh each time, in memory: `run`
writes no `pipeline.json`, and any number of `run`, `list` and `sync` commands
may use one pipeline at once. An unpacked bundle's `pipeline.json` is read as
it is.

**Input**: the input to process. With no input, `run` starts an interactive
REPL. When stdin is not a terminal, `run` reads all of stdin as its input
instead, and the `input` argument is ignored. The input is passed as the type
the pipeline's entry takes: as text for a `string` entry, as every TypeScript
pipeline's is, failing when it is not UTF-8; as the bytes given for `bytes`;
and parsed as JSON for `json`, failing when it is not JSON. If the pipeline
fails on the input, `run` prints the error and exits with a non-zero status.
The REPL passes each line the same way; it reports a line it cannot pass, or
a pipeline error, and reads the next line.

**Options**:
- `-p, --path <PATH>` - Bundle, pipeline file, or directory to run
- `-P, --pipeline <NAME>` - Select a specific named pipeline
- `-c, --config <KEY=VALUE>` - Runtime configuration
- `-o, --output-path <PATH>` - Write each value `run` prints (with
  `--break-after`, the step's value) to the file, replacing what it held: text
  and bytes as they are, JSON pretty-printed, audio as WAV. The REPL does the
  same with each result.
- `-C, --command <CMD>` - With `--output-path`, run `<CMD> <PATH>` through
  `sh -c` (`pwsh -c` on Windows) after each write, and wait for it to end
- `-b, --break-after <STEP>` - Run up to the named step, print its raw output,
  and stop. A step is named by the id passed as a command's first argument;
  an unknown name lists the available steps.
- `--skip-check` - Skip type checking

**Examples**:
```bash
# Run pipeline.ts in the current directory
divvun-runtime run "text"

# Run a TypeScript pipeline
divvun-runtime run -p ./pipeline.ts "text"

# Run specific pipeline
divvun-runtime run -p ./pipeline.ts --pipeline spell-only "text"

# Run from bundle
divvun-runtime run -p bundle.drb "text"

# Read input from stdin
echo "text" | divvun-runtime run -p bundle.drb

# Inspect an intermediate step
divvun-runtime run -p bundle.drb --break-after <step> "text"

# With configuration
divvun-runtime run -p bundle.drb -c 'suggest={"locales":["fo"]}' "text"

# Save output
divvun-runtime run -p bundle.drb -o output.wav "text"
```

## list

List pipelines in a bundle or project.

```bash
divvun-runtime list [path]
```

Shows all available pipelines and marks default and dev pipelines. `path` is a
`.drb` bundle, a `.ts` pipeline file, or a directory holding `pipeline.ts` or
`pipeline.json`, by default the current directory. A TypeScript pipeline's
definition is built in memory, as `run` builds it, and no `pipeline.json` is
written.

**Example**:
```bash
divvun-runtime list bundle.drb
```

Output:
```
Bundle bundle.drb
Pipelines 2 available

• grammar-checker (default)
• spell-only
```

## playground

Open a bundle or pipeline in the graphical playground (alias `play`).

```bash
divvun-runtime playground [path]
```

Looks for the playground app in `$DRT_PLAYGROUND`, then
`/Applications/Divvun Runtime Playground.app` on macOS, then
`divvun-rt-playground` on `PATH`.

## test

Run TypeScript test files with Deno.

```bash
divvun-runtime test [files...] [-- script args]
```

With no files, runs the `.ts` files in `tests/`.

## Global options

- `-V, --version` - Show the version, build date and git revision. `-VV` adds
  the enabled features, dependencies and toolchain.
- `--theme <THEME>` - Syntax highlighting theme (also `$DRT_THEME`)

## Configuration Syntax

Runtime configuration passed with `-c` flag:

**String**:
```bash
-c 'cmd-id="value"'
```

**JSON object**:
```bash
-c 'cmd-id={"key":"value","num":42}'
```

**Array**:
```bash
-c 'cmd-id=["val1","val2"]'
```

**Multiple configs**:
```bash
-c 'cmd1="val1"' -c 'cmd2={"key":"val2"}'
```

Common configurations:
```bash
# Locale selection
-c 'suggest={"locales":["fo","en"]}'

# Ignore error types
-c 'suggest={"ignore":["typo"]}'

# UTF-16 encoding
-c 'suggest={"encoding":"utf-16"}'

# TTS speaker override
-c 'tts-cmd={"speaker":1}'
```
