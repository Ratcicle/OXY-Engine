//! What the API's registry gives besides the VM (design §5.3, §5.7): the definitions file
//! luau-lsp reads, the plan-B module (`require("@oxy")`, unused by default), the data of the
//! Guide's pages and docs/api-scripts.md. All of it comes from [`registry::API`] and
//! [`registry::TYPES`], so a new row reaches every one of them; the reference also lists what
//! plain Luau does of the nodes ([`registry::SYNTAX`]).
//!
//! The definitions keep to the one form both of Luau's solvers read in luau-lsp 1.70.1 (S2): only
//! `export type`, `declare name: type` and `declare function`; objects and their views as table
//! types whose methods are function fields with an explicit `self`; `AnyObject` after
//! `ScriptObject`. Luau's own functions (`error`) and the names kept for the network are not
//! declared.
use super::registry::{
    API, ApiFn, ApiKind, ApiParam, Area, NameKind, SYNTAX, TYPES, TypeDef, View,
};
use crate::graph;
use serde::Serialize;

/// How the types of one object type read: the object itself, its attributes, its memory and
/// whether its methods keep their type parameters.
struct Shape {
    object: &'static str,
    attr: &'static str,
    state: &'static str,
    generic: bool,
}

const PLAIN: Shape = Shape {
    object: "Object",
    attr: "{ [string]: any }",
    state: "any",
    generic: true,
};

/// `Object` itself: its timers (`after`, `every`, `sequence`) take `any` for their data. With
/// the type parameters, a loop over a list of objects (`for _, o in scene.with_attribute(…)`)
/// made both of luau-lsp's solvers refuse an `Object` as `Object` (the type gate of 0.7.3, §7);
/// `ScriptObject` keeps them, so a typed script still has its timers' data checked.
const OBJECT: Shape = Shape {
    generic: false,
    ..PLAIN
};

const TYPED: Shape = Shape {
    object: "ScriptObject<A, S>",
    attr: "A & {}",
    state: "S & {}",
    generic: true,
};

/// `ty` with the registry's marks replaced for `shape`.
fn resolve(ty: &str, shape: &Shape) -> String {
    ty.replace("@self", shape.object)
        .replace("@attr", shape.attr)
        .replace("@state", shape.state)
}

/// A parameter as a function type lists it: `name: type`, or the rest as `...type` (a generic
/// pack as it is).
fn typed_param(param: &ApiParam, shape: &Shape) -> String {
    let ty = resolve(param.ty, shape);
    match param.name {
        "..." if ty.ends_with("...") => ty,
        "..." => format!("...{ty}"),
        name => format!("{name}: {ty}"),
    }
}

/// A parameter as a function's definition lists it: `name: type`, the rest as `...: type`.
fn defined_param(param: &ApiParam, shape: &Shape) -> String {
    let ty = resolve(param.ty, shape);
    match param.name {
        "..." => format!("...: {ty}"),
        name => format!("{name}: {ty}"),
    }
}

/// The type of a function or method: `<X...>(self: Object, seconds: number, …) -> number`; a
/// view's method takes the view (`self: Character`). A shape without type parameters reads
/// each as `any`: `(self: Object, seconds: number, fn: (Object, ...any) -> (), ...any)`.
fn function_type(f: &ApiFn, shape: &Shape) -> String {
    let mut params: Vec<String> = Vec::new();
    if f.kind == ApiKind::Method {
        match f.view() {
            Some(View::Object) | None => params.push(format!("self: {}", shape.object)),
            Some(view) => params.push(format!("self: {}", view.name())),
        }
    }
    params.extend(f.params.iter().map(|p| typed_param(p, shape)));
    let text = format!("({}) -> {}", params.join(", "), resolve(f.returns, shape));
    if shape.generic {
        format!("{}{text}", f.generics)
    } else {
        erase_generics(&text, f.generics)
    }
}

/// `text` with the type parameters `generics` (`<X...>`, `<T>`) read as `any`: a pack `X...`
/// as `...any`, a type `T` as `any`.
fn erase_generics(text: &str, generics: &str) -> String {
    let names: Vec<&str> = generics
        .trim_start_matches('<')
        .trim_end_matches('>')
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if !(c.is_alphabetic() || c == '_') {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        if after.starts_with("...") && names.contains(&format!("{word}...").as_str()) {
            out.push_str("...any");
            rest = &after[3..];
        } else {
            out.push_str(if names.contains(&word) { "any" } else { word });
            rest = after;
        }
    }
    out
}

/// The `---` lines of help before a declaration, indented by `indent`.
fn help(out: &mut String, indent: &str, lines: &[&str]) {
    for line in lines.iter().filter(|line| !line.is_empty()) {
        out.push_str(&format!("{indent}--- {line}\n"));
    }
}

/// The help of a row: its summary, its doc and, for each kind of name of the project it takes,
/// what the lint of names checks.
fn row_help(f: &ApiFn) -> Vec<&'static str> {
    let mut lines = vec![f.summary, f.doc];
    lines.extend(f.names().into_iter().map(NameKind::checked));
    lines
}

/// The members of `view` as a table type for `shape`.
fn view_body(out: &mut String, view: View, shape: &Shape) {
    for f in API.iter().filter(|f| f.view() == Some(view)) {
        help(out, "    ", &row_help(f));
        let ty = match f.kind {
            ApiKind::Method => function_type(f, shape),
            _ => resolve(f.returns, shape),
        };
        out.push_str(&format!("    {}: {ty},\n", f.member()));
    }
}

/// The shared types, as both the definitions and the module write them.
fn types(out: &mut String) {
    for t in TYPES {
        help(out, "", &[t.doc]);
        match t.def {
            TypeDef::Alias(def) => {
                out.push_str(&format!("export type {}{} = {def}\n\n", t.name, t.generics));
            }
            TypeDef::Table(fields) => {
                out.push_str(&format!("export type {}{} = {{\n", t.name, t.generics));
                for field in fields {
                    help(out, "    ", &[field.doc]);
                    out.push_str(&format!("    {}: {},\n", field.name, field.ty));
                }
                out.push_str("}\n\n");
            }
            TypeDef::Object { typed } => {
                out.push_str(&format!("export type {}{} = {{\n", t.name, t.generics));
                view_body(out, View::Object, if typed { &TYPED } else { &OBJECT });
                out.push_str("}\n\n");
            }
            TypeDef::View(view) => {
                out.push_str(&format!("export type {}{} = {{\n", t.name, t.generics));
                view_body(out, view, &PLAIN);
                out.push_str("}\n\n");
            }
        }
    }
}

/// The functions and the values of global tables the types declare: all but those luau-lsp
/// types itself (`require`), Luau's own and the names kept for the network.
fn declared_functions() -> impl Iterator<Item = &'static ApiFn> {
    API.iter()
        .filter(|f| matches!(f.kind, ApiKind::Function | ApiKind::Constant) && f.in_types())
}

/// A member of a global table as its type declares it: a function's type, a value's.
fn table_member(f: &ApiFn) -> String {
    match f.kind {
        ApiKind::Constant => resolve(f.returns, &PLAIN),
        _ => function_type(f, &PLAIN),
    }
}

/// The global tables, in the order of their first row, each with its functions and values.
fn tables() -> Vec<(&'static str, Vec<&'static ApiFn>)> {
    let mut tables: Vec<(&'static str, Vec<&'static ApiFn>)> = Vec::new();
    for f in declared_functions() {
        let holder = f.holder();
        if holder.is_empty() {
            continue;
        }
        match tables.iter_mut().find(|(name, _)| *name == holder) {
            Some((_, rows)) => rows.push(f),
            None => tables.push((holder, vec![f])),
        }
    }
    tables
}

/// The functions of the base the types declare (`print`, `warn`).
fn base_functions() -> impl Iterator<Item = &'static ApiFn> {
    declared_functions().filter(|f| f.kind == ApiKind::Function && f.holder().is_empty())
}

/// The comment that opens the definitions: the callbacks and the declarations, which are the
/// module's own functions and fields, not globals.
fn header(out: &mut String) {
    let line = |f: &ApiFn| match f.kind {
        ApiKind::Callback => {
            let mut names = vec!["self"];
            names.extend(f.params.iter().map(|p| p.name));
            format!("{}({})", f.name, names.join(", "))
        }
        _ => format!("Modulo.{}", f.name),
    };
    let width = API
        .iter()
        .filter(|f| matches!(f.kind, ApiKind::Callback | ApiKind::Declaration))
        .map(|f| line(f).chars().count())
        .max()
        .unwrap_or(0)
        + 2;
    out.push_str("-- Eventos: funções do módulo com estes nomes, que a engine chama sozinha.\n");
    for f in API.iter().filter(|f| f.kind == ApiKind::Callback) {
        out.push_str(&format!("--   {:width$}{}\n", line(f), f.summary));
    }
    out.push_str("-- Campos do módulo que a engine lê ao carregar o script:\n");
    for f in API.iter().filter(|f| f.kind == ApiKind::Declaration) {
        out.push_str(&format!("--   {:width$}{}\n", line(f), f.summary));
    }
    out.push('\n');
}

/// The definitions file for luau-lsp (`--definitions=@oxy=…`), without the line with the
/// engine's version that `script_files` writes before it.
pub fn definitions() -> String {
    let mut out = String::new();
    header(&mut out);
    types(&mut out);
    for (name, rows) in tables() {
        out.push_str(&format!("declare {name}: {{\n"));
        for f in rows {
            help(&mut out, "    ", &row_help(f));
            out.push_str(&format!("    {}: {},\n", f.member(), table_member(f)));
        }
        out.push_str("}\n\n");
    }
    for f in base_functions() {
        help(&mut out, "", &row_help(f));
        let params: Vec<String> = f.params.iter().map(|p| defined_param(p, &PLAIN)).collect();
        out.push_str(&format!(
            "declare function {}{}({}): {}\n\n",
            f.name,
            f.generics,
            params.join(", "),
            f.returns
        ));
    }
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}

/// The plan-B module (design §5.3): the same types as a Luau module a script requires as
/// `require("@oxy")`, through an alias of `.luaurc`. Unused by default: the runtime does not
/// serve `@oxy`, and the definitions are the form OXY writes.
pub fn module() -> String {
    let mut out = String::from(
        "--!strict\n-- Os tipos da API dos scripts como módulo (plano B): gerado pela OXY da \
         tabela da API, como o\n-- oxy.d.luau. Uso: local oxy = require(\"@oxy\"); type Object \
         = oxy.Object; local audio = oxy.audio\n\n",
    );
    types(&mut out);
    out.push_str("--- A API dos scripts.\nexport type Oxy = {\n");
    for (name, rows) in tables() {
        out.push_str(&format!("    {name}: {{\n"));
        for f in rows {
            help(&mut out, "        ", &row_help(f));
            out.push_str(&format!("        {}: {},\n", f.member(), table_member(f)));
        }
        out.push_str("    },\n");
    }
    for f in base_functions() {
        help(&mut out, "    ", &row_help(f));
        out.push_str(&format!("    {}: {},\n", f.name, function_type(f, &PLAIN)));
    }
    out.push_str(
        "}\n\n-- A engine serve os valores; para o analisador basta o tipo.\nlocal oxy: Oxy = \
         (nil :: any)\n\nreturn oxy\n",
    );
    out
}

/// A row as the Guide and the reference write it: `audio.play(name: string, options:
/// PlayOptions?)`, `obj:after<X...>(…): number`, `obj.position: vector`,
/// `obj.character:jump()`, `on_start(self: Object)`, `Modulo.attributes: { [string]: any }`,
/// `time.dt: number`; a name kept for the network as it will be used.
pub fn signature(f: &ApiFn) -> String {
    let params = |with_self: bool| {
        let mut params: Vec<String> = Vec::new();
        if with_self {
            params.push("self: Object".into());
        }
        params.extend(f.params.iter().map(|p| defined_param(p, &PLAIN)));
        params.join(", ")
    };
    let returns = match resolve(f.returns, &PLAIN) {
        unit if unit == "()" => String::new(),
        returns => format!(": {returns}"),
    };
    let path = f.view().map_or("obj", View::path);
    match f.kind {
        ApiKind::Function => format!("{}{}({}){returns}", f.name, f.generics, params(false)),
        ApiKind::Method => format!(
            "{path}:{}{}({}){returns}",
            f.member(),
            f.generics,
            params(false)
        ),
        ApiKind::Property { .. } => format!("{path}.{}{returns}", f.member()),
        ApiKind::Callback => format!("{}({})", f.name, params(true)),
        ApiKind::Declaration => format!("Modulo.{}{returns}", f.name),
        ApiKind::Constant => format!("{}{returns}", f.name),
        ApiKind::Reserved if f.holder() == "Modulo" => format!("{}({})", f.name, params(true)),
        ApiKind::Reserved => f.name.to_owned(),
    }
}

/// The nodes that do what `f` does, as the Guide names them: `Tocar som (action.sound)`.
fn nodes(f: &ApiFn) -> Vec<String> {
    f.nodes
        .iter()
        .map(|id| {
            let label = graph::registry()
                .iter()
                .find(|op| op.id == *id)
                .map_or(*id, |op| op.label);
            format!("{label} ({id})")
        })
        .collect()
}

/// A parameter on a page of the Guide.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GuideParam {
    pub name: &'static str,
    #[serde(rename = "type")]
    pub ty: String,
    pub doc: &'static str,
    /// What its text names in the project, which the lint of names checks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub names: Option<NameKind>,
}

/// A row on a page of the Guide.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GuideEntry {
    pub name: &'static str,
    pub signature: String,
    /// Whether a script may assign it (properties).
    pub writable: bool,
    pub summary: &'static str,
    pub doc: &'static str,
    pub params: Vec<GuideParam>,
    pub errors: &'static [&'static str],
    /// What the lint of names checks of the names of the project it takes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checked: Vec<&'static str>,
    pub example: &'static str,
    /// The equivalent nodes, by label and operation ID.
    pub nodes: Vec<String>,
    /// Where it will run with networking, as the Guide says it.
    pub domain: &'static str,
    pub since: &'static str,
}

/// One page of the Guide's section on scripts: an area of the API.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GuidePage {
    pub area: Area,
    pub title: &'static str,
    pub intro: &'static str,
    pub entries: Vec<GuideEntry>,
}

/// The pages of the Guide's section on scripts (stage 7 shows them), one per area with rows,
/// in the areas' order and the rows' order. `serde_json::to_value` gives them as JSON.
pub fn guide() -> Vec<GuidePage> {
    Area::ALL
        .into_iter()
        .filter_map(|area| {
            let entries: Vec<GuideEntry> = API
                .iter()
                .filter(|f| f.area == area)
                .map(|f| GuideEntry {
                    name: f.name,
                    signature: signature(f),
                    writable: f.kind == ApiKind::Property { write: true },
                    summary: f.summary,
                    doc: f.doc,
                    params: f
                        .params
                        .iter()
                        .map(|p| GuideParam {
                            name: p.name,
                            ty: resolve(p.ty, &PLAIN),
                            doc: p.doc,
                            names: p.names,
                        })
                        .collect(),
                    errors: f.errors,
                    checked: f.names().into_iter().map(NameKind::checked).collect(),
                    example: f.example,
                    nodes: nodes(f),
                    domain: f.domain.label(),
                    since: f.since,
                })
                .collect();
            (!entries.is_empty()).then(|| GuidePage {
                area,
                title: area.title(),
                intro: area.intro(),
                entries,
            })
        })
        .collect()
}

/// docs/api-scripts.md: the reference of the API, page by page as the Guide has it, and the
/// shared types.
pub fn markdown() -> String {
    let mut out = String::from(
        "# API dos scripts\n\n\
         <!-- Gerado da tabela da API (crates/oxy_core/src/script/registry.rs). Não edite: rode \
         os testes do oxy_core com OXY_UPDATE_API=1 para gravar de novo. -->\n\n\
         A referência das funções que os scripts em Luau alcançam, gerada da mesma tabela que \
         instala a API no jogo e que escreve os tipos do VS Code (`.oxy/tipos/oxy.d.luau`). Os \
         nomes da API são em inglês; os de objetos, atributos, sons, ações e variáveis são os do \
         projeto, e as mensagens de erro são em português, com o arquivo e a linha. A \
         conferência dos scripts (`oxy_scripts check`, o `oxy_validate` e o `attach_script`) \
         avisa, com o nome mais parecido, de um nome do projeto escrito como texto no código \
         que o projeto não tem, onde a função diz que confere. Como \
         escrever, anexar e testar scripts está em [Agentes de IA \
         (MCP)](agentes-mcp.md#scripts-com-o-agente).\n\n\
         Cada exemplo usa um módulo chamado `M` e roda num teste da engine. **Em rede** diz onde \
         a função vai rodar com vários jogadores.\n\n",
    );
    for page in guide() {
        out.push_str(&format!("## {}\n\n{}\n\n", page.title, page.intro));
        for entry in page.entries {
            out.push_str(&format!("### `{}`\n\n{}", entry.signature, entry.summary));
            if entry.writable {
                out.push_str(" Leitura e escrita.");
            }
            out.push_str("\n\n");
            if !entry.doc.is_empty() {
                out.push_str(&format!("{}\n\n", entry.doc));
            }
            for param in &entry.params {
                out.push_str(&format!(
                    "- `{}` (`{}`): {}\n",
                    param.name, param.ty, param.doc
                ));
            }
            if !entry.errors.is_empty() {
                out.push_str(&format!("- Para com erro: {}.\n", entry.errors.join("; ")));
            }
            for checked in &entry.checked {
                out.push_str(&format!("- {checked}\n"));
            }
            if !entry.nodes.is_empty() {
                out.push_str(&format!("- Nós: {}.\n", entry.nodes.join(", ")));
            }
            out.push_str(&format!(
                "- Em rede: {}. Desde a {}.\n\n```lua\n{}\n```\n\n",
                entry.domain, entry.since, entry.example
            ));
        }
    }
    out.push_str(
        "## Nós que viram Luau\n\nO que estas operações dos nós fazem o próprio Luau faz, sem \
         uma função da API; as outras estão nas páginas acima, no item **Nós**.\n\n",
    );
    for (id, luau) in SYNTAX {
        let label = graph::registry()
            .iter()
            .find(|op| op.id == *id)
            .map_or(*id, |op| op.label);
        out.push_str(&format!("- {label} (`{id}`): {luau}\n"));
    }
    out.push_str("\n## Tipos\n\n```lua\n");
    let mut shared = String::new();
    types(&mut shared);
    out.push_str(shared.trim_end());
    out.push_str("\n```\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::load;
    use std::path::Path;

    /// The files made from the table that the repository keeps, from the crate's folder.
    fn references() -> [(&'static str, String); 2] {
        [
            ("src/script/oxy.d.luau", definitions()),
            ("../../docs/api-scripts.md", markdown()),
        ]
    }

    /// The definitions and the reference change only with the table: a change shows in review.
    /// `OXY_UPDATE_API=1` writes them again.
    #[test]
    fn the_reference_files_match_the_table() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let update = std::env::var_os("OXY_UPDATE_API").is_some();
        for (path, text) in references() {
            let file = root.join(path);
            if update {
                std::fs::write(&file, &text).unwrap();
                continue;
            }
            let kept = std::fs::read_to_string(&file)
                .unwrap_or_default()
                .replace("\r\n", "\n");
            assert!(
                kept == text,
                "{path} não é o que a tabela da API gera; rode os testes do oxy_core com \
                 OXY_UPDATE_API=1 para gravá-lo de novo e revise a diferença"
            );
        }
    }

    /// AGENTS.md tells where the files made from the table live and how to write them again,
    /// and names the variable .cargo/config.toml gives cargo for Luau's C++, so a renamed file
    /// or variable takes its note along.
    #[test]
    fn the_agents_notes_name_the_generated_files_and_the_build_variable() {
        let notes = include_str!("../../../../AGENTS.md");
        assert!(notes.contains("OXY_UPDATE_API"));
        assert!(notes.contains("script::generate::tests::the_reference_files_match_the_table"));
        for (path, _) in references() {
            let from_root = match path.strip_prefix("../../") {
                Some(path) => path.to_owned(),
                None => format!("crates/oxy_core/{path}"),
            };
            assert!(notes.contains(&from_root), "{from_root}");
        }
        let config = include_str!("../../../../.cargo/config.toml");
        let variable = config
            .lines()
            .filter_map(|line| line.split_once(" = ").map(|(name, _)| name))
            .find(|name| name.starts_with("CXXSTDLIB_"))
            .expect("the .cargo/config.toml sets the C++ library of the gnu build");
        assert!(notes.contains(variable), "{variable}");
        for text in [
            "cargo clean -p mlua-sys",
            "LUAU_CXXFLAGS=/EHsc",
            "git worktree",
        ] {
            assert!(notes.contains(text), "{text}");
        }
    }

    #[test]
    fn the_definitions_keep_to_the_syntax_both_solvers_read() {
        let text = definitions();
        for line in text
            .lines()
            .filter(|l| !l.starts_with(' ') && !l.starts_with("--"))
        {
            assert!(
                line.is_empty()
                    || line == "}"
                    || line.starts_with("export type ")
                    || line.starts_with("declare function ")
                    || (line.starts_with("declare ") && line.ends_with(": {")),
                "{line}"
            );
        }
        assert!(!text.contains("declare class") && !text.contains("declare extern"));
        assert!(!text.contains('@'), "uma marca da tabela ficou sem trocar");
        // AnyObject after ScriptObject: before it, the old solver refuses the recursion.
        let at = |name: &str| text.find(&format!("export type {name}")).unwrap();
        assert!(at("ScriptObject") < at("AnyObject"));
        // The typed object seals what the script declares, which luau-lsp then checks.
        assert!(text.contains("    attr: A & {},\n") && text.contains("    state: S & {},\n"));
        assert!(text.contains("    attr: { [string]: any },\n"));
        // Every row reaches the file: globals, methods and properties, callbacks in the header;
        // only require is luau-lsp's, which knows the type of the module it loads.
        assert!(!text.contains("function require("));
        for f in API.iter().filter(|f| f.in_types()) {
            let found = match f.kind {
                ApiKind::Function if f.holder().is_empty() => {
                    format!("declare function {}(", f.name)
                }
                ApiKind::Function
                | ApiKind::Method
                | ApiKind::Property { .. }
                | ApiKind::Constant => format!("    {}: ", f.member()),
                ApiKind::Callback => format!("--   {}(self", f.name),
                ApiKind::Declaration => format!("--   Modulo.{}", f.name),
                ApiKind::Reserved => unreachable!("not in the types"),
            };
            assert!(text.contains(&found), "{}: {found}", f.name);
        }
        // Luau's own functions and the names kept for the network are left out.
        for name in ["function error(", "function assert(", "players", "online:"] {
            assert!(!text.contains(name), "{name}");
        }
        assert!(text.contains(
            "    after: <X...>(self: ScriptObject<A, S>, seconds: number, fn: (ScriptObject<A, \
             S>, X...) -> (), X...) -> number,"
        ));
        // Object's timers take any data (see OBJECT); ScriptObject's keep theirs checked.
        for line in [
            "    after: (self: Object, seconds: number, fn: (Object, ...any) -> (), ...any) -> \
             number,",
            "    every: (self: Object, seconds: number, fn: (Object, ...any) -> (), ...any) -> \
             number,",
            "    sequence: (self: Object, interval: number, fn: (Object, any) -> (), items: { any \
             }) -> number,",
            "    sequence: <T>(self: ScriptObject<A, S>, interval: number, fn: (ScriptObject<A, \
             S>, T) -> (), items: { T }) -> number,",
        ] {
            assert!(text.contains(line), "{line}");
        }
        assert!(!text.contains("<X...>(self: Object"));
        // The character's event is typed, its old names declared too.
        for line in [
            "    own_velocity: vector,\n",
            "    contact_point: vector?,\n",
            "    relative: vector,\n",
        ] {
            assert!(text.contains(line), "{line}");
        }
        assert!(text.contains("declare function warn(...: any): ()"));
        assert!(text.contains("    object: () -> Object?,"));
        // Views are types of their own, whose methods take the view.
        assert!(text.contains("export type Character = {\n"));
        assert!(text.contains("    character: Character,\n"));
        assert!(text.contains("    jump: (self: Character) -> (),\n"));
        assert!(text.contains("    dt: number,\n"));
    }

    #[test]
    fn the_module_compiles_and_has_every_global() {
        let text = module();
        load::check("scripts/oxy.luau", &text).unwrap();
        assert!(
            ["@self", "@attr", "@state"]
                .iter()
                .all(|mark| !text.contains(mark))
        );
        for (name, rows) in tables() {
            assert!(text.contains(&format!("    {name}: {{\n")), "{name}");
            for f in rows {
                assert!(
                    text.contains(&format!("        {}: ", f.member())),
                    "{}",
                    f.name
                );
            }
        }
        for f in base_functions() {
            assert!(text.contains(&format!("    {}: (", f.name)), "{}", f.name);
        }
        assert!(text.ends_with("local oxy: Oxy = (nil :: any)\n\nreturn oxy\n"));
    }

    /// The section of `f` in the reference, from its heading, which only it has, to the next.
    fn section<'t>(reference: &'t str, f: &ApiFn) -> &'t str {
        let heading = format!("### `{}`\n", signature(f));
        assert_eq!(reference.matches(&heading).count(), 1, "{}", f.name);
        let start = reference.find(&heading).unwrap() + heading.len();
        let rest = &reference[start..];
        let end = [rest.find("\n### "), rest.find("\n## ")]
            .into_iter()
            .flatten()
            .min();
        &rest[..end.unwrap_or(rest.len())]
    }

    /// The help lines right before each declaration of `f` in the definitions `text`, in the
    /// table or the type that holds it: an object's member is in `Object` and `ScriptObject`.
    fn declared_help<'t>(text: &'t str, f: &ApiFn) -> Vec<Vec<&'t str>> {
        let (start, holders) = match f.view() {
            Some(View::Object) => (
                format!("    {}: ", f.member()),
                vec![
                    "export type Object = {".to_owned(),
                    "export type ScriptObject<A, S> = {".to_owned(),
                ],
            ),
            Some(view) => (
                format!("    {}: ", f.member()),
                vec![format!("export type {} = {{", view.name())],
            ),
            None if f.holder().is_empty() => (format!("declare function {}(", f.name), vec![]),
            None => (
                format!("    {}: ", f.member()),
                vec![format!("declare {}: {{", f.holder())],
            ),
        };
        let mut found = Vec::new();
        let (mut block, mut help) = ("", Vec::new());
        for line in text.lines() {
            if let Some(line) = line.trim_start().strip_prefix("--- ") {
                help.push(line);
                continue;
            }
            let held = holders.is_empty() || holders.iter().any(|holder| holder == block);
            if held && line.starts_with(&start) {
                found.push(std::mem::take(&mut help));
            }
            if !line.starts_with(' ') {
                block = line;
            }
            help.clear();
        }
        found
    }

    /// The lines of `lines` that say what the lint of names checks.
    fn told<'t>(lines: &[&'t str]) -> Vec<&'t str> {
        lines
            .iter()
            .copied()
            .filter(|line| line.starts_with("A conferência avisa"))
            .collect()
    }

    #[test]
    fn the_guide_has_a_page_per_area_with_every_row() {
        let pages = guide();
        let rows: usize = pages.iter().map(|page| page.entries.len()).sum();
        assert_eq!(rows, API.len());
        let areas: Vec<Area> = pages.iter().map(|page| page.area).collect();
        let mut sorted = areas.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(areas, sorted);
        let play = pages
            .iter()
            .flat_map(|page| &page.entries)
            .find(|entry| entry.name == "audio.play")
            .unwrap();
        assert_eq!(
            play.signature,
            "audio.play(name: string, options: PlayOptions?)"
        );
        assert_eq!(play.nodes, ["Reproduzir WAV (action.sound)"]);
        let json = serde_json::to_value(&pages).unwrap();
        assert_eq!(json[0]["area"], "events");
        assert_eq!(json[0]["entries"][0]["signature"], "on_start(self: Object)");
        // Every row is in the reference too, and a row that takes names of the project says
        // that the check warns of them, and no other row does, in its own section of the
        // reference and in the help of its own declarations in the types.
        let reference = markdown();
        let definitions = definitions();
        for f in API {
            let checked: Vec<&str> = f.names().into_iter().map(NameKind::checked).collect();
            let section: Vec<&str> = section(&reference, f)
                .lines()
                .filter_map(|line| line.strip_prefix("- "))
                .collect();
            assert_eq!(told(&section), checked, "{}", f.name);
            if !f.in_types() || matches!(f.kind, ApiKind::Callback | ApiKind::Declaration) {
                continue;
            }
            let declared = declared_help(&definitions, f);
            assert_eq!(
                declared.len(),
                if f.of_objects() { 2 } else { 1 },
                "{}",
                f.name
            );
            for help in declared {
                assert_eq!(told(&help), checked, "{}", f.name);
            }
        }
        assert_eq!(play.checked, [NameKind::Sound.checked()]);
        assert_eq!(play.params[0].names, Some(NameKind::Sound));
        assert_eq!(json[0]["entries"][2]["params"][0]["names"], "action");
        let after = crate::script::registry::find("Object:after").unwrap();
        assert_eq!(
            signature(after),
            "obj:after<X...>(seconds: number, fn: (Object, X...) -> (), ...: X...): number"
        );
        assert_eq!(
            signature(crate::script::registry::find("Object.position").unwrap()),
            "obj.position: vector"
        );
        let find = |name| crate::script::registry::find(name).unwrap();
        assert_eq!(signature(find("Character:jump")), "obj.character:jump()");
        assert_eq!(signature(find("UiElement.text")), "obj.ui.text: string");
        assert_eq!(signature(find("time.dt")), "time.dt: number");
        assert_eq!(signature(find("players")), "players");
        assert_eq!(
            signature(find("on_player_join")),
            "on_player_join(self: Object, player: any)"
        );
    }
}
