//! `laravel::wayfinder::handlers!()`, which registers an application's handlers for
//! `wayfinder:generate`.
//!
//! The router knows a handler only by its type, so it can't see through the wrappers of its
//! arguments, such as `Result<Query<T>, Error>`, or read what it returns. The macro reads the
//! crate's source for each async function under `crate::http::handlers` and writes a registration
//! that reads the function's signature where its types are concrete. Only each function's path is
//! written: the compiler infers its types, so `use` statements, renames, and aliases all work.

use std::path::{Path, PathBuf};

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::ext::IdentExt as _;
use syn::parse::{Parse, ParseStream};
use syn::{Attribute, Expr, ExprLit, FnArg, Ident, Item, ItemFn, Lit, Meta, Type, Visibility};

/// The most arguments a handler takes.
const MAX_ARGUMENTS: usize = 16;

/// The module that `handlers!` takes, such as `crate::api::handlers`, or nothing for
/// `crate::http::handlers`.
pub(crate) struct Handlers {
    module: Vec<String>,
    span: Span,
}

impl Parse for Handlers {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        if input.is_empty() {
            return Ok(Self {
                module: vec!["http".to_owned(), "handlers".to_owned()],
                span: Span::call_site(),
            });
        }
        let path = input.call(syn::Path::parse_mod_style)?;
        let mut segments = path.segments.iter().map(|segment| segment.ident.unraw().to_string());
        if path.leading_colon.is_some() || segments.next().as_deref() != Some("crate") {
            return Err(syn::Error::new_spanned(
                &path,
                "`handlers!` takes a module of this crate, such as `handlers!(crate::api::handlers)`",
            ));
        }
        Ok(Self {
            module: segments.collect(),
            span: syn::spanned::Spanned::span(&path),
        })
    }
}

/// A registration for each handler, and an `include_bytes!` of each file read, so the crate
/// recompiles when one changes. A new file is always named by a `mod` in a file already read.
pub(crate) fn expand(handlers: Handlers) -> syn::Result<TokenStream> {
    let error = |message: String| syn::Error::new(handlers.span, message);
    let manifest =
        std::env::var_os("CARGO_MANIFEST_DIR").ok_or_else(|| error("`CARGO_MANIFEST_DIR` isn't set".into()))?;
    let root = root(Path::new(&manifest), std::env::var("CARGO_BIN_NAME").ok().as_deref());
    let scan = scan(&root, &handlers.module);
    if !scan.found {
        return Err(error(format!(
            "there's no module `crate::{}` in `{}`: name the module that holds the handlers, such as `handlers!(crate::api::handlers)`",
            handlers.module.join("::"),
            root.display()
        )));
    }

    let files = scan
        .files
        .iter()
        .map(|file| {
            file.to_str()
                .map(str::to_owned)
                .ok_or_else(|| error(format!("`{}` isn't valid UTF-8", file.display())))
        })
        .collect::<syn::Result<Vec<_>>>()?;
    let sites = scan.sites.iter().map(|site| {
        let (cfgs, path) = (&site.cfgs, &site.path);
        quote! {
            #(#cfgs)*
            ::laravel::wayfinder::__site!(crate #(:: #path)*);
        }
    });
    Ok(quote! {
        ::laravel::__wayfinder! {
            #(const _: &[u8] = ::core::include_bytes!(#files);)*
        }
        #(#sites)*
    })
}

/// The crate's root file: the binary's when a binary is compiling, otherwise the library's.
fn root(manifest: &Path, binary: Option<&str>) -> PathBuf {
    let source = manifest.join("src");
    let binary = binary.into_iter().flat_map(|name| {
        [
            source.join("bin").join(format!("{name}.rs")),
            source.join("bin").join(name).join("main.rs"),
            source.join("main.rs"),
        ]
    });
    let library = source.join("lib.rs");
    binary
        .chain([library.clone(), source.join("main.rs")])
        .find(|file| file.exists())
        .unwrap_or(library)
}

/// A handler to register: its path from the crate's root, and the `#[cfg]`s that guard it.
struct Site {
    cfgs: Vec<Attribute>,
    path: Vec<Ident>,
}

/// What a scan found.
#[derive(Default)]
struct Scan {
    sites: Vec<Site>,
    /// Every file the scan read.
    files: Vec<PathBuf>,
    /// Whether the crate has the module that holds the handlers.
    found: bool,
    /// The async functions it left out, and why.
    skipped: Vec<(String, &'static str)>,
}

/// Scan the crate rooted at `root` for the async functions under the module `handlers`.
fn scan(root: &Path, handlers: &[String]) -> Scan {
    let mut scanner = Scanner {
        prefix: handlers,
        scan: Scan::default(),
    };
    let directory = root.parent().unwrap_or(Path::new(".")).to_path_buf();
    scanner.file(root, &Module::root(), &directory);
    scanner.scan
}

/// Where the scan is: a module's path from the crate's root, the `#[cfg]`s that every item inside
/// it inherits, and whether the crate's root can name it.
#[derive(Clone)]
struct Module {
    path: Vec<Ident>,
    cfgs: Vec<Attribute>,
    reachable: bool,
}

impl Module {
    fn root() -> Self {
        Self {
            path: Vec::new(),
            cfgs: Vec::new(),
            reachable: true,
        }
    }

    fn names(&self) -> Vec<String> {
        self.path.iter().map(|ident| ident.unraw().to_string()).collect()
    }

    /// Whether the module is on the way to the handlers, or among them.
    fn wanted(&self, prefix: &[String]) -> bool {
        let names = self.names();
        let shared = names.len().min(prefix.len());
        names[..shared] == prefix[..shared]
    }

    fn handlers(&self, prefix: &[String]) -> bool {
        self.names().starts_with(prefix)
    }

    /// Whether the crate's root can name an item of this module with the visibility `vis`. The
    /// registrations are written at the root, so a handler is registered only when it, and every
    /// module on the way to it, can be named from there.
    fn shows(&self, vis: &Visibility) -> bool {
        let depth = self.path.len();
        match vis {
            Visibility::Public(_) => true,
            Visibility::Inherited => depth == 0,
            Visibility::Restricted(restricted) => {
                let path = &restricted.path;
                if path.is_ident("crate") {
                    true
                } else if path.is_ident("super") {
                    depth <= 1
                } else if path.is_ident("self") {
                    depth == 0
                } else {
                    // `pub(in crate::a)` reaches the module `crate::a`, not the root above it...
                    false
                }
            }
        }
    }
}

struct Scanner<'a> {
    prefix: &'a [String],
    scan: Scan,
}

impl Scanner<'_> {
    /// Read `path` as `module`, whose child modules' files are in `directory`. A file that can't
    /// be read or doesn't parse is left to the compiler to explain.
    fn file(&mut self, path: &Path, module: &Module, directory: &Path) {
        let Ok(source) = std::fs::read_to_string(path) else {
            return;
        };
        self.scan.files.push(path.to_path_buf());
        if let Ok(file) = syn::parse_file(&source) {
            let mut module = module.clone();
            module.cfgs.extend(cfgs(&file.attrs));
            let base = path.parent().unwrap_or(directory).to_path_buf();
            self.items(file.items, &module, directory, &base);
        }
    }

    /// Read the items of `module`, whose child modules' files are in `directory`, and whose
    /// `#[path]`s are relative to `base`: the directory of a file's own items, and the children's
    /// directory inside an inline module.
    fn items(&mut self, items: Vec<Item>, module: &Module, directory: &Path, base: &Path) {
        for item in items {
            match item {
                Item::Mod(item) => {
                    let mut child = module.clone();
                    child.path.push(item.ident.clone());
                    child.cfgs.extend(cfgs(&item.attrs));
                    child.reachable = module.reachable && module.shows(&item.vis);
                    if !child.wanted(self.prefix) {
                        continue;
                    }
                    if child.names() == self.prefix {
                        self.scan.found = true;
                    }
                    let name = item.ident.unraw().to_string();
                    let explicit = path_attribute(&item.attrs);
                    match item.content {
                        Some((_, items)) => {
                            let directory = directory.join(explicit.unwrap_or_else(|| name.clone()));
                            self.items(items, &child, &directory, &directory);
                        }
                        None => {
                            // A file named by `#[path]` holds its child modules beside it, as a
                            // `mod.rs` does...
                            let (file, children) = match explicit {
                                Some(explicit) => {
                                    let file = base.join(explicit);
                                    let children = file.parent().unwrap_or(base).to_path_buf();
                                    (file, children)
                                }
                                None => {
                                    let flat = directory.join(format!("{name}.rs"));
                                    let nested = directory.join(&name).join("mod.rs");
                                    let file = if flat.exists() || !nested.exists() {
                                        flat
                                    } else {
                                        nested
                                    };
                                    (file, directory.join(&name))
                                }
                            };
                            self.file(&file, &child, &children);
                        }
                    }
                }
                Item::Fn(function) if module.handlers(self.prefix) => self.function(&function, module),
                _ => {}
            }
        }
    }

    fn function(&mut self, function: &ItemFn, module: &Module) {
        let signature = &function.sig;
        if signature.asyncness.is_none() {
            return;
        }
        let reason = if !module.reachable || !module.shows(&function.vis) {
            Some("the crate's root can't name it")
        } else if !signature.generics.params.is_empty() {
            Some("it's generic")
        } else if signature.inputs.iter().any(|input| match input {
            FnArg::Receiver(_) => true,
            FnArg::Typed(typed) => mentions_impl_trait(&typed.ty),
        }) {
            Some("an argument is `impl Trait`")
        } else if signature.unsafety.is_some() || signature.abi.is_some() || signature.variadic.is_some() {
            Some("it's `unsafe` or `extern`")
        } else if signature.inputs.len() > MAX_ARGUMENTS {
            Some("it takes more than sixteen arguments")
        } else {
            None
        };
        if let Some(reason) = reason {
            let name = format!("{}::{}", module.names().join("::"), signature.ident.unraw());
            self.scan.skipped.push((name, reason));
            return;
        }

        let mut cfgs = module.cfgs.clone();
        cfgs.extend(self::cfgs(&function.attrs));
        let path = module.path.iter().chain([&signature.ident]).cloned().collect();
        self.scan.sites.push(Site { cfgs, path });
    }
}

/// The `#[cfg(..)]` attributes, and `#![cfg(..)]` of a file, which an item inside inherits.
fn cfgs(attrs: &[Attribute]) -> Vec<Attribute> {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("cfg"))
        .map(|attr| Attribute {
            style: syn::AttrStyle::Outer,
            ..attr.clone()
        })
        .collect()
}

/// The file that `#[path = ".."]` names.
fn path_attribute(attrs: &[Attribute]) -> Option<String> {
    attrs.iter().find_map(|attr| match &attr.meta {
        Meta::NameValue(meta) if meta.path.is_ident("path") => match &meta.value {
            Expr::Lit(ExprLit {
                lit: Lit::Str(path), ..
            }) => Some(path.value()),
            _ => None,
        },
        _ => None,
    })
}

/// Whether a type has `impl Trait` anywhere in it, which a registration can't name.
fn mentions_impl_trait(ty: &Type) -> bool {
    struct Finder(bool);

    impl<'ast> syn::visit::Visit<'ast> for Finder {
        fn visit_type_impl_trait(&mut self, _: &'ast syn::TypeImplTrait) {
            self.0 = true;
        }
    }

    let mut finder = Finder(false);
    syn::visit::visit_type(&mut finder, ty);
    finder.0
}

#[cfg(test)]
mod tests {
    use quote::ToTokens as _;

    use super::*;

    fn fixture() -> (PathBuf, Scan) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/handlers/src/lib.rs");
        let scan = scan(&root, &["http".to_owned(), "handlers".to_owned()]);
        (root, scan)
    }

    /// Each registration as `#[cfg(..)] .. path`, without spaces.
    fn sites(scan: &Scan) -> Vec<String> {
        scan.sites
            .iter()
            .map(|site| {
                let cfgs: String = site.cfgs.iter().map(|cfg| cfg.to_token_stream().to_string()).collect();
                let path: Vec<String> = site.path.iter().map(Ident::to_string).collect();
                format!("{cfgs} {}", path.join("::")).replace(' ', "")
            })
            .collect()
    }

    #[test]
    fn each_handler_is_registered_with_the_cfgs_on_the_way_to_it() {
        let (_, scan) = fixture();
        let sites = sites(&scan);

        assert!(scan.found);
        // The module's declaration, the file's own `#![cfg]`, and the function each guard it...
        assert!(
            sites.contains(
                &r#"#[cfg(feature="web")]#[cfg(not(feature="minimal"))]http::handlers::posts::index"#.to_owned()
            ),
            "{sites:?}"
        );
        assert!(
            sites.contains(
                &r#"#[cfg(feature="web")]#[cfg(not(feature="minimal"))]#[cfg(feature="drafts")]http::handlers::posts::drafts"#
                    .to_owned()
            ),
            "{sites:?}"
        );
        // `#[path]` is followed, and raw identifiers name their files but stay raw in paths...
        for path in [
            "http::handlers::legacy::old",
            "http::handlers::r#type::show",
            "http::handlers::posts::r#match",
        ] {
            assert!(sites.iter().any(|site| site.ends_with(path)), "{path}: {sites:?}");
        }
    }

    #[test]
    fn a_handler_is_registered_when_the_root_can_name_it() {
        let (_, scan) = fixture();
        let sites = sites(&scan);
        let registered = |name: &str| sites.iter().any(|site| site.ends_with(&format!("::{name}")));
        let skipped = |name: &str| {
            scan.skipped
                .iter()
                .find(|(path, _)| path.ends_with(&format!("::{name}")))
                .map(|(_, reason)| *reason)
        };

        // `pub(crate)` is as good as `pub`, for the function and the modules above it...
        assert!(registered("internal"), "{sites:?}");
        assert!(registered("nested"), "{sites:?}");
        // ...but a private function, a narrower `pub(in ..)` or `pub(super)`, and anything in a
        // private module can't be named from the root, where the registrations are.
        for name in ["private", "narrower", "for_the_parent", "unreachable"] {
            assert!(!registered(name), "{name}: {sites:?}");
            assert_eq!(skipped(name), Some("the crate's root can't name it"), "{name}");
        }
        assert_eq!(skipped("generic"), Some("it's generic"));
        assert_eq!(skipped("opaque"), Some("an argument is `impl Trait`"));
        // A function that isn't async isn't a handler, and one outside the handlers isn't read.
        assert!(!registered("synchronous") && skipped("synchronous").is_none());
        assert!(!registered("not_a_handler") && skipped("not_a_handler").is_none());
    }

    #[test]
    fn only_the_files_on_the_way_to_the_handlers_are_read() {
        let (root, scan) = fixture();
        let mut files: Vec<String> = scan
            .files
            .iter()
            .map(|file| file.strip_prefix(root.parent().unwrap()).unwrap().display().to_string())
            .collect();
        files.sort();

        assert_eq!(
            files,
            [
                "http.rs",
                "http/handlers/elsewhere/legacy.rs",
                "http/handlers/mod.rs",
                "http/handlers/posts.rs",
                "http/handlers/type.rs",
                "lib.rs",
            ]
        );
    }

    #[test]
    fn a_crate_without_the_module_has_none() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/handlers/src/lib.rs");

        assert!(!scan(&root, &["api".to_owned()]).found);
    }

    #[test]
    fn the_module_is_a_path_in_this_crate() {
        let module = |tokens: TokenStream| syn::parse2::<Handlers>(tokens).map(|handlers| handlers.module);

        assert_eq!(module(quote!()).unwrap(), ["http", "handlers"]);
        assert_eq!(module(quote!(crate::api::r#type)).unwrap(), ["api", "type"]);
        assert!(module(quote!(api::handlers)).is_err());
        assert!(module(quote!(::laravel::http)).is_err());
    }
}
