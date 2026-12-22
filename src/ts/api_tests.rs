//! The pipeline-authoring API as `generate` writes it, read as text, and run
//! and type-checked by Deno.

use std::path::Path;

use crate::modules::{CommandDef, Ty, get_modules, get_structs};

use super::*;

/// Returns `Err` with the message the rest formats unless `$ok` holds.
macro_rules! ensure {
    ($ok:expr, $($why:tt)+) => {
        if !$ok {
            return Err(format!($($why)+));
        }
    };
}

fn files_in(dir: &Path) -> HashMap<String, String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            (name, std::fs::read_to_string(&path).unwrap())
        })
        .collect()
}

/// The files `generate` wrote, by name, and what else a test's producer
/// read from the code under test.
struct Generated<T> {
    files: HashMap<String, String>,
    read: T,
}

// [spec:drt:def:ts-api+1/test]
#[test]
fn the_bindings_are_mod_ts_and_module_files() -> Result<(), String> {
    /// The files, and each module's commands in `MODULES`, sorted.
    fn step() -> Generated<Vec<(String, Vec<String>)>> {
        let dir = tempfile::tempdir().unwrap();
        generate(dir.path()).unwrap();
        let mut commands: Vec<(String, Vec<String>)> = (MODULES.iter())
            .map(|(module, commands)| {
                let mut names: Vec<String> = commands.keys().cloned().collect();
                names.sort();
                (module.clone(), names)
            })
            .collect();
        commands.sort();
        Generated {
            files: files_in(dir.path()),
            read: commands,
        }
    }
    assert_a_file_per_module(step())
}

fn assert_a_file_per_module(
    Generated { files, read }: Generated<Vec<(String, Vec<String>)>>,
) -> Result<(), String> {
    let mut names: Vec<&str> = files.keys().map(String::as_str).collect();
    names.sort();
    let mut expected = vec!["mod.ts".to_string()];
    expected.extend(get_modules().iter().map(|m| format!("{}.ts", m.name)));
    expected.sort();
    ensure!(names == expected, "the files are {names:?}");

    let annotation = |line: &str| {
        line.trim()
            .strip_prefix("// [spec:")
            .is_some_and(|rest| rest.find(']') == Some(rest.len() - 1))
    };
    let unannotated: String = include_str!("../init.ts")
        .split_inclusive('\n')
        .filter(|line| !annotation(line))
        .collect();
    ensure!(
        files["mod.ts"] == unannotated,
        "mod.ts is not init.ts unannotated"
    );
    for module in get_modules() {
        let file = &files[&format!("{}.ts", module.name)];
        ensure!(
            file.starts_with("import { Arg, Command, PipelineValue } from './mod.ts';\n"),
            "{}.ts",
            module.name
        );
    }

    let mut declared: Vec<(String, Vec<String>)> = (get_modules().iter())
        .map(|module| {
            let mut commands: Vec<String> =
                module.commands.iter().map(|c| c.name.to_string()).collect();
            commands.sort();
            (module.name.to_string(), commands)
        })
        .collect();
    declared.sort();
    ensure!(read == declared, "MODULES holds {read:?}");
    Ok(())
}

/// The TypeScript type `ts-api.command-fn` gives an argument of type `ty`.
fn ts_type(ty: &Ty) -> String {
    match ty {
        Ty::Path | Ty::String => "string".into(),
        Ty::Json => "any".into(),
        Ty::Bytes => "Uint8Array".into(),
        Ty::Int => "number".into(),
        Ty::Bool => "boolean".into(),
        Ty::ArrayString => "string[]".into(),
        Ty::ArrayBytes => "Uint8Array[]".into(),
        Ty::MapPath | Ty::MapString => "Record<string, string>".into(),
        Ty::MapBytes => "Record<string, Uint8Array>".into(),
        Ty::Struct(name) => name.to_string(),
        Ty::Any => "unknown".into(),
    }
}

/// The name `ts-api.command-fn` gives `command`'s options interface.
fn options_type(command: &CommandDef) -> String {
    let mut chars = command.name.chars();
    let first = chars.next().unwrap().to_uppercase();
    format!("{first}{}Options", chars.as_str())
}

/// The text of `file` from the first `start` through the first `end` after it.
fn declaration<'a>(file: &'a str, start: &str, end: &str) -> Result<&'a str, String> {
    let at = file.find(start).ok_or(format!("no {start}"))?;
    let length = file[at..].find(end).ok_or(format!("{start} never ends"))?;
    Ok(&file[at..at + length + end.len()])
}

// [spec:drt:def:ts-api.command-fn+3/test]
#[test]
fn each_command_is_a_function_of_its_options() -> Result<(), String> {
    /// The files, and the TypeScript type of each type an argument has.
    fn step() -> Generated<Vec<(Ty, String)>> {
        let all = [
            Ty::Path,
            Ty::String,
            Ty::Json,
            Ty::Bytes,
            Ty::Int,
            Ty::Bool,
            Ty::ArrayString,
            Ty::ArrayBytes,
            Ty::MapPath,
            Ty::MapString,
            Ty::MapBytes,
            Ty::Struct("SpellerConfig"),
            Ty::Any,
        ];
        let dir = tempfile::tempdir().unwrap();
        generate(dir.path()).unwrap();
        Generated {
            files: files_in(dir.path()),
            read: (all.into_iter())
                .map(|ty| {
                    let typescript = ty.as_ts_type();
                    (ty, typescript)
                })
                .collect(),
        }
    }
    assert_a_function_per_command(step())
}

fn assert_a_function_per_command(
    Generated { files, read }: Generated<Vec<(Ty, String)>>,
) -> Result<(), String> {
    ensure!(read.len() == 12, "{read:?}");
    for (ty, typescript) in &read {
        ensure!(
            *typescript == ts_type(ty),
            "{}: {typescript}",
            ty.as_dr_type()
        );
    }

    for module in get_modules() {
        let file = &files[&format!("{}.ts", module.name)];
        for command in module.commands {
            let options = options_type(command);
            let name = command.name;
            let marker = if command.args.iter().all(|a| a.optional) {
                "?"
            } else {
                ""
            };
            let tail = match command.args.is_empty() {
                true => String::new(),
                false => format!(", options{marker}: {options}"),
            };
            for overload in [
                format!(
                    "export function {name}(id: string, input: PipelineValue{tail}): Command;\n"
                ),
                format!("export function {name}(input: PipelineValue{tail}): Command;\n"),
            ] {
                ensure!(
                    file.contains(&overload),
                    "{}.ts lacks {overload}",
                    module.name
                );
            }

            let body = declaration(file, &format!("export function {name}(arg1"), "\n}\n")?;
            let fields = [
                format!("        module: \"{}\",\n", module.name),
                format!("        command: \"{name}\",\n"),
                format!("        returns: \"{}\",\n", command.returns.as_dr_type()),
            ];
            for field in &fields {
                ensure!(body.contains(field.as_str()), "{body}");
            }
            for (key, value) in [
                ("schema", command.schema),
                ("config", command.config),
                ("kind", command.kind),
            ] {
                let field = format!("        {key}: \"{}\",\n", value.unwrap_or_default());
                ensure!(body.contains(&field) == value.is_some(), "{key}: {body}");
            }
            if command.args.is_empty() {
                ensure!(
                    !file.contains(&format!("interface {options} ")),
                    "{options} is declared"
                );
                ensure!(!body.contains("args:"), "{body}");
                continue;
            }
            let interface =
                declaration(file, &format!("export interface {options} {{\n"), "\n}\n")?;
            for arg in command.args {
                let optional = if arg.optional { "?" } else { "" };
                let property = format!("    {}{optional}: {};\n", arg.name, ts_type(&arg.ty));
                ensure!(
                    interface.contains(&property),
                    "{interface} lacks {property}"
                );
                let value = format!(
                    "            {0}: new Arg(\"{1}\", options.{0}),\n",
                    arg.name,
                    arg.ty.as_dr_type()
                );
                ensure!(body.contains(&value), "{body} lacks {value}");
            }
        }
    }

    for def in get_structs() {
        let file = &files[&format!("{}.ts", def.module)];
        let interface = declaration(
            file,
            &format!("export interface {} {{\n", def.name),
            "\n}\n",
        )?;
        for field in def.fields {
            let optional = if field.optional { "?" } else { "" };
            let property = format!("    {}{optional}: {};\n", field.name, field.ty);
            ensure!(
                interface.contains(&property),
                "{interface} lacks {property}"
            );
        }
    }
    Ok(())
}

fn one_line(doc: &[&str]) -> String {
    doc.iter()
        .map(|line| line.trim())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The doc comment of the field `name` of the struct `shape` describes.
fn doc_of(shape: Option<&'static facet::Shape>, name: &str) -> &'static [&'static str] {
    let Some(facet::Type::User(facet::UserType::Struct(fields))) = shape.map(|s| s.ty) else {
        return &[];
    };
    fields
        .fields
        .iter()
        .find(|f| f.name == name)
        .map_or(&[], |f| f.doc)
}

// [spec:drt:req:ts-api.jsdoc/test]
#[test]
fn doc_comments_become_jsdoc_and_nothing_else_does() -> Result<(), String> {
    /// Each module's interfaces and command functions, as its file holds
    /// them below its import of `mod.ts`, by the file's name.
    fn step() -> HashMap<String, String> {
        (get_modules().iter())
            .map(|module| {
                let body = generate_body(module).expect("the module's bindings format");
                (format!("{}.ts", module.name), body)
            })
            .collect()
    }
    fn assert(files: HashMap<String, String>) -> Result<(), String> {
        let trickle = &files["debug.ts"];
        ensure!(
            trickle.contains(
                "    /** Number of values given for each input. */\n    count: number;\n"
            ),
            "trickle's count is undocumented"
        );
        ensure!(
            trickle.contains(
                "/**\n * Streaming test command: trickles `count` values out one at a time, with\n"
            ),
            "trickle is undocumented"
        );

        for module in get_modules() {
            let file = &files[&format!("{}.ts", module.name)];
            for command in module.commands {
                let overload = format!("export function {}(id: string", command.name);
                let at = file.find(&overload).ok_or(format!("no {overload}"))?;
                let before = &file[..at];
                let doc = command.shape.map_or(&[][..], |s| s.doc);
                if doc.is_empty() {
                    ensure!(!before.ends_with(" */\n"), "{}", command.name);
                } else {
                    let jsdoc: String = doc.iter().map(|line| format!(" *{line}\n")).collect();
                    ensure!(
                        before.ends_with(&format!("/**\n{jsdoc} */\n")),
                        "{}",
                        command.name
                    );
                }

                if command.args.is_empty() {
                    continue;
                }
                let interface = declaration(
                    file,
                    &format!("export interface {} {{\n", options_type(command)),
                    "\n}\n",
                )?;
                for arg in command.args {
                    let property =
                        format!("    {}{}: ", arg.name, if arg.optional { "?" } else { "" });
                    let at = interface.find(&property).ok_or(format!("no {property}"))?;
                    let before = &interface[..at];
                    let doc = doc_of(command.shape, arg.name);
                    let jsdoc = format!("    /** {} */\n", one_line(doc));
                    ensure!(before.ends_with(&jsdoc) == !doc.is_empty(), "{}", arg.name);
                    ensure!(before.ends_with(" */\n") == !doc.is_empty(), "{}", arg.name);
                }
            }
        }

        for def in get_structs() {
            let file = &files[&format!("{}.ts", def.module)];
            let start = format!("export interface {} {{\n", def.name);
            let at = file.find(&start).ok_or(format!("no {start}"))?;
            let before = &file[..at];
            let doc = def.shape.map_or(&[][..], |s| s.doc);
            ensure!(before.ends_with(" */\n") == !doc.is_empty(), "{}", def.name);
            let interface = declaration(file, &start, "\n}\n")?;
            for field in def.fields {
                let property = format!(
                    "    {}{}: ",
                    field.name,
                    if field.optional { "?" } else { "" }
                );
                let at = interface.find(&property).ok_or(format!("no {property}"))?;
                let before = &interface[..at];
                let doc = doc_of(def.shape, field.name);
                let jsdoc_line = before.lines().last().unwrap_or_default();
                if doc.is_empty() {
                    ensure!(!jsdoc_line.ends_with(" */"), "{}.{}", def.name, field.name);
                } else {
                    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
                    let shown = jsdoc_line
                        .trim()
                        .trim_start_matches("/**")
                        .trim_end_matches("*/");
                    ensure!(
                        words(shown) == words(&one_line(doc)),
                        "{}.{}: {shown}",
                        def.name,
                        field.name
                    );
                }
            }
        }
        Ok(())
    }
    assert(step())
}

/// What Deno does with `script`, run (`run`) or type-checked (`check`) in a
/// directory whose `.divvun-rt` holds the bindings: whether it succeeded,
/// and what it printed on standard output and on standard error.
#[cfg(feature = "deno")]
fn deno(command: &str, script: &str) -> (bool, String, String) {
    let dir = tempfile::tempdir().unwrap();
    generate(dir.path().join(".divvun-rt")).unwrap();
    deno_in(dir.path(), command, script)
}

/// What Deno does with `script`, as [`deno`] says, in `dir`, whose
/// `.divvun-rt` the caller wrote the bindings to.
#[cfg(feature = "deno")]
fn deno_in(dir: &Path, command: &str, script: &str) -> (bool, String, String) {
    std::fs::write(dir.join("script.ts"), script).unwrap();
    let mut deno = std::process::Command::new("deno");
    match command {
        "run" => deno.args(["run", "--allow-read", "script.ts"]),
        // With no file named, `deno check` checks every file in the
        // directory, `script.ts` among them.
        _ => deno.arg(command),
    };
    let output = deno.current_dir(dir).output().expect("deno runs");
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    (
        output.status.success(),
        text(output.stdout),
        text(output.stderr),
    )
}

// [spec:drt:def:ts-api+1/test]
#[cfg(feature = "deno")]
#[test]
fn a_pipeline_imports_each_module_as_a_namespace() -> Result<(), String> {
    /// What each module a pipeline imports as a namespace exports, by the
    /// module's name, or what Deno printed when it failed.
    fn step() -> Result<HashMap<String, Vec<String>>, String> {
        let mut script = String::new();
        for module in get_modules() {
            script.push_str(&format!(
                "import * as {0} from \"./.divvun-rt/{0}.ts\";\n",
                module.name
            ));
        }
        let names: Vec<&str> = get_modules().iter().map(|m| m.name).collect();
        script.push_str(&format!(
            "const modules = {{ {} }};\nconsole.log(JSON.stringify(Object.fromEntries(\
             Object.entries(modules).map(([name, ns]) => [name, Object.keys(ns).sort()]))));\n",
            names.join(", ")
        ));

        let dir = tempfile::tempdir().unwrap();
        generate(dir.path().join(".divvun-rt")).unwrap();
        let (ran, stdout, stderr) = deno_in(dir.path(), "run", &script);
        match ran {
            true => Ok(serde_json::from_str(&stdout).expect("the script prints JSON")),
            false => Err(stderr),
        }
    }
    fn assert(exported: Result<HashMap<String, Vec<String>>, String>) -> Result<(), String> {
        let exported = exported?;
        for module in get_modules() {
            let mut commands: Vec<&str> = module.commands.iter().map(|c| c.name).collect();
            commands.sort();
            ensure!(
                exported
                    .get(module.name)
                    .is_some_and(|names| *names == commands),
                "{} exports {:?}",
                module.name,
                exported.get(module.name)
            );
        }
        Ok(())
    }
    assert(step())
}

/// A script that builds commands through the API, and prints as JSON what
/// they and the registry hold.
#[cfg(all(feature = "deno", feature = "mod-divvun"))]
const COMMANDS: &str = r#"
import { _current, Command, Ref, StringEntry } from "./.divvun-rt/mod.ts";
import * as cg3 from "./.divvun-rt/cg3.ts";
import * as debug from "./.divvun-rt/debug.ts";
import * as divvun from "./.divvun-rt/divvun.ts";
import * as example from "./.divvun-rt/example.ts";

const entry = new StringEntry();
const named = example.reverse("rev", entry);
const again = example.reverse("rev", named);
example.reverse("rev", again);
const unnamed = example.upper(entry);
const blank = new Command({
  id: "", module: "example", command: "upper", input: entry, returns: "string",
});
const trickle = debug.trickle("t", named, { count: 2, delay_ms: 5 });
const suggest = divvun.suggest("s", unnamed, { model_path: "g.hfst" });
const sentences = cg3.sentences("sent", entry);

const idOf = (command: Command) =>
  [..._current.entries()].find(([, c]) => c === command)?.[0];
const ids = [..._current.keys()];
const unnamedId = idOf(unnamed);
const blankId = idOf(blank);
const refs = {
  command: new Ref(trickle),
  ref: new Ref(new Ref(trickle)),
  entry: new Ref(entry),
};
_current.clear();
let stray = null;
try {
  new Ref(trickle);
} catch (error) {
  stray = (error as Error).message;
}
console.log(JSON.stringify({
  entry, named, trickle, suggest, sentences, ids, unnamedId, blankId, refs, stray,
}));
"#;

/// What [`COMMANDS`] prints, and what it writes on standard error.
#[cfg(all(feature = "deno", feature = "mod-divvun"))]
fn commands() -> (serde_json::Value, String) {
    let (ran, stdout, stderr) = deno("run", COMMANDS);
    assert!(ran, "{stderr}");
    (serde_json::from_str(&stdout).unwrap(), stderr)
}

#[cfg(all(feature = "deno", feature = "mod-divvun"))]
fn are_pipeline_json(made: serde_json::Value) -> Result<(), String> {
    let entry = serde_json::json!({ "type": "entry", "value_type": "string" });
    ensure!(
        made["entry"] == entry,
        "entry was {}, want {entry}",
        made["entry"]
    );
    let want_named = serde_json::json!({
        "type": "command",
        "module": "example",
        "command": "reverse",
        "input": entry,
        "returns": "string"
    });
    ensure!(
        made["named"] == want_named,
        "named was {}, want {want_named}",
        made["named"]
    );
    ensure!(
        made["trickle"]["input"] == made["named"],
        "trickle input was {}, want {}",
        made["trickle"]["input"],
        made["named"]
    );
    let want_args = serde_json::json!({
        "count": { "type": "int", "value": 2 },
        "delay_ms": { "type": "int", "value": 5 }
    });
    ensure!(
        made["trickle"]["args"] == want_args,
        "trickle args were {}, want {want_args}",
        made["trickle"]["args"]
    );
    Ok(())
}

// [spec:drt:def:ts-api.core+1/test]
#[cfg(all(feature = "deno", feature = "mod-divvun"))]
#[test]
fn commands_entries_and_args_are_pipeline_json() -> Result<(), String> {
    fn step() -> serde_json::Value {
        commands().0
    }
    are_pipeline_json(step())
}

#[cfg(all(feature = "deno", feature = "mod-divvun"))]
fn made_from_options(made: serde_json::Value) -> Result<(), String> {
    let suggest = &made["suggest"];
    ensure!(suggest["config"] == "SuggestConfig", "config: {suggest}");
    ensure!(suggest["kind"] == "suggest", "kind: {suggest}");
    ensure!(suggest["returns"] == "json", "returns: {suggest}");
    let want_suggest_args =
        serde_json::json!({ "model_path": { "type": "path", "value": "g.hfst" } });
    ensure!(
        suggest["args"] == want_suggest_args,
        "suggest args: {}",
        suggest["args"]
    );
    let want_sentences_args = serde_json::json!({ "mode": { "type": "string" } });
    ensure!(
        made["sentences"]["args"] == want_sentences_args,
        "options left out are {{}}, got {}",
        made["sentences"]["args"]
    );
    Ok(())
}

// [spec:drt:def:ts-api.command-fn+3/test]
#[cfg(all(feature = "deno", feature = "mod-divvun"))]
#[test]
fn command_functions_make_commands_of_their_options() -> Result<(), String> {
    fn step() -> serde_json::Value {
        commands().0
    }
    made_from_options(step())
}

#[cfg(all(feature = "deno", feature = "mod-divvun"))]
fn recorded_under_free_ids([made, stderr]: [serde_json::Value; 2]) -> Result<(), String> {
    let stderr = stderr.as_str().ok_or("stderr was not a string")?;
    let ids: Vec<&str> = made["ids"]
        .as_array()
        .ok_or("ids was not an array")?
        .iter()
        .map(|id| id.as_str().ok_or("id was not a string"))
        .collect::<Result<_, _>>()?;
    let unnamed = made["unnamedId"].as_str().ok_or("unnamedId missing")?;
    let blank = made["blankId"].as_str().ok_or("blankId missing")?;
    ensure!(
        ids == ["rev", "rev_1", "rev_2", unnamed, blank, "t", "s", "sent"],
        "ids: {ids:?}"
    );
    let hex = |id: &str| !id.is_empty() && id.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
    ensure!(hex(unnamed) && hex(blank), "{ids:?}");
    for renamed in ["rev_1", "rev_2"] {
        let warning = format!("duplicate pipeline ID \"rev\" renamed to \"{renamed}\"");
        ensure!(stderr.contains(&warning), "{stderr}");
    }

    let kept = |name: &str| {
        made[name]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };
    for key in ["config", "args", "kind", "schema"] {
        ensure!(
            !kept("named").contains(&key.to_string()),
            "named keeps {key}"
        );
    }
    ensure!(
        kept("suggest").contains(&"config".to_string()),
        "suggest lacks config"
    );
    ensure!(
        !kept("suggest").contains(&"schema".to_string()),
        "schema is never kept"
    );
    Ok(())
}

// [spec:drt:req:ts-api.core.registry/test]
#[cfg(all(feature = "deno", feature = "mod-divvun"))]
#[test]
fn commands_are_recorded_under_free_ids() -> Result<(), String> {
    fn step() -> [serde_json::Value; 2] {
        let (made, stderr) = commands();
        [made, serde_json::Value::String(stderr)]
    }
    recorded_under_free_ids(step())
}

#[cfg(all(feature = "deno", feature = "mod-divvun"))]
fn refs_match(made: serde_json::Value) -> Result<(), String> {
    let to = |id: &str| serde_json::json!({ "type": "ref", "ref": id });
    ensure!(
        made["refs"]["command"] == to("t"),
        "command ref: {}",
        made["refs"]
    );
    ensure!(
        made["refs"]["ref"] == to("t"),
        "ref to ref: {}",
        made["refs"]
    );
    ensure!(
        made["refs"]["entry"] == to("#/entry"),
        "entry ref: {}",
        made["refs"]
    );
    let stray = made["stray"]
        .as_str()
        .ok_or("a Ref to an unrecorded command throws")?;
    ensure!(
        stray.starts_with("Command not found in pipeline registry"),
        "{stray}"
    );
    Ok(())
}

// [spec:drt:def:ts-api.core.ref/test]
#[cfg(all(feature = "deno", feature = "mod-divvun"))]
#[test]
fn refs_name_commands_refs_and_the_entry() -> Result<(), String> {
    fn step() -> serde_json::Value {
        commands().0
    }
    refs_match(step())
}

#[cfg(feature = "deno")]
fn starts_empty_registry(definition: serde_json::Value) -> Result<(), String> {
    let ids = |name: &str| -> Result<Vec<String>, String> {
        let mut ids: Vec<String> = definition["pipelines"][name]["commands"]
            .as_object()
            .ok_or_else(|| format!("missing commands for {name}"))?
            .keys()
            .cloned()
            .collect();
        ids.sort();
        Ok(ids)
    };
    let first = ids("first")?;
    let second = ids("second")?;
    ensure!(first == ["rev"], "first ids: {first:?}");
    ensure!(second == ["other", "rev"], "second ids: {second:?}");
    Ok(())
}

// [spec:drt:def:ts-api.core+1/test]
#[cfg(feature = "deno")]
#[test]
fn each_pipeline_function_starts_an_empty_registry() -> Result<(), String> {
    fn step() -> serde_json::Value {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("pipeline.ts"),
            r#"import * as example from "./.divvun-rt/example.ts";
import { Command, StringEntry } from "./.divvun-rt/mod.ts";

export default function first(entry: StringEntry): Command {
  return example.reverse("rev", entry);
}

export function second(entry: StringEntry): Command {
  return example.upper("rev", example.reverse("other", entry));
}
"#,
        )
        .expect("write pipeline.ts");

        super::pipeline::dump_ast(dir.path()).expect("dump_ast")
    }
    starts_empty_registry(step())
}

#[cfg(all(feature = "deno", feature = "mod-cg3"))]
fn type_checked(error: Option<String>) -> Result<(), String> {
    match error {
        None => Ok(()),
        Some(output) => Err(output),
    }
}

// [spec:drt:def:ts-api.command-fn+3/test]
#[cfg(all(feature = "deno", feature = "mod-cg3"))]
#[test]
fn overloads_type_check_with_and_without_an_id() -> Result<(), String> {
    fn step() -> Option<String> {
        let script = r#"
import { Command, StringEntry } from "./.divvun-rt/mod.ts";
import * as cg3 from "./.divvun-rt/cg3.ts";
import * as debug from "./.divvun-rt/debug.ts";
import * as example from "./.divvun-rt/example.ts";

const entry = new StringEntry();
const made: Command[] = [
  example.reverse("rev", entry),
  example.reverse(entry),
  debug.trickle("t", entry, { count: 1, delay_ms: 0 }),
  debug.trickle(entry, { count: 1, delay_ms: 0 }),
  cg3.sentences(entry),
  cg3.sentences("s", entry, {}),
  cg3.sentences(entry, { mode: "split" }),
];
// @ts-expect-error trickle's options must be given
debug.trickle(entry);
// @ts-expect-error an int is a number
debug.trickle(entry, { count: "1", delay_ms: 0 });
// @ts-expect-error a string is a string
cg3.sentences(entry, { mode: 1 });
// @ts-expect-error reverse takes no options
example.reverse(entry, {});
console.log(made.length);
"#;
        let (checked, stdout, stderr) = deno("check", script);
        if checked {
            None
        } else {
            Some(format!("{stdout}{stderr}"))
        }
    }
    type_checked(step())
}
