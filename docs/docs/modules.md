+++
order 4
+++

# Modules & Commands

## hfst

Morphological analysis with finite state transducers.

:details tokenize
Reference: [[hfst.tokenize]]

Tokenize text using PMHFST model.

```typescript
let x = hfst.tokenize(entry, {
    model_path: "tokeniser.pmhfst"
});
```

A run of more than 250 characters without whitespace is not tokenized. It stays
in the text and gets no errors, and the text on either side of it is checked as
if a sentence ended there. The limit exists because the time some tokenizers
take grows with the cube of a word's length: Greenlandic's takes 0.7 seconds for
a word of 250 letters and 5 seconds for one of 500, and everything after it
waits. No word is that long, but a hash, encoded data or a long web address can
be. Set another limit with `max_word_length`:

```typescript
let x = hfst.tokenize(entry, {
    model_path: "tokeniser.pmhfst",
    max_word_length: 500
});
```

Characters are Unicode code points, so a letter written with a separate accent
counts as two.

**Input**: String | **Output**: String (CG3 format)

:end

## cg3

Constraint Grammar disambiguation and processing.

:details vislcg3
Reference: [[cg3.vislcg3]]

Apply CG3 rules from a grammar, compiled or textual.

```typescript
let x = cg3.vislcg3(input, {
    model_path: "grammar.bin",
    config: { trace: false }
});
```

`config` is optional.

**Input**: String (CG3) | **Output**: String (CG3)

> [!TIP]
> Enable tracing with `config: { trace: true }`. It is read when the command
> is built, so a run's configuration (`-c`) does not change it.

:end

:details mwesplit
Reference: [[cg3.mwesplit]]

Split multi-word expressions.

```typescript
let x = cg3.mwesplit(input);
```

**Input**: String (CG3) | **Output**: String (CG3)

:end

:details streamcmd
Reference: [[cg3.streamcmd]]

Insert CG3 stream commands (SETVAR, REMVAR).

```typescript
let x = cg3.streamcmd(input, { key: "SETVAR" });
```

**Input**: String (CG3) | **Output**: String (CG3)

> [!TIP]
> Configure: `-c 'cmd-id="variable=value"'`

:end

:details sentences
Reference: [[cg3.sentences]]

Extract sentences from CG3 stream.

```typescript
let sentences = cg3.sentences(input, {
    mode: "surface"  // or "phonological" for TTS
});
```

`mode` is optional and `"surface"` by default, so `cg3.sentences(input)`
does the same.

**Input**: String (CG3) | **Output**: ArrayString, each sentence a value of
its own, so the command after it runs once per sentence

:end

:details to_json
Reference: [[cg3.to_json]]

Convert CG3 output to JSON.

```typescript
let json = cg3.to_json(input);
```

**Input**: String (CG3) | **Output**: Json

:end

## divvun

Spell/grammar checking and suggestions.

:details blanktag
Reference: [[divvun.blanktag]]

Analyze whitespace using HFST.

```typescript
let x = divvun.blanktag(input, {
    model_path: "analyser-gt-whitespace.hfst"
});
```

**Input**: String (CG3) | **Output**: String (CG3)

:end

:details cgspell
Reference: [[divvun.cgspell]]

Spell check with error models.

```typescript
let x = divvun.cgspell(input, {
    err_model_path: "errmodel.dhfst",
    acc_model_path: "acceptor.hfst",
    config: {
        n_best: 10,
        max_weight: 5000.0,
        beam: 15.0,
        recase: true
    }
});
```

The error model is an HFST or a DHFST transducer; the command tells which
from the file. The acceptor is always an HFST one, as a DHFST acceptor has no
analyses.

In a pipeline whose tokenizer knows no words, and so gives every one as
unknown, add `check_first: true`. An unknown word the speller accepts then gets
the one reading `"word" <correct>`, and only the others get suggestions.

**Input**: String (CG3) | **Output**: String (CG3 with suggestions)

:end

:details suggest
Reference: [[divvun.suggest]]

Generate error report with suggestions.

```typescript
let errors = divvun.suggest("suggest", input, {
    model_path: "generator.hfstol"
});
```

**Input**: String (CG3 with error tags) | **Output**: Json (`{ text, errors, encoding }`)

> [!TIP]
> Configure locales and filters under the command's id: `-c 'suggest={"locales":["fo","en"],"ignore":["typo"]}'`

:end

## spell

Spell checking without a grammar. In every build.

:details suggest
Reference: [[spell.suggest]]

Check each word of a text, and give suggestions for it.

```typescript
let words = spell.suggest("speller", entry, {
    lexicon_path: "acceptor.default.dhfst",
    mutator_path: "errmodel.default.dhfst",
    config: { n_best: 10, recase: true }
});
```

Each model is a THFST or a DHFST transducer; the command tells which from the
asset. `config` is optional and takes the same settings as `divvun.cgspell`'s.

**Input**: String | **Output**: Json, an array with an object per word:

```json
[
  {
    "index": 0,
    "word": "viesu",
    "is_correct": false,
    "suggestions": [{ "value": "viessu", "weight": 1.0 }]
  }
]
```

`index` is the word's byte offset in the text. Spaces and punctuation are not
words, and a word without letters, such as a number, is correct.

> [!TIP]
> Finding suggestions takes far longer than checking a word. Ask for them only
> for misspelt words with `-c 'speller={"suggestions":"incorrect"}'`, or for
> none with `"none"`; `"all"` is the default. A word that gets none has an
> empty `suggestions`. Pipelines started from one bundle share its models, so
> a program can keep one that only checks beside one that suggests. Where
> memory is short, as on a phone, limit the search too: see
> [Configuration](reference/configuration.md).

:end

## speech

Text-to-speech synthesis.

> [!NOTE]
> Speech features must be enabled during build.

:details normalize
Reference: [[speech.normalize]]

Normalize text for TTS.

```typescript
let x = speech.normalize(input, {
    normalizers: { "Sem/Plc": "place-norm.hfst" },
    generator: "generator.hfst",
    analyzer: "analyzer.hfst"
});
```

All three arguments are required.

**Input**: String (CG3) | **Output**: String (CG3 with phonological forms)

:end

:details phon
Reference: [[speech.phon]]

Add phonological forms.

```typescript
let x = speech.phon(input, {
    model: "phon.hfst",
    tag_models: { "Prop": "phon-prop.hfst" }
});
```

Both arguments are required; `tag_models` may be `{}`.

**Input**: String (CG3) | **Output**: String (CG3 with phon tags)

:end

:details tts
Reference: [[speech.tts]]

Synthesize speech.

```typescript
let audio = speech.tts("tts-cmd", sentences, {
    voice_model: "voice.pte",
    vocoder_model: "vocoder.pte",
    speaker: 0,
    language: 0
});
```

`voice_model`, `vocoder_model`, `speaker` and `language` are required;
`config`, any JSON, is optional and unused. The voice model carries its own
alphabet, so there is no alphabet argument.

**Input**: String (one sentence; after `cg3.sentences` it runs once per
sentence) | **Output**: Bytes (a WAV file per input)

> [!TIP]
> Override speaker: `-c 'tts-cmd={"speaker":1}'`. The configuration under
> the command's id can also set `language`, `pace` (1 by default, higher
> being faster), `raw_audio` and `word_timings`.

:end

## example

Learning and demo functions.

:details reverse
Reference: [[example.reverse]]

Reverse a string.

```typescript
let x = example.reverse(entry);
```

:end

:details upper
Reference: [[example.upper]]

Convert to uppercase.

```typescript
let x = example.upper(entry);
```

:end
