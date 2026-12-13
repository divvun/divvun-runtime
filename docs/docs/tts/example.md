+++
order 1
+++

# Complete TTS Example

Full text-to-speech pipeline from text to audio.

## Pipeline

```typescript
import { Command, StringEntry } from './.divvun-rt/mod.ts';
import * as hfst from './.divvun-rt/hfst.ts';
import * as cg3 from './.divvun-rt/cg3.ts';
import * as speech from './.divvun-rt/speech.ts';

export default function tts(entry: StringEntry): Command {
    // Tokenize
    let x = hfst.tokenize(entry, {
        model_path: "tokeniser.pmhfst"
    });

    // Apply grammar rules
    x = cg3.vislcg3(x, {
        model_path: "disambiguator.bin"
    });

    // Normalize for speech
    x = speech.normalize(x, {
        normalizers: {
            "Sem/Plc": "place-norm.hfst",
            "Sem/Obj": "obj-norm.hfst"
        },
        generator: "generator.hfst",
        analyzer: "analyzer.hfst"
    });

    // Add phonology
    x = speech.phon(x, {
        model: "phon.hfst",
        tag_models: {
            "Prop": "phon-prop.hfst"
        }
    });

    // Extract sentences
    let sentences = cg3.sentences(x, {
        mode: "phonological"
    });

    // Synthesize each sentence
    return speech.tts("tts-cmd", sentences, {
        voice_model: "voice.pte",
        vocoder_model: "vocoder.pte",
        speaker: 0,
        language: 0
    });
}
```

## Assets Structure

```
assets/
├── tokeniser.pmhfst
├── disambiguator.bin
├── place-norm.hfst
├── obj-norm.hfst
├── generator.hfst
├── analyzer.hfst
├── phon.hfst
├── phon-prop.hfst
├── voice.pte
└── vocoder.pte
```

## Running

Generate audio file:

```bash
divvun-runtime run -o output.wav -p ./pipeline.ts "Text to synthesize"
```

Play audio:

```bash
afplay output.wav  # macOS
aplay output.wav   # Linux
```

## Configuration

Override speaker at runtime, under the id the pipeline gives `speech.tts`:

```bash
divvun-runtime run -c 'tts-cmd={"speaker":1}' -o output.wav -p bundle.drb "text"
```

The same object can set `language`, `pace` (1 by default, higher being
faster), `raw_audio` and `word_timings`.

## Testing

Test individual stages:

```typescript
// Test normalization only
export function normalize_dev(entry: StringEntry): Command {
    let x = hfst.tokenize(entry, {
        model_path: "tokeniser.pmhfst"
    });
    x = speech.normalize(x, {
        normalizers: { "Sem/Plc": "place-norm.hfst" },
        generator: "generator.hfst",
        analyzer: "analyzer.hfst"
    });
    return cg3.to_json(x);  // Output as JSON to inspect
}

// Test phonology
export function phon_dev(entry: StringEntry): Command {
    let x = hfst.tokenize(entry, {
        model_path: "tokeniser.pmhfst"
    });
    x = speech.phon(x, {
        model: "phon.hfst",
        tag_models: {}
    });
    return cg3.to_json(x);
}
```

Run dev pipelines:

```bash
divvun-runtime run --pipeline normalize_dev -p ./pipeline.ts "Dr. Smith visited 123 Main St."
divvun-runtime run --pipeline phon_dev -p ./pipeline.ts "hello world"
```

## Common Issues

### Missing speech module

`.divvun-rt/speech.ts` does not exist, so the pipeline cannot import it.

**Solution**: The CLI was built without `mod-speech`. Use a release binary or
`./x build`, or build with all modules, then regenerate the bindings:
```bash
cargo build -p divvun-runtime-cli --release --features divvun-runtime/all-mods
divvun-runtime sync
```

### Characters Missing from the Audio

Audio leaves out sounds, or sounds incorrect.

**Cause**: `speech.tts` takes no alphabet. The voice model carries the
alphabet it reads, and characters outside it are dropped before synthesis.

**Solution**: Check that the text reaching `speech.tts` is written in the
voice model's alphabet. With `mode: "phonological"` that text is the
`"..."phon` forms `speech.phon` and `speech.normalize` write, which the dev
pipelines above show.

### Incomplete Normalization

Numbers or abbreviations not converted.

**Solution**: Add normalizer models for missing tags:
```typescript
normalizers: {
    "Sem/Plc": "place-norm.hfst",
    "Sem/Obj": "obj-norm.hfst",
    "Sem/Date": "date-norm.hfst"
}
```
