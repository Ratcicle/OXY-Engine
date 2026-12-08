//! The locks that keep two writers off one project. The editor holds `.oxy/editor.lock` open
//! while a project is open in it, agents allowed or not, so nobody can remove it while the
//! editor lives (the system lets go of it if the editor falls). The agents' tools on files remove
//! a lock an editor left behind before they write, and refuse to write while they cannot (reading
//! is still allowed); each of their calls that writes holds `.oxy/agente.lock` meanwhile, which
//! the editor waits for when it opens or saves the project, and another agent's write waits for
//! a moment too. Both locks carry a note of who holds them (the process, since when, and for an
//! agent the tool), so a refusal can say it. Organizing a project in folders
//! holds `.oxy/conversao.lock` while it works, so that opening the project meanwhile (an agent's
//! read, for one) does not finish or undo it halfway. Outside Windows a file open does not keep
//! others from removing it, and the locks only note who has the project.
use crate::fs_ops;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Seek, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

/// The editor's lock, from the project's folder.
pub const EDITOR_LOCK: &str = ".oxy/editor.lock";
/// The lock an agent's tool holds while it writes the project, from the project's folder.
pub const AGENT_LOCK: &str = ".oxy/agente.lock";
/// The lock held while the project is organized in folders, or such work that stopped is
/// finished or undone (see `crate::conversion`), from the project's folder.
pub const CONVERSION_LOCK: &str = ".oxy/conversao.lock";
/// How long the editor waits for an agent's write to end.
pub const AGENT_WAIT: Duration = Duration::from_secs(2);
/// How long an agent's write waits for another agent's write to the same project to end, before
/// it is refused.
pub const WRITE_WAIT: Duration = Duration::from_secs(3);
/// Why the agents' tools do not write a project open in the editor.
pub const EDITOR_OPEN: &str = "O projeto está aberto no editor da OXY com os agentes desligados; \
    ligue Permitir agentes de IA nas Preferências do editor (as mudanças passam a aparecer ao \
    vivo) ou feche o projeto no editor. Ler o projeto continua permitido.";
/// Why the agents' tools do not write a project open in an editor that allows agents: the tool
/// went to the files because the server did not find that editor's channel for the folder.
pub const EDITOR_OPEN_WITH_AGENTS: &str = "O projeto está aberto no editor da OXY, com os agentes \
    permitidos, mas este servidor não encontrou o canal desse editor para esta pasta e por isso \
    foi aos arquivos, onde não grava enquanto o editor estiver com o projeto. Confira no \
    oxy_status se o editor aparece e se `project` é a pasta que ele abriu (o caminho de \
    project.path); se o editor não aparecer, desligue e ligue Permitir agentes de IA nas \
    Preferências do editor, ou feche o projeto nele. Ler o projeto continua permitido.";

/// A lock file held open: nobody else may remove or write it meanwhile. Dropping it closes the
/// file and removes it (and OXY's folder, when that is left empty).
#[derive(Debug)]
struct Held {
    file: Option<File>,
    path: PathBuf,
}
impl Held {
    /// Creates the lock `relative` of the project at `root` and holds it, after removing one
    /// left behind by a process that ended. Fails when another process holds it.
    fn take(root: &Path, relative: &str) -> io::Result<Self> {
        let path = root.join(relative);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let file = match open_held(&path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                // Left behind, unless someone holds it, which keeps it from going.
                fs::remove_file(&path)?;
                open_held(&path)?
            }
            opened => opened?,
        };
        Ok(Self {
            file: Some(file),
            path,
        })
    }
    fn write(&mut self, text: &str) -> io::Result<()> {
        let file = self.file.as_mut().expect("held until dropped");
        file.set_len(0)?;
        file.rewind()?;
        file.write_all(text.as_bytes())?;
        file.sync_all()
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        // Closed first: the file is held without letting anyone remove it, this process too.
        drop(self.file.take());
        let _ = fs::remove_file(&self.path);
        if let Some(folder) = self.path.parent() {
            let _ = fs_ops::remove_empty_dir(folder);
        }
    }
}

/// Creates the file `path` held so that others may only read it.
fn open_held(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ: nobody may write, rename or remove it while it is open.
        options.share_mode(0x1);
    }
    options.open(path)
}

/// The editor's hold on the project open in it, let go when dropped.
#[derive(Debug)]
pub struct EditorLock(Held);
impl EditorLock {
    /// Holds the lock of the project at `root` for the editor, noting this process, since when
    /// and whether it allows agents. Fails when another editor holds it.
    pub fn hold(root: &Path, agents: bool) -> io::Result<Self> {
        let mut lock = Self(Held::take(root, EDITOR_LOCK)?);
        lock.set_agents(agents)?;
        Ok(lock)
    }
    /// For an editor about to read the project at `root`: holds its lock ([`Self::hold`]) and
    /// only then waits for an agent's write that holds the project ([`wait_for_agents`]), so a
    /// write that starts meanwhile sees the editor and is refused instead of writing what the
    /// editor reads. The lock is `None` when `root` is not a folder (opening it fails anyway, and
    /// taking the lock would make the folder); dropping it lets go when the open fails. Also
    /// whether an agent was still writing when the wait ended.
    pub fn hold_to_open(root: &Path, agents: bool) -> (Option<io::Result<Self>>, bool) {
        let lock = root.is_dir().then(|| Self::hold(root, agents));
        (lock, wait_for_agents(root))
    }
    /// Notes again whether the editor allows agents.
    pub fn set_agents(&mut self, agents: bool) -> io::Result<()> {
        let note = serde_json::json!({
            "pid": std::process::id(),
            "since": fs_ops::utc(SystemTime::now()),
            "agents": agents,
        });
        self.0.write(&format!("{note:#}\n"))
    }
}

/// An agent's hold on the project it writes, let go when dropped.
#[derive(Debug)]
pub struct AgentLock {
    _held: Held,
}
impl AgentLock {
    /// Holds the project at `root` for the write of an agent's `tool` (oxy_apply), noting this
    /// process, since when and the tool. Refused at once while the editor has the project open
    /// ([`EDITOR_OPEN`], or [`EDITOR_OPEN_WITH_AGENTS`] when its note says it allows agents);
    /// while another agent's write holds it, waits up to [`WRITE_WAIT`] for that write to end
    /// and is then refused, saying who holds it. The editor is looked at again on each retry and
    /// once the lock is taken, so an editor that opened the project during the wait refuses the
    /// write too.
    pub fn hold(root: &Path, tool: &str) -> Result<Self, String> {
        Self::hold_within(root, tool, WRITE_WAIT)
    }

    /// [`Self::hold`], waiting up to `wait` for another agent's write.
    pub fn hold_within(root: &Path, tool: &str, wait: Duration) -> Result<Self, String> {
        if let Some(refusal) = editor_refusal(root) {
            return Err(refusal);
        }
        let start = Instant::now();
        let mut held = loop {
            match Held::take(root, AGENT_LOCK) {
                Ok(held) => {
                    // An editor opening the project holds its lock before it waits on this one
                    // and reads the files (`EditorLock::hold_to_open`), so looking at its lock
                    // after taking this one leaves no gap: either the editor holds it by now, or
                    // it will wait for this write. Dropping `held` lets go.
                    if let Some(refusal) = editor_refusal(root) {
                        return Err(refusal);
                    }
                    break held;
                }
                // Held by another write, or its folder went with the lock that write let go.
                Err(error) if fs_ops::busy(&error) || error.kind() == io::ErrorKind::NotFound => {
                    if let Some(refusal) = editor_refusal(root) {
                        return Err(refusal);
                    }
                    if start.elapsed() >= wait {
                        // A lock that is not there was not what kept this one from being made.
                        let lock = root.join(AGENT_LOCK);
                        return Err(if fs_ops::busy(&error) && lock.exists() {
                            busy_text(root, start.elapsed())
                        } else {
                            format!("Não foi possível reservar o projeto para gravar: {error}")
                        });
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => {
                    return Err(format!(
                        "Não foi possível reservar o projeto para gravar: {error}"
                    ));
                }
            }
        };
        let note = serde_json::json!({
            "pid": std::process::id(),
            "since": fs_ops::utc(SystemTime::now()),
            "tool": tool,
        });
        // The note only tells who holds the lock: the hold stands without it.
        let _ = held.write(&format!("{note:#}\n"));
        Ok(Self { _held: held })
    }
}

/// Why an agent's write is refused while an editor has the project at `root` open:
/// [`EDITOR_OPEN`], or [`EDITOR_OPEN_WITH_AGENTS`] when the editor's note says it allows agents.
fn editor_refusal(root: &Path) -> Option<String> {
    if !editor_holds(root) {
        return None;
    }
    let agents = note(&root.join(EDITOR_LOCK)).is_some_and(|note| note["agents"] == true);
    Some(
        if agents {
            EDITOR_OPEN_WITH_AGENTS
        } else {
            EDITOR_OPEN
        }
        .into(),
    )
}

/// What an agent's write is told when another agent's write still held the project at `root`
/// after `waited`: who holds it, as that write's note says (nothing of it when the note cannot
/// be read, as in the instant before it is written).
fn busy_text(root: &Path, waited: Duration) -> String {
    let holder = note(&root.join(AGENT_LOCK)).map(|note| {
        let mut parts = Vec::new();
        if let Some(tool) = note["tool"].as_str() {
            parts.push(tool.to_owned());
        }
        if let Some(pid) = note["pid"].as_u64() {
            parts.push(format!("processo {pid}"));
        }
        if let Some(since) = note["since"].as_str() {
            parts.push(format!("desde {since}"));
        }
        parts.join(", ")
    });
    let seconds = waited.as_secs().max(1);
    let waited = format!(
        "a gravação dele não terminou em {seconds} {} de espera",
        if seconds == 1 { "segundo" } else { "segundos" }
    );
    let holder = holder
        .filter(|holder| !holder.is_empty())
        .map(|holder| format!(" ({holder})"))
        .unwrap_or_default();
    format!(
        "Outro agente está gravando este projeto agora{holder}: {waited}. Nada foi gravado; \
         tente de novo em seguida."
    )
}

/// The note the lock file `path` carries, when it can be read: who holds the lock.
fn note(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// The hold of a conversion of the project to folders, let go when dropped.
#[derive(Debug)]
pub struct ConversionLock {
    _held: Held,
}
impl ConversionLock {
    /// Holds the project at `root` for organizing it in folders; fails while another conversion
    /// holds it.
    pub fn hold(root: &Path) -> io::Result<Self> {
        Held::take(root, CONVERSION_LOCK).map(|held| Self { _held: held })
    }
}

/// Whether a conversion of the project at `root` to folders is at work now (a lock left behind
/// is removed).
pub fn converting(root: &Path) -> bool {
    held(&root.join(CONVERSION_LOCK))
}

/// Whether an editor has the project at `root` open: its lock is there and cannot be removed.
/// A lock an editor that ended left behind is removed.
pub fn editor_holds(root: &Path) -> bool {
    held(&root.join(EDITOR_LOCK))
}

/// Whether an agent's tool is writing the project at `root` now (a lock left behind is
/// removed).
pub fn agent_writing(root: &Path) -> bool {
    held(&root.join(AGENT_LOCK))
}

/// Waits up to [`AGENT_WAIT`] for an agent's write to the project at `root` to end; whether one
/// was still going when the wait ended.
pub fn wait_for_agents(root: &Path) -> bool {
    let start = Instant::now();
    while agent_writing(root) {
        if start.elapsed() >= AGENT_WAIT {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Whether the lock file `path` is held by a process: it is there and cannot be removed.
fn held(path: &Path) -> bool {
    match fs::remove_file(path) {
        Ok(()) => false,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(_) => path.exists(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::new_id;

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("oxy-lock-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(windows)]
    #[test]
    fn an_editor_keeps_agents_from_writing_until_it_lets_go() {
        let root = temp();
        let lock = EditorLock::hold(&root, false).unwrap();
        let note: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join(EDITOR_LOCK)).unwrap()).unwrap();
        assert_eq!(note["pid"], std::process::id());
        assert_eq!(note["agents"], false);
        assert!(editor_holds(&root));
        // Refused at once, with no wait: the editor holds the project for as long as it is open.
        let start = Instant::now();
        assert_eq!(
            AgentLock::hold(&root, "oxy_apply").unwrap_err(),
            EDITOR_OPEN
        );
        assert!(start.elapsed() < WRITE_WAIT);
        // Nobody removes it, and a second editor does not take it.
        assert!(fs::remove_file(root.join(EDITOR_LOCK)).is_err());
        assert!(EditorLock::hold(&root, true).is_err());
        // With the agents allowed, the refusal says what happened: the server went to the files
        // because it did not find the editor's channel.
        let mut lock = lock;
        lock.set_agents(true).unwrap();
        let error = AgentLock::hold(&root, "oxy_apply").unwrap_err();
        assert_eq!(error, EDITOR_OPEN_WITH_AGENTS);
        assert!(!error.contains("agentes desligados"), "{error}");
        assert!(error.contains("não encontrou o canal desse editor"));
        lock.set_agents(false).unwrap();
        assert_eq!(
            AgentLock::hold(&root, "oxy_apply").unwrap_err(),
            EDITOR_OPEN
        );
        drop(lock);
        assert!(
            !root.join(".oxy").exists(),
            "the lock and OXY's empty folder go"
        );
        let agent = AgentLock::hold(&root, "oxy_apply").unwrap();
        assert!(agent_writing(&root));
        drop(agent);
        assert!(!agent_writing(&root));
        assert!(!wait_for_agents(&root));
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn an_agent_waits_a_moment_for_another_and_then_says_who_holds_the_project() {
        let root = temp();
        let first = AgentLock::hold(&root, "oxy_import").unwrap();
        let note: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join(AGENT_LOCK)).unwrap()).unwrap();
        assert_eq!(note["pid"], std::process::id());
        assert_eq!(note["tool"], "oxy_import");
        assert_eq!(note["since"].as_str().unwrap().len(), 20);
        // Still held after the wait: refused, saying who holds it.
        let start = Instant::now();
        let wait = Duration::from_millis(300);
        let error = AgentLock::hold_within(&root, "oxy_apply", wait).unwrap_err();
        assert!(start.elapsed() >= wait, "it waited first");
        assert!(
            error.starts_with(&format!(
                "Outro agente está gravando este projeto agora (oxy_import, processo {}, desde ",
                std::process::id()
            )),
            "{error}"
        );
        assert!(
            error.ends_with(
                "Z): a gravação dele não terminou em 1 segundo de espera. Nada foi gravado; \
                 tente de novo em seguida."
            ),
            "{error}"
        );
        assert!(agent_writing(&root), "the first write still holds it");
        // Let go during the wait: the second write takes it, with its own note.
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(first);
        });
        let start = Instant::now();
        let second = AgentLock::hold(&root, "oxy_scripts").unwrap();
        assert!(
            start.elapsed() < WRITE_WAIT,
            "no longer than the first held"
        );
        release.join().unwrap();
        let note: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join(AGENT_LOCK)).unwrap()).unwrap();
        assert_eq!(note["tool"], "oxy_scripts");
        drop(second);
        assert!(!root.join(".oxy").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn an_editor_that_opens_during_the_wait_refuses_the_write() {
        for (agents, refusal) in [(false, EDITOR_OPEN), (true, EDITOR_OPEN_WITH_AGENTS)] {
            let root = temp();
            let first = AgentLock::hold(&root, "oxy_import").unwrap();
            let waiting = {
                let root = root.clone();
                std::thread::spawn(move || {
                    AgentLock::hold_within(&root, "oxy_apply", WRITE_WAIT).map(drop)
                })
            };
            std::thread::sleep(Duration::from_millis(150));
            let editor = EditorLock::hold(&root, agents).unwrap();
            drop(first);
            assert_eq!(waiting.join().unwrap().unwrap_err(), refusal);
            assert!(!agent_writing(&root), "the waiting write holds nothing");
            assert!(editor_holds(&root), "the editor keeps the project");
            drop(editor);
            fs::remove_dir_all(root).unwrap();
        }
    }

    /// The editor holds its lock before it waits for an agent's write and reads the project, so
    /// a write waiting for that agent never slips in between the end of the wait and the lock.
    #[cfg(windows)]
    #[test]
    fn an_editor_opening_the_project_holds_it_before_waiting_for_agents() {
        let root = temp();
        let first = AgentLock::hold(&root, "oxy_import").unwrap();
        let waiting = {
            let root = root.clone();
            std::thread::spawn(move || {
                AgentLock::hold_within(&root, "oxy_apply", WRITE_WAIT).map(drop)
            })
        };
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(first);
        });
        let (editor, agent_was_writing) = EditorLock::hold_to_open(&root, false);
        let editor = editor.expect("a folder").unwrap();
        assert!(!agent_was_writing, "the first write ended within the wait");
        // The project is the editor's to read: no write got in, nor gets in now.
        assert_eq!(waiting.join().unwrap().unwrap_err(), EDITOR_OPEN);
        assert_eq!(
            AgentLock::hold_within(&root, "oxy_apply", Duration::ZERO).unwrap_err(),
            EDITOR_OPEN
        );
        release.join().unwrap();
        drop(editor);
        assert!(!root.join(".oxy").exists(), "a failed open lets go");
        // A folder that is not there is not made.
        let gone = root.join("sumiu");
        let (editor, _) = EditorLock::hold_to_open(&gone, false);
        assert!(editor.is_none());
        assert!(!gone.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn one_conversion_at_a_time() {
        let root = temp();
        let lock = ConversionLock::hold(&root).unwrap();
        assert!(converting(&root));
        assert!(fs_ops::busy(&ConversionLock::hold(&root).unwrap_err()));
        drop(lock);
        assert!(!converting(&root));
        assert!(!root.join(".oxy").exists());
        fs::create_dir_all(root.join(".oxy")).unwrap();
        fs_ops::create_new_file(&root.join(CONVERSION_LOCK), b"").unwrap();
        assert!(!converting(&root), "a lock left behind is no conversion");
        drop(ConversionLock::hold(&root).unwrap());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_lock_left_behind_is_removed() {
        let root = temp();
        let left = |relative: &str| {
            fs::create_dir_all(root.join(".oxy")).unwrap();
            fs_ops::create_new_file(&root.join(relative), b"{\"pid\": 1}").unwrap();
        };
        left(EDITOR_LOCK);
        left(AGENT_LOCK);
        assert!(!agent_writing(&root));
        assert!(!root.join(AGENT_LOCK).exists());
        let agent = AgentLock::hold(&root, "oxy_apply").unwrap();
        assert!(!root.join(EDITOR_LOCK).exists());
        drop(agent);
        left(EDITOR_LOCK);
        let mut lock = EditorLock::hold(&root, true).unwrap();
        lock.set_agents(false).unwrap();
        drop(lock);
        fs::remove_dir_all(root).unwrap();
    }
}
