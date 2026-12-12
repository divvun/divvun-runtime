//! When the CLI colours what it prints, as `cli.highlight` and
//! `cli.run.print` say, for a test that cannot choose the variables its own
//! process has.

use serde_json::{Map, Value};

/// The variables that say whether a terminal takes colour, as the test's own
/// process has them: each one's value, or null when it is not set.
pub fn colour_variables() -> Value {
    let variables = [
        "NO_COLOR",
        "FORCE_COLOR",
        "COLORTERM",
        "TERM",
        "WT_SESSION",
        "TERM_PROGRAM",
    ];
    let set = variables.map(|name| (name.to_owned(), std::env::var(name).ok().into()));
    Value::Object(Map::from_iter(set))
}

/// Whether `supports_color` should hold with `variables` set, which
/// [`colour_variables`] gives.
pub fn takes_colour(variables: &Value) -> bool {
    let set = |name: &str| !variables[name].is_null();
    let term = variables["TERM"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase();
    let colour_term = ["color", "256", "xterm", "screen", "tmux", "ansi"];
    !set("NO_COLOR")
        && (set("FORCE_COLOR")
            || ["truecolor", "24bit"]
                .map(Some)
                .contains(&variables["COLORTERM"].as_str())
            || colour_term.iter().any(|word| term.contains(word))
            || set("WT_SESSION")
            || set("TERM_PROGRAM"))
}
