//! Register module-level Rust functions with a Correxxt session.
//!
//! Add `correxxt` and `correxxt-macros` to the embedding program. Each
//! routine keeps its ordinary Rust function and gains a module of the same
//! name with a `register` function. Registration affects only the supplied
//! session and uses the Rust function's name, ignoring ASCII case.
//!
//! ```
//! use correxxt::session::{Session, Value};
//! use correxxt_macros as rexx;
//!
//! #[rexx::routine]
//! fn greet(name: String, greeting: Option<String>) -> String {
//!     format!("{}, {name}!", greeting.as_deref().unwrap_or("Hello"))
//! }
//!
//! # fn main() -> Result<(), correxxt::session::Error> {
//! let mut rx = Session::new()?;
//! greet::register(&mut rx);
//! let answer = rx.run(b"return greet('Ada')", &[])?;
//! assert!(matches!(answer, Some(Value::Bytes(s)) if s == b"Hello, Ada!"));
//! # Ok(())
//! # }
//! ```

use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::{Error, ItemFn, LitByteStr, Safety, parse_macro_input};

/// Adapt a synchronous Rust function to a session routine.
///
/// Each parameter implements `correxxt::session::routine::FromRexx`.
/// Use `Vec<u8>` for arbitrary bytes, `String` for UTF-8 and `Scalar` to
/// accept `.nil`. An omitted `Option<T>` is `None`. The return type
/// implements `IntoRexx`, including `()` for a subroutine without a result
/// and `Result<T, RoutineError>` for a routine that can fail.
///
/// With `#[routine(native)]`, a library depending on `correxxt-api`
/// gets a `name::Entry` implementing `correxxt_api::routine::Routine`.
/// The library needs no session or interpreter dependency.
///
/// ```compile_fail
/// #[correxxt_macros::routine(unknown)]
/// fn invalid() {}
/// # fn main() {
/// # let _ = <invalid::Entry as correxxt_api::routine::Routine>::NAME;
/// # }
/// ```
///
/// The adapter needs a concrete signature and a synchronous result.
///
/// ```compile_fail
/// #[correxxt_macros::routine]
/// async fn delayed() {}
/// # fn main() {}
/// ```
///
/// ```compile_fail
/// #[correxxt_macros::routine]
/// fn generic<T>(value: T) -> T { value }
/// # fn main() {}
/// ```
///
/// ```compile_fail
/// #[correxxt_macros::routine]
/// fn borrowed(value: &str) {}
/// # fn main() {}
/// ```
///
/// An explicit ABI is not a Rust routine signature, even where its adapter
/// could otherwise be generated.
/// ```compile_fail
/// #[correxxt_macros::routine]
/// extern "C" fn plain() {}
/// # fn main() -> Result<(), correxxt::session::Error> {
/// # let mut rx = correxxt::session::Session::new()?;
/// # plain::register(&mut rx);
/// # Ok(())
/// # }
/// ```
#[proc_macro_attribute]
pub fn routine(attr: TokenStream, item: TokenStream) -> TokenStream {
    let native = !attr.is_empty();
    if native {
        let mode = parse_macro_input!(attr as syn::Ident);
        if mode != "native" {
            return Error::new_spanned(mode, "expected native")
                .into_compile_error()
                .into();
        }
    }
    let function = parse_macro_input!(item as ItemFn);
    expand(
        &function,
        if native { Kind::Routine } else { Kind::Session },
    )
    .unwrap_or_else(Error::into_compile_error)
    .into()
}

/// Export a method with a first parameter of type `&mut T`, where
/// `T: correxxt_api::method::State`. Use `#[method(init)]` on a function
/// returning the initial `T` without a receiver.
///
/// ```compile_fail
/// use correxxt_api::method::State;
/// use correxxt_api::routine::RoutineError;
/// struct Receiver;
/// impl State for Receiver {
///     fn decode(_: Vec<u8>) -> Result<Self, RoutineError> { Ok(Self) }
///     fn encode(self) -> Result<Vec<u8>, RoutineError> { Ok(Vec::new()) }
/// }
/// #[correxxt_macros::method]
/// fn bad(_: &Receiver) {}
/// # fn main() {
/// # let _ = <bad::Entry as correxxt_api::method::Method>::NAME;
/// # }
/// ```
#[proc_macro_attribute]
pub fn method(attr: TokenStream, item: TokenStream) -> TokenStream {
    let kind = if attr.is_empty() {
        Kind::Method
    } else {
        let mode = parse_macro_input!(attr as syn::Ident);
        if mode != "init" {
            return Error::new_spanned(mode, "expected init")
                .into_compile_error()
                .into();
        }
        Kind::Init
    };
    let function = parse_macro_input!(item as ItemFn);
    expand(&function, kind)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

enum Kind {
    Session,
    Routine,
    Init,
    Method,
}

fn expand(function: &ItemFn, kind: Kind) -> syn::Result<Tokens> {
    let sig = &function.sig;
    if sig.asyncness.is_some()
        || !matches!(sig.safety, Safety::Default)
        || sig.abi.is_some()
        || sig.variadic.is_some()
        || sig.receiver().is_some()
        || !sig.generics.params.is_empty()
        || sig.generics.where_clause.is_some()
    {
        return Err(Error::new_spanned(
            sig,
            "expected a synchronous, safe, non-generic Rust function without a receiver",
        ));
    }
    let name = &sig.ident;
    let visible = &function.vis;
    let external = LitByteStr::new(name.unraw().to_string().as_bytes(), name.span());
    let is_method = matches!(kind, Kind::Method);
    if is_method
        && !matches!(sig.inputs.first(), Some(syn::FnArg::Typed(param))
        if matches!(param.ty.as_ref(), syn::Type::Reference(ty) if ty.mutability.is_some()))
    {
        return Err(Error::new_spanned(
            sig,
            "expected &mut T as the first method parameter",
        ));
    }
    let args: Vec<_> = (usize::from(is_method)..sig.inputs.len())
        .map(|n| format_ident!("arg{n}"))
        .collect();
    let mutable = (!args.is_empty()).then(|| quote!(mut));
    let api = if matches!(kind, Kind::Session) {
        quote!(::correxxt::session::routine)
    } else {
        quote!(::correxxt_api::routine)
    };
    let read = quote! {
        #(let #args = arguments.take()?;)*
        arguments.finish()?;
    };
    let call = quote! {
        #read
        #api::IntoRexx::into_rexx(super::#name(#(#args),*))
    };
    let adapter = match kind {
        Kind::Method | Kind::Init => {
            let name_literal = native_name(name)?;
            let action = if is_method {
                quote! {
                    ::correxxt_api::method::update(state, |receiver| {
                        #api::IntoRexx::into_rexx(super::#name(receiver, #(#args),*))
                    })
                }
            } else {
                quote! {
                    *state = Some(::correxxt_api::method::State::encode(super::#name(#(#args),*))?);
                    Ok(None)
                }
            };
            quote! {
                /// A native method with state in the receiver's class scope.
                pub struct Entry;
                impl ::correxxt_api::method::Method for Entry {
                    const NAME: &'static ::std::ffi::CStr = #name_literal;
                    fn call(
                        state: &mut ::std::option::Option<::std::vec::Vec<u8>>,
                        #mutable arguments: #api::Arguments<'_>,
                    ) -> #api::Answer {
                        #read
                        #action
                    }
                }
            }
        }
        Kind::Routine => {
            let name_literal = native_name(name)?;
            quote! {
                /// A package table entry for the function of the same name.
                pub struct Entry;
                impl #api::Routine for Entry {
                    const NAME: &'static ::std::ffi::CStr = #name_literal;
                    fn call(#mutable arguments: #api::Arguments<'_>) -> #api::Answer { #call }
                }
            }
        }
        Kind::Session => {
            quote! {
                /// Install this routine in one interpreter.
                pub fn register(session: &mut ::correxxt::session::Session) {
                    session.register_routine(#external, |#mutable arguments| { #call });
                }
            }
        }
    };
    Ok(quote! {
        #function
        /// Adapter for the Rust routine of the same name.
        #visible mod #name { #adapter }
    })
}

fn native_name(name: &syn::Ident) -> syn::Result<syn::LitCStr> {
    let text = name.unraw().to_string();
    if !text.is_ascii() {
        return Err(Error::new_spanned(
            name,
            "expected an ASCII package entry name",
        ));
    }
    let name_text = std::ffi::CString::new(text).expect("identifiers contain no NUL");
    Ok(syn::LitCStr::new(&name_text, name.span()))
}
