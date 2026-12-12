//! A pipeline that reverses its input and then uppercases it, and the
//! commands such pipelines are made of.

use serde_json::{Value, json};

/// A command of a pipeline's definition, taking the value of `input` and
/// giving a value of type `returns`.
pub fn pipeline_command(module: &str, command: &str, input: &str, returns: &str) -> Value {
    json!({
        "module": module,
        "command": command,
        "args": {},
        "input": { "ref": input },
        "returns": returns,
    })
}

/// A definition whose `rev` step reverses its string entry and whose `up`
/// step uppercases what `rev` gives, which the pipeline gives.
pub fn reverse_then_upper() -> Value {
    json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "up" },
        "commands": {
            "rev": pipeline_command("example", "reverse", "#/entry", "string"),
            "up": pipeline_command("example", "upper", "rev", "string"),
        }
    })
}
