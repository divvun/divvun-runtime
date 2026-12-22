use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{Field, Fields, ItemImpl, ItemStruct, Type, parse_macro_input};
use unsynn::*;

// [spec:drt:req:module.register+2]
/// Proc macro for registering command implementations. Its expansion names
/// `crate::modules`, so it works only inside divvun-runtime.
///
/// Usage:
/// ```rust,ignore
/// #[rt_command(
///     module = "divvun",
///     name = "blanktag",
///     output = "String",
///     args = [model_path = "Path"]
/// )]
/// impl Blanktag {
///     // implementation...
/// }
/// ```
#[proc_macro_attribute]
pub fn rt_command(args: TokenStream, input: TokenStream) -> TokenStream {
    let input_impl = parse_macro_input!(input as ItemImpl);

    match expand_divvun_command(args, input_impl) {
        Ok(tokens) => tokens.into(),
        Err(err) => {
            let err_msg = format!("{}", err);
            quote! { compile_error!(#err_msg); }.into()
        }
    }
}

// [spec:drt:req:module.register+2]
// [spec:drt:def:module.arg+3]
fn expand_divvun_command(
    args: TokenStream,
    input_impl: ItemImpl,
) -> std::result::Result<TokenStream2, Box<dyn std::error::Error>> {
    // Convert proc_macro::TokenStream to proc_macro2::TokenStream
    let args2: TokenStream2 = args.into();
    // Parse attributes using unsynn
    let mut token_iter = args2.to_token_iter();
    let attrs = parse_command_attributes(&mut token_iter)?;

    // Get the type being implemented
    let impl_type = match &*input_impl.self_ty {
        Type::Path(type_path) => &type_path.path,
        _ => return Err("Expected path type".into()),
    };

    // Generate the static command definition
    let module = &attrs.module;
    let name = &attrs.name;
    let command_def_name = format!(
        "__{}_{}__COMMAND_DEF",
        module.to_uppercase().replace('-', "_"),
        name.to_uppercase().replace('-', "_")
    );
    let command_def_ident =
        proc_macro2::Ident::new(&command_def_name, proc_macro2::Span::call_site());

    // Convert output type
    let output_ty_token = match attrs.output.as_str() {
        "String" => quote! { crate::modules::Ty::String },
        "Bytes" => quote! { crate::modules::Ty::Bytes },
        "Json" => quote! { crate::modules::Ty::Json },
        "Path" => quote! { crate::modules::Ty::Path },
        "Int" => quote! { crate::modules::Ty::Int },
        "ArrayString" => quote! { crate::modules::Ty::ArrayString },
        "ArrayBytes" => quote! { crate::modules::Ty::ArrayBytes },
        "MapPath" => quote! { crate::modules::Ty::MapPath },
        "MapString" => quote! { crate::modules::Ty::MapString },
        "MapBytes" => quote! { crate::modules::Ty::MapBytes },
        "Any" => quote! { crate::modules::Ty::Any },
        _ => return Err(format!("Unknown output type: {}", attrs.output).into()),
    };

    // Convert argument definitions
    let mut args_tokens = Vec::new();
    for (arg_name, arg_type, is_optional) in &attrs.args {
        let arg_type_token = match arg_type.as_str() {
            "String" => quote! { crate::modules::Ty::String },
            "Bytes" => quote! { crate::modules::Ty::Bytes },
            "Json" => quote! { crate::modules::Ty::Json },
            "Path" => quote! { crate::modules::Ty::Path },
            "Int" => quote! { crate::modules::Ty::Int },
            "Bool" => quote! { crate::modules::Ty::Bool },
            "ArrayString" => quote! { crate::modules::Ty::ArrayString },
            "ArrayBytes" => quote! { crate::modules::Ty::ArrayBytes },
            "MapPath" => quote! { crate::modules::Ty::MapPath },
            "MapString" => quote! { crate::modules::Ty::MapString },
            "MapBytes" => quote! { crate::modules::Ty::MapBytes },
            "Any" => quote! { crate::modules::Ty::Any },
            custom_type => {
                // For custom struct types, use Struct variant with the type name
                quote! { crate::modules::Ty::Struct(#custom_type) }
            }
        };

        args_tokens.push(quote! {
            crate::modules::Arg {
                name: #arg_name,
                ty: #arg_type_token,
                optional: #is_optional,
            }
        });
    }

    // Generate kind token
    let kind_token = if let Some(ref kind_str) = attrs.kind {
        quote! { Some(#kind_str) }
    } else {
        quote! { None }
    };

    // Generate schema token
    let schema_token = if let Some(ref schema_str) = attrs.schema {
        quote! { Some(#schema_str) }
    } else {
        quote! { None }
    };

    // Generate config token
    let config_token = if let Some(ref config_str) = attrs.config {
        quote! { Some(#config_str) }
    } else {
        quote! { None }
    };

    // Generate config_shape token
    let config_shape_token = if let Some(ref config_str) = attrs.config {
        let config_ident = syn::Ident::new(config_str, proc_macro2::Span::call_site());
        quote! { Some(&<#config_ident as ::facet::Facet>::SHAPE) }
    } else {
        quote! { None }
    };

    // A command's `new` builds it as the `Arc<dyn CommandRunner>` the registry
    // calls, which is what `module.register` asks of it, not as `Self`.
    let expanded = quote! {
        #[allow(clippy::new_ret_no_self)]
        #input_impl

        // Generate static command definition
        #[allow(non_upper_case_globals)]
        static #command_def_ident: crate::modules::CommandDef = crate::modules::CommandDef {
            name: #name,
            module: #module,
            args: &[#(#args_tokens),*],
            init: |ctx, kwargs| ::std::boxed::Box::pin(#impl_type::new(ctx, kwargs)),
            returns: #output_ty_token,
            kind: #kind_token,
            schema: #schema_token,
            config: #config_token,
            shape: Some(&<#impl_type as ::facet::Facet>::SHAPE),
            config_shape: #config_shape_token,
        };

        // Submit the command definition to inventory
        inventory::submit! {
            &#command_def_ident
        }
    };

    Ok(expanded)
}

// Simple attribute structure
#[derive(Debug)]
struct CommandAttrs {
    module: String,
    name: String,
    output: String,
    args: Vec<(String, String, bool)>, // name, type, optional
    kind: Option<String>,
    schema: Option<String>,
    config: Option<String>,
}

/// A parse failure, boxed: unsynn's error is large, and a parser returns it
/// through every `?`.
type ParseResult<T> = std::result::Result<T, Box<unsynn::Error>>;

fn fail<T>(token_iter: &mut TokenIter, message: String) -> ParseResult<T> {
    Error::other(None, token_iter, message).map_err(Box::new)
}

// [spec:drt:req:module.register+2]
fn parse_command_attributes(token_iter: &mut TokenIter) -> ParseResult<CommandAttrs> {
    let mut module = None;
    let mut name = None;
    let mut output = None;
    let mut args = Vec::new();
    let mut kind = None;
    let mut schema = None;
    let mut config = None;

    // Parse comma-separated attribute items
    loop {
        // Try to parse an identifier - if it fails, we're done
        let ident: Ident = match token_iter.parse() {
            Ok(ident) => ident,
            Err(_) => break,
        };

        let _eq: Operator<'='> = token_iter.parse()?;

        match ident.to_string().as_str() {
            "module" => {
                let lit: LiteralString = token_iter.parse()?;
                module = Some(lit.as_str().to_string());
            }
            "name" => {
                let lit: LiteralString = token_iter.parse()?;
                name = Some(lit.as_str().to_string());
            }
            "output" => {
                let lit: LiteralString = token_iter.parse()?;
                output = Some(lit.as_str().to_string());
            }
            "kind" => {
                let lit: LiteralString = token_iter.parse()?;
                kind = Some(lit.as_str().to_string());
            }
            "schema" => {
                let lit: LiteralString = token_iter.parse()?;
                schema = Some(lit.as_str().to_string());
            }
            "config" => {
                let lit: LiteralString = token_iter.parse()?;
                config = Some(lit.as_str().to_string());
            }
            "args" => {
                // For args, we expect brackets containing comma-delimited arg definitions
                let group: BracketGroupContaining<CommaDelimitedVec<ArgDefPair>> =
                    token_iter.parse()?;
                for delimited_item in group.content.iter() {
                    let arg_def = &delimited_item.value;
                    let is_optional = arg_def.optional.is_some();
                    args.push((
                        arg_def.name.to_string(),
                        arg_def.ty.as_str().to_string(),
                        is_optional,
                    ));
                }
            }
            _ => return fail(token_iter, "Unknown attribute".to_string()),
        }

        // Try to parse comma separator
        if token_iter.parse::<Operator<','>>().is_ok() {
            continue;
        } else {
            break;
        }
    }

    let module = match module {
        Some(m) => m,
        None => return fail(token_iter, "module attribute required".to_string()),
    };
    let name = match name {
        Some(n) => n,
        None => return fail(token_iter, "name attribute required".to_string()),
    };
    let output = match output {
        Some(o) => o,
        None => return fail(token_iter, "output attribute required".to_string()),
    };

    Ok(CommandAttrs {
        module,
        name,
        output,
        args,
        kind,
        schema,
        config,
    })
}

// Define custom parser for arg definitions
unsynn! {
    struct ArgDefPair {
        name: Ident,
        optional: Option<Operator<'?'>>,
        eq: Operator<'='>,
        ty: LiteralString,
    }
}

// [spec:drt:def:module.struct]
/// Proc macro for registering struct definitions for TypeScript generation.
/// Its expansion names `crate::modules`, so it works only inside
/// divvun-runtime. A struct several modules' commands take names each of
/// them, `module = "divvun", module = "spell"`.
///
/// Usage:
/// ```rust,ignore
/// #[rt_struct(module = "divvun")]
/// #[derive(Clone, Debug, Serialize, Deserialize)]
/// pub struct MyConfig {
///     #[serde(default)]
///     pub optional_field: Option<usize>,
///     pub required_field: String,
/// }
/// ```
#[proc_macro_attribute]
pub fn rt_struct(args: TokenStream, input: TokenStream) -> TokenStream {
    let input_struct = parse_macro_input!(input as ItemStruct);

    match expand_rt_struct(args, input_struct) {
        Ok(tokens) => tokens.into(),
        Err(err) => {
            let err_msg = format!("{}", err);
            quote! { compile_error!(#err_msg); }.into()
        }
    }
}

// [spec:drt:def:module.struct]
// [spec:drt:def:module.struct.shared]
fn expand_rt_struct(
    args: TokenStream,
    input_struct: ItemStruct,
) -> std::result::Result<TokenStream2, Box<dyn std::error::Error>> {
    let struct_name = &input_struct.ident;
    let struct_name_str = struct_name.to_string();

    let args2: TokenStream2 = args.into();
    let mut token_iter = args2.to_token_iter();
    let module_names = parse_struct_modules(&mut token_iter)?;

    // Extract field information
    let fields = match &input_struct.fields {
        Fields::Named(fields_named) => &fields_named.named,
        _ => return Err("rt_struct only supports structs with named fields".into()),
    };

    let mut field_definitions = Vec::new();

    for field in fields {
        let field_name = field
            .ident
            .as_ref()
            .ok_or("Field must have a name")?
            .to_string();

        // Check if field is optional by looking for Option<T> in the type and extract TypeScript type
        let (type_str, is_optional) = extract_field_type_info(field)?;

        field_definitions.push(quote! {
            crate::modules::StructField {
                name: #field_name,
                ty: #type_str,
                optional: #is_optional,
            }
        });
    }

    let definitions = module_names.iter().map(|module_name| {
        let struct_def_ident = quote::format_ident!(
            "__{}_{}_STRUCT_DEF",
            module_name.to_uppercase().replace('-', "_"),
            struct_name_str.to_uppercase()
        );
        quote! {
            #[allow(non_upper_case_globals)]
            static #struct_def_ident: crate::modules::StructDef = crate::modules::StructDef {
                name: #struct_name_str,
                module: #module_name,
                fields: &[#(#field_definitions),*],
                shape: Some(&<#struct_name as ::facet::Facet>::SHAPE),
            };

            inventory::submit! {
                &#struct_def_ident
            }
        }
    });

    Ok(quote! {
        #[derive(::facet::Facet)]
        #input_struct

        #(#definitions)*
    })
}

// [spec:drt:def:module.struct]
fn extract_field_type_info(
    field: &Field,
) -> std::result::Result<(String, bool), Box<dyn std::error::Error>> {
    use syn::{GenericArgument, Type};

    // Check if the field has a #[serde(default)] attribute to help determine optionality
    let has_serde_default = field.attrs.iter().any(|attr| {
        if let Ok(meta) = attr.meta.require_list()
            && meta.path.is_ident("serde")
        {
            return meta.tokens.to_string().contains("default");
        }
        false
    });

    // Extract type information
    let (ts_type, is_option) = match &field.ty {
        Type::Path(type_path) => {
            if let Some(segment) = type_path.path.segments.last() {
                if segment.ident == "Option" {
                    // It's Option<T>, extract T
                    if let syn::PathArguments::AngleBracketed(args) = &segment.arguments {
                        if let Some(GenericArgument::Type(inner_type)) = args.args.first() {
                            let inner_str = quote!(#inner_type).to_string();
                            (map_rust_type_to_ts(&inner_str), true)
                        } else {
                            ("any".to_string(), true)
                        }
                    } else {
                        ("any".to_string(), true)
                    }
                } else {
                    // Regular type
                    let type_str = quote!(#type_path).to_string();
                    (map_rust_type_to_ts(&type_str), false)
                }
            } else {
                ("any".to_string(), false)
            }
        }
        _ => {
            // Other types (references, arrays, etc.)
            let type_str = quote!(#field.ty).to_string();
            (map_rust_type_to_ts(&type_str), false)
        }
    };

    // Field is optional if it's Option<T> OR has #[serde(default)]
    let is_optional = is_option || has_serde_default;

    Ok((ts_type, is_optional))
}

// [spec:drt:def:module.struct]
fn map_rust_type_to_ts(rust_type: &str) -> String {
    match rust_type.trim() {
        "String" | "&str" | "str" => "string".to_string(),
        "f32" | "f64" | "i32" | "i64" | "u32" | "u64" | "usize" | "isize" => "number".to_string(),
        "bool" => "boolean".to_string(),
        ty if ty.starts_with("Vec <") || ty.starts_with("Vec<") => {
            // Extract inner type from Vec<T>
            if let Some(start) = ty.find('<') {
                if let Some(end) = ty.rfind('>') {
                    let inner = &ty[start + 1..end].trim();
                    format!("{}[]", map_rust_type_to_ts(inner))
                } else {
                    "any[]".to_string()
                }
            } else {
                "any[]".to_string()
            }
        }
        ty if ty.starts_with("HashMap <") || ty.starts_with("HashMap<") => {
            // Extract key and value types from HashMap<K, V>
            if let Some(start) = ty.find('<') {
                if let Some(end) = ty.rfind('>') {
                    let inner = &ty[start + 1..end];
                    let parts: Vec<&str> = inner.splitn(2, ',').collect();
                    if parts.len() == 2 {
                        let key_type = map_rust_type_to_ts(parts[0].trim());
                        let value_type = map_rust_type_to_ts(parts[1].trim());
                        format!("Record<{}, {}>", key_type, value_type)
                    } else {
                        "Record<string, any>".to_string()
                    }
                } else {
                    "Record<string, any>".to_string()
                }
            } else {
                "Record<string, any>".to_string()
            }
        }
        // For custom types, assume they're interfaces that will be generated
        _ => rust_type.to_string(),
    }
}

// [spec:drt:def:module.struct]
// [spec:drt:def:module.struct.shared]
/// The modules an attribute names, each as `module = "divvun"`, one at least.
fn parse_struct_modules(token_iter: &mut TokenIter) -> ParseResult<Vec<String>> {
    let mut modules = Vec::new();
    loop {
        let ident: Ident = token_iter.parse()?;
        if ident != "module" {
            return fail(token_iter, "Expected 'module' parameter".to_string());
        }

        let _eq: Operator<'='> = token_iter.parse()?;
        let lit: LiteralString = token_iter.parse()?;
        modules.push(lit.as_str().to_string());

        if token_iter.parse::<Operator<','>>().is_err() {
            return Ok(modules);
        }
    }
}

#[cfg(test)]
mod tests;
