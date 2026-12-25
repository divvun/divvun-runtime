# The speech module

The text-to-speech commands of the `speech` module: `phon` and `normalize`,
which give the cohorts of a CG-3 stream (`cg3.stream`) the forms they are to
be spoken as, and `tts`, which synthesises a sentence as audio, honouring the
markers `cg3.sentences` makes from the `<DRT-…>` tags of SSML input. The
module is in builds with `mod-speech`.

## speech.phon

> [spec:drt:sem:speech.phon]
> Running `speech.phon` on a CG-3 stream outputs the stream with a phonetic
> form for each cohort it can give one. Only the cohort's first kept reading
> is used: its text, the value of its first `"…"phon` tag, else of its first
> `"<…>"` tag, else the cohort's word form, is looked up in the reading's
> transducer (`speech.phon.models`). When the lookup gives results, the
> cohort is written as its `"<form>"` line and that reading alone, at depth
> 1: its quoted base form, then its tags in order without any `"…"phon` tag,
> then `"r"phon`, `r` the first result with its flag diacritics dropped; its
> other readings and its subreadings are dropped. A cohort the lookup gives
> nothing for, or with no kept reading, is written as it came. Blanks are
> written as `:` lines and stream commands and text lines as they came; a
> reading line that does not parse is dropped. (What a word-form line that
> does not parse does is not settled here: see `cg3.parse-advances`.)

> [spec:drt:def:speech.phon.models]
> `speech.phon` has two arguments, both required: `model`, the transducer
> from a reading's text to its phonetic form, and `tag_models`, a map from
> tags to transducers to use in place of `model` for readings with that tag,
> a reading using the first entry, in the map's order, whose tag it has. An
> empty map is allowed. Each names an optimized-lookup HFST transducer in the
> bundle's assets.

> [spec:drt:req:speech.phon.models-errors]
> Building `speech.phon` MUST fail when `model` is missing or not a string,
> with an error located at `/args/model`; when `tag_models` is missing or
> not a map, with one located at `/args/tag_models`; when any of the
> transducers cannot be read, as `bundle.assets.read` says it fails; and
> when one is not an optimized-lookup transducer, with an error that names
> its file.

## speech.normalize

> [spec:drt:sem:speech.normalize+1]
> Running `speech.normalize` on a CG-3 stream outputs the stream with the
> readings that need another form to be spoken expanded. For each cohort it
> tries its kept depth-1 readings in order and uses the first that gives a
> result: one with a tag that `normalizers` has a transducer for is
> expanded (`speech.normalize.expansion`), and one without such a tag but
> with compound parts under it is regenerated from its own base form the
> same way, without the fallback to the last expansion. The cohort is then
> written as its `"<form>"` line, the result as
> `"base" tags "phon"phon "old"oldlemma` at the reading's depth, and one line
> for each direct compound part of the reading, with its own base form, its
> regeneration tags, the result's `phon` and its base form as `oldlemma`,
> each line's tags followed by the `<DRT-…>` tags of the reading it comes
> from (`speech.normalize.drt-tags`); every other reading is dropped. The result's `phon` is preceded by the
> forms of its compound parts, deeper parts first, each part's form being
> its expansion when it has a normalizer tag and expands, and its text
> otherwise. A cohort with no result is written as it came; other lines are
> written as `speech.phon` writes them. `normalizers` (a map from tags to
> transducers), `generator` and `analyzer` are required arguments, each an
> optimized-lookup HFST transducer in the bundle's assets.

> [spec:drt:req:speech.normalize.drt-tags]
> `speech.normalize` MUST write, after the tags of each line it writes for an
> expanded or regenerated reading, the `<DRT-…>` tags of the reading that
> line comes from, in their order: the result's line those of the depth-1
> reading, and each compound part's line its own. An expansion is a single
> cohort, so an SSML break before or after the word it expands, and its
> prosody and other settings, reach `cg3.sentences` on that cohort as they
> would have on the word.

> [spec:drt:req:speech.normalize.expansion+1]
> Expanding a reading MUST look up its text, the value of its first
> `"…"phon` tag, else of its first `"<…>"` tag, else its base form for a
> compound part and the cohort's word form otherwise, in the transducer of
> each `normalizers` entry whose tag the reading has, in map order, and
> again with `.` added when that gives nothing, until one gives something:
> in Northern Sámi `25` has the tags of a time and of a number, and is only
> a number. With none giving anything the reading is not expanded. Its
> regeneration tags MUST be its
> tags, in order, up to the first that starts with `#` or contains
> `SELECT:`, `MAP:`, `SETPARENT:` or `Cmp`, leaving out those that start
> with `"` or contain `@`, `<` or `/`, joined with `+`, and with `+ABBR`,
> `+Cmpnd`, `+Err/Orth` and `+T` for each normalizer tag `T` taken out. For
> each expansion `e`, in order, the forms `generator` gives for `e+tags` and
> then for `base+tags` MUST each be analysed with `analyzer`, and the first
> whose analysis has no `+Cmp` and holds the regeneration tags (as a
> substring, with `+` read as a space) becomes the reading's `phon`, with
> `e` as its base form, the regeneration tags as its tags, and the old base
> form as its `oldlemma`. When `generator` gives nothing for either, `e`
> itself is analysed so, and becomes the `phon` on a match or when
> `analyzer` gives it no analysis at all. When no expansion succeeds, the last one MUST be used
> as both base form and `phon`.

> [spec:drt:req:speech.stream-blanks]
> `speech.phon` and `speech.normalize` MUST keep their input stream's blank
> lines and add none: a cohort they leave unchanged is written as it came.

## speech.tts

> [spec:drt:sem:speech.tts]
> Running `speech.tts` on a string synthesises it with the voice model and
> the vocoder, as the speaker and in the language their ids pick, and
> outputs a WAV file of one channel of 32-bit float samples at the
> synthesiser's 22050 Hz, or, with `raw_audio: true`, that audio itself.
> With `word_timings: true` the audio carries each word synthesised with the
> half-open range of samples it takes, which a WAV file leaves out. Runs of
> one command share its synthesiser and take turns with it. An input that is
> not a string fails the run.

> [spec:drt:req:speech.tts.recover]
> A panic while synthesising one input MUST fail only that input: the next
> input MUST be synthesised as if the panic had not happened.

> [spec:drt:def:speech.tts.args+1]
> `speech.tts` takes `voice_model` and `vocoder_model`, the bundle assets
> holding the two models, which are memory-mapped; `speaker` and
> `language`, whole-number ids; and `config`, any JSON, such as the model's
> voices, which nothing reads. The configuration a run is given under the command's
> id may set `speaker` and `language` (whole numbers, overriding the
> arguments), `pace` (the speaking rate, 1 by default, higher being faster),
> and `raw_audio` and `word_timings` (booleans, off by default); a value of
> another type counts as not set.

> [spec:drt:req:speech.tts-config]
> `speech.tts` MUST NOT require its `config` argument, which it never reads:
> the generated TypeScript type MUST declare `config` optional and document
> it as unused, a pipeline that leaves it out MUST load, and an existing
> pipeline that passes it MUST keep loading and synthesising as before.

> [spec:drt:req:speech.tts.args-errors]
> Building `speech.tts` MUST fail when `voice_model` or `vocoder_model` is
> missing or not a string, or `speaker` or `language` is missing or not a
> whole number, with an error (`Missing <name>`) located at `/args/<name>`.
> It MUST fail when a model cannot be memory-mapped, as `bundle.assets.read`
> says `Context::memory_map_file` fails, and a model of a bundle held in
> memory never can be, failing with an error that names the file
> (`speech models load only from a bundle on the file system, not one held in
> memory`). And it MUST fail when the two models do not load as a voice and
> a vocoder.

> [spec:drt:req:speech.tts.ssml]
> `speech.tts` MUST honour the markers `cg3.sentences` makes from SSML's
> `<DRT-…>` tags. An input that is exactly U+001F, `BREAK:ms`, U+001F, with
> `ms` a whole number, MUST give `ms` milliseconds of silence, 22050 × `ms`
> / 1000 zero samples rounded down, without synthesising anything. An input
> that starts with U+001F, `OPTS:` and `key=value` pairs separated by `;`,
> then U+001F MUST have that prefix taken off before it is spoken, and a
> `pace` in it MUST apply to that input alone. (How it combines with the
> run's `pace` is not settled here: see `speech.tts-pace`.) The prefix's
> other keys (`prosody-rate`, `voice-gender`, `emphasis`, …) are ignored, a
> `pace` that is not a number leaves the run's, and a prefix with no closing
> U+001F is spoken as part of the text.

> [spec:drt:req:speech.tts.ssml.breaks-only]
> An SSML document with `<break>`s but no text that `hfst.tokenize` gives a
> cohort for MUST, through `hfst.tokenize`, `cg3.sentences` and `speech.tts`,
> give one audio value: silence as long as its breaks' pauses added up, at
> the sample rate the voice speaks at, 22050 samples a second. A document
> with neither text nor a pause, or whose pauses add up to 0, gives no value.

> [spec:drt:req:speech.tts-pace]
> An SSML rate (the `pace` of an `OPTS` marker) MUST multiply the pace the
> run is configured with, as `cg3.sentences` defines it, and MUST NOT
> replace it.
