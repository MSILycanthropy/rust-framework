//! The items behind `laravel::routing`. The `laravel-rust` package re-exports them and documents the
//! module.

#[doc(hidden)]
pub mod assets;
mod dispatch;
mod domain;
mod files;
mod handler;
mod middleware;
mod model;
mod params;
mod params_de;
mod pattern;
mod redirect;
mod request;
mod resource;
mod router;
#[cfg(feature = "wayfinder")]
mod signature;
#[doc(hidden)]
pub mod signed;
#[doc(hidden)]
pub mod table;
#[doc(hidden)]
pub mod url;
#[cfg(feature = "wayfinder")]
#[doc(hidden)]
pub mod wayfinder;

pub use self::files::{Routing, configured_by as __configured_by};
#[doc(hidden)]
pub use self::handler::HandlerId;
pub use self::handler::{__debug, Handler, RouteHandler};
pub use self::middleware::{ValidateSignature, ValidateSignatureIgnoring};
#[doc(hidden)]
pub use self::model::__Parameter;
#[doc(hidden)]
pub use self::model::find as find_model;
#[cfg(feature = "database")]
#[doc(hidden)]
pub use self::model::find_at as find_model_at;
pub use self::model::{Bound, RouteModel};
pub use self::params::Params;
#[doc(hidden)]
pub use self::params::parse as parse_params;
#[doc(hidden)]
pub use self::resource::{__AddAction, __Missing, __Probe, __SkipAction};
pub use self::resource::{Action, Actions, Resource, ResourceRoutes};
#[cfg(feature = "wayfinder")]
pub(crate) use self::router::ChannelInfo;
pub(crate) use self::router::Target;
pub use self::router::{Route, RouteGroup, Router};
#[doc(hidden)]
pub use self::table::Group;
pub use self::table::{CurrentRoute, RouteInfo, RouteTable};

/// Register a module of handlers as a resource, such as `resource!(photos)`.
///
/// The macro registers the routes on the variable named `route`, which is usually the routes
/// function's argument.
///
/// Each public function in the module that has an action's name gets that action's route. The
/// actions are `index`, `create`, `store`, `show`, `edit`, `update`, and `destroy`. The macro
/// ignores the module's other functions.
///
/// The macro names the resource after the module's path. It drops a leading `crate`, `self`, or
/// `super`, drops everything up to the last `handlers` module, and writes underscores as dashes.
/// For example, `blog_posts` routes `/blog-posts`, and `handlers::photos::comments` is nested in
/// `photos`, at `/photos/{photo}/comments`.
///
/// ```
/// use laravel::routing::{Router, resource};
///
/// mod photos {
///     pub async fn index() -> &'static str { "Photos" }
///     pub async fn show() -> &'static str { "A photo" }
/// }
///
/// fn routes(route: &mut Router) {
///     // GET /photos and GET /photos/{photo}...
///     resource!(photos);
/// }
/// ```
///
/// To register only some actions, list them as in a `use` declaration, such as
/// `resource!(photos::{index, show})`. A listed name that isn't an action fails to compile, and so
/// does a name listed twice. The macro returns the [`ResourceRoutes`], so you can rename the
/// resource, leave actions out, or add middleware.
///
/// This listing fails to compile because `publish` isn't an action:
///
/// ```compile_fail
/// # use laravel::routing::{Router, resource};
/// mod photos {
///     pub async fn publish() {}
/// }
///
/// fn routes(route: &mut Router) {
///     resource!(photos::{publish});
/// }
/// ```
pub use laravel_rust_http_macros::resource;

/// Check a handler's arguments, return type, and future one at a time. When a function can't
/// handle requests, the compiler then points at the part that's wrong.
///
/// The checks compile but never run, so the attribute adds no runtime cost.
///
/// ```
/// use laravel::routing::debug_handler;
/// use laravel::session::Session;
///
/// #[debug_handler]
/// async fn show(session: Session) -> String {
///     session.get::<String>("name").unwrap_or_default()
/// }
/// ```
///
/// An argument that reads the request body must come last, so this handler doesn't compile, and
/// the error points at `Valid<NewPost>`:
///
/// ```compile_fail
/// # use laravel::routing::debug_handler;
/// # use laravel::session::Session;
/// # use laravel::validation::Valid;
/// # #[derive(serde::Deserialize, laravel::validation::Validate)]
/// # #[validate(anyone)]
/// # struct NewPost { #[validate(required)] title: String }
/// #[debug_handler]
/// async fn store(Valid(post): Valid<NewPost>, session: Session) -> String {
///     post.title
/// }
/// ```
pub use laravel_rust_http_macros::debug_handler;

/// Register what the handler at `$path` returns for `wayfinder:generate`, by reading its return
/// type here, where it's concrete. `laravel::wayfinder::handlers!()` writes one for each handler.
/// It compiles whatever the handler returns: a type without
/// [`Responds`](crate::routing::wayfinder::handlers::Responds) is an `unknown` response.
#[doc(hidden)]
#[macro_export]
macro_rules! __wayfinder_site {
    ($path:path) => {
        $crate::__wayfinder! {
            const _: () = {
                #[allow(unused_imports)]
                use $crate::routing::wayfinder::handlers::__private::{ByTrait as _, Unknown as _};

                fn respond(
                    types: &mut $crate::wayfinder::Types,
                ) -> ::core::option::Option<$crate::routing::wayfinder::handlers::Response> {
                    let out = $crate::routing::wayfinder::handlers::__private::output(&$path);
                    (&&out).__respond(types)
                }

                $crate::__inventory::submit! {
                    $crate::routing::wayfinder::handlers::__Site {
                        handler: || $crate::routing::wayfinder::handlers::__private::type_id_of(&$path),
                        respond,
                    }
                }
            };
        }
    };
}
