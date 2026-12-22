+++
order 2
+++

# Configuration Objects

Grammar checking modules accept configuration objects for tuning behavior.

## divvun::cgspell Configuration

### SpellerConfig

```typescript
interface SpellerConfig {
  n_best?: number;               // Max suggestions per word (default: 10)
  max_weight?: number;           // Max weight of any suggestion (default: 10000)
  beam?: number;                 // Weight range from best to worst (default: unlimited)
  reweight?: ReweightingConfig;  // Edit penalties by where in the word they fall
  completion_marker?: string;    // Marker for suggesting unfinished word parts
  recase?: boolean;              // Try recasing first (default: true)
  search_budget?: number;        // Search steps before settling (default: unlimited)
  word_split_weight?: number;    // Weight of splitting a word in two (default: off)
  boundary_edit_weight?: number; // Weight of an edit at a word boundary (default: off)
  initial_case_weight?: number;  // Weight of a lower-case start for a capitalised form (default: off)
  astar_lookahead?: boolean;     // Order the search by A* (default: false)
  search_dedup?: boolean;        // Keep the cheapest path to each state (default: true)
  mutator_subsets?: boolean;     // Merge error-model routes with the same labels (default: true)
}

interface ReweightingConfig {
  start_penalty?: number;  // An edit to the first letter (default: 10)
  end_penalty?: number;    // An edit to the last letter (default: 10)
  mid_penalty?: number;    // Each edit between them (default: 5)
  curve?: number;          // How sharply start and end penalties fall away (default: off)
}
```

A setting left out keeps its default, and leaving `config` out keeps them all.
The speller ignores a name it does not know, so a misspelt one has no effect,
and a value of the wrong type fails building the command. Weights and
penalties may be fractional. `spell.suggest` takes the same `config`.

### Usage

```typescript
x = divvun.cgspell("spell", x, {
    err_model_path: "errmodel.default.hfst",
    acc_model_path: "acceptor.default.hfst",
    config: {
        n_best: 10,
        max_weight: 5000.0,
        beam: 15.0,
        reweight: {
            start_penalty: 10.0,
            end_penalty: 10.0,
            mid_penalty: 5.0
        },
        recase: true
    }
});
```

### Parameters Explained

**n_best**: Maximum number of suggestions
- Higher = more suggestions but slower
- Lower = faster but fewer options
- Default: 10

**max_weight**: Maximum weight of any suggestion
- Higher = more distant suggestions allowed
- Lower = only close matches
- Default: 10000

**beam**: Weight difference between best and worst suggestion
- Controls quality spread
- Default: unlimited

**reweight**: Edit distance penalties, added to a suggestion's weight by where
its edits fall
- `start_penalty`: An edit to the first letter (default 10)
- `end_penalty`: An edit to the last letter (default 10)
- `mid_penalty`: Each edit between the first and last letters (default 5)
- `curve`: How sharply the start and end penalties fall away into the word;
  left out, the three penalties cover three hard-edged zones
- Higher penalty = less likely suggestion
- A penalty left out keeps its default

**recase**: Try recasing the misspelt word before other suggestions
- On by default; `recase: false` turns it off
- Offers a word typed in lower case in the case the lexicon has it, such as a
  proper noun

### Examples

**Fast, few suggestions**:
```typescript
config: {
    n_best: 5,
    max_weight: 3000.0,
    beam: 10.0
}
```

**Thorough, many suggestions**:
```typescript
config: {
    n_best: 20,
    max_weight: 15000.0
}
```

**Prioritize word endings**:
```typescript
config: {
    reweight: {
        start_penalty: 5.0,
        end_penalty: 15.0,
        mid_penalty: 8.0
    }
}
```

## cg3::vislcg3 Configuration

### Vislcg3Config

```typescript
interface Vislcg3Config {
  trace?: boolean;  // Enable trace output (default: false)
}
```

### Usage

```typescript
x = cg3.vislcg3("grammar", x, {
    model_path: "grammar.bin",
    config: {
        trace: true
    }
});
```

### Grammar

`model_path` names the grammar among the bundle's assets, textual or compiled
(a compiled grammar starts with `CG3B`). Like every asset path but a dev
pipeline's `@` path, it cannot name a file outside the assets. The grammar is loaded when the command is built, so
a grammar that does not load fails building the command, with an error that
says what is wrong in it.

A textual grammar's `INCLUDE`s are read from the bundle's assets and nothing
else, alike from a bundle directory, a `.drb` and a bundle in memory. An
included name is found relative to the directory of the grammar that includes
it. A name that is absolute, starts with `~` or `@`, holds a backslash, or
reaches out of the assets is refused before anything is read, and the grammar
fails to load, naming the include. A dev pipeline's grammar at an `@` path
finds its includes relative to itself in the same way, and they may reach no
further out than it does.

A grammar that holds an `EXTERNAL` rule, in its own text or in a file it
includes, textual or compiled, is refused: building the command fails with an
error naming the rule's line, its file for a textual grammar, and the command
it would run.

Commands built over the same grammar share one loaded copy for as long as any
of them holds it. A command built after the grammar's file, or a file its
`INCLUDE`s read, has changed or gone loads the grammar again, while commands
built before keep the copy they hold. A file in a bundle directory has changed
when its size or modification time has.

### trace Parameter

Traces the run, as `vislcg3 --trace` does: each reading carries a tag for each
rule that touched it, such as `SELECT:3` for a rule on line 3, and a reading a
rule removed stays in the output behind a `;`. With a grammar whose line 3 is
`SELECT N ;`:

```
"<viessu>"
	"viessu" N Sg SELECT:3
;	"viessut" V Ind SELECT:3
```

`trace` is read once, when the command is built. The configuration `-c` gives
a run plays no part.

Useful for:
- Debugging grammar rules
- Understanding disambiguation
- Developing new rules

**Warning**: Traced output keeps every removed reading, so it is much larger.
Only use during development.

## divvun::suggest Runtime Configuration

Configuration passed via `-c` flag or per-execution config:

```typescript
interface SuggestConfig {
  locales?: string[];     // Message locale priority
  encoding?: string;      // "utf-16" for UTF-16 positions, else UTF-8 bytes
  ignore?: string[];      // Keys of errors.json whose errors to leave out
  format?: string;        // "cg" for the CG-3 stream instead of the report
}
```

### Usage

```bash
# Set locales
divvun-runtime run -c 'suggest={"locales":["fo","en"]}' -p bundle.drb "text"

# Set encoding
divvun-runtime run -c 'suggest={"encoding":"utf-16"}' -p bundle.drb "text"

# Ignore errors
divvun-runtime run -c 'suggest={"ignore":["typo","lex"]}' -p bundle.drb "text"
```

### locales

Priority list for error messages:

```bash
-c 'suggest={"locales":["fo","en"]}'
```

1. Try Faroese (`errors-fo.ftl`)
2. Fall back to English (`errors-en.ftl`)
3. Use error tag if no message found

### encoding

The unit of each error's `start` and `end`:

- `"utf-16"`: UTF-16 code units
- anything else, or nothing (the default): byte offsets into the UTF-8 text

The report's `encoding` names the unit its positions are in, `utf-16` or
`utf-8`, so a configured `"bytes"` or `"utf-32"` reports `utf-8`.

Use UTF-16 for JavaScript/TypeScript clients, whose strings index by UTF-16
code unit. In `Čállá dás`, `dás` starts at byte 9 but at UTF-16 position 6:
```typescript
const text = "Čállá dás";
const errPos = 6; // UTF-16 position
text.slice(errPos); // "dás"
```

### ignore

Leave errors out of the report. `ignore` lists keys of the bundle's
[errors.json](./error-system.md), and an error is left out when its tag, the
`name` of the `&name` the grammar gave it, is one of the `id` tags or matches
one of the `re` patterns listed under any of those keys. The tag decides, not
the error id it maps to. A key `errors.json` lacks leaves nothing out, and a
key is not a pattern: `*` in it is just a character.

With this `errors.json`:

```json
{
  "typo": [{ "id": "typo" }],
  "lex": [{ "re": "^lex-" }],
  "msyn": [{ "re": "^msyn-" }, { "id": "lex-ta-tad" }]
}
```

```bash
# Ignore spelling errors, tagged &typo
-c 'suggest={"ignore":["typo"]}'

# Ignore every error whose tag starts with lex-
-c 'suggest={"ignore":["lex"]}'

# Ignore several keys
-c 'suggest={"ignore":["typo","msyn"]}'
```

An error tagged `&lex-ta-tad` maps to `lex`, the first key that matches it,
yet `"ignore":["msyn"]` leaves it out too, as `msyn` lists its tag.

## Complete Example

```typescript
import { Command, StringEntry } from './.divvun-rt/mod.ts';
import * as hfst from './.divvun-rt/hfst.ts';
import * as cg3 from './.divvun-rt/cg3.ts';
import * as divvun from './.divvun-rt/divvun.ts';

export default function grammarChecker(entry: StringEntry): Command {
    let x = hfst.tokenize("tokenize", entry, {
        model_path: "tokeniser-gramcheck-gt-desc.pmhfst"
    });

    x = divvun.blanktag("blanktag", x, {
        model_path: "analyser-gt-whitespace.hfst"
    });

    // Use trace for debugging
    x = cg3.vislcg3("valency", x, {
        model_path: "valency.bin",
        config: { trace: false }
    });

    x = cg3.mwesplit("mwesplit", x);
    x = cg3.vislcg3("mwe-dis", x, { model_path: "mwe-dis.bin" });

    // Configure spell checker
    x = divvun.cgspell("spell", x, {
        err_model_path: "errmodel.default.hfst",
        acc_model_path: "acceptor.default.hfst",
        config: {
            n_best: 10,
            max_weight: 5000.0,
            beam: 15.0,
            reweight: {
                start_penalty: 10.0,
                end_penalty: 10.0,
                mid_penalty: 5.0
            },
            recase: true
        }
    });

    x = cg3.vislcg3("valency-postspell", x, { model_path: "valency-postspell.bin" });
    x = cg3.vislcg3("grammarchecker", x, { model_path: "grammarchecker.bin" });

    // Runtime config via -c flag, keyed by this command's id:
    // -c 'suggest={"locales":["fo","en"],"ignore":["typo"]}'
    return divvun.suggest("suggest", x, {
        model_path: "generator-gramcheck-gt-norm.hfstol"
    });
}
```

Run with configuration:
```bash
divvun-runtime run -p bundle.drb \
  -c 'suggest={"locales":["fo","en"],"encoding":"utf-16","ignore":["typo"]}' \
  "Text to check"
```

## Performance Tuning

### Fast Mode (fewer suggestions)
```typescript
config: {
    n_best: 5,
    max_weight: 3000.0,
    beam: 10.0
}
```

### Quality Mode (more suggestions)
```typescript
config: {
    n_best: 15,
    max_weight: 12000.0
}
```

### Balanced (default)
```typescript
config: {
    n_best: 10,
    max_weight: 10000.0
    // no beam: unlimited
}
```

## Next Steps

- See [Complete Example](./example.md) for full setup
- Explore [Module Reference](../modules.md) for all options
