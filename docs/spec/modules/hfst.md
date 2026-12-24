# The hfst module

`hfst.tokenize`, which tokenizes and analyses text with an HFST pmatch
tokenizer into a CG-3 stream, reading SSML in builds that have `mod-ssml`,
and the lookup the `speech` and `divvun` modules share. The module is in
builds with `mod-hfst`.

> [spec:drt:sem:hfst.tokenize+1]
> Running `hfst.tokenize` on a string tokenizes and analyses it with the
> command's pmatch tokenizer and gives a string: a CG-3 stream in the format
> of `hfst-tokenize --giella-cg`, with a cohort for each token holding every
> analysis the tokenizer gives it, each with its weight, duplicates left
> out, and no limit on the number of weight classes. The input is matched a
> code point at a time, not split into the tokenizer's multi-character
> symbols, and a line at a time, each with the newline that ends it. What
> lies between tokens is a blank, and the tokens and blanks of a stream hold
> the whole of the input, written as `cg3.stream.text` says. A NUL is a blank
> of its own with a `<STREAMCMD:FLUSH>` line after it. The command's
> `kind` is `cg3`. A built command tokenizes its inputs one at a time, on a
> worker of its own, keeping a single tokenizer run state across all of
> them. A value that is not a string fails.

> [spec:drt:req:hfst.tokenize.abandoned]
> Once an input is cancelled, or whoever ran it has gone, `hfst.tokenize`
> MUST tokenize no line of it after the one it is on, and MUST NOT start on an
> input that has not been started (`module.worker.abandoned`). An input that
> is waited for gives what it would if no other had been cancelled.

> [spec:drt:req:hfst.tokenize.max-word-length]
> `hfst.tokenize` MUST leave each run of more than `max_word_length`
> characters without whitespace untokenized: it is a blank, whole and
> written as `cg3.stream.text` says, with a `<STREAMCMD:FLUSH>` line after it,
> so that it stays in a report's text and no error covers it, and the text on
> either side is tokenized as it is beside whitespace. A character is a code
> point, so that a combining mark counts as one, as the tokenizer takes a step
> for each. A run of `max_word_length` characters or fewer is tokenized as it
> would be without the limit. `max_word_length` is an optional argument, 250
> when it is left out, and one that is not a whole number above 0 MUST fail
> building the command with an error located at `/args/max_word_length`. The
> limit is there because the time a tokenizer takes can grow with the cube of
> a word's length: Greenlandic's takes 0.7 s for 250 letters and 5 s for 500.

> [spec:drt:req:hfst.tokenize.model+3]
> `hfst.tokenize` MUST take an argument `model_path`, the path of a pmatch
> tokenizer archive (`.pmhfst`) among the bundle's assets, in HFST's optimized
> lookup or as a DHFST tokenizer, whichever its first bytes say, and MUST load
> the tokenizer while the command is built, off the pipeline's async threads, so
> that a file that cannot be read or does not load as a tokenizer fails
> building the command with an error naming the file, rather than failing
> its inputs. A missing `model_path` MUST fail building it with an error
> located at `/args/model_path`. Every command built over the same file
> MUST share one loaded tokenizer for as long as any of them holds it:
> loaded tokenizers are cached process-wide by the file's identity, and two
> commands built at once over one file load it once. A loaded tokenizer MUST
> read its tables, nearly all of the archive, where they lie, in a memory map
> of the file or in the bundle held in memory, and take memory of its own only
> for what it builds from its alphabet.

> [spec:drt:req:hfst.tokenize.ssml+1]
> In a build with `mod-ssml`, `hfst.tokenize` MUST read input that starts
> with `<speak`, after any whitespace, as an SSML document, and fail on one
> that does not parse. It MUST tokenize each run of text in the document on
> its own, trimmed, skipping runs that are empty once trimmed, and give the
> runs' CG-3 streams one after another as one string.

> [spec:drt:req:hfst.tokenize.ssml.tags]
> `hfst.tokenize` MUST tag every reading line (a line starting with a tab)
> of an SSML document's run with the settings of the elements around the
> run, the innermost setting of each winning, as ` <DRT-NAME:value>` tags
> after the reading's own, in this order: `PROSODY-RATE`, `PROSODY-PITCH`,
> `PROSODY-VOLUME`, `PROSODY-RANGE`, `PROSODY-CONTOUR` and
> `PROSODY-DURATION` from `<prosody>`; `VOICE-NAME`, its names joined with
> `,`, `VOICE-GENDER`, `VOICE-AGE`, `VOICE-VARIANT` and `VOICE-LANG`, its
> languages joined with `,`, from `<voice>`; `LANG` from `<lang>`;
> `EMPHASIS` from `<emphasis>`'s `level`; `SAY-AS`, `SAY-AS-FORMAT` and
> `SAY-AS-DETAIL` from `<say-as>`'s `interpret-as`, `format` and `detail`;
> and `PHONEME-PH` and `PHONEME-ALPHABET` from `<phoneme>`.

> [spec:drt:req:hfst.tokenize.ssml.escape]
> A `<DRT-NAME:value>` tag's value MUST be written with each space, tab, CR,
> LF, `<`, `>`, `;`, `=`, `%` and U+001F in it as `%` and two upper-case hex
> digits, and every other character as it is.

> [spec:drt:req:hfst.tokenize.ssml.sub]
> A `<sub>` in an SSML document MUST be tokenized as its `alias`, under the
> settings around the `<sub>`, in place of its content.

> [spec:drt:req:hfst.tokenize.ssml.break]
> `hfst.tokenize` MUST read an SSML `<break>` as a pause of the milliseconds
> its `time` gives, else of its `strength` (`none` 0, `x-weak` 100, `weak`
> 250, `medium` 500, `strong` 1000, `x-strong` 1500), else of 500. The
> pauses of the breaks between one run of text, or `<sub>` alias, and the
> next add up, and MUST be put on every reading of the last cohort of the
> earlier run as ` <DRT-BREAK-AFTER:ms>`, after its other tags; the pauses
> after the last run go on the last run's last cohort. `cg3.sentences`
> turns the tag into a pause for `speech.tts`.

> [spec:drt:req:hfst.tokenize.ssml.leading-break]
> A `<break>` with no text before it MUST still give its pause: the first
> cohort after it MUST carry `<DRT-BREAK-BEFORE:ms>`, and `cg3.sentences` and
> `speech.tts` MUST pause for that long before speaking it. No `<break>` MAY be
> dropped or moved after the text that follows it.

> [spec:drt:req:hfst.tokenize.ssml.breaks-only]
> When no run of an SSML document gives a cohort, so that no cohort can carry
> the pauses of its `<break>`s, `hfst.tokenize` MUST give them, added up, on a
> line of their own at the end of the stream, `<DRT-BREAK:ms>`, unless they
> add up to 0. A document with neither text nor a pause gives an empty
> stream.

> [spec:drt:req:hfst.lookup]
> The commands that look words up in an HFST transducer, `speech.phon`,
> `speech.normalize`, `divvun.suggest` and `divvun.blanktag`, MUST load it
> with the module's `load_lookup`: from the bundle's assets, memory-mapped,
> as an optimized-lookup transducer, weighted or not, failing with an error
> that names the file when it cannot be read or opened, or holds a
> transducer of another kind. Commands over the same file MUST share one
> loaded transducer for as long as any of them holds it, cached process-wide
> by the file's identity. A lookup (`lookup_tags`) MUST obey the
> transducer's flag diacritics, with no limit on the number of results and
> HFST's time cutoff of 10 seconds, and give each result as the output
> symbols of its path joined in order: either every one that is not a flag
> diacritic, or the flag diacritics alone. A lookup that fails gives no
> results.
