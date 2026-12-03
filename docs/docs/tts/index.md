+++
title "Text-to-Speech"
order 9
+++

# Text-to-Speech Overview

Text-to-speech (TTS) synthesis converts text to audio using neural models.

## Requirements

TTS needs a CLI built with the `mod-speech` feature. Release binaries and
`./x build` include it. With plain cargo, enable every module:

```bash
cargo build -p divvun-runtime-cli --release --features divvun-runtime/all-mods
divvun-runtime sync
```

`sync` writes one file per module compiled into the CLI, so
`.divvun-rt/speech.ts` only exists when speech is built in.

## Pipeline Flow

```
Text → Tokenize → Normalize → Phonology → Sentences → TTS → Audio
```

1. **Tokenize** - Split text into morphological units (hfst.tokenize)
2. **Normalize** - Expand numbers, abbreviations and the like into words (speech.normalize)
3. **Phonology** - Add phonological forms (speech.phon)
4. **Sentences** - Split the stream into sentences, each a value of its own (cg3.sentences)
5. **TTS** - Synthesize each sentence (speech.tts)

## Speech Modules

### speech.normalize

Normalize text for speech:

```typescript
let x = speech.normalize(input, {
    normalizers: { "Sem/Plc": "place-norm.hfst" },
    generator: "generator.hfst",
    analyzer: "analyzer.hfst"
});
```

All three arguments are required. A reading with a tag that `normalizers`
has a transducer for, such as a number or an abbreviation, has its text
looked up in that transducer; each expansion is inflected with `generator`
to carry the reading's tags and checked with `analyzer`. The cohort is
written with the expansion as its base form and the inflected form as its
`"..."phon` tag. What is expanded, and into what, is up to the transducers.
Cohorts with nothing to expand pass through unchanged.

### speech.phon

Add phonological representations:

```typescript
let x = speech.phon(input, {
    model: "phon.hfst",
    tag_models: { "Prop": "phon-prop.hfst" }
});
```

Both arguments are required; `tag_models` may be `{}`. For each cohort, the
text of its first kept reading (its `"..."phon` tag, else a `"<form>"` tag,
else the cohort's word form) is looked up in `model`, or in the `tag_models`
transducer of the first tag the reading has. When that gives a result, the
cohort is written with that reading alone, its `"..."phon` tag set to the
first result; otherwise the cohort passes through unchanged.

### speech.tts

Synthesize audio:

```typescript
let audio = speech.tts("tts-cmd", sentences, {
    voice_model: "voice.pte",
    vocoder_model: "vocoder.pte",
    speaker: 0,
    language: 0
});
```

- `voice_model`, `vocoder_model` (required): the voice model and the
  vocoder in the bundle's assets. They are memory-mapped, so the bundle must
  be on the file system, not held in memory.
- `speaker`, `language` (required): whole-number ids of the speaker and the
  language, among those the voice model has.
- `config` (optional): any JSON. Nothing reads it.

Each input string gives one WAV file, of one channel of 32-bit float samples
at 22050 Hz.

The configuration a run is given under the command's id (`tts-cmd` here) can
set:

- `speaker`, `language`: in place of the arguments.
- `pace`: the speaking rate, 1 by default, higher being faster.
- `raw_audio`: `true` to give the audio itself rather than a WAV file.
- `word_timings`: `true` to have the raw audio carry the range of samples
  each word takes, which a WAV file leaves out.

```bash
divvun-runtime run -c 'tts-cmd={"speaker":1,"pace":1.2}' -o output.wav -p bundle.drb "text"
```

## Sentence Extraction

Split the stream into sentences:

```typescript
let sentences = cg3.sentences(input, {
    mode: "phonological"
});
```

Each sentence is a value of its own, so `speech.tts` after it runs once per
sentence. A sentence ends after a `.`, `!` or `?` cohort with a kept reading
tagged `CLB`. With `mode: "phonological"` a cohort gives the `"..."phon` tag
of its first kept reading, as `speech.phon` and `speech.normalize` write it,
or its word form when it has none; with `"surface"`, the default, it gives
its word form.

## SSML Input

In builds with `mod-ssml` (release binaries and `./x build` include it),
`hfst.tokenize` reads input that starts with `<speak`, after any whitespace,
as an SSML document, and fails on one that does not parse. Each run of text
is tokenized on its own. These elements change what `speech.tts` gives:

- `<break>`: a pause of its `time`, else of its `strength` (`none` 0,
  `x-weak` 100, `weak` 250, `medium` 500, `strong` 1000, `x-strong` 1500
  ms), else of 500 ms. The breaks between two runs of text add up.
  `cg3.sentences` ends the sentence at a break and gives the pause as a
  value of its own, which `speech.tts` turns into that much silence. A break
  before any text pauses before that text, and a document of breaks alone
  gives one value of silence as long as its breaks added up (none when they
  add up to 0).
- `<prosody rate>`: `x-slow` 0.5, `slow` 0.75, `medium` and `default` 1,
  `fast` 1.25, `x-fast` 1.5, or a percentage: one with no sign is the rate
  itself (`150%` is 1.5), and a signed one changes the rate by that much
  (`+10%` is 1.1, `-10%` is 0.9). A rate that comes to 0 or less is ignored.
  A sentence is spoken at the run's `pace` multiplied by the rate around its
  first word.
- `<sub alias="...">`: the alias is spoken in place of the content.

The other settings of `<prosody>`, `<voice>`, `<lang>`, `<emphasis>`,
`<say-as>` and `<phoneme>` are carried on the readings as `<DRT-...>` tags,
such as `<DRT-LANG:se>`, which `speech.tts` ignores.
`speech.normalize` writes the readings it expands without these tags, so a
break or rate that falls on a word it expands is lost.

## Supported Languages

The languages a pipeline speaks are those of its voice model, and
`language` and `speaker` pick among its ids. `speech.tts` takes no alphabet:
the voice model carries the alphabet it reads, and characters outside it are
dropped before synthesis.

## Audio Output

`speech.tts` gives a WAV file for each sentence, and for each SSML pause.
`-o` writes each value the pipeline gives to the file, replacing what it
held, so for text of several sentences the file holds the last:

```bash
divvun-runtime run -o output.wav -p bundle.drb "text to speak"
```

An application that embeds the runtime gets each value as the pipeline gives
it (see [Embedding](../embedding/index.md)).
