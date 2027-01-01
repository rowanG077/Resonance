use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Data, DeriveInput, Fields, GenericArgument, GenericParam, Type};

fn arguments(ty: &Type) -> Vec<&Type> {
    match ty {
        Type::Path(path) => path
            .path
            .segments
            .last()
            .map(|segment| match &segment.arguments {
                syn::PathArguments::AngleBracketed(args) => args
                    .args
                    .iter()
                    .filter_map(|arg| {
                        if let GenericArgument::Type(ty) = arg {
                            Some(ty)
                        } else {
                            None
                        }
                    })
                    .collect(),
                _ => vec![],
            })
            .unwrap_or_default(),
        Type::Tuple(tuple) => tuple.elems.iter().collect(),
        Type::Array(array) => vec![&array.elem],
        _ => vec![],
    }
}
fn parameter(ty: &Type, parameters: &[syn::Ident]) -> Option<usize> {
    let Type::Path(path) = ty else { return None };
    parameters.iter().position(|name| path.path.is_ident(name))
}
fn contains(ty: &Type, parameters: &[syn::Ident]) -> bool {
    parameter(ty, parameters).is_some() || arguments(ty).iter().any(|ty| contains(ty, parameters))
}
fn count(ty: &Type, parameter_name: &syn::Ident) -> usize {
    if parameter(ty, std::slice::from_ref(parameter_name)).is_some() {
        return 1;
    }
    let children = arguments(ty);
    if !children
        .iter()
        .any(|ty| contains(ty, std::slice::from_ref(parameter_name)))
    {
        return 0;
    }
    match ty {
        Type::Tuple(_) => children.iter().map(|ty| count(ty, parameter_name)).sum(),
        Type::Path(path) if path.path.segments.last().unwrap().ident == "Option" => {
            count(children[0], parameter_name)
        }
        _ => 2,
    }
}
fn map(ty: &Type, value: TokenStream, parameters: &[syn::Ident]) -> syn::Result<TokenStream> {
    if !contains(ty, parameters) {
        return Ok(value);
    }
    let result = map_result(ty, value, parameters)?;
    Ok(quote!(#result?))
}

// A nested callback returns the mapper's Result directly. Only the enclosing
// field or aggregate needs to propagate the error with `?`.
fn map_result(
    ty: &Type,
    value: TokenStream,
    parameters: &[syn::Ident],
) -> syn::Result<TokenStream> {
    if let Some(index) = parameter(ty, parameters) {
        let mapper = format_ident!("__try_map_{index}");
        return Ok(quote!(#mapper(#value)));
    }
    if !contains(ty, parameters) {
        return Ok(quote!(::core::result::Result::Ok::<_, __TryMapError>(#value)));
    }
    let callback = |ty: &Type| -> syn::Result<_> {
        let result = map_result(ty, quote!(__try_map_value), parameters)?;
        Ok(quote!(|__try_map_value| #result))
    };
    let children = arguments(ty);
    let parts = |types: &[&Type]| -> syn::Result<_> {
        let names: Vec<_> = (0..types.len())
            .map(|i| format_ident!("__try_map_value_{i}"))
            .collect();
        let mapped = types
            .iter()
            .zip(&names)
            .map(|(ty, name)| map(ty, quote!(#name), parameters))
            .collect::<syn::Result<Vec<_>>>()?;
        Ok((names, mapped))
    };
    Ok(match ty {
        Type::Tuple(_) => {
            let (names, mapped) = parts(&children)?;
            quote!({ let (#(#names,)*) = #value; ::core::result::Result::Ok::<_, __TryMapError>((#(#mapped,)*)) })
        }
        Type::Array(array) => {
            let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Int(len),
                ..
            }) = &array.len
            else {
                return Err(syn::Error::new_spanned(
                    &array.len,
                    "mapped array length must be a literal",
                ));
            };
            let types = vec![array.elem.as_ref(); len.base10_parse::<usize>()?];
            let (names, mapped) = parts(&types)?;
            quote!({ let [#(#names),*] = #value; ::core::result::Result::Ok::<_, __TryMapError>([#(#mapped),*]) })
        }
        Type::Path(path) => {
            let kind = &path.path.segments.last().unwrap().ident;
            if kind == "Option" || kind == "Vec" {
                let mapped = callback(children[0])?;
                if kind == "Option" {
                    quote!(#value.map(#mapped).transpose())
                } else {
                    quote!(#value.into_iter().map(#mapped).collect::<::core::result::Result<_, __TryMapError>>())
                }
            } else if kind == "BTreeMap"
                && children.len() == 2
                && !contains(children[0], parameters)
            {
                // Values bind in key order. Preserve identity and ordering of the source keys.
                let mapped = map(children[1], quote!(__try_map_entry), parameters)?;
                quote!(#value.into_iter().map(|(__try_map_key, __try_map_entry)| {
                    ::core::result::Result::Ok::<_, __TryMapError>((__try_map_key, #mapped))
                }).collect::<::core::result::Result<_, __TryMapError>>())
            } else {
                let callbacks = children
                    .into_iter()
                    .map(callback)
                    .collect::<syn::Result<Vec<_>>>()?;
                quote!(#value.try_map(#(#callbacks),*))
            }
        }
        _ => return Err(syn::Error::new_spanned(ty, "unsupported mapped field type")),
    })
}
fn fields(
    constructor: TokenStream,
    fields: &Fields,
    parameters: &[syn::Ident],
    destructure: bool,
) -> syn::Result<(TokenStream, TokenStream)> {
    let mut names = Vec::new();
    let mut mapped = Vec::new();
    for (index, field) in fields.iter().enumerate() {
        let member = field
            .ident
            .clone()
            .map(syn::Member::Named)
            .unwrap_or_else(|| syn::Member::Unnamed(syn::Index::from(index)));
        let name = format_ident!("__try_map_field_{index}");
        let value = if destructure {
            quote!(#name)
        } else {
            quote!(self.#member)
        };
        let mapped_value = map(&field.ty, value, parameters)?;
        if matches!(fields, Fields::Named(_)) {
            names.push(quote!(#member: #name));
            mapped.push(quote!(#member: #mapped_value));
        } else {
            names.push(quote!(#name));
            mapped.push(mapped_value);
        }
    }
    Ok(match fields {
        Fields::Named(_) => (
            quote!(#constructor { #(#names),* }),
            quote!(#constructor { #(#mapped),* }),
        ),
        Fields::Unnamed(_) => (
            quote!(#constructor(#(#names),*)),
            quote!(#constructor(#(#mapped),*)),
        ),
        Fields::Unit => (constructor.clone(), constructor),
    })
}
pub fn expand(input: DeriveInput) -> syn::Result<TokenStream> {
    if input.generics.where_clause.is_some()
        || input
            .generics
            .params
            .iter()
            .any(|p| !matches!(p, GenericParam::Type(t) if t.bounds.is_empty()))
    {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "TryMap requires unbounded type parameters",
        ));
    }
    let parameters: Vec<_> = input
        .generics
        .type_params()
        .map(|p| p.ident.clone())
        .collect();
    if parameters.is_empty() {
        return Err(syn::Error::new_spanned(
            input.ident,
            "TryMap requires a type parameter",
        ));
    }
    let groups: Vec<_> = match &input.data {
        Data::Struct(data) => vec![&data.fields],
        Data::Enum(data) => data.variants.iter().map(|v| &v.fields).collect(),
        Data::Union(_) => {
            return Err(syn::Error::new_spanned(
                input.ident,
                "TryMap cannot map a union",
            ));
        }
    };
    let outputs: Vec<_> = (0..parameters.len())
        .map(|i| format_ident!("__TryMapTo{i}"))
        .collect();
    let callbacks = parameters.iter().enumerate().map(|(index, ty)| {
        let name = format_ident!("__try_map_{index}");
        let to = &outputs[index];
        let once = groups
            .iter()
            .all(|fields| fields.iter().map(|f| count(&f.ty, ty)).sum::<usize>() <= 1);
        if once {
            quote!(#name: impl FnOnce(#ty) -> ::core::result::Result<#to, __TryMapError>)
        } else {
            quote!(mut #name: impl FnMut(#ty) -> ::core::result::Result<#to, __TryMapError>)
        }
    });
    let name = &input.ident;
    let body = match &input.data {
        Data::Struct(data) => fields(quote!(#name), &data.fields, &parameters, false)?.1,
        Data::Enum(data) => {
            let arms = data
                .variants
                .iter()
                .map(|variant| {
                    let variant_name = &variant.ident;
                    let (pattern, value) = fields(
                        quote!(#name::#variant_name),
                        &variant.fields,
                        &parameters,
                        true,
                    )?;
                    Ok(quote!(#pattern => #value))
                })
                .collect::<syn::Result<Vec<_>>>()?;
            quote!(match self { #(#arms),* })
        }
        Data::Union(_) => unreachable!(),
    };
    let (implementation, arguments, constraints) = input.generics.split_for_impl();
    let arity = (parameters.len() > 6).then(|| quote! {
        #[expect(clippy::too_many_arguments, reason = "The generated method takes one mapper per type parameter.")]
    });
    Ok(quote! {
        impl #implementation #name #arguments #constraints {
            #arity
            pub fn try_map<#(#outputs),*, __TryMapError>(self, #(#callbacks),*) -> ::core::result::Result<#name<#(#outputs),*>, __TryMapError> {
                ::core::result::Result::Ok(#body)
            }
        }
    })
}
