//! What a handler sends back, for `wayfinder:generate`.
//!
//! The router records a handler's argument types, which describe its parameters, query string and
//! input, but never its return type. `laravel::wayfinder::handlers!()` writes a
//! [`__site!`](crate::__wayfinder_site) for each async function in the application's handlers,
//! which reads the function's return type where it's concrete. `wayfinder:generate` finds a
//! route's site by the handler's type.
//!
//! A return type describes itself with [`Responds`]. It isn't a bound on
//! [`Handler`](crate::routing::Handler): at the site, one autoref step falls back to an unknown
//! response, so a site compiles for any handler, whatever it returns.

use std::any::TypeId;
use std::marker::PhantomData;

use crate::wayfinder::{Describe, Type, Types};

/// What a handler sends back.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Response {
    /// JSON of the type.
    Json(Type),
    /// Text, such as a `String` or HTML.
    Text,
    /// No body, such as `NoContent` or a bare status code.
    Empty,
    /// A file or bytes.
    Binary,
    /// Somewhere the browser goes, such as a redirect, a view, or an Inertia page.
    Visit,
}

/// A handler's return type that tells `wayfinder:generate` what the route sends back, such as
/// `Json<T>`. `Result<T, E>` and `(StatusCode, T)` send what `T` does.
///
/// ```ignore
/// use laravel::wayfinder::{Responds, Response, Types};
///
/// struct Csv(String);
///
/// impl Responds for Csv {
///     fn respond(_: &mut Types) -> Response {
///         Response::Text
///     }
/// }
/// ```
pub trait Responds {
    /// What the route sends back, registering any named types it refers to in `types`.
    fn respond(types: &mut Types) -> Response;
}

impl<T: Responds, E> Responds for Result<T, E> {
    fn respond(types: &mut Types) -> Response {
        T::respond(types)
    }
}

impl<T: Describe> Responds for crate::http::Json<T> {
    fn respond(types: &mut Types) -> Response {
        Response::Json(T::describe(types))
    }
}

impl<T: Describe> Responds for axum::Json<T> {
    fn respond(types: &mut Types) -> Response {
        Response::Json(T::describe(types))
    }
}

impl<T: Describe> Responds for crate::http::Created<T> {
    fn respond(types: &mut Types) -> Response {
        Response::Json(T::describe(types))
    }
}

/// `(StatusCode, R)` and the other tuples that add parts to a response send what `R` does, up to
/// the sixteen parts that [`IntoResponse`](crate::http::IntoResponse) takes.
macro_rules! parts {
    ($($part:ident),*) => {
        impl<$($part,)* R: Responds> Responds for ($($part,)* R,) {
            fn respond(types: &mut Types) -> Response {
                R::respond(types)
            }
        }
    };
}

parts!();
parts!(T1);
parts!(T1, T2);
parts!(T1, T2, T3);
parts!(T1, T2, T3, T4);
parts!(T1, T2, T3, T4, T5);
parts!(T1, T2, T3, T4, T5, T6);
parts!(T1, T2, T3, T4, T5, T6, T7);
parts!(T1, T2, T3, T4, T5, T6, T7, T8);
parts!(T1, T2, T3, T4, T5, T6, T7, T8, T9);
parts!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10);
parts!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11);
parts!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12);
parts!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13);
parts!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13, T14);
parts!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13, T14, T15);
parts!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12, T13, T14, T15, T16);

macro_rules! responds {
    ($kind:ident: $($(#[$cfg:meta])* $ty:ty),* $(,)?) => {
        $($(#[$cfg])* impl Responds for $ty {
            fn respond(_: &mut Types) -> Response {
                Response::$kind
            }
        })*
    };
}

responds!(Empty: (), crate::http::StatusCode, crate::http::NoContent);
responds!(
    Text: &'static str,
    String,
    Box<str>,
    std::borrow::Cow<'static, str>,
    crate::view::Html,
);
responds!(
    Binary: Vec<u8>,
    bytes::Bytes,
    crate::http::File,
    crate::http::Download,
    crate::storage::FileResponse,
);
responds!(
    Visit: crate::http::Redirect,
    axum::response::Redirect,
    crate::view::View,
    #[cfg(feature = "inertia")]
    crate::inertia::Page,
    #[cfg(feature = "inertia")]
    ::inertia::Response,
);

/// A handler whose return type `handlers!` registered, by the type of its function.
#[doc(hidden)]
#[derive(Debug)]
pub struct __Site {
    pub handler: fn() -> TypeId,
    pub respond: fn(&mut Types) -> Option<Response>,
}

inventory::collect!(__Site);

#[doc(hidden)]
pub mod __private {
    use super::{PhantomData, Responds, Response, TypeId, Types};

    /// A handler's return type.
    pub struct Out<T>(PhantomData<fn() -> T>);

    impl<T> std::fmt::Debug for Out<T> {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str(std::any::type_name::<T>())
        }
    }

    /// A return type that implements [`Responds`]. Call it on `&&Out<T>`.
    pub trait ByTrait {
        fn __respond(&self, types: &mut Types) -> Option<Response>;
    }

    impl<T: Responds> ByTrait for &Out<T> {
        fn __respond(&self, types: &mut Types) -> Option<Response> {
            Some(T::respond(types))
        }
    }

    /// Any other return type, whose response is `unknown`.
    pub trait Unknown {
        fn __respond(&self, types: &mut Types) -> Option<Response>;
    }

    impl<T> Unknown for Out<T> {
        fn __respond(&self, _: &mut Types) -> Option<Response> {
            None
        }
    }

    /// The type of a function, which the route table knows its handler by.
    pub fn type_id_of<F: 'static>(_: &F) -> TypeId {
        TypeId::of::<F>()
    }

    /// What the async function returns.
    pub fn output<F: Output<M>, M>(_: &F) -> Out<F::Output> {
        Out(PhantomData)
    }

    /// What an async function's future returns, whatever its arguments.
    pub trait Output<M> {
        type Output;
    }

    macro_rules! output {
        ($($arg:ident),*) => {
            impl<F, Fut, $($arg),*> Output<($($arg,)*)> for F
            where
                F: FnOnce($($arg),*) -> Fut,
                Fut: Future,
            {
                type Output = Fut::Output;
            }
        };
    }

    output!();
    output!(A1);
    output!(A1, A2);
    output!(A1, A2, A3);
    output!(A1, A2, A3, A4);
    output!(A1, A2, A3, A4, A5);
    output!(A1, A2, A3, A4, A5, A6);
    output!(A1, A2, A3, A4, A5, A6, A7);
    output!(A1, A2, A3, A4, A5, A6, A7, A8);
    output!(A1, A2, A3, A4, A5, A6, A7, A8, A9);
    output!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10);
    output!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11);
    output!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12);
    output!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13);
    output!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14);
    output!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14, A15);
    output!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14, A15, A16);
}
