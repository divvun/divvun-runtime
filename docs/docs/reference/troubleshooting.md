+++
order 2
+++

# Troubleshooting

Common issues and solutions.

## Type Checking Issues

`divvun-runtime run` checks a `pipeline.ts` with Deno before it runs it, and
fails with `TypeScript type checking failed`, followed by what Deno said.
`--skip-check` runs it without checking.

### Module not found

**Error** (in an editor, or from `deno check`):
```
TS2307 [ERROR]: Cannot find module 'file:///path/to/pipeline/.divvun-rt/mod.ts'.
```

**Solution**: Generate the bindings in `.divvun-rt/` beside `pipeline.ts`:
```bash
divvun-runtime sync
```

`run` generates them itself before it checks, so this only shows up before
the first `sync` or `run`.

### Wrong command signature

**Error**:
```
TS2345 [ERROR]: Argument of type '{}' is not assignable to parameter of type 'TokenizeOptions'.
  Property 'model_path' is missing in type '{}' but required in type 'TokenizeOptions'.
```

**Solution**: Check command parameters in [Modules & Commands](../modules.md) or generated `.divvun-rt/` types.

## Runtime Issues

### File not found

**Error**, running a pipeline from its directory:
```
Error:   × No such file or directory (os error 2)
  help: at /path/to/pipeline/assets/tokeniser.pmhfst
```

**Error**, bundling it:
```
Error:   × Missing assets: ./assets/tokeniser.pmhfst. Please check the asset paths.
```

A `.drb` that lacks the file fails with `Path not found in archive. Path:
'tokeniser.pmhfst'`, and a bundle loaded from bytes in memory with `not found
in the bundle`.

**Solution**: An asset path names a file under `assets/`, relative to it.
Verify the file is there:
```bash
ls assets/tokeniser.pmhfst
```

### Asset path refused

**Error**:
```
Error:   × argument `model_path` cannot name `../tokeniser.pmhfst` (outside the
  │ bundle's assets)
  help: at pipeline.json:/commands/tok/args/model_path
```

An asset path can name nothing but a file among the bundle's assets, so the
pipeline fails to load, before any file is read, when a command's argument
gives a path that is:

| Path | Reason the error gives |
|---|---|
| absolute, such as `/usr/share/x.hfst` | `an absolute path, outside the bundle's assets` |
| on a Windows drive, such as `C:/x.hfst` | `a Windows drive, outside the bundle's assets` |
| in a home directory, such as `~/x.hfst` | `a home directory, outside the bundle's assets` |
| written with a backslash, such as `models\x.hfst` | `a backslash, which no asset path has` |
| climbing out of the assets with `..`, such as `../x.hfst` | `outside the bundle's assets` |

A path whose `..`s stay within the assets, such as `models/../x.hfst`, is
fine, and names `x.hfst`. A path a module reads at run time is refused the
same way, as ``cannot read asset `../x.hfst` (outside the bundle's assets)``,
and so is a grammar's `INCLUDE`, as ``cannot read included grammar
`../rules.cg3` (outside the bundle's assets)``.

**Solution**: Put the file in `assets/` and name it relative to `assets/`,
with `/` between directories. To use a file outside the assets while
developing, use a dev pipeline's `@` path (see [Pipelines](../pipelines.md));
any other pipeline fails one with `@ prefix paths are only allowed in dev
pipelines`.

### Asset link leads outside the assets

**Error**:
```
Error:   × cannot read asset `grammar.cg3` (`grammar.cg3` links to
  │ `/home/me/grammars/grammar.cg3`, outside the bundle's assets)
  help: at grammar.cg3
```

A pipeline run from its directory follows a symbolic link among its assets
only while the link's target is within the assets; a link that leads out of
them is refused before anything is read through it. The error names the
link, which may be a directory the path goes through.

**Solution**: Copy the file into `assets/`, or make the link point at a file
inside them.

### Bundle archive changed

**Error**:
```
Error:   × the bundle archive `/path/to/bundle.drb` changed while it was open
  help: at tokeniser.pmhfst
```

A program that has loaded a `.drb` keeps the file open, and before each read
of an asset checks that the file still has the length and modification time
it had when it was opened. Once something writes over the file in place,
such as `cp` copying another bundle onto it, every read fails, whether a new
pipeline loads its assets or a running step reads one. The error names the
asset being read.

**Solution**: Load the bundle again. To replace a bundle that a program has
loaded, remove the old file before writing the new one, as
`divvun-runtime bundle` does, or rename the new one over it: the program
goes on reading the archive it opened, and the next load reads the new one.

### EXTERNAL rule refused

**Error**:
```
Error:   × could not load CG-3 grammar grammar.cg3: EXTERNAL rule on line 3 of
  │ grammar.cg3 would run `/usr/bin/true`, and the grammar was not loaded with
  │ external programs allowed
  help: at pipeline.json:/commands/disambiguate/args/model_path
```

A grammar's `EXTERNAL` rule would run a program on the host, so a bundle's
grammar that has one, textual or compiled, does not load.

**Solution**: Remove the `EXTERNAL` rule, and do its work in a step of the
pipeline instead.

### Message not found

An error whose title and description are its id, such as `typo`, has no
message in any of the bundle's `errors-*.ftl` files. No warning is given.
The message is looked up in the requested locales, then in `en`, then in
the other locales in sorted order.

**Solution**: Add message to `errors-en.ftl`:
```fluent
typo = Spelling error
    .desc = The word {$1} is not in the dictionary.
```

### Wrong locale messages

Messages appear in wrong language.

**Solution**: Set the locales of the `divvun.suggest` step, here with the
id `suggest`, most preferred first:
```bash
divvun-runtime run -c 'suggest={"locales":["fo","en"]}' -p bundle.drb "text"
```

### Pipeline not found

**Error**:
```
Error:   × Pipeline 'spellOnly' not found
  help: at pipeline.json
```

**Solution**: List available pipelines:
```bash
divvun-runtime list bundle.drb
```

Use exact pipeline name:
```bash
divvun-runtime run -p bundle.drb --pipeline spell-only "text"
```

## Debug Logging

Enable detailed logging:

```bash
RUST_LOG=divvun_runtime=debug divvun-runtime run -p bundle.drb "input"
```

Module-specific logging:
```bash
export RUST_LOG=divvun_runtime::modules::cg3=trace
```

## Getting Help

If issues persist:

1. Check [Configuration Reference](./configuration.md)
2. Review [CLI Reference](../cli.md)
3. Search GitHub issues
4. File a bug report with:
   - Command used
   - Full error message
   - Platform (macOS/Linux)
   - Rust version (`rustc --version`)
