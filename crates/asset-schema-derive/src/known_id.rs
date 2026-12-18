//! Implement numeric and named lookup for declared game constants.
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Attribute, Data, DeriveInput, Expr, Fields, Ident, Lit};

fn documentation(attrs: &[Attribute]) -> syn::Result<String> {
    let mut text = String::new();
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("doc")) {
        let Expr::Lit(syn::ExprLit {
            lit: Lit::Str(line),
            ..
        }) = &attr.meta.require_name_value()?.value
        else {
            return Err(syn::Error::new_spanned(
                attr,
                "expected a documentation string",
            ));
        };
        text.push_str(&line.value());
        text.push('\n');
    }
    Ok(text)
}

pub(super) fn expand(item: DeriveInput) -> syn::Result<TokenStream> {
    let Data::Enum(data) = item.data else {
        return Err(syn::Error::new_spanned(
            item.ident,
            "KnownId requires an enum",
        ));
    };
    let name = item.ident;
    let repr: Ident = item
        .attrs
        .iter()
        .find(|a| a.path().is_ident("repr"))
        .ok_or_else(|| syn::Error::new_spanned(&name, "KnownId requires an integer repr"))?
        .parse_args()?;
    let enum_doc = documentation(&item.attrs)?;
    let mut names = Vec::new();
    let mut docs = Vec::new();
    let mut resources = Vec::new();
    for variant in data.variants {
        if !matches!(variant.fields, Fields::Unit) {
            return Err(syn::Error::new_spanned(
                variant,
                "KnownId requires fieldless variants",
            ));
        }
        let resource = variant
            .attrs
            .iter()
            .find(|a| a.path().is_ident("resource"))
            .map(|a| a.parse_args::<Expr>())
            .transpose()?;
        resources.push(resource.map_or_else(|| quote!(None), |expr| quote!(Some(#expr))));
        docs.push(documentation(&variant.attrs)?);
        names.push(variant.ident);
    }
    let index_base = item
        .attrs
        .iter()
        .find(|attr| attr.path().is_ident("index_base"))
        .map(|attr| attr.parse_args::<syn::LitInt>())
        .transpose()?;
    let index = index_base.map(|base| {
        quote! {
            pub const fn index(self) -> usize { self as usize - #base }
        }
    });
    let lookup_name = item
        .attrs
        .iter()
        .find(|attr| attr.path().is_ident("index_lookup"))
        .map(|attr| attr.parse_args::<syn::LitStr>())
        .transpose()?;
    let from_index = lookup_name.map(|domain| quote! {
        pub fn from_index(index: usize) -> Result<Self, ::symphonia_constants::UnknownId> {
            Self::ALL.get(index).copied().ok_or(::symphonia_constants::UnknownId(#domain, index as u32))
        }
    });
    // Script arguments are i32 and asset selectors are u32. Keep each enum's
    // native representation and only provide infallible lossless widenings.
    let wide_conversion = |wide: TokenStream| {
        quote! {
            impl From<#name> for #wide {
                fn from(value: #name) -> Self { #wide::from(value.raw()) }
            }
            impl TryFrom<#wide> for #name {
                type Error = ::symphonia_constants::UnknownId;
                fn try_from(value: #wide) -> Result<Self, ::symphonia_constants::UnknownId> {
                    let raw = #repr::try_from(value).map_err(|_| {
                        ::symphonia_constants::UnknownId(stringify!(#name), value as u32)
                    })?;
                    Self::try_from(raw)
                }
            }
        }
    };
    let mut conversions = TokenStream::new();
    if repr == "u8" || repr == "u16" {
        conversions.extend(wide_conversion(quote!(u32)));
    }
    if repr == "u8" || repr == "u16" || repr == "i16" {
        conversions.extend(wide_conversion(quote!(i32)));
    }
    let count = names.len();
    Ok(quote! {
        #conversions
        impl #name {
            pub const ALL: [Self; #count] = [#(Self::#names),*];
            #index
            #from_index
            pub const fn raw(self) -> #repr { self as #repr }
            pub const fn name(self) -> &'static str {
                match self { #(Self::#names => stringify!(#names)),* }
            }
            pub const fn resource_name(self) -> Option<&'static str> {
                match self { #(Self::#names => #resources),* }
            }
        }
        impl ::symphonia_constants::KnownId for #name {
            const ALL: &'static [Self] = &Self::ALL;
            const TYPE_NAME: &'static str = stringify!(#name);
            const DOCUMENTATION: &'static str = #enum_doc;
            fn value(self) -> u32 { self as u32 }
            fn script_value(self) -> i64 { self as i64 }
            fn name(self) -> &'static str { self.name() }
            fn documentation(self) -> &'static str {
                match self { #(Self::#names => #docs),* }
            }
            fn resource_name(self) -> Option<&'static str> { self.resource_name() }
        }
        impl From<#name> for #repr {
            fn from(value: #name) -> Self { value.raw() }
        }
        impl TryFrom<#repr> for #name {
            type Error = ::symphonia_constants::UnknownId;
            fn try_from(value: #repr) -> Result<Self, ::symphonia_constants::UnknownId> {
                match value {
                    #(v if v == Self::#names as #repr => Ok(Self::#names),)*
                    _ => Err(::symphonia_constants::UnknownId(stringify!(#name), value as u32)),
                }
            }
        }
        impl ::std::str::FromStr for #name {
            type Err = ::symphonia_constants::UnknownName;
            fn from_str(value: &str) -> Result<Self, ::symphonia_constants::UnknownName> {
                match value {
                    #(stringify!(#names) => Ok(Self::#names),)*
                    _ => Err(::symphonia_constants::UnknownName(stringify!(#name), value.into())),
                }
            }
        }
        impl ::std::fmt::Display for #name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(self.name())
            }
        }
    })
}
