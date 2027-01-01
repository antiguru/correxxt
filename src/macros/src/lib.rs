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
    let _ = parse_macro_input!(attr as syn::parse::Nothing);
    let function = parse_macro_input!(item as ItemFn);
    expand(&function)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand(function: &ItemFn) -> syn::Result<Tokens> {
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
    let args: Vec<_> = (0..sig.inputs.len())
        .map(|n| format_ident!("arg{n}"))
        .collect();
    let mutable = (!args.is_empty()).then(|| quote!(mut));
    Ok(quote! {
        #function

        /// Registration for the Rust routine of the same name.
        #visible mod #name {
            /// Install this routine in one interpreter.
            pub fn register(session: &mut ::correxxt::session::Session) {
                session.register_routine(#external, |#mutable arguments| {
                    #(let #args = arguments.take()?;)*
                    arguments.finish()?;
                    ::correxxt::session::routine::IntoRexx::into_rexx(super::#name(#(#args),*))
                });
            }
        }
    })
}
