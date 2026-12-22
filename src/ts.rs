//! The TypeScript API that pipelines are written in, generated from the
//! modules and commands this build has: `divvun-runtime sync` writes it to
//! a pipeline's `.divvun-rt` directory. Each command's doc comment, and the
//! doc comments of its arguments' fields, become the JSDoc of its
//! TypeScript function.

use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;

use once_cell::sync::Lazy;

use crate::modules::{CommandDef, Module};

#[cfg(feature = "deno")]
pub mod pipeline;

#[cfg(all(test, feature = "mod-cg3"))]
mod optional_options_tests;

// [spec:drt:def:ts-api+1]
/// Every command this build has, by its module's name and then its own.
pub static MODULES: once_cell::sync::Lazy<HashMap<String, HashMap<String, CommandDef>>> =
    Lazy::new(|| {
        let mut m = HashMap::new();

        for module in crate::modules::get_modules().iter() {
            m.insert(
                module.name.to_string(),
                module
                    .commands
                    .iter()
                    .map(|command| (command.name.to_string(), command.clone()))
                    .collect::<HashMap<_, _>>(),
            );
        }
        m
    });

// [spec:drt:def:ts-api+1]
// [spec:drt:req:ts-api.generate+1]
// [spec:drt:req:ts-api.generate.no-annotations]
// [spec:drt:req:cli.concurrent]
/// Writes the pipeline-authoring API to `output_path`, as `divvun-runtime
/// sync` writes it to `.divvun-rt`: `mod.ts`, which is `init.ts` without the
/// runtime's spec annotations, and one file per module of the runtime, each
/// with a function per command. It removes every other file there.
///
/// Any number of processes may generate into one directory and read from it
/// at once: a file already as it would be written is left alone, any other
/// is replaced whole, and the directory is never deleted.
pub fn generate<P: AsRef<Path>>(output_path: P) -> std::io::Result<()> {
    write_files(output_path.as_ref(), &generated_files()?)
}

// [spec:drt:req:ts-api.generate+1]
/// The files [`generate`] writes, by name: `mod.ts` first, then one per
/// module.
fn generated_files() -> std::io::Result<Vec<(String, String)>> {
    let mut files = vec![("mod.ts".to_string(), MOD_TS.clone())];
    for module in crate::modules::get_modules().iter() {
        let ts = generate_ts(module).map_err(|_| std::io::Error::other("format failed"))?;
        files.push((format!("{}.ts", module.name), ts));
    }
    Ok(files)
}

/// Ends the name of a file [`write_files`] writes before renaming it into
/// place.
const PENDING_SUFFIX: &str = ".pending";

/// How long a pending file may go unrenamed before [`write_files`] takes it
/// to be left by a process that died writing it.
const PENDING_ABANDONED_AFTER: std::time::Duration = std::time::Duration::from_secs(60);

// [spec:drt:req:ts-api.generate+1]
// [spec:drt:req:cli.concurrent]
/// Makes the files directly in `dir` the `files` given, by name and
/// content, so that whoever reads one at any moment finds it whole.
fn write_files(dir: &Path, files: &[(String, String)]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, content) in files {
        let path = dir.join(name);
        match std::fs::read(&path) {
            Ok(old) if old == content.as_bytes() => continue,
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let pending = pending_path(dir, name);
        let written =
            std::fs::write(&pending, content).and_then(|()| std::fs::rename(&pending, &path));
        if let Err(e) = written {
            let _ = std::fs::remove_file(&pending);
            return Err(e);
        }
    }

    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if files
            .iter()
            .any(|(kept, _)| entry.file_name() == kept.as_str())
        {
            continue;
        }
        // Another generation may have renamed or removed it since.
        match remove_stray(&entry) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

// [spec:drt:req:ts-api.generate+1]
/// Removes the file `entry` names from a directory [`write_files`] writes,
/// unless it is a directory, or a pending file young enough that another
/// generation may still rename it into place.
fn remove_stray(entry: &std::fs::DirEntry) -> std::io::Result<()> {
    let metadata = entry.metadata()?;
    if metadata.is_dir() {
        return Ok(());
    }
    let pending = entry
        .file_name()
        .to_string_lossy()
        .ends_with(PENDING_SUFFIX);
    if pending && metadata.modified()?.elapsed().unwrap_or_default() < PENDING_ABANDONED_AFTER {
        return Ok(());
    }
    std::fs::remove_file(entry.path())
}

/// A name in `dir` for the next content of its file `name`, which no other
/// writer, in this process or another, uses at the same time.
fn pending_path(dir: &Path, name: &str) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    dir.join(format!(
        ".{name}.{}.{n}{PENDING_SUFFIX}",
        std::process::id()
    ))
}

// [spec:drt:req:ts-api.package+2]
/// Writes the pipeline-authoring API as a TypeScript package that
/// documentation tools read: the files [`generate`] writes, an `index.ts`
/// that exports what `mod.ts` exports and each module file as a namespace of
/// the module's name, as a pipeline imports it, a `tsconfig.json`, and a
/// `package.json` at `version`.
///
/// Two modules export the same names (`divvun` and `spell` both have
/// `suggest`), so `index.ts` exports a module file's names only within its
/// namespace.
pub fn generate_package<P: AsRef<Path>>(output_path: P, version: &str) -> std::io::Result<()> {
    let output_path = output_path.as_ref();
    std::fs::create_dir_all(output_path)?;
    for (name, content) in generated_files()? {
        std::fs::write(output_path.join(name), content)?;
    }
    std::fs::write(output_path.join("index.ts"), package_index())?;
    std::fs::write(output_path.join("tsconfig.json"), PACKAGE_TSCONFIG)?;
    std::fs::write(
        output_path.join("package.json"),
        PACKAGE_JSON.replace("{version}", version),
    )?;
    Ok(())
}

const PACKAGE_INDEX_HEADER: &str = r#"/**
 * The API a pipeline is written in. A pipeline is a TypeScript function
 * that takes an {@link Entry} and returns the {@link Command} whose output
 * is the pipeline's: each command function of a module, such as
 * `hfst.tokenize`, adds a step that runs that command on its input.
 *
 * `divvun-runtime sync` writes this API to `.divvun-rt/`, where a pipeline
 * imports `mod.ts` and each module it uses:
 *
 * ```ts
 * import { Command, StringEntry } from "./.divvun-rt/mod.ts";
 * import * as hfst from "./.divvun-rt/hfst.ts";
 *
 * export default function tokenize(entry: StringEntry): Command {
 *   return hfst.tokenize(entry, { model_path: "tokeniser.pmhfst" });
 * }
 * ```
 *
 * @module
 */
"#;

// [spec:drt:req:ts-api.package+2]
/// The package's `index.ts`, whose namespaces come in the order of the
/// modules' names because [`get_modules`](crate::modules::get_modules) gives
/// the modules in that order.
fn package_index() -> String {
    let mut index = String::from(PACKAGE_INDEX_HEADER);
    index.push_str("export * from \"./mod.ts\";\n");
    for module in crate::modules::get_modules() {
        let name = module.name;
        index.push_str(&format!(
            "\n/**\n * The `{name}` module's commands and types, which a pipeline imports with\n * `import * as {name} from \"./.divvun-rt/{name}.ts\"`.\n */\nexport * as {name} from \"./{name}.ts\";\n"
        ));
    }
    index
}

// [spec:drt:req:ts-api.package.tsconfig]
/// Deno takes `ESNext` for `module` but not `ES2022`, which it reads as
/// `NodeNext`, and then refuses `bundler` resolution.
const PACKAGE_TSCONFIG: &str = r#"{
  "compilerOptions": {
    "target": "ES2022",
    "module": "ESNext",
    "moduleResolution": "bundler",
    "lib": ["ES2022", "DOM"],
    "strict": true,
    "allowImportingTsExtensions": true,
    "noEmit": true
  },
  "files": ["index.ts"]
}
"#;

const PACKAGE_JSON: &str = r#"{
  "name": "@divvun/runtime-pipeline",
  "version": "{version}",
  "description": "The API Divvun Runtime pipelines are written in: a function for each command of each module, and the types that connect them.",
  "license": "MIT OR Apache-2.0",
  "type": "module",
  "private": true
}
"#;

// [spec:drt:req:ts-api.jsdoc]
/// The doc comment of the field `name` of `shape`'s struct, as JSDoc on one
/// line, or none.
fn field_doc(shape: Option<&'static facet::Shape>, name: &str) -> Option<String> {
    let facet::Type::User(facet::UserType::Struct(struct_type)) = shape?.ty else {
        return None;
    };
    let field = struct_type.fields.iter().find(|f| f.name == name)?;
    if field.doc.is_empty() {
        return None;
    }
    Some(
        field
            .doc
            .iter()
            .map(|line| line.trim())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

// [spec:drt:req:ts-api.generate+1]
fn generate_ts(module: &Module) -> Result<String, std::fmt::Error> {
    Ok(format!("{TS_HEADER}{}", generate_body(module)?))
}

// [spec:drt:def:ts-api.command-fn+3]
// [spec:drt:req:ts-api.command-fn.optional-options]
// [spec:drt:req:ts-api.jsdoc]
/// A module's interfaces and command functions, without the import of
/// `mod.ts` they need.
fn generate_body(module: &Module) -> Result<String, std::fmt::Error> {
    let mut s = String::new();

    // Generate struct interfaces for this module
    for struct_def in crate::modules::get_structs() {
        if struct_def.module == module.name {
            // Extract doc comment from Shape if available
            if let Some(shape) = struct_def.shape
                && !shape.doc.is_empty()
            {
                writeln!(&mut s, "/**")?;
                for line in shape.doc {
                    writeln!(&mut s, " *{}", line)?;
                }
                writeln!(&mut s, " */")?;
            }

            writeln!(&mut s, "export interface {} {{", struct_def.name)?;

            // Use Shape field information if available for better docs
            if let Some(shape) = struct_def.shape {
                if let facet::Type::User(facet::UserType::Struct(struct_type)) = shape.ty {
                    for facet_field in struct_type.fields {
                        // Determine if field is optional
                        let optional_marker = if struct_def
                            .fields
                            .iter()
                            .find(|f| f.name == facet_field.name)
                            .map(|f| f.optional)
                            .unwrap_or(false)
                        {
                            "?"
                        } else {
                            ""
                        };

                        // Add field doc comment if available
                        if !facet_field.doc.is_empty() {
                            write!(&mut s, "    /**")?;
                            for line in facet_field.doc {
                                write!(&mut s, "{}", line)?;
                            }
                            writeln!(&mut s, " */")?;
                        }

                        // Find matching TypeScript type from our field definitions
                        let ts_type = struct_def
                            .fields
                            .iter()
                            .find(|f| f.name == facet_field.name)
                            .map(|f| f.ty)
                            .unwrap_or("any");

                        writeln!(
                            &mut s,
                            "    {}{}: {};",
                            facet_field.name, optional_marker, ts_type
                        )?;
                    }
                }
            } else {
                // Fallback to original field iteration if no Shape
                for field in struct_def.fields {
                    let optional_marker = if field.optional { "?" } else { "" };
                    writeln!(
                        &mut s,
                        "    {}{}: {};",
                        field.name, optional_marker, field.ty
                    )?;
                }
            }

            writeln!(&mut s, "}}\n")?;
        }
    }

    for command in module.commands {
        let (first, rest) = command
            .name
            .split_at(command.name.chars().next().map_or(0, char::len_utf8));
        let options_type = format!("{}{rest}Options", first.to_uppercase());
        // Options none of which must be given can be left out altogether.
        let options_marker = if command.args.iter().all(|arg| arg.optional) {
            "?"
        } else {
            ""
        };

        // Generate options interface if there are arguments
        if !command.args.is_empty() {
            writeln!(&mut s, "export interface {options_type} {{")?;
            for arg in command.args {
                let optional_marker = if arg.optional { "?" } else { "" };
                if let Some(doc) = field_doc(command.shape, arg.name) {
                    writeln!(&mut s, "    /** {} */", doc)?;
                }
                writeln!(
                    &mut s,
                    "    {}{}: {};",
                    arg.name,
                    optional_marker,
                    arg.ty.as_ts_type()
                )?;
            }
            writeln!(&mut s, "}}\n")?;
        }

        // Generate command function JSDoc from command struct's doc comments
        if let Some(shape) = command.shape
            && !shape.doc.is_empty()
        {
            writeln!(&mut s, "/**")?;
            for line in shape.doc {
                writeln!(&mut s, " *{}", line)?;
            }
            writeln!(&mut s, " */")?;
        }

        // Generate overload signatures
        if command.args.is_empty() {
            // No options needed
            writeln!(
                &mut s,
                "export function {}(id: string, input: PipelineValue): Command;",
                command.name
            )?;
            writeln!(
                &mut s,
                "export function {}(input: PipelineValue): Command;",
                command.name
            )?;
        } else {
            writeln!(
                &mut s,
                "export function {}(id: string, input: PipelineValue, options{options_marker}: {options_type}): Command;",
                command.name
            )?;
            writeln!(
                &mut s,
                "export function {}(input: PipelineValue, options{options_marker}: {options_type}): Command;",
                command.name
            )?;
        }

        // Generate implementation
        if command.args.is_empty() {
            // Simple case: no options
            writeln!(
                &mut s,
                "export function {}(arg1: string | PipelineValue, arg2?: PipelineValue): Command {{",
                command.name
            )?;
            writeln!(&mut s, "    const hasId = typeof arg1 === 'string';")?;
            writeln!(&mut s, "    const id = hasId ? arg1 : undefined;")?;
            writeln!(
                &mut s,
                "    const input = hasId ? arg2! : arg1 as PipelineValue;"
            )?;
        } else {
            writeln!(
                &mut s,
                "export function {}(arg1: string | PipelineValue, arg2{options_marker}: PipelineValue | {options_type}, arg3?: {options_type}): Command {{",
                command.name
            )?;
            writeln!(&mut s, "    const hasId = typeof arg1 === 'string';")?;
            writeln!(&mut s, "    const id = hasId ? arg1 : undefined;")?;
            writeln!(
                &mut s,
                "    const input = hasId ? arg2 as PipelineValue : arg1 as PipelineValue;"
            )?;
            if options_marker.is_empty() {
                writeln!(
                    &mut s,
                    "    const options = hasId ? arg3! : arg2 as {options_type};"
                )?;
            } else {
                writeln!(
                    &mut s,
                    "    const options: {options_type} = (hasId ? arg3 : arg2 as {options_type} | undefined) ?? {{}};"
                )?;
            }
        }

        writeln!(&mut s, "    return new Command({{")?;
        writeln!(&mut s, "        id,")?;
        writeln!(&mut s, "        module: \"{}\",", module.name)?;
        writeln!(&mut s, "        command: \"{}\",", command.name)?;
        writeln!(&mut s, "        input,")?;

        // The runtime type tag; a schema, when there is one, rides along in its
        // own field below.
        writeln!(
            &mut s,
            "        returns: \"{}\",",
            command.returns.as_dr_type()
        )?;

        if let Some(schema) = command.schema {
            writeln!(&mut s, "        schema: \"{}\",", schema)?;
        }
        if let Some(config) = command.config {
            writeln!(&mut s, "        config: \"{}\",", config)?;
        }
        if let Some(kind) = command.kind {
            writeln!(&mut s, "        kind: \"{}\",", kind)?;
        }
        if !command.args.is_empty() {
            writeln!(&mut s, "        args: {{")?;
            for arg in command.args {
                writeln!(
                    &mut s,
                    "            {}: new Arg(\"{}\", options.{}),",
                    arg.name,
                    arg.ty.as_dr_type(),
                    arg.name
                )?;
            }
            writeln!(&mut s, "        }}")?;
        }
        writeln!(&mut s, "    }});")?;
        writeln!(&mut s, "}}\n")?;
    }

    Ok(s)
}

// [spec:drt:def:ts-api+1]
// [spec:drt:req:ts-api.generate+1]
const TS_HEADER: &str = r#"import { Arg, Command, PipelineValue } from './mod.ts';

"#;

// [spec:drt:def:ts-api+1]
const INDEX_TS: &str = include_str!("./init.ts");

// [spec:drt:req:ts-api.generate.no-annotations]
/// `init.ts` as a pipeline's `mod.ts` holds it: without the lines that hold
/// nothing but one of the runtime's own spec annotations, `// [spec:…]`,
/// which mean nothing to a pipeline's author.
static MOD_TS: Lazy<String> = Lazy::new(|| {
    INDEX_TS
        .split_inclusive('\n')
        .filter(|line| {
            let line = line.trim();
            !(line.starts_with("// [spec:") && line.ends_with(']'))
        })
        .collect()
});

// Extension trait to convert Rust types to TypeScript types
trait AsTypeScriptType {
    fn as_ts_type(&self) -> String;
    fn as_ts_type_with_schema(&self, schema: Option<&str>) -> String;
}

// [spec:drt:def:ts-api.command-fn+3]
impl AsTypeScriptType for crate::modules::Ty {
    fn as_ts_type(&self) -> String {
        self.as_ts_type_with_schema(None)
    }

    fn as_ts_type_with_schema(&self, schema: Option<&str>) -> String {
        use crate::modules::Ty;
        match self {
            Ty::Path => "string".to_string(),
            Ty::String => "string".to_string(),
            Ty::Json => {
                // Use schema if provided, otherwise default to 'any'
                schema
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "any".to_string())
            }
            Ty::Bytes => "Uint8Array".to_string(),
            Ty::Int => "number".to_string(),
            Ty::Bool => "boolean".to_string(),
            Ty::ArrayString => "string[]".to_string(),
            Ty::ArrayBytes => "Uint8Array[]".to_string(),
            Ty::MapPath => "Record<string, string>".to_string(),
            Ty::MapString => "Record<string, string>".to_string(),
            Ty::MapBytes => "Record<string, Uint8Array>".to_string(),
            Ty::Struct(name) => name.to_string(),
            Ty::Any => "unknown".to_string(),
        }
    }
}

// [spec:drt:req:ts-api.generate+1/test]
/// Every name the generated module files import from `./mod.ts` (via
/// `TS_HEADER`) must actually be exported by `mod.ts` (i.e. `init.ts`/
/// `INDEX_TS`). Otherwise `deno check` on a synced bundle fails with TS2305.
/// This guards against renames that touch `ts.rs` but miss `init.ts` (the
/// `Input` → `PipelineValue` rename did exactly that).
#[test]
fn header_imports_are_exported_by_mod_ts() -> Result<(), String> {
    fn step() -> String {
        let files = generated_files().expect("the bindings generate");
        let (_, mod_ts) = files
            .into_iter()
            .find(|(name, _)| name == "mod.ts")
            .expect("mod.ts");
        mod_ts
    }
    fn assert(mod_ts: String) -> Result<(), String> {
        let imported: Vec<&str> = TS_HEADER
            .split_once('{')
            .and_then(|(_, rest)| rest.split_once('}'))
            .map(|(names, _)| {
                names
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .ok_or("TS_HEADER should import a { ... } list from ./mod.ts")?;

        let exported: std::collections::HashSet<&str> = mod_ts
            .lines()
            .filter_map(|line| {
                let rest = line.trim_start().strip_prefix("export ")?;
                let rest = rest.strip_prefix("abstract ").unwrap_or(rest);
                let mut it = rest.split_whitespace();
                match it.next()? {
                    "type" | "const" | "let" | "class" | "function" | "interface" | "enum" => {
                        it.next()?.split(['(', '<', ':', '=', ';']).next()
                    }
                    _ => None,
                }
            })
            .collect();

        match imported.iter().find(|name| !exported.contains(*name)) {
            Some(name) => Err(format!(
                "TS_HEADER imports `{name}` from ./mod.ts, but init.ts (mod.ts) does not export it"
            )),
            None => Ok(()),
        }
    }
    assert(step())
}

// [spec:drt:req:ts-api.package+2/test]
#[test]
fn a_package_exports_every_module_as_a_namespace() -> Result<(), String> {
    fn step() -> HashMap<String, String> {
        let dir = tempfile::tempdir().unwrap();
        generate_package(dir.path(), "1.2.3").unwrap();
        std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                let name = path.file_name().unwrap().to_str().unwrap().to_string();
                (name, std::fs::read_to_string(&path).unwrap())
            })
            .collect()
    }
    fn assert(files: HashMap<String, String>) -> Result<(), String> {
        let read = |name: &str| files.get(name).ok_or(format!("no {name}"));
        for (name, content) in generated_files().map_err(|e| e.to_string())? {
            if read(&name)? != &content {
                return Err(format!("{name} is not as generate writes it"));
            }
        }
        let index = read("index.ts")?;
        if !index.starts_with(PACKAGE_INDEX_HEADER) {
            return Err(index.clone());
        }
        let star_exports: Vec<&str> = index
            .lines()
            .filter(|line| line.starts_with("export * from"))
            .collect();
        if star_exports != ["export * from \"./mod.ts\";"] {
            return Err(index.clone());
        }
        let mut last = 0;
        for module in crate::modules::get_modules() {
            let name = module.name;
            if read(&format!("{name}.ts"))?.contains("export namespace") {
                return Err(format!("{name}.ts has a namespace of its own"));
            }
            let export = format!(" */\nexport * as {name} from \"./{name}.ts\";\n");
            let at = (index.find(&export)).ok_or(format!(
                "{name} is not exported as a documented namespace: {index}"
            ))?;
            if at <= last {
                return Err(format!("{name} is out of order: {index}"));
            }
            last = at;
        }
        if !read("package.json")?.contains("\"version\": \"1.2.3\"") {
            return Err(format!("package.json: {}", read("package.json")?));
        }
        Ok(())
    }
    assert(step())
}

// [spec:drt:req:ts-api.generate.no-annotations/test]
#[test]
fn mod_ts_carries_no_spec_annotations() -> Result<(), String> {
    fn step() -> String {
        let dir = tempfile::tempdir().unwrap();
        generate(dir.path()).unwrap();
        std::fs::read_to_string(dir.path().join("mod.ts")).unwrap()
    }
    fn assert(mod_ts: String) -> Result<(), String> {
        if !INDEX_TS.contains("[spec:drt:") {
            return Err("init.ts is not annotated, so this shows nothing".into());
        }
        if mod_ts.contains("[spec:") || !mod_ts.contains("export class StringEntry") {
            return Err(mod_ts);
        }
        Ok(())
    }
    assert(step())
}

#[cfg(test)]
mod generate_tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, SystemTime};

    use super::*;

    /// A time no file a test writes was modified at.
    fn long_ago() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)
    }

    fn set_modified(path: &Path, time: SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    // [spec:drt:req:ts-api.generate+1/test]
    #[test]
    fn regenerating_leaves_unchanged_files_untouched() -> Result<(), String> {
        /// Each file in the directory once `generate` wrote there again, and
        /// when it was last modified.
        fn step() -> Vec<(PathBuf, SystemTime)> {
            let dir = tempfile::tempdir().unwrap();
            generate(dir.path()).unwrap();
            let files: Vec<_> = std::fs::read_dir(dir.path())
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect();
            for path in &files {
                set_modified(path, long_ago());
            }

            generate(dir.path()).unwrap();

            (files.into_iter())
                .map(|path| {
                    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
                    (path, modified)
                })
                .collect()
        }
        fn assert(files: Vec<(PathBuf, SystemTime)>) -> Result<(), String> {
            // mod.ts and one file per module.
            let written = crate::modules::get_modules().len() + 1;
            if files.len() != written {
                return Err(format!("{} files, not {written}", files.len()));
            }
            match files.iter().find(|(_, modified)| *modified != long_ago()) {
                Some((path, _)) => Err(format!("{} was written again", path.display())),
                None => Ok(()),
            }
        }
        assert(step())
    }

    // [spec:drt:req:ts-api.generate+1/test]
    #[test]
    fn regenerating_removes_files_it_no_longer_writes() -> Result<(), String> {
        /// What is left of each entry the test put beside a generation, once
        /// `generate` wrote there again.
        fn step() -> Vec<(&'static str, bool)> {
            let dir = tempfile::tempdir().unwrap();
            generate(dir.path()).unwrap();
            let stray = dir.path().join("removed-module.ts");
            std::fs::write(&stray, "export {};\n").unwrap();
            let writing = pending_path(dir.path(), "mod.ts");
            std::fs::write(&writing, "half").unwrap();
            let abandoned = pending_path(dir.path(), "mod.ts");
            std::fs::write(&abandoned, "half").unwrap();
            set_modified(&abandoned, SystemTime::now() - 2 * PENDING_ABANDONED_AFTER);
            std::fs::create_dir(dir.path().join("subdirectory")).unwrap();

            generate(dir.path()).unwrap();

            vec![
                ("the stray module exists", stray.exists()),
                ("the abandoned pending file exists", abandoned.exists()),
                (
                    "a concurrent generation's pending file exists",
                    writing.exists(),
                ),
                (
                    "the subdirectory is a directory",
                    dir.path().join("subdirectory").is_dir(),
                ),
                ("mod.ts is a file", dir.path().join("mod.ts").is_file()),
            ]
        }
        fn assert(left: Vec<(&'static str, bool)>) -> Result<(), String> {
            let expected = [false, false, true, true, true];
            let found: Vec<bool> = left.iter().map(|(_, holds)| *holds).collect();
            if found == expected {
                Ok(())
            } else {
                Err(format!("{left:?}"))
            }
        }
        assert(step())
    }

    // [spec:drt:req:ts-api.generate+1/test]
    // [spec:drt:req:cli.concurrent/test]
    #[test]
    fn readers_never_find_mod_ts_missing_or_partial() -> Result<(), String> {
        /// Our mod.ts and the other one the writers write, and each
        /// different thing a reader found at mod.ts while they wrote.
        fn step() -> serde_json::Value {
            let dir = tempfile::tempdir().unwrap();
            let ours = generated_files().unwrap();
            let mut theirs = ours.clone();
            theirs[0].1.push_str("// Another runtime's mod.ts.\n");
            generate(dir.path()).unwrap();
            let mod_ts = dir.path().join("mod.ts");
            let writing = AtomicBool::new(true);

            let read = std::thread::scope(|scope| {
                let reader = scope.spawn(|| {
                    let mut read = BTreeSet::new();
                    while writing.load(Ordering::Relaxed) || read.is_empty() {
                        read.insert(std::fs::read_to_string(&mod_ts).map_err(|e| e.to_string()));
                    }
                    read
                });
                let writers: Vec<_> = (0..4)
                    .map(|i| {
                        let (dir, theirs) = (dir.path(), &theirs);
                        scope.spawn(move || {
                            for _ in 0..200 {
                                if i % 2 == 0 {
                                    generate(dir).unwrap();
                                } else {
                                    write_files(dir, theirs).unwrap();
                                }
                            }
                        })
                    })
                    .collect();
                for writer in writers {
                    writer.join().unwrap();
                }
                writing.store(false, Ordering::Relaxed);
                reader.join().unwrap()
            });
            serde_json::json!({ "ours": ours[0].1, "theirs": theirs[0].1, "read": read })
        }
        fn assert(seen: serde_json::Value) -> Result<(), String> {
            let whole =
                [&seen["ours"], &seen["theirs"]].map(|text| serde_json::json!({ "Ok": text }));
            let read = seen["read"].as_array().map_or(&[][..], Vec::as_slice);
            if read.is_empty() {
                return Err("the reader read nothing".into());
            }
            match read.iter().find(|found| !whole.contains(found)) {
                Some(found) => Err(format!("a reader found {:.80}", found.to_string())),
                None => Ok(()),
            }
        }
        assert(step())
    }
}

#[cfg(test)]
mod api_tests;
