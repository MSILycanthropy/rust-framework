//! TypeScript for your frontend, generated from your routes and types, in the style of
//! [Laravel Wayfinder](https://github.com/laravel/wayfinder).
//!
//! With the `wayfinder` feature on, the `wayfinder:generate` command writes a TypeScript function
//! for each route's handler, and a type for each model, enum, and request input. `#[model]`,
//! `#[derive(Enum)]`, `#[laravel::input]`, and the other derives describe their types for you;
//! derive [`Wayfinder`](derive@Wayfinder) on your other `Serialize` and `Deserialize` types.
//! Without the feature, the derives describe nothing, so a type may derive `Wayfinder` either
//! way.

#[cfg(feature = "wayfinder")]
#[doc(inline)]
pub use laravel_core::wayfinder::*;
/// Describe a type for `wayfinder:generate`, following its Serde attributes.
pub use laravel_rust_macros::Wayfinder;

/// What a handler's arguments and return type tell `wayfinder:generate` about its routes.
#[cfg(feature = "wayfinder")]
#[doc(inline)]
pub use laravel_http::routing::wayfinder::handlers::{Argument, Description, Responds, Response};

#[doc(hidden)]
pub use laravel_http::__wayfinder_site as __site;

/// Register the crate's handlers, so `wayfinder:generate` reads each one's signature where it's
/// defined: through wrappers such as `Result<Query<T>, Error>`, and with its body and response.
/// Call it once, in the crate that defines the handlers:
///
/// ```ignore
/// laravel::wayfinder::handlers!();
/// ```
///
/// It reads the crate's source for each async function in `crate::http::handlers` and the modules
/// under it, and registers the ones that the crate's root can name: `pub` or `pub(crate)`
/// functions, in modules that are too. For handlers in another module, name it:
///
/// ```ignore
/// laravel::wayfinder::handlers!(crate::api::handlers);
/// ```
///
/// A registration compiles whatever the handler's types: a type that can't be described is a
/// warning when the TypeScript is generated. Without the `wayfinder` feature, it registers
/// nothing.
pub use laravel_rust_http_macros::handlers;

/// What `wayfinder:generate` writes, for tests that read it without the file system.
#[cfg(feature = "wayfinder")]
#[doc(hidden)]
pub use laravel_http::routing::wayfinder::{Generated, generate};
