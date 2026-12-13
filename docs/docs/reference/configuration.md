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
`locales`, `ignore` and `encoding`, or `speech.tts`'s `speaker` and
`language`, which override its arguments. A command reads nothing else from
it, and one that takes no runtime configuration, such as `cg3.vislcg3`,
ignores it.
