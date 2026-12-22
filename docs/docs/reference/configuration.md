+++
order 1
+++

# Configuration Reference

Runtime configuration options for commands and modules.

## Command Configuration

Commands accept configuration objects in TypeScript:

```typescript
let x = command(input, {
    required_param: "value",
    optional_config: {
        option1: true,
        option2: 42
    }
});
```

## Runtime Configuration

Override configuration when running bundles:

```bash
divvun-runtime run -c 'cmd-id={config}' -p bundle.drb "input"
```

### Syntax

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

## Common Configurations

These examples give each command the id before the `=`, as in
`divvun.suggest("suggest", input, { ... })`: the key must be the id the
pipeline gives the command.

### suggest Module

**Locale selection**:
```bash
-c 'suggest={"locales":["fo","en"]}'
```

**Ignore error types**:
```bash
-c 'suggest={"ignore":["typo"]}'
```

**UTF-16 encoding**:
```bash
-c 'suggest={"encoding":"utf-16"}'
```

### cg3.vislcg3

**Enable tracing**:
```typescript
config: { trace: true }
```

`trace` is read when the command is built; `-c` does not change it.

### divvun.cgspell

**Tuning parameters**:
```typescript
config: {
    n_best: 10,          // Max suggestions
    max_weight: 5000.0,  // Max weight of any suggestion
    beam: 15.0,          // Weight range from best to worst
    recase: true         // Try recasing first (on by default)
}
```

### spell.suggest

**Tuning parameters**: `config` takes the same settings as `divvun.cgspell`'s.

**Which words get suggestions**, `"all"` (the default), `"incorrect"` or
`"none"`:
```bash
-c 'speller={"suggestions":"incorrect"}'
```

**Limits on the search for suggestions**, for a pipeline that runs where
memory is short, such as a phone's keyboard:
```bash
-c 'speller={"suggestions":"incorrect","search_budget":30000,"max_concurrent_searches":1}'
```

`search_budget` takes the place of the one in the command's `config`, for this
pipeline alone. A search that reaches its budget gives what it has found, so a
smaller budget loses suggestions. The table gives what that cost the desktop
spellers of December 2026, over 140 to 176 misspelt words of each language,
about half of them from its list of real typos: the share of the words that
kept the same first suggestion as without a budget, and the share that kept
the same first five in the same order.

| Budget | Plains Cree: first, five | Greenlandic: first, five | Northern Sámi: first, five |
| ------ | ------------------------ | ------------------------ | -------------------------- |
| 100000 | 99%, 91%                 | 99%, 73%                 | 99%, 84%                   |
| 70000  | 98%, 86%                 | 99%, 64%                 | 98%, 73%                   |
| 50000  | 95%, 73%                 | 96%, 59%                 | 95%, 66%                   |
| 30000  | 92%, 65%                 | 94%, 47%                 | 93%, 50%                   |

Peak private memory of the whole program on macOS, without the freed blocks
the system keeps for reuse, was 59, 125 and 69 MB with no budget, 32 to 42 MB
at 100000, 22 to 36 MB at 50000 and 19 to 27 MB at 30000. With those blocks
counted it reached 546 MB with no budget, and 34 MB at 30000.

`max_concurrent_searches` is how many searches may run at once for this
pipeline. The search of a cancelled input runs to its end, so without a limit,
which is the default, inputs that replace one another as somebody types leave
several searches running, each with its own memory. With a limit of 1, a new
input waits for the search before it to end.

### speech.tts

**Speaker override**:
```bash
-c 'tts-cmd={"speaker":1}'
```

## Arguments and Runtime Configuration

A command's arguments, the options its TypeScript function takes, are fixed
when the pipeline is loaded. The runtime configuration is separate: `-c`
gives each command the value under its id on every run, and a command reads
from it only the settings it documents, such as `divvun.suggest`'s
`locales`, `ignore` and `encoding`, `spell.suggest`'s `suggestions`, or
`speech.tts`'s `speaker` and `language`, which override its arguments. A command reads nothing else from
it, and one that takes no runtime configuration, such as `cg3.vislcg3`,
ignores it.
