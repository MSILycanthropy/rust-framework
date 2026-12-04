//! The TypeScript side of Rust types, which `wayfinder:generate` writes for the frontend.
//!
//! A type implements [`TypeScript`] to describe itself as a TypeScript type. `#[model]`,
//! `#[derive(Enum)]`, `#[derive(Newtype)]`, `#[derive(db::Json)]`, `#[derive(db::Embed)]`,
//! `#[laravel::input]`, and `#[laravel::query]` implement it for you, and `#[derive(Wayfinder)]`
//! implements it for any other type that derives `Serialize` or `Deserialize`. Each follows the
//! type's Serde attributes, so the TypeScript type matches the JSON that Serde reads and writes.
//!
//! Each named type is written to the file of its crate's top-level module, so
//! `app::models::post::Post` and `app::models::customer::Plan` are both imported from
//! `@/wayfinder/models`, as Rust code imports them from `crate::models`. An enum of unit variants is
//! a constant and a type of the same name, so `PostStatus.InReview` is the value `"in_review"`.
//! A type in a handler module is written next to its handlers' route functions instead, so
//! `ArchiveParams` in `app::handlers::posts` is in `@/wayfinder/handlers/posts`. Two types with the
//! same name in one file need `#[wayfinder(rename = "..")]` on one of them, and
//! `#[wayfinder(ignore)]` leaves a type, a field, or a variant out.

use std::any::TypeId;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::Arc;

/// A Rust type's TypeScript type.
///
/// Derive it with `#[derive(Wayfinder)]`. To write it by hand, return a TypeScript type
/// expression, and declare named types with [`Types::declare`]:
///
/// ```
/// use laravel::wayfinder::{TypeScript, Types};
///
/// struct Cents(u64);
///
/// impl TypeScript for Cents {
///     fn typescript(_: &mut Types) -> String {
///         "number".to_owned()
///     }
/// }
/// ```
pub trait TypeScript: 'static {
    /// The TypeScript type expression, such as `string` or a reference to a named type.
    fn typescript(types: &mut Types) -> String;

    /// The fields of a struct with named fields, as the JSON names them.
    #[doc(hidden)]
    fn __fields(_types: &mut Types) -> Option<Vec<__Field>> {
        None
    }

    /// What `#[serde(flatten)]` merges into the struct that holds this type.
    #[doc(hidden)]
    fn __flatten(types: &mut Types) -> __Flatten {
        match Self::__fields(types) {
            Some(fields) => __Flatten::Fields(fields),
            None => __Flatten::Type(Self::typescript(types)),
        }
    }

    /// The elements of a tuple, which `Params<(A, B)>` reads in URI order.
    #[doc(hidden)]
    fn __elements(_types: &mut Types) -> Option<Vec<String>> {
        None
    }

    /// The body of a generic type's declaration, described with its type parameters standing in
    /// for its arguments, as `#[derive(Wayfinder)]` writes it.
    #[doc(hidden)]
    fn __body(types: &mut Types) -> String {
        Self::typescript(types)
    }
}

/// What a flattened field adds to the struct that holds it.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum __Flatten {
    /// The fields of a struct, merged in.
    Fields(Vec<__Field>),
    /// The values of a map, whose keys sit beside the struct's own.
    Map(String),
    /// Any other type, intersected with the struct.
    Type(String),
}

/// The named types that TypeScript types refer to, which `wayfinder:generate` writes to a file for
/// each top-level module.
#[derive(Debug, Default)]
pub struct Types {
    declarations: Vec<Declaration>,
    by_type: HashMap<TypeId, usize>,
    /// The file of each module whose types aren't written to their top-level module's file.
    placed: HashMap<String, String>,
    /// What couldn't be described faithfully, such as a type without `TypeScript`.
    warnings: Vec<String>,
    /// What is being described, innermost last, which a warning names.
    context: Vec<String>,
    /// The generic types whose bodies are being inlined, so a recursive one stops.
    inlining: Vec<TypeId>,
    /// Whether 64-bit integers are keys here, such as `id` and `user_id`, which stay below 2^53.
    keys: usize,
}

/// A named type, as `export type Post = { .. }` declares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    /// The Rust path of the type, such as `app::models::Post`, with the name it has in TypeScript.
    pub path: String,
    /// The type's documentation comment.
    pub docs: String,
    /// The TypeScript type it names, whose references [`resolve`] names.
    pub body: String,
    /// The type parameters of a generic type, such as `T` in `Page<T>`.
    pub params: Vec<String>,
    /// For an enum of unit variants, each variant's name and its TypeScript literal, which
    /// `wayfinder:generate` writes as a constant the frontend can compare values with.
    pub constants: Option<Vec<(String, String)>>,
}

impl Declaration {
    /// The type's name, such as `Post`.
    #[must_use]
    pub fn name(&self) -> &str {
        name_of(&self.path)
    }
}

impl Types {
    /// A reference to the named type `T`, declared at `path`, such as `app::models::Post`, with
    /// the body that `body` returns. The body is described only the first time, so a type may
    /// refer to itself, as a tree's children do.
    pub fn declare<T: 'static>(
        &mut self,
        path: &'static str,
        docs: &str,
        body: impl FnOnce(&mut Self) -> String,
    ) -> String {
        self.declare_with::<T>(path, docs, None, body)
    }

    /// A reference to the enum `T`, declared at `path` as the union of its variants' literals,
    /// with a constant for each variant.
    pub fn declare_enum<T: 'static>(&mut self, path: &'static str, docs: &str, variants: &[(&str, String)]) -> String {
        let literals: Vec<String> = variants.iter().map(|(_, literal)| literal.clone()).collect();
        let constants = variants
            .iter()
            .map(|(name, literal)| ((*name).to_owned(), literal.clone()))
            .collect();

        self.declare_with::<T>(path, docs, Some(constants), |_| __private::union(&literals))
    }

    /// A reference to the generic type `T` with `args`, such as `Page<Post>`, declared once at
    /// `path` with `params`, such as `export type Page<T> = { .. }`. `T` is the type instantiated
    /// with stand-ins for its parameters, so every instantiation shares one declaration, and a
    /// recursive one, such as a tree's children, refers to it instead of repeating it.
    pub fn declare_generic<T: 'static>(
        &mut self,
        path: &'static str,
        docs: &str,
        params: &[&str],
        args: &[String],
        body: impl FnOnce(&mut Self) -> String,
    ) -> String {
        let reference = self.declare_with::<T>(path, docs, None, body);
        if let Some(&index) = self.by_type.get(&TypeId::of::<T>()) {
            self.declarations[index].params = params.iter().map(|param| (*param).to_owned()).collect();
        }
        format!("{reference}<{}>", args.join(", "))
    }

    /// The body of the generic type `T`, written where it's used, as a type whose parameters have
    /// bounds is. A type that holds itself would never end, so it's `unknown` there, with a warning.
    #[doc(hidden)]
    pub fn __inline<T: 'static>(&mut self, body: impl FnOnce(&mut Self) -> String) -> String {
        let id = TypeId::of::<T>();
        if self.inlining.contains(&id) {
            self.warn(format!(
                "`{}` holds itself, and a generic type with bounds is written out where it's used, so it's `unknown` there: \
                 describe it with `#[wayfinder(type = \"..\")]` or implement `TypeScript` for it",
                std::any::type_name::<T>()
            ));
            return "unknown".to_owned();
        }
        self.inlining.push(id);
        let body = body(self);
        self.inlining.pop();
        body
    }

    fn declare_with<T: 'static>(
        &mut self,
        path: &'static str,
        docs: &str,
        constants: Option<Vec<(String, String)>>,
        body: impl FnOnce(&mut Self) -> String,
    ) -> String {
        if self.by_type.contains_key(&TypeId::of::<T>()) {
            return reference(path);
        }

        let index = self.declarations.len();
        self.by_type.insert(TypeId::of::<T>(), index);
        self.declarations.push(Declaration {
            path: path.to_owned(),
            docs: docs.to_owned(),
            body: String::new(),
            params: Vec::new(),
            constants,
        });
        let body = self.within(format!("`{path}`"), body);
        self.declarations[index].body = body;

        reference(path)
    }

    /// Describe something with `context` named in the warnings it raises, such as a route.
    pub fn within<R>(&mut self, context: impl Into<String>, describe: impl FnOnce(&mut Self) -> R) -> R {
        self.context.push(context.into());
        let described = describe(self);
        self.context.pop();
        described
    }

    /// Note something that the TypeScript can't say faithfully, such as a type that doesn't
    /// implement [`TypeScript`]. `wayfinder:generate` prints each warning, and fails on them with
    /// `--strict`.
    pub fn warn(&mut self, message: impl Into<String>) {
        let message = message.into();
        let message = match self.context.last() {
            Some(context) => format!("{context}: {message}"),
            None => message,
        };
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    /// The warnings raised so far, in order.
    #[must_use]
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Describe a key, such as `id` or `user_id`, whose 64-bit integers stay below 2^53, so they
    /// are numbers without a warning.
    #[doc(hidden)]
    pub fn __keys<R>(&mut self, describe: impl FnOnce(&mut Self) -> R) -> R {
        self.keys += 1;
        let described = describe(self);
        self.keys -= 1;
        described
    }

    /// A 64-bit integer, which JavaScript reads exactly only below 2^53.
    fn wide(&mut self, rust: &str) -> String {
        if self.keys == 0 {
            self.warn(format!(
                "a `{rust}` is a `number`, which JavaScript rounds above 2^53: if it may grow that large, send it as \
                 a string; otherwise, say so with `#[wayfinder(type = \"number\")]`"
            ));
        }
        "number".to_owned()
    }

    /// Declare every type that a macro listed for `wayfinder:generate`, such as each model and
    /// enum, whether or not a route uses it.
    pub fn declare_all(&mut self) {
        for declared in inventory::iter::<__Declared> {
            (declared.describe)(self);
        }
    }

    /// Write the types declared in `module`, such as `app::handlers::posts`, to `file`, such as
    /// `handlers/posts`, instead of the file of their top-level module.
    pub fn place(&mut self, module: &str, file: String) {
        self.placed.insert(module.to_owned(), file);
    }

    /// The file a type is written to, without `.ts`: the file [`place`](Self::place) gave its
    /// module, or else its top-level module's, such as `models` for `app::models::post::Post`, or
    /// `types` for a type at the crate's root.
    #[must_use]
    pub fn file_of(&self, path: &str) -> String {
        path.rsplit_once("::")
            .and_then(|(module, _)| self.placed.get(module))
            .cloned()
            .unwrap_or_else(|| module_of(path))
    }

    /// Replace the references in `text`, written in the file `from`, with the names of the types
    /// they refer to, and add the types of other files to `imports`.
    pub fn resolve(&self, text: &str, from: &str, imports: &mut Imports) -> String {
        let mut parts = text.split(MARK);
        let mut resolved = parts.next().unwrap_or_default().to_owned();
        while let (Some(path), Some(rest)) = (parts.next(), parts.next()) {
            let name = name_of(path);
            let file = self.file_of(path);
            if file != from {
                imports.0.entry(file).or_default().insert(name.to_owned());
            }
            resolved.push_str(name);
            resolved.push_str(rest);
        }
        resolved
    }

    /// The declarations, in the order they were declared.
    #[must_use]
    pub fn declarations(&self) -> &[Declaration] {
        &self.declarations
    }

    /// The file of each top-level module, and of each module given a file with
    /// [`place`](Self::place), by its path without `.ts`, such as `models`, with its types sorted
    /// by name.
    ///
    /// # Errors
    ///
    /// Fails when two types in one file have the same name.
    pub fn modules(&self) -> Result<BTreeMap<String, Module>, String> {
        let mut named: BTreeMap<(String, &str), &Declaration> = BTreeMap::new();
        for declaration in &self.declarations {
            let file = self.file_of(&declaration.path);
            if let Some(other) = named.insert((file.clone(), declaration.name()), declaration) {
                return Err(format!(
                    "`{}` and `{}` would both be `{}` in `{file}.ts`: give one of them another name with \
                     `#[wayfinder(rename = \"..\")]`",
                    other.path,
                    declaration.path,
                    declaration.name(),
                ));
            }
        }

        let mut modules: BTreeMap<String, Module> = BTreeMap::new();
        for ((path, name), declaration) in named {
            let module = modules.entry(path.clone()).or_default();
            if !module.body.is_empty() {
                module.body.push('\n');
            }
            comment(&mut module.body, &declaration.docs, "");
            if let Some(constants) = &declaration.constants {
                let _ = writeln!(module.body, "export const {name} = {{");
                for (variant, value) in constants {
                    let _ = writeln!(module.body, "    {}: {value},", __private::key(variant));
                }
                let _ = writeln!(
                    module.body,
                    "}} as const;\n\nexport type {name} = (typeof {name})[keyof typeof {name}];"
                );
            } else {
                let body = self.resolve(&declaration.body, &path, &mut module.imports);
                let params = if declaration.params.is_empty() {
                    String::new()
                } else {
                    format!("<{}>", declaration.params.join(", "))
                };
                let _ = writeln!(module.body, "export type {name}{params} = {body};");
            }
        }
        Ok(modules)
    }
}

/// A file of TypeScript: the types it imports from other files, and its code.
#[derive(Debug, Default)]
pub struct Module {
    pub imports: Imports,
    pub body: String,
}

impl Module {
    /// The file's contents, at `path` without `.ts`, such as `models`.
    #[must_use]
    pub fn render(&self, path: &str) -> String {
        let imports = self.imports.render(path);
        if imports.is_empty() {
            self.body.clone()
        } else {
            format!("{imports}\n{}", self.body)
        }
    }
}

/// The types a file imports from each other file.
#[derive(Debug, Default)]
pub struct Imports(BTreeMap<String, BTreeSet<String>>);

impl Imports {
    /// The `import type` lines of the file at `from`, such as `http/handlers/posts`.
    #[must_use]
    pub fn render(&self, from: &str) -> String {
        let prefix = relative(from);
        self.0.iter().fold(String::new(), |mut lines, (module, names)| {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let _ = writeln!(
                lines,
                "import type {{ {} }} from \"{prefix}{module}\";",
                names.join(", ")
            );
            lines
        })
    }
}

/// The path from the file at `from` to the output directory, such as `../../` for
/// `http/handlers/posts`.
#[must_use]
pub fn relative(from: &str) -> String {
    match from.matches('/').count() {
        0 => "./".to_owned(),
        depth => "../".repeat(depth),
    }
}

/// Marks a reference to a named type until the file it's written in is known.
const MARK: char = '\u{1}';

fn reference(path: &str) -> String {
    format!("{MARK}{path}{MARK}")
}

fn name_of(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

/// The file of a type: its crate's top-level module that holds it, or `types` at the crate's root.
fn module_of(path: &str) -> String {
    let mut segments = path.split("::").skip(1);
    match (segments.next(), segments.next()) {
        (Some(module), Some(_)) => module.to_owned(),
        _ => "types".to_owned(),
    }
}

/// Write a documentation comment, as `/** .. */`, when there is one.
pub(crate) fn comment(output: &mut String, docs: &str, indent: &str) {
    if docs.trim().is_empty() {
        return;
    }
    let _ = writeln!(output, "{indent}/**");
    for line in docs.trim().lines() {
        let line = line.strip_prefix(' ').unwrap_or(line).trim_end();
        // A `*/` in the text, as in a `src/**/*.rs` glob, would end the comment...
        let line = line.replace("*/", "*\\/");
        let _ = writeln!(output, "{indent} *{}{line}", if line.is_empty() { "" } else { " " });
    }
    let _ = writeln!(output, "{indent} */");
}

/// A field of a struct with named fields.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct __Field {
    /// The field's name in Rust, or nothing for a field that Serde adds, such as a tag.
    pub rust: String,
    /// The field's name in JSON.
    pub name: String,
    pub ty: String,
    pub optional: bool,
    pub docs: String,
}

/// What a handler argument tells `wayfinder:generate` about its route, registered by the macro
/// of the argument's type. A handler whose signature is read where it's defined, as
/// `laravel::wayfinder::handlers!()` arranges, looks an argument up here when it doesn't implement the
/// `Argument` trait.
#[doc(hidden)]
#[derive(Debug)]
pub struct __Argument {
    pub type_id: fn() -> TypeId,
    pub describe: fn(&mut Types) -> __Role,
}

#[doc(hidden)]
#[derive(Debug)]
pub enum __Role {
    /// A model that a route parameter names, such as the post in `/posts/{post}`.
    Binding {
        parameter: &'static str,
        /// The JSON name of the field that the parameter holds by default.
        key: &'static str,
        fields: Vec<__Field>,
    },
    /// The query string.
    Query(String),
    /// The route parameters by name, from `Params<T>` of a struct.
    Params(Vec<__Field>),
    /// The route parameters in URI order, from `Params<T>` of a value or a tuple.
    Positional(Vec<String>),
    /// The request body, from `Valid<T>`, `ValidRequest<T>`, or `Json<T>`.
    Body(String),
    /// An argument that never crosses the wire, such as `Session` or `Inject<T>`.
    Inert,
}

inventory::collect!(__Argument);

/// A named type that `wayfinder:generate` declares whether or not a route uses it, such as a
/// model or an enum.
#[doc(hidden)]
#[derive(Debug)]
pub struct __Declared {
    pub describe: fn(&mut Types) -> String,
}

inventory::collect!(__Declared);

/// A handler that `#[laravel::wayfinder(ignore)]` leaves out of `wayfinder:generate`, by its path,
/// such as `app::handlers::webhooks::stripe`.
#[doc(hidden)]
#[derive(Debug)]
pub struct __Ignored {
    pub handler: &'static str,
}

inventory::collect!(__Ignored);

#[doc(hidden)]
pub mod __private {
    use std::fmt::Write as _;
    use std::marker::PhantomData;

    use super::{__Field, __Flatten, TypeScript, Types};

    /// Describes a field's type when it implements [`TypeScript`], and as `unknown` otherwise.
    /// Call the methods on `&Probe<T>`: `Typed` takes `&self`, so method resolution prefers it to
    /// `Untyped`, which takes `&&self`.
    #[derive(Debug)]
    pub struct Probe<T>(PhantomData<T>);

    impl<T> Probe<T> {
        #[must_use]
        pub const fn new() -> Self {
            Self(PhantomData)
        }
    }

    impl<T> Default for Probe<T> {
        fn default() -> Self {
            Self::new()
        }
    }

    pub trait Typed {
        fn __typescript(&self, types: &mut Types) -> String;
        fn __fields(&self, types: &mut Types) -> Option<Vec<__Field>>;
        fn __flatten(&self, types: &mut Types) -> __Flatten;
    }

    impl<T: TypeScript> Typed for Probe<T> {
        fn __typescript(&self, types: &mut Types) -> String {
            T::typescript(types)
        }

        fn __fields(&self, types: &mut Types) -> Option<Vec<__Field>> {
            T::__fields(types)
        }

        fn __flatten(&self, types: &mut Types) -> __Flatten {
            T::__flatten(types)
        }
    }

    pub trait Untyped {
        fn __typescript(&self, types: &mut Types) -> String;
        fn __fields(&self, types: &mut Types) -> Option<Vec<__Field>>;
        fn __flatten(&self, types: &mut Types) -> __Flatten;
    }

    impl<T> Untyped for &Probe<T> {
        fn __typescript(&self, types: &mut Types) -> String {
            let name = std::any::type_name::<T>();
            types.warn(format!(
                "`{name}` doesn't implement `TypeScript`, so it's `unknown`: derive `Wayfinder` on it, or describe \
                 the field with `#[wayfinder(type = \"..\")]`"
            ));
            format!("unknown /* `{name}` doesn't implement `TypeScript` */")
        }

        fn __fields(&self, _: &mut Types) -> Option<Vec<__Field>> {
            None
        }

        fn __flatten(&self, types: &mut Types) -> __Flatten {
            __Flatten::Type(self.__typescript(types))
        }
    }

    /// A field that only a custom Serde function writes, as `#[serde(with = "..")]` does.
    pub fn custom(types: &mut Types, field: &str) -> String {
        types.warn(format!(
            "`{field}` is serialized with a custom function, so it's `unknown`: describe it with \
             `#[wayfinder(type = \"..\")]`"
        ));
        "unknown /* serialized with a custom function */".to_owned()
    }

    /// An object type with the fields, one per line, and what flattened fields add: a map's
    /// values as an index signature, and any other type intersected with it.
    #[must_use]
    pub fn object(fields: &[__Field], flattened: &[__Flatten]) -> String {
        let mut extra = Vec::new();
        let mut maps = Vec::new();
        let mut fields = fields.to_vec();
        for flattened in flattened {
            match flattened {
                __Flatten::Fields(inner) => fields.extend(inner.iter().cloned()),
                __Flatten::Map(value) => maps.push(value.clone()),
                __Flatten::Type(ty) => extra.push(grouped(ty.clone())),
            }
        }

        let mut object = String::new();
        if !fields.is_empty() || !maps.is_empty() || extra.is_empty() {
            object.push_str("{\n");
            for field in &fields {
                super::comment(&mut object, &field.docs, "    ");
                let optional = if field.optional { "?" } else { "" };
                let ty = field.ty.replace('\n', "\n    ");
                let _ = writeln!(object, "    {}{optional}: {ty};", key(&field.name));
            }
            // A map's keys sit beside the named fields, so its index signature must also admit
            // their values...
            if !maps.is_empty() {
                let mut values: Vec<String> = Vec::new();
                for value in maps.iter().chain(fields.iter().map(|field| &field.ty)) {
                    let value = grouped(value.clone());
                    if !values.contains(&value) {
                        values.push(value);
                    }
                }
                if fields.iter().any(|field| field.optional) {
                    values.push("undefined".to_owned());
                }
                let values = values.join(" | ").replace('\n', "\n    ");
                let _ = writeln!(object, "    [key: string]: {values};");
            }
            object.push('}');
        }
        for ty in extra {
            if !object.is_empty() {
                object.push_str(" & ");
            }
            object.push_str(&ty);
        }
        object
    }

    /// An internally tagged variant that holds `content`: its tag beside the content's fields. A
    /// unit struct adds nothing to the tag.
    #[must_use]
    pub fn tagged(tag: &str, literal: &str, content: &str) -> String {
        let tag = format!("{{ {}: {literal} }}", key(tag));
        if content == "null" {
            tag
        } else {
            format!("{tag} & {}", grouped(content.to_owned()))
        }
    }

    /// A union of the variants.
    #[must_use]
    pub fn union(variants: &[String]) -> String {
        match variants {
            [] => "never".to_owned(),
            variants => variants.join(" | "),
        }
    }

    /// A TypeScript string literal.
    #[must_use]
    pub fn literal(text: &str) -> String {
        serde_json::to_string(text).expect("strings serialize")
    }

    /// An object key, quoted unless it's an identifier.
    #[must_use]
    pub fn key(name: &str) -> String {
        let mut chars = name.chars();
        let identifier = chars
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
            && chars.all(|next| next.is_ascii_alphanumeric() || next == '_' || next == '$');
        if identifier { name.to_owned() } else { literal(name) }
    }

    /// Wrap a union or an intersection in parentheses, so `T[]` or `& T` applies to all of it.
    #[must_use]
    pub fn grouped(ty: String) -> String {
        if ty.contains(" | ") || ty.contains(" & ") {
            format!("({ty})")
        } else {
            ty
        }
    }
}

macro_rules! primitive {
    ($ty:literal: $($rust:ty),*) => {
        $(impl TypeScript for $rust {
            fn typescript(_: &mut Types) -> String {
                $ty.to_owned()
            }
        })*
    };
}

primitive!("boolean": bool);
primitive!("number": i8, i16, i32, u8, u16, u32, f32, f64);
primitive!(
    "number": std::num::NonZeroI8,
    std::num::NonZeroI16,
    std::num::NonZeroI32,
    std::num::NonZeroU8,
    std::num::NonZeroU16,
    std::num::NonZeroU32
);
primitive!("string": char, String, &'static str, Box<str>, Arc<str>, Rc<str>, std::borrow::Cow<'static, str>);
primitive!("string": std::path::PathBuf, uuid::Uuid, ulid::Ulid);
primitive!(
    "string": std::net::IpAddr,
    std::net::Ipv4Addr,
    std::net::Ipv6Addr,
    std::net::SocketAddr
);
primitive!(
    "string": jiff::Timestamp,
    jiff::ZonedDateTime,
    jiff::Span,
    jiff::SignedDuration,
    jiff::civil::Date,
    jiff::civil::DateTime,
    jiff::civil::Time
);
primitive!("null": ());
primitive!("unknown": serde_json::Value);

/// A `Duration` serializes as its whole seconds and the nanoseconds past them.
impl TypeScript for std::time::Duration {
    fn typescript(_: &mut Types) -> String {
        "{ secs: number; nanos: number }".to_owned()
    }
}

macro_rules! wide {
    ($($rust:ty),*) => {
        $(impl TypeScript for $rust {
            fn typescript(types: &mut Types) -> String {
                types.wide(stringify!($rust))
            }
        })*
    };
}

wide!(
    i64,
    u64,
    isize,
    usize,
    std::num::NonZeroI64,
    std::num::NonZeroU64,
    std::num::NonZeroIsize,
    std::num::NonZeroUsize
);

macro_rules! too_wide {
    ($($rust:ty),*) => {
        $(impl TypeScript for $rust {
            fn typescript(types: &mut Types) -> String {
                types.warn(concat!(
                    "a `", stringify!($rust), "` is a JSON number that JavaScript can't read exactly, so it's `unknown`: ",
                    "send it as a string, or describe it with `#[wayfinder(type = \"..\")]`"
                ));
                concat!("unknown /* `", stringify!($rust), "` */").to_owned()
            }
        })*
    };
}

too_wide!(i128, u128, std::num::NonZeroI128, std::num::NonZeroU128);

impl<T: TypeScript> TypeScript for Option<T> {
    fn typescript(types: &mut Types) -> String {
        format!("{} | null", T::typescript(types))
    }

    /// A flattened `Option` adds the inner fields when it's `Some`, and nothing when it's `None`.
    fn __flatten(types: &mut Types) -> __Flatten {
        match T::__flatten(types) {
            __Flatten::Fields(fields) => __Flatten::Fields(
                fields
                    .into_iter()
                    .map(|field| __Field {
                        optional: true,
                        ..field
                    })
                    .collect(),
            ),
            __Flatten::Map(value) => __Flatten::Map(value),
            __Flatten::Type(ty) => __Flatten::Type(format!("{} | {{}}", __private::grouped(ty))),
        }
    }
}

/// A `Sometimes` field is optional, as the derives write it, and holds `T` when present.
impl<T: TypeScript> TypeScript for crate::validation::Sometimes<T> {
    fn typescript(types: &mut Types) -> String {
        T::typescript(types)
    }
}

macro_rules! wrapper {
    ($($wrapper:ident),*) => {
        $(impl<T: TypeScript> TypeScript for $wrapper<T> {
            fn typescript(types: &mut Types) -> String {
                T::typescript(types)
            }

            fn __fields(types: &mut Types) -> Option<Vec<__Field>> {
                T::__fields(types)
            }

            fn __flatten(types: &mut Types) -> __Flatten {
                T::__flatten(types)
            }

            fn __elements(types: &mut Types) -> Option<Vec<String>> {
                T::__elements(types)
            }
        })*
    };
}

wrapper!(Box, Arc, Rc);

macro_rules! list {
    ($($list:ty),*) => {
        $(impl<T: TypeScript> TypeScript for $list {
            fn typescript(types: &mut Types) -> String {
                format!("{}[]", __private::grouped(T::typescript(types)))
            }
        })*
    };
}

list!(Vec<T>, VecDeque<T>, HashSet<T>, BTreeSet<T>, indexmap::IndexSet<T>);

impl<T: TypeScript, const N: usize> TypeScript for [T; N] {
    fn typescript(types: &mut Types) -> String {
        format!("{}[]", __private::grouped(T::typescript(types)))
    }
}

macro_rules! map {
    ($($map:ty),*) => {
        $(impl<K: TypeScript, V: TypeScript> TypeScript for $map {
            fn typescript(types: &mut Types) -> String {
                format!("Record<string, {}>", map_value::<K, V>(types))
            }

            fn __flatten(types: &mut Types) -> __Flatten {
                __Flatten::Map(map_value::<K, V>(types))
            }
        })*
    };
}

/// The values of a map. JSON objects have string keys, whatever the Rust key, so an integer key
/// is a string there, and can't be rounded.
fn map_value<K: TypeScript, V: TypeScript>(types: &mut Types) -> String {
    types.__keys(K::typescript);
    V::typescript(types)
}

map!(HashMap<K, V>, BTreeMap<K, V>, indexmap::IndexMap<K, V>);

macro_rules! tuple {
    ($($name:ident),+) => {
        impl<$($name: TypeScript),+> TypeScript for ($($name,)+) {
            fn typescript(types: &mut Types) -> String {
                format!("[{}]", Self::__elements(types).unwrap_or_default().join(", "))
            }

            fn __elements(types: &mut Types) -> Option<Vec<String>> {
                Some(vec![$($name::typescript(types)),+])
            }
        }
    };
}

tuple!(A);
tuple!(A, B);
tuple!(A, B, C);
tuple!(A, B, C, D);
tuple!(A, B, C, D, E);
tuple!(A, B, C, D, E, F);

#[cfg(test)]
mod tests {
    use super::*;

    struct Post;
    struct Status;
    struct Node;
    struct AdminPost;

    impl TypeScript for Post {
        fn typescript(types: &mut Types) -> String {
            types.declare::<Self>("app::models::post::Post", "A blog post.", |types| {
                let status = Status::typescript(types);
                __private::object(
                    &[__Field {
                        rust: "status".to_owned(),
                        name: "status".to_owned(),
                        ty: status,
                        optional: false,
                        docs: String::new(),
                    }],
                    &[],
                )
            })
        }
    }

    impl TypeScript for Status {
        fn typescript(types: &mut Types) -> String {
            types.declare_enum::<Self>(
                "app::enums::Status",
                "",
                &[
                    ("Draft", "\"draft\"".to_owned()),
                    ("Published", "\"published\"".to_owned()),
                ],
            )
        }
    }

    impl TypeScript for Node {
        fn typescript(types: &mut Types) -> String {
            types.declare::<Self>("app::Node", "", |types| {
                format!("{{ children: {}[] }}", Node::typescript(types))
            })
        }
    }

    impl TypeScript for AdminPost {
        fn typescript(types: &mut Types) -> String {
            types.declare::<Self>("app::models::admin::Post", "", |_| "{}".to_owned())
        }
    }

    #[test]
    fn types_are_written_to_the_file_of_their_top_level_module() {
        let mut types = Types::default();
        let posts = <Vec<Option<Post>>>::typescript(&mut types);
        Node::typescript(&mut types);
        let modules = types.modules().unwrap();
        let render = |path: &str| modules[path].render(path);

        assert_eq!(
            render("models"),
            "import type { Status } from \"./enums\";\n\n/**\n * A blog post.\n */\nexport type Post = {\n    status: Status;\n};\n"
        );
        assert_eq!(
            render("enums"),
            "export const Status = {\n    Draft: \"draft\",\n    Published: \"published\",\n} as const;\n\nexport type Status = (typeof Status)[keyof typeof Status];\n"
        );
        assert_eq!(render("types"), "export type Node = { children: Node[] };\n");

        let mut imports = Imports::default();
        assert_eq!(
            types.resolve(&posts, "http/handlers/posts", &mut imports),
            "(Post | null)[]"
        );
        assert_eq!(
            imports.render("http/handlers/posts"),
            "import type { Post } from \"../../models\";\n"
        );
    }

    #[test]
    fn a_placed_module_writes_its_types_to_its_own_file() {
        let mut types = Types::default();
        types.place("app::models::post", "handlers/posts".to_owned());
        let post = Post::typescript(&mut types);
        let modules = types.modules().unwrap();

        assert!(!modules.contains_key("models"), "{:?}", modules.keys());
        assert_eq!(
            modules["handlers/posts"].render("handlers/posts"),
            "import type { Status } from \"../enums\";\n\n/**\n * A blog post.\n */\nexport type Post = {\n    status: Status;\n};\n"
        );
        let mut imports = Imports::default();
        assert_eq!(types.resolve(&post, "handlers/posts", &mut imports), "Post");
        assert_eq!(imports.render("handlers/posts"), "");
    }

    #[test]
    fn types_that_share_a_name_in_a_module_need_another_name() {
        let mut types = Types::default();
        Post::typescript(&mut types);
        AdminPost::typescript(&mut types);

        let error = types.modules().unwrap_err();
        assert!(
            error.contains(
                "`app::models::post::Post` and `app::models::admin::Post` would both be `Post` in `models.ts`"
            ),
            "{error}"
        );
        assert!(error.contains("#[wayfinder(rename = \"..\")]"), "{error}");
    }
}
