+++
title "Grammar Checking"
order 8
+++

# Grammar Checking Overview

Grammar checking in Divvun Runtime combines morphological analysis, disambiguation, spell checking, and grammar rule application to detect and correct errors in text.

## What is Grammar Checking?

Grammar checking is a multi-stage pipeline that:

1. **Tokenizes** text into analyzable units
2. **Analyzes** word forms morphologically
3. **Disambiguates** readings using context
4. **Checks** spelling and generates corrections
5. **Applies** grammar rules to detect errors
6. **Generates** suggestions for corrections

## Output Format

Grammar checkers end in `divvun.suggest`, which outputs a JSON report: the text
it checked, the errors it found in it, and the unit of the errors' positions
(`utf-8` for byte offsets, `utf-16` for UTF-16 code units):

```json
{
  "text": "wrod that has went",
  "errors": [
    {
      "form": "wrod",
      "start": 0,
      "end": 4,
      "error_id": "spelling-error",
      "title": "Spelling error",
      "description": "The word wrod is not in the dictionary.",
      "suggestions": ["word", "world", "wor"]
    },
    {
      "form": "has went",
      "start": 10,
      "end": 18,
      "error_id": "msyn-verb-form",
      "title": "Wrong verb form",
      "description": "Use 'gone' after 'has'",
      "suggestions": ["has gone"]
    }
  ],
  "encoding": "utf-8"
}
```

`start` and `end` are the half-open range of `form` in `text`. `error_id` is
the key `errors.json` maps the error's tag to, or the tag itself; `title` and
`description` are its message and the message's `.desc`; `suggestions` are
replacements for `form`.

## Pipeline Architecture

A typical grammar checker pipeline includes:

```typescript
export default function grammarChecker(entry: StringEntry): Command {
    // Stage 1: Tokenization
    let x = hfst.tokenize("tokenize", entry, {
        model_path: "tokeniser-gramcheck-gt-desc.pmhfst"
    });

    // Stage 2: Whitespace analysis
    x = divvun.blanktag("blanktag", x, {
        model_path: "analyser-gt-whitespace.hfst"
    });

    // Stage 3: Disambiguation
    x = cg3.vislcg3("valency", x, { model_path: "valency.bin" });

    // Stage 4: MWE handling
    x = cg3.mwesplit("mwesplit", x);
    x = cg3.vislcg3("mwe-dis", x, { model_path: "mwe-dis.bin" });

    // Stage 5: Spell checking
    x = divvun.cgspell("spell", x, {
        err_model_path: "errmodel.default.hfst",
        acc_model_path: "acceptor.default.hfst"
    });

    // Stage 6: Post-spell disambiguation
    x = cg3.vislcg3("valency-postspell", x, { model_path: "valency-postspell.bin" });

    // Stage 7: Grammar checking
    x = cg3.vislcg3("grammarchecker", x, { model_path: "grammarchecker.bin" });

    // Stage 8: Generate suggestions
    return divvun.suggest("suggest", x, {
        model_path: "generator-gramcheck-gt-norm.hfstol"
    });
}
```

## Key Components

### 1. Error Tagging
CG3 rules mark errors with special tags:
```cg3
ADD (&typo) target-pattern ;
ADD (&agr-noun-adj) noun-pattern ;
```

### 2. errors.json Mapping
Maps error tags to error ids. Each key is an error id, and its entries match
the tags that map to it, by name (`id`) or by regular expression (`re`); a tag
no entry matches is its own error id:
```json
{
  "spelling-error": [{ "id": "typo" }],
  "agreement-error": [{ "re": "^agr-.*" }]
}
```

### 3. Fluent Message Files
Localized error messages, one per error id:
```fluent
spelling-error = Spelling error
    .desc = The word {$1} is not in the dictionary.

agreement-error = Agreement error
    .desc = The adjective {$1} should agree with the noun {$2}.
```

## Required Assets

A grammar checker project needs:

```
assets/
├── tokeniser-gramcheck-gt-desc.pmhfst
├── analyser-gt-whitespace.hfst
├── valency.bin
├── mwe-dis.bin
├── errmodel.default.hfst
├── acceptor.default.hfst
├── valency-postspell.bin
├── grammarchecker.bin
├── generator-gramcheck-gt-norm.hfstol
├── errors.json
├── errors-en.ftl
└── errors-{locale}.ftl
```

## Workflow Example

**Input text**: "I has went to school"

**Stage 1 - Tokenize**: Break into words
```
"<I>"
"<has>"
"<went>"
"<to>"
"<school>"
```

**Stage 2-4 - Analyze & Disambiguate**: Add linguistic analysis
```
"<has>"
    "have" V Prs Sg3
"<went>"
    "go" V Past
```

**Stage 5 - Check Grammar**: Detect "has went" error
```
"<has>"
    "have" V Prs Sg3 &verb-form-error
```

**Stage 6 - Generate Output**: Create error report
```json
{
  "text": "I has went to school",
  "errors": [
    {
      "form": "has went",
      "start": 2,
      "end": 10,
      "error_id": "verb-form-error",
      "title": "Wrong verb form",
      "description": "Use 'gone' after 'has'",
      "suggestions": ["has gone"]
    }
  ],
  "encoding": "utf-8"
}
```

## Runtime Configuration

Configure at runtime with `-c` flag:

```bash
# Set locales for error messages
divvun-runtime run -c 'suggest={"locales":["fo","en"]}' -p bundle.drb "text"

# Ignore specific error types, by their errors.json keys
divvun-runtime run -c 'suggest={"ignore":["spelling-error"]}' -p bundle.drb "text"

# Use UTF-16 encoding for positions
divvun-runtime run -c 'suggest={"encoding":"utf-16"}' -p bundle.drb "text"
```

## Next Steps

- Understand the [Error System](./error-system.md)
- Configure [command options](./config.md)
- See [Complete Example](./example.md)
