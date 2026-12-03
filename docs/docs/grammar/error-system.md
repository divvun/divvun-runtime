+++
order 1
+++

# Error System

Grammar checking uses three components: CG3 error tags, errors.json mapping, and Fluent message files.

## errors.json Mapping

Maps error tags to error ids. Each key is an error id: the error's `error_id`
in the report, and the id of its Fluent message. Its list matches the tags
that map to it, a tag being the `name` of the `&name` the grammar gave the
error: `{ "id": tag }` names a tag exactly, and `{ "re": pattern }` is a
regular expression a tag matches anywhere in it. A tag that no entry matches is
its own error id.

### Simple Mapping

```json
{
  "spelling-error": [
    { "id": "typo" }
  ],
  "subject-verb-agreement": [
    { "id": "agr-subj-verb" }
  ]
}
```

An error tagged `&typo` gets the id `spelling-error`, and one tagged
`&agr-subj-verb` the id `subject-verb-agreement`.

### Regex Patterns

```json
{
  "real-word-error": [
    { "re": "^lex-.*" },
    { "re": "^msyn-.*" }
  ]
}
```

Matches any error tag starting with `lex-` or `msyn-`, and gives each the id
`real-word-error`.

### Multiple Mappings

An error's id is the first key, in file order, with an entry that matches its
tag:

```json
{
  "subject-verb-agreement": [
    { "id": "agr-subj-verb" }
  ],
  "agreement-errors": [
    { "id": "agr-noun-adj" },
    { "re": "^agr-.*" }
  ]
}
```

An error tagged `&agr-subj-verb` gets the id `subject-verb-agreement`, as that
key comes first, and every other tag starting with `agr-` gets
`agreement-errors`.

## Fluent Message Files

> [!NOTE]
> The format used in the .ftl is unstable and subject to change, as it is presently a rudimentary port of the errors.xml functionality. Things like using € replacements are highly likely to change.

Create `errors-{locale}.ftl` files in `assets/`. A message's id is an error id:
the `errors.json` key the error's tag maps to, or the tag itself when no entry
matches it. The message is the error's `title`, and its `.desc` its
`description` (the title again when it has none). An error that no locale has
a message for has its id as both:

```fluent
spelling-error = Spelling error
    .desc = The word {$1} is not in the dictionary.

agr-noun-adj = Agreement error
    .desc = The adjective {$1} should agree with the noun {$2}.

msyn-verb-form = Wrong verb form
    .desc = After "has", use the past participle "gone" not {$1}.
```

### Parameters

- `{$1}` - Error word (always available)
- `{$2}`, `{$3}` - Context words from CG3 relations
- `€1`, `€2` - Suggestions (replaced with actual values)

### Multi-Locale Example

**errors-en.ftl**:
```fluent
spelling-error = Spelling error
    .desc = The word {$1} is not in the dictionary.
```

**errors-fo.ftl**:
```fluent
spelling-error = Stavavillufeilur
    .desc = Orðið {$1} er ikki í orðabókini.
```

Select locale at runtime:
```bash
divvun-runtime run -c 'suggest={"locales":["fo","en"]}' -p bundle.drb "text"
```

## Complete Workflow

1. **Tag error in CG3**:
   ```cg3
   ADD (&typo) ? ;
   ```

2. **Map in errors.json**:
   ```json
   {
     "spelling-error": [{ "id": "typo" }]
   }
   ```

3. **Create message in .ftl**:
   ```fluent
   spelling-error = Spelling error
       .desc = The word {$1} is not in the dictionary.
   ```

4. **Test**:
   ```bash
   divvun-runtime run -p bundle.drb "mispeled word"
   ```

Output:
```json
{
  "text": "mispeled word",
  "errors": [
    {
      "form": "mispeled",
      "start": 0,
      "end": 8,
      "error_id": "spelling-error",
      "title": "Spelling error",
      "description": "The word mispeled is not in the dictionary.",
      "suggestions": ["misspelled"]
    }
  ],
  "encoding": "utf-8"
}
```

## Error Tag Naming

Use consistent prefixes:

- `typo` - Spelling errors
- `msyn-*` - Morphosyntactic errors
- `lex-*` - Lexical selection
- `agr-*` - Agreement errors
- `real-word-error` - Wrong word (correct spelling)

## File Structure

```
assets/
├── errors.json
├── errors-en.ftl
├── errors-fo.ftl
└── errors-sma.ftl
```

## Common Patterns

These messages are named by the tag itself, which is the error id of a tag
that `errors.json` does not map.

### Spelling

```fluent
typo = Spelling error
    .desc = The word {$1} is not in the dictionary. Try €1.
```

### Grammar

```fluent
agr-subj-verb = Subject-verb agreement
    .desc = The verb {$1} should agree with the subject.
```

### Lexical

```fluent
wrong-word = Wrong word
    .desc = Use €1 instead of {$1} in this context.
```


## Error Tags in CG3

CG3 rules tag errors using `&` prefix:

```cg3
ADD (&typo) unknown-word ;
ADD (&agr-subj-verb) verb-with-wrong-agreement ;
```

### COERROR Tags

Related errors use `co&` prefix:

```cg3
ADD (&agr-noun-adj) Adj IF (1 N + Sg) (0 Adj + Pl) ;
ADD (co&agr-noun-adj) N IF (-1 Adj + (&agr-noun-adj)) ;
```
