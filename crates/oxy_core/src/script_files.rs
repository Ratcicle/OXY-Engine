//! The project's script files as the tools reach them (oxy_scripts, on files and, live, through
//! the editor's channel): listed with who runs them, read with line numbers (all or a range),
//! checked as loading checks them, written all-or-nothing (whole, or edited in place from the
//! bytes read, refused when the file changed since) with the copy an agent keeps of a file it
//! changes, renamed,
//! moved and deleted through the project's commands (see [`Request::commands`]: the objects and
//! the `require` follow, and live it is an undo step), and the files VS Code with
//! the luau-lsp extension reads (design §6.2): the API's types in [`TYPES_PATH`], `.luaurc` with
//! the project's alias for `require("@project/…")`, and the luau-lsp keys of
//! `.vscode/settings.json`; the person's files only get what they lack. Scripts are the `.luau`
//! files of the whole tree, by their path from the project's folder in the case the disk has.
//! The disk is the truth, live too: a write reaches a test running in the editor through its
//! watcher, and the editor's Ctrl+Z does not undo it.
use crate::document::Project;
use crate::export::engine_version;
use crate::persistence::{self, Expected, FileWrite, PersistenceError, WriteMode};
use crate::project_tree::Tree;
use crate::script::{self, PROJECT_ALIAS, ScriptFile};
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// What oxy_scripts does.
pub const ACTIONS: [&str; 8] = [
    "list", "read", "write", "edit", "check", "rename", "delete", "vscode",
];

/// Where the API's types go, from the project's folder.
pub const TYPES_PATH: &str = ".oxy/tipos/oxy.d.luau";
const LUAURC: &str = ".luaurc";
pub(crate) const LUAURC_TEXT: &str = "{\n    \"languageMode\": \"nonstrict\",\n    \"aliases\": {\n        \
                           \"project\": \"./\"\n    }\n}\n";
/// The `.luaurc` OXY wrote before scripts had the project's alias: OXY's, so written anew.
const LUAURC_BEFORE: &str = "{\n    \"languageMode\": \"nonstrict\"\n}\n";
/// What the project's alias names in `.luaurc`: the folder of the `.luaurc` itself (Luau's own
/// requirer would read `"."` from the folder its process runs in).
const ALIAS_VALUE: &str = "./";
const SETTINGS: &str = ".vscode/settings.json";
/// Where the luau-lsp keys go when `.vscode/settings.json` cannot take them.
const SUGGESTION: &str = ".oxy/vscode-settings.json";

/// The globals the sandbox takes away or replaces, which luau-lsp must not offer (S2 §5).
pub const DISABLED_GLOBALS: [&str; 10] = [
    "os",
    "debug",
    "buffer",
    "math.random",
    "math.randomseed",
    "loadstring",
    "getfenv",
    "setfenv",
    "gcinfo",
    "newproxy",
];

/// Scripts a message lists before it counts the rest.
const LISTED: usize = 20;

/// An oxy_scripts request, its paths written as [`script::normalize_path`] writes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// The script, or only its lines `first..=last` (from 1; `last` past the end reads to it).
    Read {
        path: String,
        lines: Option<(usize, usize)>,
    },
    Write {
        path: String,
        text: String,
    },
    /// The script changed in place: `edits` applied in order to the text read from the disk,
    /// all or none, then saved as [`Request::Write`] saves, only while the file still holds the
    /// bytes the edits were made from.
    Edit {
        path: String,
        edits: Vec<TextEdit>,
    },
    /// One script, a text as that script without saving it, or every script of the tree.
    Check {
        path: Option<String>,
        text: Option<String>,
    },
    /// Every script of the tree, with who runs it (see [`crate::query::scripts_list`]).
    List,
    /// The script `path` renamed or moved to `to`, through the project's commands.
    Rename {
        path: String,
        to: String,
    },
    /// The script `path` sent to the project's trash, through the project's commands; refused
    /// while objects attach it unless `detach` takes it off them.
    Delete {
        path: String,
        detach: bool,
    },
    Vscode,
}

impl Request {
    /// The request in the tool's arguments, checked before any editor or file is reached.
    pub fn parse(args: &Json) -> Result<Self, String> {
        let action = args["action"].as_str().unwrap_or_default();
        let text = |key: &str| match &args[key] {
            Json::Null => Ok(None),
            Json::String(text) => Ok(Some(text.clone())),
            _ => Err(format!("{key} precisa ser um texto")),
        };
        let path = || -> Result<Option<String>, String> {
            text("path")?
                .map(|path| script::normalize_path(&path))
                .transpose()
        };
        let needed = || {
            path()?.ok_or_else(|| {
                format!(
                    "action {action} precisa de path, o caminho do script a partir da pasta do \
                     projeto, como Pista/porta.luau"
                )
            })
        };
        match action {
            "read" => {
                let path = needed()?;
                let lines = match &args["lines"] {
                    Json::Null => None,
                    range => Some(line_range(range)?),
                };
                Ok(Self::Read { path, lines })
            }
            "write" => {
                let path = needed()?;
                let text = text("text")?
                    .ok_or("action write precisa de text, o texto inteiro do arquivo")?;
                Ok(Self::Write { path, text })
            }
            "edit" => {
                let path = needed()?;
                let items = match &args["edits"] {
                    Json::Array(items) if !items.is_empty() => items,
                    _ => {
                        return Err("action edit precisa de edits, uma lista de {old, new, \
                                    replace_all?}: old, o trecho como o arquivo o tem, e new, o \
                                    que fica no lugar"
                            .into());
                    }
                };
                let edits = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| TextEdit::parse(index, item))
                    .collect::<Result<_, _>>()?;
                Ok(Self::Edit { path, edits })
            }
            "check" => {
                let (path, text) = (path()?, text("text")?);
                if text.is_some() && path.is_none() {
                    return Err("text no check precisa de path, o script que ele seria".into());
                }
                Ok(Self::Check { path, text })
            }
            "list" => Ok(Self::List),
            "rename" => {
                let path = needed()?;
                let to = text("to")?
                    .map(|to| script::normalize_path(&to))
                    .transpose()?
                    .ok_or(
                        "action rename precisa de to, o caminho novo do script a partir da pasta \
                         do projeto, como Pista/porta.luau",
                    )?;
                if to == path {
                    return Err(format!("to é o caminho que {path} já tem"));
                }
                let ((folder, name), (from_folder, from_name)) = (split(&to), split(&path));
                if name == from_name && crate::names::same_name(folder, from_folder) {
                    return Err(format!(
                        "to só muda maiúsculas e minúsculas das pastas de {path}; uma pasta muda \
                         de nome com rename_folder, no oxy_apply"
                    ));
                }
                Ok(Self::Rename { path, to })
            }
            "delete" => {
                let detach = match &args["detach"] {
                    Json::Null => false,
                    Json::Bool(detach) => *detach,
                    _ => return Err("detach precisa ser true ou false".into()),
                };
                Ok(Self::Delete {
                    path: needed()?,
                    detach,
                })
            }
            "vscode" => Ok(Self::Vscode),
            other => Err(format!(
                "action inválido: `{other}`; use {}",
                ACTIONS.join(", ")
            )),
        }
    }

    /// The project's commands rename and delete go through (oxy_apply's rename_asset, move and
    /// delete_asset, with kind Script), so the objects attaching the script and the `require`
    /// naming it follow, and live the change is one undo step; none for the other actions.
    /// `taken(folder, name)` says whether the project's folder has `name` in `folder`, in any
    /// case ([`taken_in`] reads it on the disk): a script moved and renamed is renamed where its
    /// new name is free, before the move or after it.
    pub fn commands(
        &self,
        taken: &dyn Fn(&str, &str) -> bool,
    ) -> Option<Result<Vec<Json>, String>> {
        match self {
            Self::Rename { path, to } => Some(rename_commands(path, to, taken)),
            Self::Delete { path, detach } => Some(Ok(vec![json!({"op": "delete_asset",
                "asset": path, "kind": "Script", "detach": detach})])),
            _ => None,
        }
    }

    /// What the answer of rename or delete adds to the commands' report: the script's path now,
    /// where the batch left it (the last of `moved`), or the one deleted (`trashed`), in the
    /// disk's case.
    pub fn add_to(&self, report: &mut Json) {
        let done = |key: &str, last: bool| {
            let list = report[key].as_array()?;
            let item = if last { list.last() } else { list.first() }?;
            item.get("to").unwrap_or(item).as_str().map(str::to_owned)
        };
        let (key, value) = match self {
            Self::Rename { to, .. } => ("path", done("moved", true).unwrap_or_else(|| to.clone())),
            Self::Delete { path, .. } => (
                "deleted",
                done("trashed", false).unwrap_or_else(|| path.clone()),
            ),
            _ => return,
        };
        report[key] = json!(value);
    }

    /// The script the request writes on the disk (write and edit): what the editor tells in
    /// its Console, refusals too, and what waits for the project's lock on files.
    pub fn written(&self) -> Option<&str> {
        match self {
            Self::Write { path, .. } | Self::Edit { path, .. } => Some(path),
            _ => None,
        }
    }
}

/// One change of [`Request::Edit`]: `old`, a piece of the text, becomes `new`; `old` must be
/// there exactly once, or `replace_all` changes every place it is. Line breaks in both may be
/// written as `\n` or `\r\n`: `old` matches either, and `new` takes the file's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub old: String,
    pub new: String,
    pub replace_all: bool,
}

impl TextEdit {
    /// The edit `index` of the tool's `edits`, checked before the file is read.
    fn parse(index: usize, item: &Json) -> Result<Self, String> {
        let text = |key: &str| match &item[key] {
            Json::String(text) => Ok(text.clone()),
            _ => Err(format!("edits[{index}]: {key} precisa ser um texto")),
        };
        if !item.is_object() {
            return Err(format!(
                "edits[{index}] precisa ser {{old, new, replace_all?}}"
            ));
        }
        let (old, new) = (text("old")?, text("new")?);
        let replace_all = match &item["replace_all"] {
            Json::Null => false,
            Json::Bool(all) => *all,
            _ => {
                return Err(format!(
                    "edits[{index}]: replace_all precisa ser true ou false"
                ));
            }
        };
        if old.is_empty() {
            return Err(format!(
                "edits[{index}]: old está vazio; dê o trecho do arquivo que muda (para escrever \
                 o arquivo inteiro, use write)"
            ));
        }
        if unix_breaks(&old) == unix_breaks(&new) {
            return Err(format!(
                "edits[{index}]: old e new são iguais; essa edição não muda nada"
            ));
        }
        Ok(Self {
            old,
            new,
            replace_all,
        })
    }
}

/// `text` with every `\r\n` written as `\n`.
fn unix_breaks(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// The range of lines of read's `lines`: `[first, last]`, from 1.
fn line_range(value: &Json) -> Result<(usize, usize), String> {
    let bad =
        || "lines precisa ser [primeira, última], números de linha a partir de 1, como [10, 40]";
    let number = |value: &Json| {
        value
            .as_u64()
            .filter(|&line| line >= 1)
            .and_then(|line| usize::try_from(line).ok())
    };
    let (first, last) = match value.as_array().map(Vec::as_slice) {
        Some([first, last]) => (
            number(first).ok_or_else(bad)?,
            number(last).ok_or_else(bad)?,
        ),
        _ => return Err(bad().into()),
    };
    if first > last {
        return Err(format!(
            "lines: a primeira linha ({first}) vem depois da última ({last})"
        ));
    }
    Ok((first, last))
}

/// The folder and the name of the path `path`.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// The commands that take the script `path` to `to` (see [`Request::commands`]): renamed in its
/// folder when the new name is free there, else in the new folder once moved; refused when the
/// name each way would take is taken.
fn rename_commands(
    path: &str,
    to: &str,
    taken: &dyn Fn(&str, &str) -> bool,
) -> Result<Vec<Json>, String> {
    let ((folder, name), (from_folder, from_name)) = (split(to), split(path));
    let rename = |asset: &str| {
        json!({"op": "rename_asset", "asset": asset,
               "name": name.strip_suffix(".luau").unwrap_or(name), "kind": "Script"})
    };
    let move_to =
        |item: &str| json!({"op": "move", "items": [item], "to": folder, "kind": "Script"});
    if crate::names::same_name(folder, from_folder) {
        return Ok(vec![rename(path)]);
    }
    if name == from_name {
        return Ok(vec![move_to(path)]);
    }
    if crate::names::same_name(name, from_name) || !taken(from_folder, name) {
        return Ok(vec![
            rename(path),
            move_to(&crate::journal::join(from_folder, name)),
        ]);
    }
    if !taken(folder, from_name) {
        return Ok(vec![
            move_to(path),
            rename(&crate::journal::join(folder, from_name)),
        ]);
    }
    let place = |folder: &str| match folder {
        "" => "na raiz do projeto".to_owned(),
        folder => format!("em {folder}"),
    };
    Err(if taken(folder, name) {
        format!("Já existe {name} {}; escolha outro nome", place(folder))
    } else {
        format!(
            "{path} não vai para {to} de uma vez: já existem {name} {} e {from_name} {}; renomeie \
             um deles antes",
            place(from_folder),
            place(folder)
        )
    })
}

/// Whether the project's folder `root` has `name` in its folder `folder` ("" for the root), in
/// any case, as [`Request::commands`] asks.
pub fn taken_in(root: &Path, folder: &str, name: &str) -> bool {
    let place = match folder {
        "" => Ok(root.to_owned()),
        folder => crate::names::resolve(root, folder),
    };
    place
        .ok()
        .and_then(|place| std::fs::read_dir(place).ok())
        .is_some_and(|listing| {
            listing.filter_map(Result::ok).any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|known| crate::names::same_name(known, name))
            })
        })
}

/// `error` of the project's commands without the command it names (`Comando 0 (move, o 1º do
/// lote): `), for oxy_scripts, whose rename and delete are those commands.
pub fn without_command(error: &str) -> String {
    match error
        .strip_prefix("Comando ")
        .and_then(|rest| rest.split_once("): "))
    {
        Some((_, message)) => message.to_owned(),
        None => error.to_owned(),
    }
}

/// What a request did: the tool's answer and the lines the editor's Console tells of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub json: Json,
    pub console: Vec<String>,
}

/// Answers `request` on the project saved in the folder `root`. `project` is that project, as
/// the editor has it live, which tells the checks which scripts objects attach (none when it
/// could not be read). `kept` holds what the session already kept of the scripts it wrote (see
/// [`Request::Write`]): one set per session. A path is taken in the case the disk has, so
/// `pista/porta.luau` reads, checks and writes `Pista/porta.luau`, and the answer says so.
pub fn answer(
    root: &Path,
    project: Option<&Project>,
    request: &Request,
    kept: &mut HashSet<PathBuf>,
) -> Result<Answer, String> {
    let quiet = |json| Answer {
        json,
        console: Vec::new(),
    };
    let attached = project.map(script::attached_paths).unwrap_or_default();
    let on_disk = |path: &str| crate::names::disk_case(root, path).unwrap_or_else(|_| path.into());
    match request {
        Request::List => crate::query::scripts_list(project, root).map(quiet),
        Request::Rename { .. } | Request::Delete { .. } => {
            Err("rename e delete vão pelos comandos do projeto (Request::commands)".into())
        }
        Request::Read { path, lines } => read(root, &on_disk(path), *lines).map(quiet),
        Request::Write { path, text } => {
            write(root, project, &on_disk(path), text, None, &attached, kept)
        }
        Request::Edit { path, edits } => {
            edit(root, project, &on_disk(path), edits, &attached, kept)
        }
        Request::Check { path, text } => {
            let path = path.as_deref().map(on_disk);
            check(root, project, path.as_deref(), text.as_deref(), &attached).map(quiet)
        }
        Request::Vscode => {
            let setup = setup_vscode(root)?;
            Ok(Answer {
                json: setup.json(),
                console: setup.console(),
            })
        }
    }
}

/// The text of a script, or its lines `first..=last` (`range`, with `last` past the end read to
/// it), each line after its number in the file and a tab; `lines` is how many the file has.
fn read(root: &Path, path: &str, range: Option<(usize, usize)>) -> Result<Json, String> {
    let text = persistence::read_script(root, path)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| missing(root, path))?;
    let all: Vec<&str> = text.lines().collect();
    let total = all.len();
    let (first, last) = match range {
        None => (1, total),
        Some((first, last)) if first > total => {
            return Err(format!(
                "lines [{first}, {last}] fica fora de {path}, que tem {total} {}",
                if total == 1 { "linha" } else { "linhas" }
            ));
        }
        Some((first, last)) => (first, last.min(total)),
    };
    let numbered: Vec<String> = all[first - 1..last]
        .iter()
        .enumerate()
        .map(|(i, line)| format!("{}\t{line}", first + i))
        .collect();
    let mut answer = json!({"path": path, "lines": total, "text": numbered.join("\n")});
    if range.is_some() {
        answer["range"] = json!([first, last]);
    }
    Ok(answer)
}

/// Changes the script `path` in place with `edits` (see [`Request::Edit`]) and saves it as
/// [`write`] does, while the file still holds the bytes the edits were made from; answers what
/// write answers, with `replaced` (how many places each edit changed) and `changed` (the first
/// and last line of the new text that differ from the old; the last is the first minus one when
/// lines were only taken away).
fn edit(
    root: &Path,
    project: Option<&Project>,
    path: &str,
    edits: &[TextEdit],
    attached: &BTreeSet<String>,
    kept: &mut HashSet<PathBuf>,
) -> Result<Answer, String> {
    let original = match persistence::read_script(root, path) {
        Ok(Some(text)) => text,
        Ok(None) => {
            return Err(format!(
                "{}; o edit só muda um arquivo que existe: crie-o com write",
                missing(root, path)
            ));
        }
        Err(PersistenceError::ScriptNotText(_)) => {
            return Err(format!(
                "O script {path} não é texto UTF-8, e o edit só muda texto: grave o arquivo \
                 inteiro com write"
            ));
        }
        Err(error) => return Err(error.to_string()),
    };
    let (text, replaced) = apply_edits(path, &original, edits)?;
    if text == original {
        return Err(format!(
            "as edições deixam {path} como estava; nada foi gravado"
        ));
    }
    let mut answer = write(
        root,
        project,
        path,
        &text,
        Some(original.as_bytes()),
        attached,
        kept,
    )?;
    answer.json["replaced"] = json!(replaced);
    answer.json["changed"] = json!(changed_range(&original, &text));
    Ok(answer)
}

/// `text` with `edits` applied in order, each to what the ones before it left, and how many
/// places each changed; refused, naming the edit, when an `old` is not there or is there more
/// than once without `replace_all`. Line breaks match either way, and the text's own (the most
/// common one, `\n` on a tie) goes into every `new`.
pub fn apply_edits(
    path: &str,
    text: &str,
    edits: &[TextEdit],
) -> Result<(String, Vec<usize>), String> {
    let crlf = text.matches("\r\n").count();
    let windows = crlf > text.matches('\n').count() - crlf;
    let mut text = text.to_owned();
    let mut replaced = Vec::with_capacity(edits.len());
    for (index, edit) in edits.iter().enumerate() {
        let found = find_all(&text, &unix_breaks(&edit.old));
        match found.len() {
            0 => return Err(not_found(index, path, &edit.old)),
            n if n > 1 && !edit.replace_all => {
                let lines = found_lines(&text, &found);
                let of = match index {
                    0 => "",
                    _ => " do texto que as edições anteriores deixaram",
                };
                return Err(format!(
                    "edits[{index}]: old foi achado {n} vezes em {path} ({lines}{of}); inclua \
                     mais linhas em volta para achar um só, ou use replace_all: true para trocar \
                     todos"
                ));
            }
            _ => {}
        }
        let new = match windows {
            true => unix_breaks(&edit.new).replace('\n', "\r\n"),
            false => unix_breaks(&edit.new),
        };
        let mut changed = String::with_capacity(text.len() + new.len() * found.len());
        let mut from = 0;
        for place in &found {
            changed.push_str(&text[from..place.start]);
            changed.push_str(&new);
            from = place.end;
        }
        changed.push_str(&text[from..]);
        replaced.push(found.len());
        text = changed;
    }
    Ok((text, replaced))
}

/// The places of `old`, its line breaks written as `\n`, in `text`, whose breaks may be `\r\n`
/// (a `\n` of `old` takes a `\r\n` whole): byte ranges of `text`, in order, none overlapping.
fn find_all(text: &str, old: &str) -> Vec<std::ops::Range<usize>> {
    // `text` with its `\r\n` as `\n`, and where each of those `\n` is in it.
    let mut flat = String::with_capacity(text.len());
    let mut joined = Vec::new();
    for (i, part) in text.split("\r\n").enumerate() {
        if i > 0 {
            joined.push(flat.len());
            flat.push('\n');
        }
        flat.push_str(part);
    }
    // A place in `flat` is that place in `text` after the `\r` dropped before it.
    let at = |place: usize| place + joined.partition_point(|&j| j < place);
    flat.match_indices(old)
        .map(|(start, piece)| at(start)..at(start + piece.len()))
        .collect()
}

/// The lines of `text` where the places `found` start, each once, as "linhas 31, 41 e 59".
fn found_lines(text: &str, found: &[std::ops::Range<usize>]) -> String {
    const LISTED: usize = 10;
    let mut lines: Vec<usize> = Vec::new();
    let (mut line, mut from) = (1, 0);
    for place in found {
        line += text[from..place.start].matches('\n').count();
        from = place.start;
        if lines.last() != Some(&line) {
            lines.push(line);
        }
    }
    let mut names: Vec<String> = lines.iter().take(LISTED).map(usize::to_string).collect();
    if lines.len() > LISTED {
        names.push(format!("mais {}", lines.len() - LISTED));
    }
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("linhas {} e {last}", rest.join(", ")),
        _ => format!("linha {}", names.concat()),
    }
}

/// Why the edit `index` found no `old` in `path`, with a hint when `old` starts with the number
/// read puts before each line.
fn not_found(index: usize, path: &str, old: &str) -> String {
    let mut message = format!("edits[{index}]: old não foi achado em {path}");
    if index > 0 {
        message.push_str(" (no texto que as edições anteriores deixaram)");
    }
    let start = old.trim_start_matches([' ', '\t']);
    let digits = start.len() - start.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let numbered = digits > 0 && {
        let after = &start[digits..];
        after.starts_with('\t') || after.starts_with(": ") || after.starts_with(":\t")
    };
    message.push_str(if numbered {
        "; parece que old começa com o número da linha do read: tire o número de cada linha"
    } else {
        "; leia o arquivo de novo e copie o trecho como ele está (espaços e tabulações contam)"
    });
    message
}

/// The first and last line of `new` that differ from `old`, from 1 (the last is the first
/// minus one when lines were only taken away). When only line breaks changed (a final `\n`
/// added or taken away, or a line's `\r\n` in a mixed file), the lines whose break changed.
fn changed_range(old: &str, new: &str) -> [usize; 2] {
    let (lines_old, lines_new): (Vec<&str>, Vec<&str>) =
        (old.lines().collect(), new.lines().collect());
    if lines_old != lines_new {
        return differing(&lines_old, &lines_new);
    }
    // Same lines, other breaks: compare them with their breaks, the same number of pieces.
    let (old, new): (Vec<&str>, Vec<&str>) = (
        old.split_inclusive('\n').collect(),
        new.split_inclusive('\n').collect(),
    );
    differing(&old, &new)
}

/// The first and last item of `new` that differ from `old`, from 1, past what both start and
/// end with.
fn differing(old: &[&str], new: &[&str]) -> [usize; 2] {
    let same_start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - same_start;
    let same_end = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    [same_start + 1, new.len() - same_end]
}

/// Why `path` cannot be read: the tree lacks it or cannot read it; with the script it likely
/// is and the scripts it has.
fn missing(root: &Path, path: &str) -> String {
    let sources = persistence::load_scripts(root).unwrap_or_default();
    if let Some(why) = sources.why_none(path) {
        return format!("O script {path} {why}");
    }
    let files: Vec<&str> = sources.files.keys().map(String::as_str).collect();
    let listed = match files.len() {
        0 => "o projeto não tem scripts".to_owned(),
        n if n > LISTED => format!(
            "scripts: {} e mais {}",
            files[..LISTED].join(", "),
            n - LISTED
        ),
        _ => format!("scripts: {}", files.join(", ")),
    };
    let hint = sources.near(path).map_or_else(String::new, |near| {
        script::loose_marks(path, near).unwrap_or_else(|| format!("; quis dizer {near}?"))
    });
    format!("O script {path} não existe na pasta do projeto{hint}; {listed}")
}

/// Checks a script, a text as that script or every script of the tree as loading checks them
/// (see [`script::check_loading`]; `attached`, the scripts objects attach), with the scripts of
/// the tree for `require`, and the names they give against `project` (see [`script::lint`]).
/// Every script also tells the `.luau` files that cannot be scripts (errors where the game uses
/// them, see [`script::used_scripts`], else warnings) and what the tree warns of (see
/// [`tree_warnings`]).
fn check(
    root: &Path,
    project: Option<&Project>,
    path: Option<&str>,
    text: Option<&str>,
    attached: &BTreeSet<String>,
) -> Result<Json, String> {
    let mut told = (Vec::new(), Vec::new());
    let mut unused = Vec::new();
    let (sources, paths) = match (path, text) {
        (Some(path), Some(text)) => {
            // The file it stands for is not read: it may be what the text comes to fix.
            let mut sources =
                persistence::load_scripts_except(root, path).map_err(|e| e.to_string())?;
            sources
                .files
                .insert(path.to_owned(), ScriptFile::new(text.to_owned()));
            (sources, vec![path.to_owned()])
        }
        (Some(path), None) => {
            let sources = persistence::load_scripts(root).map_err(|e| e.to_string())?;
            if sources.get(path).is_none() {
                return Err(missing(root, path));
            }
            (sources, vec![path.to_owned()])
        }
        _ => {
            let (sources, tree) =
                persistence::load_scripts_in_tree(root).map_err(|e| e.to_string())?;
            // A file that cannot be a script is an error where an object attaches it or a
            // script they run requires it, else a warning.
            let used = script::used_scripts(&sources, attached.iter().cloned());
            for (path, reason) in &sources.unreadable {
                let line = format!("O script {path} {reason}");
                if used.contains(path) {
                    told.0.push(line);
                } else {
                    told.1.push(line);
                }
            }
            told.1.extend(tree_warnings(root, &tree));
            if let Some(project) = project {
                unused = crate::query::unused_scripts(project, &sources);
            }
            let paths = sources.files.keys().cloned().collect();
            (sources, paths)
        }
    };
    let reports = script::check_loading(&sources, paths.iter().map(String::as_str), |path| {
        attached.contains(path)
    });
    let mut errors: Vec<String> = reports
        .iter()
        .filter_map(|report| report.error.as_ref().map(ToString::to_string))
        .collect();
    errors.extend(told.0);
    let mut warnings = warnings(&sources, &reports, project);
    warnings.extend(told.1);
    // Types are luau-lsp's, which only the MCP's process runs: it puts its check in place of
    // types_unavailable, on files and live (see `script_types`); the editor never runs it.
    let mut answer = json!({
        "ok": errors.is_empty(),
        "checked": paths,
        "checker": {"name": "oxy", "version": engine_version()},
        "types_unavailable": true,
    });
    if !errors.is_empty() {
        answer["errors"] = json!(errors);
    }
    if !warnings.is_empty() {
        answer["warnings"] = json!(warnings);
    }
    // No object runs them: the game never does, though the export takes them when they compile.
    if !unused.is_empty() {
        answer["unused"] = json!(unused);
    }
    Ok(answer)
}

/// Writes the script `path` with `text` when it loads (the other scripts of the tree serve its
/// `require`; the file it replaces is not read, so a text fixes a file that is not UTF-8 or is
/// too large), refusing it otherwise with nothing written; its folders are created. The first
/// time the session changes a file that existed before it, the file as it was goes to its copy
/// under `.oxy/agente` (see [`persistence::script_backup_path`]: out of the tree, so never a
/// script) in the same transaction, and again if that copy was deleted; a file the session
/// created keeps none. The first write of a project without this engine's types or the
/// project's alias in `.luaurc` sets VS Code up too. With `expected`, the bytes `text` was made
/// from (see [`edit`]), the file is replaced only while it still holds them.
fn write(
    root: &Path,
    project: Option<&Project>,
    path: &str,
    text: &str,
    expected: Option<&[u8]>,
    attached: &BTreeSet<String>,
    kept: &mut HashSet<PathBuf>,
) -> Result<Answer, String> {
    if text.len() as u64 > script::MAX_BYTES {
        return Err(PersistenceError::ScriptTooLarge(path.to_owned()).to_string());
    }
    let mut sources = persistence::load_scripts_except(root, path).map_err(|e| e.to_string())?;
    sources
        .files
        .insert(path.to_owned(), ScriptFile::new(text.to_owned()));
    let reports = script::check_loading(&sources, [path], |path| attached.contains(path));
    if let Some(error) = &reports[0].error {
        return Err(format!("{error}; nada foi gravado"));
    }
    let base =
        std::fs::canonicalize(root).map_err(|e| format!("Pasta do projeto indisponível: {e}"))?;
    let backup_path = persistence::script_backup_path(path);
    let (file_key, backup_key) = (base.join(path), base.join(&backup_path));
    // A file the session created keeps no copy; one it kept keeps it while the copy is there.
    let created = kept.contains(&file_key);
    let copied = kept.contains(&backup_key) && backup_key.is_file();
    let backup = !created && !copied;
    let previous = match expected {
        None => persistence::write_script(root, path, text, backup),
        Some(expected) => persistence::replace_script(root, path, text, backup, expected).map(Some),
    }
    .map_err(|e| e.to_string())?;
    match &previous {
        Some(_) if backup => kept.insert(backup_key.clone()),
        None => kept.insert(file_key),
        Some(_) => false,
    };
    let lines = text.lines().count();
    let mut answer = json!({
        "path": path,
        "saved": shown(root, path),
        "created": previous.is_none(),
        "lines": lines,
    });
    let mut console = vec![match &previous {
        None => format!(
            "Script {path} criado ({lines} {})",
            if lines == 1 { "linha" } else { "linhas" }
        ),
        Some(old) => {
            let (added, removed) = changed_lines(old, text);
            answer["added"] = json!(added);
            answer["removed"] = json!(removed);
            if added + removed == 0 {
                format!("Script {path} gravado sem mudanças")
            } else {
                format!("Script {path} alterado (+{added} -{removed} linhas)")
            }
        }
    }];
    if kept.contains(&backup_key) {
        answer["previous_version"] = json!(shown(root, &backup_path));
    }
    let mut warnings = warnings(&sources, &reports, project);
    match setup_vscode_when_due(root) {
        Ok(Some(setup)) => {
            answer["vscode"] = setup.json();
            console.extend(setup.console());
        }
        Ok(None) => {}
        Err(error) => warnings.push(error),
    }
    if !warnings.is_empty() {
        answer["warnings"] = json!(warnings);
    }
    Ok(Answer {
        json: answer,
        console,
    })
}

/// What the check warns of in the scripts of `reports`, script by script: what loading found
/// (see [`script::check_loading`]), then the lint of the names they give, against `project` when
/// there is one (see [`script::lint`]); then, with `project`, the attributes those that load
/// declare that the objects attaching them lack or have with another type (see
/// [`script::attribute_gaps`]).
fn warnings(
    sources: &script::ScriptSources,
    reports: &[script::ScriptReport],
    project: Option<&Project>,
) -> Vec<String> {
    let linted = script::lint(
        sources,
        reports
            .iter()
            .filter(|report| report.error.is_none())
            .map(|report| report.path.as_str()),
        project,
    );
    let mut warnings: Vec<String> = reports
        .iter()
        .flat_map(|report| {
            let named = linted.iter().filter(|w| w.path == report.path);
            report.warnings.iter().chain(named).map(ToString::to_string)
        })
        .collect();
    // The attributes these scripts declare that objects attaching them lack, or have with
    // another type.
    if let Some(project) = project {
        let checked: BTreeSet<&str> = reports
            .iter()
            .filter(|report| report.error.is_none())
            .map(|report| report.path.as_str())
            .collect();
        let gaps = script::attribute_gaps(project, sources, |path| checked.contains(path));
        warnings.extend(script::gap_warnings(&gaps));
    }
    warnings
}

/// The file `path` of the project's folder as answers show it, with one kind of slash.
fn shown(root: &Path, path: &str) -> String {
    root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR))
        .display()
        .to_string()
}

/// The lines `new` has that `old` lacks and those `old` has that `new` lacks, each line counted
/// as often as it repeats; a line that only moved counts in neither.
fn changed_lines(old: &str, new: &str) -> (usize, usize) {
    let mut count: HashMap<&str, isize> = HashMap::new();
    for line in old.lines() {
        *count.entry(line).or_default() -= 1;
    }
    for line in new.lines() {
        *count.entry(line).or_default() += 1;
    }
    count.values().fold((0, 0), |(added, removed), n| {
        (
            added + n.max(&0).unsigned_abs(),
            removed + n.min(&0).unsigned_abs(),
        )
    })
}

/// What setting VS Code up wrote and what it left for the person.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VsCode {
    /// The files written, from the project's folder.
    pub written: Vec<String>,
    /// What it left as it was and the person may want to change, in Portuguese.
    pub notes: Vec<String>,
}

impl VsCode {
    /// The tools' answer about it: `{written, notes?}`.
    pub fn json(&self) -> Json {
        let mut answer = json!({"written": self.written});
        if !self.notes.is_empty() {
            answer["notes"] = json!(self.notes);
        }
        answer
    }

    /// The Console's lines about it.
    pub fn console(&self) -> Vec<String> {
        let mut lines = vec![if self.written.is_empty() {
            "Arquivos do VS Code em dia".to_owned()
        } else {
            let written: Vec<&str> = self.written.iter().map(String::as_str).collect();
            format!("Arquivos do VS Code gravados: {}", and_list(&written))
        }];
        lines.extend(self.notes.iter().cloned());
        lines
    }
}

/// `a`, `a e b`, `a, b e c`.
fn and_list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{} e {last}", first.join(", ")),
    }
}

/// The definitions file as written: a line with the engine's version, then [`script::types`].
pub fn types_text() -> String {
    format!(
        "-- Gerado pela OXY Engine {}: os tipos da API dos scripts para o luau-lsp. Não edite: a\n\
         -- OXY grava este arquivo de novo quando a versão da engine muda.\n{}",
        engine_version(),
        script::types()
    )
}

/// Whether the project saved in `root` lacks this engine's types: none yet, another version's
/// or a file someone changed.
pub fn types_outdated(root: &Path) -> bool {
    std::fs::read_to_string(root.join(TYPES_PATH)).map_or(true, |text| text != types_text())
}

/// [`setup_vscode`] when the project saved in `root` lacks this engine's types, or its `.luaurc`
/// lacks the project's alias and OXY can give it (see [`Luaurc`]), as the first write of a
/// script and the first attach_script do, so whoever writes the scripts in VS Code has the
/// API's types and `require("@project/…")` without asking for them; none when they are there.
/// Why it could not, as a warning.
pub fn setup_vscode_when_due(root: &Path) -> Result<Option<VsCode>, String> {
    if !types_outdated(root) && !luaurc(root).due() {
        return Ok(None);
    }
    setup_vscode(root)
        .map(Some)
        .map_err(|error| format!("os arquivos do VS Code não foram gravados: {error}"))
}

/// Writes in the project saved in `root` what VS Code with the luau-lsp extension needs to know
/// the scripts' API (design §6.2): the types (rewritten when they are not this engine's),
/// `.luaurc` with the project's alias (see [`Luaurc`]), and the luau-lsp keys
/// `.vscode/settings.json` lacks, added at its end with the rest of the file as it was. A key it
/// has with another value stays, with a note; a settings file that is not plain JSON (with
/// comments, for one) stays as it was, and the keys go to `.oxy/vscode-settings.json` for the
/// person to copy. The notes also name the configurations of subfolders that give the alias
/// another folder.
pub fn setup_vscode(root: &Path) -> Result<VsCode, String> {
    let mut done = VsCode::default();
    let write = |path: &str, text: &str| -> Result<(), String> {
        let file = persistence::resolve_asset_path(root, path).map_err(|e| e.to_string())?;
        persistence::safe_write(&file, text.as_bytes()).map_err(|e| e.to_string())
    };
    if types_outdated(root) {
        write(TYPES_PATH, &types_text())?;
        done.written.push(TYPES_PATH.into());
    }
    match luaurc(root) {
        Luaurc::Write { text, before } => {
            // The person's file is replaced only while it holds what was read.
            let target =
                persistence::resolve_asset_path(root, LUAURC).map_err(|e| e.to_string())?;
            let file = match before {
                Some(before) => FileWrite {
                    target,
                    bytes: text.into_bytes(),
                    mode: WriteMode::Replace {
                        expected: Some(Expected::Bytes(before.into_bytes().into())),
                    },
                },
                None => FileWrite::create(target, text.into_bytes()),
            };
            persistence::transaction_write(vec![file]).map_err(|e| e.to_string())?;
            done.written.push(LUAURC.into());
        }
        Luaurc::Done => {}
        Luaurc::Kept(note) => done.notes.push(note),
    }
    if let Ok(tree) = crate::project_tree::walk(root) {
        done.notes.extend(nested_aliases(root, &tree));
    }
    let settings = match std::fs::read_to_string(root.join(SETTINGS)) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("Não foi possível ler {SETTINGS}: {error}")),
    };
    match merge_settings(settings.as_deref()) {
        Some((text, notes)) => {
            if let Some(text) = text {
                write(SETTINGS, &text)?;
                done.written.push(SETTINGS.into());
            }
            done.notes.extend(notes);
        }
        None => {
            write(SUGGESTION, &settings_text(&settings_keys()))?;
            done.written.push(SUGGESTION.into());
            done.notes.push(format!(
                "o {SETTINGS} não é JSON puro (tem comentários?) e ficou como estava; junte a \
                 ele as chaves de {SUGGESTION}"
            ));
        }
    }
    Ok(done)
}

/// What the project's `.luaurc` needs for luau-lsp to read `require("@project/…")` as the game
/// does (alias `"project": "./"`, checked with luau-lsp 1.70.1).
enum Luaurc {
    /// The text to write: OXY's when there is none or it is OXY's of before, else the person's
    /// with the alias added and the rest as it was; with the text it replaces.
    Write {
        text: String,
        before: Option<String>,
    },
    /// It has the alias.
    Done,
    /// It stays as it was, with why for the person.
    Kept(String),
}

impl Luaurc {
    fn due(&self) -> bool {
        matches!(self, Self::Write { .. })
    }
}

/// What the `.luaurc` of the project saved in `root` needs.
fn luaurc(root: &Path) -> Luaurc {
    let text = match std::fs::read_to_string(root.join(LUAURC)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Luaurc::Write {
                text: LUAURC_TEXT.into(),
                before: None,
            };
        }
        Err(error) => return Luaurc::Kept(format!("Não foi possível ler o {LUAURC}: {error}")),
    };
    if text == LUAURC_BEFORE {
        return Luaurc::Write {
            text: LUAURC_TEXT.into(),
            before: Some(text),
        };
    }
    let without = format!(
        "sem \"aliases\": {{ \"{PROJECT_ALIAS}\": \"{ALIAS_VALUE}\" }} no {LUAURC}, o VS Code não \
         acha os require(\"@{PROJECT_ALIAS}/…\"); o jogo acha"
    );
    let Ok(map) = serde_json::from_str::<Map<String, Json>>(&text) else {
        return Luaurc::Kept(format!(
            "o {LUAURC} não é JSON puro (tem comentários?) e ficou como estava; {without}"
        ));
    };
    let merged = match map.get("aliases") {
        None => insert_entry(
            &text,
            None,
            &format!("\"aliases\": {{\n        \"{PROJECT_ALIAS}\": \"{ALIAS_VALUE}\"\n    }}"),
        ),
        Some(Json::Object(aliases)) => {
            if let Some((name, value)) = aliases
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(PROJECT_ALIAS))
            {
                if value == ALIAS_VALUE {
                    return Luaurc::Done;
                }
                return Luaurc::Kept(format!(
                    "o {LUAURC} dá ao apelido {name} o valor {value}; o jogo lê \
                     require(\"@{PROJECT_ALIAS}/…\") a partir da pasta do projeto, e o VS Code, a \
                     partir de {value}"
                ));
            }
            insert_entry(
                &text,
                Some("aliases"),
                &format!("\"{PROJECT_ALIAS}\": \"{ALIAS_VALUE}\""),
            )
        }
        Some(_) => None,
    };
    // Written only when it reads back as JSON with the alias.
    match merged.filter(|merged| {
        serde_json::from_str::<Json>(merged)
            .is_ok_and(|read| read["aliases"][PROJECT_ALIAS] == ALIAS_VALUE)
    }) {
        Some(merged) => Luaurc::Write {
            text: merged,
            before: Some(text),
        },
        None => Luaurc::Kept(format!("o {LUAURC} ficou como estava; {without}")),
    }
}

/// `text`, a JSON object, with `entry` added at the end of its top level (`key` none) or of the
/// object its top-level `key` holds, the rest as it was; none when they cannot be found.
fn insert_entry(text: &str, key: Option<&str>, entry: &str) -> Option<String> {
    let (open, close) = object_span(text, key)?;
    let head = text[..close].trim_end();
    let inside = &text[open + 1..head.len()];
    // After the last entry: on a line of its own, indented as that one, when the entries have
    // lines of their own.
    let joined = if inside.trim().is_empty() {
        format!(" {entry}")
    } else if inside.contains('\n') {
        let line = &head[head.rfind('\n').map_or(0, |at| at + 1)..];
        let indent = &line[..line.len() - line.trim_start().len()];
        format!(",\n{indent}{entry}")
    } else {
        format!(", {entry}")
    };
    Some(format!("{head}{joined}{}", &text[head.len()..]))
}

/// Where the object of `key` at the top level of `text` (the top-level object itself, `key`
/// none) opens and closes, as byte offsets of its braces.
fn object_span(text: &str, key: Option<&str>) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut stack: Vec<usize> = Vec::new();
    let mut wanted: Option<usize> = None;
    let mut last_key: Option<String> = None;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let start = i + 1;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                if depth == 1 {
                    last_key = Some(text.get(start..i)?.to_owned());
                }
            }
            b'{' => {
                depth += 1;
                stack.push(i);
                if depth == 2 && key.is_some() && last_key.as_deref() == key {
                    wanted = Some(i);
                }
            }
            b'}' => {
                let open = stack.pop()?;
                if (key.is_none() && depth == 1) || (Some(open) == wanted) {
                    return Some((open, i));
                }
                depth -= 1;
            }
            b',' if depth == 1 => last_key = None,
            _ => {}
        }
        i += 1;
    }
    None
}

/// What the configurations of subfolders the tree found (see [`Tree::configs`]) do to the
/// project's alias: luau-lsp reads the nearest one that has it, the game never reads them.
fn nested_aliases(root: &Path, tree: &Tree) -> Vec<String> {
    tree.configs
        .iter()
        .filter(|path| {
            let Ok(text) = std::fs::read_to_string(root.join(path.as_str())) else {
                return false;
            };
            match serde_json::from_str::<Map<String, Json>>(&text) {
                Ok(map) => map
                    .get("aliases")
                    .and_then(Json::as_object)
                    .is_some_and(|aliases| {
                        aliases
                            .keys()
                            .any(|name| name.eq_ignore_ascii_case(PROJECT_ALIAS))
                    }),
                // A .config.luau, or a .luaurc with comments.
                Err(_) => sets_alias(&text),
            }
        })
        .map(|path| {
            format!(
                "{path} define o apelido {PROJECT_ALIAS}: nos scripts dessa pasta o VS Code lê \
                 require(\"@{PROJECT_ALIAS}/…\") a partir dela, e o jogo, a partir da pasta do \
                 projeto; tire o apelido desse arquivo"
            )
        })
        .collect()
}

/// Whether `text`, a `.config.luau` or a `.luaurc` with comments, gives the project's alias a
/// folder: `aliases` and a key `project` followed by `=` or `:`, in any case, line comments
/// (`--`, `//`) aside.
fn sets_alias(text: &str) -> bool {
    let code = text
        .lines()
        .map(|line| {
            let end = [line.find("--"), line.find("//")]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(line.len());
            &line[..end]
        })
        .collect::<Vec<_>>()
        .join("\n")
        .to_ascii_lowercase();
    code.contains("aliases")
        && code.match_indices(PROJECT_ALIAS).any(|(at, _)| {
            let word = !code[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
            let after = code[at + PROJECT_ALIAS.len()..]
                .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ']'));
            word && after.starts_with(['=', ':'])
        })
}

/// What the tree at `root` warns of about scripts: what its walk left out that someone may count
/// on (see [`Tree::warnings`]) and the configurations of subfolders that change the project's
/// alias for VS Code.
pub fn tree_warnings(root: &Path, tree: &Tree) -> Vec<String> {
    let mut warnings = tree.warnings.clone();
    warnings.extend(nested_aliases(root, tree));
    warnings
}

/// The luau-lsp keys OXY needs (design §6.2, checked in S2): the definitions as a map (since
/// luau-lsp 1.56), the globals the sandbox takes away, and no Roblox flags or sourcemap. The new
/// solver is left as it is: it doubles the time of a check.
fn settings_keys() -> Vec<(&'static str, Json)> {
    vec![
        ("luau-lsp.platform.type", json!("standard")),
        ("luau-lsp.sourcemap.enabled", json!(false)),
        ("luau-lsp.fflags.sync", json!(false)),
        (
            "luau-lsp.types.definitionFiles",
            json!({"@oxy": TYPES_PATH}),
        ),
        ("luau-lsp.types.disabledGlobals", json!(DISABLED_GLOBALS)),
    ]
}

/// A value on one line, with a space after commas and colons.
fn inline(value: &Json) -> String {
    match value {
        Json::Array(items) => format!(
            "[{}]",
            items.iter().map(inline).collect::<Vec<_>>().join(", ")
        ),
        Json::Object(map) => format!(
            "{{ {} }}",
            map.iter()
                .map(|(key, value)| format!("{}: {}", Json::from(key.as_str()), inline(value)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        other => other.to_string(),
    }
}

fn entries(keys: &[(&str, Json)]) -> String {
    keys.iter()
        .map(|(key, value)| format!("    {}: {}", Json::from(*key), inline(value)))
        .collect::<Vec<_>>()
        .join(",\n")
}

/// A settings file holding only `keys`.
fn settings_text(keys: &[(&str, Json)]) -> String {
    format!("{{\n{}\n}}\n", entries(keys))
}

/// `settings`, the text of a settings file (none when there is no file), with the luau-lsp keys
/// it lacks added before its closing brace, and the notes about the keys it has with other
/// values; no text when it lacks none. None when it is not a plain JSON object.
fn merge_settings(settings: Option<&str>) -> Option<(Option<String>, Vec<String>)> {
    let keys = settings_keys();
    let Some(text) = settings else {
        return Some((Some(settings_text(&keys)), Vec::new()));
    };
    let map: Map<String, Json> = serde_json::from_str(text).ok()?;
    let mut lacking = Vec::new();
    let mut notes = Vec::new();
    for (key, value) in keys {
        let Some(has) = map.get(key) else {
            lacking.push((key, value));
            continue;
        };
        if *has == value {
            continue;
        }
        let note = match key {
            "luau-lsp.types.definitionFiles" if has["@oxy"] == value["@oxy"] => continue,
            "luau-lsp.types.definitionFiles" => format!(
                "{key} no {SETTINGS} não tem \"@oxy\": \"{TYPES_PATH}\"; sem isso o luau-lsp não \
                 conhece a API dos scripts"
            ),
            "luau-lsp.types.disabledGlobals" => {
                let listed: Vec<&str> = has
                    .as_array()
                    .map(|names| names.iter().filter_map(Json::as_str).collect())
                    .unwrap_or_default();
                let absent: Vec<&str> = DISABLED_GLOBALS
                    .into_iter()
                    .filter(|name| !listed.contains(name))
                    .collect();
                if absent.is_empty() {
                    continue;
                }
                format!(
                    "{key} no {SETTINGS} não tem {}, que os scripts não têm",
                    and_list(&absent)
                )
            }
            "luau-lsp.fflags.sync" => format!(
                "{key} vale {has} no {SETTINGS}; a OXY usa false, porque com true a extensão baixa \
                 as flags do Roblox e aceita o que a engine recusa"
            ),
            _ => format!("{key} vale {has} no {SETTINGS}; a OXY usa {value}"),
        };
        notes.push(note);
    }
    if lacking.is_empty() {
        return Some((None, notes));
    }
    let end = text.rfind('}')?;
    let head = text[..end].trim_end();
    let comma = if map.is_empty() { "" } else { "," };
    let merged = format!(
        "{head}{comma}\n{}\n}}{}",
        entries(&lacking),
        &text[end + 1..]
    );
    Some((Some(merged), notes))
}

/// The luau-lsp settings a project's VS Code reads, by key, as `setup_vscode` writes them: for
/// a check outside VS Code (`luau-lsp analyze --settings`), which takes flat keys only.
pub fn settings() -> BTreeMap<String, Json> {
    settings_keys()
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_name_their_action_and_take_paths_as_scripts_are_named() {
        let parse = |args: Json| Request::parse(&args);
        assert_eq!(
            parse(json!({"action": "read", "path": r"scripts\porta.luau"})),
            Ok(Request::Read {
                path: "scripts/porta.luau".into(),
                lines: None
            })
        );
        assert_eq!(
            parse(json!({"action": "check"})),
            Ok(Request::Check {
                path: None,
                text: None
            })
        );
        assert_eq!(parse(json!({"action": "vscode"})), Ok(Request::Vscode));
        assert_eq!(parse(json!({"action": "list"})), Ok(Request::List));
        // Renaming and deleting go through the project's commands, by path and kind Script.
        let renamed = parse(json!({"action": "rename", "path": "scripts/porta.luau",
                                   "to": r"Pista\portao.luau"}))
        .unwrap();
        assert_eq!(
            renamed,
            Request::Rename {
                path: "scripts/porta.luau".into(),
                to: "Pista/portao.luau".into()
            }
        );
        let free = |_: &str, _: &str| false;
        let rename_there = json!({"op": "rename_asset", "asset": "scripts/porta.luau",
                                  "name": "portao", "kind": "Script"});
        let move_there = json!({"op": "move", "items": ["scripts/portao.luau"], "to": "Pista",
                                "kind": "Script"});
        assert_eq!(
            renamed.commands(&free),
            Some(Ok(vec![rename_there.clone(), move_there.clone()]))
        );
        // Renamed where the new name is free: in the new folder, once moved, when the old one
        // has it.
        let taken_here = |folder: &str, name: &str| folder == "scripts" && name == "portao.luau";
        assert_eq!(
            renamed.commands(&taken_here),
            Some(Ok(vec![
                json!({"op": "move", "items": ["scripts/porta.luau"], "to": "Pista",
                       "kind": "Script"}),
                json!({"op": "rename_asset", "asset": "Pista/porta.luau", "name": "portao",
                       "kind": "Script"}),
            ]))
        );
        let both = |folder: &str, name: &str| {
            (folder, name) == ("scripts", "portao.luau")
                || (folder, name) == ("Pista", "porta.luau")
        };
        let refused = renamed.commands(&both).unwrap().unwrap_err();
        assert!(
            refused.contains("já existem portao.luau em scripts e porta.luau em Pista"),
            "{refused}"
        );
        let all = |_: &str, _: &str| true;
        let refused = renamed.commands(&all).unwrap().unwrap_err();
        assert_eq!(
            refused,
            "Já existe portao.luau em Pista; escolha outro nome"
        );
        // A folder only in another case is the same folder: renamed there.
        let renamed = parse(json!({"action": "rename", "path": "Pista/a.luau",
                                   "to": "pista/b.luau"}))
        .unwrap();
        assert_eq!(
            renamed.commands(&all),
            Some(Ok(vec![
                json!({"op": "rename_asset", "asset": "Pista/a.luau",
                                "name": "b", "kind": "Script"})
            ]))
        );
        // The answer says where the batch left the file, in the disk's case.
        let mut report = json!({"moved": [{"from": "Pista/a.luau", "to": "Pista/b.luau"}]});
        renamed.add_to(&mut report);
        assert_eq!(report["path"], "Pista/b.luau");
        let moved = parse(json!({"action": "rename", "path": "Pista/a.luau", "to": "a.luau"}));
        assert_eq!(
            moved.unwrap().commands(&all),
            Some(Ok(vec![
                json!({"op": "move", "items": ["Pista/a.luau"], "to": "",
                                "kind": "Script"})
            ]))
        );
        let deleted =
            parse(json!({"action": "delete", "path": "pista/a.luau", "detach": true})).unwrap();
        assert_eq!(
            deleted.commands(&free),
            Some(Ok(vec![
                json!({"op": "delete_asset", "asset": "pista/a.luau",
                                "kind": "Script", "detach": true})
            ]))
        );
        let mut report = json!({});
        deleted.add_to(&mut report);
        assert_eq!(report, json!({"deleted": "pista/a.luau"}));
        let mut report = json!({"trashed": ["Pista/a.luau"]});
        deleted.add_to(&mut report);
        assert_eq!(report["deleted"], "Pista/a.luau");
        assert_eq!(Request::List.commands(&free), None);
        assert_eq!(
            without_command("Comando 0 (move, o 1º do lote): Já existe a.luau em Pista"),
            "Já existe a.luau em Pista"
        );
        for (args, refused) in [
            (
                json!({"action": "ler"}),
                "action inválido: `ler`; use list, read, write",
            ),
            (
                json!({"action": "rename", "path": "a.luau"}),
                "action rename precisa de to",
            ),
            (
                json!({"action": "rename", "path": "a.luau", "to": "a.luau"}),
                "to é o caminho que a.luau já tem",
            ),
            (
                json!({"action": "rename", "path": "Pista/a.luau", "to": "pista/a.luau"}),
                "to só muda maiúsculas e minúsculas das pastas de Pista/a.luau",
            ),
            (
                json!({"action": "rename", "path": "a.luau", "to": ".rascunho/a.luau"}),
                "começa com ponto",
            ),
            (
                json!({"action": "delete", "path": "a.luau", "detach": "sim"}),
                "detach precisa ser true ou false",
            ),
            (json!({"action": "read"}), "action read precisa de path"),
            (
                json!({"action": "write", "path": "scripts/a.luau"}),
                "precisa de text",
            ),
            (
                json!({"action": "write", "path": "../a.luau", "text": ""}),
                "caminho de script",
            ),
            (
                json!({"action": "check", "text": "return {}"}),
                "precisa de path",
            ),
            (
                json!({"action": "read", "path": 3}),
                "path precisa ser um texto",
            ),
        ] {
            let error = parse(args.clone()).unwrap_err();
            assert!(error.contains(refused), "{args}: {error}");
        }
    }

    #[test]
    fn edits_and_line_ranges_are_checked_before_the_file_is_read() {
        let parse = |args: Json| Request::parse(&args);
        assert_eq!(
            parse(json!({"action": "read", "path": "a.luau", "lines": [3, 9]})),
            Ok(Request::Read {
                path: "a.luau".into(),
                lines: Some((3, 9))
            })
        );
        let edit = parse(json!({"action": "edit", "path": r"Pista\a.luau", "edits": [
            {"old": "x = 1", "new": "x = 2"},
            {"old": "y", "new": "", "replace_all": true},
        ]}))
        .unwrap();
        assert_eq!(
            edit,
            Request::Edit {
                path: "Pista/a.luau".into(),
                edits: vec![
                    TextEdit {
                        old: "x = 1".into(),
                        new: "x = 2".into(),
                        replace_all: false
                    },
                    TextEdit {
                        old: "y".into(),
                        new: String::new(),
                        replace_all: true
                    },
                ]
            }
        );
        assert_eq!(edit.written(), Some("Pista/a.luau"));
        let write = parse(json!({"action": "write", "path": "a.luau", "text": ""})).unwrap();
        assert_eq!(write.written(), Some("a.luau"));
        for args in [
            json!({"action": "read", "path": "a.luau"}),
            json!({"action": "vscode"}),
        ] {
            assert_eq!(parse(args).unwrap().written(), None);
        }
        for (args, refused) in [
            (
                json!({"action": "edit", "path": "a.luau"}),
                "action edit precisa de edits, uma lista de {old, new, replace_all?}",
            ),
            (
                json!({"action": "edit", "path": "a.luau", "edits": []}),
                "precisa de edits",
            ),
            (
                json!({"action": "edit", "edits": [{"old": "a", "new": "b"}]}),
                "action edit precisa de path",
            ),
            (
                json!({"action": "edit", "path": "a.luau", "edits": ["a"]}),
                "edits[0] precisa ser {old, new, replace_all?}",
            ),
            (
                json!({"action": "edit", "path": "a.luau",
                       "edits": [{"old": "a", "new": "b"}, {"old": "a"}]}),
                "edits[1]: new precisa ser um texto",
            ),
            (
                json!({"action": "edit", "path": "a.luau", "edits": [{"old": "", "new": "b"}]}),
                "edits[0]: old está vazio",
            ),
            (
                json!({"action": "edit", "path": "a.luau",
                       "edits": [{"old": "a\r\nb", "new": "a\nb"}]}),
                "edits[0]: old e new são iguais",
            ),
            (
                json!({"action": "edit", "path": "a.luau",
                       "edits": [{"old": "a", "new": "b", "replace_all": "sim"}]}),
                "edits[0]: replace_all precisa ser true ou false",
            ),
            (
                json!({"action": "read", "path": "a.luau", "lines": [0, 4]}),
                "lines precisa ser [primeira, última]",
            ),
            (
                json!({"action": "read", "path": "a.luau", "lines": [4]}),
                "lines precisa ser [primeira, última]",
            ),
            (
                json!({"action": "read", "path": "a.luau", "lines": [9, 4]}),
                "a primeira linha (9) vem depois da última (4)",
            ),
        ] {
            let error = parse(args.clone()).unwrap_err();
            assert!(error.contains(refused), "{args}: {error}");
        }
    }

    #[test]
    fn edits_match_either_line_break_and_keep_the_files_own() {
        let one = |old: &str, new: &str| TextEdit {
            old: old.into(),
            new: new.into(),
            replace_all: false,
        };
        // A CRLF file stays CRLF, inside new text too; old written with \n matches it.
        let crlf = "local M = {}\r\nfunction M.a()\r\n    x = 1\r\nend\r\nreturn M\r\n";
        let (text, replaced) = apply_edits(
            "a.luau",
            crlf,
            &[one(
                "function M.a()\n    x = 1\n",
                "function M.a()\n    x = 2\n    y = 3\n",
            )],
        )
        .unwrap();
        assert_eq!(
            text,
            "local M = {}\r\nfunction M.a()\r\n    x = 2\r\n    y = 3\r\nend\r\nreturn M\r\n"
        );
        assert_eq!(replaced, [1]);
        // A match never starts between a \r and its \n.
        let (text, _) = apply_edits("a.luau", "a\r\nb\r\n", &[one("\nb", "\nc")]).unwrap();
        assert_eq!(text, "a\r\nc\r\n");
        // An LF file stays LF, even when new comes with \r\n.
        let (text, _) = apply_edits("a.luau", "a\nb\nc\n", &[one("b\nc", "x\r\ny\r\nz")]).unwrap();
        assert_eq!(text, "a\nx\ny\nz\n");
        assert_eq!(changed_range("a\nb\nc\n", &text), [2, 4]);
        assert_eq!(changed_range("a\nb\nc\nd\n", "a\nd\n"), [2, 1]);
        assert_eq!(changed_range("a\nb\n", "a\nc\n"), [2, 2]);
        assert_eq!(changed_range("a\nb", "a"), [2, 1]);
        // Only a break changed: the lines whose break it was.
        assert_eq!(changed_range("a\nb", "a\nb\n"), [2, 2]);
        assert_eq!(changed_range("a\nb\n", "a\nb"), [2, 2]);
        assert_eq!(changed_range("a\r\nb\nc\n", "a\nb\nc\n"), [1, 1]);
        let before = "local M = {}\nreturn M";
        let (text, _) = apply_edits("a.luau", before, &[one("return M", "return M\n")]).unwrap();
        assert_eq!(text, "local M = {}\nreturn M\n");
        assert_eq!(changed_range(before, &text), [2, 2]);
        // Mixed files: new text takes the most common break, a tie goes to \n, and untouched
        // lines keep theirs.
        let (text, _) = apply_edits("a.luau", "a\r\nb\nc\nd\n", &[one("c", "x\ny")]).unwrap();
        assert_eq!(text, "a\r\nb\nx\ny\nd\n");
        let (text, _) = apply_edits("a.luau", "a\r\nb\r\nc\n", &[one("c", "x\ny")]).unwrap();
        assert_eq!(text, "a\r\nb\r\nx\r\ny\n");
        let (text, _) = apply_edits("a.luau", "a\r\nb\n", &[one("b", "x\ny")]).unwrap();
        assert_eq!(text, "a\r\nx\ny\n");
    }

    #[test]
    fn changed_lines_count_what_came_and_what_went() {
        assert_eq!(changed_lines("a\nb\nc\n", "a\nb\nc\n"), (0, 0));
        assert_eq!(changed_lines("a\nb\nc\n", "a\nx\nc\ny\n"), (2, 1));
        assert_eq!(changed_lines("a\nb\n", "b\na\n"), (0, 0));
        assert_eq!(changed_lines("", "a\na\n"), (2, 0));
    }

    #[test]
    fn settings_get_only_the_keys_they_lack_and_keep_the_rest_as_it_was() {
        // No file: the keys alone, as VS Code writes settings.
        let (text, notes) = merge_settings(None).unwrap();
        let text = text.unwrap();
        assert!(notes.is_empty());
        let written: Map<String, Json> = serde_json::from_str(&text).unwrap();
        assert_eq!(written["luau-lsp.fflags.sync"], false);
        assert_eq!(
            written["luau-lsp.types.definitionFiles"],
            json!({"@oxy": ".oxy/tipos/oxy.d.luau"})
        );
        assert_eq!(
            written["luau-lsp.types.disabledGlobals"]
                .as_array()
                .unwrap()
                .len(),
            10
        );
        assert!(written.get("luau-lsp.types.enableNewSolver").is_none());
        // All there already: nothing to write.
        assert_eq!(merge_settings(Some(&text)), Some((None, Vec::new())));
        // The person's file: their keys and their order stay, ours come at the end.
        let theirs = "{\n  \"editor.fontSize\": 15,\n  \"luau-lsp.fflags.sync\": true,\n  \
                      \"luau-lsp.types.definitionFiles\": {\"@roblox\": \"x.d.luau\"}\n}\n";
        let (merged, notes) = merge_settings(Some(theirs)).unwrap();
        let merged = merged.unwrap();
        assert!(
            merged.starts_with(
                "{\n  \"editor.fontSize\": 15,\n  \"luau-lsp.fflags.sync\": true,\n  \
                 \"luau-lsp.types.definitionFiles\": {\"@roblox\": \"x.d.luau\"},\n    \
                 \"luau-lsp.platform.type\": \"standard\""
            ),
            "{merged}"
        );
        assert!(
            merged.ends_with("\"setfenv\", \"gcinfo\", \"newproxy\"]\n}\n"),
            "{merged}"
        );
        let read: Map<String, Json> = serde_json::from_str(&merged).unwrap();
        assert_eq!(read["luau-lsp.fflags.sync"], true, "never changed");
        assert_eq!(read.len(), 6);
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(
            notes[0].starts_with("luau-lsp.fflags.sync vale true"),
            "{notes:?}"
        );
        assert!(notes[1].contains("não tem \"@oxy\""), "{notes:?}");
        // An empty object takes them without a comma.
        let (merged, _) = merge_settings(Some("{}")).unwrap();
        let read: Map<String, Json> = serde_json::from_str(&merged.unwrap()).unwrap();
        assert_eq!(read.len(), 5);
        // A list of globals that already has ours, among others, and the definitions with
        // another entry beside @oxy are fine as they are.
        let mut globals: Vec<&str> = DISABLED_GLOBALS.to_vec();
        globals.push("print");
        let mut fine = settings();
        fine.insert("luau-lsp.types.disabledGlobals".into(), json!(globals));
        fine.insert(
            "luau-lsp.types.definitionFiles".into(),
            json!({"@oxy": TYPES_PATH, "@outro": "y.d.luau"}),
        );
        let fine = serde_json::to_string_pretty(&fine).unwrap();
        assert_eq!(merge_settings(Some(&fine)), Some((None, Vec::new())));
        // Comments are not plain JSON: the file stays as it was.
        assert_eq!(merge_settings(Some("{\n  // fonte\n  \"a\": 1\n}\n")), None);
        assert_eq!(merge_settings(Some("[1, 2]")), None);
    }

    #[test]
    fn the_types_say_which_engine_wrote_them() {
        let text = types_text();
        assert!(
            text.starts_with(&format!("-- Gerado pela OXY Engine {}", engine_version())),
            "{}",
            &text[..120]
        );
        assert!(text.ends_with(script::types()));
    }

    #[test]
    fn a_configuration_sets_the_alias_only_with_a_key_of_its_name() {
        for text in [
            "return { aliases = { project = './Menu' } }",
            "return {\n  aliases = {\n    [\"Project\"] = \"./Menu\",\n  },\n}",
            "{\n  // meu\n  \"aliases\": { \"project\": \"./Menu\" }\n}",
        ] {
            assert!(sets_alias(text), "{text}");
        }
        for text in [
            "-- project settings\nreturn { aliases = { comum = './Comum' } }",
            "{\n  // the project's own\n  \"aliases\": { \"comum\": \"./Comum\" }\n}",
            "return { aliases = { myproject = './x', project_b = './y' } }",
            "return { languageMode = 'strict' } -- project = './x'",
            "return { project = './x' }",
        ] {
            assert!(!sets_alias(text), "{text}");
        }
    }
}
