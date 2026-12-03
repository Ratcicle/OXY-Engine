//! What stops a script, as the person reads it: the file and line it points at and the message
//! in Portuguese. The most common Luau messages are translated at the boundary and the rest
//! pass as they come; no message carries the address of a Luau value.
use crate::runtime::ScriptLocation;
use std::fmt;

/// How far an error reaches (decision Q4 of 0.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptErrorKind {
    /// A refusal at load time or an error in a call: only that load or that call stops.
    Error,
    /// A limit of work or memory went past: the script stops on that object.
    Limit,
    /// The engine failed in a function scripts call; only that call stops.
    Engine,
}

/// One level of the stack an error went through: a function of the project's scripts and the
/// line it was running. Levels of the engine's own functions (`[C]`: the API, the standard
/// library, `error`) are left out: the message already names the function that refused, and
/// nothing there opens in the editor. Scripts compile with optimization level 2, so a local
/// function the compiler inlined has no level of its own: its lines show in its caller's.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct StackFrame {
    /// The script file, as `Pista/porta.luau`.
    pub path: String,
    /// The line it was running, from 1; 0 when Luau did not say.
    pub line: u32,
    /// The function's name as Luau knows it (`on_click`, `abrir`); none for a function without
    /// one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function: Option<String>,
}

impl StackFrame {
    fn location(&self) -> Option<(String, u32)> {
        (self.line > 0).then(|| (self.path.clone(), self.line))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptError {
    /// The script file the error points at, as `Pista/porta.luau`.
    pub path: String,
    /// Its line, from 1; 0 when only the file is known.
    pub line: u32,
    /// One line in Portuguese, without the file and the line.
    pub message: String,
    pub kind: ScriptErrorKind,
    /// The project's levels the error went through, innermost first (see [`StackFrame`]).
    ///
    /// Empty for the kinds that have no stack: the VM's memory limit (mlua's handler returns
    /// before writing one, and the host turns it into a limit), a refusal of the object's
    /// memory when the call writes it back, a panic of the engine, a function the module
    /// lacks, a coroutine left suspended, and what stops a script at load time (syntax,
    /// top-level locals, a missing file, a circular `require`). The limits of work, of
    /// operations and of timers carry the stack where the limit was met (read with
    /// `host::stack`); those of messages and of the object's memory carry their line, and a
    /// stack only when the script's next API call is what places them.
    pub stack: Vec<StackFrame>,
    /// The text the error came with, before `message` translated it: Luau's own, in English,
    /// or the refusal an API function raised; without the place it starts with and without
    /// the addresses of values (`table: 0x…` reads `table`). None for what the engine writes
    /// itself (limits, load refusals).
    pub original: Option<String>,
}

impl ScriptError {
    pub(crate) fn new(path: &str, line: u32, message: impl Into<String>) -> Self {
        Self {
            path: path.to_owned(),
            line,
            message: message.into(),
            kind: ScriptErrorKind::Error,
            stack: Vec::new(),
            original: None,
        }
    }
    pub(crate) fn with_kind(mut self, kind: ScriptErrorKind) -> Self {
        self.kind = kind;
        self
    }
    /// The line the Console and agents open; none when only the file is known.
    pub fn location(&self) -> Option<ScriptLocation> {
        (self.line > 0).then(|| ScriptLocation {
            path: self.path.clone(),
            line: self.line,
        })
    }
    /// Whether the error stops the script on the object that ran it.
    pub fn stops_script(&self) -> bool {
        self.kind == ScriptErrorKind::Limit
    }
}

impl fmt::Display for ScriptError {
    /// `scripts/porta.luau:12: message`, or `scripts/porta.luau: message` without a line.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(f, "{}:{}: {}", self.path, self.line, self.message)
        } else {
            write!(f, "{}: {}", self.path, self.message)
        }
    }
}

/// An error that reached the engine from Luau, placed at the script line it names (or that its
/// traceback names), else at `path:line`.
pub(crate) fn describe(error: &mlua::Error, path: &str, line: u32) -> ScriptError {
    let told = message_of(error);
    let (path, line) = told.place.unwrap_or_else(|| (path.to_owned(), line));
    ScriptError {
        path,
        line,
        message: told.message,
        kind: ScriptErrorKind::Error,
        stack: told.stack,
        original: Some(told.original),
    }
}

type Place = Option<(String, u32)>;

/// What an mlua error says: the script line it names, the stack it went through, its own text
/// (without addresses) and that text in Portuguese.
struct Told {
    place: Place,
    stack: Vec<StackFrame>,
    original: String,
    message: String,
}

fn message_of(error: &mlua::Error) -> Told {
    match error {
        // An API function's refusal, or an error of Luau inside something a Rust function
        // called (a module's top run by `require`): the cause's own stack, when it has one, was
        // written from deeper in the same thread and holds the levels of this one too.
        mlua::Error::CallbackError { cause, traceback } => {
            let mut told = message_of(cause);
            let stack = stack_of(traceback);
            if told.place.is_none() {
                told.place = stack.iter().find_map(StackFrame::location);
            }
            if told.stack.is_empty() {
                told.stack = stack;
            }
            told
        }
        mlua::Error::WithContext { cause, .. } => message_of(cause),
        mlua::Error::RuntimeError(text) => from_text(text),
        mlua::Error::SyntaxError { message, .. } => from_text(message),
        mlua::Error::MemoryError(text) => Told {
            place: None,
            stack: Vec::new(),
            original: first_line(text),
            message: "faltou memória para os scripts".into(),
        },
        mlua::Error::BadArgument { to, pos, cause, .. } => {
            let told = message_of(cause);
            let function = to.as_deref().unwrap_or("?");
            Told {
                original: format!("bad argument #{pos} to '{function}': {}", told.original),
                message: format!(
                    "argumento #{pos} de '{function}' inválido ({})",
                    told.message
                ),
                ..told
            }
        }
        mlua::Error::FromLuaConversionError { from, to, .. } => Told {
            place: None,
            stack: Vec::new(),
            original: first_line(&error.to_string()),
            message: format!("esperava {}, recebeu {}", type_word(to), type_word(from)),
        },
        other => from_text(&other.to_string()),
    }
}

/// The first line of `text`, without addresses, in English.
fn first_line(text: &str) -> String {
    without_addresses(text.lines().next().unwrap_or_default(), false)
}

/// A Luau error text: its first line, without the location it starts with (kept apart) and
/// translated; the location may also come from the traceback below it, which gives the stack.
fn from_text(text: &str) -> Told {
    let first = text.lines().next().unwrap_or_default();
    let (place, rest) = match split_place(first) {
        Some((path, line, rest)) => (Some((path, line)), rest),
        None => (None, first),
    };
    let stack = stack_of(text);
    Told {
        place: place.or_else(|| stack.iter().find_map(StackFrame::location)),
        stack,
        original: without_addresses(rest, false),
        message: translate(&scrub(rest)),
    }
}

/// `Pista/x.luau:12: rest` → the file, the line and the rest.
fn split_place(text: &str) -> Option<(String, u32, &str)> {
    let (path, line, after) = place_at(text)?;
    let rest = after.strip_prefix(':')?;
    Some((path, line, rest.strip_prefix(' ').unwrap_or(rest)))
}

/// A script file and line at the start of `text` (`Pista/Fase ação/x.luau:12`), with what
/// follows: a script's path, which never holds `:`, up to the first one.
fn place_at(text: &str) -> Option<(String, u32, &str)> {
    let end = text.find(':')?;
    let path = &text[..end];
    if !looks_like_script(path) {
        return None;
    }
    let after = &text[end + 1..];
    let digits = after.bytes().take_while(u8::is_ascii_digit).count();
    let line = after[..digits].parse().ok().filter(|&line| line > 0)?;
    Some((text[..end].to_owned(), line, &after[digits..]))
}

/// Whether `path` reads as a project script's path: `.luau` after a name, and none of the
/// shapes Luau gives the engine's chunks (`[C]`, `=name`, `[string "…"]`) or a path it cut
/// short (`...tail.luau`).
fn looks_like_script(path: &str) -> bool {
    path.strip_suffix(".luau").is_some_and(|stem| {
        !stem.is_empty()
            && !stem.ends_with('/')
            && !path.starts_with(['[', '=', ' '])
            && !path.starts_with("...")
    })
}

/// The project's levels of a traceback, innermost first, as mlua writes it (Lua 5.3's
/// `luaL_traceback`, ported in mlua-sys's Luau `compat.rs`): a `stack traceback:` line, then
/// one line per level,
///
/// ```text
/// \t<short_src>:<line>: in function 'name'
/// \t<short_src>:<line>: in function <short_src:linedefined>
/// \t<short_src>: in ?
/// \t...\t(skipping N levels)
/// ```
///
/// with no `<line>:` when the level has no current line (a C function), `function <…>` for a
/// Luau function without a name and `?` for a C one. A script's chunk is named `@<path>`, so
/// its `short_src` is the script's path; the other levels are left out. The traceback of
/// an error Luau raised follows the message (which may hold lines of its own), and that of an
/// API function's refusal stands alone: the last `stack traceback:` that starts a line counts.
fn stack_of(text: &str) -> Vec<StackFrame> {
    let Some((at, _)) = text
        .match_indices("stack traceback:")
        .filter(|(at, _)| *at == 0 || text[..*at].ends_with('\n'))
        .last()
    else {
        return Vec::new();
    };
    text[at..].lines().skip(1).filter_map(frame).collect()
}

/// One line of a traceback, when it names a level of a project script.
fn frame(line: &str) -> Option<StackFrame> {
    let line = line.strip_prefix('\t')?;
    let (path, rest) = line.split_once(':')?;
    if !looks_like_script(path) {
        return None;
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (number, rest) = match digits {
        0 => (0, rest),
        _ => (
            rest[..digits].parse().ok()?,
            rest[digits..].strip_prefix(':')?,
        ),
    };
    let what = rest.strip_prefix(" in ")?;
    let function = what
        .strip_prefix("function '")
        .and_then(|name| name.strip_suffix('\''))
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    Some(StackFrame {
        path: path.to_owned(),
        line: number,
        function,
    })
}

/// Luau writes values that have no `__tostring` as `table: 0x0000…`: the address goes, the kind
/// stays, in Portuguese when it is one of Luau's.
pub(crate) fn scrub(text: &str) -> String {
    without_addresses(text, true)
}

/// `text` without the addresses of values, each kind said in Portuguese or as Luau wrote it.
fn without_addresses(text: &str, portuguese: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(": ") {
        let after = &rest[at + 2..];
        let prefixed = after.starts_with("0x");
        let number = if prefixed { &after[2..] } else { after };
        let digits = number.bytes().take_while(u8::is_ascii_hexdigit).count();
        let before = &rest[..at];
        let word = before
            .bytes()
            .rev()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        let kind = &before[before.len() - word..];
        // `%p` writes `0x…` on some systems and the bare digits on Windows (`table:
        // 000001F2A3B4C5D6`): those count only after one of Luau's kinds, as a whole word.
        let address = word > 0
            && if prefixed {
                digits > 0
            } else {
                digits >= 8
                    && LUAU_KINDS.contains(&kind)
                    && !number[digits..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
            };
        if !address {
            out.push_str(&rest[..at + 2]);
            rest = after;
            continue;
        }
        out.push_str(&before[..before.len() - word]);
        out.push_str(match kind {
            "table" if portuguese => "tabela",
            "function" if portuguese => "função",
            "thread" if portuguese => "corrotina",
            other => other,
        });
        rest = &number[digits..];
    }
    out.push_str(rest);
    out
}

/// The kinds Luau writes with an address when a value has no `__tostring`.
const LUAU_KINDS: [&str; 5] = ["table", "function", "thread", "userdata", "buffer"];

/// A Luau type name in Portuguese.
fn type_word(name: &str) -> String {
    match name {
        "boolean" => "booleano",
        "number" => "número",
        "string" => "texto",
        "table" => "tabela",
        "function" => "função",
        "thread" => "corrotina",
        "vector" => "vetor",
        other => other,
    }
    .to_owned()
}

/// "um valor nil", "uma tabela", "um número"…
fn a_value(name: &str) -> String {
    match name {
        "nil" => "um valor nil".into(),
        "table" | "function" | "thread" => format!("uma {}", type_word(name)),
        other => format!("um {}", type_word(other)),
    }
}

/// What follows an error of walking or copying an object, its attributes or its memory.
const OBJECT_HINT: &str = "; objetos, self.attr e self.state não se percorrem nem se copiam: \
                           guarde uma lista num campo de self.state (veja “Memória do script” no \
                           Guia)";

/// The Luau runtime messages scripts meet most, in Portuguese; others pass as they come.
fn translate(text: &str) -> String {
    let quoted = |text: &str| {
        text.strip_prefix('\'')
            .and_then(|t| t.strip_suffix('\''))
            .map(str::to_owned)
    };
    if let Some(rest) = text.strip_prefix("attempt to index ")
        && let Some((what, key)) = rest.split_once(" with ")
    {
        return match quoted(key) {
            Some(name) => format!("tentou ler '{name}' de {}", a_value(what)),
            None => format!(
                "tentou ler um índice do tipo {} de {}",
                type_word(key),
                a_value(what)
            ),
        };
    }
    if let Some(rest) = text.strip_prefix("attempt to call missing method ")
        && let Some((method, what)) = rest.split_once(" of ")
    {
        return format!(
            "tentou chamar o método {method}, que {} não tem",
            a_value(what)
        );
    }
    if let Some(rest) = text.strip_prefix("attempt to call a ")
        && let Some(what) = rest.strip_suffix(" value")
    {
        return format!("tentou chamar {}", a_value(what));
    }
    if let Some(rest) = text.strip_prefix("attempt to iterate over a ")
        && let Some(what) = rest.strip_suffix(" value")
    {
        let hint = if what == "Object" { OBJECT_HINT } else { "" };
        return format!("tentou percorrer {} num for{hint}", a_value(what));
    }
    if let Some(rest) = text.strip_prefix("attempt to perform arithmetic (")
        && let Some((operation, values)) = rest.split_once(") on ")
    {
        return match values.split_once(" and ") {
            Some((a, b)) => format!(
                "tentou fazer uma conta ({operation}) com {} e {}",
                a_value(a),
                a_value(b)
            ),
            None => format!(
                "tentou fazer uma conta ({operation}) com {}",
                a_value(values)
            ),
        };
    }
    if let Some(rest) = text.strip_prefix("attempt to compare ") {
        let parts: Vec<&str> = rest.split(' ').collect();
        if let [a, operator, b] = parts.as_slice() {
            return format!("tentou comparar {} {operator} {}", a_value(a), a_value(b));
        }
    }
    if let Some(rest) = text.strip_prefix("attempt to concatenate ")
        && let Some((a, b)) = rest.split_once(" with ")
    {
        return format!("tentou juntar {} com {} (..)", a_value(a), a_value(b));
    }
    if let Some(rest) = text.strip_prefix("invalid argument #")
        && let Some((number, rest)) = rest.split_once(" to ")
        && let Some((function, reason)) = rest.split_once(" (")
    {
        let reason = reason.strip_suffix(')').unwrap_or(reason);
        return match reason.split_once(" expected, got ") {
            Some((expected, got)) => format!(
                "argumento #{number} de {function} inválido: esperava {}, recebeu {}{}",
                type_word(expected),
                type_word(got),
                if got == "Object" { OBJECT_HINT } else { "" }
            ),
            None => format!("argumento #{number} de {function} inválido ({reason})"),
        };
    }
    if let Some(rest) = text.strip_prefix("missing argument #")
        && let Some((number, rest)) = rest.split_once(" to ")
        && let Some((function, expected)) = rest.split_once(" (")
    {
        let expected = expected.strip_suffix(" expected)").unwrap_or(expected);
        return format!(
            "falta o argumento #{number} de {function} ({})",
            type_word(expected)
        );
    }
    match text {
        "attempt to modify a readonly table" => {
            "tentou alterar uma tabela travada (o módulo e o que ele alcança são só leitura)".into()
        }
        "stack overflow" | "C stack overflow" => {
            "a pilha de chamadas estourou (uma função que chama a si mesma sem parar?)".into()
        }
        "table index is nil" => "tentou usar nil como índice de tabela".into(),
        "table index is NaN" => "tentou usar NaN como índice de tabela".into(),
        "cannot resume dead coroutine" => "a corrotina já terminou".into(),
        other => other.to_owned(),
    }
}

/// The name in `candidates` closest to `name`, when it is close enough to be a typo.
pub(crate) fn closest<'a>(
    name: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let limit = (name.chars().count() / 3).clamp(1, 3);
    candidates
        .into_iter()
        .map(|candidate| (distance(name, candidate), candidate))
        .filter(|&(d, _)| d <= limit)
        .min()
        .map(|(_, candidate)| candidate)
}

/// The first `count` of `candidates`, the closest to `name` first (ignoring case), for a
/// refusal that lists a few names to choose from.
pub(crate) fn by_closeness<'a>(
    name: &str,
    candidates: impl IntoIterator<Item = &'a str>,
    count: usize,
) -> Vec<&'a str> {
    let name = name.trim().to_lowercase();
    let mut sorted: Vec<(usize, &str)> = candidates
        .into_iter()
        .map(|candidate| (distance(&name, &candidate.to_lowercase()), candidate))
        .collect();
    sorted.sort();
    sorted.into_iter().take(count).map(|(_, c)| c).collect()
}

/// Edit distance with swaps of neighbours (optimal string alignment).
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut rows = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (rows[i - 1][j] + 1)
                .min(rows[i][j - 1] + 1)
                .min(rows[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luau_messages_read_in_portuguese_without_addresses() {
        for (luau, ours) in [
            (
                "attempt to index nil with 'abrir'",
                "tentou ler 'abrir' de um valor nil",
            ),
            (
                "attempt to index number with number",
                "tentou ler um índice do tipo número de um número",
            ),
            ("attempt to call a nil value", "tentou chamar um valor nil"),
            (
                "attempt to call missing method 'mover' of table",
                "tentou chamar o método 'mover', que uma tabela não tem",
            ),
            (
                "attempt to perform arithmetic (add) on nil and number",
                "tentou fazer uma conta (add) com um valor nil e um número",
            ),
            (
                "attempt to compare nil < number",
                "tentou comparar um valor nil < um número",
            ),
            (
                "attempt to concatenate string with table",
                "tentou juntar um texto com uma tabela (..)",
            ),
            (
                "attempt to iterate over a table value",
                "tentou percorrer uma tabela num for",
            ),
            (
                "invalid argument #1 to 'floor' (number expected, got string)",
                "argumento #1 de 'floor' inválido: esperava número, recebeu texto",
            ),
            (
                "missing argument #2 to 'clamp' (number expected)",
                "falta o argumento #2 de 'clamp' (número)",
            ),
            (
                "attempt to modify a readonly table",
                "tentou alterar uma tabela travada (o módulo e o que ele alcança são só leitura)",
            ),
            ("algo novo do Luau", "algo novo do Luau"),
        ] {
            assert_eq!(translate(luau), ours);
        }
        // Walking or copying an object points to where lists live.
        assert_eq!(
            translate("attempt to iterate over a Object value"),
            format!("tentou percorrer um Object num for{OBJECT_HINT}")
        );
        assert_eq!(
            translate("invalid argument #1 to 'pairs' (table expected, got Object)"),
            format!(
                "argumento #1 de 'pairs' inválido: esperava tabela, recebeu Object{OBJECT_HINT}"
            )
        );
        assert_eq!(
            scrub("table: 0x000001f2a3b4c5d6 e function: 0xABC, thread: 0x1 · Foo: 0x2 · x: 0x"),
            "tabela e função, corrotina · Foo · x: 0x"
        );
    }

    /// An API function's refusal as mlua hands it over: `cause` with the callback's traceback.
    // mlua's own variant holds an `Arc` of its error, which is neither Send nor Sync here.
    #[allow(clippy::arc_with_non_send_sync)]
    fn callback(traceback: &str, cause: &str) -> mlua::Error {
        mlua::Error::CallbackError {
            traceback: traceback.into(),
            cause: std::sync::Arc::new(mlua::Error::RuntimeError(cause.into())),
        }
    }

    fn level(path: &str, line: u32, function: Option<&str>) -> StackFrame {
        StackFrame {
            path: path.into(),
            line,
            function: function.map(str::to_owned),
        }
    }

    // The texts below are written as mlua 0.12 / mlua-sys 0.13 write them (`compat.rs`'s
    // `luaL_traceback`); `scripts_error_stack` checks the same on a real VM.
    #[test]
    fn errors_keep_the_line_they_name_or_the_traceback_names() {
        // An error Luau raised: the message, then the traceback the pcall handler appends.
        let error = mlua::Error::RuntimeError(
            "scripts/porta.luau:12: attempt to index nil with 'abrir'\nstack traceback:\n\
             \t[C]: in ?\n\
             \tscripts/porta.luau:12: in function 'abrir'\n\
             \tscripts/porta.luau:4: in function <scripts/porta.luau:3>"
                .into(),
        );
        let e = describe(&error, "scripts/outro.luau", 3);
        assert_eq!(
            e.to_string(),
            "scripts/porta.luau:12: tentou ler 'abrir' de um valor nil"
        );
        assert_eq!(
            e.location(),
            Some(ScriptLocation {
                path: "scripts/porta.luau".into(),
                line: 12
            })
        );
        assert_eq!(
            e.stack,
            [
                level("scripts/porta.luau", 12, Some("abrir")),
                level("scripts/porta.luau", 4, None)
            ]
        );
        assert_eq!(
            e.original.as_deref(),
            Some("attempt to index nil with 'abrir'")
        );
        // A message without a place: the first script level of the stack places it; the
        // original keeps Luau's word for the value, without its address.
        let error = mlua::Error::RuntimeError(
            "table: 0x00000123\nstack traceback:\n\t[C]: in function 'error'\n\
             \tscripts/a/b.luau:7: in function 'f'"
                .into(),
        );
        let e = describe(&error, "scripts/x.luau", 1);
        assert_eq!(e.to_string(), "scripts/a/b.luau:7: tabela");
        assert_eq!(e.original.as_deref(), Some("table"));
        // An API function's refusal: the traceback stands apart, from the caller's level, and
        // may skip levels of a deep stack.
        let error = callback(
            "stack traceback:\n\tPista/x.luau:4: in function 'abrir'\n\
             \t...\t(skipping 3 levels)\n\tPista/y.luau: in ?\n\
             \tPista/y.luau:9: in function <Pista/y.luau:8>",
            "Pista/x.luau:4: a porta não existe",
        );
        let e = describe(&error, "Pista/z.luau", 1);
        assert_eq!(e.to_string(), "Pista/x.luau:4: a porta não existe");
        assert_eq!(e.original.as_deref(), Some("a porta não existe"));
        assert_eq!(
            e.stack,
            [
                level("Pista/x.luau", 4, Some("abrir")),
                level("Pista/y.luau", 0, None),
                level("Pista/y.luau", 9, None)
            ]
        );
        // One without a place in its text is placed by its traceback.
        let error = callback(
            "stack traceback:\n\t[C]: in ?\n\tPista/x.luau:6: in function 'f'",
            "recusado",
        );
        assert_eq!(
            describe(&error, "Pista/z.luau", 1).to_string(),
            "Pista/x.luau:6: recusado"
        );
        let error = mlua::Error::RuntimeError("sem lugar".into());
        let e = describe(&error, "scripts/x.luau", 0);
        assert_eq!(
            (e.to_string(), e.location()),
            ("scripts/x.luau: sem lugar".into(), None)
        );
        assert!(e.stack.is_empty());
        // A message of many lines, one of them like a traceback's header: only the last header
        // that starts a line counts.
        let error = mlua::Error::RuntimeError(
            "Pista/x.luau:2: veja stack traceback:\n\tPista/falso.luau:1: in ?\n\
             stack traceback:\n\tPista/x.luau:2: in function 'g'"
                .into(),
        );
        assert_eq!(
            describe(&error, "x.luau", 1).stack,
            [level("Pista/x.luau", 2, Some("g"))]
        );
        // A script in any folder of the project, the root too, spaces and accents in its path.
        for path in [
            "Pista/Fase ação/porta.luau",
            "porta.luau",
            "Pista/Checkpoints/a.b.luau",
        ] {
            let error = mlua::Error::RuntimeError(format!(
                "{path}:12: attempt to call a nil value\nstack traceback:\n\
                 \t{path}:12: in function 'f'"
            ));
            let e = describe(&error, "scripts/x.luau", 3);
            assert_eq!(
                e.to_string(),
                format!("{path}:12: tentou chamar um valor nil")
            );
            assert_eq!(e.stack, [level(path, 12, Some("f"))]);
            let error = mlua::Error::RuntimeError(format!(
                "tabela\nstack traceback:\n\t[C]: in function 'error'\n\t{path}:5: in function 'f'"
            ));
            assert_eq!(describe(&error, "x.luau", 1).location().unwrap().path, path);
        }
        // Levels of the engine's chunks and paths Luau cut short are not the project's.
        for line in [
            "\t[C]: in function 'error'",
            "\t[string \"porta.luau\"]:3: in ?",
            "\t=sandbox:3: in ?",
            "\t...ito/longo/porta.luau:3: in function 'f'",
            "\tPista/porta.lua:3: in function 'f'",
            "Pista/porta.luau:3: in function 'f'",
        ] {
            assert_eq!(frame(line), None, "{line}");
        }
    }

    #[test]
    fn the_original_keeps_lua_words_without_addresses() {
        assert_eq!(
            without_addresses("attempt to index table: 0x0001 with 'x'", false),
            "attempt to index table with 'x'"
        );
        assert_eq!(
            scrub("attempt to index table: 0x0001 with 'x'"),
            "attempt to index tabela with 'x'"
        );
        // Windows writes `%p` without `0x`: only a long run of digits after one of Luau's kinds.
        assert_eq!(
            without_addresses(
                "table: 0000020b4787dbd0 · function: 000001F2A3B4C5D6",
                false
            ),
            "table · function"
        );
        assert_eq!(
            scrub("table: 0000020b4787dbd0, nível: 12345678, table: abc, table: 0000020b4787dbd0x"),
            "tabela, nível: 12345678, table: abc, table: 0000020b4787dbd0x"
        );
    }

    #[test]
    fn what_only_looks_like_a_place_stays_in_the_message() {
        // What only looks like a place stays in the message.
        for text in [
            "erro: porta.luau:3: x",
            "[string \"porta.luau\"]:3: x",
            ".luau:3: x",
            "Pista/porta.lua:3: x",
            "porta.luau: x",
        ] {
            let error = mlua::Error::RuntimeError(text.into());
            let e = describe(&error, "scripts/x.luau", 2);
            assert_eq!(e.location().unwrap().path, "scripts/x.luau", "{text}");
        }
        assert_eq!(closest("prnt", ["print", "pairs", "type"]), Some("print"));
        assert_eq!(
            closest("has_atribute", ["exists", "has_attribute"]),
            Some("has_attribute")
        );
        assert_eq!(closest("xyz", ["print"]), None);
    }
}
