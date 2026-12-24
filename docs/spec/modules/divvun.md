# The divvun module

The spell and grammar checking commands of the `divvun` module, each of
which reads a CG-3 stream (`cg3.stream`): `blanktag`, which tags cohorts with
the whitespace around them, `cgspell`, which gives unknown words the
speller's suggestions, and `suggest`, which turns a grammar's error tags into
a report of errors with their messages and corrections. The module is in
builds with `mod-divvun`.

## divvun.blanktag

> [spec:drt:sem:divvun.blanktag+1]
> Running `divvun.blanktag` on a CG-3 stream outputs the stream with each
> cohort's readings tagged with what the whitespace analyser makes of the
> blanks around the cohort. For each cohort it looks up one string: the
> blanks before it and any text lines among them, run together, each blank
> as `hfst-tokenize` writes it after its `:`, which the analysers are made
> for: a newline as `\n` and a carriage return as `\r`, every other
> character of its text as it is, and a NUL left out; then `"<form>"`, as
> the stream has it; then the blanks
> and text after it up to the next cohort, with `__DIVVUN_BOS__` in front
> of the first cohort's and `__DIVVUN_EOS__` after the last cohort's.
> Stream commands take no part in the lookup. Each result of the lookup, its
> flag diacritics dropped, is appended as one tag, in result order, to every
> kept reading of the cohort, subreadings included; a kept reading is
> rewritten as its indentation, its quoted base form, and its tags and then
> those results, each after one space. A reading removed under `--trace` is
> passed through as it came, `;` and all. A cohort the lookup gives nothing
> for gets no tags.

> [spec:drt:def:divvun.blanktag.model]
> `divvun.blanktag` has one argument, `model_path`: the bundle asset holding
> the whitespace analyser, an optimized-lookup HFST transducer. Every
> instance that loads the same file shares one loaded analyser, and runs do
> not wait on each other to use it.

> [spec:drt:req:divvun.blanktag.model-errors]
> Building `divvun.blanktag` MUST fail when `model_path` is missing or not a
> string, with an error located at `/args/model_path`; when the file cannot
> be read, as `bundle.assets.read` says it fails; and when it is not an
> optimized-lookup transducer, with an error that names the file.

> [spec:drt:req:divvun.blanktag.stream]
> `divvun.blanktag` MUST write every line of its input that is not a cohort
> in its place among the cohorts: a blank as `:` and its text, a stream
> command as it came, and a text line behind a `;`. It MUST NOT write the
> `__DIVVUN_BOS__` and `__DIVVUN_EOS__` markers it adds for the lookup. A
> reading line that does not parse is dropped, and an input with no cohorts
> gives back its other lines alone. (What a word-form line that does not
> parse does is not settled here: see `cg3.parse-advances`.)

## divvun.cgspell

> [spec:drt:sem:divvun.cgspell+1]
> Running `divvun.cgspell` on a CG-3 stream outputs the stream with the
> readings of each unknown cohort, one with a kept reading tagged `?` or
> `+?`, replaced by readings for the speller's suggestions for the cohort's
> word form (`divvun.cgspell.readings`), or, when the command checks words
> first, by one that says the word is correct
> (`divvun.cgspell.check-first`). A `?` on a removed reading does not
> make a cohort unknown. An unknown cohort the speller gives no readings for
> keeps its own, as does every other cohort, removed readings still behind
> their `;`. Blanks, stream commands and text lines pass through as they
> came. Every line written ends in exactly one newline, so no cohort is
> followed by an empty line it did not have. A line that does not parse
> fails the run.

> [spec:drt:def:divvun.cgspell.models+1]
> `divvun.cgspell` has the arguments `acc_model_path`, the acceptor (the
> lexicon that analyses correct words), and `err_model_path`, the error
> model, both in the bundle's assets, and an optional `config`
> (`divvun.cgspell.config`). The acceptor is an HFST transducer: a DHFST
> acceptor gives each word back as it is, so it has no analyses to make
> readings of. The error model is an HFST transducer or a DHFST error model
> (`divvun.cgspell.error-model`). Commands that load the same two files share
> one speller across the process.

> [spec:drt:req:divvun.cgspell.models-errors+1]
> Building `divvun.cgspell` MUST fail when `acc_model_path` or
> `err_model_path` is missing or not a string, with an error located at
> `/args/acc_model_path` or `/args/err_model_path`; when either model cannot
> be read, as `bundle.assets.read` says it fails; and when the acceptor does
> not load as an HFST transducer, or the error model as an HFST transducer
> or a DHFST error model, with an error naming the file.

> [spec:drt:req:divvun.cgspell.error-model]
> `divvun.cgspell` MUST find its error model's format from the file's
> header, never from its name. An error model MUST give the same stream in
> either format: the same suggestions in the same order, with the same
> weights and readings. What the command reads off the acceptor's alphabet,
> its multi-character symbols and whether it has a space, MUST be the
> acceptor's own: a symbol that only the error model has is no tag, and a
> lemma that ends in its text stays whole.

> [spec:drt:req:divvun.cgspell.check-first]
> `divvun.cgspell` MUST take an optional argument `check_first`, true or
> false, and false when it is left out; anything else MUST fail building the
> command, with an error located at `/args/check_first`. With it true, the
> readings of an unknown cohort whose word form `Cgspell::is_correct`
> accepts MUST be replaced by one, `"form" <correct>`, `form` being the word
> form, without searching for suggestions, so that a pipeline whose tokenizer
> knows no words leaves telling right from wrong to the speller. No other
> cohort changes. Without it, or with it false, the stream MUST be what it
> is without the argument.

> [spec:drt:req:divvun.cgspell.abandoned]
> `divvun.cgspell` MUST check words and search for their suggestions off the
> pipeline's async threads, where threads can start, so that a long search
> holds up no other work. Once an input is cancelled, or whoever ran it has
> gone, the command MUST NOT start to check another of its words or to search
> for the suggestions of one; a search that is running runs to its end.

> [spec:drt:def:divvun.cgspell.config]
> `divvun.cgspell`'s `config` is a JSON object of suggestion-search
> settings, which the speller reads under its own kebab-case names:
> `n-best` (10 by default), `max-weight` (10000), `beam` (unlimited),
> `reweight` (`start-penalty` 10, `end-penalty` 10, `mid-penalty` 5, and
> `curve`, off), `completion-marker`, `recase` (on), `search-budget`
> (unlimited), `word-split-weight`, `boundary-edit-weight` and
> `initial-case-weight` (each off when unset), `astar-lookahead` (off),
> `search-dedup` and `mutator-subsets` (both on). A setting left out keeps
> its default, and leaving `config` out keeps them all. The command always
> runs the speller in verbose mode, so that each suggestion carries its
> weight breakdown.

> [spec:drt:req:divvun.cgspell-config]
> Every setting of `divvun.cgspell`'s speller configuration MUST take effect
> when a TypeScript pipeline sets it under the snake_case name the generated
> `SpellerConfig` and `ReweightingConfig` types declare for it (`n_best`,
> `max_weight`, `beam`, `reweight`, `completion_marker`, `recase`,
> `search_budget`, `word_split_weight`, `boundary_edit_weight`,
> `initial_case_weight`, `astar_lookahead`, `search_dedup`,
> `mutator_subsets`, and `start_penalty`, `end_penalty`, `mid_penalty` and
> `curve` inside `reweight`), just as it does under the speller's
> kebab-case name; `boundary_edit_weight` and `initial_case_weight` are no
> exception. A setting the speller has a default for MUST be optional in
> the generated types, the reweighting penalties included, so that a
> pipeline can give `reweight` only the penalties it means to change and the
> others keep their defaults.

> [spec:drt:req:divvun.cgspell.config-errors]
> A `config` given to `divvun.cgspell` that does not read as a speller
> configuration MUST fail building the command, with an error located at
> `/args/config`, before either model is loaded.

> [spec:drt:req:divvun.cgspell.readings+1]
> For each suggestion, in the order the speller gives them, `divvun.cgspell`
> MUST write a reading for each analysis the acceptor alone (without the
> error model) gives the suggested form, or, when it gives none and the form
> starts with an upper-case letter, the form de-capitalised: its first
> letter lower-cased, or all of it when the rest has no lower-case letter.
> An analysis whose parts are joined with `#` MUST give its last part as a
> reading at depth 1 and each earlier part as a subreading one tab deeper
> than the part after it. A part MUST be split into lemma and tags at the
> first position from which the rest of it is nothing but tags, so a lemma
> with spaces in it stays whole; the lemma is written quoted and the tags
> after it verbatim, each carrying its own separator. The tags are the
> acceptor's multi-character symbols, but for those of letters and
> combining marks alone, such as a letter with its mark or Yup'ik's `ng`,
> which spell the lemma. The depth-1 reading MUST end in
> ` <W:w> <WA:l> <spelled> "form"S`: `w` the suggestion's weight, `l` the
> acceptor's share of it (the analysis's weight when the speller gives no
> breakdown), and `form` the suggestion.

> [spec:drt:req:divvun.cgspell.is-correct+1]
> `Cgspell::is_correct(word)` MUST answer from the acceptor directly,
> without running the pipeline, under the command's speller configuration.
> It MUST reject a `word` holding any whitespace but a plain space, and a
> plain space when the acceptor's alphabet has no space symbol, since an
> acceptor's entries are joined with plain spaces only. Otherwise a word
> with no letters at all is correct, and any other word is correct when the
> acceptor accepts it or, with `recase` on, one of its case variants. The
> empty string is refused (`divvun.cgspell.is-correct-input`).

> [spec:drt:req:divvun.cgspell.is-correct-input]
> `is_correct` MUST refuse the empty string with an error rather than
> answer for it. A string with no letter in it, a number or punctuation, is
> accepted, as the speller checks words alone, and every binding's
> documentation of `isCorrect` MUST say so.

## divvun.suggest

> [spec:drt:sem:divvun.suggest+3]
> Running `divvun.suggest` on a grammar checker's CG-3 stream, after its
> grammar has marked the errors, outputs a JSON report of the errors
> (`divvun.suggest.report`) or, with `format: "cg"`, the stream with the
> forms generated for it (`divvun.suggest.cg-format`). The input is checked
> as one sentence however long it is. The report's `text` is the blank
> before the first cohort, then each cohort's word form followed by the
> blank after it, unescaped (`divvun.suggest.blank-lines`), leaving out the
> form of an added cohort, one with a kept reading tagged `ADDED`,
> `ADDED-AFTER-BLANK` or `ADDED-BEFORE-BLANK` (with or without `&`), but not
> the blank after it (`divvun.suggest.added-blank`); the text of an input with
> no cohort is its blank. Each distinct error tag (`divvun.suggest.error-tags`) of a
> cohort gives at most one error. Stream commands and text lines contribute
> nothing, and a reading line that does not parse is skipped with a
> warning. (What a word-form line that does not parse does is not settled
> here: see `cg3.parse-advances`.)

> [spec:drt:req:divvun.suggest.blank-lines+2]
> `divvun.suggest` MUST unescape each line of a blank on its own, as
> libdivvun does, and put the lines' texts together in order. A line's text
> is what follows the `:` that begins it, with the first bare `:` in it
> dropped too, `\n` made a newline, the other letters of `cg3.stream.text`
> the characters they stand for, which libdivvun has none of, any other `\x`
> made its `x`, a `\` that ends it dropped, and a bare `[` or `]` dropped.
> That is the blank both in the report's `text` and where a suggestion puts
> it (`divvun.suggest.span.blanks`).

> [spec:drt:req:divvun.suggest.text]
> In a pipeline that starts with `hfst.tokenize` and whose grammars neither
> add, remove nor move cohorts, the `text` of the report MUST be the text
> the pipeline was given, byte for byte, whatever it holds, and `text` from
> an error's `start` to its `end`, in the unit the report's `encoding`
> names, MUST be that error's `form`.

> [spec:drt:req:divvun.suggest.added-blank]
> The blank after an added cohort MUST be in the report's `text`, as
> libdivvun has it, though the cohort's form is not, and the positions of
> the cohorts after it MUST count it, so that an error whose span takes in
> an added cohort and the cohorts after it covers that blank too.

> [spec:drt:def:divvun.suggest.config]
> The configuration `divvun.suggest` runs with, given under the command's
> id when the pipeline runs, is a `SuggestConfig`: `locales`, the locales to
> take messages from, most preferred first; `encoding`, `"utf-16"` for error
> positions in UTF-16 code units; `ignore`, keys of `errors.json` whose
> errors to leave out; and `format`, `"cg"` for CG-3 output instead of the
> report. Each is optional. A configuration that does not parse as a
> `SuggestConfig` is ignored as a whole, as if none were given.

> [spec:drt:req:divvun.suggest-ignore]
> `divvun.suggest`'s `ignore`, a list of keys of the bundle's `errors.json`,
> MUST leave out of the report every error whose tag (the `name` of the
> `&name` it came from, before it is mapped to an error id) equals one of
> the `id` tags, or matches one of the `re` patterns, listed under any of
> those keys, and no other error. The error's id MUST play no part in this:
> an error is left out for its tag, whatever key it maps to, and is not
> left out because its id happens to equal or match a listed tag or
> pattern. A key `errors.json` lacks leaves nothing out.

> [spec:drt:def:divvun.suggest.error-tags+1]
> A cohort's *readings*, here, are its analyses: each depth-1 reading with
> the compound parts under it, having the tags of those of them the grammar
> kept; one it removed whole is no reading. An *error tag* is a tag `&name`
> on a reading, other than `&LINK`, `&COERROR`, `&SUGGEST`, `&SUGGESTWF`,
> `&ADDED`, `&ADDED-AFTER-BLANK` and `&ADDED-BEFORE-BLANK`; `name`, without
> the `&`, is the error's *tag*. A tag `co&name`, `co` in any case, is a
> *co-error tag*: it puts its reading into error `name` without making it
> an error of its own.
> Relations are `R:name:n` tags, pointing at the cohort with a reading
> tagged `ID:n`; a `DELETE` tag is a `DELETE` relation to its own cohort.
> Working from the first cohort to the last, when a `LEFT`, `RIGHT` or
> `DELETE`*n* relation of one of a cohort's readings points at another
> cohort, each error tag the first cohort has by then that the other has
> too becomes a co-error tag of the other and of its readings.
> No error comes from a cohort whose word form is empty or which is added,
> nor from the error tags of a reading tagged `COERROR`, `&COERROR` or
> `&LINK`: the cohort's other readings still give theirs.

> [spec:drt:req:divvun.suggest.per-reading]
> `divvun.suggest` MUST work out errors and suggestions per reading, as
> libdivvun does: each top-level reading of a cohort, with its compound
> parts, keeps its own error tags, co-error tags, `COERROR`, `<fixedcase>`,
> `SUGGESTWF` forms and generated forms. A `COERROR` reading MUST hide only
> that reading's error, casing MUST be decided for each reading's forms, and
> an error's suggestions MUST come only from the readings that carry its tag.

> [spec:drt:req:divvun.suggest.errors-json]
> `divvun.suggest` MUST read the bundle's `errors.json`, when it has one, as
> a JSON object from each error id to a list of entries, each either
> `{"id": tag}`, naming a tag exactly, or `{"re": pattern}`, a regular
> expression a tag matches anywhere in it; `id` wins in an entry with both.
> An error's id MUST be the first key, in file order, with an entry that
> matches its tag, or else the tag itself. An `errors.json` that is not
> such an object MUST fail building the command; a pattern that is not a
> valid regular expression is skipped with an error logged, and an entry
> with neither field is skipped. A bundle without `errors.json` maps every
> tag to itself.

> [spec:drt:def:divvun.suggest.message-files]
> `divvun.suggest`'s messages are the bundle's Fluent files matching
> `errors-*.ftl`, one per locale: the locale is the file name after its
> first `-` and before `.ftl`, so `errors-se.ftl` is `se` and
> `errors-en-US.ftl` is `en-US`. A file whose name has no `-`, or nothing
> between it and `.ftl`, holds no locale's messages.

> [spec:drt:req:divvun.suggest.message-files-errors]
> A message that does not parse MUST be skipped, with a warning that shows
> its line with a caret under the mistake, and the rest of its file MUST
> still load. Building `divvun.suggest` MUST fail when a message file cannot
> be read, is not UTF-8, or names a locale that is not a valid language
> identifier; a bundle with no message files MUST NOT be an error.

> [spec:drt:req:divvun.suggest.locale-fallback]
> A message MUST be looked up message by message, not file by file: in the
> first of the requested locales, most preferred first, whose file has it,
> then in `en`, then in any other locale whose file has it. A message with
> no value, only attributes, counts as absent. Locales are compared as
> exact strings, so a request for `se-NO` is not answered from `se`.

> [spec:drt:req:divvun.suggest-fallback-order]
> When neither the preferred locales nor `en` has a message, the locale the
> message comes from MUST be the first, in sorted order, of those that have
> it, so that one bundle gives the same message on every run.

> [spec:drt:req:divvun.suggest.messages+1]
> An error's `title` MUST be the value of the Fluent message whose id is the
> error's id, looked up as it is and, when no locale has that, under the id
> encoded as an ASCII identifier (ASCII letters lower-cased, digits and `-`
> kept, a space as `-`, other ASCII punctuation as `_`, and any other
> character as `_uXXXX`, or `_UXXXXXX` above U+FFFF); its `description`
> MUST be the message's `.desc` attribute, or the title when there is none.
> In both, `{$1}` MUST be the cohort's word form and `{$N}`, from 2 up, the
> word forms of the cohorts that `$N` relations of the cohort's readings
> (`divvun.suggest.error-tags`) with the error's tag, or with no error tag,
> point at, several joined with `, `; after that each `€N`
> MUST be replaced with the error's N-th suggestion. Interpolated values are
> not wrapped in bidi isolates. An error no locale has a message for has its
> id as both title and description.

> [spec:drt:def:divvun.suggest.report]
> The report is a `GrammarOutput`: `text`, the text checked; `errors`, the
> `GrammarErr`s found; and `encoding`. A `GrammarErr` has `form`, the text
> the error covers; `start` and `end`, the half-open range of that text in
> `text`; `error_id`; `title`; `description`; and `suggestions`,
> replacements for `form`. The positions are UTF-16 code units when the
> configured `encoding` is exactly `utf-16`, and byte offsets into the UTF-8
> `text` otherwise.

> [spec:drt:req:divvun.suggest-encoding]
> The `encoding` of `divvun.suggest`'s report MUST name the unit its error
> positions are actually in: `utf-16` when `start` and `end` count UTF-16
> code units, which they do when the configured `encoding` is `utf-16`, and
> `utf-8` when they are byte offsets into the UTF-8 text, whatever other
> string was configured (`"bytes"`, `"utf-32"`, …) and when none was.

> [spec:drt:req:divvun.suggest.suggestions+2]
> The forms a reading (`divvun.suggest.error-tags`) offers MUST be, for
> each of its kept parts tagged `SUGGESTWF` (or `&SUGGESTWF`,
> `@SUGGESTWF`), deepest first, the form of its `"form"S` (or `"<form>"`)
> tag; then, when one of them is tagged `SUGGEST` (or `&SUGGEST`,
> `@SUGGEST`), the generator's results for the analysis, its kept parts'
> `lemma+Tag+Tag` joined with `#`, deepest part first. Those tags leave out the error and co-error tags,
> `R:` and `ID:` tags, `"…"S`, `"<…>"` and `<…>` tags, tags starting with
> `#`, `@`, `Sem/` or `§`, CG-3 rule-trace tags such as `MAP:`, `SELECT:`
> and `COPYCOHORT:`, and `SUGGEST`, `SUGGESTWF`, `ADDED`, `COERROR`,
> `DELETE`, `DROP-PRE-BLANK` and their variants; an analysis with `+?` in it
> that the generator gives nothing for is looked up again as its first lemma
> alone. A repeated form MUST be dropped, the first kept. Each form MUST
> take the casing of the word form of the cohort it replaces (an added
> cohort taking the casing of the first following non-added cohort in the
> span, and giving its own casing to that cohort if it is not deleted):
> upper-cased for a word form all in upper case, its first letter
> upper-cased and the rest left as it is for one whose only capital is its
> first letter, and its first letter lower-cased for one all in lower case.
> A word form of mixed case or with no letters leaves forms as they are, and
> a reading tagged `<fixedcase>` or `SUGGESTWF` leaves its own forms as they
> are.

> [spec:drt:req:divvun.suggest.weights]
> Suggestions MUST be ordered by the weights the speller gave them (the
> `<W:>` of readings `cgspell` marked `<spelled>`), cheapest first, and keep
> the stream's order otherwise; an analyser's `<W:>` MUST NOT reorder them.

> [spec:drt:req:divvun.suggest.span+3]
> An error MUST cover its cohort's word form, widened, for each of the
> cohort's readings (`divvun.suggest.error-tags`) with the error's tag, to
> the leftmost and the rightmost of the cohorts that reading's `LEFT`,
> `RIGHT` and `DELETE`*n* relations point at. An added cohort covers no
> text, and one added before the blank sits at the end of the cohort before
> it.

> [spec:drt:req:divvun.suggest.span.alternatives+1]
> An error's suggestions MUST be, for each of the readings
> `divvun.suggest.span` widens it by, every combination, left to right, of
> one alternative from each cohort of its span: the empty string from a
> cohort a `DELETE`*n* relation of the reading removes (when the error's
> cohort has more than one error tag, only if that cohort has this error's
> tag or none of the error cohort's tags); otherwise the cased forms of its
> readings that carry the error's tag or co-error tag and change something
> (are added, offer forms, or delete), else of its readings with that tag or
> no error tag; and from a cohort with no alternatives its own word form, in
> its place (`divvun.suggest-span-cohorts`).

> [spec:drt:req:divvun.suggest.span.blanks+1]
> In each combination, after the span's first cohort, each alternative MUST
> be put behind its cohort's unescaped blank (or a single space when the
> cohort is tagged `ADDED`/`&ADDED` and has an empty blank), except for a
> cohort added before the blank or tagged `DROP-PRE-BLANK`, whose blank goes
> after it instead; every added cohort MUST put a space after its form.

> [spec:drt:req:divvun.suggest.span.tidy]
> Each combination MUST have its runs of whitespace made one space and its
> ends trimmed, and an error's suggestions equal to the text it covers, and
> repeats after the first, MUST be dropped.

> [spec:drt:req:divvun.suggest-span-cohorts]
> A suggestion that spans several cohorts MUST keep each cohort the error
> does not change in its place, whether or not its form occurs elsewhere in
> the text built so far.

> [spec:drt:req:divvun.suggest.relations-multi]
> A cohort's relations MUST keep every target of a relation name: two
> `R:LEFT:n` tags on one reading both widen the error and both supply forms.

> [spec:drt:req:divvun.suggest.suggestwf-span+3]
> A `SUGGESTWF` form, whether on the error's own cohort or on another cohort
> of the span, MUST be treated as an alternative of its own cohort and
> combined with the other cohorts of the span
> (`divvun.suggest.span.alternatives`), keeping its literal casing
> (`divvun.suggest.suggestions`). It MUST NOT discard the combinations over
> the rest of the span.

> [spec:drt:req:divvun.suggest.overlap]
> Errors that overlap MUST each be widened over the other: an error that
> starts inside one that starts earlier MUST be extended back to that
> error's start, and one that ends inside one that ends later forward to its
> end, the text it gains on that side put in front of, or after, its `form`
> and every one of its suggestions.

> [spec:drt:req:divvun.suggest.error-order]
> The errors of a report MUST come in the same order every time: in the order
> they end in the text before they are widened (`divvun.suggest.overlap`),
> those that end together in the order they start, those of the same place in
> the order of their cohorts, and those of one cohort in the order of their
> error tags, by code point.

> [spec:drt:req:divvun.suggest.cg-format+1]
> With `format: "cg"`, `divvun.suggest` MUST output its input stream with its
> cohorts, readings (removed ones behind their `;`), blanks, those at either
> end whole, stream commands and text lines as they came, and, after the
> readings of each analysis (a depth-1 reading and its compound parts) with
> a kept `SUGGEST` reading, one line more: the analysis the generator was
> asked for, a tab, and the forms it generated, repeats dropped, joined
> with `,`. `SUGGESTWF` forms are not listed, `locales`, `encoding` and
> `ignore` have no effect, and a reading line that does not parse is
> dropped. (What a word-form line that does not parse does is not settled
> here: see `cg3.parse-advances`.)

> [spec:drt:req:divvun.suggest.preferences]
> `Suggest::error_preferences(language_tags)` MUST pair each key of
> `errors.json`, in file order, with its title: its message's value,
> formatted without arguments, found as an error's title is
> (`divvun.suggest.messages`) with `language_tags` as the requested
> locales, or the key itself when no locale has a message for it. A tag
> `errors.json` does not map has no entry. `Suggest::message_locales()`
> MUST list the locales the bundle has a message file for, sorted.

> [spec:drt:req:divvun.suggest.libdivvun-parity+2]
> `divvun.suggest` MUST give the text, errors, spans, messages and
> suggestions libdivvun's `divvun-suggest --json` gives for each of
> libdivvun's suggest regression fixtures, with the fixtures' `errors.xml`
> as an `errors.json` and Fluent messages, compared with positions in
> UTF-16 and errors in sorted order, and an error's id the key
> `errors.json` maps libdivvun's to (`divvun.suggest.errors-json`). Where
> this specification departs from libdivvun on purpose, it MUST give what
> the specification says instead: a `SUGGESTWF` form keeps the casing it is
> written in (`divvun.suggest.suggestions`).
