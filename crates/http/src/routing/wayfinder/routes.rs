use std::fmt::Write as _;

use super::super::pattern::{Segment, encode_text};
use super::super::signature::{Parameter, Signature};
use super::super::{ChannelInfo, RouteInfo};
use super::typescript::{key, literal};
use crate::wayfinder::{Type, Types};

/// Write the export for a channel handler: a function that names its channel, or, for a handler
/// of several channels, a dictionary of their functions by pattern.
pub(super) fn write_channels(
    source: &mut String,
    function: &str,
    handler: &str,
    channels: &[(&ChannelInfo, Vec<Param>)],
) {
    let name = &safe(function);
    let mut doc = format!("/**\n * @see {handler}\n");
    for (channel, _) in channels {
        let kind = if channel.presence { "presence" } else { "private" };
        let _ = writeln!(doc, " * @channel {kind} {}", channel.pattern);
    }
    doc.push_str(" */\n");

    let expressions: Vec<String> = channels
        .iter()
        .enumerate()
        .map(|(index, (channel, params))| {
            let local = if channels.len() == 1 { name.clone() } else { format!("{name}${index}") };
            let mut shape = Vec::new();
            let mut name_expression = Vec::new();
            for segment in channel.pattern.split('.') {
                match segment.strip_prefix('{').and_then(|segment| segment.strip_suffix('}')) {
                    Some(param) => {
                        shape.push("${string}".to_owned());
                        name_expression.push(format!(
                            "${{__wayfinder.channelSegment(parsed[{}], {})}}",
                            literal(param),
                            literal(param)
                        ));
                    }
                    None => {
                        shape.push(segment.to_owned());
                        name_expression.push(segment.to_owned());
                    }
                }
            }
            let shape = shape.join(".");
            let prefix = if channel.presence { "presence-" } else { "private-" };
            let definition = if params.is_empty() {
                format!("(): {0} => __wayfinder.channelName({0}, \"{prefix}\")", literal(&shape))
            } else {
                let names: Vec<String> = params.iter().map(|param| literal(&param.name)).collect();
                let keys: Vec<String> = params
                    .iter()
                    .filter_map(|param| Some(format!("{}: {}", key(&param.name), literal(param.key.as_ref()?))))
                    .collect();
                format!(
                    "(args: {}): `{shape}` => {{\n    const parsed = __wayfinder.routeArgs(args, [{}], {{ {} }});\n\n    return __wayfinder.channelName(`{}`, \"{prefix}\");\n}}",
                    args_type(params),
                    names.join(", "),
                    keys.join(", "),
                    name_expression.join("."),
                )
            };
            if channels.len() == 1 {
                source.push_str(&doc);
                let _ = writeln!(source, "export const {local} = {definition};\n");
            } else {
                let _ = writeln!(source, "const {local} = {definition};\n");
            }
            format!("    {}: {local},", literal(&channel.pattern))
        })
        .collect();
    if channels.len() > 1 {
        source.push_str(&doc);
        let _ = writeln!(source, "export const {name} = {{\n{}\n}};\n", expressions.join("\n"));
    }
}

/// A route, as its TypeScript function needs it.
pub(super) struct Spec {
    methods: Vec<String>,
    uri: String,
    domain: Option<String>,
    params: Vec<Param>,
    /// The type of the query string, for `{ query }`, from the handler's `Query<T>`.
    query: Option<String>,
    query_required: bool,
    input: Option<String>,
}

/// A domain or path parameter, in the order `route!` fills them: the domain's first.
pub(super) struct Param {
    name: String,
    /// The TypeScript type of its value.
    ty: String,
    /// The JSON field of a model that fills it, such as `slug` for `{post:slug}`.
    key: Option<&'static str>,
    optional: bool,
}

impl Param {
    pub fn render(parameters: Vec<Parameter>, mut render: impl FnMut(&Type) -> String) -> Vec<Self> {
        parameters
            .into_iter()
            .map(|param| {
                let mut ty = match &param.ty {
                    Type::Unknown => "string | number".to_owned(),
                    ty => render(ty),
                };
                if let Some(field) = param.model_key {
                    ty = format!("{ty} | {{ {}: {ty} }}", key(field));
                }
                Self {
                    name: param.name,
                    ty,
                    key: param.model_key,
                    optional: param.optional,
                }
            })
            .collect()
    }
}

impl Spec {
    pub fn of(route: &RouteInfo, signature: Signature, types: &Types, mut render: impl FnMut(&Type) -> String) -> Self {
        let methods = if route.methods == ["ANY"] {
            ["get", "head", "post", "put", "patch", "delete", "options"]
                .map(str::to_owned)
                .to_vec()
        } else {
            route.methods.iter().map(|method| method.to_ascii_lowercase()).collect()
        };

        Self {
            methods,
            uri: route.uri.clone(),
            domain: route.domain.clone(),
            params: Param::render(signature.parameters, &mut render),
            query_required: signature
                .query
                .as_ref()
                .and_then(|ty| types.fields(ty))
                .is_some_and(|fields| fields.iter().any(|field| !field.optional)),
            query: signature.query.as_ref().map(&mut render),
            input: signature.input.as_ref().map(render),
        }
    }

    /// The route's domain and URI, as `route:list` names it.
    fn route(&self) -> String {
        match &self.domain {
            Some(domain) => format!("//{domain}{}", self.uri),
            None => self.uri.clone(),
        }
    }
}

/// Write the export for a handler: its route's function, or, for a handler of several routes, a
/// dictionary of their functions by URI.
pub(super) fn write_handler(source: &mut String, function: &str, handler: &str, specs: &[Spec]) {
    let name = &safe(function);
    let mut doc = format!("/**\n * @see {handler}\n");
    for spec in specs {
        let _ = writeln!(
            doc,
            " * @route {} {}",
            spec.methods.join("|").to_ascii_uppercase(),
            spec.route()
        );
    }
    doc.push_str(" */\n");

    if let [spec] = specs {
        let expression = write_route(source, name, spec);
        source.push_str(&doc);
        let _ = writeln!(source, "export const {name} = {expression};\n");
        return;
    }

    // `route!` can't pick one of the routes, so the frontend names it by URI, and by its methods
    // too when two routes share a URI...
    let routes: Vec<String> = specs.iter().map(Spec::route).collect();
    let mut entries = Vec::new();
    for (index, spec) in specs.iter().enumerate() {
        let local = format!("{name}${index}");
        let expression = write_route(source, &local, spec);
        let _ = writeln!(source, "const {local} = {expression};\n");
        let route = spec.route();
        let key = if routes.iter().filter(|other| **other == route).count() > 1 {
            let methods: Vec<&str> = spec
                .methods
                .iter()
                .map(String::as_str)
                .filter(|method| *method != "head" || !spec.methods.iter().any(|other| other == "get"))
                .collect();
            format!("{} {route}", methods.join("|"))
        } else {
            route
        };
        entries.push(format!("    {}: {local},", literal(&key)));
    }
    source.push_str(&doc);
    let _ = writeln!(source, "export const {name} = {{\n{}\n}};\n", entries.join("\n"));
}

/// Write the functions of a route, named after `local`, and return the expression of its export.
fn write_route(source: &mut String, local: &str, spec: &Spec) -> String {
    let params = &spec.params;
    let (args, path_call, call) = if params.is_empty() {
        let _ = writeln!(
            source,
            "const {local}$path = (): string => {};\n",
            path_expression(spec)
        );
        (String::new(), format!("{local}$path()"), "options")
    } else {
        let path_arg = match (params.iter().all(|param| param.optional), spec.query_required) {
            (true, true) => format!("args: {} | undefined", args_type(params)),
            (true, false) => format!("args?: {}", args_type(params)),
            (false, _) => format!("args: {}", args_type(params)),
        };
        let names: Vec<String> = params.iter().map(|param| literal(&param.name)).collect();
        let keys: Vec<String> = params
            .iter()
            .filter_map(|param| Some(format!("{}: {}", key(&param.name), literal(param.key.as_ref()?))))
            .collect();
        let _ = writeln!(
            source,
            "const {local}$path = ({path_arg}): string => {{\n    const parsed = __wayfinder.routeArgs(args, [{}], {{ {} }});\n\n    return {};\n}};\n",
            names.join(", "),
            keys.join(", "),
            path_expression(spec)
        );
        (format!("{path_arg}, "), format!("{local}$path(args)"), "args, options")
    };
    let query = spec.query.as_deref().unwrap_or("__wayfinder.QueryParams");
    let optional = if spec.query_required { "" } else { "?" };
    let signature = format!("({args}options{optional}: __wayfinder.RouteQueryOptions<{query}>)");
    let _ = writeln!(
        source,
        "const {local}$url = {signature}: string => {path_call} + __wayfinder.queryParams(options);\n"
    );

    let primary = &spec.methods[0];
    let input = spec.input.as_ref().map_or_else(String::new, |ty| format!(", {ty}"));
    let mut verbs = Vec::new();
    let mut forms = Vec::new();
    for method in &spec.methods {
        let _ = writeln!(
            source,
            "const {local}${method} = {signature}: __wayfinder.RouteDefinition<\"{method}\"{input}> => ({{\n    url: {local}$url({call}),\n    method: \"{method}\",\n}});\n"
        );
        verbs.push(format!("    {method}: {local}${method},"));

        // HTML forms send only `GET` and `POST`, so other methods go in `_method`...
        let (form_method, override_method) = match method.as_str() {
            "get" | "head" => ("get", String::new()),
            "post" => ("post", String::new()),
            _ => ("post", format!(", \"{method}\"")),
        };
        let _ = writeln!(
            source,
            "const {local}$form${method} = {signature}: __wayfinder.RouteFormDefinition<\"{form_method}\"> => ({{\n    action: {path_call} + __wayfinder.queryParams(options{override_method}),\n    method: \"{form_method}\",\n}});\n"
        );
        forms.push(format!("{method}: {local}$form${method}"));
    }

    let methods: Vec<String> = spec.methods.iter().map(|method| literal(method)).collect();
    format!(
        "Object.assign({local}${primary}, {{\n    definition: {{ methods: [{}], url: {} }} as const,\n    url: {local}$url,\n{}\n    form: Object.assign({local}$form${primary}, {{ {} }}),\n}})",
        methods.join(", "),
        literal(&spec.route()),
        verbs.join("\n"),
        forms.join(", ")
    )
}

/// The type of a route function's `args`: the parameters by name, as a tuple in URI order, or the
/// value of a route's only parameter.
fn args_type(params: &[Param]) -> String {
    let object: Vec<String> = params
        .iter()
        .map(|param| {
            let optional = if param.optional { "?" } else { "" };
            format!("{}{optional}: {}", key(&param.name), param.ty)
        })
        .collect();
    let tuple: Vec<String> = params
        .iter()
        .map(|param| {
            if param.optional {
                format!("({})?", param.ty)
            } else {
                param.ty.clone()
            }
        })
        .collect();
    let mut union = vec![
        format!("{{ {} }}", object.join("; ")),
        format!("[{}]", tuple.join(", ")),
    ];
    if let [only] = params {
        union.push(only.ty.clone());
    }
    union.join(" | ")
}

/// The expression that builds a route's path, and its origin when it has a domain, from `parsed`.
fn path_expression(spec: &Spec) -> String {
    let mut pieces = Vec::new();
    let mut text = String::new();
    let code = |text: &mut String, pieces: &mut Vec<String>, code: String| {
        if !text.is_empty() {
            pieces.push(literal(&std::mem::take(text)));
        }
        pieces.push(code);
    };
    let fill = |function: &str, name: &str| format!("__wayfinder.{function}(parsed[{0}], {0})", literal(name));

    if let Some(domain) = &spec.domain {
        text.push_str("//");
        for (index, label) in domain.split('.').enumerate() {
            if index > 0 {
                text.push('.');
            }
            match label.strip_prefix('{').and_then(|label| label.strip_suffix('}')) {
                Some(name) => code(&mut text, &mut pieces, fill("segment", name)),
                None => text.push_str(label),
            }
        }
    }

    let mut optional = Vec::new();
    let mut path = false;
    for segment in spec.uri.split('/').filter(|segment| !segment.is_empty()) {
        let Segment {
            text: prefix,
            placeholder,
        } = Segment::parse(segment);
        match placeholder {
            Some(placeholder) if placeholder.optional => {
                optional.push(format!("[{0}, parsed[{0}]]", literal(placeholder.name)));
            }
            Some(placeholder) => {
                text.push('/');
                text.push_str(&encode_text(&prefix));
                let function = if placeholder.wildcard { "wildcard" } else { "segment" };
                code(&mut text, &mut pieces, fill(function, placeholder.name));
                path = true;
            }
            None => {
                text.push('/');
                text.push_str(&encode_text(&prefix));
                path = true;
            }
        }
    }
    if !optional.is_empty() {
        let call = format!("__wayfinder.optional([{}])", optional.join(", "));
        let call = if path { call } else { format!("({call} || \"/\")") };
        code(&mut text, &mut pieces, call);
    } else if !path {
        text.push('/');
    }
    if !text.is_empty() {
        pieces.push(literal(&text));
    }

    pieces.join(" + ")
}

/// A name that JavaScript reserves, such as `delete`, gains `Method`, as Wayfinder names it.
pub(super) fn safe(name: &str) -> String {
    if RESERVED.contains(&name) {
        format!("{name}Method")
    } else {
        name.to_owned()
    }
}

const RESERVED: &[&str] = &[
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "implements",
    "import",
    "in",
    "instanceof",
    "interface",
    "let",
    "new",
    "null",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
];
