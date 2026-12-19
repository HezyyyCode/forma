//! Compile a static, checked subset of Fluent for Forma.
mod pattern;
use pattern::{Compiler, Kind};
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use syn::{
    Ident, LitStr, Token, Visibility,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
};

struct Input {
    vis: Visibility,
    name: Ident,
    strict: bool,
    resources: Punctuated<(LitStr, LitStr), Token![,]>,
}
mod kw {
    syn::custom_keyword!(strict);
}
impl Parse for Input {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let vis = input.parse()?;
        input.parse::<Token![mod]>()?;
        let name = input.parse()?;
        let body;
        syn::braced!(body in input);
        let strict = body.peek(kw::strict);
        if strict {
            body.parse::<kw::strict>()?;
            body.parse::<Token![;]>()?;
        }
        body.parse::<Token![default]>()?;
        let resources = body.parse_terminated(
            |entry| {
                let tag = entry.parse()?;
                entry.parse::<Token![=>]>()?;
                Ok((tag, entry.parse()?))
            },
            Token![,],
        )?;
        if resources.is_empty() {
            return Err(body.error("expected a default locale and resource path"));
        }
        Ok(Self {
            vis,
            name,
            strict,
            resources,
        })
    }
}

/// Compile Fluent files relative to the caller's Cargo manifest. The first
/// resource defines all message identifiers and parameter types. Add
/// `strict;` before `default` to reject gaps in translations.
#[proc_macro]
pub fn catalog(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input = syn::parse_macro_input!(input as Input);
    generate(input)
        .unwrap_or_else(|e| e.into_compile_error())
        .into()
}

fn api() -> TokenStream {
    for name in ["forma", "forma-i18n"] {
        if let Ok(found) = crate_name(name) {
            let ident = match found {
                FoundCrate::Name(n) => format_ident!("{n}"),
                FoundCrate::Itself => format_ident!("{}", name.replace('-', "_")),
            };
            return if name == "forma" {
                quote!(::#ident::i18n)
            } else {
                quote!(::#ident)
            };
        }
    }
    quote!(::forma::i18n)
}

fn generate(
    Input {
        vis,
        name,
        strict,
        resources,
    }: Input,
) -> syn::Result<TokenStream> {
    let api = api();
    let directory = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let mut files = vec![];
    let mut tags = BTreeSet::new();
    let mut schema = BTreeMap::new();
    let mut functions_seen = BTreeSet::new();
    let mut languages = vec![];
    let mut functions = vec![];
    let mut entries = vec![];
    for (index, (tag, file)) in resources.iter().enumerate() {
        let error = |e: String| syn::Error::new(file.span(), format!("{}: {e}", file.value()));
        let locale = tag
            .value()
            .parse::<icu_locale_core::Locale>()
            .map_err(|e| error(e.to_string()))?;
        let tag = locale.to_string();
        if !tags.insert(tag.clone()) {
            return Err(error(format!("duplicate locale {tag}")));
        }
        let path = directory.join(file.value());
        let source = std::fs::read_to_string(&path).map_err(|e| error(e.to_string()))?;
        files.push(quote!(
            const _: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"),"/",#file));
        ));
        let ast = fluent_syntax::parser::parse(source.as_str())
            .map_err(|(_, e)| error(format!("{e:?}")))?;
        let mut compiler = Compiler::new(&ast).map_err(error)?;
        let mut patterns = BTreeMap::new();
        let keys = compiler.keys();
        if index == 0 && keys.is_empty() {
            return Err(error(
                "default catalog must contain at least one message".into(),
            ));
        }
        for (slot, key) in keys.into_iter().enumerate() {
            let (mut ops, mut args) = compiler
                .compile(&key)
                .map_err(|e| error(format!("{key}: {e}")))?;
            if index == 0 {
                for v in args.values_mut() {
                    if *v == Kind::Any {
                        *v = Kind::Text
                    }
                }
                let func = identifier(&key).map_err(error)?;
                if !functions_seen.insert(func.to_string()) {
                    return Err(error(format!("duplicate Rust identifier {func}")));
                }
                let mut parameters = vec![];
                let mut inputs = vec![];
                let mut values = vec![];
                for (param, kind) in &args {
                    let ident = identifier(param).map_err(error)?;
                    let variant = format_ident!("{kind:?}");
                    let (ty, value) = match kind {
                        Kind::Number => (quote!(impl Into<__i::Number>), quote!(#ident.into())),
                        Kind::Text | Kind::Any => (quote!(&'a str), quote!(#ident)),
                        _ => (quote!(__i::#variant), quote!(#ident)),
                    };
                    parameters.push(quote!(__c::Parameter{name:#param,kind:__c::Kind::#variant}));
                    inputs.push(quote!(#ident:#ty));
                    values.push(quote!(__i::Value::#variant(#value)));
                }
                let literal = ops.literal();
                let ctor = quote!(__i::Key::new(&CATALOG,#slot));
                functions.push(if literal {quote!(#[doc=#key] pub const fn #func()->__i::Key{#ctor})}
                    else {quote!(#[doc=#key] pub fn #func<'a>(#(#inputs),*)->__i::Message<'a>{__i::Message::new(#ctor,[#(#values),*])})});
                entries.push(quote!(__c::Entry{id:#key,parameters:&[#(#parameters),*]}));
                schema.insert(key.clone(), (args, literal));
            } else {
                let Some((expected, literal)) = schema.get(&key) else {
                    return Err(error(format!("unknown message {key}")));
                };
                ops.slots(expected.keys().cloned());
                for (p, kind) in args {
                    if !expected
                        .get(&p)
                        .is_some_and(|k| kind == Kind::Any || *k == kind)
                    {
                        return Err(error(format!("{key}: incompatible parameter ${p}")));
                    }
                }
                if *literal && !ops.literal() {
                    return Err(error(format!("{key}: expected a literal")));
                }
            }
            patterns.insert(key, ops);
        }
        let mut data = vec![];
        for k in schema.keys() {
            if let Some(ops) = patterns.get(k) {
                data.push(quote!(Some(#ops)))
            } else if strict {
                return Err(error(format!("missing translation {k}")));
            } else {
                data.push(quote!(None))
            }
        }
        let (script, direction, profile) = profile(&locale);
        languages.push(quote!(__i::compiled::Language{
            tag:#tag,script:#script,direction:__i::LayoutDirection::#direction,profile:&#profile,
            messages:&[#(#data),*],cardinal: ::std::sync::OnceLock::new(),ordinal: ::std::sync::OnceLock::new(),
        }));
    }
    let count = languages.len();
    Ok(quote! {
        #[doc="Compiled Fluent resources and typed messages."]
        #vis mod #name {
            use #api as __i;
            use __i::compiled as __c;
            #(#files)*
            #[doc="Available translations, starting with the default locale."]
            static LANGUAGES:[__c::Language;#count]=[#(#languages),*];
            #[doc="The public message catalog."] pub static CATALOG:__i::Catalog=__i::Catalog{languages:&LANGUAGES,entries:&[#(#entries),*]};
            #(#functions)*
        }
    })
}

fn identifier(key: &str) -> Result<Ident, String> {
    let name = key.replace(['-', '.'], "_");
    syn::parse_str(&name)
        .or_else(|_| syn::parse_str(&format!("r#{name}")))
        .map_err(|_| format!("invalid Rust identifier {key}"))
}

fn profile(locale: &icu_locale_core::Locale) -> (String, Ident, TokenStream) {
    let table = include_str!("profiles.tsv");
    let find = |tag: &str| {
        table.lines().find(|line| {
            line.split_once('\t')
                .is_some_and(|(names, _)| names.split_whitespace().any(|s| s == tag))
        })
    };
    let id = &locale.id;
    let base = id.language.as_str();
    let row = find(&id.to_string())
        .or_else(|| id.region.and_then(|r| find(&format!("{base}-{r}"))))
        .or_else(|| id.script.and_then(|s| find(&format!("{base}-{s}"))))
        .or_else(|| find(base))
        .or_else(|| find("en"))
        .unwrap_or_default();
    let cols: Vec<_> = row.split('\t').collect();
    let script = id
        .script
        .map_or_else(|| cols[1].to_owned(), |s| s.to_string());
    let rtl = if id.script.is_some() {
        matches!(
            script.as_str(),
            "Arab" | "Hebr" | "Thaa" | "Nkoo" | "Adlm" | "Rohg" | "Syrc" | "Samr" | "Mand"
        )
    } else {
        cols[2] == "rtl"
    };
    let dir = Ident::new(if rtl { "Rtl" } else { "Ltr" }, Span::call_site());
    let (digits, group, decimal, minus) = (cols[3], cols[4], cols[5], cols[6]);
    let secondary = cols[7].parse::<usize>().unwrap_or(3);
    let group_four = cols[8] == "1";
    let (percent, date, am, pm) = (cols[9], cols[10], cols[11], cols[12]);
    let mut numbers = String::from("–");
    for c in [digits, group, decimal, minus].concat().chars() {
        if !numbers.contains(c) {
            numbers.push(c);
        }
    }
    let mut charset = numbers.clone();
    let mut literals = [percent, date, am, pm].concat();
    for placeholder in ["#", "{y}", "{m}", "{d}", "{h}", "{H}", "{i}"] {
        literals = literals.replace(placeholder, "");
    }
    for c in literals.chars() {
        if !charset.contains(c) {
            charset.push(c);
        }
    }
    (
        script,
        dir,
        quote!(__c::Profile{digits:#digits,group:#group,decimal:#decimal,minus:#minus,secondary:#secondary,
        group_four:#group_four,percent:#percent,date:#date,am:#am,pm:#pm,numbers:#numbers,charset:#charset}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_requires_a_default_resource_and_accepts_a_trailing_comma() {
        let input = syn::parse_str::<Input>(
            r#"pub mod text { strict; default "en" => "en.ftl", "ar" => "ar.ftl", }"#,
        )
        .unwrap();
        assert!(input.strict);
        assert_eq!(input.resources.len(), 2);
        assert!(syn::parse_str::<Input>("mod text { default }").is_err());
        assert!(syn::parse_str::<Input>(r#"mod text { default "en" => "en.ftl",, }"#).is_err());
    }
}
