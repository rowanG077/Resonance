use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    Data, DeriveInput, Fields, Path, Token, Type, parse::Parser, parse_quote,
    punctuated::Punctuated,
};

pub fn expand(args: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    let mut definition: DeriveInput = syn::parse2(item)?;
    let mut derives = Vec::new();
    let mut policies = Vec::new();
    for arg in Punctuated::<Path, Token![,]>::parse_terminated.parse2(args)? {
        if arg.is_ident("strict") {
            policies.push(quote!(deny_unknown_fields));
        } else if arg.is_ident("snake_case") {
            policies.push(quote!(rename_all = "snake_case"));
        } else if arg.is_ident("omit_none") {
            match &mut definition.data {
                Data::Struct(record) => omit_none(&mut record.fields),
                Data::Enum(sum) => {
                    for variant in &mut sum.variants {
                        omit_none(&mut variant.fields);
                    }
                }
                Data::Union(_) => {
                    return Err(syn::Error::new_spanned(arg, "expected struct or enum"));
                }
            }
        } else {
            derives.push(arg);
        }
    }
    Ok(quote! {
        #[derive(Debug, Clone, ::serde::Serialize, ::serde::Deserialize,
                 ::symphonia_script::AssetSchema, #(#derives),*)]
        #(#[serde(#policies)])*
        #definition
    })
}

fn omit_none(fields: &mut Fields) {
    // Omitting tuple elements could change the positions of later fields.
    let Fields::Named(fields) = fields else {
        return;
    };
    for field in &mut fields.named {
        if let Type::Path(ty) = &field.ty
            && ty.path.segments.last().is_some_and(|s| s.ident == "Option")
            && !field.attrs.iter().any(|a| a.path().is_ident("serde"))
        {
            field
                .attrs
                .push(parse_quote!(#[serde(default, skip_serializing_if = "Option::is_none")]));
        }
    }
}
