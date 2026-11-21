# The spell module

`spell.suggest`, which gives a divvun-fst speller's suggestions for each
word of a text. The module has no feature, and is in every build.

> [spec:drt:sem:spell.suggest]
> Running `spell.suggest` on a string splits it at its word boundaries, as
> divvun-fst's `word_bound_indices` finds them, and asks the speller for
> suggestions for every piece, spaces and punctuation included. The array it
> makes for the input has an object for each piece, in order: `index`, the
> piece's byte offset in the input; `word`, the piece; and `suggestions`,
> the speller's suggestions for it as it gives them, each an object with the
> suggested `value` and its `weight`, lower being better. The speller takes
> the inputs one at a time, on a worker of the command's own. A value that
> is not a string fails.

> [spec:drt:req:spell.suggest.models]
> `spell.suggest` MUST take two arguments, `lexicon_path` and
> `mutator_path`, the paths of the speller's lexicon and error model, THFST
> transducers among the bundle's assets, read as every asset is: memory
> mapped from files in a build with `fs`, and read in place from the
> bundle's bytes in one without. Building the command MUST fail when either
> is missing, with an error located at `/args/lexicon_path` or
> `/args/mutator_path`.

## Fixes

This states behaviour the code does not have yet.

> [spec:drt:req:spell.suggest-output]
> `spell.suggest` MUST give its array as a JSON value, as its declaration
> (`returns` `json`) says, not as a string holding the array's JSON text.
> Its lexicon and error model MUST load while the command is built, so that
> one that does not load fails building the command, with an error naming
> the file, rather than panicking the command's worker thread and leaving a
> command whose every input fails.
