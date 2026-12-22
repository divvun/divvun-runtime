//! What the attributes accept, and the TypeScript types fields are given.

use std::result::Result;

use quote::quote;
use syn::ItemStruct;

use super::*;

/// What a parser gave for the input it accepts, and what it gave for each
/// input it should refuse: the error, or `None` if it accepted it.
struct Parsed<T> {
    accepted: T,
    refused: Vec<Option<String>>,
}

/// A command's module, name and output, then its kind, schema and config,
/// then its arguments.
type CommandParts = (
    [String; 3],
    [Option<String>; 3],
    Vec<(String, String, bool)>,
);

// [spec:drt:req:module.register+2/test]
#[test]
fn a_command_needs_its_module_name_and_output() -> Result<(), String> {
    fn step() -> Parsed<CommandParts> {
        let attrs = parse_command_attributes(
            &mut quote! {
                module = "m", name = "n", output = "String", kind = "cg3",
                schema = "S", config = "C", args = [a = "Path", b? = "Int"]
            }
            .to_token_iter(),
        )
        .expect("the attributes parse");
        let refused = [
            quote! { name = "n", output = "String" },
            quote! { module = "m", output = "String" },
            quote! { module = "m", name = "n" },
            quote! { module = "m", name = "n", output = "String", colour = "red" },
        ];
        let refused = (refused.into_iter())
            .map(|tokens| {
                let error = parse_command_attributes(&mut tokens.to_token_iter()).err();
                error.map(|e| e.to_string())
            })
            .collect();
        Parsed {
            accepted: (
                [attrs.module, attrs.name, attrs.output],
                [attrs.kind, attrs.schema, attrs.config],
                attrs.args,
            ),
            refused,
        }
    }
    each_attribute_is_read(step())
}

fn each_attribute_is_read(
    Parsed { accepted, refused }: Parsed<CommandParts>,
) -> Result<(), String> {
    let (named, optional, args) = accepted;
    if named != ["m", "n", "String"] {
        return Err(format!("module, name and output: {named:?}"));
    }
    if optional != [Some("cg3".into()), Some("S".into()), Some("C".into())] {
        return Err(format!("kind, schema and config: {optional:?}"));
    }
    let expected = [
        ("a".to_string(), "Path".to_string(), false),
        ("b".to_string(), "Int".to_string(), true),
    ];
    if args != expected {
        return Err(format!("args: {args:?}"));
    }
    let expected = [
        "module attribute required",
        "name attribute required",
        "output attribute required",
        "Unknown attribute",
    ];
    if refused.len() != expected.len() {
        return Err(format!("refusals: {refused:?}"));
    }
    for (expected, error) in expected.into_iter().zip(refused) {
        if !error.as_deref().is_some_and(|e| e.contains(expected)) {
            return Err(format!("expected {expected:?}, got {error:?}"));
        }
    }
    Ok(())
}

// [spec:drt:def:module.struct/test]
#[test]
fn rust_types_map_to_typescript() -> Result<(), String> {
    fn step() -> Vec<(&'static str, String)> {
        let types = [
            "String",
            "&str",
            "str",
            "f64",
            "usize",
            "isize",
            "bool",
            "Vec < u32 >",
            "Vec<Vec<bool>>",
            "HashMap < String , Vec < f32 > >",
            "GrammarErr",
        ];
        (types.into_iter())
            .map(|rust| (rust, map_rust_type_to_ts(rust)))
            .collect()
    }
    fn assert(mapped: Vec<(&'static str, String)>) -> Result<(), String> {
        let expected = [
            ("String", "string"),
            ("&str", "string"),
            ("str", "string"),
            ("f64", "number"),
            ("usize", "number"),
            ("isize", "number"),
            ("bool", "boolean"),
            ("Vec < u32 >", "number[]"),
            ("Vec<Vec<bool>>", "boolean[][]"),
            (
                "HashMap < String , Vec < f32 > >",
                "Record<string, number[]>",
            ),
            ("GrammarErr", "GrammarErr"),
        ];
        if mapped.len() != expected.len() {
            return Err(format!("{mapped:?}"));
        }
        for ((rust, typescript), (want_rust, want)) in mapped.iter().zip(expected) {
            if (*rust, typescript.as_str()) != (want_rust, want) {
                return Err(format!("{rust} maps to {typescript}, not {want}"));
            }
        }
        Ok(())
    }
    assert(step())
}

/// Each field's TypeScript type and whether it is optional, then the modules
/// a struct names.
type StructParts = (
    Vec<Result<(String, bool), String>>,
    Result<Vec<String>, String>,
);

// [spec:drt:def:module.struct/test]
#[test]
fn a_field_is_optional_if_option_or_defaulted() -> Result<(), String> {
    fn step() -> Parsed<StructParts> {
        let item: ItemStruct = syn::parse_quote! {
            struct S {
                a: Option<Vec<u32>>,
                #[serde(default)]
                b: bool,
                #[serde(rename = "see")]
                c: String,
                d: HashMap<String, f64>,
            }
        };
        let fields = (item.fields.iter())
            .map(|f| extract_field_type_info(f).map_err(|e| e.to_string()))
            .collect();
        let module = |tokens: TokenStream2| parse_struct_modules(&mut tokens.to_token_iter());
        let named = module(quote! { module = "divvun" }).map_err(|e| e.to_string());
        let unnamed = module(quote! { name = "divvun" }).err();
        Parsed {
            accepted: (fields, named),
            refused: vec![unnamed.map(|e| e.to_string())],
        }
    }
    each_field_is_typed(step())
}

fn each_field_is_typed(Parsed { accepted, refused }: Parsed<StructParts>) -> Result<(), String> {
    let (fields, module) = accepted;
    let expected = [
        Ok(("number[]".to_string(), true)),
        Ok(("boolean".to_string(), true)),
        Ok(("string".to_string(), false)),
        Ok(("Record<string, number>".to_string(), false)),
    ];
    if fields != expected {
        return Err(format!("fields: {fields:?}"));
    }
    if module != Ok(vec!["divvun".to_string()]) {
        return Err(format!("module: {module:?}"));
    }
    if !matches!(refused.as_slice(), [Some(_)]) {
        return Err(format!("`name = \"divvun\"` names no module: {refused:?}"));
    }
    Ok(())
}

// [spec:drt:def:module.struct.shared/test]
#[test]
fn a_struct_may_name_several_modules() -> Result<(), String> {
    fn step() -> Vec<Result<Vec<String>, String>> {
        [
            quote! { module = "divvun", module = "spell" },
            quote! { module = "divvun", name = "spell" },
        ]
        .into_iter()
        .map(|tokens| parse_struct_modules(&mut tokens.to_token_iter()).map_err(|e| e.to_string()))
        .collect()
    }
    fn assert(parsed: Vec<Result<Vec<String>, String>>) -> Result<(), String> {
        match parsed.as_slice() {
            [Ok(modules), Err(_)] if modules == &["divvun", "spell"] => Ok(()),
            other => Err(format!("parsed {other:?}")),
        }
    }
    assert(step())
}
