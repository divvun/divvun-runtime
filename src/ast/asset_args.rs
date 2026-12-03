//! The asset paths a command's arguments give, checked before the command
//! reads any of them.

use super::{Command, Value};
use crate::modules::Error;

// [spec:drt:req:bundle.assets.confined+1]
/// Fails for the first argument of `command`, by name, of a type that holds
/// paths (`path`, `[path]`, `{path}`), that gives a path which could name
/// anything outside the bundle's assets, or an `@` path when the pipeline is
/// not a development one (`dev`). The error names the argument and the path,
/// and lies at the argument in `pipeline.json`, below the path of the
/// command's entry that [`Error::in_command`] puts before it.
pub(super) fn check(command: &Command, dev: bool) -> Result<(), Error> {
    let mut args: Vec<_> = command
        .args
        .iter()
        .filter(|(_, arg)| arg.r#type.contains("path"))
        .filter_map(|(name, arg)| Some((name, arg.value.as_ref()?)))
        .collect();
    args.sort_by_key(|(name, _)| *name);

    for (name, value) in args {
        let paths: Vec<(String, &str)> = match value {
            Value::String(path) => vec![(String::new(), path)],
            Value::Array(items) => items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| Some((format!("/{i}"), string(item)?)))
                .collect(),
            Value::Map(items) => items
                .iter()
                .filter_map(|(key, item)| Some((format!("/{}", pointer(key)), string(item)?)))
                .collect(),
            _ => continue,
        };
        for (within, path) in paths {
            let refused = if path.starts_with('@') {
                if dev {
                    continue;
                }
                "@ prefix paths are only allowed in dev pipelines"
            } else {
                match crate::util::asset_path::normalise(path) {
                    Ok(_) => continue,
                    Err(why) => why,
                }
            };
            return Err(Error::msg(format!(
                "argument `{name}` cannot name `{path}` ({refused})"
            ))
            .at("pipeline.json", format!("/args/{}{within}", pointer(name))));
        }
    }
    Ok(())
}

fn string(value: &Value) -> Option<&str> {
    match value {
        Value::String(s) => Some(s),
        _ => None,
    }
}

/// `key` as a JSON pointer writes one step of a path: `~` as `~0`, `/` as
/// `~1`.
fn pointer(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}
