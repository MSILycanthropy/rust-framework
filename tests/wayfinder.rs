//! The TypeScript that the framework's macros describe for `wayfinder:generate`.

use laravel::wayfinder::Types;

mod models {
    use laravel::model::{BelongsTo, HasMany, model};
    use laravel::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
    #[serde(rename_all = "snake_case")]
    pub enum PostStatus {
        Draft,
        InReview,
        #[serde(rename = "live")]
        Published,
        #[wayfinder(ignore)]
        Purged,
    }

    #[model]
    #[serde(rename_all = "camelCase")]
    pub struct User {
        pub id: i64,
        pub name: String,
        pub email_verified_at: Option<laravel::time::Timestamp>,
        #[serde(skip)]
        pub remember_token: Option<String>,
        #[wayfinder(ignore)]
        pub is_admin: bool,
        #[has_many]
        pub posts: HasMany<Post>,
    }

    /// A blog post.
    #[model(route_key = "slug")]
    pub struct Post {
        pub id: i64,
        pub user_id: i64,
        pub slug: String,
        /// The post's headline.
        pub title: String,
        pub body: Option<String>,
        pub status: PostStatus,
        #[belongs_to]
        pub user: BelongsTo<User>,
    }
}

mod http {
    use laravel::validation::Sometimes;
    use laravel::wayfinder::Wayfinder;
    use serde::Serialize;

    use super::models::PostStatus;

    #[laravel::input]
    #[validate(authenticated)]
    pub struct NewPost {
        #[validate(required)]
        pub title: String,
        pub body: Option<String>,
        pub status: Sometimes<PostStatus>,
        pub tags: Vec<String>,
        /// A field that only bots fill in.
        #[wayfinder(ignore)]
        pub website: Option<String>,
    }

    #[laravel::query]
    pub struct PostFilters {
        #[default = 1]
        pub page: u32,
        pub status: Option<PostStatus>,
    }

    #[allow(dead_code)]
    #[derive(Serialize, Wayfinder)]
    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum Notice {
        Plain { text: String },
        Linked { text: String, href: String },
        Cleared,
    }

    #[derive(Serialize, Wayfinder)]
    pub struct Stats {
        pub counts: std::collections::BTreeMap<String, u64>,
        #[wayfinder(ignore)]
        pub cache_key: String,
        pub debug: Debug,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub notice: Option<Notice>,
        #[serde(flatten)]
        pub totals: Totals,
    }

    /// A type the frontend never reads, which other types refer to as `unknown`.
    #[derive(Serialize, Wayfinder)]
    #[wayfinder(ignore)]
    pub struct Debug {
        pub queries: Vec<String>,
    }

    #[derive(Serialize, Wayfinder)]
    pub struct Totals {
        pub views: u64,
    }

    /// A post as a list shows it, which shares its Rust name with the model.
    #[derive(Serialize, Wayfinder)]
    #[wayfinder(rename = "PostSummary")]
    pub struct Post {
        pub title: String,
    }
}

/// The file of the top-level module `path`, such as `models`, as `wayfinder:generate` writes it.
fn module(path: &str) -> String {
    let mut types = Types::default();
    types.declare_all();
    let modules = types.modules().unwrap();
    modules
        .get(path)
        .unwrap_or_else(|| panic!("no module `{path}`: {:?}", modules.keys().collect::<Vec<_>>()))
        .render(path)
}

#[test]
fn models_declare_their_serialized_columns_and_loaded_relations() {
    let models = module("models");

    assert!(
        models.contains(
            r#"/**
 * A blog post.
 */
export type Post = {
    id: number;
    user_id: number;
    slug: string;
    /**
     * The post's headline.
     */
    title: string;
    body: string | null;
    status: PostStatus;
    user?: User;
    /**
     * The number of related rows, after `with_count` or `load_count`.
     */
    user_count?: number;
    /**
     * Whether there are related rows, after `with_exists` or `load_exists`.
     */
    user_exists?: boolean;
};"#
        ),
        "{models}"
    );
    assert!(
        models.contains(
            "export type User = {\n    id: number;\n    name: string;\n    emailVerifiedAt: string | null;\n    posts?: Post[];\n"
        ),
        "{models}"
    );
    // Types of the same module need no imports...
    assert!(!models.contains("import"), "{models}");
}

#[test]
fn enums_are_a_constant_and_a_type_of_the_same_name() {
    let models = module("models");

    assert!(
        models.contains(
            "export const PostStatus = {\n    Draft: \"draft\",\n    InReview: \"in_review\",\n    Published: \"live\",\n} as const;\n\nexport type PostStatus = (typeof PostStatus)[keyof typeof PostStatus];"
        ),
        "{models}"
    );
}

#[test]
fn inputs_and_queries_make_fields_that_may_be_left_out_optional() {
    let http = module("http");

    assert!(
        http.starts_with("import type { PostStatus } from \"./models\";\n"),
        "{http}"
    );
    assert!(
        http.contains(
            "export type NewPost = {\n    title: string;\n    body?: string | null;\n    status?: PostStatus;\n    tags: string[];\n};"
        ),
        "{http}"
    );
    assert!(
        http.contains("export type PostFilters = {\n    page?: number;\n    status?: PostStatus | null;\n};"),
        "{http}"
    );
}

#[test]
fn derived_types_follow_tagging_skipping_flattening_and_renames() {
    let http = module("http");

    assert!(
        http.contains(
            "export type Stats = {\n    counts: Record<string, number>;\n    debug: unknown;\n    notice?: Notice | null;\n    views: number;\n};"
        ),
        "{http}"
    );
    assert!(
        http.contains(
            "export type Notice = {\n    type: \"plain\";\n    text: string;\n} | {\n    type: \"linked\";\n    text: string;\n    href: string;\n} | { type: \"cleared\" };"
        ),
        "{http}"
    );
    assert!(!http.contains("Debug"), "{http}");
    // `#[wayfinder(rename)]` lets two types that share a Rust name live side by side...
    assert!(
        http.contains("export type PostSummary = {\n    title: string;\n};"),
        "{http}"
    );
    assert!(!http.contains("export type Post ="), "{http}");
}

mod handlers {
    pub mod posts {
        use laravel::prelude::*;
        use laravel::routing::Params;
        use laravel::wayfinder::Wayfinder;
        use serde::Deserialize;

        use crate::http::{NewPost, PostFilters};
        use crate::models::Post;

        pub async fn index(Query(_filters): Query<PostFilters>) -> &'static str {
            ""
        }

        pub async fn show(_post: Post) -> &'static str {
            ""
        }

        pub async fn store(Valid(_input): Valid<NewPost>) -> &'static str {
            ""
        }

        pub async fn update(_post: Post, Valid(_input): Valid<NewPost>) -> &'static str {
            ""
        }

        #[allow(dead_code)]
        #[derive(Deserialize, Wayfinder)]
        pub struct ArchiveParams {
            pub year: Option<u16>,
            pub month: Option<u8>,
        }

        pub async fn archive(Params(_params): Params<ArchiveParams>) -> &'static str {
            ""
        }

        pub async fn feed() -> &'static str {
            ""
        }

        pub async fn delete() -> &'static str {
            ""
        }

        #[laravel::wayfinder(ignore)]
        pub async fn webhook() -> &'static str {
            ""
        }
    }
}

fn generated_app(base_path: &std::path::Path) -> laravel::Application {
    use handlers::posts;

    laravel::Application::configure()
        .replace_env(laravel::config::Env::from_iter([
            ("APP_ENV", "production"),
            ("APP_BASE_PATH", base_path.to_str().unwrap()),
        ]))
        // A build machine has no database, so generating mustn't boot the application...
        .booted(async |_| -> laravel::Result<()> { Err(laravel::Error::msg("the database is unreachable")) })
        .with_routing(|routing, _| {
            routing.routes(|route| {
                route.get("/posts", posts::index);
                route.post("/posts", posts::store);
                route.get("/posts/{post}", posts::show);
                route.put("/posts/{post:id}", posts::update);
                route.get("/archive/{year?}/{month?}", posts::archive);
                route.get("/feed", posts::feed);
                route.get("/feed.xml", posts::feed);
                route.delete("/everything", posts::delete);
                route.post("/webhook", posts::webhook);
                route.get("/closure", async || "");
            });
        })
        .create()
}

#[tokio::test]
async fn generate_writes_route_functions_types_and_enum_constants() {
    use laravel::testing::MakesConsoleRequests;

    let directory = tempfile::tempdir().unwrap();
    // `VITE_` variables come from `.env.example` and `.env`, so a machine without a `.env` still
    // has the ones `.env.example` lists...
    let base = tempfile::tempdir().unwrap();
    std::fs::write(
        base.path().join(".env.example"),
        "APP_NAME=Laravel\nVITE_APP_NAME=\"${APP_NAME}\"\n",
    )
    .unwrap();
    std::fs::write(
        base.path().join(".env"),
        "VITE_API_URL=https://api.test\nDB_PASSWORD=secret\n",
    )
    .unwrap();
    let app = generated_app(base.path());
    app.command(&format!("wayfinder:generate --path={}", directory.path().display()))
        .await
        .assert_successful();

    let read = |path: &str| std::fs::read_to_string(directory.path().join(path)).unwrap();
    let posts = read("handlers/posts.ts");

    // A model parameter takes the model or its route key, or the field that the URI names...
    assert!(
        posts.contains(r#"args: { post: string | { slug: string } }"#),
        "{posts}"
    );
    assert!(posts.contains(r#"args: { post: number | { id: number } }"#), "{posts}");
    assert!(
        posts.contains(r#"__wayfinder.routeArgs(args, ["post"], { post: "slug" })"#),
        "{posts}"
    );
    // The query string has the handler's query type...
    assert!(posts.contains("RouteQueryOptions<PostFilters>"), "{posts}");
    // Input keeps its own name, and is imported from its module only where a route function
    // refers to it, as the query string's type...
    assert!(
        !posts.contains("StoreRequest") && !posts.contains("IndexQuery"),
        "{posts}"
    );
    assert!(
        posts.contains("import type { PostFilters } from \"../http\";"),
        "{posts}"
    );
    assert!(posts.contains("import * as __wayfinder from \"../index\";"), "{posts}");
    // Optional parameters keep their types and come last...
    assert!(posts.contains("args?: { year?: number; month?: number }"), "{posts}");
    // A handler of several routes is a dictionary by URI, and a reserved name gains `Method`...
    assert!(
        posts.contains("export const feed = {\n    \"/feed\": feed$0,\n    \"/feed.xml\": feed$1,\n};"),
        "{posts}"
    );
    assert!(posts.contains("export const deleteMethod = "), "{posts}");
    assert!(posts.contains("formSafeOptions(\"delete\", options)"), "{posts}");
    assert!(!posts.contains("closure"), "{posts}");
    assert!(!posts.contains("webhook"), "{posts}");
    // The handler module's own types are next to its route functions...
    assert!(
        posts.contains("export type ArchiveParams = {\n    year: number | null;\n    month: number | null;\n};"),
        "{posts}"
    );
    assert!(!directory.path().join("handlers.ts").exists());
    // Only the application's handlers have route functions, not the framework's...
    assert!(!directory.path().join("workflow").exists());

    let models = read("models.ts");
    assert!(models.contains("export const PostStatus = {"), "{models}");
    assert!(!directory.path().join("types.d.ts").exists());
    assert!(read("index.ts").contains("export const routeArgs"));
    assert!(
        read("vite-env.d.ts").ends_with(
            "/// <reference types=\"vite/client\" />\n\ninterface ImportMetaEnv {\n    readonly VITE_API_URL: string;\n    readonly VITE_APP_NAME: string;\n}\n\ninterface ImportMeta {\n    readonly env: ImportMetaEnv;\n}\n"
        ),
        "{}",
        read("vite-env.d.ts")
    );

    let command = format!("wayfinder:generate --path={}", directory.path().display());
    let check = format!("{command} --check");
    app.command(&check)
        .await
        .assert_successful()
        .assert_error_output_contains("up to date");

    // An unchanged file isn't rewritten, so a bundler watching it doesn't reload...
    let modified = |path: &str| {
        std::fs::metadata(directory.path().join(path))
            .unwrap()
            .modified()
            .unwrap()
    };
    let before = modified("models.ts");
    std::thread::sleep(std::time::Duration::from_millis(20));
    app.command(&command).await.assert_successful();
    assert_eq!(modified("models.ts"), before);

    // `--check` fails for a changed or stale file without writing, and a run replaces only the
    // files that a run wrote...
    let header = "// Generated by `wayfinder:generate`. Run the command again instead of editing it.\n";
    std::fs::write(directory.path().join("models.ts"), header).unwrap();
    std::fs::write(directory.path().join("handlers/stale.ts"), header).unwrap();
    std::fs::write(directory.path().join("mine.ts"), "export {};").unwrap();
    app.command(&check)
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("models.ts` is out of date")
        .assert_error_output_contains("stale.ts` is no longer generated");
    assert_eq!(read("models.ts"), header);

    app.command(&command).await.assert_successful();
    assert_eq!(read("models.ts"), models);
    assert!(!directory.path().join("handlers/stale.ts").exists());
    assert_eq!(read("mine.ts"), "export {};");

    // A file the command didn't write is never replaced...
    std::fs::write(directory.path().join("index.ts"), "export {};").unwrap();
    app.command(&command)
        .await
        .assert_failed()
        .assert_error_output_contains("didn't write it");
    assert_eq!(read("index.ts"), "export {};");
}

/// Handlers whose signatures are read where they're defined, as `handlers!` registers them.
mod api {
    use laravel::axum::extract::FromRequestParts;
    use laravel::axum::http::request::Parts;
    use laravel::http::{Json, Query};
    use laravel::pagination::Paginator;
    use laravel::routing::Params;
    use laravel::session::Session;
    use laravel::validation::ValidRequest;

    use crate::http::{NewPost, PostFilters};
    use crate::models::Post;

    pub async fn index(
        _filters: Result<Query<PostFilters>, laravel::Error>,
        _session: Session,
    ) -> Result<Json<Paginator<Post>>, laravel::Error> {
        Err(laravel::Error::msg("unreachable"))
    }

    pub async fn between(Params(_range): Params<(u64, u64)>) -> &'static str {
        ""
    }

    pub async fn store(_input: ValidRequest<NewPost>) -> (laravel::http::StatusCode, Json<Post>) {
        unreachable!()
    }

    /// An extractor of the application's own, which doesn't say what it reads.
    pub struct Tenant;

    impl<S: Send + Sync> FromRequestParts<S> for Tenant {
        type Rejection = laravel::Error;

        async fn from_request_parts(_: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
            Ok(Self)
        }
    }

    pub async fn tenant(_tenant: Tenant) -> laravel::http::Response {
        unreachable!()
    }

    #[allow(clippy::extra_unused_type_parameters)]
    pub async fn generic<T: 'static>() -> &'static str {
        ""
    }

    /// Not a handler, but `handlers!` registers every async function it can name, so its registration must still
    /// compile.
    #[allow(dead_code)]
    pub async fn helper(_name: &str, _count: &mut u32) -> usize {
        0
    }

    laravel::wayfinder::__site!(crate::api::index);
    laravel::wayfinder::__site!(crate::api::between);
    laravel::wayfinder::__site!(crate::api::store);
    // A handler registered twice is described once...
    laravel::wayfinder::__site!(crate::api::store);
    laravel::wayfinder::__site!(crate::api::tenant);
    laravel::wayfinder::__site!(crate::api::helper);
}

fn api_app(base_path: &std::path::Path) -> laravel::Application {
    laravel::Application::configure()
        .replace_env(laravel::config::Env::from_iter([
            ("APP_ENV", "production"),
            ("APP_BASE_PATH", base_path.to_str().unwrap()),
        ]))
        .with_routing(|routing, _| {
            routing.routes(|route| {
                route.get("/api/posts", api::index);
                route.get("/api/archive/{from}/{to}", api::between);
                route.post("/api/posts", api::store);
                route.post("/api/drafts", api::store);
                route.get("/api/tenant", api::tenant);
                route.get("/api/generic", api::generic::<u8>);
            });
        })
        .create()
}

#[tokio::test]
async fn handler_signatures_type_arguments_through_wrappers_bodies_and_responses() {
    let base = tempfile::tempdir().unwrap();
    let app = api_app(base.path());
    let generated = laravel::wayfinder::generate(app.routes(), base.path()).unwrap();
    let file = |path: &str| {
        generated
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap_or_else(|| panic!("no `{path}`"))
            .contents
            .clone()
    };
    let api = file("api.ts");
    let warnings = generated.warnings.join("\n");

    // `Result<Query<T>, E>` types the query string, and `Result<Json<Paginator<T>>, E>` the
    // response, as a paginator declared once, generic over its items...
    assert!(api.contains("RouteQueryOptions<PostFilters>"), "{api}");
    assert!(
        api.contains("export type index = {\n    body: never;\n    response: Paginator<Post>;\n};"),
        "{api}"
    );
    assert!(
        api.contains("import type { Paginator } from \"./pagination\";"),
        "{api}"
    );
    assert!(file("pagination.ts").contains("export type Paginator<T> = {\n    current_page: number;\n    data: T[];"));
    // `Params<(u64, u64)>` types the parameters in URI order, and a route parameter is text, so a
    // 64-bit integer there isn't a warning...
    assert!(
        api.contains("args: { from: number; to: number } | [number, number]"),
        "{api}"
    );
    assert!(!warnings.contains("api::between"), "{warnings}");
    // A `ValidRequest<T>` body, and the JSON behind a status code...
    assert!(
        api.contains("export type store = {\n    body: NewPost;\n    response: Post;\n};"),
        "{api}"
    );
    // A handler of two routes has both, from one description...
    assert!(
        api.contains("export const store = {\n    \"/api/posts\": store$0,\n    \"/api/drafts\": store$1,\n};"),
        "{api}"
    );
    assert_eq!(api.matches("export type store =").count(), 1, "{api}");
    // ...and each route's definition carries it, so a request can be typed from the definition.
    assert!(
        api.contains(r#"__wayfinder.RouteDefinition<"post", store> => ({"#),
        "{api}"
    );
    assert!(file("index.ts").contains("readonly __types?: TTypes;"));
    // `Session` never crosses the wire, so it isn't a warning; an extractor that doesn't say what it
    // reads, and a response built by hand, are...
    assert!(!warnings.contains("Session"), "{warnings}");
    assert!(
        warnings.contains("`wayfinder::api::tenant`: the argument `wayfinder::api::Tenant` doesn't implement `laravel::wayfinder::Argument`"),
        "{warnings}"
    );
    assert!(
        warnings.contains("`wayfinder::api::tenant`: the response `laravel::http::response::Response` doesn't implement `laravel::wayfinder::Responds`"),
        "{warnings}"
    );
    assert!(
        api.contains("export type tenant = {\n    body: never;\n    response: unknown;\n};"),
        "{api}"
    );
    // A generic handler has no route function, and says so...
    assert!(
        warnings.contains(
            "`GET|HEAD /api/generic` has no route function: its handler `wayfinder::api::generic<u8>` is generic"
        ),
        "{warnings}"
    );
    assert!(!api.contains("generic"), "{api}");
}

/// Models whose JSON names its keys with `rename_all`.
mod blog {
    use laravel::model::{BelongsTo, HasMany, model};

    #[model]
    #[serde(rename_all = "camelCase")]
    pub struct Author {
        pub id: i64,
        pub display_name: String,
        #[has_many]
        pub blog_posts: HasMany<BlogPost>,
    }

    #[model]
    pub struct BlogPost {
        pub id: i64,
        pub author_id: i64,
        #[belongs_to]
        pub author: BelongsTo<Author>,
    }
}

/// Types whose JSON Serde shapes in ways that are easy to get wrong.
#[allow(dead_code)]
mod shapes {
    use std::collections::HashMap;
    use std::marker::PhantomData;

    use laravel::wayfinder::Wayfinder;
    use serde::Serialize;

    #[derive(Serialize, Wayfinder)]
    pub struct Tree<T> {
        pub value: T,
        pub children: Vec<Tree<T>>,
    }

    #[derive(Serialize, Wayfinder)]
    pub struct Bounded<T: Clone> {
        pub value: T,
        pub children: Vec<Bounded<T>>,
    }

    #[derive(Serialize, Wayfinder)]
    pub struct Forest {
        pub trees: Vec<Tree<u32>>,
        pub names: Tree<String>,
        pub bounded: Bounded<u8>,
    }

    #[derive(Serialize, Wayfinder)]
    pub struct Inner {
        pub inner: String,
    }

    #[derive(Serialize, Wayfinder)]
    #[serde(tag = "kind")]
    pub enum Shape {
        Circle { radius: f32 },
        Square { side: f32 },
    }

    #[derive(Serialize, Wayfinder)]
    pub struct Flattened {
        pub name: String,
        #[serde(flatten)]
        pub inner: Option<Inner>,
        #[serde(flatten)]
        pub extra: HashMap<String, u32>,
    }

    #[derive(Serialize, Wayfinder)]
    pub struct WithShape {
        pub name: String,
        #[serde(flatten)]
        pub shape: Shape,
    }

    #[derive(Serialize, Wayfinder)]
    pub struct Marker;

    #[derive(Serialize, Wayfinder)]
    #[serde(tag = "type")]
    pub enum Event {
        Ping(Marker),
        Note(Inner),
    }

    #[derive(Debug, Clone, Serialize, Wayfinder)]
    #[serde(into = "String")]
    pub struct Code(pub u32);

    impl From<Code> for String {
        fn from(code: Code) -> Self {
            code.0.to_string()
        }
    }

    #[derive(Serialize, Wayfinder)]
    #[serde(rename_all_fields = "camelCase")]
    pub enum Change {
        Moved { from_place: String },
    }

    #[derive(Serialize, Wayfinder)]
    #[serde(tag = "type")]
    pub enum Reply {
        Text {
            body: String,
        },
        #[serde(untagged)]
        Raw(String),
    }

    #[derive(Serialize, Wayfinder)]
    pub struct Pair(pub u8, #[serde(skip)] pub u8, pub String);

    #[derive(Serialize, Wayfinder)]
    #[serde(transparent)]
    pub struct Meters {
        pub value: f32,
        #[serde(skip)]
        pub unit: PhantomData<()>,
    }

    /// Reads every file in `src/**/*.rs`.
    #[derive(Serialize, Wayfinder)]
    pub struct Glob {
        pub pattern: String,
    }

    #[derive(Serialize, Wayfinder)]
    pub struct Misc {
        #[wayfinder(type = "`${number}px`")]
        pub width: String,
        pub name: Box<str>,
        pub shared: std::sync::Arc<str>,
        pub count: std::num::NonZeroU32,
        pub timeout: std::time::Duration,
        pub address: std::net::IpAddr,
        pub at: jiff::ZonedDateTime,
        pub huge: i128,
        pub views: u64,
        pub owner_id: u64,
        #[wayfinder(type = "number")]
        pub likes: u64,
        pub opaque: Opaque,
    }

    /// A type without `TypeScript`.
    #[derive(Serialize)]
    pub struct Opaque;
}

#[test]
fn relation_keys_follow_the_models_rename_all_with_their_aggregates() {
    let blog = module("blog");

    // A relation is named as the model's JSON names it, as are `with_count` and `with_exists`...
    assert!(
        blog.contains("    displayName: string;\n    blogPosts?: BlogPost[];\n"),
        "{blog}"
    );
    assert!(blog.contains("    blogPostsCount?: number;\n"), "{blog}");
    assert!(blog.contains("    blogPostsExists?: boolean;\n"), "{blog}");
    assert!(!blog.contains("blog_posts"), "{blog}");
    assert!(blog.contains("    author?: Author;\n"), "{blog}");
    assert!(blog.contains("    author_count?: number;\n"), "{blog}");
}

#[test]
fn a_recursive_generic_type_is_declared_once_with_its_parameters() {
    let shapes = module("shapes");

    assert!(
        shapes.contains("export type Tree<T> = {\n    value: T;\n    children: Tree<T>[];\n};"),
        "{shapes}"
    );
    assert!(
        shapes.contains("    trees: Tree<number>[];\n    names: Tree<string>;\n"),
        "{shapes}"
    );
    // A generic type whose parameters have bounds is written out where it's used, and where it
    // holds itself, it's `unknown`, with a warning, instead of overflowing the stack...
    assert!(
        shapes.contains("    bounded: {\n        value: number;\n        children: unknown[];\n    };\n"),
        "{shapes}"
    );
    assert!(
        warnings().contains("`wayfinder::shapes::Bounded<u8>` holds itself"),
        "{}",
        warnings()
    );
}

#[test]
fn flattened_types_keep_their_meaning() {
    let shapes = module("shapes");

    // A flattened `Option`'s fields may be missing, and a flattened map's index signature admits
    // the named fields' values too...
    assert!(
        shapes.contains(
            "export type Flattened = {\n    name: string;\n    inner?: string;\n    [key: string]: number | string | undefined;\n};"
        ),
        "{shapes}"
    );
    // A flattened union is grouped...
    assert!(
        shapes.contains("export type WithShape = {\n    name: string;\n} & Shape;"),
        "{shapes}"
    );
    // An internally tagged variant that holds a unit struct is its tag alone...
    assert!(
        shapes.contains("export type Event = { type: \"Ping\" } | { type: \"Note\" } & Inner;"),
        "{shapes}"
    );
    assert!(!shapes.contains("Marker"), "{shapes}");
}

#[test]
fn serde_attributes_that_change_the_shape_are_followed() {
    let shapes = module("shapes");

    assert!(shapes.contains("export type Code = string;"), "{shapes}");
    assert!(
        shapes.contains("export type Change = { Moved: {\n    fromPlace: string;\n} };"),
        "{shapes}"
    );
    assert!(
        shapes.contains("export type Reply = {\n    type: \"Text\";\n    body: string;\n} | string;"),
        "{shapes}"
    );
    assert!(shapes.contains("export type Pair = [number, string];"), "{shapes}");
    assert!(shapes.contains("export type Meters = number;"), "{shapes}");
}

#[test]
fn a_comment_ending_in_its_text_doesnt_end_the_doc_comment() {
    let shapes = module("shapes");

    assert!(
        shapes.contains(" * Reads every file in `src/**\\/*.rs`.\n */"),
        "{shapes}"
    );
}

#[test]
fn unknown_types_and_wide_integers_are_warnings() {
    let shapes = module("shapes");
    let warnings = warnings();

    // `#[wayfinder(type = "..")]` describes a field, and says a `u64` stays small...
    assert!(shapes.contains("    width: `${number}px`;\n"), "{shapes}");
    assert!(shapes.contains("    likes: number;\n"), "{shapes}");
    for (field, ty) in [
        ("name", "string"),
        ("shared", "string"),
        ("count", "number"),
        ("timeout", "{ secs: number; nanos: number }"),
        ("address", "string"),
        ("at", "string"),
        ("owner_id", "number"),
        ("views", "number"),
    ] {
        assert!(shapes.contains(&format!("    {field}: {ty};\n")), "{field}: {shapes}");
    }
    // A 128-bit integer isn't a number JavaScript can read, and a type without `TypeScript` is
    // `unknown`: each is a warning...
    assert!(shapes.contains("    huge: unknown /* `i128` */;\n"), "{shapes}");
    assert!(
        warnings.contains("`wayfinder::shapes::Misc`: a `i128` is a JSON number"),
        "{warnings}"
    );
    assert!(
        warnings.contains("`wayfinder::shapes::Misc`: `wayfinder::shapes::Opaque` doesn't implement `TypeScript`"),
        "{warnings}"
    );
    // A `u64` outside a key is a warning, but a key, such as `owner_id`, isn't...
    assert!(
        warnings.contains("`wayfinder::shapes::Misc`: a `u64` is a `number`"),
        "{warnings}"
    );
    assert!(!warnings.contains("`wayfinder::blog::"), "{warnings}");
}

/// The warnings of every declared type, one per line.
fn warnings() -> String {
    let mut types = Types::default();
    types.declare_all();
    types.warnings().join("\n")
}

#[tokio::test]
async fn strict_fails_on_warnings_and_names_them() {
    use laravel::testing::MakesConsoleRequests;

    let directory = tempfile::tempdir().unwrap();
    let base = tempfile::tempdir().unwrap();
    let app = api_app(base.path());
    let command = format!("wayfinder:generate --path={}", directory.path().display());

    app.command(&command)
        .await
        .assert_successful()
        .assert_error_output_contains("`wayfinder::api::Tenant` doesn't implement `laravel::wayfinder::Argument`");
    app.command(&format!("{command} --strict"))
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("`--strict` fails");
}
