//! Adapt Rust functions for a Correxxt session or a Rust package table.
//! See [`package`] for named adapters and [`method`] for per-receiver state.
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
/// Mark an `Object<'_>` parameter with `#[rexx(object)]` to borrow a
/// live argument for a message send or a call to a Rexx Routine.
/// Native methods accept the same attribute after the state parameter.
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
    let mut function = parse_macro_input!(item as ItemFn);
    expand(
        &mut function,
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
    let mut function = parse_macro_input!(item as ItemFn);
    expand(&mut function, kind)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

enum Kind {
    Session,
    Routine,
    Init,
    Method,
}

fn expand(function: &mut ItemFn, kind: Kind) -> syn::Result<Tokens> {
    let sig = &mut function.sig;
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
    let visible = &function.vis;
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
    let mut args = Vec::new();
    let mut reads = Vec::new();
    for (n, param) in sig
        .inputs
        .iter_mut()
        .enumerate()
        .skip(usize::from(is_method))
    {
        let syn::FnArg::Typed(param) = param else {
            unreachable!()
        };
        let arg = format_ident!("arg{n}");
        let read = if let Some(index) = param.attrs.iter().position(|a| a.path().is_ident("rexx")) {
            let attr = param.attrs.remove(index);
            if attr.parse_args::<syn::Ident>()? != "object" || matches!(kind, Kind::Session) {
                return Err(Error::new_spanned(
                    attr,
                    "expected #[rexx(object)] on a native entry",
                ));
            }
            quote!(arguments.object()?)
        } else {
            quote!(arguments.take()?)
        };
        reads.push(quote!(let #arg = #read;));
        args.push(arg);
    }
    let name = &function.sig.ident;
    let external = LitByteStr::new(name.unraw().to_string().as_bytes(), name.span());
    let mutable = (!args.is_empty()).then(|| quote!(mut));
    let api = if matches!(kind, Kind::Session) {
        quote!(::correxxt::session::routine)
    } else {
        quote!(::correxxt_api::routine)
    };
    let read = quote! {
        #(#reads)*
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

/// List the entries in a native package. The order of each table is the
/// order of the names in the attribute. The first entry has index zero.
/// Add `library` once in a native cdylib to export `RexxGetPackage`.
/// Without it, the tables are available only to Rust callers.
///
/// ```
/// use correxxt_macros as rexx;
/// use correxxt::session::{Session, Value};
///
/// #[rexx::routine(native)]
/// fn rxbytesdemo(value: Vec<u8>) -> Vec<u8> { value }
///
/// #[rexx::package(routines(rxbytesdemo))]
/// struct Demo;
///
/// # fn main() -> Result<(), correxxt::session::Error> {
/// let mut rx = Session::new()?;
/// for &(name, call) in Demo::ROUTINES {
///     rx.register_routine(name.to_bytes(), call);
/// }
/// assert!(matches!(rx.run(b"return rxbytesdemo('00ff'x)", &[])?,
///     Some(Value::Bytes(s)) if s == [0, 255]));
/// # Ok(())
/// # }
/// ```
///
/// ```compile_fail
/// #[correxxt_macros::routine(native)]
/// fn rxbytesdemo() {}
/// use rxbytesdemo as RxBytesDemo;
/// #[correxxt_macros::package(routines(rxbytesdemo, RxBytesDemo))]
/// struct Demo;
/// # fn main() { assert_eq!(Demo::ROUTINES.len(), 2); }
/// ```
#[proc_macro_attribute]
pub fn package(attr: TokenStream, item: TokenStream) -> TokenStream {
    let item = parse_macro_input!(item as syn::ItemStruct);
    let mut library = false;
    let mut routines = Vec::new();
    let mut methods = Vec::new();
    let parser = syn::meta::parser(|group| {
        if group.path.is_ident("library") {
            if library {
                return Err(group.error("duplicate library flag"));
            }
            library = true;
            return Ok(());
        }
        let table = if group.path.is_ident("routines") {
            &mut routines
        } else if group.path.is_ident("methods") {
            &mut methods
        } else {
            return Err(group.error("expected library, routines(...) or methods(...)"));
        };
        group.parse_nested_meta(|entry| {
            let Some(name) = entry.path.get_ident() else {
                return Err(entry.error("expected an entry name"));
            };
            let text = name.unraw().to_string();
            if table
                .iter()
                .any(|old: &syn::Ident| old.unraw().to_string().eq_ignore_ascii_case(&text))
            {
                return Err(entry.error("duplicate package entry"));
            }
            table.push(name.clone());
            Ok(())
        })
    });
    parse_macro_input!(attr with parser);
    if routines.is_empty() && methods.is_empty() {
        return Error::new_spanned(item, "expected at least one entry")
            .into_compile_error()
            .into();
    }
    let name = &item.ident;
    let api = quote!(::correxxt_api);
    let export = library.then(|| {
        quote! {
            #api::export_rexx_package!(
                [#(#routines::Entry),*], [#(#methods::Entry),*]
            );
        }
    });
    quote! {
        #export
        #item
        impl #name {
            /// The routine names and their adapters.
            pub const ROUTINES: &'static [(&'static ::std::ffi::CStr, #api::routine::Call)] = &[
                #((<#routines::Entry as #api::routine::Routine>::NAME,
                   <#routines::Entry as #api::routine::Routine>::call)),*
            ];
            /// The method names and their adapters.
            pub const METHODS: &'static [(&'static ::std::ffi::CStr, #api::method::Call)] = &[
                #((<#methods::Entry as #api::method::Method>::NAME,
                   <#methods::Entry as #api::method::Method>::call)),*
            ];
        }
    }
    .into()
}
