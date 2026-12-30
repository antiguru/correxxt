//! `#[derive(HeldBytes)]`, which sums the bytes a heap object's body holds
//! outside its slot from a rule on each of its fields.
//!
//! This crate is a part of correxxt, and `correxxt-core` re-exports the derive
//! beside the trait it implements.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::{format_ident, quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Error, Fields, LitStr, Path, parse_macro_input};

/// Implements `correxxt_core::HeldBytes` as the sum over the fields of the
/// value, or of its variant. Every field says how it counts:
///
/// * `#[held(count)]`: what the field's own `HeldBytes` answers.
/// * `#[held(with = path)]`: what `path`, given a reference to the field,
///   answers.
/// * `#[held(plain)]`: nothing, because its type is `Copy` and so owns no
///   allocation. The derive has the compiler check that.
/// * `#[held(skip = "reason")]`: nothing, for the reason given.
///
/// A field with no rule, and a skip with no reason, fail to compile.
#[proc_macro_derive(HeldBytes, attributes(held))]
pub fn derive_held_bytes(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(&input)
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

fn expand(input: &DeriveInput) -> Result<Tokens, Error> {
    let name = &input.ident;
    let mut checks = Vec::new();
    let arms = match &input.data {
        Data::Struct(data) => vec![arm(quote!(#name), &data.fields, &mut checks)?],
        Data::Enum(data) => data
            .variants
            .iter()
            .map(|variant| {
                let ident = &variant.ident;
                arm(quote!(#name::#ident), &variant.fields, &mut checks)
            })
            .collect::<Result<_, _>>()?,
        Data::Union(_) => {
            return Err(Error::new_spanned(
                name,
                "a union does not say which field it holds",
            ));
        }
    };
    Ok(quote! {
        const _: () = {
            #[allow(dead_code)]
            const fn plain<T: ::core::marker::Copy>() {}
            #(#checks)*
        };
        impl ::correxxt_core::HeldBytes for #name {
            #[inline]
            fn held_bytes(&self) -> usize {
                match self { #(#arms)* }
            }
        }
    })
}

/// The match arm of one struct or variant, named by `path`: its counted fields
/// bound, and summed. Appends to `checks` what the compiler is to check.
fn arm(path: Tokens, fields: &Fields, checks: &mut Vec<Tokens>) -> Result<Tokens, Error> {
    let mut bindings = Vec::new();
    let mut terms = Vec::new();
    // Every field without a rule is reported, not the first alone.
    let mut errors: Option<Error> = None;
    for (index, field) in fields.iter().enumerate() {
        let binding = format_ident!("field{index}");
        let member = field.ident.as_ref().map_or_else(
            || {
                let index = syn::Index::from(index);
                quote!(#index)
            },
            |ident| quote!(#ident),
        );
        let ty = &field.ty;
        let term = match rule(field) {
            Ok(Rule::Count) => {
                quote_spanned!(ty.span()=> ::correxxt_core::HeldBytes::held_bytes(#binding))
            }
            Ok(Rule::With(function)) => quote!(#function(#binding)),
            Ok(Rule::Plain) => {
                checks.push(quote_spanned!(ty.span()=> plain::<#ty>();));
                continue;
            }
            Ok(Rule::Skip) => continue,
            Err(error) => {
                errors = Some(match errors {
                    Some(mut errors) => {
                        errors.combine(error);
                        errors
                    }
                    None => error,
                });
                continue;
            }
        };
        bindings.push(quote!(#member: #binding,));
        terms.push(term);
    }
    if let Some(errors) = errors {
        return Err(errors);
    }
    if terms.is_empty() {
        terms.push(quote!(0));
    }
    Ok(quote!(#path { #(#bindings)* .. } => #(#terms)+*,))
}

/// How a field counts, as [`derive_held_bytes`] says.
enum Rule {
    Count,
    With(Path),
    Plain,
    Skip,
}

/// The one rule `field` carries.
fn rule(field: &syn::Field) -> Result<Rule, Error> {
    let mut found = None;
    for attribute in field.attrs.iter().filter(|a| a.path().is_ident("held")) {
        attribute.parse_nested_meta(|meta| {
            let rule = if meta.path.is_ident("count") {
                Rule::Count
            } else if meta.path.is_ident("with") {
                Rule::With(meta.value()?.parse()?)
            } else if meta.path.is_ident("plain") {
                Rule::Plain
            } else if meta.path.is_ident("skip") {
                let reason: LitStr = meta.value()?.parse()?;
                if reason.value().trim().is_empty() {
                    return Err(Error::new_spanned(reason, "a skipped field needs a reason"));
                }
                Rule::Skip
            } else {
                return Err(meta.error("expected `count`, `with`, `plain` or `skip`"));
            };
            if found.replace(rule).is_some() {
                return Err(meta.error("a field takes one rule"));
            }
            Ok(())
        })?;
    }
    found.ok_or_else(|| {
        Error::new_spanned(
            field,
            "say how this field counts toward the heap limit: `#[held(count)]`, \
             `#[held(with = path)]`, `#[held(plain)]` or `#[held(skip = \"reason\")]`",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::expand;
    use syn::{DeriveInput, parse_quote};

    /// The messages of the errors `input` expands to.
    fn refused(input: &DeriveInput) -> Vec<String> {
        expand(input)
            .expect_err("the derive takes no such field")
            .into_iter()
            .map(|error| error.to_string())
            .collect()
    }

    /// **A field with no rule is refused**, in a struct and in a variant, and
    /// each such field by an error of its own.
    #[test]
    fn a_field_without_a_rule_is_refused() {
        let errors = refused(&parse_quote! {
            struct Store {
                #[held(plain)]
                used: usize,
                slots: Vec<u32>,
                names: Vec<u8>,
            }
        });
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(
            errors.iter().all(|error| error.starts_with("say how")),
            "{errors:?}"
        );
        let errors = refused(&parse_quote! {
            enum State {
                Closed,
                Open(#[held(plain)] u8, Vec<u8>),
            }
        });
        assert_eq!(errors.len(), 1, "{errors:?}");
    }

    /// A skip says why, and a field takes one of the four rules.
    #[test]
    fn a_rule_that_says_too_little_or_too_much_is_refused() {
        for (field, error) in [
            (quote::quote!(#[held(skip)] a: Vec<u8>), "expected `=`"),
            (
                quote::quote!(#[held(skip = " ")] a: Vec<u8>),
                "a skipped field needs a reason",
            ),
            (
                quote::quote!(#[held(count, plain)] a: u8),
                "a field takes one rule",
            ),
            (
                quote::quote!(#[held(count)] #[held(plain)] a: u8),
                "a field takes one rule",
            ),
            (
                quote::quote!(#[held(ignore)] a: u8),
                "expected `count`, `with`, `plain` or `skip`",
            ),
        ] {
            let errors = refused(&parse_quote!(struct Store { #field }));
            assert_eq!(errors, [error], "{field}");
        }
    }
}
