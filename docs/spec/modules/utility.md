# Utility modules

The small modules: `ssml`, whose `strip` removes SSML markup; `jq`, which
runs jq filters over JSON; `debug`, whose `trickle` is for testing
cancellation; and `example`, whose `reverse` and `upper` show what a command
looks like.

## ssml

> [spec:drt:sem:ssml.strip]
> In a build with `mod-ssml`, running `ssml.strip`, which takes no
> arguments, on a string parses it as an SSML document and gives the
> document's text with the markup removed, as the SSML parser's `get_text`
> gives it. Input the parser does not accept fails, with the parser's
> message, and so does a value that is not a string.

## jq

> [spec:drt:sem:jq.filter]
> In a build with `mod-jq`, running `jq.jq` on a JSON value runs its
> `filter` argument, a jq program, over the value with jaq and jaq's
> standard and JSON libraries. Building the command needs only that
> `filter` is there, a missing one failing with an error located at
> `/args/filter`: the filter is parsed and compiled afresh for each input,
> so one that does not parse or compile fails every input it is run on,
> not the building of the command. A value that is not JSON fails.

> [spec:drt:req:jq.filter.results]
> `jq.jq` MUST give one JSON value for each input: `null` when the filter
> gives no values, the value itself when it gives one, and an array of
> them, in order, when it gives several. An error from the filter on any of
> its values MUST fail the input, giving none of them.

## debug

> [spec:drt:sem:debug.trickle]
> `debug.trickle`, in every build, exists to test cancellation. It takes two
> arguments it cannot do without, `count` and `delay_ms`, both integers, and
> building it fails, with an error located at `/args/count` or
> `/args/delay_ms`, when either is missing or not an integer. For each
> string it is given it gives `count` values, the string followed by `#`
> and the value's index from 0 (`a#0`, `a#1`, ...), waiting `delay_ms`
> milliseconds before each; a value that is not a string fails its input.
> It runs as a stage of its own rather than through `forward`, which always
> fails, and it calls no tap.

> [spec:drt:req:debug.trickle.cancel]
> `debug.trickle` MUST stop giving an input's values when a Cancel for that
> input comes while it waits, and carry on with the next input; and MUST
> stop, pass the Close on, and end, when a Close comes. A value whose input
> was cancelled before the value's turn MUST give nothing. Every other
> event, an input's Finish, Cancel or Error included, MUST be passed on in
> its turn.

## example

> [spec:drt:sem:example.text]
> The `example` module, in every build, has two commands that take no
> arguments and work on a string. `example.reverse` gives the string
> reversed a Unicode scalar value at a time, so that a combining mark ends
> up before the letter it was on. `example.upper` gives it in upper case by
> Unicode's case mapping, which can lengthen it: `ß` becomes `SS`. A value
> that is not a string fails.

## More defects to fix

> [spec:drt:req:debug.trickle.args]
> `debug.trickle` MUST refuse a negative `count` or `delay_ms` when it is
> built, with an error at that argument.
