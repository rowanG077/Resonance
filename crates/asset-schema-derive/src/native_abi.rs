//! Project ordinary Rust procedure signatures into retail dispatch IDs and inspection metadata.
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use std::collections::BTreeSet;
use syn::{Attribute, FnArg, ItemTrait, LitInt, Pat, ReturnType, TraitItem, Type, ext::IdentExt};

#[derive(Default)]
struct Native {
    opcode: Option<u8>,
    control_flow: bool,
    yields: bool,
    unknown_return: bool,
    authoring_unavailable: bool,
    writes: Option<syn::ExprArray>,
}

impl Native {
    fn read(attributes: &[Attribute]) -> syn::Result<Self> {
        let mut result = Self::default();
        let mut seen = BTreeSet::new();
        for attr in attributes.iter().filter(|a| !a.path().is_ident("doc")) {
            if !attr.path().is_ident("native") {
                return Err(syn::Error::new_spanned(attr, "expected #[native(...)]"));
            }
            attr.parse_nested_meta(|meta| {
                let key = meta
                    .path
                    .get_ident()
                    .ok_or_else(|| meta.error("expected a native attribute name"))?
                    .to_string();
                if !seen.insert(key.clone()) {
                    return Err(meta.error("duplicate native attribute"));
                }
                match key.as_str() {
                    "opcode" => {
                        result.opcode = Some(meta.value()?.parse::<LitInt>()?.base10_parse()?)
                    }
                    "control_flow" => result.control_flow = true,
                    "yields" => result.yields = true,
                    "unknown_return" => result.unknown_return = true,
                    "authoring_unavailable" => result.authoring_unavailable = true,
                    "writes" => result.writes = Some(meta.value()?.parse()?),
                    _ => return Err(meta.error("unknown native attribute")),
                }
                Ok(())
            })?;
        }
        Ok(result)
    }
}

/// These paths identify published script types. Qualifiers and generic arguments have no wire spelling.
fn type_name(ty: &Type) -> syn::Result<Option<String>> {
    match ty {
        Type::Infer(_) => Ok(None),
        Type::Path(p)
            if p.qself.is_none()
                && p.path.leading_colon.is_none()
                && p.path.segments.iter().all(|s| s.arguments.is_empty()) =>
        {
            Ok(Some(
                p.path
                    .segments
                    .iter()
                    .map(|s| s.ident.unraw().to_string())
                    .collect::<Vec<_>>()
                    .join("::"),
            ))
        }
        _ => Err(syn::Error::new_spanned(
            ty,
            "expected a plain native type path or _",
        )),
    }
}

pub(super) fn expand(catalog: ItemTrait) -> syn::Result<TokenStream> {
    if !catalog.generics.params.is_empty()
        || catalog.generics.where_clause.is_some()
        || !catalog.supertraits.is_empty()
        || catalog.unsafety.is_some()
        || catalog.auto_token.is_some()
        || !matches!(catalog.vis, syn::Visibility::Inherited)
        || catalog
            .attrs
            .iter()
            .any(|attr| !attr.path().is_ident("doc"))
    {
        return Err(syn::Error::new_spanned(
            &catalog.ident,
            "expected a plain private native catalogue trait",
        ));
    }
    let mut rows = Vec::new();
    let mut members = Vec::new();
    let mut variants = Vec::new();
    let mut opcodes = Vec::new();
    for item in &catalog.items {
        let TraitItem::Fn(method) = item else {
            return Err(syn::Error::new_spanned(
                item,
                "expected a native procedure declaration",
            ));
        };
        let sig = &method.sig;
        if method.default.is_some()
            || sig.unsafety.is_some()
            || sig.asyncness.is_some()
            || sig.constness.is_some()
            || sig.abi.is_some()
            || sig.variadic.is_some()
            || !sig.generics.params.is_empty()
            || sig.generics.where_clause.is_some()
        {
            return Err(syn::Error::new_spanned(
                method,
                "expected a plain native function signature without a body",
            ));
        }
        let native = Native::read(&method.attrs)?;
        let name = sig.ident.unraw().to_string();
        let opcode = native
            .opcode
            .ok_or_else(|| syn::Error::new_spanned(sig, "missing native opcode"))?;
        let control_flow = native.control_flow;
        if !control_flow {
            let variant = format_ident!("{}", super::renamed(&name, Some("PascalCase"), true)?);
            let docs = method
                .attrs
                .iter()
                .filter(|attr| attr.path().is_ident("doc"));
            members.push(quote! { #(#docs)* #variant = #opcode });
            variants.push(variant);
            opcodes.push(opcode);
        }
        let mut arguments = Vec::new();
        let mut types = Vec::new();
        let mut families = Vec::new();
        let mut actors = Vec::new();
        for arg in &sig.inputs {
            let FnArg::Typed(arg) = arg else {
                return Err(syn::Error::new_spanned(arg, "unexpected self parameter"));
            };
            let Pat::Ident(pat) = &*arg.pat else {
                return Err(syn::Error::new_spanned(arg, "expected a parameter name"));
            };
            let mut kinds = Vec::new();
            for attr in &arg.attrs {
                if attr.path().is_ident("actor") {
                    actors.push(arguments.len());
                    if matches!(attr.meta, syn::Meta::Path(_)) {
                        continue;
                    }
                } else if !attr.path().is_ident("asset") {
                    return Err(syn::Error::new_spanned(
                        attr,
                        "expected #[actor] or #[asset(...)]",
                    ));
                }
                kinds.push(attr.parse_args::<syn::LitStr>()?);
            }
            families.push(quote!(&[#(#kinds),*]));
            if pat.by_ref.is_some() || pat.mutability.is_some() || pat.subpat.is_some() {
                return Err(syn::Error::new_spanned(
                    arg,
                    "expected a plain native parameter",
                ));
            }
            arguments.push(pat.ident.unraw().to_string());
            types.extend(type_name(&arg.ty)?);
        }
        if !types.is_empty() && types.len() != arguments.len() {
            return Err(syn::Error::new_spanned(
                sig,
                "native parameter types must be audited together",
            ));
        }
        let (returns, result) = match &sig.output {
            ReturnType::Default if native.unknown_return || control_flow => {
                (quote!(None), quote!(None))
            }
            ReturnType::Default => (quote!(Some(false)), quote!(None)),
            ReturnType::Type(_, _) if native.unknown_return || control_flow => {
                return Err(syn::Error::new_spanned(
                    &sig.output,
                    "unexpected return type for this native procedure",
                ));
            }
            ReturnType::Type(_, ty) => {
                let result = type_name(ty)?.map_or_else(|| quote!(None), |v| quote!(Some(#v)));
                (quote!(Some(true)), result)
            }
        };
        let yields = native.yields;
        let available = !native.authoring_unavailable;
        let writes = native
            .writes
            .map_or_else(|| quote!(None), |words| quote!(Some(&#words)));
        rows.push(quote! {
            assert!(entries[#opcode as usize].is_none(), "duplicate native opcode");
            entries[#opcode as usize] = Some(NativeProcedure {
                opcode: #opcode,
                name: #name,
                arguments: &[#(#arguments),*],
                argument_types: &[#(#types),*],
                asset_families: &[#(#families),*],
                actors: &[#(#actors),*],
                result_type: #result,
                authoring_available: #available,
                returns_value: #returns,
                yields: #yields,
                control_flow: #control_flow,
                memory_writes: #writes,
            });
        });
    }
    Ok(quote! {
        #[repr(u8)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum NativeCall { #(#members),* }

        impl NativeCall {
            pub const ALL: &'static [Self] = &[#(Self::#variants),*];

            pub const fn from_opcode(opcode: u8) -> Option<Self> {
                match opcode {
                    #(#opcodes => Some(Self::#variants),)*
                    _ => None,
                }
            }
        }

        pub(super) static PROCEDURES: [Option<NativeProcedure>; 256] = {
            let mut entries = [None; 256];
            #(#rows)*
            entries
        };
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_declarations_reject_signatures_without_an_exact_wire_representation() {
        for (signature, error) in [
            ("fn call(x: Vec<i32>);", "plain native type path"),
            ("fn call(x: <T as Trait>::Item);", "plain native type path"),
            ("fn call(x: ::game::Item);", "plain native type path"),
            ("fn call() {}", "without a body"),
            ("unsafe fn call();", "without a body"),
            ("fn call<T>();", "without a body"),
            (
                "#[native(unknown_return)] fn call() -> _;",
                "unexpected return type",
            ),
            ("fn call(a: i32, b: _);", "audited together"),
        ] {
            let src = format!("trait Catalog {{ #[native(opcode = 10)] {signature} }}");
            let error_text = expand(syn::parse_str(&src).unwrap())
                .unwrap_err()
                .to_string();
            assert!(error_text.contains(error), "{signature}: {error_text}");
        }
    }
}
