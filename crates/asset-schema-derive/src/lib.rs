//! Describe the same wire fields already declared for Serde.
use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::quote;
use syn::{Data, DeriveInput, Fields, LitStr, Type, parse_macro_input};

#[derive(Default)]
struct Attrs {
    rename: Option<String>,
    rename_all: Option<String>,
    default: Option<Option<syn::Path>>,
    skip: bool,
    flatten: bool,
    transparent: bool,
    untagged: bool,
    tag: Option<String>,
    content: Option<String>,
    with: Option<syn::Path>,
    wire: Option<Type>,
}

fn attrs(attributes: &[syn::Attribute]) -> syn::Result<Attrs> {
    let mut result = Attrs::default();
    for attribute in attributes
        .iter()
        .filter(|attr| attr.path().is_ident("asset_schema"))
        .chain(
            attributes
                .iter()
                .filter(|attr| !attr.path().is_ident("asset_schema")),
        )
    {
        if attribute.path().is_ident("asset_schema") {
            attribute.parse_nested_meta(|meta| {
                if !meta.path.is_ident("as") {
                    return Err(meta.error("expected asset_schema(as = \"WireType\")"));
                }
                result.wire = Some(meta.value()?.parse::<LitStr>()?.parse()?);
                Ok(())
            })?;
        } else if attribute.path().is_ident("serde") {
            attribute.parse_nested_meta(|meta| {
                let word = meta.path.get_ident().map(ToString::to_string).unwrap_or_default();
                match word.as_str() {
                    "rename" | "rename_all" | "tag" | "content" => {
                        let value = meta.value()?.parse::<LitStr>()?.value();
                        match word.as_str() {
                            "rename" => result.rename = Some(value),
                            "rename_all" => result.rename_all = Some(value),
                            "tag" => result.tag = Some(value),
                            _ => result.content = Some(value),
                        }
                    }
                    "default" => result.default = Some(if meta.input.peek(syn::Token![=]) { Some(meta.value()?.parse::<LitStr>()?.parse()?) } else { None }),
                    "with" => result.with = Some(meta.value()?.parse::<LitStr>()?.parse()?),
                    "from" | "try_from" | "into" => {
                        let wire = meta.value()?.parse::<LitStr>()?.parse::<Type>()?;
                        if result.wire.as_ref().is_some_and(|old| quote!(#old).to_string() != quote!(#wire).to_string()) {
                            return Err(meta.error("asset schema requires the same serialization and deserialization wire type"));
                        }
                        result.wire = Some(wire);
                    }
                    "serialize_with" | "deserialize_with" if result.wire.is_some() => { let _: LitStr = meta.value()?.parse()?; },
                    "skip" => result.skip = true,
                    "flatten" => result.flatten = true,
                    "transparent" => result.transparent = true,
                    "untagged" => result.untagged = true,
                    "deny_unknown_fields" => {},
                    "skip_serializing_if" => { let _: LitStr = meta.value()?.parse()?; },
                    "bound" => {
                        if meta.input.peek(syn::Token![=]) { let _: LitStr = meta.value()?.parse()?; }
                        else { meta.parse_nested_meta(|entry| { let _: LitStr = entry.value()?.parse()?; Ok(()) })?; }
                    },
                    _ => return Err(meta.error("unsupported Serde schema attribute; use an explicit actual wire type or adapter")),
                }
                Ok(())
            })?;
        }
    }
    Ok(result)
}

fn renamed(name: &str, rule: Option<&str>, field: bool) -> syn::Result<String> {
    let Some(rule) = rule else {
        return Ok(name.into());
    };
    let snake = || {
        if field {
            return name.to_owned();
        }
        let mut result = String::new();
        for (index, character) in name.chars().enumerate() {
            if character.is_uppercase() && index != 0 {
                result.push('_');
            }
            result.extend(character.to_lowercase());
        }
        result
    };
    let pascal = || {
        if !field {
            return name.to_owned();
        }
        name.split('_')
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut characters = part.chars();
                characters
                    .next()
                    .unwrap()
                    .to_uppercase()
                    .collect::<String>()
                    + characters.as_str()
            })
            .collect::<String>()
    };
    Ok(match rule {
        "lowercase" if field => name.into(),
        "lowercase" => name.to_lowercase(),
        "UPPERCASE" => name.to_uppercase(),
        "snake_case" => snake(),
        "SCREAMING_SNAKE_CASE" => snake().to_uppercase(),
        "kebab-case" => snake().replace('_', "-"),
        "SCREAMING-KEBAB-CASE" => snake().to_uppercase().replace('_', "-"),
        "PascalCase" => pascal(),
        "camelCase" => {
            let name = pascal();
            let mut chars = name.chars();
            chars
                .next()
                .map(|c| c.to_lowercase().collect::<String>())
                .unwrap_or_default()
                + chars.as_str()
        }
        _ => {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "unsupported Serde rename_all rule",
            ));
        }
    })
}

fn field_type(field: &syn::Field, attrs: &Attrs) -> Tokens {
    let ty = &field.ty;
    if let Some(wire) = &attrs.wire {
        quote!(<#wire as ::symphonia_script::schema::AssetSchema>::register(graph))
    } else if let Some(module) = &attrs.with {
        quote!(<#module::Wire as ::symphonia_script::schema::Wire<#ty>>::register(graph))
    } else {
        quote!(<#ty as ::symphonia_script::schema::AssetSchema>::register(graph))
    }
}

fn record_fields(
    fields: &syn::FieldsNamed,
    container: &Attrs,
    container_defaults: bool,
) -> syn::Result<Tokens> {
    let mut result = Vec::new();
    for field in &fields.named {
        let attr = attrs(&field.attrs)?;
        if attr.skip {
            continue;
        }
        let ident = field.ident.as_ref().unwrap();
        let name = attr.rename.clone().unwrap_or(renamed(
            &ident.to_string(),
            container.rename_all.as_deref(),
            true,
        )?);
        let ty = field_type(field, &attr);
        let rust_ty = &field.ty;
        let value = match &attr.default {
            Some(Some(path)) => Some(quote!(#path())),
            Some(None) => Some(quote!(<#rust_ty as ::std::default::Default>::default())),
            None if container_defaults && container.default.is_some() => {
                Some(match &container.default {
                    Some(Some(path)) => quote!(#path().#ident),
                    _ => quote!(<Self as ::std::default::Default>::default().#ident),
                })
            }
            _ => None,
        };
        let default = if let Some(value) = value {
            if let Some(module) = &attr.with {
                quote!(Some(graph.serialized_default(#module::serialize(&#value, ::serde_json::value::Serializer))))
            } else {
                quote!(Some(graph.encode_default(#value)))
            }
        } else {
            quote!(None)
        };
        let flatten = attr.flatten;
        result.push(quote!({
            let ty = #ty;
            let optional = matches!(graph.get(graph.resolve_alias(ty)).shape, ::symphonia_script::schema::Shape::Option(_));
            let default = #default;
            ::symphonia_script::schema::Field { name: #name.into(),  ty, optional, flatten: #flatten,
                default: default.or_else(|| optional.then_some(::serde_json::Value::Null)) }
        }));
    }
    Ok(quote!(vec![#(#result),*]))
}

fn payload(fields: &Fields, attr: &Attrs, defaults: bool) -> syn::Result<Tokens> {
    Ok(match fields {
        Fields::Unit => quote!(::symphonia_script::schema::Shape::Unit),
        Fields::Named(named) => {
            let fields = record_fields(named, attr, defaults)?;
            quote!(::symphonia_script::schema::Shape::Record(#fields))
        }
        Fields::Unnamed(unnamed) => {
            let mut types = Vec::new();
            for field in &unnamed.unnamed {
                let attr = attrs(&field.attrs)?;
                if attr.skip || attr.flatten || attr.default.is_some() {
                    return Err(syn::Error::new_spanned(
                        field,
                        "tuple-field skip/flatten/default needs an explicit wire declaration",
                    ));
                }
                types.push(field_type(field, &attr));
            }
            if let [ty] = types.as_slice() {
                quote!(::symphonia_script::schema::Shape::Alias(#ty))
            } else {
                quote!(::symphonia_script::schema::Shape::Tuple(vec![#(#types),*]))
            }
        }
    })
}

fn derive(input: DeriveInput) -> syn::Result<Tokens> {
    let attr = attrs(&input.attrs)?;
    let name = &input.ident;
    let shape = if let Some(wire) = &attr.wire {
        quote!(::symphonia_script::schema::Shape::Alias(<#wire as ::symphonia_script::schema::AssetSchema>::register(graph)))
    } else {
        match &input.data {
            Data::Struct(data) if attr.transparent => {
                let fields = data
                    .fields
                    .iter()
                    .filter(|field| !attrs(&field.attrs).is_ok_and(|attr| attr.skip))
                    .collect::<Vec<_>>();
                let [field] = fields.as_slice() else {
                    return Err(syn::Error::new_spanned(
                        name,
                        "transparent schema requires one visible field",
                    ));
                };
                let ty = field_type(field, &attrs(&field.attrs)?);
                quote!(::symphonia_script::schema::Shape::Alias(#ty))
            }
            Data::Struct(data) => payload(&data.fields, &attr, true)?,
            Data::Enum(data) => {
                let tag = if attr.untagged {
                    quote!(::symphonia_script::schema::Tag::Untagged)
                } else if let Some(tag) = &attr.tag {
                    if let Some(content) = &attr.content {
                        quote!(::symphonia_script::schema::Tag::Adjacent(#tag.into(),#content.into()))
                    } else {
                        quote!(::symphonia_script::schema::Tag::Internal(#tag.into()))
                    }
                } else if attr.content.is_some() {
                    return Err(syn::Error::new_spanned(name, "serde content requires tag"));
                } else {
                    quote!(::symphonia_script::schema::Tag::External)
                };
                let mut variants = Vec::new();
                for variant in &data.variants {
                    let variant_attr = attrs(&variant.attrs)?;
                    if variant_attr.skip {
                        continue;
                    }
                    let rust_name = variant.ident.to_string();
                    let wire_name = variant_attr.rename.clone().unwrap_or(renamed(
                        &rust_name,
                        attr.rename_all.as_deref(),
                        false,
                    )?);
                    let untagged = variant_attr.untagged;
                    let shape = payload(&variant.fields, &variant_attr, false)?;
                    variants.push(quote!({
                        let ty = graph.reserve(format!("{}::{}::payload",::std::any::type_name::<Self>(),#rust_name));
                        let shape = #shape;
                        graph.define(ty,shape);
                        ::symphonia_script::schema::Variant {name:#rust_name.into(),wire:#wire_name.into(),untagged:#untagged,ty}
                    }));
                }
                quote!(::symphonia_script::schema::Shape::Enum {tag:#tag,variants:vec![#(#variants),*]})
            }
            Data::Union(_) => {
                return Err(syn::Error::new_spanned(
                    name,
                    "Rust unions have no Serde asset schema",
                ));
            }
        }
    };
    let mut generics = input.generics.clone();
    for parameter in generics.type_params_mut() {
        parameter
            .bounds
            .push(syn::parse_quote!(::symphonia_script::schema::AssetSchema));
        parameter.bounds.push(syn::parse_quote!(::serde::Serialize));
    }
    if matches!(attr.default, Some(None)) {
        generics
            .make_where_clause()
            .predicates
            .push(syn::parse_quote!(Self: ::std::default::Default));
    }
    let fields = match &input.data {
        Data::Struct(data) => data.fields.iter().collect::<Vec<_>>(),
        Data::Enum(data) => data
            .variants
            .iter()
            .flat_map(|variant| &variant.fields)
            .collect(),
        Data::Union(_) => vec![],
    };
    for field in fields {
        if matches!(attrs(&field.attrs)?.default, Some(None)) {
            let ty = &field.ty;
            generics
                .make_where_clause()
                .predicates
                .push(syn::parse_quote!(#ty: ::std::default::Default));
        }
    }
    let (implementation, arguments, clause) = generics.split_for_impl();
    Ok(quote! {
        impl #implementation ::symphonia_script::schema::AssetSchema for #name #arguments #clause {
            fn register(graph:&mut ::symphonia_script::schema::Graph)->::symphonia_script::schema::TypeId {
                graph.declare::<Self>(|graph| #shape)
            }
        }
    })
}

#[proc_macro_derive(AssetSchema, attributes(serde, asset_schema))]
pub fn asset_schema(input: TokenStream) -> TokenStream {
    derive(parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

mod asset;

/// Declare one editable asset type for both Serde and the script schema.
///
/// Alongside extra derives, `strict` rejects unknown fields, `snake_case`
/// names enum variants, and `kind` tags snake-case variants by kind.
/// `omit_none` omits absent Option fields. `sparse(a, b)` omits empty or
/// default values and supplies defaults on input. Bare `sparse` applies
/// that rule to all named fields except `#[required]` and fields with explicit
/// Serde annotations. For settings structs, `overrides` uses each field's
/// value in the default struct for both missing input and output omission.
/// Use `#[initial(value)]` to give an individual field a nonzero default.
#[proc_macro_attribute]
pub fn asset(attr: TokenStream, input: TokenStream) -> TokenStream {
    asset::expand(attr.into(), input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

mod try_map;

#[proc_macro_derive(TryMap)]
pub fn try_map(input: TokenStream) -> TokenStream {
    try_map::expand(parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

mod native_abi;

/// Define the retail native dispatch IDs and script-visible procedure signatures together.
#[proc_macro_attribute]
pub fn native_abi(attr: TokenStream, input: TokenStream) -> TokenStream {
    parse_macro_input!(attr as syn::parse::Nothing);
    native_abi::expand(parse_macro_input!(input as syn::ItemTrait))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

mod known_id;

#[proc_macro_derive(KnownId, attributes(resource, index_base, index_lookup))]
pub fn known_id(input: TokenStream) -> TokenStream {
    known_id::expand(parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

mod catalogue;

/// Define anchored runs of game IDs with a shared resource naming rule.
/// A star expands the base name once per ID with a four-digit suffix.
/// Individual publication names can override the rule with `= "path"`.
#[proc_macro]
pub fn catalogue(input: TokenStream) -> TokenStream {
    catalogue::expand(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Publish per-field flag enums and the script visitor from shared declarations.
#[proc_macro]
pub fn scene_flags(input: TokenStream) -> TokenStream {
    use syn::parse::Parser;
    catalogue::scenes
        .parse(input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
