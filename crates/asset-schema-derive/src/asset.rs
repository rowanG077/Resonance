//! Expand the on-disk contract before Serde and AssetSchema inspect the type.
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{
    Data, DeriveInput, Fields, Ident, Meta, Token, Type, parse::Parser, parse_quote,
    punctuated::Punctuated,
};

pub fn expand(args: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    let mut definition: DeriveInput = syn::parse2(item)?;
    let mut derives = Vec::new();
    let mut policies = Vec::new();
    let mut sparse = false;
    let mut helpers = TokenStream::new();
    let mut checked = false;
    let mut defaults = false;
    let mut optional = false;
    let mut selected = Vec::new();
    for arg in Punctuated::<Meta, Token![,]>::parse_terminated.parse2(args)? {
        if let Meta::List(list) = &arg
            && list.path.is_ident("sparse")
        {
            let names = list.parse_args_with(Punctuated::<Ident, Token![,]>::parse_terminated)?;
            if names.is_empty() {
                return Err(syn::Error::new_spanned(list, "expected at least one field"));
            }
            selected.extend(names);
            continue;
        }
        let Meta::Path(path) = &arg else {
            return Err(syn::Error::new_spanned(
                arg,
                "expected a derive path, a bare policy flag or sparse(field, ...)",
            ));
        };
        if path.is_ident("strict") {
            policies.push(quote!(deny_unknown_fields));
        } else if path.is_ident("kind") {
            policies.push(quote!(tag = "kind", rename_all = "snake_case"));
        } else if path.is_ident("snake_case") {
            policies.push(quote!(rename_all = "snake_case"));
        } else if path.is_ident("overrides") {
            // Records with nonzero defaults compare against the record, not
            // the field type. Keep serde(with) adapters on the chosen fields.
            policies.push(quote!(default));
            helpers.extend(overrides(&mut definition)?);
        } else if path.is_ident("defaults") {
            defaults = true;
        } else if path.is_ident("checked") {
            checked = true;
        } else if path.is_ident("array") {
            helpers.extend(array(&definition)?);
        } else if path.is_ident("omit_none") {
            optional = true;
        } else if path.is_ident("sparse") {
            sparse = true;
        } else {
            derives.push(arg);
        }
    }

    let owner = &definition.ident;
    if defaults {
        let Data::Struct(body) = &definition.data else {
            return Err(syn::Error::new_spanned(owner, "defaults requires a record"));
        };
        let (generics, args, bounds) = definition.generics.split_for_impl();
        let mut fields = TokenStream::new();
        for field in &body.fields {
            let Some(name) = &field.ident else {
                return Err(syn::Error::new_spanned(field, "expected a named field"));
            };
            let initial = field.attrs.iter().find(|a| a.path().is_ident("initial"));
            if let Some(initial) = initial {
                let value: syn::Expr = initial.parse_args()?;
                fields.extend(quote!(#name: #value,));
            } else {
                let init = crate::attrs(&field.attrs)?
                    .default
                    .flatten()
                    .unwrap_or_else(|| parse_quote!(::core::default::Default::default));
                fields.extend(quote!(#name: #init(),));
            }
        }
        helpers.extend(quote! {
            impl #generics ::core::default::Default for #owner #args #bounds {
                fn default() -> Self { Self { #fields } }
            }
        });
    }
    match &mut definition.data {
        Data::Struct(record) => initial_values(&mut helpers, owner, &mut record.fields)?,
        Data::Enum(sum) => {
            for variant in &mut sum.variants {
                let key = format_ident!("{}_{}", owner, variant.ident);
                initial_values(&mut helpers, &key, &mut variant.fields)?;
            }
        }
        Data::Union(_) => {
            return Err(syn::Error::new_spanned(
                definition,
                "expected struct or enum",
            ));
        }
    }

    if optional || sparse || !selected.is_empty() {
        let default_record = crate::attrs(&definition.attrs)?.default.is_some();
        let mut unused = selected.clone();
        let mut apply = |fields: &mut Fields| -> syn::Result<()> {
            // Omitting tuple elements could change the positions of later fields.
            let Fields::Named(record) = fields else {
                return Ok(());
            };
            for field in &mut record.named {
                if sparse
                    && let Some(i) = field
                        .attrs
                        .iter()
                        .position(|a| a.path().is_ident("required"))
                {
                    let marker = field.attrs.remove(i);
                    if !matches!(marker.meta, Meta::Path(_)) {
                        return Err(syn::Error::new_spanned(marker, "expected #[required]"));
                    }
                    continue;
                }
                if field.attrs.iter().any(|a| a.path().is_ident("serde")) {
                    continue;
                }
                let name = field.ident.as_ref().unwrap();
                // Declarative macros pass a type fragment through an
                // invisible group. It has the same wire contract as a literal type.
                let mut field_type = &field.ty;
                while let Type::Group(group) = field_type {
                    field_type = &group.elem;
                }
                let ty = match field_type {
                    Type::Path(ty) => ty.path.segments.last().unwrap().ident.to_string(),
                    _ => String::new(),
                };
                let explicit = selected.contains(name);
                if explicit {
                    unused.retain(|n| n != name);
                } else if !(sparse || optional && ty == "Option") {
                    continue;
                }
                // Collections need no PartialEq bound on the elements.
                let skip = match ty.as_str() {
                    "Option" => "Option::is_none".to_owned(),
                    "Vec" | "String" => format!("{ty}::is_empty"),
                    "BTreeMap" | "BTreeSet" => format!("std::collections::{ty}::is_empty"),
                    "bool" => "std::ops::Not::not".to_owned(),
                    _ => "::symphonia_script::schema::is_default".to_owned(),
                };
                let default = (!default_record || !explicit && !sparse).then(|| quote!(default,));
                field
                    .attrs
                    .push(parse_quote!(#[serde(#default skip_serializing_if = #skip)]));
            }
            Ok(())
        };
        match &mut definition.data {
            Data::Struct(record) => apply(&mut record.fields)?,
            Data::Enum(sum) => {
                for variant in &mut sum.variants {
                    apply(&mut variant.fields)?;
                }
            }
            Data::Union(_) => unreachable!(),
        }
        if let Some(name) = unused.first() {
            return Err(syn::Error::new_spanned(
                name,
                "no unannotated asset field with this name",
            ));
        }
    }
    if checked {
        helpers.extend(checked_reader(&definition, &policies)?);
    } else {
        derives.push(parse_quote!(::serde::Deserialize));
    }
    Ok(quote! {
        #[derive(Debug, Clone, ::serde::Serialize,
                 ::symphonia_script::AssetSchema, #(#derives),*)]
        #(#[serde(#policies)])*
        #definition
        #helpers
    })
}

// Serde's remote derive constructs the real record. Keep the unchecked
// entry point local to this implementation so callers cannot bypass validate.
fn checked_reader(record: &DeriveInput, policies: &[TokenStream]) -> syn::Result<TokenStream> {
    let owner = &record.ident;
    let Data::Struct(body) = &record.data else {
        return Err(syn::Error::new_spanned(owner, "checked requires a struct"));
    };
    if !record.generics.params.is_empty() || !matches!(body.fields, Fields::Named(_)) {
        return Err(syn::Error::new_spanned(
            owner,
            "checked requires a concrete named record",
        ));
    }
    let wire = owner.to_string();
    let attrs = record.attrs.iter().filter(|a| a.path().is_ident("serde"));
    let mut fields = body.fields.clone();
    for field in &mut fields {
        field.attrs.retain(|a| a.path().is_ident("serde"));
    }
    Ok(quote! {
        impl<'de> ::serde::Deserialize<'de> for #owner {
            fn deserialize<D: ::serde::Deserializer<'de>>(reader: D)
                -> ::core::result::Result<Self, D::Error>
            {
                #[derive(::serde::Deserialize)]
                #[serde(remote = #wire)]
                #(#[serde(#policies)])*
                #(#attrs)*
                struct Checked #fields
                let value = Checked::deserialize(reader)?;
                value.validate().map_err(::serde::de::Error::custom)?;
                Ok(value)
            }
        }
    })
}

fn overrides(definition: &mut DeriveInput) -> syn::Result<TokenStream> {
    let name = &definition.ident;
    let Data::Struct(record) = &mut definition.data else {
        return Err(syn::Error::new_spanned(name, "expected settings struct"));
    };
    let mut methods = TokenStream::new();
    for field in &mut record.fields {
        let Some(key) = &field.ident else {
            return Err(syn::Error::new_spanned(field, "expected a named setting"));
        };
        let ty = &field.ty;
        let method = format_ident!("__default_{}", key);
        let path = format!("{name}::{method}");
        field
            .attrs
            .push(parse_quote!(#[serde(skip_serializing_if = #path)]));
        methods.extend(quote! {
            fn #method(value: &#ty) -> bool { *value == Self::default().#key }
        });
    }
    Ok(quote!(impl #name { #methods }))
}

// Serde expects two function paths. The script schema uses the same getter.
// Generate both from one value, including on generic records whose ordinary
// scalar defaults do not depend on the type parameters.
fn initial_values(
    helpers: &mut TokenStream,
    owner: &Ident,
    fields: &mut Fields,
) -> syn::Result<()> {
    for field in fields {
        let Some(i) = field
            .attrs
            .iter()
            .position(|a| a.path().is_ident("initial"))
        else {
            continue;
        };
        let Some(key) = &field.ident else {
            return Err(syn::Error::new_spanned(field, "expected a named setting"));
        };
        let expr: syn::Expr = field.attrs.remove(i).parse_args()?;
        if field.attrs.iter().any(|a| a.path().is_ident("required")) {
            continue;
        }
        let getter = format_ident!("__initial_{}_{}", owner.to_string().to_lowercase(), key);
        let predicate = format_ident!("{}_matches", getter);
        let initial = getter.to_string();
        let skip = predicate.to_string();
        let ty = &field.ty;
        helpers.extend(quote! {
            fn #getter() -> #ty { #expr }
            fn #predicate(value: &#ty) -> bool { *value == #getter() }
        });
        field
            .attrs
            .push(parse_quote!(#[serde(default = #initial, skip_serializing_if = #skip)]));
    }
    Ok(())
}

// A named asset record and its positional engine table have one fixed order.
// Let the compiler check that every member has the same type.
fn array(definition: &DeriveInput) -> syn::Result<TokenStream> {
    let owner = &definition.ident;
    let Data::Struct(record) = &definition.data else {
        return Err(syn::Error::new_spanned(owner, "expected a record"));
    };
    let fields = &record.fields;
    if !matches!(fields, Fields::Named(_)) || fields.is_empty() {
        return Err(syn::Error::new_spanned(
            owner,
            "expected named array elements",
        ));
    }
    let count = fields.len();
    let ty = &fields.iter().next().unwrap().ty;
    let names = fields
        .iter()
        .map(|f| f.ident.as_ref().unwrap())
        .collect::<Vec<_>>();
    let (params, args, bounds) = definition.generics.split_for_impl();
    Ok(quote! {
        impl #params From<[#ty; #count]> for #owner #args #bounds {
            fn from([#(#names),*]: [#ty; #count]) -> Self {
                Self { #(#names),* }
            }
        }
        impl #params From<#owner #args> for [#ty; #count] #bounds {
            fn from(record: #owner #args) -> Self {
                [#(record.#names),*]
            }
        }
    })
}
