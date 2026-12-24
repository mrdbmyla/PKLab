#![forbid(unsafe_code)]

use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::{
    parse_macro_input, parse_quote, punctuated::Punctuated, spanned::Spanned, Attribute, Data,
    DeriveInput, Error, Expr, ExprLit, Fields, Generics, Ident, Lit, LitByteStr, Meta, Result,
    Token,
};

#[derive(Default)]
struct Container {
    in_place_only: bool,
    load_post: Option<Expr>,
    store_pre: Option<Expr>,
    store_post: Option<Expr>,
}

#[derive(Default)]
struct FieldRules {
    skip_load: bool,
    skip_store: bool,
    load_value: Option<Expr>,
    load_in_place: Option<Expr>,
    store_with: Option<Expr>,
}

struct FieldInfo {
    binding: Ident,
    member: TokenStream,
    named: bool,
    rules: FieldRules,
}

fn code(meta: &Meta) -> Result<Expr> {
    match &meta.require_name_value()?.value {
        Expr::Lit(ExprLit {
            lit: Lit::Str(text),
            ..
        }) => text.parse(),
        other => Err(Error::new(other.span(), "chaine de code attendue")),
    }
}

fn options(attr: &Attribute) -> Result<Punctuated<Meta, Token![,]>> {
    attr.parse_args_with(Punctuated::parse_terminated)
}

fn unknown(meta: &Meta) -> Error {
    Error::new(meta.span(), "option inconnue")
}

fn container_rules(attrs: &[Attribute]) -> Result<Container> {
    let mut rules = Container::default();
    for attr in attrs {
        if attr.path().is_ident("load") {
            for meta in options(attr)? {
                if meta.path().is_ident("in_place_only") {
                    rules.in_place_only = true;
                } else if meta.path().is_ident("post") {
                    rules.load_post = Some(code(&meta)?);
                } else {
                    return Err(unknown(&meta));
                }
            }
        } else if attr.path().is_ident("store") {
            for meta in options(attr)? {
                if meta.path().is_ident("pre") {
                    rules.store_pre = Some(code(&meta)?);
                } else if meta.path().is_ident("post") {
                    rules.store_post = Some(code(&meta)?);
                } else {
                    return Err(unknown(&meta));
                }
            }
        }
    }
    Ok(rules)
}

fn field_rules(attrs: &[Attribute]) -> Result<FieldRules> {
    let mut rules = FieldRules::default();
    for attr in attrs {
        let (load, store) = if attr.path().is_ident("savestate") {
            (true, true)
        } else if attr.path().is_ident("load") {
            (true, false)
        } else if attr.path().is_ident("store") {
            (false, true)
        } else {
            continue;
        };
        for meta in options(attr)? {
            let path = meta.path();
            if path.is_ident("skip") {
                rules.skip_load |= load;
                rules.skip_store |= store;
            } else if load && !store && path.is_ident("value") {
                rules.load_value = Some(code(&meta)?);
            } else if load && !store && path.is_ident("with_in_place") {
                rules.load_in_place = Some(code(&meta)?);
            } else if store && !load && path.is_ident("with") {
                rules.store_with = Some(code(&meta)?);
            } else {
                return Err(unknown(&meta));
            }
        }
    }
    Ok(rules)
}

fn field_infos(fields: &Fields) -> Result<Vec<FieldInfo>> {
    fields
        .iter()
        .enumerate()
        .map(|(i, field)| {
            let (binding, member) = match &field.ident {
                Some(name) => (name.clone(), quote!(#name)),
                None => {
                    let index = syn::Index::from(i);
                    (format_ident!("field_{i}"), quote!(#index))
                }
            };
            Ok(FieldInfo {
                binding,
                member,
                named: field.ident.is_some(),
                rules: field_rules(&field.attrs)?,
            })
        })
        .collect()
}

fn bindings(fields: &[FieldInfo]) -> TokenStream {
    let pairs = fields.iter().map(|f| {
        let (member, binding) = (&f.member, &f.binding);
        if f.named {
            quote!(#binding)
        } else {
            quote!(#member: #binding)
        }
    });
    quote!({ #(#pairs),* })
}

fn marker(field: &FieldInfo, marked: bool) -> TokenStream {
    if marked {
        let name = LitByteStr::new(field.binding.to_string().as_bytes(), Span::call_site());
        quote!(save.start_field(#name)?;)
    } else {
        TokenStream::new()
    }
}

fn load_new(fields: &[FieldInfo]) -> TokenStream {
    let loads = fields.iter().map(|f| {
        let member = &f.member;
        if let Some(value) = &f.rules.load_value {
            quote!(#member: #value)
        } else if f.rules.skip_load {
            quote!(#member: ::core::default::Default::default())
        } else {
            quote!(#member: ::emu_utils::Loadable::load(save)?)
        }
    });
    quote!({ #(#loads),* })
}

fn load_in_place(fields: &[FieldInfo], marked: bool) -> TokenStream {
    fields
        .iter()
        .map(|f| {
            let binding = &f.binding;
            if let Some(value) = &f.rules.load_value {
                quote!(*#binding = #value;)
            } else if f.rules.skip_load {
                quote!(let _ = #binding;)
            } else {
                let marker = marker(f, marked);
                if let Some(expr) = &f.rules.load_in_place {
                    quote!(#marker #expr;)
                } else {
                    quote!(#marker ::emu_utils::LoadableInPlace::load_in_place(#binding, save)?;)
                }
            }
        })
        .collect()
}

fn store(fields: &[FieldInfo], marked: bool) -> TokenStream {
    fields
        .iter()
        .map(|f| {
            let binding = &f.binding;
            if f.rules.skip_store {
                quote!(let _ = #binding;)
            } else {
                let marker = marker(f, marked);
                if let Some(expr) = &f.rules.store_with {
                    quote!(#marker #expr;)
                } else {
                    quote!(#marker ::emu_utils::Storable::store(#binding, save)?;)
                }
            }
        })
        .collect()
}

fn bounded(generics: &Generics, bound: &TokenStream) -> Generics {
    let mut generics = generics.clone();
    for param in generics.type_params_mut() {
        param.bounds.push(parse_quote!(#bound));
    }
    generics
}

fn expand(input: &DeriveInput) -> Result<TokenStream> {
    let name = &input.ident;
    let rules = container_rules(&input.attrs)?;
    let marked = rules.in_place_only;
    let (new_body, in_place_body, store_body) = match &input.data {
        Data::Struct(data) => {
            let fields = field_infos(&data.fields)?;
            let pattern = bindings(&fields);
            let (new, load, store) = (
                load_new(&fields),
                load_in_place(&fields, marked),
                store(&fields, marked),
            );
            (
                quote!(::core::result::Result::Ok(Self #new)),
                quote!(let Self #pattern = &mut *self; #load),
                quote!(let Self #pattern = &mut *self; #store),
            )
        }
        Data::Enum(data) => {
            let count = data.variants.len();
            if count > 256 {
                return Err(Error::new(name.span(), "plus de 256 variantes"));
            }
            let (mut new_arms, mut in_place_arms, mut store_arms) = (vec![], vec![], vec![]);
            for (tag, variant) in data.variants.iter().enumerate() {
                let tag = tag as u8;
                let variant_name = &variant.ident;
                let fields = field_infos(&variant.fields)?;
                let pattern = bindings(&fields);
                let new = load_new(&fields);
                let load = load_in_place(&fields, false);
                let store = store(&fields, false);
                new_arms.push(quote!(#tag => Self::#variant_name #new));
                in_place_arms.push(quote!((#tag, Self::#variant_name #pattern) => { #load }));
                store_arms.push(quote!(Self::#variant_name #pattern => {
                    save.store_raw::<u8>(#tag);
                    #store
                }));
            }
            let in_place = if rules.in_place_only {
                quote! {
                    match (save.load_raw::<u8>()?, &mut *self) {
                        #(#in_place_arms)*
                        _ => return ::core::result::Result::Err(__S::invalid_enum()),
                    }
                }
            } else {
                quote!(*self = <Self as ::emu_utils::Loadable>::load(save)?;)
            };
            (
                quote!(::core::result::Result::Ok(match save.load_raw::<u8>()? {
                    #(#new_arms,)*
                    _ => return ::core::result::Result::Err(__S::invalid_enum()),
                })),
                in_place,
                quote!(match &mut *self { #(#store_arms)* }),
            )
        }
        Data::Union(_) => return Err(Error::new(name.span(), "union non prise en charge")),
    };

    let load_post = rules.load_post.iter();
    let store_pre = rules.store_pre.iter();
    let store_post = rules.store_post.iter();
    let (_, ty_generics, _) = input.generics.split_for_impl();
    let place = bounded(&input.generics, &quote!(::emu_utils::LoadableInPlace));
    let (place_impl, _, place_where) = place.split_for_impl();
    let storable = bounded(&input.generics, &quote!(::emu_utils::Storable));
    let (store_impl, _, store_where) = storable.split_for_impl();

    let new_impl = if rules.in_place_only {
        TokenStream::new()
    } else {
        let load = bounded(&input.generics, &quote!(::emu_utils::Loadable));
        let (load_impl, _, load_where) = load.split_for_impl();
        quote! {
            #[automatically_derived]
            impl #load_impl ::emu_utils::Loadable for #name #ty_generics #load_where {
                fn load<__S: ::emu_utils::ReadSavestate>(
                    save: &mut __S,
                ) -> ::core::result::Result<Self, __S::Error> {
                    #new_body
                }
            }
        }
    };
    Ok(quote! {
        #new_impl

        #[automatically_derived]
        impl #place_impl ::emu_utils::LoadableInPlace for #name #ty_generics #place_where {
            fn load_in_place<__S: ::emu_utils::ReadSavestate>(
                &mut self,
                save: &mut __S,
            ) -> ::core::result::Result<(), __S::Error> {
                #in_place_body
                #(#load_post;)*
                ::core::result::Result::Ok(())
            }
        }

        #[automatically_derived]
        impl #store_impl ::emu_utils::Storable for #name #ty_generics #store_where {
            fn store<__S: ::emu_utils::WriteSavestate>(
                &mut self,
                save: &mut __S,
            ) -> ::core::result::Result<(), __S::Error> {
                #(#store_pre;)*
                #store_body
                #(#store_post;)*
                ::core::result::Result::Ok(())
            }
        }
    })
}

#[proc_macro_derive(Savestate, attributes(savestate, load, store))]
pub fn derive_savestate(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(&input)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}
