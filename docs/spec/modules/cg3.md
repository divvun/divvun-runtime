# The cg3 module

The CG-3 stream format, the parser the runtime's commands read it with, and
the commands of the `cg3` module: `vislcg3`, which runs a Constraint
Grammar, `mwesplit`, `streamcmd`, `sentences` and `to_json`. The module is
in builds with `mod-cg3`.

## The CG-3 stream

> [spec:drt:def:cg3.stream]
> A *CG-3 stream* is text in lines, each told apart by how it starts. A
> *word-form line* starts with `"` and holds a cohort's word form as
> `"<form>"`. A *reading line* starts with a tab, and one more for each
> level of subreading. A *removed reading* is a reading line behind a `;`,
> as `vislcg3 --trace` keeps a reading a rule removed. A *stream command* is
> a line that starts with `<STREAMCMD:` and ends with `>`, such as
> `<STREAMCMD:FLUSH>`. A *blank* is a line that starts with `:`, the text
> after it still escaped as the stream writes it, so that a newline is
> `\n`. Any other line is *text*, which is not part of the stream. An empty
> line carries nothing, and is skipped wherever it comes.

> [spec:drt:def:cg3.stream.blocks]
> `Output` wraps a CG-3 stream, borrowed or owned, and parses nothing until
> it is read. Reading it gives `Block`s: a `Cohort`, a word form and its
> readings; an `Escaped` blank, the text after its `:`; a `StreamCmd`, the
> whole line; and `Text`, the whole line. A `Cohort`'s `word_form` is the
> text between the `"<` and the `>"` of its line, and its `readings` are
> every reading line that came after it, removed ones included, in stream
> order; `kept` gives the ones not removed, which is what a command
> analysing the stream means by a cohort's readings. A `Reading` has its
> `raw_line`, the line after its tabs; its `base_form`, without its quotes;
> its `tags`, in order; its `depth`, 1 for a reading and 2 and up for its
> subreadings; and whether it was `removed`.

> [spec:drt:req:cg3.stream.text]
> A command that writes text into a CG-3 stream MUST write it so that the
> commands after it, and `vislcg3`, keep it and it can be read back whole. In
> a word form and in a blank, `\\` stands for `\`, and for a character that
> `vislcg3` or a reader of lines ends a line at, or a C program its input, a
> `\` and a letter: `\n` a newline, `\r` a carriage return, `\0` a NUL,
> `\v` and `\f` U+000B and U+000C, and `\L` and `\P` U+2028 and U+2029. In
> a blank `\[`, `\]` and `\:` stand for `[`, `]` and `:`, which bare are
> read as `divvun.suggest.blank-lines` says. A command that passes a word
> form or a blank on MUST pass it on as it came, and one that needs the text
> it stands for, as `divvun.cgspell` and `divvun.suggest` do, MUST read it
> so. In a word form, which other tools write as well, any other `\` is
> itself. A grammar reads any run of whitespace in a word form as one space,
> as `vislcg3` does, but `cg3.vislcg3` and `cg3.mwesplit` MUST give each word
> form, and the word forms and blanks one is split into, with the whitespace
> it came with. What speaks a word form, `speech.phon` and
> `cg3.sentences`, MUST take it as a grammar reads it.

> [spec:drt:syn:cg3.stream.reading+1]
> A word-form line is well-formed when it holds a `>"` that whitespace or
> the end of the line follows, as `vislcg3` reads it, and the first such
> comes after its first `"<`. A reading line whose only tabs are the ones it
> starts with is well-formed when it comes after a word-form line and the
> text after those tabs starts with a quoted base form, a token that starts
> and ends with `"`; its depth is the number of those tabs. That text splits
> into tokens at whitespace, except that a token starting with `"` runs to
> the next `"` and then on to the next whitespace, so that a quoted tag such
> as `"form"phon` is one token, spaces inside its quotes and all. The first
> token is the base form and the rest are the tags. (How a reading line with
> a tab after the ones it starts with reads is not settled here: see
> `cg3.reading-depth`.)

> [spec:drt:req:cg3.reading-depth]
> A reading's depth MUST be the number of tabs that begin its line, and its
> base form the quoted string that follows them, whatever tabs come later in
> the line.

> [spec:drt:req:cg3.phon-tag]
> A reading's phonological form is the text of a `"…"phon` tag between its
> quotes. A tag that ends in `"phon` but is too short to hold that text MUST
> be passed over, never read by a slice that panics: both `cg3.sentences`
> and `speech.phon` read these tags.

> [spec:drt:req:cg3.stream.iter+2]
> `Output::iter` MUST give the stream's blocks in stream order, except that
> a cohort is kept whole: it is given once the next word-form line, or the
> end of the stream, is reached, and a blank, stream command or text line
> met while it is open is given after it, a reading line after such a line
> still joining it. A reading line that is not well-formed MUST give
> `ParseError::InvalidReading` with the line as it came, its tabs and a
> removed reading's `;` included, when it is met, even while a cohort is
> open, after which the next line is read. A word-form line with no `"<`, or
> no `>"` that whitespace or the end of the line follows, MUST give
> `ParseError::InvalidLine` with the line. (What reading does after an
> `InvalidLine`, and with a word-form line whose first such `>"` comes before
> its `"<`, is not settled here: see `cg3.parse-advances`.)

> [spec:drt:req:cg3.parse-advances]
> Reading a CG-3 stream with `Output::iter` MUST make progress on every
> line: each block or error it gives consumes the lines it was read from, so
> a line the parser cannot read, such as a `"` line with no `"<...>"` in it
> or one whose first `>"` comes before its `"<`, gives one `ParseError`, and
> the next call reads the line after it. Reading MUST end for every input,
> and MUST NOT panic on any. A caller that skips errors, as
> `divvun.blanktag`, `divvun.suggest`, the `speech` commands and
> `cg3.sentences` do, therefore sees every block of the stream that parses,
> and reaches its end.

> [spec:drt:req:cg3.stream.display+1]
> Writing an `Output` out MUST write each block it reads as lines, each
> ending in a newline: a cohort as `"<form>"` and then each of its readings,
> removed ones included, as `;` for a removed one, a tab for each level of
> depth, the quoted base form, and a space and each tag in turn; a blank as
> `:` and its text; and a stream command or text line as it was. A stream
> already written that way, with nothing after a word form's `>"`, MUST
> come back unchanged, `--trace` output included. A line that does not parse
> MUST be written as it came, where `iter` gives its error
> (`cg3.stream.display-total`).

> [spec:drt:req:cg3.stream.display-total]
> Displaying a CG-3 stream MUST NOT fail: a line it cannot read is written
> back as it came.

## vislcg3

> [spec:drt:sem:cg3.vislcg3]
> Running `cg3.vislcg3` on a CG-3 stream runs the command's Constraint
> Grammar over it, as `vislcg3` does with CG input and output, and gives the
> stream as the grammar's rules leave it. Each input is run by a fresh
> applicator over the loaded grammar, so that no run sees what another left
> behind, and the command runs its inputs one at a time, on a worker of its
> own. When the engine fails on an input, or what it writes is not
> UTF-8, the command gives an empty string for that input and logs why,
> rather than failing it. Its `kind` is `cg3`, and a value that is not a
> string fails.

> [spec:drt:req:cg3.vislcg3.abandoned]
> Once an input is cancelled, or whoever ran it has gone, `cg3.vislcg3` MUST
> read no further line of its stream, so that it runs only the sentences it
> has already read, and MUST NOT start on one that has not been started
> (`module.worker.abandoned`). An input that is waited for gives what it
> would if no other had been cancelled.

> [spec:drt:req:cg3.vislcg3.model+1]
> `cg3.vislcg3` MUST take a `model_path` argument, the path of a grammar
> among the bundle's assets, textual or compiled, a compiled one being told
> apart by its starting with `CG3B`. It MUST load the grammar while the
> command is built, so that a missing `model_path`, or a grammar that does
> not load, fails building the command with an error located at
> `/args/model_path`, and a file that cannot be read fails it with an error
> naming the file. A load error MUST say what is wrong: every tag pattern
> that would not compile, with its text and why; else the number of parse
> errors, with the lines they are on quoted; else the engine's own error.
> Commands built over the same grammar share it as `cg3.vislcg3.cache`
> says.

> [spec:drt:req:cg3.vislcg3.include+1]
> A textual grammar's `INCLUDE` MUST be read from the bundle's own assets,
> through the bundle's `Context`, so that it reads alike from a bundle in a
> directory, in an archive file and in memory. The name it gives MUST be found
> relative to the directory of the grammar that includes it, among the assets,
> and the includes of an included grammar relative to that grammar. A name that
> is absolute, starts with `~` or `@`, or reaches out of the assets MUST be
> refused before anything is read, and the grammar MUST then fail to load with
> an error naming the include as the grammar writes it. Loading a grammar MUST
> read nothing but the bundle's assets: no other file of the host's, and
> nothing found through the working directory. A dev pipeline's grammar at an
> `@` path finds its includes relative to it in the same way, and they may
> reach no further out than it does.

> [spec:drt:req:cg3.vislcg3.external]
> A grammar loaded from a bundle MUST NOT start a process, at load or in any
> run. A grammar, textual or compiled, that holds an `EXTERNAL` rule, in its
> own text or in a file it includes, MUST be refused at load, so that building
> `cg3.vislcg3` over it fails, with an error naming the rule's line, the file
> it is written in when the grammar is textual, and the command it would run.

> [spec:drt:req:cg3.vislcg3.cache]
> Every command built over the same grammar MUST share one loaded grammar for
> as long as any of them holds it, cached process-wide by the identity of the
> grammar's file, as `hfst.tokenize` caches its tokenizer, and of every file
> its includes read. A command built after any of those files has changed, or
> gone, MUST load the grammar again, and the commands built before it keep
> the grammar they hold.

> [spec:drt:req:cg3.vislcg3.trace]
> `cg3.vislcg3`'s optional `config` argument is a `Vislcg3Config`, read
> once, when the command is built; a value that does not read as one MUST
> fail building the command with an error located at `/args/config`. With
> its `trace` true, every run MUST trace, as `vislcg3 --trace` does: each
> reading carries a tag for each rule that touched it, such as `SELECT:12`
> for a rule on line 12, and a reading a rule removed stays in the output
> behind a `;`. Without the argument, runs do not trace. The configuration
> a pipeline handle is created with plays no part.

> [spec:drt:req:cg3.vislcg3-config]
> `cg3.vislcg3`'s `config` argument MUST read as a `Vislcg3Config` from
> `{}` and from an object holding any subset of its fields, each field left
> out taking its default, `trace` being false. The TypeScript API MUST
> declare each field of the `Vislcg3Config` interface optional to match.

## mwesplit

> [spec:drt:sem:cg3.mwesplit]
> Running `cg3.mwesplit`, which takes no arguments, on a CG-3 stream splits
> its multi-word cohorts, as `cg-mwesplit` does, and gives the stream: a
> cohort whose readings carry wordform tags (`"<form>"`) for its component
> words becomes a cohort for each of them. The command runs its inputs one
> at a time, on a worker of its own, each caller getting the output of its
> own input. When the splitter fails on an input, or what it writes
> is not UTF-8, the command gives an empty string for that input and logs
> why. Its `kind` is `cg3`.

## streamcmd

> [spec:drt:sem:cg3.streamcmd]
> Running `cg3.streamcmd` on a CG-3 stream puts a stream command line in
> front of it, for a `vislcg3` after it to act on. Its one argument, `key`,
> a string it cannot do without, is the stream command's name, such as
> `FLUSH`. For any key but `SETVAR` and `REMVAR` the line is
> `<STREAMCMD:key>`, and the command gives that line, a newline, and its
> input. Its `kind` is `cg3`.

> [spec:drt:req:cg3.streamcmd.vars]
> For `SETVAR` and `REMVAR`, `cg3.streamcmd` MUST take the line's value from
> its entry in the configuration the pipeline handle was created with, and
> give `<STREAMCMD:key:value>`, a newline, and its input. A string, number
> or boolean MUST be the value as it is, a string without its quotes; an
> array the JSON of each of its items, joined with `,`; and an object its
> entries in the order the configuration gives them, joined with `,`, each
> `name=value` for a string, number or boolean, `name=[...]` holding the
> JSON of an array's items joined with `,`, and the bare `name` for `null`
> or an object. With no entry, or an empty array or object, the command
> MUST give its input unchanged.

## to_json

> [spec:drt:req:cg3.to-json]
> Running `cg3.to_json`, which takes no arguments, on a CG-3 stream MUST
> give a JSON array with an entry for each word-form line, reading line,
> blank, `<STREAMCMD:FLUSH>` line and removed reading of the stream, in
> stream order, so that an ordinary stream gives an entry for each of its
> cohorts' word-form lines and each of their readings, not `[]`. Each entry
> MUST cover exactly one line, never running on into the next, and MUST be
> an array of nine items, each a string, or `null` where that part is not
> on the line: the match and the whole line, which are the same text; the
> word form of a word-form line, between its `"<` and `>"`; the tabs, the
> quoted base form, and the tags, with the whitespace before them, of a
> reading line; the text after a blank's `:`; the `<STREAMCMD:FLUSH>` of a
> flush line; and a removed reading, its `;` included. Text and other
> stream command lines give no entry.

## sentences

> [spec:drt:sem:cg3.sentences+1]
> Running `cg3.sentences` on a CG-3 stream gives each of its sentences as a
> value of its own, so that a command after it, such as `speech.tts`, runs
> once for each; the command is registered as returning `[string]`. A
> sentence is the text of its cohorts joined with single spaces, blanks,
> stream commands and text lines playing no part in it, and it ends after a
> cohort whose word form is `.`, `!` or `?` and which has a kept reading
> tagged `CLB`; what follows the last such cohort is a sentence too. Among
> the sentences come the pause markers of `cg3.sentences.drt` and
> `cg3.sentences.break-line`, each a value of its own. A stream with no
> cohorts gives no values but those of its `<DRT-BREAK:ms>` lines. A reading
> line that does not parse is skipped. (What a word-form line that does not
> parse does to the command is not settled here: see `cg3.parse-advances`.)

> [spec:drt:req:cg3.sentences.mode+1]
> `cg3.sentences`'s `mode` argument MUST choose the text a cohort gives:
> `"surface"` its word form, and `"phonological"` the text of the first
> `"…"phon` tag of its first kept reading (`cg3.phon-tag`), as `speech.phon`
> and `speech.normalize` write it (`"text"phon`), falling back to its word
> form when it has none. A `mode` that is missing, not a string, or neither of
> these MUST mean `"surface"`.

> [spec:drt:req:cg3.sentences-mode-optional]
> `cg3.sentences`' `mode` argument MUST be optional, in its declaration and in
> the TypeScript API, since the command defaults it.

> [spec:drt:req:cg3.sentences.drt+2]
> `cg3.sentences` MUST carry the `<DRT-...>` tags `hfst.tokenize` puts on
> SSML input through to `speech.tts`. A cohort with a kept reading tagged
> `<DRT-BREAK-AFTER:ms>`, `ms` a whole number, MUST end its sentence,
> whatever its word form, and be followed by a value of its own, `BREAK:ms`
> between two U+001F characters. A cohort with a kept reading tagged
> `<DRT-BREAK-BEFORE:ms>` MUST end the sentence before it, if one has begun,
> and be preceded by such a value of its own. A sentence whose first cohort's
> kept readings carry `<DRT-NAME:value>` tags other than these two MUST
> start with `OPTS:` and their settings between two U+001F characters: each
> `name=value`, joined with `;`, the name in lower case and the value
> percent-decoded, the first reading's value winning when two give one name,
> sorted by name; and in front of them `pace=` and a multiplier of the
> synthesizer's pace when there is a `prosody-rate` it understands
> (`cg3.sentences.rate`). A sentence whose first cohort has none of these
> tags has no such prefix.

> [spec:drt:req:cg3.sentences.rate]
> `cg3.sentences` MUST read a `prosody-rate` as a multiplier of the
> synthesizer's pace: `x-slow` 0.5, `slow` 0.75, `medium` and `default` 1,
> `fast` 1.25 and `x-fast` 1.5; a percentage with no sign, `N%`, as N/100,
> so that `200%` is 2; and a signed one, `+N%` or `-N%`, as a change of N
> percent from the pace, 1 + N/100 or 1 − N/100, so that `+10%` is 1.1 and
> `-10%` is 0.9. A rate whose multiplier is not a finite number above 0, such
> as `0%` or `-100%`, and any other rate, give no `pace`.

> [spec:drt:req:cg3.sentences.break-line]
> A line of the stream that is `<DRT-BREAK:ms>`, `ms` a whole number, which
> `hfst.tokenize` gives for SSML breaks that have no cohort to go on, MUST
> end the sentence before it, if one has begun, and give a value of its own,
> `BREAK:ms` between two U+001F characters: the pause marker that follows a
> cohort tagged `<DRT-BREAK-AFTER:ms>`.
