//! Expand indexed native tables into the same ids! declaration as sparse enums.
//! Each sequence is anchored at both ends, so inserting a name can never
//! silently shift all subsequent numeric identities.
use proc_macro2::{Span, TokenStream};
use quote::quote;
use std::collections::BTreeSet;
use syn::{
    Attribute, Ident, LitInt, LitStr, Result, Token, braced,
    parse::{ParseStream, Parser},
};

fn slug(name: &str) -> String {
    let mut result = String::new();
    let mut digit = false;
    for ch in name.chars() {
        if !result.is_empty() && (ch.is_uppercase() || ch.is_ascii_digit() && !digit) {
            result.push('-');
        }
        digit = ch.is_ascii_digit();
        result.extend(ch.to_lowercase());
    }
    result
}

fn index(stream: ParseStream) -> Result<(u32, Span)> {
    let literal = stream.parse::<LitInt>()?;
    Ok((literal.base10_parse()?, literal.span()))
}

fn parse(input: ParseStream) -> Result<TokenStream> {
    let attrs = input.call(Attribute::parse_outer)?;
    input.parse::<Token![pub]>()?;
    input.parse::<Token![enum]>()?;
    let name: Ident = input.parse()?;
    input.parse::<Token![:]>()?;
    let repr: Ident = input.parse()?;
    let style: Ident = input.parse()?;
    let mode = style.to_string();
    if !matches!(mode.as_str(), "plain" | "named" | "numbered" | "motion") {
        return Err(syn::Error::new(
            style.span(),
            "expected plain, named, numbered or motion",
        ));
    }
    // Scripted pickups are published after ordinary chests even when
    // they occupy lower-numbered bits in the same save bank.
    syn::custom_keyword!(in_source_order);
    let preserve_order = input.parse::<Option<in_source_order>>()?.is_some();
    let body;
    braced!(body in input);
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    let mut prefix = String::new();
    let mut directory = String::new();
    while !body.is_empty() {
        if body.peek(Ident) || body.peek(LitStr) {
            prefix = if body.peek(Ident) {
                body.parse::<Ident>()?.to_string()
            } else {
                String::new()
            };
            directory = body.parse::<LitStr>()?.value();
            body.parse::<Token![;]>()?;
            continue;
        }
        let docs = body.call(Attribute::parse_outer)?;
        let (first, start) = index(&body)?;
        let mut ids = vec![(first, start)];
        if body.peek(Token![..=]) {
            body.parse::<Token![..=]>()?;
            let (last, end) = index(&body)?;
            if !(1..=4095).contains(&last.saturating_sub(first)) {
                return Err(syn::Error::new(
                    end,
                    "expected an ascending interval of 2 to 4096 ids",
                ));
            }
            ids.extend((first + 1..=last).map(|id| (id, end)));
        } else {
            while body.peek(Token![,]) {
                body.parse::<Token![,]>()?;
                ids.push(index(&body)?);
            }
        }
        body.parse::<Token![:]>()?;
        let mut family = None;
        for (i, (id, source)) in ids.into_iter().enumerate() {
            let (variant, resource, span) = if let Some((base, span)) = &family {
                (format!("{base}{id:04}"), None, *span)
            } else {
                if i > 0 {
                    body.parse::<Token![,]>()?;
                }
                let span = body.span();
                let member = if mode == "motion" && body.peek(LitInt) {
                    body.parse::<LitInt>()?.to_string()
                } else {
                    body.parse::<Ident>()?.to_string()
                };
                if i == 0 && body.peek(Token![*]) {
                    body.parse::<Token![*]>()?;
                    let variant = format!("{member}{id:04}");
                    family = Some((member, span));
                    (variant, None, span)
                } else if body.peek(Token![=]) {
                    body.parse::<Token![=]>()?;
                    (member, Some(body.parse::<LitStr>()?.value()), span)
                } else {
                    (member, None, span)
                }
            };
            let resource = resource.unwrap_or_else(|| match mode.as_str() {
                "plain" => String::new(),
                "numbered" => format!("{}-{id:04}", slug(&variant)),
                "motion" => variant.to_ascii_lowercase(),
                _ => slug(&variant),
            });
            let path = if resource.is_empty() {
                None
            } else {
                let key = format!("{directory}{resource}");
                Some(quote!(=> #key))
            };
            let mut ident = syn::parse_str::<Ident>(&format!("{prefix}{variant}"))
                .map_err(|error| syn::Error::new(span, error))?;
            ident.set_span(span);
            let value = LitInt::new(&id.to_string(), source);
            let note = docs.iter().filter(|_| i == 0);
            let row = quote!(#(#note)* #ident = #value #path,);
            rows.push((id, row));
            if !seen.insert(id) {
                return Err(syn::Error::new(source, format!("duplicate native ID {id}")));
            }
        }
        body.parse::<Token![;]>()?;
    }
    if !preserve_order {
        rows.sort_unstable_by_key(|(id, _)| *id);
    }
    let entries = rows.into_iter().map(|(_, row)| row);
    Ok(quote!(
        ids! { #(#attrs)* pub enum #name: #repr { #(#entries)* } }
    ))
}

pub(super) fn expand(input: TokenStream) -> Result<TokenStream> {
    parse.parse2(input)
}

/// A group describes the bits used in a set of rooms. Publish the exact
/// subset visible to each script, preserving declaration and visitor order.
pub(super) fn scenes(input: ParseStream) -> Result<TokenStream> {
    use syn::{bracketed, punctuated::Punctuated};
    let visit: Ident = input.parse()?;
    input.parse::<Token![;]>()?;
    let mut enums = TokenStream::new();
    let mut published = Vec::new();
    while !input.is_empty() {
        let shared = input.call(Attribute::parse_outer)?;
        let header;
        bracketed!(header in input);
        let mut rooms = Vec::new();
        while !header.is_empty() {
            let docs = header.call(Attribute::parse_outer)?;
            let name: Ident = header.parse()?;
            rooms.push((name, docs, TokenStream::new()));
            if !header.is_empty() {
                header.parse::<Token![,]>()?;
            }
        }
        if rooms.is_empty() {
            return Err(header.error("expected a scene flag type"));
        }
        let members;
        braced!(members in input);
        while !members.is_empty() {
            let notes = members.call(Attribute::parse_outer)?;
            let key: Ident = members.parse()?;
            members.parse::<Token![=]>()?;
            let value: LitInt = members.parse()?;
            let row = quote!(#(#notes)* #key = #value,);
            if members.peek(Token![in]) {
                members.parse::<Token![in]>()?;
                let list;
                bracketed!(list in members);
                for field in Punctuated::<LitInt, Token![,]>::parse_separated_nonempty(&list)? {
                    let id = field.base10_parse::<u16>()?;
                    let target = format!("Field{id:04}Flag");
                    let room = rooms
                        .iter_mut()
                        .find(|(name, ..)| name == &target)
                        .ok_or_else(|| {
                            syn::Error::new(field.span(), format!("{target} is outside this group"))
                        })?;
                    room.2.extend(row.clone());
                }
            } else {
                for (_, _, entries) in &mut rooms {
                    entries.extend(row.clone());
                }
            }
            members.parse::<Token![,]>()?;
        }
        for (name, docs, entries) in rooms {
            if entries.is_empty() {
                return Err(syn::Error::new(name.span(), "no flags for this scene"));
            }
            enums.extend(quote!(
                ids! { #(#shared)* #(#docs)* pub enum #name: u16 { #entries } }
            ));
            published.push(name);
        }
    }
    Ok(quote! {
        #enums
        pub fn #visit(visitor: &mut impl SceneFlagVisitor) {
            #( visitor.visit::<#published>(); )*
        }
    })
}
