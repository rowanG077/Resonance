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

// Both absolute IDs and sparse offsets into a bank accept comma-separated
// singletons and inclusive ranges. Duplicate IDs are rejected after expansion.
fn indices(input: ParseStream) -> Result<Vec<(u32, Span)>> {
    let mut ids = Vec::new();
    loop {
        let (first, span) = index(input)?;
        ids.push((first, span));
        if input.peek(Token![..=]) {
            input.parse::<Token![..=]>()?;
            let (last, end) = index(input)?;
            if !(1..=4095).contains(&last.saturating_sub(first)) {
                return Err(syn::Error::new(
                    end,
                    "expected an ascending interval of 2 to 4096 ids",
                ));
            }
            ids.extend((first + 1..=last).map(|id| (id, end)));
        }
        if !input.peek(Token![,]) {
            return Ok(ids);
        }
        input.parse::<Token![,]>()?;
    }
}

enum Names {
    Explicit,
    Alias(Ident),
    Family(Ident),
    Bank(Ident, u32),
    Number,
}
fn names(body: ParseStream, motion: bool, ids: &mut Vec<(u32, Span)>) -> Result<Names> {
    syn::custom_keyword!(alias);
    let names = if body.parse::<Option<alias>>()?.is_some() {
        Names::Alias(body.parse()?)
    } else if body.peek2(Token![*]) {
        let member = body.parse()?;
        body.parse::<Token![*]>()?;
        Names::Family(member)
    } else if motion && body.peek2(syn::token::Bracket) {
        // The wire ID is base + slot. The native name uses only the slot.
        let [(base, _)] = ids[..] else {
            return Err(body.error("expected a single bank address"));
        };
        let letter = body.parse()?;
        let slots;
        syn::bracketed!(slots in body);
        *ids = indices(&slots)?;
        if !slots.is_empty() {
            return Err(slots.error("expected a slot or range"));
        }
        Names::Bank(letter, base)
    } else if motion && body.parse::<Option<Token![_]>>()?.is_some() {
        Names::Number
    } else {
        Names::Explicit
    };
    Ok(names)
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
        if mode == "motion" {
            let actor: Ident = body.parse()?;
            prefix = format!("{actor}Motion");
            directory = if actor == "Unassigned" {
                "unassigned/motion-".into()
            } else {
                format!("characters/{}/motion-", slug(&actor.to_string()))
            };
        } else if body.peek(Ident) || body.peek(LitStr) {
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
        let mut ids = indices(&body)?;
        body.parse::<Token![:]>()?;
        let names = names(&body, mode == "motion", &mut ids)?;
        for (i, (mut id, source)) in ids.into_iter().enumerate() {
            let (variant, resource, span) = match &names {
                Names::Alias(base) => (
                    format!("{base}Id{id}"),
                    Some(slug(&base.to_string())),
                    base.span(),
                ),
                Names::Family(base) => (format!("{base}{id:04}"), None, base.span()),
                Names::Bank(letter, base) => {
                    let slot = id;
                    id = base
                        .checked_add(slot)
                        .ok_or_else(|| syn::Error::new(source, "motion bank overflow"))?;
                    (format!("{letter}{slot:03}"), None, source)
                }
                Names::Number => (id.to_string(), None, source),
                Names::Explicit => {
                    if i > 0 {
                        body.parse::<Token![,]>()?;
                    }
                    let span = body.span();
                    let member = if mode == "motion" && body.peek(LitInt) {
                        body.parse::<LitInt>()?.to_string()
                    } else {
                        body.parse::<Ident>()?.to_string()
                    };
                    let path = if body.peek(Token![=]) {
                        body.parse::<Token![=]>()?;
                        Some(body.parse::<LitStr>()?.value())
                    } else {
                        None
                    };
                    (member, path, span)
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
            let value = proc_macro2::Literal::u32_unsuffixed(id);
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
