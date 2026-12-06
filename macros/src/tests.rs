//! What the attributes accept, and the TypeScript types fields are given.

use quote::quote;
use syn::ItemStruct;

use super::*;

fn command(tokens: TokenStream2) -> ParseResult<CommandAttrs> {
    parse_command_attributes(&mut tokens.to_token_iter())
}

// [spec:drt:req:module.register+2/test]
#[test]
fn a_command_needs_its_module_name_and_output() {
    let attrs = command(quote! {
        module = "m", name = "n", output = "String", kind = "cg3",
        schema = "S", config = "C", args = [a = "Path", b? = "Int"]
    })
    .unwrap();
    assert_eq!(
        (&*attrs.module, &*attrs.name, &*attrs.output),
        ("m", "n", "String")
    );
    let named = (
        attrs.kind.as_deref(),
        attrs.schema.as_deref(),
        attrs.config.as_deref(),
    );
    assert_eq!(named, (Some("cg3"), Some("S"), Some("C")));
    let args = [
        ("a".into(), "Path".into(), false),
        ("b".into(), "Int".into(), true),
    ];
    assert_eq!(attrs.args, args);

    let cases = [
        (
            quote! { name = "n", output = "String" },
            "module attribute required",
        ),
        (
            quote! { module = "m", output = "String" },
            "name attribute required",
        ),
        (
            quote! { module = "m", name = "n" },
            "output attribute required",
        ),
        (
            quote! { module = "m", name = "n", output = "String", colour = "red" },
            "Unknown attribute",
        ),
    ];
    for (tokens, expected) in cases {
        let error = command(tokens).err().unwrap().to_string();
        assert!(error.contains(expected), "{error}");
    }
}

// [spec:drt:def:module.struct/test]
#[test]
fn rust_types_map_to_typescript() {
    let types = [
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
    for (rust, typescript) in types {
        assert_eq!(map_rust_type_to_ts(rust), typescript, "{rust}");
    }
}

// [spec:drt:def:module.struct/test]
#[test]
fn a_field_is_optional_if_option_or_defaulted() {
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
    let fields: Vec<_> = item
        .fields
        .iter()
        .map(|f| extract_field_type_info(f).unwrap())
        .collect();
    let expected = [
        ("number[]".to_string(), true),
        ("boolean".to_string(), true),
        ("string".to_string(), false),
        ("Record<string, number>".to_string(), false),
    ];
    assert_eq!(fields, expected);

    let module = |tokens: TokenStream2| parse_struct_module(&mut tokens.to_token_iter());
    assert_eq!(module(quote! { module = "divvun" }).unwrap(), "divvun");
    assert!(module(quote! { name = "divvun" }).is_err());
}
