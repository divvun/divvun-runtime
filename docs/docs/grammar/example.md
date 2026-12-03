+++
order 3
+++

# Complete Example

Complete grammar checker project from scratch.

## Project Structure

```
my-grammar-checker/
├── pipeline.ts
├── assets/
│   ├── tokeniser-gramcheck-gt-desc.pmhfst
│   ├── analyser-gt-whitespace.hfst
│   ├── valency.bin
│   ├── mwe-dis.bin
│   ├── errmodel.default.hfst
│   ├── acceptor.default.hfst
│   ├── valency-postspell.bin
│   ├── grammarchecker.bin
│   ├── generator-gramcheck-gt-norm.hfstol
│   ├── errors.json
│   ├── errors-en.ftl
│   └── errors-fo.ftl
└── .divvun-rt/          # Generated
```

## Step 1: Initialize Project

```bash
mkdir my-grammar-checker
cd my-grammar-checker
divvun-runtime init
```

## Step 2: Create Pipeline

**pipeline.ts**:

```typescript
import { Command, StringEntry } from './.divvun-rt/mod.ts';
import * as hfst from './.divvun-rt/hfst.ts';
import * as cg3 from './.divvun-rt/cg3.ts';
import * as divvun from './.divvun-rt/divvun.ts';

/**
 * Complete grammar checker with spell checking.
 */
export default function grammarChecker(entry: StringEntry): Command {
    // Tokenize
    let x = hfst.tokenize("tokenize", entry, {
        model_path: "tokeniser-gramcheck-gt-desc.pmhfst"
    });

    // Whitespace analysis
    x = divvun.blanktag("blanktag", x, {
        model_path: "analyser-gt-whitespace.hfst"
    });

    // Disambiguation
    x = cg3.vislcg3("valency", x, { model_path: "valency.bin" });

    // MWE handling
    x = cg3.mwesplit("mwesplit", x);
    x = cg3.vislcg3("mwe-dis", x, { model_path: "mwe-dis.bin" });

    // Spell checking
    x = divvun.cgspell("spell", x, {
        err_model_path: "errmodel.default.hfst",
        acc_model_path: "acceptor.default.hfst",
        config: {
            n_best: 10,
            max_weight: 5000.0,
            beam: 15.0,
            recase: true
        }
    });

    // Post-spell processing
    x = cg3.vislcg3("valency-postspell", x, { model_path: "valency-postspell.bin" });

    // Grammar checking
    x = cg3.vislcg3("grammarchecker", x, { model_path: "grammarchecker.bin" });

    // Generate error report
    return divvun.suggest("suggest", x, {
        model_path: "generator-gramcheck-gt-norm.hfstol"
    });
}

/**
 * Spell-only checker (faster).
 */
export function spellOnly(entry: StringEntry): Command {
    let x = hfst.tokenize("tokenize", entry, {
        model_path: "tokeniser-gramcheck-gt-desc.pmhfst"
    });

    x = divvun.cgspell("spell", x, {
        err_model_path: "errmodel.default.hfst",
        acc_model_path: "acceptor.default.hfst"
    });

    return divvun.suggest("suggest", x, {
        model_path: "generator-gramcheck-gt-norm.hfstol"
    });
}

/**
 * Dev pipeline for testing with local models.
 */
export function localTest_dev(entry: StringEntry): Command {
    let x = hfst.tokenize("tokenize", entry, {
        model_path: "@../test-models/tokeniser.pmhfst"
    });

    return divvun.suggest("suggest", x, {
        model_path: "@../test-models/generator.hfstol"
    });
}
```

## Step 3: Create errors.json

**assets/errors.json**:

```json
{
  "real-word-error": [
    { "re": "^lex-.*" }
  ],
  "spelling-error": [
    { "id": "typo" }
  ],
  "verb-form-error": [
    { "id": "msyn-verb-form" }
  ],
  "subject-verb-agreement": [
    { "id": "agr-subj-verb" }
  ],
  "adjective-agreement": [
    { "id": "agr-noun-adj" }
  ],
  "case-error": [
    { "id": "wrong-case" }
  ]
}
```

Each key is an error id, which the `.ftl` files below name their messages by,
and its entries match the tags the grammar gives errors: an error tagged
`&msyn-verb-form` gets the id `verb-form-error`, and one whose tag starts with
`lex-` the id `real-word-error`.

## Step 4: Create Fluent Files

**assets/errors-en.ftl**:

```fluent
# Spelling errors
spelling-error = Spelling error
    .desc = The word {$1} is not in the dictionary.

# Lexical errors
real-word-error = Wrong word
    .desc = The word {$1} exists but seems wrong here. Try €1.

# Verb errors
verb-form-error = Wrong verb form
    .desc = Use €1 instead of {$1} after this auxiliary.

# Agreement errors
subject-verb-agreement = Subject-verb agreement
    .desc = The verb {$1} should agree with the subject in number.

adjective-agreement = Adjective agreement
    .desc = The adjective {$1} should agree with {$2}.

# Case errors
case-error = Wrong case
    .desc = Use the €1 case here, not {$1}.
```

**assets/errors-fo.ftl**:

```fluent
# Stavavilluir
spelling-error = Stavavillufeilur
    .desc = Orðið {$1} er ikki í orðabókini.

# Orðval
real-word-error = Skeivt orð
    .desc = Orðið {$1} finst men sæst skeivt her. Royn €1.

# Verbfeilir
verb-form-error = Skeiv verbform
    .desc = Nýt €1 ístaðin fyri {$1} aftaná hesum hjálparverbi.

# Samsvarsfeilir
subject-verb-agreement = Frumlag-sagnsamsvør
    .desc = Verbið {$1} skal samsvara við frumlagið í tali.

adjective-agreement = Lýsingarorðssamsvør
    .desc = Lýsingarorðið {$1} skal samsvara við {$2}.

# Kassusfeilir
case-error = Skeiv kasus
    .desc = Nýt €1 hér, ikki {$1}.
```

## Step 5: Add Model Files

Place your HFST and CG3 models in `assets/`:

```bash
cp /path/to/models/*.pmhfst assets/
cp /path/to/models/*.hfst assets/
cp /path/to/models/*.bin assets/
cp /path/to/models/*.hfstol assets/
```

A textual grammar's `INCLUDE`d files go in `assets/` too: they are read from
the bundle's assets alone, relative to the grammar that includes them (see
[Grammar](./config.md#grammar)).

## Step 6: Test Pipeline

```bash
# Run from TypeScript
divvun-runtime run -p ./pipeline.ts "I has went to school"

# Run spell-only
divvun-runtime run -p ./pipeline.ts --pipeline spell-only "wrold"

# Run dev pipeline (not included in bundle)
divvun-runtime run -p ./pipeline.ts --pipeline local-test "test"
```

## Step 7: Create Bundle

```bash
divvun-runtime bundle
```

Output:
```
Skipping 1 dev pipeline(s): local-test
Type checking pipeline.ts
Validating assets
Creating bundle.drb
Done
```

## Step 8: Test Bundle

```bash
# Default pipeline
divvun-runtime run -p bundle.drb "I has went to school"

# With configuration
divvun-runtime run -p bundle.drb \
  -c 'suggest={"locales":["fo","en"],"ignore":["spelling-error"]}' \
  "Text to check"

# List available pipelines
divvun-runtime list bundle.drb
```

Output:
```
Bundle bundle.drb
Pipelines 2 available

• grammar-checker (default)
• spell-only
```

## Expected Output

Input: "I has went to school"

Output:
```json
{
  "text": "I has went to school",
  "errors": [
    {
      "form": "went",
      "start": 6,
      "end": 10,
      "error_id": "verb-form-error",
      "title": "Wrong verb form",
      "description": "Use gone instead of went after this auxiliary.",
      "suggestions": ["gone"]
    }
  ],
  "encoding": "utf-8"
}
```

The grammar tagged `went` `&msyn-verb-form`, which `errors.json` maps to
`verb-form-error`. In its message `{$1}` is the word form, `went`, and `€1`
the first suggestion, `gone`.

## Development Workflow

1. **Edit grammar rules**: Edit the CG3 grammar's source, and compile it
   again if the pipeline loads the compiled `.bin`
2. **Update errors**: Add new error tags
3. **Map errors**: Update errors.json
4. **Add messages**: Update .ftl files
5. **Test**: Run pipeline with test cases
6. **Bundle**: Create production bundle
7. **Distribute**: Share bundle.drb

## Testing Strategy

Create test file:

**test-cases.txt**:
```
I has went to school
The big houses is red
She dont like pizza
```

Run tests:
```bash
while IFS= read -r line; do
    echo "Testing: $line"
    printf '%s\n' "$line" | divvun-runtime run -p bundle.drb
done < test-cases.txt
```

Pipe each line in rather than passing it as an argument. Inside the loop stdin
is `test-cases.txt`, and `run` reads its input from stdin whenever stdin is
not a terminal.

## Next Steps

- Explore [Module Reference](../modules.md)
- See [Configuration options](../reference/configuration.md)
