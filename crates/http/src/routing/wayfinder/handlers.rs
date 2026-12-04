//! What a handler's signature tells `wayfinder:generate`: its route parameters, query string,
//! body, and response.
//!
//! The router stores a handler only by its type, so it can't see through the wrappers of its
//! arguments, such as `Result<Query<T>, Error>`, or read its return type. Each handler is read
//! instead where its type is concrete: `laravel::wayfinder::handlers!()` writes a
//! [`__site!`](crate::__wayfinder_site) for each `pub async fn` in the application's handlers, and
//! `wayfinder:generate` finds a route's description by the handler's type.
//!
//! An argument describes itself with the [`Argument`] trait, and a return type with
//! [`Responds`]. Neither is a bound on [`Handler`](crate::routing::Handler): at the site, one
//! autoref step falls back to the argument registry of the macros, then to a warning naming the
//! type, so a site compiles for any handler, whatever its types.

use std::any::{TypeId, type_name};
use std::collections::HashMap;
use std::marker::PhantomData;

use crate::wayfinder::{__Argument, __Field, __Role, TypeScript, Types};

/// What a route's handler takes and returns, as its [`Argument`]s and [`Responds`] describe it.
#[derive(Debug)]
pub struct Description<'a> {
    types: &'a mut Types,
    registry: &'a HashMap<TypeId, &'static __Argument>,
    pub(crate) roles: Vec<__Role>,
    pub(crate) response: Option<Response>,
}

/// What a handler sends back.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Response {
    /// JSON of the TypeScript type.
    Json(String),
    /// Text, such as a `String` or HTML.
    Text,
    /// No body, such as `NoContent` or a bare status code.
    Empty,
    /// A file or bytes.
    Binary,
    /// Somewhere the browser goes, such as a redirect, a view, or an Inertia page.
    Visit,
}

impl<'a> Description<'a> {
    pub(crate) fn new(types: &'a mut Types, registry: &'a HashMap<TypeId, &'static __Argument>) -> Self {
        Self {
            types,
            registry,
            roles: Vec::new(),
            response: None,
        }
    }

    /// The types that the route's TypeScript refers to.
    pub fn types(&mut self) -> &mut Types {
        self.types
    }

    /// The route's query string has the TypeScript type `ty`.
    pub fn query(&mut self, ty: String) {
        self.roles.push(__Role::Query(ty));
    }

    /// The route's request body has the TypeScript type `ty`.
    pub fn body(&mut self, ty: String) {
        self.roles.push(__Role::Body(ty));
    }

    /// The route's parameters, by the JSON name of each field.
    #[doc(hidden)]
    pub fn params(&mut self, fields: Vec<__Field>) {
        self.roles.push(__Role::Params(fields));
    }

    /// The route's parameters, in the order they appear in its domain and URI.
    pub fn positional_params(&mut self, types: Vec<String>) {
        self.roles.push(__Role::Positional(types));
    }

    /// A model that the route parameter `parameter` names, found by the JSON field `key` unless
    /// the route names another, as in `{post:slug}`.
    #[doc(hidden)]
    pub fn binding(&mut self, parameter: &'static str, key: &'static str, fields: Vec<__Field>) {
        self.roles.push(__Role::Binding { parameter, key, fields });
    }

    /// The handler responds with `response`.
    pub fn respond(&mut self, response: Response) {
        self.response = Some(response);
    }

    /// Note what the route's TypeScript can't say, which `wayfinder:generate` prints.
    pub fn warn(&mut self, message: impl Into<String>) {
        self.types.warn(message);
    }
}

/// A handler argument that tells `wayfinder:generate` about its route, such as `Query<T>`, which
/// types the query string. An extractor that never crosses the wire, such as `Session`, describes
/// nothing.
///
/// ```
/// use laravel::wayfinder::{Argument, Description};
///
/// struct Tenant;
///
/// impl Argument for Tenant {
///     fn describe(_: &mut Description<'_>) {}
/// }
/// ```
pub trait Argument {
    /// Add what the argument says about its route to `route`.
    fn describe(route: &mut Description<'_>);
}

/// A handler's return type that tells `wayfinder:generate` what the route sends back, such as
/// `Json<T>`. `Result<T, E>` and `(StatusCode, T)` send what `T` does.
pub trait Responds {
    /// Add what the route sends back to `route`.
    fn describe(route: &mut Description<'_>);
}

// ---- Arguments ----

impl<T: Argument, E> Argument for Result<T, E> {
    fn describe(route: &mut Description<'_>) {
        T::describe(route);
    }
}

impl<T: Argument> Argument for Option<T> {
    fn describe(route: &mut Description<'_>) {
        T::describe(route);
    }
}

impl<T: crate::validation::QueryInput + TypeScript> Argument for crate::validation::Query<T> {
    fn describe(route: &mut Description<'_>) {
        let ty = T::typescript(route.types());
        route.query(ty);
    }
}

/// A struct takes the parameters by name, a tuple in URI order, and any other value the route's
/// one parameter.
impl<T: TypeScript> Argument for crate::routing::Params<T> {
    fn describe(route: &mut Description<'_>) {
        // A route parameter is text in the URL, so a 64-bit key there can't be rounded...
        let role = route.types().__keys(|types| match T::__fields(types) {
            Some(fields) => __Role::Params(fields),
            None => __Role::Positional(T::__elements(types).unwrap_or_else(|| vec![T::typescript(types)])),
        });
        route.roles.push(role);
    }
}

impl<M: crate::routing::RouteModel + Argument> Argument for crate::routing::Bound<M> {
    fn describe(route: &mut Description<'_>) {
        M::describe(route);
    }
}

impl<T: crate::validation::ValidatesRequest + TypeScript> Argument for crate::validation::Valid<T> {
    fn describe(route: &mut Description<'_>) {
        let ty = T::typescript(route.types());
        route.body(ty);
    }
}

impl<T: crate::validation::ValidatesRequest + TypeScript> Argument for crate::validation::ValidRequest<T> {
    fn describe(route: &mut Description<'_>) {
        let ty = T::typescript(route.types());
        route.body(ty);
    }
}

impl<T: TypeScript> Argument for crate::http::Json<T> {
    fn describe(route: &mut Description<'_>) {
        let ty = T::typescript(route.types());
        route.body(ty);
    }
}

/// The extractors that read the server's own state, never the request's input, and so describe
/// nothing.
macro_rules! inert {
    ($($(#[$cfg:meta])* [$($generics:tt)*] $ty:ty),* $(,)?) => {
        $($(#[$cfg])* impl<$($generics)*> Argument for $ty {
            fn describe(_: &mut Description<'_>) {}
        })*
    };
}

inert!(
    [T: ?Sized] crate::container::Inject<T>,
    [T] crate::config::Section<T>,
    [U: crate::auth::Authenticatable] crate::auth::Auth<U>,
    [U] crate::auth::Authenticated<U>,
    [] crate::http::Request,
    [] crate::http::RequestId,
    [] crate::session::Session,
    #[cfg(feature = "inertia")]
    [] crate::inertia::Inertia,
    [] crate::http::Method,
    [] crate::http::HeaderMap,
    [] axum::http::Uri,
    [] axum::http::Version,
    [] axum::extract::OriginalUri,
    [] axum::extract::MatchedPath,
    [T] axum::Extension<T>,
    [T] axum::extract::ConnectInfo<T>,
    [] Nil,
);

// ---- Responses ----

impl<T: Responds, E> Responds for Result<T, E> {
    fn describe(route: &mut Description<'_>) {
        T::describe(route);
    }
}

impl<T: TypeScript> Responds for crate::http::Json<T> {
    fn describe(route: &mut Description<'_>) {
        let ty = T::typescript(route.types());
        route.respond(Response::Json(ty));
    }
}

impl<T: TypeScript> Responds for axum::Json<T> {
    fn describe(route: &mut Description<'_>) {
        let ty = T::typescript(route.types());
        route.respond(Response::Json(ty));
    }
}

impl<T: TypeScript> Responds for crate::http::Created<T> {
    fn describe(route: &mut Description<'_>) {
        let ty = T::typescript(route.types());
        route.respond(Response::Json(ty));
    }
}

impl<R: Responds> Responds for (R,) {
    fn describe(route: &mut Description<'_>) {
        R::describe(route);
    }
}

/// `(StatusCode, R)` and the other tuples that add parts to a response send what `R` does.
macro_rules! parts {
    ($($part:ident),*) => {
        impl<$($part,)* R: Responds> Responds for ($($part,)* R,) {
            fn describe(route: &mut Description<'_>) {
                R::describe(route);
            }
        }
    };
}

parts!(T1);
parts!(T1, T2);
parts!(T1, T2, T3);
parts!(T1, T2, T3, T4);

macro_rules! responds {
    ($kind:ident: $($(#[$cfg:meta])* $ty:ty),* $(,)?) => {
        $($(#[$cfg])* impl Responds for $ty {
            fn describe(route: &mut Description<'_>) {
                route.respond(Response::$kind);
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

// ---- The site ----

/// A handler whose signature `handlers!` registered, by the type of its function.
#[doc(hidden)]
#[derive(Debug)]
pub struct __Site {
    pub handler: fn() -> TypeId,
    pub describe: fn(&mut Description<'_>),
}

inventory::collect!(__Site);

/// One of a handler's arguments, or a [`Nil`] past its last.
#[doc(hidden)]
pub struct Arg<T>(PhantomData<fn() -> T>);

/// A handler's return type.
#[doc(hidden)]
pub struct Out<T>(PhantomData<fn() -> T>);

/// The arguments past a handler's last, so every handler's arguments are sixteen wide and a site
/// needs only the function's path, not its arity.
#[doc(hidden)]
#[derive(Debug)]
pub struct Nil;

impl<T> std::fmt::Debug for Arg<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(type_name::<T>())
    }
}

impl<T> std::fmt::Debug for Out<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(type_name::<T>())
    }
}

#[doc(hidden)]
pub mod __private {
    use super::{__Role, Arg, Argument, Description, Out, Responds, TypeId, type_name};

    pub use super::{Nil, Signature};

    /// The first rung: an argument that implements [`Argument`]. Call it on `&&&Arg<T>`.
    pub trait ByTrait {
        fn __describe_argument(&self, route: &mut Description<'_>);
    }

    impl<T: Argument> ByTrait for &&Arg<T> {
        fn __describe_argument(&self, route: &mut Description<'_>) {
            T::describe(route);
        }
    }

    /// The second rung: the registry of the macros, by the argument's type. A type registered
    /// as inert describes nothing; any other type is a warning.
    pub trait ByTypeId {
        fn __describe_argument(&self, route: &mut Description<'_>);
    }

    impl<T: 'static> ByTypeId for &Arg<T> {
        fn __describe_argument(&self, route: &mut Description<'_>) {
            match route.registry.get(&TypeId::of::<T>()).copied() {
                Some(argument) => {
                    let role = (argument.describe)(route.types());
                    if !matches!(role, __Role::Inert) {
                        route.roles.push(role);
                    }
                }
                None => undescribed::<T>(route),
            }
        }
    }

    /// The last rung: a type that isn't `'static` has no registry entry.
    pub trait ByName {
        fn __describe_argument(&self, route: &mut Description<'_>);
    }

    impl<T> ByName for Arg<T> {
        fn __describe_argument(&self, route: &mut Description<'_>) {
            undescribed::<T>(route);
        }
    }

    fn undescribed<T>(route: &mut Description<'_>) {
        route.warn(format!(
            "the argument `{}` doesn't implement `laravel::wayfinder::Argument`, so its route's TypeScript leaves it out",
            type_name::<T>()
        ));
    }

    /// A return type that implements [`Responds`]. Call it on `&&Out<T>`.
    pub trait RespondsByTrait {
        fn __describe_response(&self, route: &mut Description<'_>);
    }

    impl<T: Responds> RespondsByTrait for &Out<T> {
        fn __describe_response(&self, route: &mut Description<'_>) {
            T::describe(route);
        }
    }

    pub trait RespondsByName {
        fn __describe_response(&self, route: &mut Description<'_>);
    }

    impl<T> RespondsByName for Out<T> {
        fn __describe_response(&self, route: &mut Description<'_>) {
            route.warn(format!(
                "the response `{}` doesn't implement `laravel::wayfinder::Responds`, so its route's response is `unknown`",
                type_name::<T>()
            ));
        }
    }

    /// The type of a function, which the route table knows its handler by.
    pub fn type_id_of<F: 'static>(_: &F) -> TypeId {
        TypeId::of::<F>()
    }

    /// The function's arguments, sixteen wide, and its return type.
    pub fn signature<F: Signature<M>, M>(_: &F) -> (F::Args, Out<F::Output>) {
        (F::args(), Out(std::marker::PhantomData))
    }
}

/// A function's arguments, padded with [`Nil`] to sixteen, and what its future returns.
#[doc(hidden)]
pub trait Signature<M> {
    type Args;
    type Output;

    fn args() -> Self::Args;
}

macro_rules! signature {
    ($($arg:ident),* ; $($nil:ident),*) => {
        impl<F, Fut, $($arg),*> Signature<($($arg,)*)> for F
        where
            F: FnOnce($($arg),*) -> Fut,
            Fut: Future,
        {
            type Args = ($(Arg<$arg>,)* $(Arg<$nil>,)*);
            type Output = Fut::Output;

            fn args() -> Self::Args {
                ($(Arg::<$arg>(PhantomData),)* $(Arg::<$nil>(PhantomData),)*)
            }
        }
    };
}

signature!(; Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil);
signature!(A1; Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil);
signature!(A1, A2; Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil);
signature!(A1, A2, A3; Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil);
signature!(A1, A2, A3, A4; Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil);
signature!(A1, A2, A3, A4, A5; Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil);
signature!(A1, A2, A3, A4, A5, A6; Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil);
signature!(A1, A2, A3, A4, A5, A6, A7; Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil);
signature!(A1, A2, A3, A4, A5, A6, A7, A8; Nil, Nil, Nil, Nil, Nil, Nil, Nil, Nil);
signature!(A1, A2, A3, A4, A5, A6, A7, A8, A9; Nil, Nil, Nil, Nil, Nil, Nil, Nil);
signature!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10; Nil, Nil, Nil, Nil, Nil, Nil);
signature!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11; Nil, Nil, Nil, Nil, Nil);
signature!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12; Nil, Nil, Nil, Nil);
signature!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13; Nil, Nil, Nil);
signature!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14; Nil, Nil);
signature!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14, A15; Nil);
signature!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14, A15, A16;);

/// The extractors without type parameters that describe nothing, for the handlers that only the
/// router's record of their argument types describes.
macro_rules! inert_by_type {
    ($($(#[$cfg:meta])* $ty:ty),* $(,)?) => {
        $($(#[$cfg])* inventory::submit! {
            __Argument {
                type_id: TypeId::of::<$ty>,
                describe: |_| __Role::Inert,
            }
        })*
    };
}

inert_by_type!(
    crate::http::Request,
    crate::http::RequestId,
    crate::session::Session,
    #[cfg(feature = "inertia")]
    crate::inertia::Inertia,
    crate::http::Method,
    crate::http::HeaderMap,
    axum::http::Uri,
    axum::http::Version,
    axum::extract::OriginalUri,
    axum::extract::MatchedPath,
);
