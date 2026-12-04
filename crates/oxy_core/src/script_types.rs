//! The scripts' types checked by luau-lsp (`luau-lsp analyze`), for the agents' tools: oxy_scripts
//! check, write and edit, and oxy_validate. Only the MCP's process runs it, on files and live
//! (live, it completes the editor's answer; the editor never starts the executable). What it finds
//! never blocks anything and is only for agents, in luau-lsp's English.
//!
//! The process follows what the 0.7.3 type gate measured with luau-lsp 1.70.1:
//! - everything comes on stderr, lines ending in CR LF; `[INFO]` lines are notes; a finding is
//!   `<path>:<line>.<col>-<line>.<col>: <Kind>: <message>`, its further lines without a prefix;
//! - the exit code does not tell findings apart: lint alone gives 0, and 1 covers a type error as
//!   much as a missing file or a broken definitions file, so the lines decide (see [`read_output`]);
//! - a working folder with accents breaks relative arguments, so every argument is absolute and a
//!   finding's path is found by its end, after the mirror's own ASCII folder;
//! - a folder argument walks every `.luau` and `.lua` under it, so the check runs on a mirror in
//!   the temp folder that holds only the scripts the engine loads (no nested `.luaurc`), with the
//!   definitions and the settings outside the folder checked.
use crate::persistence;
use crate::script::ScriptFile;
use crate::script_files;
use serde_json::{Map, Value as Json, json};
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The environment variable naming the luau-lsp executable, in any build.
pub const ENV_VAR: &str = "OXY_LUAU_LSP";
/// The executable's name next to oxy-mcp, where the engine's package puts it.
pub const EXECUTABLE: &str = if cfg!(windows) {
    "luau-lsp.exe"
} else {
    "luau-lsp"
};
/// The version OXY's types and this reader were measured with.
pub const MEASURED_VERSION: &str = "1.70.1";
/// Findings an answer lists, types and lint together; the rest are counted in `truncated`.
pub const MAX_FINDINGS: usize = 100;
/// Characters of a finding kept, its further lines joined.
const MAX_FINDING: usize = 600;
/// How long a check may take before it is stopped: the gate measured under 0.3 s for 9,000
/// lines, and 180 ms for the first run after a pause.
pub const TIMEOUT: Duration = Duration::from_secs(10);
const VERSION_TIMEOUT: Duration = Duration::from_secs(5);
/// The mirror's folder in the temp folder: `oxy-tipos-<id>`, ASCII, so a finding's path is found
/// after it whatever the folders above hold.
const MIRROR_PREFIX: &str = "oxy-tipos-";
/// The mirror's folders: the definitions and the settings, and the scripts.
const SUPPORT_DIR: &str = "apoio";
const PROJECT_DIR: &str = "projeto";

/// Why there is no type check for a project the editor has not saved in a folder yet.
pub const UNSAVED: &str = "the project is not saved in a folder yet, where its scripts are; types \
                           are checked once the person saves it";

/// The luau-lsp executable found, with the version it says (`--version`; `analyze --version` is
/// the subcommand's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checker {
    pub path: PathBuf,
    pub version: Option<String>,
}

impl Checker {
    /// `{name, version, path}`, with a note when the version is not the one OXY's types were
    /// measured with: it still runs.
    pub fn json(&self) -> Json {
        let version = self.version.as_deref().unwrap_or("unknown");
        let mut answer = json!({"name": "luau-lsp", "version": version,
                                "path": self.path.display().to_string()});
        if version != MEASURED_VERSION {
            answer["note"] = json!(format!(
                "OXY's types were measured with luau-lsp {MEASURED_VERSION}; this one may read \
                 them otherwise"
            ));
        }
        answer
    }
}

/// Where luau-lsp is: `env`, the value of [`ENV_VAR`], when set (and refused when it names no
/// file), else [`EXECUTABLE`] in `beside`, the folder of the running executable.
pub fn locate(env: Option<&OsStr>, beside: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(env) = env.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(env);
        return match path.is_file() {
            true => Ok(path),
            false => Err(format!(
                "{ENV_VAR} names {}, which is not a file",
                path.display()
            )),
        };
    }
    let place = beside.map(|folder| folder.join(EXECUTABLE));
    match place {
        Some(path) if path.is_file() => Ok(path),
        _ => Err(format!(
            "luau-lsp was not found: set {ENV_VAR} to its executable or put {EXECUTABLE} next to \
             oxy-mcp{}",
            beside.map_or_else(String::new, |folder| format!(" ({})", folder.display()))
        )),
    }
}

/// [`locate`] for this process, with the version the executable says.
pub fn find() -> Result<Checker, String> {
    let env = std::env::var_os(ENV_VAR);
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned));
    let path = locate(env.as_deref(), beside.as_deref())?;
    let version = version_of(&path);
    Ok(Checker { path, version })
}

/// The first line `--version` prints on stdout (`1.70.1` for 1.70.1), none when it fails.
fn version_of(path: &Path) -> Option<String> {
    let mut command = Command::new(path);
    command.arg("--version");
    let run = run(command, VERSION_TIMEOUT).ok()?;
    let line = run.stdout.lines().map(str::trim).find(|l| !l.is_empty())?;
    (run.code == Some(0) && line.len() <= 40).then(|| line.to_owned())
}

/// What a process left: its exit code and what it printed.
struct Ran {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Runs `command` without a console window or input, both outputs drained as they come (a
/// broken definitions file prints a line per use of a global), stopped after `timeout`.
fn run(mut command: Command, timeout: Duration) -> Result<Ran, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("luau-lsp could not be started: {e}"))?;
    // Each pipe read to its end on a thread of its own, which hands the text over a channel: a
    // process left holding the pipe (one the executable started) never keeps the answer waiting
    // past the time limit.
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            let _ = send.send(String::from_utf8_lossy(&bytes).into_owned());
        });
        receive
    };
    let out = drain(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let err = drain(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "luau-lsp did not finish in {} s and was stopped",
                    timeout.as_secs_f32()
                ));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("luau-lsp could not be waited for: {e}"));
            }
        }
    };
    // What is left of the time limit, and a moment more, for the pipes to close.
    let left = || timeout.saturating_sub(start.elapsed()) + Duration::from_millis(500);
    let text = |receive: std::sync::mpsc::Receiver<String>| receive.recv_timeout(left()).ok();
    let (stdout, stderr) = (text(out), text(err));
    let stderr = stderr.ok_or("luau-lsp ended, but what it said could not be read in time")?;
    Ok(Ran {
        code: status.code(),
        stdout: stdout.unwrap_or_default(),
        stderr,
    })
}

/// What a check covers: some scripts, by their path from the project's folder (luau-lsp also
/// tells the errors of the modules they require, with the module's path), or every script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Files(Vec<String>),
    Project,
}

/// The findings of a check, each `<path>:<line>: <Kind>: <message>` (the column counts bytes, so
/// only the line is told): errors (`TypeError`, `SyntaxError`) and lint (the other kinds), in the
/// order luau-lsp told them, each once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Findings {
    pub errors: Vec<String>,
    pub lint: Vec<String>,
}

/// The fields the type check adds to an answer: `types: {checker, findings, lint?, truncated?}`
/// when luau-lsp ran and its output could be read, else `types_unavailable` with why (and
/// `types: {checker}` when the executable was found); none when there is no script to check (a
/// project without a folder, or whose scripts cannot be read, tells why all the same).
/// `root` is the project's folder (or why there is none); `text` is a text checked as the script
/// of that path instead of its file.
pub fn answer(
    checker: Result<&Checker, &str>,
    root: Result<&Path, &str>,
    scope: &Scope,
    text: Option<(&str, &str)>,
) -> Map<String, Json> {
    let mut fields = Map::new();
    let unavailable = |fields: &mut Map<String, Json>, why: &str| {
        fields.insert("types_unavailable".into(), json!(why));
    };
    // Why there is no check before the scripts are known, with the checker when it was found.
    let before = |why: &str| {
        let mut fields = Map::new();
        unavailable(&mut fields, why);
        if let Ok(checker) = checker {
            fields.insert("types".into(), json!({"checker": checker.json()}));
        }
        fields
    };
    let root = match root {
        Ok(root) => root,
        Err(why) => return before(why),
    };
    let files = match project_files(root, text) {
        Ok(files) => files,
        Err(why) => return before(&why),
    };
    let checked: Vec<&str> = match scope {
        Scope::Project => files.iter().map(|(path, _)| path.as_str()).collect(),
        Scope::Files(paths) => paths
            .iter()
            .filter(|path| files.iter().any(|(known, _)| known == *path))
            .map(String::as_str)
            .collect(),
    };
    if checked.is_empty() {
        return fields;
    }
    let checker = match checker {
        Ok(checker) => checker,
        Err(why) => {
            unavailable(&mut fields, why);
            return fields;
        }
    };
    let ran = Mirror::write(&files).and_then(|mirror| {
        let targets = match scope {
            Scope::Project => vec![mirror.project.clone()],
            Scope::Files(_) => checked.iter().map(|path| mirror.script(path)).collect(),
        };
        let ran = run(mirror.command(&checker.path, &targets), TIMEOUT)?;
        read_output(&ran.stderr, ran.code, &mirror.name)
    });
    let mut types = json!({"checker": checker.json()});
    match ran {
        Ok(found) => {
            if let Some(map) = types.as_object_mut() {
                map.extend(findings_json(&found));
            }
        }
        Err(why) => unavailable(&mut fields, &why),
    }
    fields.insert("types".into(), types);
    fields
}

/// The scripts the engine loads from the project's folder `root`, by path, with their text:
/// every `.luau` of the tree that can be a script (none in a folder starting with '.', no
/// `.lua`, no configuration); with `text`, that text as the script of its path.
fn project_files(root: &Path, text: Option<(&str, &str)>) -> Result<Vec<(String, String)>, String> {
    let sources = match text {
        Some((path, text)) => persistence::load_scripts_except(root, path).map(|mut sources| {
            sources
                .files
                .insert(path.to_owned(), ScriptFile::new(text.to_owned()));
            sources
        }),
        None => persistence::load_scripts(root),
    };
    sources
        .map(|sources| {
            sources
                .files
                .into_iter()
                .map(|(path, file)| (path, file.text))
                .collect()
        })
        .map_err(|error| format!("the scripts could not be read: {error}"))
}

/// `found` as the answer lists it: `findings` (the errors, always) and `lint` (when there is
/// some), [`MAX_FINDINGS`] in all, errors first, with `truncated`, how many were left out.
fn findings_json(found: &Findings) -> Map<String, Json> {
    let errors: Vec<&String> = found.errors.iter().take(MAX_FINDINGS).collect();
    let lint: Vec<&String> = found
        .lint
        .iter()
        .take(MAX_FINDINGS - errors.len())
        .collect();
    let left = found.errors.len() + found.lint.len() - errors.len() - lint.len();
    let mut fields = Map::new();
    fields.insert("findings".into(), json!(errors));
    if !lint.is_empty() {
        fields.insert("lint".into(), json!(lint));
    }
    if left > 0 {
        fields.insert("truncated".into(), json!(left));
    }
    fields
}

/// The scripts copied to `<temp>/oxy-tipos-<id>`: `apoio/` with the definitions and the
/// settings, `projeto/` with OXY's `.luaurc` and the scripts. Deleted when dropped.
struct Mirror {
    /// `oxy-tipos-<id>`, what a path printed in the output is cut after.
    name: String,
    base: PathBuf,
    project: PathBuf,
}

impl Mirror {
    /// The mirror of `files` (path from the project's folder, text). The `.luaurc` is OXY's, not
    /// the person's: the game reads `require("@project/…")` from the project's folder whatever
    /// that file says, and no other configuration is copied (a nested one changes what luau-lsp
    /// reads). The settings are those OXY writes for VS Code without the definitions file, which
    /// the command line gives.
    fn write(files: &[(String, String)]) -> Result<Self, String> {
        let name = format!("{MIRROR_PREFIX}{}", crate::document::new_id());
        let base = std::env::temp_dir().join(&name);
        let mirror = Self {
            project: base.join(PROJECT_DIR),
            base,
            name,
        };
        let put = |path: &Path, text: &str| -> Result<(), String> {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(path, text).map_err(|e| e.to_string())
        };
        let written = (|| {
            let support = mirror.base.join(SUPPORT_DIR);
            put(&support.join("oxy.d.luau"), &script_files::types_text())?;
            put(&support.join("settings.json"), &settings_text())?;
            put(&mirror.project.join(".luaurc"), script_files::LUAURC_TEXT)?;
            for (path, text) in files {
                put(&mirror.script(path), text)?;
            }
            Ok(())
        })();
        written
            .map(|()| mirror)
            .map_err(|e: String| format!("the scripts could not be copied for luau-lsp: {e}"))
    }

    /// Where the script `path` is in the mirror, with one kind of slash.
    fn script(&self, path: &str) -> PathBuf {
        self.project
            .join(path.replace('/', std::path::MAIN_SEPARATOR_STR))
    }

    /// `luau-lsp analyze` on `targets` (absolute), in the old solver, as the gate's recipe runs
    /// it, from the scripts' folder.
    fn command(&self, luau_lsp: &Path, targets: &[PathBuf]) -> Command {
        let support = self.base.join(SUPPORT_DIR);
        let mut command = Command::new(luau_lsp);
        command
            .current_dir(&self.project)
            .arg("analyze")
            .arg("--no-flags-enabled")
            .arg("--platform=standard")
            .arg("--formatter=gnu")
            .arg(format!(
                "--settings={}",
                support.join("settings.json").display()
            ))
            .arg(format!(
                "--definitions=@oxy={}",
                support.join("oxy.d.luau").display()
            ))
            .args(targets);
        command
    }
}

impl Drop for Mirror {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// The settings `luau-lsp analyze --settings` reads in the mirror: OXY's keys for VS Code but
/// the definitions file.
fn settings_text() -> String {
    let mut keys = script_files::settings();
    keys.remove("luau-lsp.types.definitionFiles");
    let map: Map<String, Json> = keys.into_iter().collect();
    serde_json::to_string_pretty(&Json::Object(map)).unwrap_or_default()
}

/// Reads what `luau-lsp analyze` printed on stderr and how it ended (`code`), its paths printed
/// from the mirror `mirror` (`oxy-tipos-<id>`): the findings, or why there are none to trust.
/// `[INFO]` and `[WARN]` lines are notes; a line that is neither a note nor a finding goes with
/// the finding before it. An `[ERROR]` line (the definitions file could not be read: every
/// finding is a false `Unknown global`) and settings that are not JSON (the run went on without
/// them) make the check unavailable with that line; so does an exit code other than 0 without a
/// single finding, with the first line that is no note (`Cannot get …: path does not exist`,
/// `error: no files provided`), and any end but luau-lsp's own 0 and 1 (a crash, a stop), even
/// after findings: the scripts after them were never checked.
pub fn read_output(stderr: &str, code: Option<i32>, mirror: &str) -> Result<Findings, String> {
    let mut found: Vec<(bool, String)> = Vec::new();
    let mut other: Vec<String> = Vec::new();
    for line in stderr.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with("[ERROR]") || line.starts_with("Failed to parse settings JSON") {
            return Err(cut(&strip_mirror(line, mirror)));
        }
        if let Some((path, number, kind, message)) = finding(line) {
            let error = kind.ends_with("Error");
            let path = after_mirror(path, mirror);
            let message = strip_mirror(message, mirror);
            found.push((error, format!("{path}:{number}: {kind}: {message}")));
        } else if line.starts_with('[') {
            continue;
        } else if let Some((_, last)) = found.last_mut() {
            last.push(' ');
            last.push_str(&strip_mirror(line.trim(), mirror));
        } else {
            other.push(strip_mirror(line.trim(), mirror));
        }
    }
    if !found.is_empty() && !matches!(code, Some(0 | 1)) {
        return Err(match code {
            Some(code) => format!(
                "luau-lsp stopped abnormally (code {code}) after {} findings; the check is \
                 incomplete",
                found.len()
            ),
            None => format!(
                "luau-lsp was stopped after {} findings; the check is incomplete",
                found.len()
            ),
        });
    }
    if found.is_empty() && code != Some(0) {
        return Err(other.into_iter().next().map_or_else(
            || match code {
                Some(code) => format!("luau-lsp ended with code {code} and said nothing"),
                None => "luau-lsp was stopped and said nothing".to_owned(),
            },
            |line| cut(&line),
        ));
    }
    let mut findings = Findings::default();
    for (error, text) in found {
        let text = cut(&text);
        let list = match error {
            true => &mut findings.errors,
            false => &mut findings.lint,
        };
        // A module's error is told again for each script that requires it.
        if !list.contains(&text) {
            list.push(text);
        }
    }
    Ok(findings)
}

/// `text` cut to [`MAX_FINDING`] characters.
fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_FINDING) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// A finding's parts, `<path>:<line>.<col>-<line>.<col>: <Kind>: <message>`: the path, the first
/// line, the kind and the message; none for any other line.
fn finding(line: &str) -> Option<(&str, &str, &str, &str)> {
    line.match_indices(": ").find_map(|(at, _)| {
        let (path, range) = line[..at].rsplit_once(':')?;
        let (start, end) = range.split_once('-')?;
        let (first, _) = line_column(start)?;
        line_column(end)?;
        let (kind, message) = line[at + 2..].split_once(": ")?;
        let kind_ok = !kind.is_empty() && kind.bytes().all(|b| b.is_ascii_alphanumeric());
        (!path.is_empty() && kind_ok).then_some((path, first, kind, message))
    })
}

/// `<line>.<column>`, both numbers.
fn line_column(side: &str) -> Option<(&str, &str)> {
    let number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    side.split_once('.')
        .filter(|(line, column)| number(line) && number(column))
}

/// A finding's path from the project's folder: what comes after `<mirror>/projeto/` when the
/// path printed has it (relative to a working folder elsewhere, or with folders whose accents
/// luau-lsp read wrong), else the path as printed (relative to the scripts' folder).
fn after_mirror<'a>(path: &'a str, mirror: &str) -> &'a str {
    let Some(at) = path.find(mirror) else {
        return path;
    };
    let rest = &path[at + mirror.len()..];
    let rest = rest.strip_prefix(['/', '\\']).unwrap_or(rest);
    rest.strip_prefix(PROJECT_DIR)
        .and_then(|rest| rest.strip_prefix(['/', '\\']))
        .unwrap_or(rest)
}

/// `text` without the mirror's absolute folder in the paths it holds (`Unknown require:
/// c:\…\oxy-tipos-<id>\projeto\Comum\x.lua` becomes `Unknown require: Comum\x.lua`), so no answer
/// shows the temp folder: each path from its drive (or from the mirror's name when none is seen)
/// through `projeto\`; a path into `apoio\` keeps `apoio\`.
fn strip_mirror(text: &str, mirror: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(mirror) {
        let start = drive_start(&rest[..at]).unwrap_or(at);
        out.push_str(&rest[..start]);
        let after = &rest[at + mirror.len()..];
        let after = after.strip_prefix(['/', '\\']).unwrap_or(after);
        rest = after
            .strip_prefix(PROJECT_DIR)
            .and_then(|r| r.strip_prefix(['/', '\\']))
            .unwrap_or(after);
    }
    out.push_str(rest);
    out
}

/// Where the last drive (`c:\`, `C:/`) of `text` starts.
fn drive_start(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    (0..bytes.len().saturating_sub(2)).rev().find(|&i| {
        bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && matches!(bytes[i + 2], b'\\' | b'/')
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
    })
}

#[cfg(test)]
#[path = "script_types_tests.rs"]
mod tests;
