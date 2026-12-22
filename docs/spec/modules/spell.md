# The spell module

`spell.suggest`, which checks the spelling of each word of a text and gives a
divvun-fst speller's suggestions for it. The module has no feature, and is in
every build.

> [spec:drt:sem:spell.suggest+1]
> Running `spell.suggest` on a string checks each word of it: each piece
> divvun-fst's `word_indices` finds, which splits a text at its word
> boundaries and keeps the pieces that hold a letter or a digit, leaving
> out spaces and punctuation. The array it makes for the input has an
> object for each word, in order: `index`, the word's byte offset in the
> input; `word`, the word; `is_correct`, whether the speller accepts it,
> which it does when the word has no letter in it, and when the lexicon has
> the word or, with `recase` on, one of its case variants; and
> `suggestions`, the speller's suggestions for the word, whether it is
> correct or not, in the order the speller gives them, each an object with
> the suggested `value` and its `weight`, lower being better, and nothing
> else. Both answers are the speller's under the command's `config`
> (`spell.suggest.config`). The configuration the command runs with may
> leave suggestions out (`spell.suggest.suggestions`). An input with no
> words gives an empty array. A value that is not a string fails.

> [spec:drt:req:spell.suggest.models+1]
> `spell.suggest` MUST take the arguments `lexicon_path` and `mutator_path`,
> the paths of the speller's lexicon and error model, each a THFST or a
> DHFST transducer among the bundle's assets (`spell.suggest.formats`), read
> as every asset is: memory mapped from files in a build with `fs`, and read
> in place from the bundle's bytes in one without. Building the command MUST
> fail when either is missing, with an error located at `/args/lexicon_path`
> or `/args/mutator_path`.

> [spec:drt:req:spell.suggest.formats]
> `spell.suggest` MUST find the format of each of its two models from the
> asset itself, never from its name, and that of each without regard to the
> other, so that a lexicon and an error model in different formats make one
> speller. An asset that is a directory holding a file `alphabet` is THFST.
> Any other is a file, whose header MUST declare it DHFST, holding an
> acceptor as the lexicon and an error model as the error model. Building
> the command MUST fail for a file that is neither, DHFST of the other type
> or of a version divvun-fst does not read included, with an error naming
> the file and saying what it holds.

> [spec:drt:req:spell.suggest.config]
> `spell.suggest` MUST take an optional `config`, the same speller
> configuration as `divvun.cgspell`'s: the same settings with the same
> defaults (`divvun.cgspell.config`), each under either of its names
> (`divvun.cgspell-config`). Both the check and the search for suggestions
> MUST run under it. A `config` that does not read as a speller
> configuration MUST fail building the command, with an error located at
> `/args/config`, before either model is loaded. `spell.ts` MUST declare the
> argument, optional, with a `SpellerConfig` type of its own that is the same
> as the one in `divvun.ts`, whether or not the build has the `divvun`
> module.

> [spec:drt:req:spell.suggest.suggestions]
> The configuration `spell.suggest` runs with, given under the command's id
> when a pipeline is started, is a `SpellSuggestConfig`. Its `suggestions`
> says which words get suggestions, whose search takes far longer than the
> check: `"all"`, every word, as when it is left out; `"incorrect"`, those
> whose `is_correct` is false; or `"none"`. A word that gets none MUST have
> its object all the same, with an empty `suggestions`, and the speller MUST
> NOT search for them. Any other value, a setting `SpellSuggestConfig` does
> not have, or a configuration that otherwise does not read as one, MUST
> fail every input, with an error quoting the configuration.

> [spec:drt:req:spell.suggest.search-budget]
> `search_budget` in the configuration `spell.suggest` runs with MUST take
> the place of the setting of that name in the command's `config`, for the
> pipeline started with it alone, and MUST be read under either of the names
> that setting has, `search_budget` and `search-budget`. Left out, or
> `null`, it leaves the command's own. It MUST NOT change which words are
> correct.

> [spec:drt:req:spell.suggest.shared]
> The handles started from a pipeline share the speller `spell.suggest`
> loaded, and MUST NOT wait for one another where threads can start: an
> input of one is checked while an input of another is, so that a handle
> that only checks words is not held up by one that searches for
> suggestions. Once an input is cancelled, or whoever ran it has gone, the
> command MUST NOT start to check another of its words or to search for the
> suggestions of one; a search that is running runs to its end.

> [spec:drt:req:spell.suggest.searches]
> `max_concurrent_searches` in the configuration `spell.suggest` runs with
> says how many searches for suggestions may run at once for the handle
> started with it, those of inputs cancelled since among them: the search of
> a cancelled input runs on, so without a limit inputs that replace one
> another can leave as many running, each with its own memory. An input that
> needs a search MUST wait for its turn without holding a thread, and one
> cancelled as it waits MUST NOT search at all. All the words of an input are
> checked before its first search, so an input none of whose words gets
> suggestions MUST NOT wait. Handles do not share a limit, nor does a handle
> have one when it is left out. A limit of 0 MUST fail every input.

> [spec:drt:req:spell.suggest-output]
> `spell.suggest` MUST give its array as a JSON value, as its declaration
> (`returns` `json`) says, not as a string holding the array's JSON text.
> Its lexicon and error model MUST load while the command is built, so that
> one that does not load fails building the command, with an error naming
> the file, rather than panicking the command's worker thread and leaving a
> command whose every input fails.
