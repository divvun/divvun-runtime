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
// [spec:drt:req:ts-api.generate]
/// Writes the pipeline-authoring API to `output_path`, as `divvun-runtime
/// sync` writes it to `.divvun-rt`: `mod.ts`, which is `init.ts` without the
/// runtime's spec annotations, and one file per module of the runtime, each
/// with a function per command.
pub fn generate<P: AsRef<Path>>(output_path: P) -> std::io::Result<()> {
    let output_path = output_path.as_ref();
    std::fs::create_dir_all(output_path)?;

    std::fs::write(output_path.join("mod.ts"), &*MOD_TS)?;

    for module in crate::modules::get_modules().iter() {
        let ts_fn = output_path.join(module.name).with_extension("ts");

        std::fs::write(
            &ts_fn,
            generate_ts(&module)
                .map_err(|_| std::io::Error::new(std::io::ErrorKind::Other, "format failed"))?,
        )?;
    }

    Ok(())
}

// [spec:drt:req:ts-api.package]
/// Writes the pipeline-authoring API as a TypeScript package that
/// documentation tools read: `mod.ts`, a file per module that exports one
/// namespace of the module's name holding what [`generate`] writes for it,
/// an `index.ts` that exports all of them, a `tsconfig.json`, and a
/// `package.json` at `version`.
///
/// A pipeline imports each module file as a namespace of its own. One
/// entry cannot re-export the files [`generate`] writes that way for every
/// documentation tool, and two modules export the same names (`divvun` and
/// `spell` both have `suggest`), so here each file declares its namespace
/// itself.
pub fn generate_package<P: AsRef<Path>>(output_path: P, version: &str) -> std::io::Result<()> {
    let output_path = output_path.as_ref();
    std::fs::create_dir_all(output_path)?;
    std::fs::write(output_path.join("mod.ts"), &*MOD_TS)?;

    let mut modules: Vec<&Module> = crate::modules::get_modules().iter().collect();
    modules.sort_unstable_by_key(|module| module.name);
    let mut index = String::from(PACKAGE_INDEX_HEADER);
    index.push_str("export * from \"./mod.ts\";\n");
    for module in modules {
        let body = generate_body(module).map_err(|_| std::io::Error::other("format failed"))?;
        let mut file = format!("{TS_HEADER}export namespace {} {{\n", module.name);
        for line in body.trim_end().lines() {
            if !line.is_empty() {
                file.push_str("    ");
            }
            file.push_str(line);
            file.push('\n');
        }
        file.push_str("}\n");
        std::fs::write(output_path.join(module.name).with_extension("ts"), file)?;
        index.push_str(&format!("export * from \"./{}.ts\";\n", module.name));
    }
    std::fs::write(output_path.join("index.ts"), index)?;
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

const PACKAGE_TSCONFIG: &str = r#"{
  "compilerOptions": {
    "target": "ES2022",
    "module": "ES2022",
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

// [spec:drt:req:ts-api.generate]
fn generate_ts(module: &Module) -> Result<String, std::fmt::Error> {
    Ok(format!("{TS_HEADER}{}", generate_body(module)?))
}

// [spec:drt:def:ts-api.command-fn]
// [spec:drt:req:ts-api.jsdoc]
/// A module's interfaces and command functions, without the import of
/// `mod.ts` they need.
fn generate_body(module: &Module) -> Result<String, std::fmt::Error> {
    let mut s = String::new();

    // Generate struct interfaces for this module
    for struct_def in crate::modules::get_structs() {
        if struct_def.module == module.name {
            // Extract doc comment from Shape if available
            if let Some(shape) = struct_def.shape {
                if !shape.doc.is_empty() {
                    writeln!(&mut s, "/**")?;
                    for line in shape.doc {
                        writeln!(&mut s, " *{}", line)?;
                    }
                    writeln!(&mut s, " */")?;
                }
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
        // Generate options interface if there are arguments
        if !command.args.is_empty() {
            writeln!(
                &mut s,
                "export interface {}Options {{",
                command
                    .name
                    .chars()
                    .next()
                    .unwrap()
                    .to_uppercase()
                    .collect::<String>()
                    + &command.name[1..]
            )?;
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
        if let Some(shape) = command.shape {
            if !shape.doc.is_empty() {
                writeln!(&mut s, "/**")?;
                for line in shape.doc {
                    writeln!(&mut s, " *{}", line)?;
                }
                writeln!(&mut s, " */")?;
            }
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
            // With options object
            let options_type = format!(
                "{}Options",
                command
                    .name
                    .chars()
                    .next()
                    .unwrap()
                    .to_uppercase()
                    .collect::<String>()
                    + &command.name[1..]
            );
            writeln!(
                &mut s,
                "export function {}(id: string, input: PipelineValue, options: {}): Command;",
                command.name, options_type
            )?;
            writeln!(
                &mut s,
                "export function {}(input: PipelineValue, options: {}): Command;",
                command.name, options_type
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
            // With options object
            let options_type = format!(
                "{}Options",
                command
                    .name
                    .chars()
                    .next()
                    .unwrap()
                    .to_uppercase()
                    .collect::<String>()
                    + &command.name[1..]
            );
            writeln!(
                &mut s,
                "export function {}(arg1: string | PipelineValue, arg2: PipelineValue | {}, arg3?: {}): Command {{",
                command.name, options_type, options_type
            )?;
            writeln!(&mut s, "    const hasId = typeof arg1 === 'string';")?;
            writeln!(&mut s, "    const id = hasId ? arg1 : undefined;")?;
            writeln!(
                &mut s,
                "    const input = hasId ? arg2 as PipelineValue : arg1 as PipelineValue;"
            )?;
            writeln!(
                &mut s,
                "    const options = hasId ? arg3! : arg2 as {};",
                options_type
            )?;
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
// [spec:drt:req:ts-api.generate]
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

// [spec:drt:def:ts-api.command-fn]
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
            Ty::ArrayString => "string[]".to_string(),
            Ty::ArrayBytes => "Uint8Array[]".to_string(),
            Ty::MapPath => "Record<string, string>".to_string(),
            Ty::MapString => "Record<string, string>".to_string(),
            Ty::MapBytes => "Record<string, Uint8Array>".to_string(),
            Ty::Struct(name) => name.to_string(),
        }
    }
}

#[test]
fn lol() {
    generate("./lol_ts").unwrap();
}

// [spec:drt:req:ts-api.generate/test]
/// Every name the generated module files import from `./mod.ts` (via
/// `TS_HEADER`) must actually be exported by `mod.ts` (i.e. `init.ts`/
/// `INDEX_TS`). Otherwise `deno check` on a synced bundle fails with TS2305.
/// This guards against renames that touch `ts.rs` but miss `init.ts` (the
/// `Input` → `PipelineValue` rename did exactly that).
#[test]
fn header_imports_are_exported_by_mod_ts() {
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
        .expect("TS_HEADER should import a { ... } list from ./mod.ts");

    let exported: std::collections::HashSet<&str> = INDEX_TS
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

    for name in imported {
        assert!(
            exported.contains(name),
            "TS_HEADER imports `{name}` from ./mod.ts, but init.ts (mod.ts) does not export it"
        );
    }
}

// [spec:drt:req:ts-api.package/test]
#[test]
fn a_package_exports_every_module_as_a_namespace() {
    let dir = tempfile::tempdir().unwrap();
    generate_package(dir.path(), "1.2.3").unwrap();
    let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();

    let index = read("index.ts");
    assert!(index.contains("export * from \"./mod.ts\";"), "{index}");
    for module in crate::modules::get_modules().iter() {
        let file = format!("{}.ts", module.name);
        assert!(
            index.contains(&format!("export * from \"./{file}\";")),
            "{index}"
        );
        let namespace = format!("export namespace {} {{", module.name);
        assert!(
            read(&file).contains(&namespace),
            "{file} declares no namespace"
        );
    }
    assert_eq!(read("mod.ts"), *MOD_TS);
    assert!(read("package.json").contains("\"version\": \"1.2.3\""));
}

// [spec:drt:req:ts-api.generate.no-annotations/test]
#[test]
fn mod_ts_carries_no_spec_annotations() {
    let dir = tempfile::tempdir().unwrap();
    generate(dir.path()).unwrap();
    let mod_ts = std::fs::read_to_string(dir.path().join("mod.ts")).unwrap();
    assert!(INDEX_TS.contains("[spec:drt:"), "init.ts is annotated");
    assert!(!mod_ts.contains("[spec:"), "{mod_ts}");
    assert!(mod_ts.contains("export class StringEntry"), "{mod_ts}");
}
