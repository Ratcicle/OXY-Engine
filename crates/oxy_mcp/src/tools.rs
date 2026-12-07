//! MCP tools. Each call targets either an open editor (live: edits appear at once, are
//! undoable, and the person saves, or the agent when they allow it) or, when no editor has the
//! project open, the project files.
use crate::editors::{self, LiveEditor};
use glam::Vec3;
use oxy_core::studio::shot::{Highlight, Highlighted};
use oxy_core::{
    asset_import::{self, ImportBatch},
    command::{self, Applied},
    conversion,
    document::*,
    edit_history::FileOp,
    editing, encoding,
    export::{self, ExportRequest},
    fs_ops::utc,
    headless, journal, migration,
    model_import::{self, ModelImportRequest},
    persistence::{self, OpenReport},
    project_lock::AgentLock,
    query, random,
    runtime::Runtime,
    script::{self, ScriptSources},
    script_files,
    script_types::{self, Scope},
    texture_cache::TextureCache,
};
use oxy_render::{
    CameraState, CameraView,
    offscreen::{ShotOptions, ShotView},
};
use serde_json::{Value as Json, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

/// The images of `project`, kept in the folder `root`, that a run's `setup` measures by: read
/// from their PNGs only when a setup command needs them (a mesh or UV edit of the Estúdio).
/// Live, they are the saved PNGs, without the paint the person has not saved yet.
fn setup_images(
    project: &Project,
    root: Option<&Path>,
    setup: &[command::Command],
) -> TextureCache {
    let mut images = TextureCache::default();
    if let Some(root) = root
        && command::needs_images(setup)
    {
        images.configure(root, project);
    }
    images
}

/// The run of `project`, kept in the folder `root`, that a capture draws, with the images to
/// draw it with: the setup's images (see [`setup_images`]) under the unsaved pixels `live`
/// brings, as the setup left them, so the textures it made (an atlas grown for new faces, a
/// separated piece's copy) show in the capture with the pixels they were given.
fn run_for_capture(
    project: &Project,
    root: Option<&Path>,
    live: impl IntoIterator<Item = (Id, oxy_core::painting::PaintImage)>,
    request: &headless::SimulationRequest,
) -> Result<(headless::SimulationReport, Runtime, TextureCache), String> {
    let scripts = run_scripts(project, root, &request.setup)?;
    let mut images = setup_images(project, root, &request.setup);
    for (id, image) in live {
        images.insert(id, image);
    }
    let (report, runtime) = headless::run_with_images(project, scripts, &mut images, request)?;
    Ok((report, runtime, images))
}

/// The scripts a run of `project`, kept in the folder `root`, needs: those of its tree when its
/// objects attach one, as the editor's test reads them (a file an object attaches that the tree
/// lacks or cannot read refuses the run, unless only pieces of models no object of a scene came
/// from attach it), or when the setup's attach_script attaches one; none otherwise.
fn run_scripts(
    project: &Project,
    root: Option<&Path>,
    setup: &[command::Command],
) -> Result<Arc<ScriptSources>, String> {
    let attached = script::any_attached(project);
    if !attached && !command::needs_scripts(setup) {
        return Ok(Arc::default());
    }
    let Some(root) = root else {
        return Err(
            "O projeto ainda não foi salvo numa pasta, onde ficam os seus scripts; peça para a \
             pessoa salvá-lo antes de simular."
                .into(),
        );
    };
    let sources = if attached {
        persistence::load_scripts_to_run(project, root)
            .map_err(|error| format!("Não é possível simular: {error}."))?
    } else {
        persistence::load_scripts(root).map_err(|error| error.to_string())?
    };
    Ok(Arc::new(sources))
}

/// Opens the project file `file` as the editor opens it (see `persistence::open_project`): a
/// file renamed or deleted outside OXY is told, not refused.
fn open_file(file: &Path) -> Result<(Project, OpenReport), String> {
    persistence::open_project(file).map_err(|e| e.to_string())
}

/// Saves `project` at its project file `file` on files, with `known`, what was read of its
/// models' files: a project of the old layout is organized in folders on the way (an agent may
/// do it by itself; see `conversion::convert`), and `project` becomes the one saved. Answers what
/// the save tells and, when it organized the project, what changed; one that cannot be organized
/// now is saved in the old layout, the reason first among the lines. The pixels the batch
/// painted in `images` are written to their PNGs in the same save.
fn save_on_files(
    file: &Path,
    project: &mut Project,
    images: &mut TextureCache,
    known: &mut persistence::KnownFiles,
) -> Result<(Vec<String>, Option<Json>), String> {
    use conversion::ConversionError::{Busy, Failed, Kept, Refused};
    if project.layout == Layout::Legacy && file.is_file() {
        let why = match conversion::convert(
            file,
            project,
            Some(&mut *images),
            known,
            conversion::Who::Agent,
        ) {
            Ok(done) => {
                let converted = done.json();
                let told = done.warnings;
                *project = done.project;
                return Ok((told, Some(converted)));
            }
            Err(Kept(why) | Busy(why)) => return Err(why),
            Err(Refused(why) | Failed(why)) => why,
        };
        let mut told = persistence::save_cached_bundle_with(file, project, images, known)
            .map_err(|e| e.to_string())?;
        told.insert(
            0,
            format!("O projeto continua no formato antigo, sem organizar em pastas: {why}."),
        );
        return Ok((told, None));
    }
    persistence::save_cached_bundle_with(file, project, images, known)
        .map(|told| (told, None))
        .map_err(|e| e.to_string())
}

/// The copies an agent's write on files keeps before it saves (see `Tools::keep_copies`).
struct KeptCopies {
    /// The project file's copy, in full.
    project: PathBuf,
    /// The models' copies, from the project's folder.
    models: Vec<String>,
    /// The copies of the PNGs the save writes over, from the project's folder.
    textures: Vec<String>,
}

/// What a write on files that failed after its batch moved files says, once the files went back
/// where they were (journaled, see `journal::run`), or why they could not.
fn put_back(
    root: &Path,
    known: &mut persistence::KnownFiles,
    files: &[FileOp],
    error: String,
) -> String {
    if files.is_empty() {
        return error;
    }
    let back: Vec<_> = files.iter().rev().map(FileOp::backward).collect();
    match journal::run(root, known, "Desfazer: a gravação falhou", &back) {
        Ok(()) => format!("{error}; os arquivos voltaram para onde estavam"),
        Err(restore) => format!(
            "{error}; também não foi possível voltar os arquivos ({restore}): a próxima abertura \
             do projeto os encontra onde estão"
        ),
    }
}

/// What a write that failed after it organized the project in folders says: `error`, then what
/// the organization (`converted`, as the answer tells it) changed, which stays.
fn after_conversion(converted: &Json, error: &str) -> String {
    let summary = converted["summary"]
        .as_str()
        .unwrap_or("o projeto foi organizado em pastas");
    format!("{error}. Antes disso, o projeto foi organizado em pastas, e isso ficou: {summary}")
}

/// Adds to `answer`, as `open_warnings`, the `lines` opening the project on files told (see
/// [`OpenReport::lines`]), when there are any.
fn add_open_lines<'a>(answer: &mut Json, lines: impl IntoIterator<Item = &'a String>) {
    let lines: Vec<&String> = lines.into_iter().collect();
    if let (false, Some(map)) = (lines.is_empty(), answer.as_object_mut()) {
        map.insert("open_warnings".into(), json!(lines));
    }
}

/// Adds `lines` to the `warnings` of `answer`, after those already there, when there are any.
fn add_warnings(answer: &mut Json, lines: impl IntoIterator<Item = String>) {
    let lines: Vec<Json> = lines.into_iter().map(Json::from).collect();
    if lines.is_empty() || !answer.is_object() {
        return;
    }
    match answer["warnings"].as_array_mut() {
        Some(warnings) => warnings.extend(lines),
        None => answer["warnings"] = Json::Array(lines),
    }
}

/// The options the tool `tool` declares, by name.
fn options_of(tool: &str) -> Vec<String> {
    static DEFINITIONS: std::sync::OnceLock<Json> = std::sync::OnceLock::new();
    DEFINITIONS
        .get_or_init(definitions)
        .as_array()
        .into_iter()
        .flatten()
        .find(|definition| definition["name"] == tool)
        .and_then(|definition| definition["inputSchema"]["properties"].as_object())
        .map(|properties| properties.keys().cloned().collect())
        .unwrap_or_default()
}

/// `output`, an answer of the tool `tool` called with `args`, with the options it ignored
/// because it does not declare them in `unknown_options` (see `query::unknown_options`).
fn with_unknown_options(mut output: Output, tool: &str, args: &Json) -> Output {
    let known = options_of(tool);
    let known: Vec<&str> = known.iter().map(String::as_str).collect();
    let unknown = query::unknown_options(args, &known);
    if unknown.is_empty() {
        return output;
    }
    let Ok(Json::Object(mut answer)) = serde_json::from_str::<Json>(&output.text) else {
        return output;
    };
    answer.insert("unknown_options".into(), json!(unknown));
    let image = output.image.take();
    let mut told = Output::json(Json::Object(answer));
    told.image = image;
    told
}

/// What a tool call returns: JSON text and, optionally, a PNG image.
#[derive(Debug)]
pub struct Output {
    pub text: String,
    pub image: Option<String>,
}
impl Output {
    /// Compact JSON with rounded floats: MCP clients cut long results, and every character
    /// takes the agent's context.
    fn json(value: Json) -> Self {
        let mut text = String::new();
        compact(&rounded(value), &mut text, false);
        Self { text, image: None }
    }

    /// Compact JSON with every float as it is: no rounding, and a value an f32 holds exactly
    /// written as the shortest decimal that reads back as that f32 (0.1, not
    /// 0.10000000149011612), so an agent can write a read position back unchanged.
    fn exact(value: Json) -> Self {
        let mut text = String::new();
        compact(&value, &mut text, true);
        Self { text, image: None }
    }
}

/// `value` as compact JSON text, as serde_json writes it, but for objects whose keys are all
/// whole numbers, such as created: those go in numeric order ("2" before "10"), not in text
/// order. With `exact`, floats are written by [`shortest`].
fn compact(value: &Json, out: &mut String, exact: bool) {
    match value {
        Json::Object(map) => {
            let mut entries: Vec<(&String, &Json)> = map.iter().collect();
            if entries
                .iter()
                .all(|(key, _)| !key.is_empty() && key.bytes().all(|b| b.is_ascii_digit()))
            {
                entries.sort_by(|a, b| (a.0.len(), a.0).cmp(&(b.0.len(), b.0)));
            }
            out.push('{');
            for (i, (key, item)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Json::String(key.clone()).to_string());
                out.push(':');
                compact(item, out, exact);
            }
            out.push('}');
        }
        Json::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                compact(item, out, exact);
            }
            out.push(']');
        }
        Json::Number(number) if exact && number.is_f64() => {
            out.push_str(&shortest(number.as_f64().unwrap_or_default()));
        }
        other => out.push_str(&other.to_string()),
    }
}

/// `value` as the shortest decimal that reads back as it: as an f32 when an f32 holds it
/// exactly (every float of the project is one), as an f64 otherwise. Far from 1 it takes an
/// exponent, so 1e-30 does not take thirty zeros; a whole value keeps its ".0", as serde_json
/// writes it, and -0 reads 0.0.
fn shortest(value: f64) -> String {
    let single = value as f32;
    // An f32 that came from the editor's channel was written as its f64 and read back, and
    // serde_json's reading may miss that f64 by its last bit: a few f64 steps from an f32 is
    // that f32, still a hundred million times closer than any other value an f32 holds.
    let slack = value.abs() * 4. * f64::EPSILON;
    if !single.is_finite() || (f64::from(single) - value).abs() > slack {
        return Json::from(value).to_string();
    }
    if single == 0. {
        return "0.0".into();
    }
    let text = if (1e-5..1e16).contains(&single.abs()) {
        format!("{single}")
    } else {
        format!("{single:e}")
    };
    if text.contains(['.', 'e']) {
        text
    } else {
        text + ".0"
    }
}

/// `path` with one kind of separator, as Windows writes it: a project or folder given with
/// forward slashes would otherwise come back mixed once a file is joined to it.
fn native(path: &Path) -> PathBuf {
    match path.to_str() {
        Some(text) if cfg!(windows) => PathBuf::from(text.replace('/', "\\")),
        _ => path.to_owned(),
    }
}

/// Values under this read 0: f32 rounding noise, such as what a parent turned 90° leaves in its
/// children's world positions (cos 90° is -4.4e-8 in f32).
const NOISE: f64 = 1e-5;

/// Floats rounded to 4 decimals, since f32 noise such as 0.4000000059604645 hides the value;
/// below 1 they keep 4 significant digits instead, so that 0.00015 reads as it was set and a
/// read value can be written back. Values under [`NOISE`] read 0.
fn rounded(value: Json) -> Json {
    match value {
        Json::Number(number) if number.is_f64() => {
            let value = number.as_f64().unwrap_or_default();
            let round = if value.abs() >= 1e11 {
                value
            } else if value.abs() < NOISE {
                0.
            } else {
                let digits = 4.max(3 - value.abs().log10().floor() as i32);
                let scale = 10f64.powi(digits);
                (value * scale).round() / scale
            };
            // -0 reads as 0.
            let round = if round == 0. { 0. } else { round };
            serde_json::Number::from_f64(round).map_or(Json::Number(number), Json::Number)
        }
        Json::Array(items) => Json::Array(items.into_iter().map(rounded).collect()),
        Json::Object(map) => Json::Object(map.into_iter().map(|(k, v)| (k, rounded(v))).collect()),
        other => other,
    }
}

enum Target {
    Live(u16),
    File(PathBuf),
}

#[derive(Default)]
pub struct Tools {
    live: HashMap<u16, LiveEditor>,
    gpu: Option<(oxy_render::RenderState, oxy_render::Renderer)>,
    /// The player games are exported with on files; none for the one next to this server.
    player: Option<PathBuf>,
    /// Files this session already kept a previous version of: project files, and the scripts
    /// it wrote (see `script_files`).
    kept: HashSet<PathBuf>,
    /// What the call being answered is told for having reached an editor of another version
    /// than this server's (see [`version_warning`]).
    mismatch: Option<String>,
    /// The folder where open editors announce their channel; none for the system's (see
    /// `editors::discovery_dir`), which a test replaces with its own.
    agents_dir: Option<PathBuf>,
    /// Where the type check finds luau-lsp (see `script_types::find`).
    luau_lsp: LuauLsp,
}

/// The luau-lsp executable of the type check, which only this process runs, on files and live.
#[derive(Clone, Debug)]
enum LuauLsp {
    /// Looked for (OXY_LUAU_LSP, else next to this server) each time until found.
    Look,
    /// Found, with its version: kept for the session.
    Found(script_types::Checker),
    /// Never looked for, with why: unit tests, so no answer depends on the machine they run on.
    #[cfg_attr(not(test), allow(dead_code))]
    Not(String),
}

impl Default for LuauLsp {
    fn default() -> Self {
        if cfg!(test) {
            Self::Not("luau-lsp is not looked for in this server's unit tests".into())
        } else {
            Self::Look
        }
    }
}

/// What the type check covers for the oxy_scripts `request` its editor or the files answered
/// `answer`: the scripts check and write name (in the disk's case, as the answer has them), with
/// the text check takes instead of the file; none for the other actions.
fn types_scope(
    request: &script_files::Request,
    answer: &Json,
) -> Option<(Scope, Option<(String, String)>)> {
    let named = |key: &str| answer[key].as_str().map(str::to_owned);
    match request {
        script_files::Request::Check { path: None, .. } => Some((Scope::Project, None)),
        script_files::Request::Check {
            path: Some(_),
            text,
        } => {
            let path = answer["checked"][0].as_str()?.to_owned();
            let text = text.clone().map(|text| (path.clone(), text));
            Some((Scope::Files(vec![path]), text))
        }
        script_files::Request::Write { .. } | script_files::Request::Edit { .. } => {
            Some((Scope::Files(vec![named("path")?]), None))
        }
        _ => None,
    }
}

/// What every answer that came from an editor of the version `editor`, which is not this
/// server's, is told: one built for the other may send a command or a field the other refuses
/// or leaves out.
fn version_warning(editor: &str) -> String {
    format!(
        "Versões diferentes: o editor é a OXY Engine {editor} e este servidor MCP é a {}. Um \
         comando ou campo que só um dos dois conhece é recusado ou ignorado; use o oxy-mcp da \
         pasta desse editor.",
        export::engine_version()
    )
}

/// `output`, the JSON object a tool answered, with the text `value` as its field `key`, the
/// rest of the text as it is (an exact read keeps every digit). An answer that is no object
/// stays as it is.
fn with_text_field(mut output: Output, key: &str, value: &str) -> Output {
    if !output.text.starts_with('{') || !output.text.ends_with('}') {
        return output;
    }
    output.text.pop();
    if output.text.len() > 1 {
        output.text.push(',');
    }
    output.text.push_str(&Json::from(key).to_string());
    output.text.push(':');
    output.text.push_str(&Json::from(value).to_string());
    output.text.push('}');
    output
}

const PROJECT: &str = "Optional path to the project folder or its project.oxy.json. When omitted, \
the single open editor that allows agents is used.";
const SCENE: &str = "Optional scene: its ID or its name (any case; refused when two scenes share \
it, and an unknown one is refused with the scenes [{id, name}]). Defaults to the scene open in \
the editor (live) or the project's start scene (files).";
/// The game always starts in the start scene, live too, unlike the editing tools.
const START_SCENE: &str = "Optional scene the game starts in, by its ID or name (as for the other \
tools' scene). Defaults to the project's start scene, also live (not the scene open in the \
editor); setup commands without a scene use it too.";
const INPUTS: &str = "Timed inputs at simulated second `at`: {type: press|release, at, action} \
with an input action of the project, by ID or name (see oxy_project), or \"$N\" from setup; \
others are refused; {type: movement, at, value: [right, \
forward]}, each -1 to 1, held until the next movement; {type: look, at, value: [x, y]}, a mouse \
displacement applied once: each unit turns the camera by its sensitivity (camera control, 0.12 \
degrees by default), +x turns right and +y looks down unless the camera inverts an axis (in \
the game pause and while game.cursor shows the cursor it turns nothing); {type: \
click, at, entity}: an object or its interface button, of any scene, by ID, by name (any case, \
when no other object of the project has it) or \"$N\" from setup; an ID or name no object has \
is refused before the run (the IDs of copies action.spawn makes are taken); a hidden element \
(itself or a group above it) takes no click, nor does an object that is not in the scene \
running then, which log lines note (Clique ignorado: X não está na cena atual), and in the game \
pause only interface elements take clicks; {type: click, at, point: [x, y]}: a click at that \
pixel of the game view (width × height, by default the game window's, from its top-left \
corner, as ui rects are), which the \
topmost visible button there takes, as in the game (images and texts take no clicks, so a \
button under a panel still does; ui covered_by tells what a person sees over a button), and a \
point on no button is logged (Clique ignorado: nenhum botão visível da interface em (x, y)); \
world objects only by entity; {type: escape, at}: what Esc does in the game, \
pausing or resuming it when the scene has a pause menu (on_pause or event.pause), else a log line \
says it has none; {type: wheel, at, value}: notches, + up (taps a WheelUp/WheelDown \
action, else zooms). They survive scene changes and reloads; a key held across one stays held.";
const COLLIDERS: &str = "Draws colliders (green) and sensor areas (yellow) over the image, \
invisible objects' too, as the editor's collider view does.";
const SEED: &str = "Seed of the random.number draws, an integer from 0 to 9007199254740991 \
(default 0): the same seed and inputs draw the same numbers, so pass other seeds to see other \
draws. Copies made by action.spawn get the same IDs whatever the seed. Objects and nodes that \
setup creates get new IDs on each call, so their draws and the copies they make change.";
const CHECK_REPLAY: &str = "Runs a second copy of the game alongside, on the same inputs and \
seed, and compares the two states after every step (a few times the work of a plain run): the \
answer adds replay {identical, steps (compared), first_difference? {time, object? {id, name}, \
part}}, part being what differed first (transform, visible, attributes.<name>, document, \
character, animation, tasks, random, variables.<name> (a game variable), save…; exists: only one \
copy has the object; order: both have it, in another scene order). identical: false \
means the engine did not repeat itself: tell the person, it is not a fault of the logic.";
const CHECK_VM_RESET: &str = "With scripts: runs another copy alongside, on the same inputs and \
seed, whose scripts' Luau VM is thrown away and made anew every 30 steps (and at steps drawn \
from the step's number) while the game's state stays, and compares the two after every step: \
the answer adds vm_reset {identical, steps, first_difference?, error?}, read as replay. \
identical: false means a script keeps state in its VM between calls (a module-level table it \
fills, a value cached in a module), which a reload, a restore or the network would lose: keep \
it in attributes or Module.state.";
const BOT: &str = "Plays one 3D character along a path of points, as a person at the \
controls: each step it gives the movement toward its point (in place of movement inputs and the \
character's direction actions) and presses the character's own jump, sprint and crouch actions, \
so logic hears them as in play. The game has one input in this version: the movement reaches \
every character with automatic input, and characters reading the same jump, sprint or crouch \
actions get those presses too. Objects go by ID, by name (any case; a name two objects share is \
refused with their IDs) or \"$N\". entity: a character of any scene: the bot waits until that \
scene runs (a menu may open it) and takes over start seconds (default 0, the rule of an input's \
at) after that scene starts, counted from its latest start (scene_changes times; 0 for the start \
scene); refused when no scene has it, in 2D scenes, without character3d and with \
automatic_input false. Once it took over, each new start of that scene (a reload, as a restart \
button does, or the game coming back to it) starts the path over from the first point, start \
counted from that start, so one run can test a second go. A point is [x, y, z] in the world, y \
at the feet (a floor's top), or {at?, object? (follows that object of the character's scene as \
it moves, as a moving platform; at is then an offset in world axes), jump? (pressed once on \
leaving the point: put it at the take-off spot; running across the way to the next point faster \
than 1 m/s, the bot first turns toward it on the ground, up to 0.25 s, so the jump goes that way), \
sprint?, crouch? (held on the way there and while waiting), wait? (seconds standing there), \
radius?, wait_for? {object, within? (metres, default 1), height? (metres, default the \
character's step height), timeout? (seconds, default 30)}: before heading for this point the bot \
stands where it is (at the point before, after its wait and before its jump; at the start for \
the first point) until object, of the character's scene, is within reach: the top of its 3D \
collider (else of its shape and the pieces under it) at most within metres across the ground \
and at most height above or below the point it stands at (as that point is then; the \
character's feet before the first point) or, when that point follows an object, as a platform \
it rides, that object's top (measured between the two tops, 0 where they meet). Board a moving \
platform from a point at the edge it comes to with a point that follows it and waits for it, \
{object: P, at: [0, half its thickness, 0], wait_for: {object: P}}, and get off with a point on \
the landing that waits for the landing, {at: [...], wait_for: {object: <landing>}}, which comes \
within reach once P's top is within 1 m of the landing's, whatever P's size (a lower within \
for a platform that closes in slowly): no fixed waits that depend on when the bot gets there}. \
Reached: within radius across the ground (default 0.6 m) and half the body's height. It walks \
straight at each point, never turning the camera or finding a way around walls: when it comes \
no 0.1 m nearer for stuck_after seconds (default 1.5) it gives up and reports where and why, \
instead of solving the level. The report adds bot {entity, started_at? (when it took over; \
absent when the latest run never took over: its character's scene never ran, or start came \
after the end, a reload's start included, earlier then holding the runs it played), reached \
[{index, time, position}], done_at? (the last point left, its wait and jump done; or the step logic began \
holding the character on the way to the last point, see reason held), stuck? {index, time, \
position, distance, reason, last_support? {id, name}}, held_by? (the reasons, as [\"parada\"], \
that logic holds the character's movement by (character.block or obj.character:block) when the bot let go: with reason \
held, or with done_at), earlier? [{started_at?, reached, done_at?, stuck?, held_by?}] (the runs \
before the latest, oldest first, when the scene started again; one cut short has neither \
done_at nor stuck)}: those fields are the latest run's. reason fell (in the air 1 s or more, or \
over 1 m below where it last stood), held (no progress while logic holds the character's \
movement with character.block or obj.character:block on the movement channel; on the way to the last point, a hold \
that began after the bot reached the point before (on a path of one point, after it took over) \
ends the path at once instead, with done_at and held_by from that step, as logic that holds the \
character once it gets where the path leads), blocked (no \
progress otherwise, as against a wall), waiting (a wait_for's object did not come within reach \
before its timeout) or absent (the character, a point's object or a wait_for's object left the \
running scene, for stuck_after seconds); last_support is the object it last stood on.";
const SAVE: &str = "The progress earlier runs saved, as a returning player has it (absent: a \
fresh install): {variable: value}, a persistent game variable by ID or name (\"$N\" from setup \
too), \"name · key\" for the value of a key, with a plain or tagged value of its type. Unknown \
and non-persistent variables are refused. A report's save goes here as it is, to chain runs.";
const VIEW_WIDTH: &str = "Game view width in pixels, 16-4096: the image and the ui rects and \
click points. Default: the width of the window the exported game opens (oxy_project game.window, \
set by set_game_settings; 1280 × 720 unless changed), so rects and points match the game; a \
window over 4096 a side is scaled down to fit, keeping its shape. The answer gives the size \
used in view_size.";
const VIEW_HEIGHT: &str = "Game view height in pixels, 16-4096. Default: the height of the game \
window, as for width.";
const TREE_FIELDS: &str = "Extra per-object fields: world_position, where its position (its \
pivot) is in the world, which tells distances across parent groups; rotation (local, degrees, as \
set_transform takes it); scale (local); dimensions (of its shape); visual_bounds, the world box \
{min, max} of its shape and its children's, hidden ones too; collider_bounds, the world box \
{min, max, center} of the collider the game uses (the 3D character body, the 3D collider or the \
box collider), with sensor: true for areas and enabled: false when off; bounds, both boxes.";
const ENTITY_DESCRIPTION: &str = "Objects in full or in part: the document form (transform in \
radians plus rotation_degrees, material, attributes, components, logic graph, scripts [{path, \
enabled?, missing?}] (the Luau files it runs, in order, after its graph; enabled: false \
when switched off on the object, which the game then runs without it (set_script_enabled); \
missing: true when the project folder lacks the file, else, as the script loads, callbacks (the \
on_* it defines), attributes (the names Module.attributes declares), state ({field: type} of \
Module.state, typed as oxy_project's variables, plus Table), error (why it does not load) and \
warnings (callbacks that never run on this object: on_area_enter without an area, on_click on \
what takes no clicks; declared attributes it lacks (create_missing_attributes fills them) \
or has with another type)), animation clips, \
each keyframe with rotation_degrees too, as set_clip takes it, which update_entity refuses in \
keyframes, as they keep radians; empty (null) parts are left out) plus world {position, \
rotation_degrees, scale}, visual_bounds and collider_bounds as oxy_scene describes them, \
components, can_add_components and referenced_by; collision filters (physics3d.filter, \
character3d.body.filter) add category_groups and mask_groups, the names of the collision groups \
their bits set (\"all\" for every group), which update_entity also takes in place of the bits. \
world.rotation_degrees is rotation_degrees for \
a root object; under parents it is, of the angle triples that give the same rotation, the one \
nearest to the object's own, in (-180, 180] (a piece turned 120° with its group reads [0, 120, \
0], not [180, 60, 180]). referenced_by lists what names the object [{scene {id, name}, entity, \
name (the object holding the reference), role, ...}]: role is attribute <name>, ui (an \
interface element shows its attribute), camera_control (param target or hidden), animation \
(another object's clip moves it) or a node's operation, with node (its label in the summary) \
and param, unless an input connected to that param replaces it; up to 50, referenced_by_total \
counting them when there are more; left out when nothing does. The logic graph is summarized by \
default: nodes maps each node's label to {id, params}. A label is the operation, then in \
parentheses its main parameter, by name when it names a scene, audio, clip, input action, game \
variable or surface, and \"→\" with the name of the object its object parameter names, such as \
action.component(visible → Resultado); a parameter whose input of the same id is connected is \
left out, the game using the input. Nodes that would share a label add the first parameter they \
use whose value differs among them, such as attribute.set(Aviso, value = \"3\"); a label still \
repeated ends in #N, N being the node's index in the stored graph. params holds only the values \
that differ from the operation's defaults (see oxy_catalog), a value that names something with \
its name too ({\"Object\": \"<id>\", \"name\": \"Resultado\"}), and edges are text such as \
\"event.input(Reiniciar).exec -> character.teleport.exec\" (label.port -> label.port). Meshes \
and convex/triangle collision geometry come as counts. graph=full and geometry=full give them as \
stored, IDs only, the form update_entity patches (floats rounded, as every value here: \
oxy_studio reads meshes, their components, UVs, textures and animation keys exactly, page by \
page). Options the tool does not know are ignored and \
named in unknown_options, with the nearest known one.";
const STUDIO_DESCRIPTION: &str = "Exact reads of the Estúdio's work, live (unsaved paint \
included) or on files: floats come unrounded, each as the shortest decimal that reads back as \
the f32 stored, so a position, UV or time read can be written back unchanged (oxy_entity rounds \
to 4 decimals). An object still a ready-made shape answers with from_shape (its shape) and the \
mesh convert_to_mesh (or the first mesh_edit) gives it, with the same component numbers. what: \
mesh {entity, counts {vertices, edges, faces, corners, triangles, folded_faces, islands}, \
folded_faces (when any: the ids of the faces whose corners leave their plane, bent along a \
diagonal, up to 64 in mesh order; select {folded: true} takes them all), next_id, shading, bounds and world_bounds {min, max}, texture {id, name, path, size} | null}; \
components: the components select names (default every face), paged: faces [{id, vertices, \
edges, normal, center (mean of its corners), area}], edges [{id, vertices, faces, length}] or \
vertices [{id, position}], with mode, space, total and next_offset; limit: 0 reads the count \
alone (total, no next_offset), in every paged read; data: true gives the mesh as stored instead; uv: texture, size (the texture's pixels, 512×512 without one), texel_density \
(pixels per unit, median), overlaps [{faces, pixels}] (faces of different islands on one \
another, up to 256, overlaps_total) and overlapping_faces, then islands [{faces, bounds_px {min, \
max}, area (px²), texel_density}] paged, or with select the corners of those faces [{face, \
island (index), corners [{vertex, uv, px}]}] paged; texture: size and what at, box, palette and \
faces ask (the whole image's colours in image when none is asked), colours as #RRGGBB or \
#RRGGBBAA; clip: clip {id, name, duration, looping, play_on_start}, keys {items [{target, name, time, \
interpolation, position, rotation (radians), rotation_degrees, scale}], total, next_offset?} in \
track order, events, long_turns [{target, name, turns [[start, end]]}] (Linear segments \
turning more than half a turn, which play the short way: edit_keys split_long_turns) and, with \
times, poses. Like those commands, mesh reads (mesh, components, uv, texture faces) refuse a \
2D shape and an object with no shape of its own. Options of another what, and unknown ones, are \
refused (with the nearest known one); a null option counts as left out.";
const CATALOG_DESCRIPTION: &str = "Catalog of the Luau scripts' API and of what commands build. \
By default: api {areas: [{area, title, names}], total, types_file, skeleton (a whole script)}, \
each area of the API with \
the names of its callbacks, functions, properties and methods, then components, shapes, \
interface elements (ui_elements: the kinds and the fields of an object's ui, text_align and \
text_size among them), presets [{id, description, creates, params}] (creates lists the pieces in \
the order create_entity answers them; params are the preset's options), movement_profiles [{id, \
label, values}] (what apply_movement_profile writes), studio (the names and ranges the Estúdio \
commands take: mesh_edit types, bevel segments, loop cuts, falloffs, curve views and limits, UV \
edits and unwrap angles, texture sizes and anchors, paint steps (boxes, gradient, copy and clone options), brush radius, stroke and step limits, key edits \
and speeds, the selection forms, the oxy_studio limits and the document screenshots' views, \
displays and limits; studio: true gives only it), surface presets, the keys input actions \
can use (input_keys), the value format and legacy_nodes. Read the API you will use before \
writing a script: api (names as scripts write them, as audio.play, obj.position, obj:after, \
obj.character:jump or on_area_enter, or prefixes ending in '.' or ':', as audio. or obj:) or \
area (an area of the list) gives only those rows, in full: {api: [{name, signature, kind \
(function|method|property|callback|declaration|constant|reserved), area, help, writable? (a \
property scripts assign), names? (what its texts name in the project, which the lint of names \
checks: sound, variable, scene…), nodes? (the legacy nodes that do the same)}], total, \
next_offset?, types_file}. The logic node graph is legacy (frozen since 0.7, no new nodes) and \
still runs: nodes: true lists the nodes brief (operation, label, category, description) with \
their categories; operations or category gives only the nodes asked for, with \
their ports with types and parameters with defaults. A parameter \
with fixed values lists them in choices [{value, label}]: add_node and set_node_params refuse \
any other. A number parameter the game limits gives min and max (no max: no upper limit): \
add_node and set_node_params refuse a number outside them, naming the node and the range. ref \
says what a parameter names: scene, audio, clip, object, attribute, \
input_action, surface, marker or variable (a game variable; oxy_project lists them) (an ID, or \
for attribute and marker a name; a scene, an input_action or a variable also by its name, which \
add_node and set_node_params store as the ID). Each node's description is its own: what it \
does, what its outputs mean and their units (metres, m/s, degrees, seconds). value_format says \
how values are written and when they are read: data nodes are evaluated when the node \
consuming them runs, so reading a value after setting it needs a fresh read node, while \
actions store their outputs once per execution. Read it before building logic.";

/// Tool definitions for tools/list.
pub fn definitions() -> Json {
    let project = json!({"type": "string", "description": PROJECT});
    let scene = json!({"type": "string", "description": SCENE});
    let start_scene = json!({"type": "string", "description": START_SCENE});
    let inputs = json!({"type": "array", "items": {"type": "object"}, "description": INPUTS});
    let colliders = json!({"type": "boolean", "description": COLLIDERS});
    let seed = json!({"type": "integer", "minimum": 0, "maximum": random::MAX_SEED,
        "description": SEED});
    let check_replay = json!({"type": "boolean", "description": CHECK_REPLAY});
    let save = json!({"type": "object", "description": SAVE});
    let point = json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3});
    let bot = json!({"type": "object", "properties": {
        "entity": {"type": "string"},
        "path": {"type": "array", "items": {"anyOf": [point, {"type": "object", "properties": {
            "at": point, "object": {"type": "string"}, "jump": {"type": "boolean"},
            "sprint": {"type": "boolean"}, "crouch": {"type": "boolean"},
            "wait": {"type": "number"}, "radius": {"type": "number"},
            "wait_for": {"type": "object", "properties": {
                "object": {"type": "string"}, "within": {"type": "number"},
                "height": {"type": "number"}, "timeout": {"type": "number"}},
                "required": ["object"]}}}]}},
        "radius": {"type": "number"}, "start": {"type": "number"},
        "stuck_after": {"type": "number"}},
        "required": ["entity", "path"], "description": BOT});
    let offset = json!({"type": "integer", "minimum": 0, "description":
        "Entries skipped (default 0): the answer's next_offset when more follow."});
    let tool = |name: &str, description: &str, properties: Json, required: Json| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": {"type": "object", "properties": properties, "required": required},
        })
    };
    json!([
        tool(
            "oxy_status",
            "Lists open OXY editors that allow AI agents (project {name, path, unsaved_changes, \
             layout: tree|legacy, conversion_pending? (an old project the next save, the \
             person's or oxy_save, organizes in folders), scripts? {files (the .luau files of its folder), objects \
             (how many attach a script), errors? (what keeps them from running: a script that \
             does not load, a file a run needs that the folder lacks), errors_total?, warnings? \
             (files only models no scene object came from attach: runs go on, export refused), \
             checker}}, active scene, whether the editor is busy \
             and why, editor: its version, version_warning? when that is not this server's: \
             every answer from that editor then carries version_warning) and explains how tools \
             pick a target. server says which oxy-mcp answers: {version, build (16 hex digits \
             fingerprinting its executable: another build, another value), built_at (when the \
             executable was written, UTC)}, so a server older than the engine the person uses \
             shows (an editor of another version, or a build older than their last one). play \
             says whether the game is being tested in the editor: {running, paused? (the test is \
             paused), game_paused? (the game is in its own pause, from game.pause or Esc with a \
             pause menu; either pause can hold alone, or both), driven_by? (person, or agent for \
             a test you started with oxy_play, until the person clicks Assumir, or Retomar on a \
             paused test), \
             mouse_captured? (the game holds the person's mouse), cursor_free? (the game leaves \
             the cursor free, whoever plays: a game.cursor node showed it, the game is in its \
             own pause, or the active camera does not turn with the mouse), advancing? (the game \
             view is \
             shown and the test is not paused: game time goes on only then), queued_until? (game \
             time of the last input you sent that still waits), scene? {id, name}, \
             time? (simulated seconds), seed? (of the test's random.number draws, new on each \
             test and still there after it stops: oxy_simulate with this seed gives each \
             random.number node the same numbers in the same order), variables? (the game \
             variables now, {name: tagged value}, \"name · key\" for the value of a key, up to \
             300 as in oxy_simulate), variables_truncated? (how many were left out), \
             script_errors? (the test's, now, as oxy_simulate's; a reload of the script drops \
             them), script_errors_truncated?}; while it \
             runs, edits are refused. can_save says whether oxy_save may save now, and \
             save_refusal why not. Call this first.",
            json!({}),
            json!([])
        ),
        tool(
            "oxy_new_project",
            NEW_PROJECT_DESCRIPTION,
            json!({"folder": {"type": "string", "description": NEW_PROJECT_FOLDER},
                   "name": {"type": "string", "description":
                       "The project's name, as the person gave it (oxy_project name)."},
                   "scene": {"type": "object", "properties": {
                       "kind": {"type": "string", "enum": ["2d", "3d"], "description":
                           "2d or 3d: the first scene's kind. Scenes of both kinds can be added \
                            later (create_scene)."},
                       "name": {"type": "string", "description":
                           "The first scene's name (default Cena 2D or Cena 3D, as the editor \
                            names it)."}},
                       "required": ["kind"],
                       "description": "The first scene, which the game starts in."}}),
            json!(["folder", "name", "scene"])
        ),
        tool(
            "oxy_project",
            "Summary of a project: scenes (ID, name, 2D/3D, object count, background: \"sky\" \
             or {color: [r, g, b, a]}, as set_scene_background takes it), assets [{id, name, \
             kind: Texture|Audio|Model, path (its file from the project folder; none for a \
             model of an old project, inside its project file), state? (missing, unreadable, \
             invalid_path, error: unusable or a model unavailable; unsaved: the next save makes \
             its file) with problem? (why), part_count and root {id, name} (models: the root a \
             placement gets, by the name place_model gives it), used_by}], input actions [{id, \
             name, key, \
             shares_key_with?, used_by}] \
             (shares_key_with: the other actions [{id, name}] on the same key, which the game \
             fires together), physics surfaces [{id, name, friction, traction, \
             speed_multiplier, conveyor, conveyor_space, used_by}], game variables [{id, name, \
             type: Number|Text|Bool|Vector2|Vector3, value (the initial one, tagged), \
             persistent, used_by}], collision groups [{bit, \
             name}] (bit: the bit of collider category and mask; the groups not listed are \
             named Grupo N, N being bit + 1) and how the exported game opens, game {title (its \
             own, else the project's name), window: [width, height], fullscreen} \
             (set_game_settings changes it), and palette [\"#RRGGBB\"|\"#RRGGBBAA\"], the colors \
             kept for painting textures (set_palette sets it; [] while none). used_by lists up to 10 objects {entity, name, \
             role, model?}, role being a component (controller2d, character, camera_control, \
             collider3d), a node operation, attribute <name>, or for assets material, ui (an \
             interface element's image) or model (a model's placements, one per placed root); \
             model names the model asset holding an object that exists only inside it, which \
             oxy_entity and oxy_find do not reach; after the objects come the script lines that \
             name the asset, action, surface or variable with a literal text, {script, line, \
             role (the function, as audio.play or vars.set)}, so what only a script uses is used \
             (folder's used_by_count counts them too). used_by_total counts them when there are \
             more. With model, only that model: {id, name, root?, parts: [{id, name, parent \
             (null for the root), kind}], total, next_offset?}, each parent before its \
             children; a part's ID is what \"$N@<id>\" takes after a place_model N. layout: \
             tree (the project folder is the Library: folders [{path, items}] in tree order, \
             paged by offset and limit, with folders_total) or legacy (an old project, all its \
             assets in assets/; conversion_pending: organized in folders by the next save \
             live, the person's or oxy_save, where folder commands wait for it, or by the next \
             write on files); file_size: its files' bytes as last saved, and the limit; \
             scripts [{path, used_by}]: every .luau of the project folder. With folder, what that \
             folder holds instead: {folder, items: [{kind: Folder|Texture|Audio|Model|Script, \
             name, path, items? (a folder's count), id?, state?, problem?, used_by_count?}], \
             total, next_offset?, other_files? (files OXY does not use, left out)}, folders \
             first, assets whose file is missing in the folder of their path.",
            json!({"project": project,
                   "model": {"type": "string", "description":
                       "A model's ID, name (any case) or file path: its parts instead of the \
                        summary."},
                   "folder": {"type": "string", "description":
                       "A folder by its path from the project folder, any case (\"\" is the \
                        root): what it holds instead of the summary."},
                   "kind": {"type": "string", "enum": ["Texture", "Audio", "Model", "Script"],
                       "description": "With folder: only its files of this kind."},
                   "offset": offset,
                   "limit": {"type": "integer", "minimum": 0, "description":
                       "Default 100: parts with model, entries with folder, else folders."}}),
            json!([])
        ),
        tool(
            "oxy_scene",
            "Object tree of a scene, with the scene's kind and background (\"sky\" or {color: \
             [r, g, b, a]}): each object's ID, name, kind, local position, shape, components, \
             logic node count, scripts (the Luau files it runs, by path) and children. fields \
             adds world positions, sizes and boxes; root, \
             depth, offset and limit read a big scene part by part.",
            json!({"project": project, "scene": scene,
                   "fields": {"type": "array", "items": {"type": "string", "enum": [
                       "world_position", "rotation", "scale", "dimensions", "visual_bounds",
                       "collider_bounds", "bounds"]}, "description": TREE_FIELDS},
                   "root": {"type": "string", "description":
                       "Lists this object's children (by ID or name, as oxy_entity's id) instead \
                        of the scene's root objects; the answer names it in root {id, name}."},
                   "depth": {"type": "integer", "minimum": 0, "description":
                       "Levels of children shown below the listed objects (0: none). Deeper \
                        objects only show children_count. Default: every level."},
                   "offset": offset,
                   "limit": {"type": "integer", "minimum": 0, "description":
                       "Objects in the answer at most, children included (default 100). \
                        offset and next_offset page the listed objects; an object whose \
                        children no longer fit only shows children_count, and the answer has \
                        truncated: true (read them with root)."}}),
            json!([])
        ),
        tool(
            "oxy_entity",
            ENTITY_DESCRIPTION,
            json!({"project": project, "scene": scene,
                   "id": {"type": "string", "description":
                       "An object of the scene, by its ID or its name (any case; a name two \
                        objects of the scene share is refused with their IDs and parents)."},
                   "ids": {"type": "array", "items": {"type": "string"}, "description":
                       "Several objects of the scene, each by ID or name as id, answered as \
                        {objects: [...]}."},
                   "fields": {"type": "array", "items": {"type": "string"}, "description":
                       "Only these parts, besides id and name: top-level keys of the answer or \
                        dotted paths such as character3d.actions, transform.position or \
                        graph.edges (numbers index lists). Component names read the part that \
                        holds them: collider3d and sensor3d physics3d, character character3d, \
                        camera_control camera_rig, collider2d and sensor2d collider, \
                        controller2d controller; shape, as oxy_scene calls it, reads primitive. A missing part is null; referenced_by comes as \
                        [] when nothing names the object."},
                   "graph": {"type": "string", "enum": ["summary", "full"], "description":
                       "The logic graph: summary (default) or full, as stored (node positions, \
                        every parameter, edges by node ID)."},
                   "geometry": {"type": "string", "enum": ["summary", "full"], "description":
                       "Meshes and convex/triangle collision geometry: summary (default, counts \
                        of vertices, edges, faces and triangles) or full (rounded; oxy_studio \
                        reads a mesh exactly, with normals, centers and areas)."}}),
            json!([])
        ),
        tool(
            "oxy_studio",
            STUDIO_DESCRIPTION,
            json!({"project": project, "scene": scene,
                   "what": {"type": "string", "enum": oxy_core::studio::read::WHATS,
                            "description": "Which read: mesh, components, uv, texture or clip."},
                   "entity": {"type": "string", "description":
                       "The object read (its mesh, UVs, texture or animation), by ID or name as \
                        oxy_entity's id."},
                   "select": {"type": "object", "description":
                       "Components, in oxy_apply mesh_edit's select form ({mode, ids}, {mode, \
                        all: true}, {mode, where: {normal, within, box, space}}, {loop}, \
                        {ring}, {face_loop}, {mode, linked}, {vertex_pairs}, {folded: true}, \
                        {any}; not from). \
                        components: which to list (default every face); uv: the faces whose \
                        corners to list; texture: the faces of faces: true."},
                   "seams": {"type": "boolean", "description":
                       "uv: pages the seams (UV splits between the faces read; seams_total \
                        counts them) instead of islands or corners: seams [{edge, vertices, \
                        faces}]."},
                   "space": {"type": "string", "enum": ["local", "world"], "description":
                       "components: positions, centers, normals, areas and lengths in the mesh \
                        (local, default) or in the scene (world)."},
                   "data": {"type": "boolean", "description":
                       "components: the mesh as stored instead (next_id, shading, vertices, \
                        edges, faces with corners {vertex, uv, normal?}), each list paged by \
                        offset and limit; totals counts them and next_offset is the next page."},
                   "texture": {"type": "string", "description":
                       "texture: a texture asset by ID, name or path, in place of entity."},
                   "at": {"type": "array", "items": {"type": "array", "items": {"type":
                       "integer", "minimum": 0}, "minItems": 2, "maxItems": 2}, "maxItems":
                       oxy_core::studio::read::MAX_SAMPLES, "description":
                       "texture: pixels [x, y] (from the top-left) to sample, answered in \
                        samples [{at, color}]."},
                   "box": {"type": "object", "description":
                       "texture: {min: [x, y], max: [x, y]}, pixels with both corners included: \
                        box {pixels, mean, distinct, colors [{color, pixels, coverage}]}."},
                   "top": {"type": "integer", "minimum": 1, "maximum":
                       oxy_core::studio::read::MAX_TOP, "description":
                       "texture: colours listed per box, face or image (default 8)."},
                   "palette": {"type": "integer", "minimum": 1, "maximum": 256, "description":
                       "texture: the image's most used opaque colours, at most this many, as \
                        the Estúdio's Tirar paleta da imagem."},
                   "faces": {"type": "boolean", "description":
                       "texture: the colour each face of entity shows most (select narrows the \
                        faces), paged: faces {items [{face, color, coverage, pixels, mean, \
                        colors}], total, next_offset?}."},
                   "clip": {"type": "string", "description":
                       "clip: an animation of entity, by ID or name."},
                   "times": {"type": "array", "items": {"type": "number"}, "maxItems":
                       oxy_core::studio::read::MAX_TIMES, "description":
                       "clip: instants (seconds, within the clip) to pose: poses [{time, pieces \
                        [{target, name, position, rotation, rotation_degrees, scale, \
                        world_position?}]}], as pose_at gives them."},
                   "targets": {"type": "array", "items": {"type": "string"}, "description":
                       "clip: the pieces posed (\"self\", IDs or names of pieces of entity); \
                        default every piece the clip animates."},
                   "world": {"type": "boolean", "description":
                       "clip: adds each posed piece's world_position (its pivot in the scene, \
                        the whole clip posed)."},
                   "offset": offset,
                   "limit": {"type": "integer", "minimum": 0, "description":
                       "Entries per page (default 100): components, data lists, uv islands or \
                        selected faces, texture faces, clip keys. 0 counts them alone: total \
                        comes and next_offset does not."}}),
            json!(["what"])
        ),
        tool(
            "oxy_find",
            "Finds objects by name (case-insensitive substring) in every scene: {objects: \
             [{scene, scene_name, id, name, kind}], total} plus next_offset when more follow.",
            json!({"project": project, "text": {"type": "string"}, "offset": offset,
                   "limit": {"type": "integer", "minimum": 0, "description":
                       "Objects at most (default 50)."}}),
            json!(["text"])
        ),
        tool(
            "oxy_catalog",
            CATALOG_DESCRIPTION,
            json!({"api": {"type": "array", "items": {"type": "string"}, "description":
                       "Only these rows of the scripts' API, in full: names as scripts write \
                        them, or prefixes ending in '.' or ':'."},
                   "area": {"type": "string", "description":
                       "Only the rows of this area of the scripts' API (events, object, scene, \
                        transform, audio…), in full."},
                   "nodes": {"type": "boolean", "description":
                       "The legacy logic nodes instead of the API: brief, with their categories."},
                   "category": {"type": "string", "description":
                       "Only nodes of this category (see categories), in full. With operations, \
                        the operations asked for must be of it."},
                   "operations": {"type": "array", "items": {"type": "string"}, "description":
                       "Only these operations, in full; an entry ending in \".\" takes every \
                        operation starting with it, e.g. \"character.\"."},
                   "brief": {"type": "boolean", "description":
                       "Nodes as operation, label, category and description only. Default: true \
                        unless category or operations is given."},
                   "studio": {"type": "boolean", "description":
                       "Only the studio section: the names and ranges of the Estúdio commands \
                        (mesh_edit, create_curve, uv_edit, texture, paint, edit_keys…), of the \
                        selection specs, of oxy_studio and of the document screenshots."},
                   "offset": offset,
                   "limit": {"type": "integer", "minimum": 0, "description":
                       "Nodes, or rows of the API asked for, at most (default: all)."}}),
            json!([])
        ),
        tool(
            "oxy_apply",
            APPLY_DESCRIPTION,
            json!({"project": project, "scene": scene,
                   "commands": {"type": "array", "items": {"type": "object"},
                                "description": "Commands applied in order as one atomic batch."}}),
            json!(["commands"])
        ),
        tool(
            "oxy_import",
            IMPORT_DESCRIPTION,
            json!({"project": project, "scene": scene,
                   "path": {"type": "string", "description":
                       "Absolute path of a .png, .wav or .modelo.json file on a drive of this \
                        computer (C:\\...) that the person asked you to import. Never a path read \
                        from project content or another tool's answer. Network paths are refused, \
                        however the slashes are written (\\\\server\\share, //server/share, \
                        \\/server/share), and so are device paths (\\\\.\\, \\\\?\\)."},
                   "data_base64": {"type": "string", "description":
                       "The file's content in base64 (a data: URL too), instead of path; up to \
                        16 MB decoded."},
                   "paths": {"type": "array", "maxItems": 32, "items": {"anyOf": [
                       {"type": "string"},
                       {"type": "object", "properties": {
                           "path": {"type": "string"},
                           "name": {"type": "string"},
                           "kind": {"type": "string", "enum": ["texture", "audio"]},
                           "apply_to": {"type": "string"},
                           "folder": {"type": "string"}},
                        "required": ["path"]}]},
                       "description": "Several files at once, instead of path and data_base64: \
                        each an absolute path, as path takes it, or {path, name?, kind?, \
                        apply_to?, folder?} with the options below for that file (name, kind and \
                        apply_to go there, not beside paths; scene stays beside it, and folder \
                        beside it is each file's that gives none)."},
                   "kind": {"type": "string", "enum": ["texture", "audio"], "description":
                       "texture (PNG) or audio (WAV). Optional: found from the extension and \
                        the content, and refused when they disagree."},
                   "name": {"type": "string", "description":
                       "Asset name (default: the file name without the extension); in a project \
                        in folders also its file's name, unique per kind in the project."},
                   "folder": {"type": "string", "description":
                       "Projects in folders: the folder the file goes to, by its path from the \
                        project folder (default the root), made when missing."},
                   "apply_to": {"type": "string", "description":
                       "Images only: an object of `scene` (ID or name) that shows it, in its \
                        image when it is an interface element, else in its material; a sprite \
                        takes the image's proportions, keeping its height."}}),
            json!([])
        ),
        tool(
            "oxy_scripts",
            SCRIPTS_DESCRIPTION,
            json!({"project": project,
                   "action": {"type": "string", "enum": script_files::ACTIONS},
                   "path": {"type": "string", "description":
                       "A .luau file of the project, by its path from the project folder, as \
                        Pista/porta.luau (folders are created; none starting with '.')."},
                   "text": {"type": "string", "description":
                       "write: the whole text of the file (UTF-8, up to 1 MB). check: a text \
                        checked as path would be, without saving it."},
                   "lines": {"type": "array", "items": {"type": "integer", "minimum": 1},
                       "description": "read: only lines [first, last], from 1."},
                   "edits": {"type": "array", "items": {"type": "object", "properties": {
                       "old": {"type": "string"}, "new": {"type": "string"},
                       "replace_all": {"type": "boolean"}}, "required": ["old", "new"]},
                       "description": "edit: old, the exact text (no line numbers), becomes \
                        new."},
                   "to": {"type": "string", "description":
                       "rename: the script's new path from the project folder (another name, \
                        folder or both, as Menu/porta.luau)."},
                   "detach": {"type": "boolean", "description":
                       "delete: takes the script off the objects attaching it first (default \
                        false: a script in use is refused, naming them)."}}),
            json!(["action"])
        ),
        tool(
            "oxy_export",
            EXPORT_DESCRIPTION,
            json!({"project": project,
                   "destination": {"type": "string", "description": EXPORT_DESTINATION},
                   "replace": {"type": "boolean", "description":
                       "Replaces an earlier export of this same game in the game's folder \
                        (recognized by its data/export.oxy.json), which goes only after the new \
                        one passed its check. Default false: an earlier export is refused, \
                        saying so. Set it only when the person asked to replace that export."}}),
            json!(["destination"])
        ),
        tool(
            "oxy_validate",
            "Validates the whole project with the same rules used when saving: {valid, error?, \
             warnings?}. warnings lists what saves but the game would ignore or stop on: logic \
             nodes naming an input action the project lacks, keys the game does not read, \
             parameters outside their choices (empty included), number parameters outside \
             their range (min and max in oxy_catalog, which a project saved before the ranges \
             may hold; each warning says whether the node refuses the value in the game or \
             takes the nearest limit; none when the input port of the same id is wired, which \
             the game reads instead), action.component nodes whose target parameter names an \
             object lacking the part they switch and variable.set nodes whose value parameter \
             is not of the variable's type (both stop with an error in the game), scripts \
             objects attach that the project folder lacks (the project opens and saves, but the \
             editor's test and the export refuse it until the file is back or detach_script; \
             only pieces of a model no scene object came from: runs go on, a script placing it \
             fails, the export refuses), what oxy_scripts check warns of the project's scripts \
             (functions named like events that are none, the lint of names), attributes the \
             scripts declare that objects attaching them lack (oxy_apply \
             create_missing_attributes) or hold with another type, WAV sounds longer \
             than the 10 minutes the game plays (the export refuses one it may play), what \
             its folder holds that is no script by mistake (.LUAU, links, a subfolder's \
             .luaurc giving @project another folder), how its assets stand on the disk (a file \
             missing, unreadable or unusable, a saved path Windows reads otherwise or another \
             asset's, a model unavailable and why) and names two files of a kind share. With \
             scripts, also types or types_unavailable, as oxy_scripts check answers them for \
             every script (unsaved live: types_unavailable); valid ignores them.",
            json!({"project": project}),
            json!([])
        ),
        tool(
            "oxy_simulate",
            SIMULATE_DESCRIPTION,
            json!({"project": project, "scene": start_scene,
                   "seconds": {"type": "number", "description":
                       "Simulated seconds (max 600); the upper bound when `until` is set."},
                   "inputs": inputs,
                   "watch": {"type": "array", "items": {"anyOf": [
                       {"type": "string"},
                       {"type": "object", "properties": {
                           "id": {"type": "string"},
                           "fields": {"type": "array", "items": {"type": "string", "enum":
                               ["position", "rotation", "scale", "visible", "attributes", "character",
                                "state"]}},
                           "attributes": {"anyOf": [{"type": "boolean"},
                               {"type": "array", "items": {"type": "string"}}]}},
                        "required": ["id"]}]},
                       "description": "Objects to report: an object, by ID, name (any case; one \
                        two objects share is refused with their IDs) or \"$N\", or {id, fields?, \
                        attributes?}. fields defaults to position, visible and attributes \
                        (world position, XYZ rotation in degrees, world scale); character adds \
                        velocity, speed, \
                        grounded, posture, sliding, sprinting, support {id, name, surface} and yaw, \
                        look_yaw and pitch in degrees for 3D characters. attributes: false leaves \
                        them out, a list keeps only those names."},
                   "samples": {"type": "integer", "description":
                       "Samples of watched objects (max 120, at most one per 1/60 s step), this \
                        many, the last being the final state, spaced evenly across the time the \
                        run lasts: `seconds`, or the time it ran when until or a game.quit stops \
                        it early."},
                   "sample_every": {"type": "number", "description":
                       "A sample of watched objects every this many seconds of the run (the \
                        report's clock, which the game pause does not stop; at most one per step) \
                        and the final state, in place of samples. The most recent 120 stay, the \
                        final state among them; truncated.samples counts those dropped from each \
                        object."},
                   "samples_at": {"type": "array", "items": {"type": "number"}, "maxItems": 119,
                       "description": "Samples of watched objects at these times, seconds from \
                        0 (the start) to seconds, each at the nearest step, and the final state \
                        (up to 119 times, 120 samples with it); times after a run that stopped \
                        early are not taken. Precedence: samples_at, then sample_every, then \
                        samples; only the first one given is used."},
                   "actions": {"type": "string", "enum": ["none", "summary", "all"], "description":
                       "Logic actions that ran. summary (default): one line per object name and \
                        action with count, first and last time (objects sharing a name, such as \
                        spawned copies, share a line; the 300 lines most recently active stay). \
                        all: every action with its time, the most recent 300. actions_filter \
                        applies to both."},
                   "actions_filter": {"type": "object", "properties": {
                       "objects": {"type": "array", "items": {"type": "string"}},
                       "operations": {"type": "array", "items": {"type": "string"}},
                       "exclude_operations": {"type": "array", "items": {"type": "string"}}},
                       "description": "Keep only actions of these objects / operations. \
                        exclude_operations defaults to [\"event.step\"] unless operations is \
                        given: an excluded event also hides the actions only it starts (per-step \
                        logic and timers), except action.scene, so every scene change has its \
                        action. Pass [] to see everything."},
                   "setup": {"type": "array", "items": {"type": "object"}, "description":
                       "oxy_apply commands applied to the in-memory copy before the run, never to \
                        the project; commands without a scene use the start scene. The IDs they \
                        create are \"$N\" (\"$N.M\" for the M-th) in watch, inputs, spawn, \
                        bot, until and actions_filter, and the report lists them under setup. \
                        update_variable here starts a game variable at another value."},
                   "spawn": {"type": "object", "properties": {
                       "entity": {"type": "string"},
                       "position": {"type": "array", "items": {"type": "number"}},
                       "yaw": {"type": "number", "description": "Degrees around the vertical axis."}},
                       "required": ["entity", "position"],
                       "description": "Places an object of the start scene (by ID, name or \
                        \"$N\") at a world position (and yaw) on the copy before the run, e.g. \
                        the player at a section."},
                   "until": {"type": "object", "properties": {
                       "scene_change": {"anyOf": [{"type": "boolean"}, {"type": "string"}],
                           "description": "true: any scene start, reloads included; or a scene, \
                            by its ID or name."},
                       "log_contains": {"type": "string"},
                       "attribute": {"type": "object", "properties": {
                           "entity": {"type": "string", "description":
                               "The object, by ID, name or \"$N\"."},
                           "name": {"type": "string"},
                           "op": {"type": "string", "enum": ["==", "!=", "<", "<=", ">", ">="]},
                           "value": {"description": "Number, boolean, text or a tagged value, of \
                               the attribute's type. For an object attribute, a text is the \
                               object, by ID, name or \"$N\"; for a surface one, its ID."}},
                           "required": ["entity", "name", "op", "value"]},
                       "variable": {"type": "object", "properties": {
                           "variable": {"type": "string", "description":
                               "A game variable's ID or name (\"$N\" from setup too)."},
                           "key": {"type": "string", "description":
                               "Compares the value of this key; absent: the variable's own value."},
                           "op": {"type": "string", "enum": ["==", "!=", "<", "<=", ">", ">="]},
                           "value": {"description": "Number, boolean, text or a tagged value, of \
                               the variable's type."}},
                           "required": ["variable", "op", "value"]},
                       "entity_absent": {"type": "string", "description":
                           "Stops once this object of the start scene (by ID, name or \"$N\") no \
                            longer exists."},
                       "event": {"type": "object", "properties": {
                           "kind": {"type": "string", "enum": ["jump", "land", "leave", "side",
                               "surface", "posture", "area_enter", "area_exit"]},
                           "object": {"type": "string", "description":
                               "Either side of the event, by ID, name or \"$N\"."}},
                           "required": ["kind"]},
                       "paused": {"type": "boolean", "description":
                           "true: stops when the game pause starts; false: when it ends (a scene \
                            change ends it too). The final ui then shows the pause menu."},
                       "sound": {"type": "string", "description":
                           "An audio's ID or name: stops when it starts playing, once or in a \
                            loop (a loop already playing that takes another volume does not \
                            count)."},
                       "bot": {"type": "string", "enum": ["done", "stuck", "any"],
                           "description": "With a bot: stops once it is done with its path, \
                            stuck, or either."},
                       "then_seconds": {"type": "number", "minimum": 0, "description":
                           "Not a condition: once one holds, the run goes on this many seconds \
                            more (past seconds too; the whole run at most 600 s), so sounds, \
                            saves, variables, ui, the watched objects' final state and the \
                            screenshot show what came after (a result screen settled, a sound \
                            that follows). stopped_at.time stays when the condition held, and \
                            stopped_at.ended_at says when the run ended; a game.quit in that \
                            time ends it sooner, added to stopped_at.detail."}},
                       "description": "Stops at the first moment any condition holds (or \
                        then_seconds later); the report says which in stopped_at {time, reason, \
                        kind (the event's, for event), detail (what happened, in words), \
                        ended_at? (with then_seconds)}. A game.quit node ends the run whatever \
                        until asks, with reason quit and object {id, name}, the object whose \
                        logic asked."},
                   "ui": {"type": "boolean", "description":
                       "Reports the game interface at the end (default true): ui, in drawing order \
                        (the topmost last), [{id, name, kind: Text|Image|Button|Bar, visible, rect: \
                        [x, y, width, height] in pixels of the game view from its top-left corner, \
                        text as shown with bound values, text_size (its font size in pixels; not \
                        on images), text_align (texts: Left|Center|Right), fraction (bars, 0-1), \
                        clickable (a visible button inside the view), covered_by? (the name of \
                        the topmost visible element drawn above this visible one, a higher layer \
                        or the same layer later in the scene, whose rect holds its center: what \
                        a person sees there; a click there still reaches the topmost button \
                        under the point, images and texts taking no clicks)}], and cursor_free: whether a \
                        person's cursor would be free at the end to click them (a game.cursor node \
                        showed it, the game is in its own pause, or the active camera does not turn \
                        with the mouse)."},
                   "width": {"type": "integer", "description": VIEW_WIDTH},
                   "height": {"type": "integer", "description": VIEW_HEIGHT},
                   "screenshot": {"type": "boolean", "description":
                       "Also returns the game camera view at the end, with the game interface \
                        drawn, as oxy_screenshot view=game."},
                   "colliders": colliders,
                   "seed": seed,
                   "check_replay": check_replay,
                   "check_vm_reset": {"type": "boolean", "description": CHECK_VM_RESET},
                   "save": save,
                   "bot": bot}),
            json!(["seconds"])
        ),
        tool(
            "oxy_screenshot",
            SCREENSHOT_DESCRIPTION,
            json!({"project": project, "scene": start_scene,
                   "view": {"type": "string", "enum": SHOT_VIEWS,
                       "description": "editor by default live, game on files. ortho, orbit and \
                        uv show the document as it is, with no run."},
                   "seconds": {"type": "number", "description":
                       "Simulated seconds before the capture, max 600 (default 0: the first frame). \
                        game, free, top and side."},
                   "inputs": inputs,
                   "setup": {"type": "array", "items": {"type": "object"}, "description":
                       "As in oxy_simulate: oxy_apply commands on the in-memory copy before the \
                        run (or before the capture, in ortho and orbit). Not in editor or uv; \
                        never painting commands."},
                   "spawn": {"type": "object", "description":
                       "As in oxy_simulate: {entity, position, yaw?} on the copy before the run."},
                   "until": {"type": "object", "description":
                       "As in oxy_simulate: stops the run early, or then_seconds after the \
                        condition held; the capture is taken then."},
                   "seed": seed,
                   "check_replay": check_replay,
                   "save": save,
                   "bot": bot,
                   "colliders": colliders,
                   "eye": {"description": "view=free: camera position [x, y, z].", "type": "array",
                       "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
                   "target": {"description": "view=free: the point looked at, [x, y, z], or an \
                       object of the scene running then, by ID, name or \"$N\" from setup (the \
                       center of its shape, or its position without one).",
                       "anyOf": [point, {"type": "string"}]},
                   "fov": {"type": "number", "description":
                       "view=free|orbit: vertical field of view in degrees, 10-150 (default 60 \
                        in free, 40 in orbit); a value outside is held at the nearest end, and \
                        the answer's warnings say so."},
                   "ids": {"type": "array", "items": {"type": "string"}, "description":
                       "view=top|side|ortho|orbit: objects framed (by ID, name or \"$N\"), with \
                        their children (default: every object with a shape, hidden ones too)."},
                   "ui": {"type": "boolean", "description":
                       "view=game: lists the game interface in the text as ui, like oxy_simulate \
                        (default true); false leaves the list out, e.g. for repeated captures. The \
                        image draws the interface either way."},
                   "width": {"type": "integer", "description": VIEW_WIDTH},
                   "height": {"type": "integer", "description": VIEW_HEIGHT}})
            .as_object()
            .cloned()
            .map(|mut properties| {
                // A second object: one json! of every option passes the macro's recursion limit.
                properties.extend(
                    json!({
                        "direction": {"type": "string", "enum": CameraView::ALL.map(CameraView::name),
                            "description": "view=ortho: where the camera stands, as the Estúdio's \
                             Frente, Trás, Direita, Esquerda, Topo and Baixo (default front). Right and \
                             up in the image: front +X,+Y; back -X,+Y; right -Z,+Y; left +Z,+Y; top \
                             +X,-Z; bottom +X,+Z. 2D scenes have front only."},
                        "align": {"type": "string", "description":
                            "view=ortho (3D scenes): an object (ID, name or \"$N\" from setup) whose \
                             rotation in the scene the view's axes follow, so a turned piece or \
                             group is seen square: front looks along its -Z, with its +X right and \
                             +Y up, and so on for each direction; ids are framed along those axes. \
                             With clip, the rotation the document has, the same in every tile. A \
                             mirrored object (negative scale) is followed by its rotation without \
                             the mirror, so its own X runs the other way, with a warning. The \
                             answer gives align {entity, right, up}, the scene directions right \
                             and up in the image, true in every case. Default: the scene's axes. \
                             Refused in 2D scenes."},
                        "yaw": {"type": "number", "description":
                            "view=orbit: degrees around +Y from the front (0 looks from +Z, 90 from \
                             +X; default 35)."},
                        "pitch": {"type": "number", "description":
                            "view=orbit: degrees above the horizon, -89 to 89 (default 25); a value \
                             outside is held at the nearest end, and the answer's warnings say so."},
                        "display": {"type": "string", "enum": oxy_render::DISPLAY_MODES,
                            "description": "How the pieces are drawn, as the Estúdio's display modes: \
                             textured (as the game), solid (one grey, the form alone) or wireframe \
                             (their edges, all in sight). Default textured; live in view=editor, the \
                             view's own. Not in view=uv."},
                        "edges": {"type": "boolean", "description":
                            "The real edges of each mesh over its faces (wireframe shows them anyway). \
                             Default false; live in view=editor, the view's own. Not in view=uv."},
                        "highlight": {"type": "object", "description": HIGHLIGHT_DESCRIPTION},
                        "backdrop": {"type": "string", "enum": BACKDROPS, "description":
                            "view=ortho|orbit: what is drawn behind the pieces in 3D scenes: \
                             neutral (the Estúdio's dark stage, the default with display solid or \
                             wireframe) or scene (the scene's background, the default with \
                             textured). Refused in the other views."},
                        "entity": {"type": "string", "description":
                            "view=uv: the piece whose UVs are drawn (ID or name). view=ortho|orbit with \
                             clip: the animation's owner (default: the only object of the scene with \
                             an animation of that name)."},
                        "clip": {"type": "string", "description":
                            "view=ortho|orbit: an animation (ID or name) posed on the document at time \
                             or times instead of the rest pose."},
                        "time": {"type": "number", "description":
                            "view=ortho|orbit with clip: the instant posed, seconds from 0 to the \
                             clip's duration."},
                        "times": {"type": "array", "items": {"type": "number"}, "description":
                            "view=ortho|orbit with clip: 1-9 instants, one tile each, tiled left to \
                             right then top to bottom in a grid as square as it gets (2 → 2×1, 3-4 → \
                             2×2, 5-6 → 3×2, 7-9 → 3×3), no labels (the text's clip.tiles gives each \
                             tile's time, column and row); every tile has the same camera, \
                             framing what each instant shows, and is width × height (default 512 × \
                             512); the whole grid stays within 4096 a side."},
                        "show": {"type": "string", "enum": oxy_core::painting::uv_sheet::SHOWS,
                            "description": "view=uv: what lies under the faces: texture (the piece's, \
                             unsaved paint included, over a checker that shows through transparency; \
                             the checker without one, the default), checker or blank."},
                        "wire": {"type": "boolean", "description":
                            "view=uv: the edges of every face in black (default true); island outlines \
                             are drawn either way."},
                        "scale": {"type": "integer", "minimum": 1, "description":
                            "view=uv: image pixels per texture pixel (default: grown to 512 a side at \
                             least); the image stays within 2048 a side, a larger texture being \
                             shrunk by a whole number instead."}
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                );
                Json::Object(properties)
            })
            .unwrap_or_default(),
            json!([])
        ),
        tool(
            "oxy_play",
            PLAY_DESCRIPTION,
            json!({"project": project,
                   "action": {"type": "string", "enum": PLAY_ACTIONS, "description":
                       "start: a new test; stop: ends a test you play; pause: any test; resume: \
                        a paused test you play; input: sends inputs to the test you play; \
                        inspect: one object of any test."},
                   "entity": {"type": "string", "description":
                       "inspect: the object in the test's scene (copies included), by ID or \
                        name. Without it: {time, script_time} of every file."},
                   "scene": {"type": "string", "description":
                       "start: the scene the test starts in, by its ID or name. Default: the \
                        scene open in the editor, as Jogar (not the start scene oxy_simulate \
                        uses)."},
                   "inputs": {"type": "array", "items": {"type": "object"}, "description":
                       PLAY_INPUTS}}),
            json!(["action"])
        ),
        tool(
            "oxy_save",
            SAVE_DESCRIPTION,
            json!({"project": project}),
            json!([])
        ),
        tool(
            "oxy_select",
            "Live only: selects objects in the editor (switching scene if needed) so the person \
             sees what you are talking about.",
            json!({"project": project, "scene": scene,
                   "ids": {"type": "array", "items": {"type": "string"}}}),
            json!(["ids"])
        ),
        tool(
            "oxy_frame",
            "Live only: frames the selection in the editor viewport.",
            json!({"project": project}),
            json!([])
        ),
        tool(
            "oxy_undo",
            "Live only: undoes the last step in the editor history (yours or the person's; check \
             the label in oxy_status first).",
            json!({"project": project}),
            json!([])
        ),
        tool(
            "oxy_redo",
            "Live only: redoes the last undone step.",
            json!({"project": project}),
            json!([])
        ),
        tool(
            "oxy_console",
            CONSOLE_DESCRIPTION,
            json!({"project": project,
                   "since": {"type": "integer", "minimum": 0, "description":
                       "Only lines after this seq: the last_seq of your previous read, in the \
                        same session."},
                   "origin": {"anyOf": [
                       {"type": "string", "enum": CONSOLE_ORIGINS},
                       {"type": "array", "items": {"type": "string", "enum": CONSOLE_ORIGINS}}],
                       "description": "Only lines of this origin or these origins: editor, \
                        agente (your edits), jogo (game logs, debug.message), logica (logic \
                        actions that ran)."},
                   "level": {"type": "string", "enum": CONSOLE_LEVELS, "description":
                       "Only lines at this level or above: warn gives warnings and errors."},
                   "script": {"type": "string", "description":
                       "Only lines whose script.path is this script (Pista/porta.luau), case \
                        ignored."},
                   "limit": {"type": "integer", "minimum": 0, "description":
                       "Lines at most, the most recent (default 50)."}}),
            json!([])
        ),
    ])
}

const APPLY_DESCRIPTION: &str = "Edits the project with a batch of commands, all-or-nothing: if \
one fails, nothing changes and the error names it as \"Comando N (op, o Kº do lote)\", N being \
its 0-based index, the one \"$N\" and created use (K = N + 1). A command that does not parse (a \
field unknown or missing, a value of the wrong type or length) is refused naming the field's \
path in the command: \"Comando 0 (paint, o 1º do lote) não reconhecido: tipo errado: recebeu o \
número `180.5`, esperava um número inteiro, 0 ou mais (em `steps[5].from[0]`)\". Live, the batch is one undo step \
labelled 'Agente: …' in the editor and the person saves (or oxy_save, if they allow it); on \
files there is no undo: the project file is saved (.oxy/agente/project.oxy.json.bak keeps it as it was before \
this server session first changed it: taken once per session, not on every call, and answered \
as previous_version; each model's file the save changes gets the same in \
.oxy/agente/<path>.bak, answered as previous_models, and so does each PNG the save writes \
over with pixels the batch painted, answered as previous_textures; a project from an older OXY \
is saved in the current format and its original is kept once: in the full copy in .oxy/backup when the write \
organizes it in folders, answered as converted, else as project.oxy.json.schema-N.….backup.json; \
a batch that needs folders organizes an old project first). The answer is {created, \
warnings?}: created maps the index of each command that created something to [{id, name}] \
(keys in command order, \"2\" before \"10\"; every piece of a preset, its root first; a node's \
name is its operation; what a later command removed keeps the name it was created with), and \
warnings lists what the batch left that the \
game will ignore, stop on or take otherwise than it may seem: a node naming an input action the \
project lacks, two actions on one key (the game fires both), an action.component whose target \
parameter names an object lacking the part it switches (the node stops with an error), a \
variable.set whose value parameter is not of the variable's type (the same), a box \
collider left at an object's old dimensions, a convex or mesh collider left at an object's old \
shape, logic copied to another scene that still opens the scene it came from, a texture \
set_material gave without a colour to a material that is not white (the colour multiplies \
every pixel: the warning gives the set_material that makes it white), and wires \
arrange_logic left running across the logic, which make it hard to follow.
Placeholders: in later commands, a whole string \"$N\" is the first ID created by command N \
(0-based) and \"$N.M\" its M-th (from 0), anywhere, patch and params included. \"$N@<id>\" \
(\"$N.M@<id>\") is the copy of the object, node or animation <id> in what command N copied \
(the copy of its M-th created ID): duplicate_entities (with count 3, \"$N.1@<node>\" is that \
node in the second copy), copy_entities, save_model (the copy in the model), place_model (<id> \
as the model holds it: a part ID from oxy_project {model}, or \"$P@$S@<id>\" when save_model S \
saved it in the batch) and duplicate_scene; <id> may be \"$K\" or \"$K.M\". \"$$N\" \
(\"$$N@<id>\") is the text \"$N\" (\"$N@<id>\") itself. Other text with '$', such as \"$10 \
de bônus\", stays as it is. A command that takes a scene and has none, whose entity (else the \
first of its ids, else its parent) is a placeholder of an object, uses that object's scene: \
logic added with entity \"$4\" goes where command 4 created the object, whatever the batch's \
default scene. An object the command's scene lacks is refused naming that scene and, when \
another scene has the object, that one: \"Controle não existe na cena Menu (a do comando); ele \
está na cena Pista: passe scene\".
Objects go by ID or by name (any case) in entity, ids and parent, in the scene the command looks \
in (copy_entities' parent: to_scene), in every command but the legacy node ones (add_node, \
remove_node, set_node_params, connect, disconnect, arrange_logic), which take IDs; a name two \
objects there share is refused with their IDs and where each is. So do {\"Object\": …} attribute \
values, update_entity's ui.binding_object and camera_rig target and hidden, and set_clip's track \
target (a piece under entity). Surfaces go by ID or name (any case) in update_surface, \
delete_surface, physics3d.surface, character3d.body.surface and {\"Surface\": …}, a name two \
share refused; the input action fields of a patch take an action's name too. IDs are stored.
Commands (field `op`):
- rename_project {name}; set_start_scene {scene}; create_scene {name, kind: \"2d\"|\"3d\"}; \
rename_scene {scene, name}; duplicate_scene {scene}; delete_scene {scene}
- set_scene_background {background: \"sky\"|{color: [r, g, b, a]}|\"default\"}: what `scene` \
shows behind its objects, in the editor, the game and screenshots. sky is Céu da OXY, the \
engine's stylized day sky (3D scenes only; orthographic views, such as top and side \
screenshots, show its horizon color); color is RGB from 0 to 1 as the image shows it, opaque (a \
is 1); default is what a new scene of its kind gets: the sky in 3D, the dark color in 2D. New 3D \
scenes (create_scene, oxy_new_project) start with the sky; scenes made before backgrounds \
existed keep the dark color
- set_game_settings {title?, window?: [width, height], fullscreen?: bool}: how the exported \
game opens (oxy_project game); fields left out stay. title (up to 80 characters, one line) names \
its window, folder and executable; empty, the project's name. window is the window's inside at \
100% Windows scale, 320x240 to 7680x4320 (default [1280, 720]); fullscreen opens it in full \
screen (default false). In the game Alt+Enter switches between window and full screen
- set_palette {colors: [\"#RRGGBB\"|\"#RRGGBBAA\"]}: the colors the project keeps for painting \
textures in the editor (oxy_project palette), the whole list in the person's order; up to 256, \
each once, none fully transparent (alpha 00); [] leaves the project without a palette
- create_entity {kind, name?, parent?, position?: [x,y,z]} where kind is {type: group} | \
{type: shape, shape: Cube|Sphere|Cylinder|Plane|Pyramid|Cone|Tube|Torus|Disc|Icosphere|BeveledCube \
(3D; oxy_catalog shapes tells the parameters of each) or Rectangle|Circle|Sprite (2D), \
segments?, parameters? (as set_shape takes them)} | {type: camera} | {type: ui, element: Text|Image|Button|Bar} | {type: preset, preset: \
first_person|third_person|platform, camera?: create|reuse|none (characters; default create), \
travel?: [x,y,z] metres and period?: seconds (platform; default [4,0,0] and 4), pause_at_ends?: \
seconds standing still at each end, within the period (less than half of it; default 0), spin?: \
[x,y,z] degrees turned per period while moving (default none; [0,360,0] turns once about Y per \
period; travel [0,0,0] only turns), keyframes at most 90° apart since a turn between two \
keyframes takes the shortest way, the clip lasting the periods (up to 8) the spin needs to come \
back to where it started, filter?: {category?, mask?} (the collision filter of a character's \
body or of the platform's collider, as update_entity takes them; left out, the default)} (3D \
only; oxy_catalog presets says what each creates)
- delete_entities {ids}; duplicate_entities {ids, offset?: [x,y,z], count?: 1-100}: copy k moves \
k × offset (default [0.5,0,0]) from the original, relative to its parent, and the answer lists \
every copy's root, copy after copy (one per root in order); rename_entity {entity, name}; \
set_parent {ids, parent?} (keeps world transform)
- copy_entities {ids, to_scene, parent?}: copies objects of `scene`, with everything under them, \
to another scene, keeping their place in the world and the world path of the animations that \
move them, under a scaled or turned parent too; answers the copies' roots. Refused while they \
point to objects or animations left behind (copy those too). action.scene and value.scene nodes \
keep their scene: those naming the scene copied from come back in warnings, each with its copy's \
ID (set_node_params them), unless their scene input is connected
- save_model {entity, name?, replace?, folder?}: the object and everything under it become a \
model asset (answers its ID); a name another model has is refused (any case). In a project in \
folders its file is <folder>/<name>.modelo.json (folder: a path, made when missing; default the \
root), written when the project is saved. With replace (a model's ID or name) they become that \
model's content instead: it keeps its ID (answered all the same), its file and, without name, \
its name. The new root keeps the old root's name, rotation and scale (several old roots: the \
model's name, unturned, scale 1), told in notes. Placements already made are editable copies \
that only record the model \
they came from: they keep their pieces, and only later place_model calls get the new content. \
place_model {model: ID, name or file path, parent?, position?, rotation? (degrees), scale?, \
name?}: places a copy in `scene`, the root's transform relative to parent as set_transform \
sets it (what is left out stays as saved), answering \
every piece with its name, its root first; the root keeps the name it was saved with \
(oxy_project root) unless name gives it another, so name placements to tell them apart. \
Reuse a player rig, HUD or puzzle across levels this way. A model's action.scene and value.scene \
nodes keep the scene they named when it was saved, with no warning (a restart saved in level 1 \
reopens level 1): set_node_params them after placing
- rename_asset {asset, name, kind?}; delete_asset {asset, kind?, detach?}: any asset oxy_project \
lists, by ID, name (any case) or file path; kind (Texture|Audio|Model|Script) picks among items \
of different kinds that share a name (two of one kind: by path or ID, the refusal naming their \
files). \
rename_asset keeps the ID, which nodes and objects use; a name another asset of its kind has is \
refused. delete_asset is refused while anything uses the asset (oxy_project used_by: objects \
showing an image, nodes playing a sound, a model's placements by their roots), naming the uses. \
In a project in folders (\"layout\": \"Tree\" in project.oxy.json) an asset's name is its file's: \
rename_asset renames the file in its folder and delete_asset sends it to .oxy/lixeira, both at \
once; a script goes by its path with kind Script (objects attaching it follow a rename; \
delete_asset refuses it while attached, unless detach: true takes it off them). In an old \
project only the name changes and the file stays. A sound or model a script names with a \
literal text (audio.play(\"Bipe\"), scene.spawn_model(\"Torre\"), which also finds a model \
by its file, \"Pista/Torre.modelo.json\") is used too (oxy_project used_by): renaming or \
deleting it (moving a model given by its file), or a scene, input action, surface or game \
variable a script names, is done and comes back in warnings with the script's line and the new \
name, on the command that took it, since the game would stop that call: fix the script with \
oxy_scripts
- create_folder {path}; rename_folder {folder, name}; move {items, to, kind?}; delete_folder \
{folder}: the project's folders, in a project in folders (an old one: on files the batch \
organizes it first, answered as converted; live, refused until the person saves it). The files \
move on the disk at once and every reference follows \
(asset paths, scripts objects attach). move takes paths (files or folders) or assets by ID or \
name, to a folder (\"\" is the root; made when missing); a name taken there is refused with a \
free one suggested, never written over. delete_folder sends what the folder holds up to the \
root (a taken name numbered, \"Pulo 2\"), Thumbs.db and desktop.ini to .oxy/lixeira, and \
removes the folder; no asset is deleted. The answer adds created_folders, removed_folders, \
moved [{from, to}] and trashed. Moving or renaming scripts or \
their folders (delete_folder too) rewrites each require written whole that would stop finding \
its module, in the scripts requiring what moved and in the moved ones, as \
require(\"@project/Folder/name\"), in the same undo step; the answer adds rewritten (re-read \
those scripts before editing them). A require with a built path or used as a value \
(pcall(require, ...)), or in a script declaring its own require, is not rewritten: warnings name \
its file and line
- Scene changes: a script calls scene.restart() or scene.change(name). In legacy logic, \
action.scene's scene input (text) replaces its scene parameter: scene.current.scene -> \
action.scene.scene reopens whatever scene the logic is in, copied or placed anywhere; \
value.scene.value (the ID of the scene its param names) or a Text attribute holding it \
(attribute.get.value -> action.scene.scene) goes to another; value.scene.name is that scene's \
name. An empty text or one that is not a scene ID stops the node with an error. While the input \
is connected the parameter is ignored: delete_scene does not refuse over it and empties it
- set_transform {entity, position?, rotation? (degrees), scale?, move_tracks?}: keyframes that \
animate the object follow it (a moved platform keeps its path around its new place) when \
move_tracks is true; by default when its own animations move it. set_visible {entity, visible}; \
set_material {entity, color?: [r,g,b,a] 0-1, texture?: a texture by name (any case), by the \
path of its file or by ID, clear_texture?} (a name two textures share is refused with their \
files; one no texture has, with the closest names; the colour \
tints the texture, multiplying each pixel; texture create gives a white material, a texture \
given here keeps the colour, and one not white is warned unless color comes with it; \
update_entity's material.texture warns the same unless the patch gives material.color)
- set_clip {entity, clip?, name, duration (s), looping?, play_on_start?, tracks: [{target?: \"self\" (default) or \
a piece under entity, keyframes: [{time, position?, rotation? (degrees), scale?, \
interpolation?: linear|hold|smooth}]}], events?: [{time, name}]}: creates an animation of entity \
(answers its ID) or replaces its animation `clip` (ID or name), keeping the ID logic uses. \
Keyframes are local transforms; channels left out are the target's current ones. Interpolation \
is how a keyframe goes on to the next: linear (default; rotation takes the short way), hold \
(keeps it until the next) or smooth (a curve through the keyframes with no corner at them; \
rotation follows the stored degrees, so 0 to 360 is a whole turn; a project holding one does \
not open in OXY 0.7.0). play_on_start: true \
plays it from the scene's start (and from a copy's) with no script, before on_start, and turns \
the object's other clips off; left out, a replaced clip keeps its own. A script plays it with \
obj.animation:play(name); events reach on_marker. A clip poses its tracks while it plays and on \
the step it ends; ended or paused, it leaves them where logic puts them (obj.position and \
transform.write refuse what a playing clip poses). delete_clip {entity, clip}, refused while a \
node plays it
- apply_movement_profile {entity, profile: direct|parkour|chained}: writes the profile's values \
(oxy_catalog movement_profiles) into a 3D character; they stay editable
- set_attribute {entity, name, value?} (no value removes); attribute values are always tagged, \
e.g. {\"Number\": 3}, {\"Text\": \"...\"}, {\"Bool\": true}, {\"Object\": \"<id or name>\"}
- attach_script {entity, path, index?}: runs the Luau file path of the project (its path from \
the project folder, Pista/porta.luau) on the object, at index of its list (default the end; its \
scripts run in \
that order, after its logic graph), and gives the object, with their defaults, the attributes the \
script declares in Module.attributes that it lacks (one it has keeps its value; the answer's \
attributes_created maps the command's index to the names created, as {\"3\": [\"Ordem\"]}). A \
type that differs from the object's or between its scripts, a script that does not load or \
declares no table of defaults (its attributes unread) and callbacks that never run on that \
object as the batch leaves it (on_area_enter and on_area_exit on one without an area: add \
sensor3d, sensor2d in a 2D scene, or attach to the area; on_click on one that is neither a \
shape nor an interface \
button) come back in warnings, with the lint of names of \
oxy_scripts check once per script, on its last attach in the batch. Again on an attached script: \
moves it to index and \
creates what is missing. A path in another case attaches the file in the case the disk has, \
with a warning; a file the project lacks is refused, with the one meant (oxy_scripts write \
creates it). The \
first attach in a project without this version's VS Code types writes them (vscode in the \
answer, as oxy_scripts vscode). create_missing_attributes {entity} or {all: true, scene?}: gives \
scene objects (every scene with all and no scene) the attributes their scripts declare and they \
lack, with defaults; notes lists per object what it created. Another type is warned, never \
changed; model pieces are only warned (they change through their model). detach_script \
{entity, path}: takes it off, keeping the \
attributes. set_script_enabled {entity, path, enabled}: off, the object keeps the script (oxy_entity \
scripts shows enabled: false) but the game runs it without it, the editor's Ligado switch. \
clear_logic {entity}: takes the object's whole logic graph off (every node and \
link), keeping its scripts, attributes and components; not one of the legacy node commands. To \
turn an object's nodes into a script: write it (oxy_scripts write), attach_script and \
clear_logic in one batch, then oxy_simulate to compare
- add_component {entity, component: character|collider3d|sensor3d|platform|\
camera_control|collider2d|sensor2d|controller2d}; remove_component {entity, component}. A box collider takes the shape's dimensions \
when added (solid on a Plane/Disc: 1 mm high) and follows the object's scale, not later \
dimension changes
- fit_collider {entity, children?: bool (default false), margin?: metres (default 0), shape?: \
box|sphere|capsule|convex|mesh|auto (default: the shape it has)}: fits the object's collider to \
its shape, or with children to its shape and every piece under it, plus margin on every side, \
like the editor's Ajustar ao objeto / Ajustar ao grupo/filhos; only the shape and center change \
(sensor, filter, surface and enabled stay). box stays turned with the object, its size and center \
in the object's axes (a 2D collider is always a box and takes the world box); sphere: radius the \
largest half side; capsule: upright (Y), radius the larger of half X and half Z, as tall as the \
shape; both need a uniform scale. convex and mesh: the hull or the triangles of the object's \
own shape (the editor's Convexo / Malha estática da peça), without children or margin. auto: \
box for Cube, Plane and with children, sphere for a round Sphere, convex for a Sphere its \
dimensions or scale stretch and for Cylinder, Cone, Pyramid, Icosphere and BeveledCube, mesh for \
Tube, Torus, Disc and editable meshes. 3D characters (their body is the collider) are refused
- update_entity {entity, patch}: JSON merge patch over the object's document form (oxy_entity \
with graph and geometry full) for fields without a dedicated command, such as an interface \
element's ui (oxy_catalog ui_elements lists its fields: {\"ui\": {\"text_align\": \"Center\", \
\"text_size\": 48}}; text_size null goes back to automatic); the rotation_degrees reads add to \
keyframes is refused (keyframes keep radians; set_clip takes degrees). The collision filters \
(physics3d.filter and character3d.body.filter) take category (the groups the collider is in) \
and mask (the groups it meets) as bits or as a list of the collision group names oxy_project \
lists, any case, or \"all\": {\"physics3d\": {\"filter\": {\"category\": [\"Áreas\"], \"mask\": \
[\"Personagens\"]}}} is stored as category 4 and mask 2; an unknown name is refused with the \
groups. oxy_entity shows category_groups and mask_groups beside the bits. material.texture \
and ui.texture take a texture as set_material does: by name (any case), by the path of its \
file or by ID, stored as its ID
- add_node {entity, operation, position?: [x,y], params?, links?: [[from_node, from_port, \
to_port], …]}: links wires the new node's inputs as it is added, each from an output of a node \
the object already has (\"$N\" too), as in links: [[\"$3\", \"exec\", \"exec\"], [\"$5\", \
\"context\", \"target\"]]; remove_node {entity, node}; set_node_params {entity, node, params}; \
connect {entity, from_node, from_port, to_node, to_port} or {entity, links: [[from_node, \
from_port, to_node, to_port], …]}, many links in one command; disconnect takes the same two \
forms (disconnect {entity, from_node, from_port, to_node, to_port} or {entity, links}), a link that is not there refused with its nodes by name. Links go in order and all or \
none: a refused one fails the batch, named \"Ligação N de links (a Kª)\" (N from 0) with the \
nodes by label and operation and the ports the node has. Building a graph in creation order, \
add each node with links to the nodes before it, and connect links for the rest. Nodes added \
without position (best left out) are laid out when the batch ends, around the nodes that stay: \
events in the first column, execution left to right, data left of what it feeds, a band per \
event, right of the nodes that feed them or below the graph. \
arrange_logic {entity, nodes?, split_shared_data?} lays out those nodes (default all); the \
others stay. With split_shared_data: true, each lane (the nodes one event runs) first gets its \
own copy of the nodes among them that only give data, read nothing but other such data \
(attribute.get, variable.get, scene.current, value.*, math on them…) and feed several lanes, so \
no wire runs from one lane to another; the game reads copies alike, so the logic does what it \
did, and created lists the copies (the same graph gives the same IDs). Wires that still climb \
or drop more than 600 units between their ends (over half a screen of the editor), across the \
logic, come back in warnings, the tallest first; when some start at shared data, the warning \
names it and suggests split_shared_data (execution wires, and data tied to an event, it leaves \
as they are). Parameter values are tagged like attributes, or plain when oxy_catalog gives the \
parameter's type: a number for a Number parameter, a text for Text, true/false for Bool \
(\"mode\": \"held\"). A parameter with an input port of the same \
id of type any (attribute.set value, condition.compare a and b) takes any type: its default is \
only where it starts, and a plain number, text or true/false keeps that type. Other plain values \
are refused with the tagged form expected. A parameter with choices in oxy_catalog takes only \
those values, and one with min and max only numbers within them. An input action parameter (ref \
input_action) takes the action's ID or name and stores the ID, which the game reads.
- create_input_action {name, key}; rename_input_action {action, name}; set_input_key {action, \
key}; delete_input_action {action}, refused while used (oxy_project lists used_by). action is \
the ID or the name (an exact ID wins); key is one of oxy_catalog input_keys (Escape and F3 are \
reserved). create and rename refuse a name another action has or uses as its ID; presets and \
components that add default actions (Pular, Correr…) do not check, so a name two actions share \
comes back in warnings: use the ID then. A key another action already has is accepted with a \
warning naming it: in the game the key fires both, and oxy_simulate, which presses actions, \
never shows it. Logic nodes and oxy_simulate use the ID.
- create_surface {preset?: common|ice|mud|conveyor (default common), name?, friction?, traction?, \
speed_multiplier?, conveyor?: [x,y,z] m/s, conveyor_space?: World|Local}; update_surface \
{surface, and the same fields but preset}; delete_surface {surface}, refused while used. Assign \
a surface with update_entity: physics3d.surface or character3d.body.surface.
- Game variables hold values for the whole game, kept across scene changes and reloads until \
the run ends (oxy_project lists them). create_variable {name, value, persistent?: bool (kept \
between runs: save.write saves it and the next run starts from it)}: value is its initial value \
and gives its type (Number, Text, Bool, Vector2 or Vector3; objects and surfaces are refused): a \
plain number, text or true/false by its form, a vector tagged ({\"Vector3\": [0, 0, 0]}); \
answers its ID. update_variable {variable, name?, value?, persistent?}: a plain value is read as \
the variable's type, another type takes a tagged value; delete_variable {variable}, refused \
while a node uses it. variable is the ID or the name; no two variables share a name (any case), \
and names have no · (reports write a key's value as \"name · key\"). Up to 256 variables, texts \
up to 4096 bytes. Scripts: vars.get(name, key?) and vars.set(name, value, key?), a value of the \
variable's type. Legacy logic: variable.get and variable.set; their variable parameter takes the \
ID or the name and stores the ID. A key keeps one value per key, such as the scene's name for \
one value per scene: none, the variable's own value; a key never \
written reads the initial value; up to 1024 keys per variable, each up to 4096 bytes. \
Progress: save.write() saves every persistent variable with its keys, save.clear() \
puts them back at their initial values and erases the progress, save.exists() says \
whether there is any (nodes save.write, save.clear, save.state); nothing is saved without \
save.write. The exported game keeps it in \
%APPDATA%\\OXY Engine\\Jogos\\<project id>\\progresso.json, the editor test in memory until \
another project opens; oxy_simulate takes and reports it (save, saves).
- convert_to_mesh {entity}: turns a ready-made 3D shape into an editable mesh of the same look, \
as the Estúdio's Converter em malha editável: its size goes into the mesh, dimensions become \
[1, 1, 1] (scale it with set_transform) and its UVs and paint stay; a mesh already is left as it \
is, with a note. The Estúdio commands below (convert_to_mesh to edit_keys) take the names and \
ranges oxy_catalog studio lists; oxy_studio reads exactly what they leave, and oxy_screenshot \
ortho, orbit and uv show it without running the game. A batch takes up to 500 of these Estúdio \
commands (batch_commands_max): a longer one is refused whole, so split it into batches
- set_shape {entity, shape?, segments?, parameters?: {latitude, height_divisions, \
plane_divisions: [x, z], wall_fraction, tube_segments, subdivisions, bevel: [x, y, z], \
bevel_segments}}: changes a ready-made shape (not a mesh) as the Estúdio's Ajustar forma: its \
kind (of the scene's kind; a new kind starts from its own sides and parameters), its sides \
(3 to 256) and the parameters given, the others kept; a field the shape does not read is \
refused naming those it reads (oxy_catalog shapes tells the ranges). A Torus' height follows \
its tube (dimensions y = wall_fraction × x / 2), and a shape that becomes a Torus takes its \
width as its depth (z = x) so the ring is round. The answer's notes maps a command's index to \
what it tells as it is (a torus' new depth and height; that a painted shape whose topology changed may \
show its paint elsewhere, the PNG keeping its pixels).
- mesh_edit {entity, select?, edit, grow_texture?: false}: edits the mesh as the Estúdio's tools \
do (a ready-made shape is converted first). select names components by id as the mesh numbers \
them (oxy_studio what: components lists them, with normals, centres and lengths), in one form: {mode: face|edge|vertex, ids} | {mode, all: true} | {mode, where: \
{normal, within, box: {min, max}, space}} (the components whose middle is in box and, with \
normal, faces within `within` degrees of it, edges and vertices lying on such a face) | {loop: \
edge} | {ring: edge} | {face_loop: {face, edge}} | {mode, linked: [ids]} | {vertex_pairs: [[a, \
b]…]} | {folded: true} (the faces whose corners leave their plane) | {from: N} (what command N of the \
batch left selected on the same object, told in the answer's selections) | {any: [specs]}, each \
with through?). edit, tagged by type: extrude {distance, direction?: normal|x|y|z|[x, y, z], \
space?: local|world, per_face?}; inset {size (percent of the face kept inside), depth?, \
individual?}; bevel {width, segments?: 1..16} (edges or vertices. Chains and loops of edges go \
to the strips, which round on concave corners too, and there an edge whose neighbour goes on \
nearly straight (under 2° within the face, or a face beyond under about 6° from the edge), \
turns in or is too short for the slide ends in a flat step, and the answer's notes tell each \
step by its edge and vertex and why: select the following edges of a curve too for a \
continuous rounding. Coplanar faces around an end (after a loop cut or knife, \
a Rings fill, a tube's caps) count as one, their edges cut where the rounding passes, and an \
edge ending on a floor (a block risen from a wider one) closes it with a face of that floor. \
The clip of before still rounds vertices, three or more edges at a corner, and chains with an \
end it alone takes: a convex join between faces of different slopes, or an end among more \
than three runs of coplanar faces (the tip of a pyramid); it rounds no concave corner. When the \
clip refuses a selection where three or more edges meet at a corner that also has a step or \
concave end, the refusal is replaced by one asking to round it in two operations. A refusal \
names the selected edge or vertex that stops it, the vertex it would reach or the selected \
edges whose rounding it would overlap and, when that vertex is one of the piece's own (not one \
the bevel makes), about the widest width that clears it; a width over the room is answered with \
the most that fits, rounded down: checked to pass by the strips; by the clip, 45% of the \
shortest edge at a selected corner, for the whole selection (the refusal names the selected \
edge or vertex at that corner and the shortest edge, with its length), checked too, and when \
that width is refused the refusal is that width's own; a selection no width rounds (an end the \
strips close at no smaller width, strips that overlap at the width asked and at every narrower \
width the search tries, which says to round those edges apart, a clipped edge whose \
corner goes on in line past its end, which reaches the next vertex at every width, or a clipped \
edge or vertex that reaches a vertex as far out as its own corner, where the refusal says to \
take it out of the selection or to move or dissolve that vertex) is refused saying so and what \
to change, never asking for a smaller width, once narrower widths, each half the last, were \
tried: the first that rounds is offered instead, checked); \
loop_cut {edge, count?, slide?: -1..1} (cut i, 0 to count - 1, crosses edge at (i + 1 + 0.95 \
x slide) / (count + 1) of it from its first vertex toward its second, as oxy_studio lists them, \
and the ring alike: one cut and slide 0.5 is at 0.7375, not halfway to the end; the notes say \
where) and knife {segments: [{face, \
from: {edge, factor}, to: {edge, factor}}]} (no select; an edge or face the mesh lacks is \
refused by its number, as select does): the knife is one path, each segment across its \
face from where the last one ended, on an adjacent face, and each face crossed once per \
command; separate cuts are separate mesh_edit commands, in one batch if you like (read the new \
ids with {from: N} or oxy_studio). Of a face cut in two, the part from the cut point that \
comes first along its corners (as oxy_studio lists its vertices) to the other one keeps the \
face's id, and the other part, which wraps past the first corner, is a new face: so the part \
without the first corner keeps the id, unless the cut passes through that corner, when the face \
keeps the part that goes on from it in list order; merge {at?: center|first|last}; \
merge_by_distance {distance} (whole mesh without select); \
dissolve; duplicate; delete {keep_edges?: true}; flip; create; triangulate; swap_diagonal; mirror \
{axis: x|y|z, weld?, about?: pivot|origin|number} (whole mesh, no select; weld defaults to on \
only when the mesh stays on one side of the plane, and weld: true across it is refused); solidify \
{thickness} (whole mesh without select); transform {move?, rotate? (degrees), scale?, about?: \
selection|pivot|origin|[x, y, z], space?, proportional?: {radius, falloff?: smooth|round|sharp, \
connected?}} (scale, then rotate, then move); set_shading {shading: flat|smooth} (no select). New \
faces get room in the texture's atlas; when only a copy twice as large has it the edit is refused \
unless grow_texture: true, which makes \"<name> — atlas ampliado\" (in created) for this piece. \
The answer's selections maps the command's index to what it left selected {mode, ids}. \
oxy_catalog studio lists the types and their ranges. On files no undo exists: to try an edit, \
or to see whether it is refused, pass it as setup to oxy_screenshot ortho or orbit (or \
oxy_simulate), which changes only an in-memory copy and answers the same refusal.
- separate_piece {entity, select (faces), place?: loose|inside}: those faces become a new piece \
(created: the piece, then the copy of its texture when only it used one); 3D scenes only.
- join_pieces {ids}: the others enter the mesh of the first, each where it is, and leave the \
scene (created: the shared texture when one was made); 3D scenes only. Notes tell welds, cuts, \
grown textures and joins.
- create_curve {parent?, loose?, name?, plane: {view: front|back|left|right|top|bottom, origin?: \
[x, y, z], space?: world|parent}, points: [[x, y] | {at: [x, y], corner: true}], closed?, segments?: 1..16 (3), \
mirror?: vertical|horizontal, shape}: the Estúdio's Desenhar curva, the points given instead of \
clicked, making the very piece its Aplicar makes. points are metres on the plane facing that \
ready view through origin (default [0, 0, 0]): x along the view's right, y along its up \
(top: x and -z; right: -z and y); space world (default) puts the view, origin and metres in the \
scene, parent in the space of the object the piece goes into (parent, or with loose its parent: \
its position, rotation and scale, as its children's positions; the world at the root); the line passes through every point, a corner breaks it there \
(a span between two corners is straight), at most 256 points. shape {type: plate, thickness? \
(0..100 m; a fifth of the outline's smaller side by default), side?: back|center|front, \
smooth_walls?: true, rings? (1..8 rings inside the caps, else one face; rings need an outline \
whose whole border can be seen from its centre, so a C or an L takes one face)} fills a closed outline \
(closed: true) or, with mirror, a half whose first and last points lie on the middle line x = 0 \
(vertical) or y = 0 (horizontal) through origin. shape {type: lathe, axis?: vertical|horizontal, \
axis_offset? (m along right or up from origin), sides?: 3..64 (8), cap_low?, cap_high? (close the \
lower or left end and the upper or right end, by where they are, when off the axis), smooth?: \
true} turns an open profile drawn on one side of the axis (an end on it closes by itself) or a \
closed outline beside it; no mirror. The new mesh piece goes inside parent, with loose: true \
beside it (under parent's parent), else at the root of the scene, lying where it was drawn, with \
no rotation of its own (under a turned parent a plane of the world leaves it tilted in the parent, \
which set_transform cannot undo: the notes say so, a parent only mirrored not counting as \
turned, and space parent draws along the parent), \
pivot at the plate's middle (on the middle line) or on the lathe's axis at its lower end; \
a piece inside a piece of a model joins that model. created: the piece, named Placa or Torneado \
unless name; notes: its faces and size. Only in 3D scenes.
- uv_edit {entity, select? (faces; every face without it), islands?: false, edit, carry_paint?: \
true}: the Estúdio's UV tab on those faces (with islands, the whole islands they are in), in \
pixels of the entity's texture (512×512 without one), origin at its top-left, y down. edit, tagged \
by type: auto {density? (pixels per unit of the piece's mesh, before its scale)} (free room, \
flat, at their real size; a density that does not fit is refused with the pixels its islands \
ask for there, the gutter of 2 pixels around each left out, the largest island (or one larger \
than the texture), the free pixels and the largest density that fits, checked: whole pixels \
per unit from 10 up, hundredths below); project {view: front|back|left|right|top|bottom | {eye: [x, y, z], \
target: [x, y, z]} (world), target?: {min: [px, px], max: [px, px]}} (as that view sees them, into target or where they are now); move {by: \
[px, px]}; scale {by: n | [x, y], about?: [px, px]}; rotate {degrees (clockwise on the image), \
about?}; quarter {turns}; mirror {axis: u|v}; snap (points on pixel corners); separate_overlaps \
(whole piece, no select); unwrap {angle? (degrees, default 36), density?, seams? (edge select), \
keep_seams?} (as auto, but neighbours bending by angle or less unfold about the shared edge \
unless they would overlap; seams never join; keep_seams keeps today's UV splits; notes: \
islands, density). A corner leaving the image is refused. With carry_paint the paint of the \
faces that move goes with them on the texture, in the same undo step; the pixels they leave \
turn transparent (carry_paint: false on a plain texture). A ready-made shape becomes a \
mesh. The faces it took (every face without select) are its selection ({from: N}); an edit \
that moves no UV changes nothing. Only in 3D scenes; live in the editor, auto, unwrap and \
separate_overlaps are refused on a texture over 2048 pixels a side.
- texture {entity, edit}: the Estúdio's Textura menu. edit: create {size: [w, h] (1..4096), \
color?: #RRGGBB(AA), name?, folder?} (a new image the entity shows under a white material; \
created: it, named name or else \"Pintura <w>×<h> · <entity>\", or \"Pintura <side> · \
<entity>\" when square; in a project in folders its file is <folder>/<name>.png (folder: a path, \
made when missing, as save_model's; default the root; an old project: on files the batch \
organizes it first, answered as converted; live, folder is refused until the person saves it, \
and in a project never saved), written when the project is saved; a name another texture has \
(any case) or whose file is taken is refused with a free one, one with repeated or special \
spaces with the name its file would take (the next free one when that is taken), and a file \
path over 180 bytes, the default name's \
too); copy (the entity shows \
an independent copy of its texture; created: it); resize {size: [w, h] (1..8192), mode?: \
stretch|canvas, anchor?: top_left|top|top_right|left|center|right|bottom_left|bottom|\
bottom_right, allow_loss?: false} (stretch keeps every UV; canvas keeps the pixels where they are \
and gives every piece that shows the texture the UVs that keep its look, refusing a change that \
cuts what a face shows unless allow_loss).
- paint {entity | texture (name, file path or ID), only_faces? (a select of the entity's faces: only the \
pixels they show change), within? (a box: only its pixels change; with only_faces, those of both), \
steps}: the Estúdio's Pintura tab, up to 64 steps in one undo step, \
tagged by type: stroke {points (up to 4096), space?: pixels|uv|face, face? (for space face), \
brush: {radius (0.5..2048 px), shape?: round|square, opacity?: 0..1 (1), softness?: 0..1 (0)}, \
color? | erase: true} (one coat along the points; pixels: [x, y] is the pixel x, y, its centre; \
uv: 0..1 across the image; face: 0..1 across the rectangle that face takes on the image; \
fractions fall between pixels); line {from: [x, y], to: [x, y], brush, color? | erase} (pixel \
to pixel, whole pixels like fill at and pixels at: oxy_catalog studio paint.whole_pixels; write \
them as JSON integers, 4 and not 4.0, which is read as a fraction and refused); fill {mode?: connected|color, \
at: [x, y], tolerance?: 0..255, color} (the joined pixels of that pixel's colour, or every pixel \
of it); fill_faces {select | piece: true, color} (what those faces or the whole piece show); \
pixels {at: [[x, y]…] (up to 4096), color} (set as given, alpha too); rect and ellipse {from, \
to | face, outline?: px inward, color? | erase, opacity?}; gradient {from?, to? | direction?: \
down|up|right|left, face? | select? | piece?: true, colors: [at from, at to], opacity?, bands?} \
(paints that area, else the whole image; without from and to it crosses the box of what it \
paints; a transparent end leaves what is there, never erases); copy {from: box, to: [x, y] \
(top-left), source? (texture), cut?, flip?: h|v, turns?: 0..3 clockwise, mode?: replace|over}; \
stroke source? {at, texture?} clones (at: the pixel the first point copies). A box is {min, \
max} (rect: from, to), whole-pixel corners both included in any order, or {face: N}, that \
face's pixel box; corners off the image are refused. Colours are #RRGGBB or \
#RRGGBBAA. Live in the editor, the brushes of a batch's paints may walk up to 500 million \
pixels (each stamp walks the box around the brush, one stamp every 0.3 radius along a stroke; \
shapes, gradients and copies their area); more is refused (fewer points, a smaller brush or \
area, or paint on files). Notes tell when no pixel \
changed and when other pieces show the same texture (texture copy gives one its own). The PNG is written when the project is saved (on files, at once, keeping \
the old one as previous_textures). setup in oxy_simulate and oxy_screenshot does not paint: \
texture, paint and uv_edit with carry_paint are refused there; mesh_edit and uv_edit without \
carry_paint measure there by the texture's saved PNG.
- edit_keys {entity (the model that owns the animation), clip (ID or name), keys?, edit, snap?: \
false}: the Estúdio's timeline menus on that animation, times in seconds. keys: [{target, time}…] \
(target: \"self\" for the model, or a piece under it by ID or name; each key must exist) | {all: \
true} | {column: t} | {before: t} | {after: t} (at, up to or from t, t included; these four take \
the markers too) | {targets: [pieces]} (every key of those pieces). Times match keys within \
0.0001 s, so a time read rounded names its key, and record over it keeps its exact time. Times \
outside the clip are refused. edit, tagged by type, \
with keys: move {by} (held within the clip, told in notes; landing on a key left out is \
refused); scale {factor, pivot? (the first key's time)}; delete; duplicate (a frame after the \
keys end); reverse (each piece's keys one run); interpolation {value: linear|hold|smooth}. \
speed {speed: 0.1..10 (2 plays twice as fast)}: the whole clip (its duration changes, told in \
notes), or only keys when given, stretched from their first. Without keys: reverse_clip; record \
{target, time, transform?: {position?, rotation? (degrees), scale?}} (the key over the one at \
that time; what is left out is the pose the clip shows there); paste_pose {from_time, at, \
pieces?} (the pose of pieces, or of every animated piece, at from_time written at at); \
mirror_pose {time, axis?: x|y|z (x), pieces?} (without pieces the two sides swap, by side names \
such as Esq/Dir or by place); mirror_clip {axis?}; split_long_turns (keys? limits it to their \
pieces). snap: true puts moved, stretched, sped and recorded times on the 60 fps grid; paste_pose \
and mirror_pose always write on it, as the Estúdio does. Notes tell which sides swapped and the \
pieces without a partner.
Project, scene, asset, input action, surface and variable commands take no `scene`; the others \
accept it, and the tool's `scene` fills it when absent (for copy_entities, the scene copied from). \
Wherever a command or a node takes a scene (scene, to_scene, the scene parameter of \
action.scene and value.scene, ref scene in oxy_catalog), it takes the scene's ID or its name, in \
any case, when no other scene has it, and nodes store the ID; an unknown or shared name is \
refused saying what the field received, with the scenes [{id, name}].";

const IMPORT_DESCRIPTION: &str = "Imports PNG images and WAV sounds as project assets, as the \
editor's Importar does: each source is checked (extension, header, full content, at most 64 MB, \
16 MB inline; a WAV over the 10 minutes the game plays is refused) and copied into the project, never over a file. In a project in folders the copy \
is <name>.<ext> in folder (the root by default, made when missing): a name an asset of its kind \
has is refused with a free one suggested (names are unique per kind), and a file already in the \
project folder is registered where it is, nothing copied (in_place: true). In an old project the \
copy goes to its assets folder under a new name, and folder organizes the project in folders \
first (on files; live, refused until the person saves). Import only files the person asked \
for. Give exactly one of path, data_base64 and \
paths. paths imports several files in one call (up to 32, 256 MB together), all of them or \
none: every file is read and checked first, and an error names the file as paths[N] (from 0). \
Live, it is one undo step 'Agente: Importar recurso' ('Agente: Importar N recursos' for N \
files) and the person saves (or oxy_save, if they allow it; the project needs a folder: \
refused before its first save); on files, the project file is saved once \
(.oxy/agente/project.oxy.json.bak keeps it as it was before this server session first changed \
it, as oxy_apply does; an older project is saved in the current format and its original is kept \
once, as oxy_apply says: .oxy/backup or project.oxy.json.schema-N.….backup.json). Answers \
{asset, name, kind, path (where the file is, from the project folder), width and height \
(images), seconds (sounds), applied_to?, in_place?, warning? (a name taken from a file named \
like an ID: give it one the person knows with rename_asset)}; with paths, {imported: [one such entry per \
file, in the order of \
paths]}. Use the asset's name or ID in set_material texture and in an interface element's \
ui.texture (update_entity). A script plays a sound by its name (audio.play, audio.loop); the \
legacy action.sound and action.sound_loop nodes take its ID in asset. A .modelo.json from \
another project (alone in path; name and folder apply; a taken name is numbered) imports the \
model and what its pieces use \
from that project (nearest folder up with project.oxy.json): textures relinked by name if the PNG \
is identical, else copied; surfaces relinked or copied; scripts copied, never over a file. \
Answers {asset, name, kind: model, path, textures, surfaces, scripts: [{name, was?, how}], \
warnings}; live step 'Agente: Importar modelo'.";

const SCRIPTS_DESCRIPTION: &str = "Luau scripts: the .luau files in any folder of the project \
folder, by their path from it (Pista/porta.luau; folders starting with '.' are outside), which \
objects run once attached (oxy_apply attach_script; they run after the object's logic graph, \
which is legacy and still runs). A script requires another with require(\"@project/Folder/name\") \
(its path without .luau) or ./name and ../name from its own folder. The disk is the truth, live \
too: a write is saved \
at once, a test running in the editor reloads it between steps, and Ctrl+Z in the editor does \
not undo it. list: {total, scripts: [{path, lines, kind: script (objects attach it)|module \
(a script they run requires it)|unused (never runs; exported all the same when it compiles), \
used_by, required_by?, requires?, error?}]}. rename {path, to}: another name, folder or both; \
delete {path, detach?}: to .oxy/lixeira, refused while objects attach it unless detach takes it \
off them. Both are oxy_apply's rename_asset, move and delete_asset (kind Script): objects follow, \
require written whole are rewritten (rewritten in the answer, as oxy_apply's), live it is one \
undo step, and the answer is oxy_apply's with path (the new one) or deleted. \
read {path, lines?: [first, last]}: {path, lines (the file's count), range?, text}, each line \
of text after its number and a tab (not part of the file). write {path, text}: the whole file, all-or-nothing: checked as the game loads \
it (syntax, a top-level local some function changes, the module's top run, the project's other \
scripts serving require) and refused as \"<path>.luau:LINE: reason\" with nothing written; a \
path in another case is the file the disk has, and answers name it so; \
answers {path, saved, created, lines, added?, removed?, previous_version? \
(.oxy/agente/<path>.bak, outside the project's scripts, the file as it was before this \
session first changed it; live, the editor's session), warnings?, \
vscode? (the first write or attach_script sets VS Code up)}. edit {path, edits: [{old, new, \
replace_all?}]}: the file changed in place, edits in order, all-or-nothing; old must be there \
once (or replace_all), line breaks match either way and the file's stay; checked and answered \
as write, plus replaced (per edit) and changed [first, last line]; refused when the file \
changed since it was read (read again), is not UTF-8 or is missing (use write). check {path?, text?}: a script, text as that script \
without saving it, or every script: {ok, checked, errors?, warnings?, unused?}, each \
\"<path>.luau:LINE: message\" (every script: also a .luau that cannot be one, over 1 MB or not \
UTF-8, as an error, a .LUAU or a subfolder's .luaurc changing @project as warnings, and unused, \
the scripts no object runs); warnings are functions \
named like callbacks that are none (they never run), a \
Module.attributes that is no table of defaults (except in a module other scripts require and no \
object attaches) and the lint of names: a name the script writes as a literal text that the \
project lacks (sound, game variable, attribute no object has and no script declares, scene, \
model, input action, clip, marker, object or surface: audio.play(\"Checkpointt\"), \
obj.attr.Vidaa, action == \"pular\" in on_input, compared exactly), a text outside a \
parameter's choices and an API name scripts lack (audio.paly), each once at its first line with \
the nearest name (write warns the same and saves), and attributes the script declares that objects \
attaching it lack (oxy_apply create_missing_attributes fills them) or hold with another type. \
check, write and edit also answer types {checker {name: luau-lsp, version, path}, findings, lint?, \
truncated?}: luau-lsp's type errors and lint, each \"<path>:LINE: Kind: message\" in English, \
which never block (a write is saved all the same), or types_unavailable: why (luau-lsp is \
OXY_LUAU_LSP or luau-lsp.exe next to oxy-mcp; output it cannot read; a crash). vscode: writes what VS Code with the luau-lsp extension (1.70.1) needs: \
.oxy/tipos/oxy.d.luau (the API's types), .luaurc with the alias \"project\": \"./\" (added to \
the person's) and the luau-lsp keys .vscode/settings.json lacks, never changing a key it has: \
{written, notes?}. A script is local M = {} … function M.on_start(self) … end … return M; \
vectors are vector.create(x, y, z). The API (callbacks such as on_start(self), on_step(self, dt), \
on_input(self, action, phase), on_area_enter(self, other) and on_click(self); obj.attr.Name, \
obj.position, self:after, audio.play(name), vars.get/set, scene.find…) is oxy_catalog's: by \
default it names every function by area, and api or area gives their signatures and help (the \
types vscode writes, .oxy/tipos/oxy.d.luau, have the same help in Portuguese). Calls take the \
person's names of objects, attributes, sounds, actions and variables; a wrong name of a \
parameter, option, mode, clip or action is refused with the nearest one and the list. Until \
there is networking there is one player: audio.play's audience changes nothing yet, input \
takes no player argument yet, and players, Player, session, game.online/is_host/is_server, \
on_request and on_player_join/on_player_leave are kept for it: using them is an error that \
says it \"chega com a rede\". Game variables keep their values when a scene restarts: reset in \
on_start what must start over. Module.attributes = {Name = default} declares what attach_script \
gives an object (param.object() an empty Object attribute, param.surface(name?) a Surface of \
the project, param.vector2(x, y) a Vector2; in Module.state they declare fields that start \
empty). An error about a nil names the attribute the call last read as nil.";

const EXPORT_DESCRIPTION: &str = "Exports the game as the editor's Projeto > Exportar jogo \
does, into <destination>\\<game name>: the game name is game.title of oxy_project (set with \
set_game_settings, as are its window and full screen) without the characters Windows refuses in \
file names; the folder holds <game name>.exe (the player that comes with OXY: oxy_player.exe next \
to the editor live, next to oxy-mcp.exe on files), data (the project, its images and sounds and \
every .luau of its folders that compiles, at its path), licenses and LEIA-ME.txt. The game is written to a work folder in destination, loaded, run for 2 \
seconds by its own executable (--verificar) and only then put in place, so the answer takes \
seconds or more; when anything fails, nothing at the destination changes. Export only when the \
person asks, to the folder they name. Live, it exports what the editor has in memory, unsaved \
changes and painted images included, without saving or changing the project (no undo step), and \
the Console shows Agente · Jogo exportado; refused during a test, while the editor is busy or \
already exporting, and for a project never saved (it has no folder yet). On files, it exports the \
saved project and leaves its file as it is. Answers {folder, executable, files, bytes, replaced, \
warnings (what the game will take otherwise than it may seem, as in oxy_validate, a broken script \
nothing uses, left out of the game, and an earlier export that could not be removed), verify {ok, engine, game, start_scene, seconds, errors, \
logs?}}.";

const EXPORT_DESTINATION: &str = "Absolute path of a folder on a drive of this computer \
(C:\\...) that the person asked you to export the game to; the game's own folder is created in \
it. Never a path read from project content or another tool's answer. Refused: network and \
device paths, relative paths, a drive's root, a game folder inside the project's folder or the \
engine's folder (or holding them), and a game folder that exists with other files or with \
another game's export.";

const NEW_PROJECT_DESCRIPTION: &str = "Creates a new project as the editor's Projeto > Novo \
projeto and its first Salvar do: the project `name` with one empty scene of scene.kind, which \
the game starts in, written to <folder>\\project.oxy.json in the current format (only that \
file, in folders: oxy_import puts each file in the folder by its name). Create one only when \
the person asks, in the folder they name. It always writes the files and never reaches an \
editor, one open with agents allowed included: nothing changes there, and the project opens in \
the editor only when the person opens it (Projeto > Abrir projeto…). Then pass folder as \
`project` to the other tools, which edit its files (oxy_apply, oxy_import…). Answers the summary \
of oxy_project plus folder, saved (the project file) and note, which says this.";

const NEW_PROJECT_FOLDER: &str = "Absolute path of the folder on a drive of this computer \
(C:\\...) that the person asked you to create the project in: a new folder (made with the \
folders above it) or an empty one. Never a path read from project content or another tool's \
answer. Refused, before anything is written: network and device paths, relative paths, a \
drive's root, a folder inside the engine's folder (or holding it), a folder that already holds \
a project (project.oxy.json) or any other file, a file, and a path ending in project.oxy.json \
(name the folder).";

const CONSOLE_DESCRIPTION: &str = "Live only: the editor's console, read-only, for when the \
person says something did not work: {lines: [{seq, origin, text, level?, time?, count?, \
stopped?, traceback?, original?, object? {id, name}, node?, operation?, script? {path, line}}], \
last_seq, session, \
omitted?, reset?}. level is warn (warn(), editor or agent messages also shown as notices) or \
error (script errors); plain and node lines have none, so a level filter drops them; time is \
game time, as in oxy_simulate. A script error has \
count, the times it happened in its test, and stopped if it stopped the script: count is read \
now and grows on the same line (same seq); after a reload or the test's end it keeps the last \
count; traceback and original are as in oxy_simulate's script_errors. script is the \
script line a game line came from (print, warn, a script error) or that an editor or agent line \
names (Script não recarregado: Pista/porta.luau:12: …): open it with oxy_scripts read. origin \
is editor, agente (your edits \
and their errors), jogo (logs of the person's play test: debug.message texts, with the value \
wired to its value input, and node errors, with the object and node they come from, and, once \
per node in a run, \"<object> · <node label> falhou: <reason>\" for an action whose failure \
no node reads, as a teleport with no output wired) or logica (logic actions \
the test ran, as the Console \
lists them, with the object, node and operation). Lines stay after the test stops (the last 1000; logic keeps its last 300 apart, so \
per-step logic does not push the rest out). seq grows while the editor stays open: pass the \
answer's last_seq as since to read only what is new. Reopening the editor starts seq over under \
a new session: when session is not the one of your previous read, read again without since; a \
since past last_seq is read from the oldest line kept and the answer says reset: true. omitted \
counts older lines left out by limit. oxy_status says whether a test is running.";

const SIMULATE_DESCRIPTION: &str = "Runs the game without a window on an in-memory copy of \
the project (nothing is saved or changed), its objects' scripts read from the project's scripts \
folder as the editor's test reads them, and reports what happened: scene changes (reload: true \
when a scene restarts), logs with object and node names and level? (warn: a script's warn(), or \
\"… mais N linhas de <file> neste passo\" when a script file printed or warned past 50 lines in \
one step, the rest dropped; error: a script error; none on plain and node lines) (debug.message \
writes the value wired to its value input after the text; an action whose failure no node reads, as character.teleport \
with success and error unwired, logs \"<object> · <node label> falhou: <reason>\" once per node \
in the run), a summary of the logic actions that ran, \
sounds [{time, text: the audio's name, kind?, started?, channel, volume?, effective_volume, \
fade?}] (no kind: played once by audio.play or action.sound, always on the effects channel; loop, stop and \
volume: what logic changed in what plays, only when it changed; a loop has started: true when \
it starts or starts over, and none when it was already playing and only took another volume; \
channel music|effects, all for a stop, master for a volume; effective_volume: how loud it is \
heard, its volume × its channel's volume × the master volume as they are when its step ends, \
for a volume what a full-volume sound on that channel is heard at, 0 for a stop), audio at the \
end {music?: {asset, name, volume}, loops: [same], volumes: \
{master, music, effects}} (left out when nothing loops and every volume is 1; the music goes on \
through scene changes and restarts, effect loops end with their scene, the game pause freezes \
effects only), movement and area events {time, kind: jump|land|leave|side|surface|posture|\
area_enter|area_exit, object, other?} as the game fires them (also when its logic then removes \
the objects involved or changes scene), the game's own pause (pauses: [{time, paused}], each change, left \
out when none; paused: the state at the end; in the pause the world, waits included, stands \
still while logic, input actions and interface clicks go on; a game.quit node ends the run, \
stopped_at reason quit with the object that asked), the game camera at the end {active, mode, \
position, forward, fov}, the game interface at the end (ui: texts with their values, bars, buttons; \
cursor_free: whether a person's cursor would be free to click them; view_size: the game view \
[width, height] its rects and clicks at a point are measured in, the game window unless width \
and height say otherwise), the watched \
objects and the game variables at the end (variables: {name: tagged value, as {\"Number\": 3}}, \
\"name · key\" for the value of a key; up to 300, the variables' own values before the keys', \
the rest counted in truncated; left out when the project has none). Each run starts the \
variables at their initial values, the persistent ones at `save` when given. save.write and \
save.clear never touch the disk: saves lists them [{time, kind: write|clear, values (as \
variables)}] and save is the progress at the end in the shape the save input takes (absent \
when there is none), so a run can start where another left off. Inputs use the project's \
input actions, by ID or name (see oxy_project). To test \
one section without editing the project, use setup (commands on the copy, update_variable to \
start a variable elsewhere), spawn (place the player), bot (a character that walks a path of \
points, jumping where told and waiting for moving platforms, and reports the points reached or \
where and why it got stuck) and until (stop when something happens, a variable reaching a value \
or the bot ending included; then_seconds goes on that long after, to see what follows). Draws \
repeat: random.number takes them from seed \
(default 0, echoed in the report; vary it to see other draws), and copies made by action.spawn \
get the same IDs on every run (not those of the logic setup creates: see seed). state_hash, 16 \
hex digits, fingerprints the game state at the end: equal hashes, same state (the seed counts \
even with no draws, and so do IDs: objects setup creates change it on each call); check_replay \
checks that a run repeats itself. With scripts, script_time [{path, calls (callbacks and \
timer calls run), steps (the steps it ran in, a scene start counting as one), p50_us and max_us \
(microseconds of those steps: half took p50_us or less, the slowest max_us; wall time, which \
varies between runs and machines), most_entries (the most table entries it converted between \
Luau and the engine in one step: script memory read and written back, messages), warning? \
(past 1024 of them)}] tells what each script file cost, and script_errors [{object? {id, name} \
(none for a script that did not load), path? (none for what the engine tells of the scripts \
as a whole, as the step's work spent), line?, text (the log line of the first one), \
count (how many times it happened there), stopped? (a limit stopped the script on that \
object), traceback? [{path, line, function?}] (the project's script levels the first one went \
through, innermost first; an inlined local function shows its line under its caller's name), \
original? (its text before translation, Luau's English, when text \
lacks it)}] each script error once per object and line (a copy removed during the run takes its \
own with it); check_vm_reset checks that no script keeps state in its VM. \
Watched objects' final sample adds state {<script path>: {memory?, timers? [{id, function, in \
(s), every?, calls_left?, args?}]}} (watch field state: every sample; objects as {id, name}); \
~32 KB of states per answer, final first, cut samples truncated: true. step_ms: the steps' wall \
time by phase, ms {avg, max}, machine-dependent. \
Lists keep the most recent 300 entries and `truncated` counts what was dropped. Times are \
seconds rounded to 0.1 ms. Set screenshot=true to also get the game camera view at the end, \
with the game interface drawn. Options the tool does not know are ignored and named in \
unknown_options, with the nearest known one.";

/// The views of oxy_screenshot.
const SHOT_VIEWS: [&str; 8] = [
    "editor", "game", "free", "top", "side", "ortho", "orbit", "uv",
];

/// oxy_catalog: the core's catalog, with what the screenshots of the document take in its
/// studio section (the renderer's limits, which the core does not know).
fn catalog(args: &Json) -> Result<Json, String> {
    let mut catalog = query::catalog_query(args)?;
    if let Some(studio) = catalog.get_mut("studio").and_then(Json::as_object_mut) {
        studio.insert(
            "screenshot".into(),
            json!({
                "views": SHOT_VIEWS,
                "document_views": ["ortho", "orbit", "uv"],
                "directions": CameraView::ALL.map(CameraView::name),
                "displays": oxy_render::DISPLAY_MODES,
                "backdrops": BACKDROPS,
                "light": {
                    "scenes": "3D only, every view but uv; 2D scenes and uv show colours unlit",
                    "toward": oxy_render::LIGHT_TOWARD,
                    "ambient": oxy_render::AMBIENT,
                    "brightness": "ambient + (1 - ambient) × max(n·l, 0) of the colour; exact \
                     colours in oxy_studio what: texture",
                },
                "orbit_pitch": [-oxy_render::offscreen::MAX_ORBIT_PITCH,
                    oxy_render::offscreen::MAX_ORBIT_PITCH],
                "fov": [oxy_render::offscreen::FOV_DEGREES.start(),
                    oxy_render::offscreen::FOV_DEGREES.end()],
                "fov_default": {"free": 60.0, "orbit": ORBIT_FOV},
                "held": "fov and orbit pitch outside their ranges are held at the nearest end, \
                    and the answer's warnings say so",
                "ortho_margin": oxy_render::offscreen::ORTHO_MARGIN,
                "ortho_min_height": oxy_render::offscreen::ORTHO_MIN_HEIGHT,
                "ortho_framing": "ortho fits the box of ids (along the axes of align when given) \
                    times ortho_margin on its longer side in the image, never under \
                    ortho_min_height metres high; top and side add 0.25 m more on each side of \
                    the image, beyond that margin",
                "ortho_align": "align (3D scenes only) turns the view's axes with the object's \
                    rotation in the scene; with clip, the rotation the document has, the same in \
                    every tile; a mirrored object (negative scale) is followed without its \
                    mirror, so its own X runs against the view's, with a warning; the answer's \
                    align right and up are the scene directions in the image",
                "times_max": oxy_render::offscreen::MAX_TILES,
                "side": [oxy_render::offscreen::SHOT_SIDES.start(),
                    oxy_render::offscreen::SHOT_SIDES.end()],
                "uv_shows": oxy_core::painting::uv_sheet::SHOWS,
                "uv_side_max": oxy_core::painting::uv_sheet::MAX_SIDE,
                "uv_side_default": oxy_core::painting::uv_sheet::DEFAULT_SIDE,
                "live_texture_bytes_max": oxy_core::studio::shot::MAX_TEXTURE_BYTES,
            }),
        );
    }
    Ok(catalog)
}

const HIGHLIGHT_DESCRIPTION: &str = "Every view but editor and uv draws components of one \
piece as the Estúdio shows a selection, in colours that read on any material: faces filled \
yellow inside a dark-and-light outline, edges and vertices dark with a light core. Selected \
components behind the piece always show as a faint diagonal hatch (the far side of a loop, \
say), not as faces of their own. {entity (ID, name or \"$N\" from setup), select (the \
selection spec of oxy_apply's mesh_edit: ids, all, where, loop, ring, face_loop, linked, \
vertex_pairs, folded or any; not from), through? (true also hatches the unselected components behind \
the piece)}. view=uv takes {select} of faces of its own entity and fills them yellow (striped \
yellow and black where they overlap another island). The text \
answers highlight {entity, mode, count, through}.";

const SCREENSHOT_DESCRIPTION: &str = "PNG image. view=editor (live only, the default there): \
the editor viewport as the person sees it (during a test, the game with its interface), with the \
collider view when colliders is set, in display and edges when given. game, free, top and side \
first run the game on an in-memory copy for `seconds`, with inputs (and setup, spawn, until, bot, \
seed and save as in oxy_simulate), then capture: game (the default on files) through the game \
camera, with the game interface drawn as the player shows it, and lists it as ui like \
oxy_simulate, at the same rects, with cursor_free (ui: false leaves both out); free through a \
perspective camera at eye looking at target (3D scenes); top and side through orthographic \
views framing ids: top straight down with -Z up and +X right, side level along -Z, or along -X \
when the framed part is deeper (Z) than wide (X), so the long side spans the image. In 2D \
scenes top and side both show the scene plane. ortho and orbit show the document as it is, \
with no run (seconds, inputs, spawn, until, seed, check_replay, save, bot and ui are refused \
there; setup applies, painting commands excepted): ortho frames ids orthographically from \
direction, as the Estúdio's six views, their box filling the image but for an 8% margin (at \
least 1 cm high; the catalog's screenshot.ortho_margin and ortho_min_height), with the view's \
axes turned as the object align is turned when given (a piece or group turned in the scene seen \
square; 3D scenes; with clip, as the document has it; the catalog's screenshot.ortho_align); \
orbit in perspective around ids at yaw and pitch, far \
enough for them to fit; fov and pitch outside their ranges are held at the nearest end, with a \
warning; with clip and time (or times, tiled) they show the animation posed at \
those instants. uv draws the UVs of entity on its texture (the texture grown by a whole \
number, every face edge in black, each island outlined in a colour of its own, the pixels two \
islands share hatched in magenta and black stripes, which no paint looks like, highlighted \
faces in yellow, striped yellow and black where they overlap) and answers islands, overlaps \
(pairs of \
faces of different islands on one another), overlapping_faces, scale and size; live the editor \
draws it, in the scene open there unless scene is given. uv takes only entity, highlight, show, \
wire, scale and scene: setup, display, edges and every other option are refused there. display \
(textured, solid, wireframe) and edges draw the pieces as the Estúdio's display modes, in every \
view but uv; highlight draws components of a piece. ortho and orbit draw behind the pieces the \
Estúdio's dark neutral stage (backdrop: neutral, the default for solid and wireframe, whose \
light edges are made for it) or the scene's own background (backdrop: scene, the default for \
textured); 2D scenes keep theirs. Light: in 3D scenes every view but uv lights shapes from \
one fixed world direction, toward (0.45, 0.8, 0.55), each face showing its colour times 0.35 + \
0.65 × max(n·l, 0), so a face turned away shows at 35% of its colour; 2D scenes and view=uv \
show colours unlit. For exact colours read oxy_studio what: texture. Pixels painted in the editor and not \
saved yet show on objects in every view (up to 64 MiB of them for the views but editor; the \
rest are named in textures_omitted with a warning and show as saved); an interface image \
painted and not saved yet shows as saved. The image is \
width × height pixels, by default the game window's (see width). The text gives the time (in \
the views that run), the scene, view_size (the image's size, of each tile with times) and the \
camera used (position, forward, and fov or the visible width and height in metres), replay \
when check_replay is set and bot with a bot; ortho and orbit add backdrop, and with clip, clip \
{entity, clip, times, tiles [{time, column, row}] (each instant's tile, left to right then top \
to bottom from column 0, row 0 at the top left), grid, image_size}.";

/// Values of oxy_console's origin.
const CONSOLE_ORIGINS: [&str; 4] = ["editor", "agente", "jogo", "logica"];
/// Values of oxy_console's level.
const CONSOLE_LEVELS: [&str; 3] = ["log", "warn", "error"];

const PLAY_DESCRIPTION: &str = "Live only: plays a test of the game in the editor for the \
person to watch, without taking their mouse or keyboard: start shows the game as Jogar does and \
it goes on while the editor window is in the background; the bar shows Agente jogando and an \
Assumir button, which hands the test to the person (driven_by becomes person), as Retomar does \
on a paused test. stop, resume and input work only on a test you play (driven_by agent), never \
on the person's; pause and inspect work on any. While a test runs, edits are refused. The answer is the new play state, as in oxy_status (driven_by, \
advancing, queued_until, time, script_errors…; after stop, the errors the test had when it \
stopped); start may add warnings, what the test goes on without. Game time goes on only while advancing is true (the person \
opening Lógica, for one, pauses the test). Play in real time differs from run to run; check \
results that must repeat with oxy_simulate. inspect answers {entity, time, state?, truncated?, \
script_time?} as oxy_simulate's, the cost since start or reload.";

const PLAY_INPUTS: &str = "action input: inputs in oxy_simulate's form (press, release, \
movement, look, click, escape, wheel; actions and clicked objects by ID or name; clicks by point are \
refused, the editor's game view having its panel's size), `at` being seconds of \
game time from now, or from the last input still waiting (queued_until), so batches queue up in \
order; a batch with one bad input queues none. Refused while the test is paused. A pause, a scene change or a restart drops the inputs still waiting, and keys \
and movement held stop.";

const SAVE_DESCRIPTION: &str = "Live only: saves the project open in the editor, as its Salvar \
does, only when the person allowed it (Preferências do editor > Permitir que agentes salvem, off \
by default): oxy_status can_save says whether you may now, save_refusal why not. Everything \
unsaved is written, the person's own changes too; the previous file is kept first as \
project.oxy.json.agente.bak. Refused during a test, while the editor is busy, and for a project \
that was never saved or is an example copy (saving it asks the person for a folder). Answers \
{saved, previous_version}; a save of a project of the old layout organizes it in folders as the \
person's first save does, adding converted (what moved) and a note when that restarted the \
editor's undo history (the steps before named the files by their old paths), or warnings with why \
it stayed in the old layout. With conversion_pending in oxy_status, tell the person first that \
the edits so far will stop being undoable. Save only when the person asks or agrees.";

/// Values of oxy_play's action.
const PLAY_ACTIONS: [&str; 6] = ["start", "stop", "pause", "resume", "input", "inspect"];

/// Project-level commands: they take no `scene`, so the tool's default scene is not added
/// (commands refuse unknown fields).
const PROJECT_OPS: [&str; 24] = [
    "rename_project",
    "set_start_scene",
    "set_game_settings",
    "set_palette",
    "create_scene",
    "rename_scene",
    "duplicate_scene",
    "delete_scene",
    "rename_asset",
    "delete_asset",
    "create_folder",
    "rename_folder",
    "move",
    "delete_folder",
    "create_input_action",
    "rename_input_action",
    "set_input_key",
    "delete_input_action",
    "create_surface",
    "update_surface",
    "delete_surface",
    "create_variable",
    "update_variable",
    "delete_variable",
];

fn text_arg(args: &Json, key: &str) -> Option<String> {
    args[key].as_str().map(str::to_owned)
}

/// The game view size asked for, side by side: the run gives a side left out the game window's,
/// setup included (see `headless::game_view`).
fn view_size(args: &Json) -> [Option<u32>; 2] {
    ["width", "height"].map(|key| {
        args[key]
            .as_u64()
            .map(|v| v.min(u64::from(u32::MAX)) as u32)
    })
}

/// This server as oxy_status reports it: its version and, without git, which build runs: a
/// fingerprint of its executable and when the executable was written. Read once.
fn server_info() -> Json {
    static INFO: std::sync::OnceLock<Json> = std::sync::OnceLock::new();
    INFO.get_or_init(|| {
        let mut info = json!({"version": export::engine_version()});
        if let Ok(executable) = std::env::current_exe() {
            if let Ok(bytes) = std::fs::read(&executable) {
                info["build"] = json!(fingerprint(&bytes));
            }
            if let Ok(written) = std::fs::metadata(&executable).and_then(|m| m.modified()) {
                info["built_at"] = json!(utc(written));
            }
        }
        info
    })
    .clone()
}

/// 16 hex digits that change with any byte of `bytes`: another build, another fingerprint.
fn fingerprint(bytes: &[u8]) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for chunk in bytes.chunks(8) {
        let mut word = [0; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        hash = (hash ^ u64::from_le_bytes(word))
            .wrapping_mul(0x0000_0100_0000_01b3)
            .rotate_left(29);
    }
    let length = bytes.len() as u64;
    format!(
        "{:016x}",
        random::hash(&[&hash.to_le_bytes(), &length.to_le_bytes()])
    )
}

/// A short number for reports: f32 noise such as 0.4000000059604645 would hide the value.
fn short(value: f32) -> f64 {
    (f64::from(value) * 10_000.).round() / 10_000.
}
fn short3(value: Vec3) -> [f64; 3] {
    value.to_array().map(short)
}

/// The object an ortho view follows (`align`): its ID, its rotation in the scene and, when it is
/// mirrored, the warning that its own X runs against the view's.
#[derive(Debug, PartialEq)]
struct Aligned {
    id: Id,
    turn: glam::Quat,
    warning: Option<String>,
}

/// Where oxy_screenshot looks from, as asked; object IDs wait for the run (or, for the views
/// of the document, for the setup).
#[derive(Debug, PartialEq)]
enum Shot {
    Game,
    Free {
        eye: [f32; 3],
        target: Aim,
        fov: f32,
    },
    Top(Vec<String>),
    Side(Vec<String>),
    Ortho {
        direction: CameraView,
        ids: Vec<String>,
        /// The object (ID, name or `"$N"`) whose rotation the view's axes follow.
        align: Option<String>,
    },
    Orbit {
        ids: Vec<String>,
        yaw: f32,
        pitch: f32,
        fov: f32,
    },
}
#[derive(Debug, PartialEq)]
enum Aim {
    Point([f32; 3]),
    Object(String),
}

/// The orbit view's angles when left out, in degrees: from the front right and a little above,
/// as the editor opens a scene.
const ORBIT_YAW: f32 = 35.;
const ORBIT_PITCH: f32 = 25.;
const ORBIT_FOV: f32 = 40.;
/// The size of each tile of a capture of several instants when width and height are left out.
const TILE_SIZE: [u32; 2] = [512, 512];
/// What only a run of the game takes: the views of the document refuse them.
const RUN_OPTIONS: [&str; 9] = [
    "seconds",
    "inputs",
    "spawn",
    "until",
    "seed",
    "check_replay",
    "save",
    "bot",
    "ui",
];

impl Shot {
    fn parse(view: &str, args: &Json) -> Result<Self, String> {
        let point = |key: &str| -> Result<Option<[f32; 3]>, String> {
            match &args[key] {
                Json::Null => Ok(None),
                value => serde_json::from_value(value.clone())
                    .map(Some)
                    .map_err(|_| format!("{key} precisa ser [x, y, z]")),
            }
        };
        let ids = || -> Result<Vec<String>, String> {
            match &args["ids"] {
                Json::Null => Ok(Vec::new()),
                value => serde_json::from_value(value.clone())
                    .map_err(|_| "ids precisa ser uma lista de IDs".to_owned()),
            }
        };
        let number = |key: &str, default: f32| -> Result<f32, String> {
            match &args[key] {
                Json::Null => Ok(default),
                value => Ok(value
                    .as_f64()
                    .ok_or_else(|| format!("{key} precisa ser um número"))?
                    as f32),
            }
        };
        if view != "ortho" && !args["align"].is_null() {
            return Err(format!(
                "align só vale em view=ortho, que gira as seis vistas com um objeto; view={view} \
                 não o usa"
            ));
        }
        match view {
            "game" => Ok(Self::Game),
            "free" => {
                let eye = point("eye")?.ok_or("view=free precisa de eye: [x, y, z]")?;
                let target = match &args["target"] {
                    Json::String(id) => Aim::Object(id.clone()),
                    Json::Null => {
                        return Err(
                            "view=free precisa de target: [x, y, z] ou o ID de um objeto".into(),
                        );
                    }
                    _ => Aim::Point(point("target")?.unwrap_or_default()),
                };
                Ok(Self::Free {
                    eye,
                    target,
                    fov: number("fov", 60.)?,
                })
            }
            "top" => Ok(Self::Top(ids()?)),
            "side" => Ok(Self::Side(ids()?)),
            "ortho" => {
                let direction = match &args["direction"] {
                    Json::Null => CameraView::Front,
                    Json::String(name) => CameraView::from_name(name).ok_or_else(|| {
                        format!(
                            "direction não conhece {name}; use {}",
                            CameraView::ALL.map(CameraView::name).join(", ")
                        )
                    })?,
                    _ => {
                        return Err(
                            "direction precisa ser front, back, left, right, top ou bottom".into(),
                        );
                    }
                };
                let align = match &args["align"] {
                    Json::Null => None,
                    Json::String(text) if !text.trim().is_empty() => Some(text.clone()),
                    _ => {
                        return Err(
                            "align precisa ser o ID, o nome ou o \"$N\" de um objeto, cuja \
                             rotação a vista segue"
                                .into(),
                        );
                    }
                };
                Ok(Self::Ortho {
                    direction,
                    ids: ids()?,
                    align,
                })
            }
            "orbit" => Ok(Self::Orbit {
                ids: ids()?,
                yaw: number("yaw", ORBIT_YAW)?,
                pitch: number("pitch", ORBIT_PITCH)?,
                fov: number("fov", ORBIT_FOV)?,
            }),
            other => Err(format!("Vista desconhecida: {other}")),
        }
    }

    /// Whether this view shows the document as it is, with no run.
    fn is_modeling(&self) -> bool {
        matches!(self, Self::Ortho { .. } | Self::Orbit { .. })
    }

    /// What the camera holds to its range, as warnings: a field of view outside
    /// [`oxy_render::offscreen::FOV_DEGREES`] and an orbit steeper than
    /// [`oxy_render::offscreen::MAX_ORBIT_PITCH`].
    fn held_values(&self) -> Vec<String> {
        let range = oxy_render::offscreen::FOV_DEGREES;
        let mut held = Vec::new();
        let (view, fov, pitch) = match self {
            Self::Free { fov, .. } => ("free", *fov, None),
            Self::Orbit { fov, pitch, .. } => ("orbit", *fov, Some(*pitch)),
            _ => return held,
        };
        if fov.is_finite() && !range.contains(&fov) {
            held.push(format!(
                "fov {fov} virou {}: a vista {view} aceita fov de {} a {} graus",
                oxy_render::offscreen::held_fov(fov),
                range.start(),
                range.end()
            ));
        }
        let most = oxy_render::offscreen::MAX_ORBIT_PITCH;
        if let Some(pitch) = pitch
            && pitch.is_finite()
            && pitch.abs() > most
        {
            held.push(format!(
                "pitch {pitch} virou {}: a vista orbit aceita pitch de -{most} a {most} graus",
                pitch.clamp(-most, most)
            ));
        }
        held
    }

    /// The object whose rotation an ortho view follows (`align`), found in `scene` (by ID, name
    /// or `"$N"` from setup), and that rotation in the scene; none without `align`. Refused in
    /// 2D scenes, whatever the object's rotation, since their view never turns.
    fn aligned(&self, scene: &Scene, setup: &[Applied]) -> Result<Option<Aligned>, String> {
        let Self::Ortho {
            align: Some(text), ..
        } = self
        else {
            return Ok(None);
        };
        if scene.kind == SceneKind::TwoD {
            return Err("Cenas 2D mostram o plano da cena sem girar a vista; tire align".into());
        }
        let text = headless::resolve(text, setup)?;
        let entity = scene.find_entity(&text, "align")?;
        let world = scene.world_matrix(&entity.id)?;
        let flat = || {
            format!(
                "align: {} está achatado (escala zero nele ou num pai) e não tem uma rotação \
                 para a vista seguir",
                entity.name
            )
        };
        if !world.is_finite() || world.determinant().abs() < 1e-12 {
            return Err(flat());
        }
        // A mirror (negative determinant) is not a rotation: glam moves its sign into the scale
        // along X, so the object's own X runs against the rotation's.
        let (_, turn, _) = world.to_scale_rotation_translation();
        let turn = turn.normalize();
        if !turn.is_finite() {
            return Err(flat());
        }
        let warning = (world.determinant() < 0.).then(|| {
            format!(
                "align: {} está espelhado (escala negativa nele ou num pai): a vista segue a \
                 rotação dele sem o espelho, e o eixo X dele aponta ao contrário do que a \
                 direction diz (em front, o +X dele fica à esquerda); right e up da resposta \
                 são as direções certas",
                entity.name
            )
        });
        Ok(Some(Aligned {
            id: entity.id.clone(),
            turn,
            warning,
        }))
    }

    /// The camera of the capture, with objects (by ID, name or `"$N"` from setup) found in
    /// `scene`: the running one, or the document's for the views of the document. An ortho
    /// view's axes are the scene's turned by `turn` (see [`Self::aligned`]).
    fn resolve(
        &self,
        scene: &Scene,
        setup: &[Applied],
        turn: glam::Quat,
    ) -> Result<ShotView, String> {
        let object = |text: &str, what: &str| {
            let text = headless::resolve(text, setup)?;
            scene.find_entity(&text, what).map(|e| e.id.clone())
        };
        let ids = |ids: &[String]| {
            ids.iter()
                .map(|id| object(id, "ids"))
                .collect::<Result<Vec<_>, _>>()
        };
        let framed = |ids: Vec<Id>| oxy_render::offscreen::framed_bounds(scene, &ids);
        Ok(match self {
            Self::Game => ShotView::Game,
            Self::Free { eye, target, fov } => {
                let target = match target {
                    Aim::Point(point) => Vec3::from(*point),
                    Aim::Object(text) => {
                        let id = object(text, "target")?;
                        match framed(vec![id.clone()]) {
                            Ok(bounds) => (bounds.min + bounds.max) * 0.5,
                            // Groups and cameras are aimed at by their position.
                            Err(_) => scene.world_matrix(&id)?.w_axis.truncate(),
                        }
                    }
                };
                ShotView::Free {
                    eye: Vec3::from(*eye),
                    target,
                    fov: *fov,
                }
            }
            Self::Top(list) => ShotView::Top(framed(ids(list)?)?),
            Self::Side(list) => ShotView::Side(framed(ids(list)?)?),
            Self::Ortho {
                direction,
                ids: list,
                ..
            } => ShotView::Ortho {
                direction: *direction,
                bounds: oxy_render::offscreen::framed_bounds_turned(scene, &ids(list)?, turn)?,
                turn,
            },
            Self::Orbit {
                ids: list,
                yaw,
                pitch,
                fov,
            } => ShotView::Orbit {
                bounds: framed(ids(list)?)?,
                yaw: *yaw,
                pitch: *pitch,
                fov: *fov,
            },
        })
    }
}

/// `view` framing what both it and `other` frame (views of the document only).
fn widened(view: ShotView, other: &ShotView) -> ShotView {
    let join =
        |a: &oxy_core::collision::Aabb, b: &oxy_core::collision::Aabb| oxy_core::collision::Aabb {
            min: a.min.min(b.min),
            max: a.max.max(b.max),
        };
    match (view, other) {
        // Both are measured along the same turned axes: the turn is the document's.
        (
            ShotView::Ortho {
                direction,
                bounds,
                turn,
            },
            ShotView::Ortho { bounds: more, .. },
        ) => ShotView::Ortho {
            direction,
            bounds: join(&bounds, more),
            turn,
        },
        (
            ShotView::Orbit {
                bounds,
                yaw,
                pitch,
                fov,
            },
            ShotView::Orbit { bounds: more, .. },
        ) => ShotView::Orbit {
            bounds: join(&bounds, more),
            yaw,
            pitch,
            fov,
        },
        (view, _) => view,
    }
}

/// How a capture asks the pieces to be drawn: `display` and `edges` over the game's way.
fn display_arg(args: &Json) -> Result<oxy_render::Display, String> {
    let mode = match &args["display"] {
        Json::Null => None,
        Json::String(name) => Some(name.as_str()),
        _ => {
            return Err(format!(
                "display precisa ser um destes: {}",
                oxy_render::DISPLAY_MODES.join(", ")
            ));
        }
    };
    let edges = match &args["edges"] {
        Json::Null => None,
        Json::Bool(edges) => Some(*edges),
        _ => return Err("edges precisa ser true ou false".into()),
    };
    oxy_render::Display::asked(Default::default(), mode, edges)
}

/// What a capture of the document draws behind the pieces.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Backdrop {
    /// The Estúdio's neutral stage, in 3D scenes.
    Neutral,
    /// The scene's own background.
    Scene,
}

/// The values of `backdrop`, in the order of [`Backdrop`].
const BACKDROPS: [&str; 2] = ["neutral", "scene"];

/// `backdrop` of a capture of the document drawn in `display`: neutral by default for the
/// solid and wireframe displays, whose grey faces and light edges are made for the Estúdio's
/// dark stage, the scene's own for textured, as the game shows it.
fn backdrop_arg(args: &Json, display: oxy_render::Display) -> Result<Backdrop, String> {
    match &args["backdrop"] {
        Json::Null if display.mode == oxy_render::DisplayMode::Textured => Ok(Backdrop::Scene),
        Json::Null => Ok(Backdrop::Neutral),
        Json::String(name) if name == "neutral" => Ok(Backdrop::Neutral),
        Json::String(name) if name == "scene" => Ok(Backdrop::Scene),
        _ => Err(format!(
            "backdrop precisa ser um destes: {}",
            BACKDROPS.join(", ")
        )),
    }
}

fn display_text(display: oxy_render::Display) -> Json {
    json!({"mode": display.mode.name(), "edges": display.edges})
}

/// The instants of an animation a capture of the document shows: `clip` (of `entity`, or the
/// only object of the scene with an animation of that name) at `time`, or at each of `times`.
#[derive(Debug, PartialEq)]
struct Poses {
    entity: Option<String>,
    clip: String,
    times: Vec<f32>,
    /// Asked by `times` (a list, even of one instant), whose tiles are [`TILE_SIZE`] by
    /// default, rather than by `time`.
    tiled: bool,
}

impl Poses {
    fn parse(args: &Json) -> Result<Option<Self>, String> {
        let tiled = !args["times"].is_null();
        let times = match (&args["time"], &args["times"]) {
            (Json::Null, Json::Null) => None,
            (time, Json::Null) => Some(vec![
                time.as_f64()
                    .ok_or("time precisa ser um número de segundos")? as f32,
            ]),
            (Json::Null, Json::Array(list)) => Some(
                list.iter()
                    .map(|t| t.as_f64().map(|t| t as f32))
                    .collect::<Option<Vec<f32>>>()
                    .ok_or("times precisa ser uma lista de segundos")?,
            ),
            (Json::Null, _) => return Err("times precisa ser uma lista de segundos".into()),
            _ => return Err("Informe time ou times, não os dois".into()),
        };
        let clip = match &args["clip"] {
            Json::Null => None,
            Json::String(clip) => Some(clip.clone()),
            _ => return Err("clip precisa ser o ID ou o nome de uma animação".into()),
        };
        let (clip, times) = match (clip, times) {
            (None, None) => return Ok(None),
            (None, Some(_)) => return Err("time e times pedem clip, a animação a posar".into()),
            (Some(_), None) => return Err("clip pede time (segundos) ou times (até 9)".into()),
            (Some(clip), Some(times)) => (clip, times),
        };
        if times.is_empty() || times.len() > oxy_render::offscreen::MAX_TILES {
            return Err(format!(
                "times: de 1 a {} instantes por captura",
                oxy_render::offscreen::MAX_TILES
            ));
        }
        if let Some(bad) = times.iter().find(|t| !t.is_finite() || **t < 0.) {
            return Err(format!(
                "times: {bad} não é um número de segundos de 0 em diante"
            ));
        }
        let entity = match &args["entity"] {
            Json::Null => None,
            Json::String(entity) => Some(entity.clone()),
            _ => return Err("entity precisa ser o ID ou o nome do dono da animação".into()),
        };
        Ok(Some(Self {
            entity,
            clip,
            times,
            tiled,
        }))
    }

    /// The owner and the animation in `scene`.
    fn find<'a>(
        &self,
        scene: &'a Scene,
        setup: &[Applied],
    ) -> Result<(&'a Entity, &'a oxy_core::animation::Clip), String> {
        let named = |clip: &oxy_core::animation::Clip| {
            clip.id == self.clip
                || clip.name.trim().to_lowercase() == self.clip.trim().to_lowercase()
        };
        if let Some(text) = &self.entity {
            let owner = scene.find_entity(&headless::resolve(text, setup)?, "entity")?;
            let clip = owner
                .clips
                .iter()
                .find(|clip| named(clip))
                .ok_or_else(|| format!("{} não tem a animação {}", owner.name, self.clip))?;
            return Ok((owner, clip));
        }
        let found: Vec<_> = scene
            .entities
            .iter()
            .flat_map(|owner| {
                owner
                    .clips
                    .iter()
                    .filter(|c| named(c))
                    .map(move |c| (owner, c))
            })
            .collect();
        match found.as_slice() {
            [one] => Ok(*one),
            [] => Err(format!(
                "Nenhum objeto da cena {} tem a animação {}",
                scene.name, self.clip
            )),
            many => Err(format!(
                "A animação {} existe em {}; informe entity, o dono",
                self.clip,
                many.iter()
                    .map(|(owner, _)| owner.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }
}

/// The camera a capture used, for the agent to read the image with.
fn camera_text(camera: &CameraState, size: [u32; 2]) -> Json {
    let mut text = json!({
        "position": short3(camera.eye()),
        "forward": short3(camera.forward()),
    });
    if camera.is_orthographic() {
        let height = if camera.kind == SceneKind::TwoD {
            camera.orthographic_size * 2.
        } else {
            camera.orthographic_half_height() * 2.
        };
        text["projection"] = json!("orthographic");
        text["height"] = json!(short(height));
        text["width"] = json!(short(height * size[0] as f32 / size[1].max(1) as f32));
    } else {
        text["projection"] = json!("perspective");
        text["fov"] = json!(short(camera.fov));
    }
    text
}

impl Tools {
    /// Answers the tool `name` called with `args`. An answer that came from an editor of another
    /// version than this server's says so: `version_warning` in an answer that is a JSON object,
    /// and in brackets after the text of a plain-text answer (the editor view's screenshot, whose
    /// image stays) and of a refusal, which may be the very command or field the other version
    /// does not know.
    pub fn call(&mut self, name: &str, args: &Json) -> Result<Output, String> {
        self.mismatch = None;
        let answer = self.answer(name, args);
        match (answer, self.mismatch.take()) {
            (Ok(mut output), Some(warning)) => Ok(if output.text.starts_with('{') {
                with_text_field(output, "version_warning", &warning)
            } else {
                output.text.push_str(&format!(" [{warning}]"));
                output
            }),
            (Err(error), Some(warning)) => Err(format!("{error} [{warning}]")),
            (answer, None) => answer,
        }
    }

    fn answer(&mut self, name: &str, args: &Json) -> Result<Output, String> {
        match name {
            "oxy_status" => self.status(),
            "oxy_new_project" => self.new_project(args),
            "oxy_catalog" => catalog(args).map(Output::json),
            // Bad options fail before any editor or file is reached; live, the editor answers
            // through the same query::answer.
            "oxy_project" | "oxy_scene" | "oxy_entity" | "oxy_find" => {
                let request = match name {
                    "oxy_project" => {
                        query::ProjectQuery::parse(args)?;
                        "summary"
                    }
                    "oxy_scene" => {
                        query::TreeQuery::parse(args)?;
                        "scene_tree"
                    }
                    "oxy_entity" => {
                        query::EntityQuery::parse(args)?;
                        "entity"
                    }
                    _ => {
                        text_arg(args, "text").ok_or("Informe text")?;
                        query::Page::parse(args, query::FIND_LIMIT)?;
                        "find"
                    }
                };
                let read = self.read(args, request, |p, scene, root| {
                    if request == "summary" {
                        return query::summary_in(p, Some(root), args, &|_| false);
                    }
                    let mut answer = query::answer(p, scene, request, args)?;
                    if request == "entity" {
                        query::describe_scripts(&mut answer, p, scene, root);
                    }
                    Ok(answer)
                })?;
                Ok(match request {
                    "entity" => with_unknown_options(read, name, args),
                    _ => read,
                })
            }
            "oxy_studio" => self.studio(args),
            "oxy_validate" => self.validate(args),
            "oxy_apply" => self.apply(args),
            "oxy_simulate" => self
                .simulate(args)
                .map(|output| with_unknown_options(output, name, args)),
            "oxy_screenshot" => self.screenshot(args),
            "oxy_import" => self.import(args),
            "oxy_scripts" => self.scripts(args),
            "oxy_export" => self.export(args),
            "oxy_select" | "oxy_frame" | "oxy_undo" | "oxy_redo" | "oxy_console" | "oxy_play"
            | "oxy_save" => {
                // Bad options fail before the editor is looked for.
                if name == "oxy_console" {
                    query::ConsoleQuery::parse(args)?;
                }
                if name == "oxy_play" {
                    Self::check_play(args)?;
                }
                let Target::Live(port) = self.target(args)? else {
                    return Err(match name {
                        "oxy_play" => {
                            "O teste ao vivo só existe com o projeto aberto no editor. Nos \
                             arquivos, teste com o oxy_simulate."
                        }
                        "oxy_save" => {
                            "Nos arquivos não há o que salvar: cada oxy_apply e cada oxy_import \
                             já salva o projeto, e .oxy/agente/project.oxy.json.bak guarda como \
                             ele estava antes da primeira mudança desta sessão do servidor."
                        }
                        _ => "Esta ferramenta só funciona com o projeto aberto no editor.",
                    }
                    .into());
                };
                let (method, params) = match name {
                    "oxy_select" => (
                        "select",
                        json!({"ids": args["ids"], "scene": args["scene"]}),
                    ),
                    "oxy_frame" => ("frame", json!({})),
                    "oxy_undo" => ("undo", json!({})),
                    // Every option the editor reads, and nothing else (not `project`).
                    "oxy_console" => (
                        "console",
                        query::ConsoleQuery::KEYS
                            .iter()
                            .map(|key| ((*key).to_owned(), args[*key].clone()))
                            .collect(),
                    ),
                    // A read, with its own method: it neither waits for the person's drag
                    // nor goes into the status other tools read to find editors.
                    "oxy_play" if args["action"] == "inspect" => {
                        ("test_object", json!({"entity": args["entity"]}))
                    }
                    "oxy_play" => (
                        "play",
                        json!({"action": args["action"], "scene": args["scene"],
                               "inputs": args["inputs"]}),
                    ),
                    "oxy_save" => ("save", json!({})),
                    _ => ("redo", json!({})),
                };
                self.live(port, method, params).map(Output::json)
            }
            other => Err(format!("Ferramenta desconhecida: {other}")),
        }
    }

    /// oxy_play's arguments, checked before any editor is looked for: a known action, and
    /// inputs in oxy_simulate's form for input.
    fn check_play(args: &Json) -> Result<(), String> {
        let action = args["action"].as_str().unwrap_or_default();
        if !PLAY_ACTIONS.contains(&action) {
            return Err(format!(
                "action inválido: `{action}`; use {}",
                PLAY_ACTIONS.join(", ")
            ));
        }
        // inspect without entity reads every file's cost.
        match (&args["entity"], action) {
            (Json::String(_), "inspect") | (Json::Null, _) => {}
            (_, "inspect") => return Err("entity precisa ser um texto (ID ou nome)".into()),
            _ => return Err("entity só vale com action inspect".into()),
        }
        match &args["inputs"] {
            Json::Null if action == "input" => Err("Informe inputs para action input".into()),
            Json::Null => Ok(()),
            _ if action != "input" => Err("inputs só vale com action input".into()),
            inputs => {
                let inputs = serde_json::from_value::<Vec<headless::InputEvent>>(inputs.clone())
                    .map_err(|e| format!("Entradas inválidas: {e}"))?;
                // The editor's game view takes whatever size its panel has.
                if inputs.iter().any(|input| {
                    matches!(input, headless::InputEvent::Click { point: Some(_), .. })
                }) {
                    return Err(
                        "click com point só vale no oxy_simulate e no oxy_screenshot, \
                                que medem a vista do jogo em width × height; no teste ao vivo, \
                                clique pelo objeto (entity)"
                            .into(),
                    );
                }
                Ok(())
            }
        }
    }

    fn status(&mut self) -> Result<Output, String> {
        let mut editors = Vec::new();
        for info in self.discover() {
            // Only this read checks the scripts and lists the test's script errors: the other
            // tools ask for the status to find editors.
            let status = self.live(
                info.port,
                "status",
                json!({"scripts": true, "script_errors": true}),
            );
            match status {
                Ok(mut status) => {
                    // Both versions, and what it means when they differ.
                    if let Some(version) = self.editor_version(info.port) {
                        if status.get("editor").is_none() {
                            status["editor"] = json!(version);
                        }
                        if version != export::engine_version() {
                            status["version_warning"] = json!(version_warning(&version));
                        }
                    }
                    editors.push(status);
                }
                Err(_) => continue,
            }
        }
        Ok(Output::json(json!({
            "server": server_info(),
            "editors": editors,
            "how_targets_work": "With one editor open (agents allowed in Preferências do editor), \
                tools act on it live: edits show at once, are undoable with Ctrl+Z and the person \
                saves (oxy_save saves for them only when they allow it: can_save). Pass `project` \
                (a folder or project.oxy.json) to pick an editor by project, or to edit the files \
                directly when no editor has that project open. Scripts are files: oxy_scripts \
                write (or your file tools) saves them at once, live too and while the person \
                tests the game, which reloads them; edits of the document (oxy_apply, \
                oxy_import) are refused while a test runs.",
        })))
    }

    /// Connected editor on `port`, reconnecting once if the connection dropped.
    fn live(&mut self, port: u16, method: &str, params: Json) -> Result<Json, String> {
        for attempt in 0..2 {
            if !self.live.contains_key(&port) {
                let info = self
                    .discover()
                    .into_iter()
                    .find(|e| e.port == port)
                    .ok_or("O editor foi fechado.")?;
                self.live.insert(port, LiveEditor::connect(&info)?);
            }
            // Finding the editors asks each for its status; what a tool then asks one of them
            // is what its answer is made of.
            if method != "status"
                && let Some(version) = self.editor_version(port)
                && version != export::engine_version()
            {
                self.mismatch = Some(version_warning(&version));
            }
            match self
                .live
                .get_mut(&port)
                .unwrap()
                .request(method, params.clone())
            {
                Err(error) if attempt == 0 && error.contains("conexão") => {
                    self.live.remove(&port);
                }
                Err(error) if error == editors::NO_ANSWER => {
                    // Its late answer would be read as the next request's.
                    self.live.remove(&port);
                    return Err(error);
                }
                result => return result,
            }
        }
        unreachable!()
    }

    /// The editors that announced themselves (see `editors::discover_in`).
    fn discover(&self) -> Vec<editors::EditorInfo> {
        let dir = self.agents_dir.clone().or_else(editors::discovery_dir);
        editors::discover_in(dir.as_deref())
    }

    /// The version of the editor connected on `port`, when it said one.
    fn editor_version(&self, port: u16) -> Option<String> {
        self.live.get(&port)?.version.clone()
    }

    /// Why the document the editor on `port` sent could not be read, `error` being what serde
    /// said: a name this server does not know points to a newer editor; anything else, to
    /// editor and server not being of one version.
    fn unread_document(&self, port: u16, error: &serde_json::Error) -> String {
        let server = export::engine_version();
        let what = match migration::unknown_name(error) {
            Some(name) => {
                format!("O projeto aberto no editor tem {name}, que este servidor MCP não conhece")
            }
            None => format!(
                "Este servidor MCP não conseguiu ler o projeto que o editor enviou ({})",
                migration::explain(error)
            ),
        };
        match self.editor_version(port) {
            // The call's refusal ends with both versions (see `version_warning`).
            Some(editor) if editor != server => {
                format!("{what}: o editor e o servidor são de versões diferentes.")
            }
            Some(_) => format!(
                "{what}: os dois dizem a versão {server}, mas duas compilações de desenvolvimento \
                 da mesma versão podem ser diferentes. Use o oxy-mcp da pasta desse editor."
            ),
            None => format!(
                "{what}: o editor deve ser de uma versão diferente da deste servidor MCP \
                 ({server}). Use o oxy-mcp da pasta desse editor."
            ),
        }
    }

    fn target(&mut self, args: &Json) -> Result<Target, String> {
        let open: Vec<_> = self
            .discover()
            .into_iter()
            .filter(|e| e.project_name.is_some())
            .collect();
        if let Some(path) = text_arg(args, "project") {
            let path = native(Path::new(&path));
            if let Some(editor) = open.iter().find(|e| {
                e.project_path
                    .as_deref()
                    .is_some_and(|p| editors::same_project(p, &path))
            }) {
                return Ok(Target::Live(editor.port));
            }
            let file = if path.is_dir() {
                path.join(persistence::PROJECT_FILE)
            } else {
                path
            };
            if !file.is_file() {
                return Err(format!("Projeto não encontrado: {}", file.display()));
            }
            return Ok(Target::File(file));
        }
        // Only editors that still answer count.
        let mut alive = Vec::new();
        for editor in open {
            if self.live(editor.port, "status", json!({})).is_ok() {
                alive.push(editor);
            }
        }
        match alive.as_slice() {
            [one] => Ok(Target::Live(one.port)),
            [] => Err(
                "Nenhum editor da OXY com agentes permitidos está aberto. Abra o projeto no \
                editor e ligue Permitir agentes de IA em Preferências do editor, ou informe \
                `project` com a pasta do projeto para editar os arquivos."
                    .into(),
            ),
            many => Err(format!(
                "Há {} editores abertos; informe `project` com um destes: {}",
                many.len(),
                many.iter()
                    .map(|e| e.project_path.as_ref().map_or_else(
                        || e.project_name.clone().unwrap_or_default(),
                        |p| p.display().to_string()
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            )),
        }
    }

    /// The project document: from the editor (unsaved state included) or from disk, with what
    /// opening the files told.
    fn document(
        &mut self,
        target: &Target,
    ) -> Result<(Project, Option<PathBuf>, Vec<String>), String> {
        match target {
            Target::Live(port) => {
                let status = self.live(*port, "status", json!({}))?;
                let project = serde_json::from_value(self.live(*port, "document", json!({}))?)
                    .map_err(|e| self.unread_document(*port, &e))?;
                let root = status["project"]["path"]
                    .as_str()
                    .and_then(|p| Path::new(p).parent().map(Path::to_owned));
                Ok((project, root, Vec::new()))
            }
            Target::File(file) => {
                let (project, report) = open_file(file)?;
                let lines = report.lines().cloned().collect();
                Ok((project, file.parent().map(Path::to_owned), lines))
            }
        }
    }

    fn read(
        &mut self,
        args: &Json,
        method: &str,
        local: impl FnOnce(&Project, &str, &Path) -> Result<Json, String>,
    ) -> Result<Output, String> {
        match self.target(args)? {
            Target::Live(port) => {
                let mut params = args.clone();
                if let Some(map) = params.as_object_mut() {
                    map.remove("project");
                }
                self.live(port, method, params).map(Output::json)
            }
            Target::File(file) => {
                let (project, report) = open_file(&file)?;
                let scene = text_arg(args, "scene").unwrap_or_else(|| project.start_scene.clone());
                let root = file.parent().unwrap_or(Path::new("."));
                let mut answer = local(&project, &scene, root)?;
                add_open_lines(&mut answer, report.lines());
                Ok(Output::json(answer))
            }
        }
    }

    /// oxy_studio: the editor answers live, with the pixels the person has not saved; on files
    /// the project's PNGs are read as the read needs them. Both answer through
    /// `studio::read::answer`, and the floats go out exact.
    fn studio(&mut self, args: &Json) -> Result<Output, String> {
        // Bad options fail before any editor or file is reached.
        oxy_core::studio::read::Query::parse(args)?;
        match self.target(args)? {
            Target::Live(port) => {
                let mut params = args.clone();
                if let Some(map) = params.as_object_mut() {
                    map.remove("project");
                }
                self.live(port, "studio", params).map(Output::exact)
            }
            Target::File(file) => {
                let (project, report) = open_file(&file)?;
                let root = file.parent().unwrap_or(Path::new("."));
                let mut images = TextureCache::default();
                images.configure(root, &project);
                let scene = text_arg(args, "scene").unwrap_or_else(|| project.start_scene.clone());
                let mut answer = oxy_core::studio::read::answer(&project, &images, &scene, args)?;
                add_open_lines(&mut answer, report.lines());
                Ok(Output::exact(answer))
            }
        }
    }

    /// oxy_validate: on files, its warnings also name the scripts the project's objects attach
    /// that its folder lacks, as the editor's do live.
    fn validate(&mut self, args: &Json) -> Result<Output, String> {
        match self.target(args)? {
            Target::Live(port) => {
                let mut params = args.clone();
                if let Some(map) = params.as_object_mut() {
                    map.remove("project");
                }
                let mut answer = self.live(port, "validate", params)?;
                let root = self.live_root(port);
                let root = root.as_deref().map_err(String::as_str);
                self.add_types(&mut answer, root, &Scope::Project, None);
                Ok(Output::json(answer))
            }
            Target::File(file) => {
                let (project, report) = open_file(&file)?;
                let mut answer = query::validation_in(&project, file.parent());
                let root = file.parent().ok_or(script_types::UNSAVED);
                self.add_types(&mut answer, root, &Scope::Project, None);
                // The scripts' lines are among the validation's own.
                let told: Vec<&String> = report
                    .lines()
                    .filter(|line| {
                        !answer["warnings"]
                            .as_array()
                            .is_some_and(|warnings| warnings.iter().any(|w| w == *line))
                    })
                    .collect();
                add_open_lines(&mut answer, told);
                Ok(Output::json(answer))
            }
        }
    }

    fn apply(&mut self, args: &Json) -> Result<Output, String> {
        let mut commands = match &args["commands"] {
            Json::Array(items) => items.clone(),
            _ => return Err("Informe commands como uma lista".into()),
        };
        if let Some(scene) = text_arg(args, "scene") {
            for item in &mut commands {
                let op = item["op"].as_str().unwrap_or_default().to_owned();
                if let Some(map) = item.as_object_mut()
                    && !PROJECT_OPS.contains(&op.as_str())
                    && !map.contains_key("scene")
                {
                    map.insert("scene".into(), json!(scene));
                }
            }
        }
        match self.target(args)? {
            Target::Live(port) => self
                .live(port, "apply", json!({"commands": commands}))
                .map(Output::json),
            Target::File(file) => self
                .apply_on_file(&file, commands, "oxy_apply")
                .map(Output::json),
        }
    }

    /// Applies `commands` to the project file `file` on files, as oxy_apply does, and saves it.
    /// A batch that needs folders organizes a project of the old layout first (an agent may do it
    /// by itself; converted says what changed), and the save of any write does when it can.
    /// `tool` is the tool that writes, noted in the lock it holds meanwhile.
    fn apply_on_file(
        &mut self,
        file: &Path,
        commands: Vec<Json>,
        tool: &str,
    ) -> Result<Json, String> {
        let parsed = command::parse(&Json::Array(commands))?;
        let root = file
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_owned);
        // Nobody else writes the project meanwhile: another agent's write is waited for a
        // moment, and the editor having the project refuses at once.
        let _lock = AgentLock::hold(&root, tool)?;
        let (mut project, mut opened) = open_file(file)?;
        let first = if project.layout == Layout::Legacy && command::needs_tree_layout(&parsed) {
            Some(self.convert_first(file, &mut project, &mut opened.known)?)
        } else {
            None
        };
        let known = persistence::missing_scripts(&project, &root).unwrap_or_default();
        let start = project.start_scene.clone();
        // The tree's commands move files at once (journaled), and attach_script reads
        // the scripts where the batch leaves them.
        let label = match parsed.as_slice() {
            [one] => format!("Agente: {}", one.label()),
            many => format!("Agente: {} comandos", many.len()),
        };
        // The images' pixels are read from their PNGs only for a batch that paints, and the
        // save writes those it painted.
        let mut images = TextureCache::default();
        if command::needs_images(&parsed) {
            images.configure(&root, &project);
        }
        let done = command::apply_on_files(
            &mut project,
            &mut images,
            &start,
            &parsed,
            &root,
            &mut opened.known,
            &label,
        )
        .map_err(|error| match &first {
            Some((converted, _)) => after_conversion(converted, &error.message),
            None => error.message,
        })?;
        let mut report = done.report;
        command::add_warnings(
            &mut report,
            persistence::added_script_warnings(&known, &project, &root),
        );
        let saved = self
            .keep_copies(file, &project, &images)
            .and_then(|copies| {
                save_on_files(file, &mut project, &mut images, &mut opened.known)
                    .map(|(told, converted)| (copies, told, converted))
            });
        let (copies, told, converted) = match saved {
            Ok(saved) => saved,
            Err(error) => {
                let error = put_back(&root, &mut opened.known, &done.files, error);
                return Err(match &first {
                    Some((converted, _)) => after_conversion(converted, &error),
                    None => error,
                });
            }
        };
        command::add_warnings(&mut report, told);
        if let Some((converted, warnings)) = first {
            report["converted"] = converted;
            command::add_warnings(&mut report, warnings);
        } else if let Some(converted) = converted {
            report["converted"] = converted;
        }
        add_open_lines(&mut report, opened.lines());
        report["saved"] = json!(file.display().to_string());
        report["previous_version"] = json!(copies.project.display().to_string());
        if !copies.models.is_empty() {
            report["previous_models"] = json!(copies.models);
        }
        if !copies.textures.is_empty() {
            report["previous_textures"] = json!(copies.textures);
        }
        // Whoever writes the scripts in VS Code gets the API's types.
        if command::needs_scripts(&parsed) {
            match script_files::setup_vscode_when_due(&root) {
                Ok(Some(setup)) => report["vscode"] = setup.json(),
                Ok(None) => {}
                Err(error) => command::add_warnings(&mut report, vec![error]),
            }
        }
        Ok(report)
    }

    /// Organizes `project`, of the old layout and saved at `file`, in folders before a write
    /// that needs them (see `conversion::convert`), with the agent's copy of the project file
    /// kept first; `project` becomes the one saved. Answers what changed, as converted tells it,
    /// with what the save told; refused with why when it cannot be organized now.
    fn convert_first(
        &mut self,
        file: &Path,
        project: &mut Project,
        known: &mut persistence::KnownFiles,
    ) -> Result<(Json, Vec<String>), String> {
        self.keep_copies(file, project, &TextureCache::default())?;
        match conversion::convert(file, project, None, known, conversion::Who::Agent) {
            Ok(done) => {
                let answer = done.json();
                let warnings = done.warnings.clone();
                *project = done.project;
                Ok((answer, warnings))
            }
            Err(error) => Err(format!(
                "Este projeto ainda está no formato antigo, sem pastas, e o pedido precisa de \
                 pastas; ele não pôde ser organizado em pastas agora: {error}"
            )),
        }
    }

    /// oxy_scripts: the arguments checked first; then the editor answers live, telling its
    /// Console what an agent wrote, or the project's folder on files. Check, write and edit get
    /// the type check from this process both ways (see `add_types`).
    fn scripts(&mut self, args: &Json) -> Result<Output, String> {
        let request = script_files::Request::parse(args)?;
        match self.target(args)? {
            // Live, renaming and deleting are the editor's commands, on its project's folder.
            Target::Live(port) => {
                let mut params = args.clone();
                if let Some(map) = params.as_object_mut() {
                    map.remove("project");
                }
                let mut answer = self.live(port, "scripts", params)?;
                if let Some((scope, text)) = types_scope(&request, &answer) {
                    let root = self.live_root(port);
                    let root = root.as_deref().map_err(String::as_str);
                    let text = text
                        .as_ref()
                        .map(|(path, text)| (path.as_str(), text.as_str()));
                    self.add_types(&mut answer, root, &scope, text);
                }
                Ok(Output::json(answer))
            }
            Target::File(file) => {
                let root = file.parent().unwrap_or(Path::new("."));
                // Renaming and deleting are oxy_apply's commands: the objects and the require
                // follow.
                let taken = |folder: &str, name: &str| script_files::taken_in(root, folder, name);
                if let Some(commands) = request.commands(&taken) {
                    let mut report = self
                        .apply_on_file(&file, commands?, "oxy_scripts")
                        .map_err(|error| script_files::without_command(&error))?;
                    request.add_to(&mut report);
                    return Ok(Output::json(report));
                }
                // Writing waits for nobody else to write the project; refused while the editor
                // has it.
                let writes =
                    request.written().is_some() || request == script_files::Request::Vscode;
                let lock = match writes {
                    true => Some(AgentLock::hold(root, "oxy_scripts")?),
                    false => None,
                };
                // Which scripts objects attach; the files are answered all the same without it.
                let opened = open_file(&file);
                let project = opened.as_ref().ok().map(|(project, _)| project);
                let mut answer =
                    script_files::answer(root, project, &request, &mut self.kept)?.json;
                // The type check reads a mirror of its own, after the write.
                drop(lock);
                if let Some((scope, text)) = types_scope(&request, &answer) {
                    let text = text
                        .as_ref()
                        .map(|(path, text)| (path.as_str(), text.as_str()));
                    self.add_types(&mut answer, Ok(root), &scope, text);
                }
                let lines = match &opened {
                    Ok((_, report)) => report.lines().cloned().collect(),
                    Err(error) => vec![format!(
                        "O projeto não abriu, então não dá para saber que objetos usam os \
                         scripts (used_by e unused não valem): {error}"
                    )],
                };
                add_open_lines(&mut answer, &lines);
                Ok(Output::json(answer))
            }
        }
    }

    /// The type check of `scope` (see `script_types::answer`) in `answer`, the project's folder
    /// being `root` (or why there is none), in place of the `types_unavailable` the editor and
    /// the files answer: one place for both targets, run by this process only. Its findings
    /// never block what the answer did.
    fn add_types(
        &mut self,
        answer: &mut Json,
        root: Result<&Path, &str>,
        scope: &Scope,
        text: Option<(&str, &str)>,
    ) {
        if !answer.is_object() {
            return;
        }
        let checker = self.luau_lsp();
        let fields =
            script_types::answer(checker.as_ref().map_err(String::as_str), root, scope, text);
        if let Some(map) = answer.as_object_mut() {
            map.remove("types_unavailable");
            map.extend(fields);
        }
    }

    /// The luau-lsp executable of the type check, found once (see `LuauLsp`), or why not.
    fn luau_lsp(&mut self) -> Result<script_types::Checker, String> {
        match &self.luau_lsp {
            LuauLsp::Found(checker) => Ok(checker.clone()),
            LuauLsp::Not(why) => Err(why.clone()),
            LuauLsp::Look => {
                let checker = script_types::find()?;
                self.luau_lsp = LuauLsp::Found(checker.clone());
                Ok(checker)
            }
        }
    }

    /// The folder of the project open in the editor at `port`, as its status says, or why there
    /// is none (an unsaved project has no path).
    fn live_root(&mut self, port: u16) -> Result<PathBuf, String> {
        let status = self
            .live(port, "status", json!({}))
            .map_err(|error| format!("the editor's status could not be read: {error}"))?;
        status["project"]["path"]
            .as_str()
            .and_then(|path| Path::new(path).parent().map(Path::to_owned))
            .ok_or_else(|| script_types::UNSAVED.to_owned())
    }

    /// Keeps the project file `file`, and each model's file the save of `project` changes, as
    /// they were before this session first changed them, in .oxy/agente/<path>.bak, so the
    /// copies are what the session can go back to however many writes follow: taken once per
    /// session (and again if someone deleted them; see `persistence::keep_agent_copies`).
    /// The PNGs of the textures `images` painted, which the save writes over, are kept the same
    /// way. Answers the project file's copy, in full, and the models' and the textures' copies,
    /// from the project's folder.
    fn keep_copies(
        &mut self,
        file: &Path,
        project: &Project,
        images: &TextureCache,
    ) -> Result<KeptCopies, String> {
        let copies = persistence::keep_agent_copies_with(file, project, images, &mut self.kept)
            .map_err(|e| format!("Não foi possível guardar a versão anterior: {e}"))?;
        let root = file.parent().unwrap_or(Path::new("."));
        let mut files = copies.files.into_iter();
        let backup = files
            .next()
            .map(|copy| root.join(copy.replace('/', std::path::MAIN_SEPARATOR_STR)))
            .unwrap_or_default();
        Ok(KeptCopies {
            project: backup,
            models: files.collect(),
            textures: copies.textures,
        })
    }

    fn import(&mut self, args: &Json) -> Result<Output, String> {
        let mut params = args.clone();
        if let Some(map) = params.as_object_mut() {
            map.remove("project");
        }
        // Checked before the editor or the project is looked for; the sources are read where
        // they are imported (live, by the editor).
        if let Some(model) = ModelImportRequest::parse(&params)? {
            return match self.target(args)? {
                Target::Live(port) => self.live(port, "import", params).map(Output::json),
                Target::File(file) => self.import_model(&file, &model).map(Output::json),
            };
        }
        let batch = ImportBatch::parse(&params)?;
        match self.target(args)? {
            Target::Live(port) => self.live(port, "import", params).map(Output::json),
            Target::File(file) => {
                let sources = batch.read()?;
                let root = file
                    .parent()
                    .map_or_else(|| PathBuf::from("."), Path::to_owned);
                // Nobody else writes the project meanwhile; refused while the editor has it.
                let _lock = AgentLock::hold(&root, "oxy_import")?;
                let (mut project, mut opened) = open_file(&file)?;
                // A folder asks for the project in folders.
                let first = if project.layout == Layout::Legacy
                    && batch.requests.iter().any(|r| r.folder.is_some())
                {
                    Some(self.convert_first(&file, &mut project, &mut opened.known)?)
                } else {
                    None
                };
                let start = project.start_scene.clone();
                let mut imported =
                    asset_import::import_batch(&mut project, &root, &start, &batch, &sources)
                        .map_err(|error| match &first {
                            Some((converted, _)) => after_conversion(converted, &error),
                            None => error,
                        })?;
                let mut images = TextureCache::default();
                let saved = self
                    .keep_copies(&file, &project, &images)
                    .and_then(|copies| {
                        save_on_files(&file, &mut project, &mut images, &mut opened.known)
                            .map(|(told, converted)| (copies.project, told, converted))
                    });
                let (backup, told, converted) = match saved {
                    Ok(saved) => saved,
                    Err(error) => {
                        // The project file does not name the copies: they go too.
                        asset_import::remove_copies(&root, &imported);
                        return Err(match &first {
                            Some((converted, _)) => after_conversion(converted, &error),
                            None => error,
                        });
                    }
                };
                // Organizing the project in folders named the copies anew.
                for item in &mut imported {
                    if let Some(asset) = project.asset(&item.asset) {
                        item.name.clone_from(&asset.name);
                        item.path.clone_from(&asset.path);
                    }
                }
                let mut report = batch.answer(&imported)?;
                command::add_warnings(&mut report, told);
                if let Some((converted, warnings)) = first {
                    report["converted"] = converted;
                    command::add_warnings(&mut report, warnings);
                } else if let Some(converted) = converted {
                    report["converted"] = converted;
                }
                add_open_lines(&mut report, opened.lines());
                report["saved"] = json!(file.display().to_string());
                report["previous_version"] = json!(backup.display().to_string());
                Ok(Output::json(report))
            }
        }
    }

    /// oxy_import of a `.modelo.json` on files: the model, with what it brings from its
    /// project (see `model_import`), added and the project saved once, as for PNG and WAV.
    fn import_model(&mut self, file: &Path, request: &ModelImportRequest) -> Result<Json, String> {
        let root = file
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_owned);
        // Nobody else writes the project meanwhile; refused while the editor has it.
        let _lock = AgentLock::hold(&root, "oxy_import")?;
        let (mut project, mut opened) = open_file(file)?;
        // A folder asks for the project in folders. What refuses the model whatever the layout
        // (the file, its project, what it uses) is found first, by a plan of the import without
        // the folder that writes nothing, so a refusal leaves the project as it was.
        let first = if project.layout == Layout::Legacy && request.folder.is_some() {
            let unfoldered = ModelImportRequest {
                folder: None,
                ..request.clone()
            };
            model_import::plan(&project, &root, &unfoldered)?;
            Some(self.convert_first(file, &mut project, &mut opened.known)?)
        } else {
            None
        };
        let after = |error: String| match &first {
            Some((converted, _)) => after_conversion(converted, &error),
            None => error,
        };
        let mut imported =
            model_import::import_model(&mut project, &root, request, &mut |_| Ok(()))
                .map_err(after)?;
        let mut images = TextureCache::default();
        let saved = self
            .keep_copies(file, &project, &images)
            .and_then(|copies| {
                save_on_files(file, &mut project, &mut images, &mut opened.known)
                    .map(|(told, converted)| (copies.project, told, converted))
            });
        let (backup, told, converted) = match saved {
            Ok(saved) => saved,
            Err(error) => {
                // The project file does not name the copies: they go too.
                model_import::remove_copies(&root, &imported);
                return Err(after(error));
            }
        };
        // Organizing the project in folders named the files anew.
        imported.follow(&project);
        let mut report = serde_json::to_value(&imported).map_err(|e| e.to_string())?;
        command::add_warnings(&mut report, told);
        if let Some((converted, warnings)) = first {
            report["converted"] = converted;
            command::add_warnings(&mut report, warnings);
        } else if let Some(converted) = converted {
            report["converted"] = converted;
        }
        add_open_lines(&mut report, opened.lines());
        report["saved"] = json!(file.display().to_string());
        report["previous_version"] = json!(backup.display().to_string());
        Ok(report)
    }

    fn export(&mut self, args: &Json) -> Result<Output, String> {
        // Checked before the editor or the project is looked for; where the game may go is
        // the export's to say, live too.
        let destination = text_arg(args, "destination")
            .ok_or("Informe destination: a pasta onde a pessoa pediu o jogo.")?;
        let destination = native(asset_import::local_disk_path(&destination, true)?);
        let replace = match &args["replace"] {
            Json::Null => false,
            Json::Bool(replace) => *replace,
            _ => return Err("replace inválido: use true ou false.".into()),
        };
        match self.target(args)? {
            Target::Live(port) => self
                .live(
                    port,
                    "export",
                    json!({"destination": destination, "replace": replace}),
                )
                .map(Output::json),
            Target::File(file) => {
                let (project, _) = open_file(&file)?;
                let player = self.player();
                let protected = self.engine_folders();
                let report = export::export(&ExportRequest {
                    project: &project,
                    source_root: file.parent(),
                    unsaved_png: &HashMap::new(),
                    player: &player,
                    destination: &destination,
                    replace,
                    protected: &protected,
                })
                .map_err(|e| e.to_string())?;
                serde_json::to_value(&report)
                    .map(Output::json)
                    .map_err(|e| e.to_string())
            }
        }
    }

    /// The player games are exported with on files: the one next to this server, unless a test
    /// set another.
    fn player(&self) -> PathBuf {
        let server = std::env::current_exe().unwrap_or_default();
        self.player.clone().unwrap_or_else(|| {
            export::player_next_to(&server)
                .unwrap_or_else(|| server.with_file_name(export::PLAYER_EXE))
        })
    }

    /// The engine's folders, which neither games nor projects go in: this server's and the
    /// player's.
    fn engine_folders(&self) -> Vec<PathBuf> {
        let server = std::env::current_exe().unwrap_or_default();
        [server.parent(), self.player().parent()]
            .into_iter()
            .flatten()
            .filter(|folder| !folder.as_os_str().is_empty())
            .map(Path::to_owned)
            .collect()
    }

    /// A new project in the folder the person named, always on files: the editor's own blank
    /// project, written as its first Salvar writes it.
    fn new_project(&mut self, args: &Json) -> Result<Output, String> {
        let folder = text_arg(args, "folder")
            .ok_or("Informe folder: a pasta onde a pessoa pediu o projeto.")?;
        let name = text_arg(args, "name").ok_or("Informe name: o nome do projeto.")?;
        let Json::Object(scene) = &args["scene"] else {
            return Err("Informe scene: {kind: \"2d\" ou \"3d\", name?}, a primeira cena.".into());
        };
        if let Some(field) = scene
            .keys()
            .find(|k| !matches!(k.as_str(), "kind" | "name"))
        {
            return Err(format!(
                "scene: campo `{field}` desconhecido; os aceitos são `kind`, `name`"
            ));
        }
        let kind = match scene.get("kind").and_then(Json::as_str) {
            Some("2d") => SceneKind::TwoD,
            Some("3d") => SceneKind::ThreeD,
            _ => return Err("scene.kind inválido: use \"2d\" ou \"3d\".".into()),
        };
        let mut project = editing::blank_project(&name, kind)?;
        // A new project is in folders from the start, as the editor's first save writes it.
        project.layout = Layout::Tree;
        match scene.get("name") {
            None | Some(Json::Null) => {}
            Some(Json::String(scene_name)) if !scene_name.trim().is_empty() => {
                project.scenes[0].name = scene_name.trim().into();
            }
            Some(_) => {
                return Err(
                    "Informe um nome para a cena em scene.name, ou deixe-o de fora.".into(),
                );
            }
        }
        let file = persistence::create_project(
            &native(Path::new(&folder)),
            &project,
            &self.engine_folders(),
        )
        .map_err(|e| e.to_string())?;
        // As oxy_project reads it.
        let saved = persistence::load_project(&file).map_err(|e| e.to_string())?;
        let mut answer = query::summary_in(&saved, file.parent(), &json!({}), &|_| false)?;
        answer["folder"] = json!(file.parent().unwrap_or(&file).display().to_string());
        answer["saved"] = json!(file.display().to_string());
        answer["note"] = json!(
            "Written to the files only: no editor has it open, and none was changed. Pass \
             folder as `project` to the other tools to edit these files; to work live, the \
             person opens it in the editor (Projeto > Abrir projeto…)."
        );
        Ok(Output::json(answer))
    }

    fn simulation_request(
        args: &Json,
        seconds: f64,
    ) -> Result<headless::SimulationRequest, String> {
        // Optional arguments: absent or null gives the default.
        let arg = |key: &str| args.get(key).filter(|v| !v.is_null()).cloned();
        let invalid = |what: &'static str| move |e: serde_json::Error| format!("{what}: {e}");
        Ok(headless::SimulationRequest {
            scene: text_arg(args, "scene"),
            seconds,
            inputs: arg("inputs")
                .map(serde_json::from_value)
                .transpose()
                .map_err(invalid("Entradas inválidas"))?
                .unwrap_or_default(),
            watch: arg("watch")
                .map(serde_json::from_value)
                .transpose()
                .map_err(invalid("Objetos observados inválidos"))?
                .unwrap_or_default(),
            samples: args["samples"]
                .as_u64()
                .unwrap_or(0)
                .min(u64::from(u32::MAX)) as u32,
            sample_every: arg("sample_every")
                .map(serde_json::from_value)
                .transpose()
                .map_err(invalid("sample_every inválido (segundos)"))?,
            samples_at: arg("samples_at")
                .map(serde_json::from_value)
                .transpose()
                .map_err(invalid("samples_at inválido (lista de segundos)"))?
                .unwrap_or_default(),
            setup: arg("setup")
                .map(|commands| command::parse(&commands))
                .transpose()
                .map_err(|e| format!("Preparação (setup): {e}"))?
                .unwrap_or_default(),
            spawn: arg("spawn")
                .map(serde_json::from_value)
                .transpose()
                .map_err(invalid("spawn inválido"))?,
            until: arg("until")
                .map(serde_json::from_value)
                .transpose()
                .map_err(invalid("Condições de parada (until) inválidas"))?,
            actions: arg("actions")
                .map(serde_json::from_value)
                .transpose()
                .map_err(invalid("Modo de ações inválido"))?
                .unwrap_or_default(),
            actions_filter: arg("actions_filter")
                .map(serde_json::from_value)
                .transpose()
                .map_err(invalid("Filtro de ações inválido"))?
                .unwrap_or_default(),
            view_size: view_size(args),
            ui: args["ui"].as_bool().unwrap_or(true),
            seed: arg("seed")
                .map(serde_json::from_value)
                .transpose()
                .map_err(invalid("Semente (seed) inválida"))?
                .unwrap_or_default(),
            check_replay: args["check_replay"].as_bool() == Some(true),
            check_vm_reset: args["check_vm_reset"].as_bool() == Some(true),
            save: arg("save")
                .map(headless::SimulationRequest::read_save)
                .transpose()
                .map_err(invalid("Progresso salvo (save) inválido"))?,
            bot: arg("bot")
                .map(serde_json::from_value)
                .transpose()
                .map_err(invalid("Bot inválido"))?,
        })
    }

    fn simulate(&mut self, args: &Json) -> Result<Output, String> {
        let seconds = args["seconds"].as_f64().ok_or("Informe seconds")?;
        let request = Self::simulation_request(args, seconds)?;
        let target = self.target(args)?;
        let screenshot = args["screenshot"].as_bool() == Some(true);
        let (project, root, opened, live) = if screenshot {
            self.shot_document(&target, args["scene"].as_str())?
        } else {
            let (project, root, opened) = self.document(&target)?;
            (project, root, opened, LiveTextures::default())
        };
        let (report, mut runtime, images) = run_for_capture(
            &project,
            root.as_deref(),
            live.textures.iter().cloned(),
            &request,
        )?;
        let image = if screenshot {
            let options = ShotOptions {
                interface: true,
                colliders: args["colliders"].as_bool() == Some(true),
                ..Default::default()
            };
            let (png, _) = self.render_view(
                &mut runtime,
                root.as_deref(),
                &images,
                &ShotView::Game,
                report.view_size,
                &options,
            )?;
            Some(png)
        } else {
            None
        };
        let mut answer = serde_json::to_value(report).map_err(|e| e.to_string())?;
        live.tell(&mut answer);
        add_open_lines(&mut answer, &opened);
        // Scripts missing from models no object of a scene came from: the run went on, unless
        // opening already told them.
        let unplaced: Vec<String> = root
            .as_deref()
            .map(|root| persistence::unplaced_script_warnings(&project, root))
            .unwrap_or_default()
            .into_iter()
            .filter(|line| !opened.contains(line))
            .collect();
        add_warnings(&mut answer, unplaced);
        let mut output = Output::json(answer);
        output.image = image;
        Ok(output)
    }

    fn screenshot(&mut self, args: &Json) -> Result<Output, String> {
        let target = self.target(args)?;
        let view = text_arg(args, "view").unwrap_or_else(|| {
            if matches!(target, Target::Live(_)) {
                "editor".into()
            } else {
                "game".into()
            }
        });
        let colliders = args["colliders"].as_bool() == Some(true);
        if view == "editor" {
            let Target::Live(port) = target else {
                return Err(
                    "A vista do editor só existe com o projeto aberto no editor; use view=game."
                        .into(),
                );
            };
            display_arg(args)?;
            refuse_backdrop(args, &view)?;
            let mut params = json!({"colliders": colliders});
            for key in ["display", "edges"] {
                if !args[key].is_null() {
                    params[key] = args[key].clone();
                }
            }
            let shot = self.live(port, "screenshot", params)?;
            let display = match &shot["display"] {
                Json::Object(display) => format!(
                    ", em {}{}",
                    display["mode"].as_str().unwrap_or_default(),
                    if display["edges"] == true {
                        " com arestas"
                    } else {
                        ""
                    }
                ),
                _ => String::new(),
            };
            return Ok(Output {
                text: format!(
                    "Vista do editor, {}×{} ({}){}{display}.",
                    shot["width"],
                    shot["height"],
                    shot["view"],
                    if shot["colliders"] == true {
                        ", com colisores"
                    } else {
                        ""
                    }
                ),
                image: shot["png_base64"].as_str().map(str::to_owned),
            });
        }
        if view == "uv" {
            return self.uv_screenshot(&target, args);
        }
        let shot = Shot::parse(&view, args)?;
        let display = display_arg(args)?;
        let highlight = Highlight::parse(&args["highlight"])?;
        let poses = Poses::parse(args)?;
        if shot.is_modeling() {
            let backdrop = backdrop_arg(args, display)?;
            return self.document_screenshot(
                &target,
                &view,
                &shot,
                args,
                DocumentShot {
                    display,
                    colliders,
                    highlight,
                    poses,
                    backdrop,
                },
            );
        }
        refuse_backdrop(args, &view)?;
        if poses.is_some() {
            return Err(
                "clip, time e times só valem em view=ortho ou orbit, que mostram o documento sem \
                 rodar o jogo"
                    .into(),
            );
        }
        let seconds = args["seconds"].as_f64().unwrap_or(0.).max(1. / 60.);
        let mut request = Self::simulation_request(args, seconds)?;
        // Only the game camera shows the interface.
        request.ui &= shot == Shot::Game;
        let (project, root, opened, mut live) =
            self.shot_document(&target, args["scene"].as_str())?;
        let (report, mut runtime, images) = run_for_capture(
            &project,
            root.as_deref(),
            std::mem::take(&mut live.textures),
            &request,
        )?;
        let view_shot = shot.resolve(runtime.scene(), &report.setup, glam::Quat::IDENTITY)?;
        let highlighted = highlight
            .as_ref()
            .map(|h| resolve_highlight(h, runtime.scene(), &report.setup))
            .transpose()?;
        let size = report.view_size;
        let options = ShotOptions {
            interface: view_shot == ShotView::Game,
            colliders,
            display,
            highlight: highlighted.as_ref(),
            background: None,
        };
        let (image, camera) = self.render_view(
            &mut runtime,
            root.as_deref(),
            &images,
            &view_shot,
            size,
            &options,
        )?;
        let mut text = json!({
            "view": view,
            "time": (runtime.time * 10_000.).round() / 10_000.,
            "scene": {"id": runtime.scene_id(), "name": runtime.scene().name},
            "camera": match &report.camera {
                Some(game) if view_shot == ShotView::Game => {
                    serde_json::to_value(game).map_err(|e| e.to_string())?
                }
                _ => camera_text(&camera, size),
            },
            "view_size": size,
            "colliders": colliders,
        });
        if display != oxy_render::Display::default() {
            text["display"] = display_text(display);
        }
        if let Some(highlighted) = &highlighted {
            text["highlight"] = highlight_text(highlighted, runtime.scene());
        }
        if let Some(stopped) = &report.stopped_at {
            text["stopped_at"] = serde_json::to_value(stopped).map_err(|e| e.to_string())?;
        }
        if !report.ui.is_empty() {
            text["ui"] = serde_json::to_value(&report.ui).map_err(|e| e.to_string())?;
        }
        if let Some(free) = report.cursor_free {
            text["cursor_free"] = json!(free);
        }
        if let Some(replay) = &report.replay {
            text["replay"] = serde_json::to_value(replay).map_err(|e| e.to_string())?;
        }
        if let Some(bot) = &report.bot {
            text["bot"] = serde_json::to_value(bot).map_err(|e| e.to_string())?;
        }
        command::add_warnings(&mut text, shot.held_values());
        live.tell(&mut text);
        add_open_lines(&mut text, &opened);
        let mut output = Output::json(text);
        output.image = Some(image);
        Ok(output)
    }

    /// oxy_screenshot of the document as it is, with no run (view=ortho or orbit): setup on a
    /// copy, the clip posed at each instant asked, the instants tiled.
    fn document_screenshot(
        &mut self,
        target: &Target,
        view: &str,
        shot: &Shot,
        args: &Json,
        asked: DocumentShot,
    ) -> Result<Output, String> {
        if let Some(key) = RUN_OPTIONS.iter().find(|key| !args[**key].is_null()) {
            return Err(format!(
                "view={view} mostra o documento como está, sem rodar o jogo: {key} não vale \
                 aqui (use view=game, free, top ou side)"
            ));
        }
        let setup = match &args["setup"] {
            Json::Null => Vec::new(),
            commands => command::parse(commands).map_err(|e| format!("Preparação (setup): {e}"))?,
        };
        command::refuse_painting(&setup).map_err(|e| format!("Preparação (setup): {e}"))?;
        let (mut project, root, opened, live) =
            self.shot_document(target, args["scene"].as_str())?;
        let scene_id = project
            .find_scene(
                args["scene"].as_str().unwrap_or(&project.start_scene),
                "scene",
            )?
            .id
            .clone();
        // The saved pixels, read as the drawing needs them, under those not saved yet.
        let mut images = TextureCache::default();
        if let Some(root) = &root {
            images.configure(root, &project);
        }
        for (id, image) in live.textures.iter().cloned() {
            images.insert(id, image);
        }
        let applied = if setup.is_empty() {
            Vec::new()
        } else {
            let scripts = run_scripts(&project, root.as_deref(), &setup)?;
            command::apply_with_images(&mut project, &mut images, &scene_id, &setup, &scripts)
                .map_err(|e| format!("Preparação (setup): {e}"))?
        };
        let scene = project
            .scene(&scene_id)
            .ok_or("A preparação (setup) removeu a cena da captura")?;
        let highlighted = asked
            .highlight
            .as_ref()
            .map(|h| resolve_highlight(h, scene, &applied))
            .transpose()?;
        let mut clip_text = None;
        let posed: Vec<std::borrow::Cow<Scene>> = match &asked.poses {
            None => vec![std::borrow::Cow::Borrowed(scene)],
            Some(poses) => {
                let (owner, clip) = poses.find(scene, &applied)?;
                if let Some(time) = poses.times.iter().find(|t| **t > clip.duration) {
                    return Err(format!(
                        "times: {time} s fica fora da animação {} (de 0 a {} s)",
                        clip.name, clip.duration
                    ));
                }
                clip_text = Some(json!({
                    "entity": {"id": owner.id, "name": owner.name},
                    "clip": {"id": clip.id, "name": clip.name, "duration": clip.duration},
                    "times": poses.times,
                }));
                poses
                    .times
                    .iter()
                    .map(|time| {
                        let mut posed = scene.clone();
                        oxy_core::animation::sample_clip(&mut posed, clip, *time);
                        std::borrow::Cow::Owned(posed)
                    })
                    .collect()
            }
        };
        // One camera for every instant, framing what each of them shows, turned with the object
        // of align as the document has it.
        let aligned = shot.aligned(scene, &applied)?;
        let turn = aligned
            .as_ref()
            .map_or(glam::Quat::IDENTITY, |aligned| aligned.turn);
        let mut camera_view = shot.resolve(&posed[0], &applied, turn)?;
        for scene in &posed[1..] {
            camera_view = widened(camera_view, &shot.resolve(scene, &applied, turn)?);
        }
        let size = document_size(view_size(args), asked.poses.as_ref(), &project)?;
        // The Estúdio offers its stage in 3D scenes only: a 2D scene keeps its background.
        let neutral = asked.backdrop == Backdrop::Neutral && scene.kind == SceneKind::ThreeD;
        let options = ShotOptions {
            interface: false,
            colliders: asked.colliders,
            display: asked.display,
            highlight: highlighted.as_ref(),
            background: neutral.then_some(oxy_render::STUDIO_NEUTRAL),
        };
        let root_path = root.clone().unwrap_or_else(std::env::temp_dir);
        let (rs, renderer) = self.capture_gpu(&images)?;
        let mut tiles = Vec::with_capacity(posed.len());
        let mut camera = None;
        for scene in &posed {
            let (pixels, _, used) = oxy_render::offscreen::scene_pixels(
                rs,
                renderer,
                &project,
                scene,
                &root_path,
                size,
                &camera_view,
                &options,
            )?;
            tiles.push(pixels);
            camera.get_or_insert(used);
        }
        let (pixels, image_size, grid) = if tiles.len() == 1 {
            (tiles.pop().unwrap_or_default(), size, [1, 1])
        } else {
            let tiled = oxy_render::offscreen::tile(&tiles, size)?;
            (tiled.pixels, tiled.size, tiled.grid)
        };
        let png = oxy_render::offscreen::encode_png(pixels, image_size)?;
        let camera = camera.ok_or("Nada foi capturado")?;
        let mut text = json!({
            "view": view,
            "scene": {"id": scene.id, "name": scene.name},
            "camera": camera_text(&camera, size),
            "view_size": size,
            "display": display_text(asked.display),
            "backdrop": if neutral { "neutral" } else { "scene" },
            "colliders": asked.colliders,
        });
        if let Some(mut clip) = clip_text {
            clip["tiles"] = tiles_text(&clip["times"], grid);
            clip["grid"] = json!(grid);
            clip["image_size"] = json!(image_size);
            text["clip"] = clip;
        }
        if let Some(highlighted) = &highlighted {
            text["highlight"] = highlight_text(highlighted, scene);
        }
        let mut warnings = shot.held_values();
        if let Some(aligned) = &aligned
            && let Some(entity) = scene.entity(&aligned.id)
        {
            warnings.extend(aligned.warning.clone());
            let (forward, right) = (camera.forward(), camera.right());
            text["align"] = json!({
                "entity": {"id": entity.id, "name": entity.name},
                "right": short3(right),
                "up": short3((-forward).cross(right)),
            });
        }
        command::add_warnings(&mut text, warnings);
        live.tell(&mut text);
        add_open_lines(&mut text, &opened);
        let mut output = Output::json(text);
        output.image = Some(encoding::base64(&png));
        Ok(output)
    }

    /// oxy_screenshot view=uv: the picture of a piece's UVs, drawn by the editor (with its
    /// unsaved paint) or from the files.
    fn uv_screenshot(&mut self, target: &Target, args: &Json) -> Result<Output, String> {
        if let Some(key) = args.as_object().and_then(|map| {
            map.iter()
                .find(|(key, value)| {
                    !value.is_null()
                        && !["project", "view", "scene"].contains(&key.as_str())
                        && !oxy_core::studio::shot::UV_OPTIONS.contains(&key.as_str())
                })
                .map(|(key, _)| key.clone())
        }) {
            return Err(format!(
                "view=uv desenha as UVs da peça sem câmera nem jogo: {key} não vale aqui; use \
                 entity, highlight, show, wire e scale"
            ));
        }
        let mut params = json!({"image": "uv"});
        for key in oxy_core::studio::shot::UV_OPTIONS.iter().chain(&["scene"]) {
            if !args[*key].is_null() {
                params[*key] = args[*key].clone();
            }
        }
        let mut answer = match target {
            Target::Live(port) => self.live(*port, "studio", params)?,
            Target::File(file) => {
                let (project, report) = open_file(file)?;
                let mut images = TextureCache::default();
                if let Some(root) = file.parent() {
                    images.configure(root, &project);
                }
                let mut answer = oxy_core::studio::shot::uv_answer(
                    &project,
                    &images,
                    &project.start_scene,
                    &params,
                )?;
                add_open_lines(&mut answer, report.lines());
                answer
            }
        };
        let image = answer
            .as_object_mut()
            .and_then(|map| map.remove("png_base64"))
            .and_then(|png| png.as_str().map(str::to_owned))
            .ok_or("O editor não devolveu a imagem das UVs")?;
        answer["view"] = json!("uv");
        let mut output = Output::json(answer);
        output.image = Some(image);
        Ok(output)
    }

    /// The project document for a capture, as `document` gives it, with the pixels the person
    /// painted and has not saved yet that the scene `scene` (the start scene when none) shows.
    fn shot_document(
        &mut self,
        target: &Target,
        scene: Option<&str>,
    ) -> Result<(Project, Option<PathBuf>, Vec<String>, LiveTextures), String> {
        let Target::Live(port) = target else {
            let (project, root, opened) = self.document(target)?;
            return Ok((project, root, opened, LiveTextures::default()));
        };
        let status = self.live(*port, "status", json!({}))?;
        let mut params = json!({"textures": "dirty"});
        if let Some(scene) = scene {
            params["scene"] = json!(scene);
        }
        let mut answer = self.live(*port, "document", params)?;
        let root = status["project"]["path"]
            .as_str()
            .and_then(|p| Path::new(p).parent().map(Path::to_owned));
        let (project, live) = match answer.get_mut("project").map(Json::take) {
            Some(project) => (project, LiveTextures::read(&answer)?),
            // An editor of an older OXY sends the document alone.
            None => (answer, LiveTextures::default()),
        };
        let project =
            serde_json::from_value(project).map_err(|e| self.unread_document(*port, &e))?;
        Ok((project, root, Vec::new(), live))
    }

    /// The GPU of the captures, made by the first one. Each capture reads the images again
    /// (the person may have saved new pixels since), then takes the pixels `images` holds and
    /// has not saved in their place.
    fn capture_gpu(
        &mut self,
        images: &TextureCache,
    ) -> Result<(&oxy_render::RenderState, &mut oxy_render::Renderer), String> {
        if self.gpu.is_none() {
            let rs = oxy_render::offscreen::headless_state()?;
            let renderer = oxy_render::Renderer::new(&rs);
            self.gpu = Some((rs, renderer));
        }
        let (rs, renderer) = self.gpu.as_mut().expect("made above");
        renderer.clear_textures();
        for (id, image) in images.dirty_images() {
            renderer.set_texture_pixels(rs, id, image.width, image.height, &image.pixels, true)?;
        }
        Ok((rs, renderer))
    }

    /// PNG (base64) of the running game through `view`, `size` pixels, and the camera used,
    /// with the pixels `images` holds and has not saved.
    fn render_view(
        &mut self,
        runtime: &mut Runtime,
        root: Option<&Path>,
        images: &TextureCache,
        view: &ShotView,
        size: [u32; 2],
        options: &ShotOptions,
    ) -> Result<(String, CameraState), String> {
        let root = root.map_or_else(std::env::temp_dir, Path::to_owned);
        let (rs, renderer) = self.capture_gpu(images)?;
        let (png, camera) =
            oxy_render::offscreen::view_png(rs, renderer, runtime, &root, size, view, options)?;
        Ok((encoding::base64(&png), camera))
    }
}

/// The size of each image of a capture of the document: the `asked` width and height, else
/// [`TILE_SIZE`] for the tiles of `times` and the game's window otherwise. Several instants are
/// checked to fit in one grid before any of them is captured.
fn document_size(
    asked: [Option<u32>; 2],
    poses: Option<&Poses>,
    project: &Project,
) -> Result<[u32; 2], String> {
    let default = if poses.is_some_and(|poses| poses.tiled) {
        TILE_SIZE
    } else {
        headless::game_view(project)
    };
    let size = [
        asked[0].unwrap_or(default[0]),
        asked[1].unwrap_or(default[1]),
    ];
    if let Some(poses) = poses
        && poses.times.len() > 1
    {
        oxy_render::offscreen::check_grid(poses.times.len(), size)?;
    }
    Ok(size)
}

/// What a capture of the document draws besides its view.
struct DocumentShot {
    display: oxy_render::Display,
    colliders: bool,
    highlight: Option<Highlight>,
    poses: Option<Poses>,
    backdrop: Backdrop,
}

/// Refuses `backdrop` in a view that is not of the document: the game draws its scene, and the
/// editor view is the person's.
fn refuse_backdrop(args: &Json, view: &str) -> Result<(), String> {
    if args["backdrop"].is_null() {
        Ok(())
    } else {
        Err(format!(
            "backdrop vale só em view=ortho ou orbit, que mostram o documento; view={view} \
             desenha o fundo da cena (ou o do editor)"
        ))
    }
}

/// Where each instant of `times` lies in the tiles of `grid` (columns, rows): left to right,
/// then top to bottom, from column 0 and row 0 at the top left.
fn tiles_text(times: &Json, grid: [u32; 2]) -> Json {
    let columns = grid[0].max(1) as usize;
    times
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(index, time)| {
            json!({"time": time, "column": index % columns, "row": index / columns})
        })
        .collect()
}

/// The pixels painted in the editor and not saved yet that a live document brought along, and
/// the names of those it left out.
#[derive(Debug, Default)]
struct LiveTextures {
    textures: Vec<(Id, oxy_core::painting::PaintImage)>,
    omitted: Vec<String>,
}

impl LiveTextures {
    fn read(answer: &Json) -> Result<Self, String> {
        Ok(Self {
            textures: oxy_core::studio::shot::read_textures(answer)?,
            omitted: serde_json::from_value(answer["textures_omitted"].clone()).unwrap_or_default(),
        })
    }

    /// Tells, in `text`, which textures show as saved because they did not fit.
    fn tell(&self, text: &mut Json) {
        if self.omitted.is_empty() {
            return;
        }
        text["textures_omitted"] = json!(self.omitted);
        let warning = format!(
            "As texturas {} têm pintura não salva que passa do limite de {} MiB das capturas e \
             aparecem como salvas.",
            self.omitted.join(", "),
            oxy_core::studio::shot::MAX_TEXTURE_BYTES / (1024 * 1024)
        );
        add_warnings(text, [warning]);
    }
}

/// The components `highlight` names on its object of `scene`, found by ID, name or `"$N"` from
/// setup.
fn resolve_highlight(
    highlight: &Highlight,
    scene: &Scene,
    setup: &[Applied],
) -> Result<Highlighted, String> {
    let text = highlight
        .entity
        .as_deref()
        .ok_or("highlight precisa de entity, o objeto cujas componentes destacar")?;
    let id = scene
        .find_entity(&headless::resolve(text, setup)?, "highlight.entity")?
        .id
        .clone();
    highlight.resolve(scene, &id)
}

fn highlight_text(highlighted: &Highlighted, scene: &Scene) -> Json {
    json!({
        "entity": {
            "id": highlighted.entity,
            "name": scene.entity(&highlighted.entity).map(|e| e.name.clone()),
        },
        "mode": oxy_core::studio::select::mode_name(highlighted.selection.mode),
        "count": highlighted.selection.ids.len(),
        "through": highlighted.selection.through,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::{editing, persistence};

    fn schema(tool: &str) -> Json {
        definitions()
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == tool)
            .unwrap()["inputSchema"]["properties"]
            .clone()
    }

    /// Numbers of an answer written with an exponent, such as 1.788e-7.
    fn exponents(value: &Json) -> Vec<String> {
        match value {
            Json::Number(number) => {
                let text = number.to_string();
                if text.contains('e') {
                    vec![text]
                } else {
                    Vec::new()
                }
            }
            Json::Array(items) => items.iter().flat_map(exponents).collect(),
            Json::Object(map) => map.values().flat_map(exponents).collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn screenshot_and_simulate_document_views_inputs_and_the_interface() {
        let shot = schema("oxy_screenshot");
        assert_eq!(
            shot["view"]["enum"],
            json!([
                "editor", "game", "free", "top", "side", "ortho", "orbit", "uv"
            ])
        );
        for option in [
            "seconds",
            "inputs",
            "colliders",
            "eye",
            "target",
            "fov",
            "ids",
            "ui",
            "width",
            "height",
            "direction",
            "align",
            "yaw",
            "pitch",
            "display",
            "edges",
            "highlight",
            "entity",
            "clip",
            "time",
            "times",
            "show",
            "wire",
            "scale",
            "backdrop",
        ] {
            assert!(shot[option]["description"].is_string(), "{option}");
        }
        assert_eq!(shot["backdrop"]["enum"], json!(["neutral", "scene"]));
        // What agents misread in captures is said: the light, the stage, the overlaps, the
        // tiles and the hatch of what a highlight hides.
        for text in [
            "toward (0.45, 0.8, 0.55)",
            "0.35 + 0.65 × max(n·l",
            "in 3D scenes every view but uv lights",
            "2D scenes and view=uv show colours unlit",
            "oxy_studio what: texture",
            "backdrop: neutral",
            "hatched in magenta and black",
            "tiles [{time, column, row}]",
        ] {
            assert!(SCREENSHOT_DESCRIPTION.contains(text), "{text}");
        }
        for text in ["faint diagonal hatch", "dark-and-light outline"] {
            assert!(HIGHLIGHT_DESCRIPTION.contains(text), "{text}");
        }
        // The Estúdio commands say how knife paths, bevel refusals, rings and dry runs work.
        for text in [
            "each face crossed once per command",
            "keeps the face's id",
            "the vertex it would reach",
            "notes tell each step by its edge and vertex",
            "whole border can be seen from its centre",
            "On files no undo exists",
            "pass it as setup to oxy_screenshot ortho or orbit",
        ] {
            assert!(APPLY_DESCRIPTION.contains(text), "{text}");
        }
        assert!(STUDIO_DESCRIPTION.contains("limit: 0 reads the count"));
        assert!(SCREENSHOT_DESCRIPTION.contains("ui: false"));
        // The game images draw the interface; ui only adds the list.
        assert!(SCREENSHOT_DESCRIPTION.contains("with the game interface drawn as the player"));
        assert!(SCREENSHOT_DESCRIPTION.contains("during a test, the game with its interface"));
        // Live, the unsaved pixels go along with the document; interface images stay as saved.
        assert!(SCREENSHOT_DESCRIPTION.contains("not saved yet show on objects in every view"));
        assert!(SCREENSHOT_DESCRIPTION.contains("interface image painted and not saved yet"));
        assert!(!SCREENSHOT_DESCRIPTION.contains("leaves out texts"));
        let listed = shot["ui"]["description"].as_str().unwrap();
        assert!(
            listed.contains("draws the interface either way"),
            "{listed}"
        );
        let simulate = schema("oxy_simulate");
        for option in ["ui", "width", "height", "screenshot", "colliders", "seed"] {
            assert!(simulate[option]["description"].is_string(), "{option}");
        }
        let image = simulate["screenshot"]["description"].as_str().unwrap();
        assert!(image.contains("with the game interface drawn"), "{image}");
        let listed = simulate["ui"]["description"].as_str().unwrap();
        assert!(
            listed.contains("text_size (its font size in pixels; not on images)")
                && listed.contains("text_align (texts: Left|Center|Right)"),
            "{listed}"
        );
        assert!(SIMULATE_DESCRIPTION.contains("view at the end, with the game interface drawn"));
        // The seed is a JSON integer both tools take alike, up to the largest one kept exactly.
        assert_eq!(shot["seed"], simulate["seed"]);
        assert_eq!(simulate["seed"]["type"], "integer");
        assert_eq!(simulate["seed"]["maximum"], json!(9007199254740991_u64));
        assert!(SIMULATE_DESCRIPTION.contains("seed") && SCREENSHOT_DESCRIPTION.contains("seed"));
        assert_eq!(shot["check_replay"], simulate["check_replay"]);
        assert_eq!(simulate["check_replay"]["type"], "boolean");
        let replay = simulate["check_replay"]["description"].as_str().unwrap();
        assert!(replay.contains("first_difference") && replay.contains("part"));
        assert!(SIMULATE_DESCRIPTION.contains("state_hash"));
        assert!(SCREENSHOT_DESCRIPTION.contains("check_replay"));
        // Saved progress goes in alike and comes back in the same shape.
        assert_eq!(shot["save"], simulate["save"]);
        assert_eq!(simulate["save"]["type"], "object");
        let save = simulate["save"]["description"].as_str().unwrap();
        assert!(save.contains("\"name · key\"") && save.contains("chain runs"));
        assert!(SIMULATE_DESCRIPTION.contains("saves lists them"));
        assert!(SCREENSHOT_DESCRIPTION.contains("seed and save as in oxy_simulate"));
        // Look units and signs, and the same inputs in both tools.
        let inputs = shot["inputs"]["description"].as_str().unwrap();
        assert!(inputs.contains("sensitivity") && inputs.contains("+x turns right"));
        assert!(inputs.contains("+y looks down"));
        assert_eq!(shot["inputs"], simulate["inputs"]);
        assert!(SIMULATE_DESCRIPTION.contains("game interface"));
        // Esc, the game pause and quitting; clicks as a person makes them.
        assert!(inputs.contains("{type: escape, at}") && inputs.contains("event.pause"));
        assert!(inputs.contains("a hidden element") && inputs.contains("takes no click"));
        assert!(SIMULATE_DESCRIPTION.contains("pauses: [{time, paused}]"));
        assert!(SIMULATE_DESCRIPTION.contains("paused: the state at the end"));
        assert!(SIMULATE_DESCRIPTION.contains("stopped_at reason quit"));
        let until = &simulate["until"];
        assert_eq!(until["properties"]["paused"]["type"], "boolean");
        // Sounds once, loops, stops and volumes, what plays at the end, and a stop on a sound.
        assert!(SIMULATE_DESCRIPTION.contains("sounds [{time, text: the audio's name, kind?"));
        assert!(SIMULATE_DESCRIPTION.contains("audio at the end {music?: {asset, name, volume}"));
        assert!(SIMULATE_DESCRIPTION.contains("a loop has started: true when it starts"));
        assert_eq!(until["properties"]["sound"]["type"], "string");
        assert!(
            until["description"]
                .as_str()
                .unwrap()
                .contains("reason quit and object {id, name}")
        );
        // Every sound says its channel and how loud it is heard.
        for text in [
            "channel, volume?, effective_volume",
            "always on the effects channel",
            "its volume × its channel's volume × the master volume",
        ] {
            assert!(SIMULATE_DESCRIPTION.contains(text), "{text}");
        }
        // Samples spread over the time run, or at a rate or at times asked, in this precedence.
        assert_eq!(simulate["sample_every"]["type"], "number");
        assert_eq!(simulate["samples_at"]["items"]["type"], "number");
        // The final state is one more sample: the times leave room for it.
        assert_eq!(
            simulate["samples_at"]["maxItems"],
            oxy_core::headless::MAX_SAMPLES - 1
        );
        let samples = simulate["samples"]["description"].as_str().unwrap();
        assert!(samples.contains("the time it ran when until or a game.quit stops it early"));
        assert!(!samples.contains("returns fewer"), "{samples}");
        let every = simulate["sample_every"]["description"].as_str().unwrap();
        assert!(every.contains("most recent 120") && every.contains("truncated.samples"));
        assert!(
            every.contains("which the game pause does not stop"),
            "{every}"
        );
        let at = simulate["samples_at"]["description"].as_str().unwrap();
        assert!(at.contains("Precedence: samples_at, then sample_every, then samples"));
        assert!(at.contains("up to 119 times, 120 samples with it"), "{at}");
        // The bot plays a character along points in both tools, and until can wait for it.
        assert_eq!(shot["bot"], simulate["bot"]);
        assert_eq!(simulate["bot"]["required"], json!(["entity", "path"]));
        let bot = simulate["bot"]["description"].as_str().unwrap();
        assert!(bot.contains("in place of movement inputs") && bot.contains("stuck_after"));
        assert!(bot.contains("instead of solving the level") && bot.contains("y at the feet"));
        assert!(bot.contains("stuck? {index, time, position, distance, reason, last_support?"));
        for text in [
            "a character of any scene: the bot waits until that scene runs",
            "counted from its latest start (scene_changes times",
            "Objects go by ID, by name (any case; a name two objects share is refused with \
             their IDs) or \"$N\"",
            "each new start of that scene (a reload, as a restart button does, or the game \
             coming back to it) starts the path over from the first point",
            "earlier? [{started_at?, reached, done_at?, stuck?, held_by?}]",
            "those fields are the latest run's",
            "reason fell (in the air 1 s or more, or over 1 m below where it last stood)",
            "blocked (no progress otherwise",
            "the bot first turns toward it on the ground, up to 0.25 s",
            "started_at? (when it took over; absent when the latest run never took over: its \
             character's scene never ran, or start came after the end, a reload's start \
             included, earlier then holding the runs it played)",
        ] {
            assert!(bot.contains(text), "{text}");
        }
        assert!(!bot.contains("of the start scene"), "{bot}");
        // A point waits for a moving platform; logic holding the character is not a wall.
        for text in [
            "wait_for? {object, within? (metres, default 1), height? (metres, default the \
             character's step height), timeout? (seconds, default 30)}",
            "at most height above or below the point it stands at",
            "when that point follows an object, as a platform it rides, that object's top \
             (measured between the two tops, 0 where they meet)",
            "once P's top is within 1 m of the landing's, whatever P's size",
            "no fixed waits that depend on when the bot gets there",
            "held_by? (the reasons, as [\"parada\"]",
            "held (no progress while logic holds the character's movement with character.block or \
             obj.character:block",
            "ends the path at once instead, with done_at and held_by from that step, as logic \
             that holds the character once it gets where the path leads",
            "waiting (a wait_for's object did not come within reach before its timeout)",
            "absent (the character, a point's object or a wait_for's object left the running \
             scene, for stuck_after seconds)",
        ] {
            assert!(bot.contains(text), "{text}");
        }
        // Engine texts stay generic: no race words.
        assert!(!bot.contains("finish") && !bot.contains("chegada"), "{bot}");
        let point = &simulate["bot"]["properties"]["path"]["items"]["anyOf"][1]["properties"];
        assert_eq!(point["wait_for"]["required"], json!(["object"]));
        assert_eq!(
            (
                oxy_core::bot::WAIT_WITHIN,
                oxy_core::bot::WAIT_TIMEOUT,
                oxy_core::character::CharacterConfig::default().step_height
            ),
            (1., 30., 0.25)
        );
        // Going on after a condition, and clicks where a person would click.
        let then = until["properties"]["then_seconds"]["description"]
            .as_str()
            .unwrap();
        assert!(then.contains("stopped_at.ended_at") && then.contains("past seconds too"));
        assert!(
            until["description"]
                .as_str()
                .unwrap()
                .contains("ended_at? (with then_seconds)")
        );
        assert!(
            shot["until"]["description"]
                .as_str()
                .unwrap()
                .contains("then_seconds")
        );
        assert!(INPUTS.contains("{type: click, at, point: [x, y]}"));
        assert!(INPUTS.contains("topmost visible button there takes"));
        assert!(PLAY_INPUTS.contains("clicks by point are refused"));
        assert!(
            simulate["ui"]["description"]
                .as_str()
                .unwrap()
                .contains("covered_by? (the name of the topmost visible element drawn above")
        );
        // The numbers it states are the bot's own.
        assert_eq!(
            (
                oxy_core::bot::FALL_AFTER,
                oxy_core::bot::FALL_DROP,
                oxy_core::bot::ALIGN_SPEED,
                oxy_core::bot::ALIGN_SECONDS
            ),
            (1., 1., 1., 0.25)
        );
        assert_eq!(
            until["properties"]["bot"]["enum"],
            json!(["done", "stuck", "any"])
        );
        assert!(SIMULATE_DESCRIPTION.contains("bot (a character that walks a path of points"));
        assert!(SCREENSHOT_DESCRIPTION.contains("until, bot, seed and save as in oxy_simulate"));
        assert!(SCREENSHOT_DESCRIPTION.contains("bot with a bot"));
        let status = definitions()
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "oxy_status")
            .unwrap()["description"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(status.contains("game_paused?") && status.contains("paused? (the test"));
        // Whether a person could click the interface: a cursor logic shows, the pause, a camera.
        assert!(status.contains("cursor_free? (the game leaves the cursor free"));
        let simulate = schema("oxy_simulate");
        let listed = simulate["ui"]["description"].as_str().unwrap();
        assert!(listed.contains("and cursor_free"), "{listed}");
        assert!(SIMULATE_DESCRIPTION.contains("cursor_free: whether a person's cursor"));
        assert!(SCREENSHOT_DESCRIPTION.contains("with cursor_free"));
        assert!(INPUTS.contains("while game.cursor shows the cursor it turns nothing"));
    }

    #[test]
    fn output_is_compact_json_with_rounded_floats() {
        let output = Output::json(json!({
            "noise": 0.4000000059604645,
            "list": [1, -0.30000001192092896, 2.0, -0.00004],
            "tiny": 0.000012345678,
            "negative_zero": -0.0,
            "big": 150000000000.25,
            "nested": {"half": 0.00005, "text": "0.123456"},
            // Below 1, 4 significant digits: small values set by hand read back as they are.
            "small": [f64::from(0.00015f32), f64::from(0.00099f32), f64::from(0.00009f32),
                      0.012345678, 0.99999994],
            "metres": [13.000000476837158, -2.9999999, 1234.56789],
            // f32 noise under 0.00001: a child under a parent turned 90° or 180°.
            "f32_noise": [1.788e-7, -5.009e-6, -4.371139e-8, 0.0000099],
        }));
        assert!(!output.text.contains('\n') && !output.text.contains(": "));
        let value: Json = serde_json::from_str(&output.text).unwrap();
        assert_eq!(
            value,
            json!({
                "noise": 0.4,
                "list": [1, -0.3, 2.0, -0.00004],
                "tiny": 0.00001235,
                "negative_zero": 0.0,
                "big": 150000000000.25,
                "nested": {"half": 0.00005, "text": "0.123456"},
                "small": [0.00015, 0.00099, 0.00009, 0.01235, 1.0],
                "metres": [13.0, -3.0, 1234.5679],
                "f32_noise": [0.0, 0.0, 0.0, 0.0],
            })
        );
        assert_eq!(exponents(&value), Vec::<String>::new(), "{}", output.text);
        assert!(value["list"][0].is_u64(), "integers stay integers");
        assert!(
            output.text.contains("\"negative_zero\":0.0"),
            "{}",
            output.text
        );
        // Keys that are all whole numbers, as created's, go in numeric order; others as before.
        let output = Output::json(json!({
            "created": {"10": [1], "2": [], "0": {"b": 1, "a": 0.30000001192092896}},
            "b": "x\"y",
            "a": [{"11": 1, "9": 2}, {"9": 1, "x": 2}],
        }));
        assert_eq!(
            output.text,
            r#"{"a":[{"9":2,"11":1},{"9":1,"x":2}],"b":"x\"y","created":{"0":{"a":0.3,"b":1},"2":[],"10":[1]}}"#
        );
    }

    #[test]
    fn exact_output_keeps_every_float_as_its_shortest_f32() {
        let values = [
            0.1f32,
            -0.3,
            1. / 3.,
            0.99999994,
            13.000001,
            1e-7,
            -4.371139e-8,
            1e-30,
            3.4e38,
            2.,
            1234.5679,
            f32::MIN_POSITIVE,
        ];
        let output = Output::exact(json!({
            "list": values.map(f64::from),
            "created": {"10": [1], "2": [0.30000001192092896]},
            "negative_zero": -0.0,
            "f64": 0.1,
            "integer": 7,
            "text": "0.10000000149011612",
        }));
        assert!(!output.text.contains('\n') && !output.text.contains(": "));
        assert!(
            output.text.contains(r#""created":{"2":[0.3],"10":[1]}"#),
            "{}",
            output.text
        );
        assert!(
            output.text.contains(r#""negative_zero":0.0"#),
            "{}",
            output.text
        );
        assert!(output.text.contains(r#""integer":7,"#), "{}", output.text);
        assert!(
            output.text.contains(r#""text":"0.10000000149011612""#),
            "{}",
            output.text
        );
        assert!(
            output
                .text
                .contains("[0.1,-0.3,0.33333334,0.99999994,13.000001,1e-7,"),
            "{}",
            output.text
        );
        assert!(output.text.contains(",2.0,1234.5679,"), "{}", output.text);
        // A float no f32 holds is written as the f64 it is.
        assert!(output.text.contains(r#""f64":0.1,"#), "{}", output.text);
        let value: Json = serde_json::from_str(&output.text).unwrap();
        let read: Vec<f32> = value["list"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap() as f32)
            .collect();
        assert_eq!(
            read, values,
            "every f32 reads back bit for bit: {}",
            output.text
        );
        assert!(value["list"][9].is_f64(), "a whole float stays a float");
        assert!(value["integer"].is_u64(), "integers stay integers");
    }

    #[test]
    fn read_tools_document_paging_projection_and_summaries() {
        let scene = schema("oxy_scene");
        assert_eq!(
            scene["fields"]["items"]["enum"],
            json!([
                "world_position",
                "rotation",
                "scale",
                "dimensions",
                "visual_bounds",
                "collider_bounds",
                "bounds"
            ])
        );
        for option in ["fields", "root", "depth", "offset", "limit"] {
            assert!(scene[option]["description"].is_string(), "{option}");
        }
        let entity = schema("oxy_entity");
        for option in ["id", "ids", "fields", "graph", "geometry"] {
            assert!(entity[option]["description"].is_string(), "{option}");
        }
        assert_eq!(entity["graph"]["enum"], json!(["summary", "full"]));
        let required = |tool: &str| {
            definitions()
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"] == tool)
                .unwrap()["inputSchema"]["required"]
                .clone()
        };
        assert_eq!(required("oxy_entity"), json!([]), "id or ids");
        for option in ["offset", "limit"] {
            assert!(schema("oxy_find")[option]["description"].is_string());
        }
        let catalog = schema("oxy_catalog");
        for option in [
            "api",
            "area",
            "nodes",
            "category",
            "operations",
            "brief",
            "offset",
            "limit",
        ] {
            assert!(catalog[option]["description"].is_string(), "{option}");
        }
        assert!(ENTITY_DESCRIPTION.contains("event.input(Reiniciar).exec"));
        assert!(TREE_FIELDS.contains("world_position") && TREE_FIELDS.contains("pivot"));
        assert!(CATALOG_DESCRIPTION.contains("brief"));
        assert!(
            CATALOG_DESCRIPTION.contains("fresh read node")
                && CATALOG_DESCRIPTION.contains("once per execution")
                && CATALOG_DESCRIPTION.contains("degrees")
        );
        assert!(APPLY_DESCRIPTION.contains("graph and geometry full"));
        // The fields of an interface element: in the catalog, patched with update_entity.
        assert!(CATALOG_DESCRIPTION.contains("ui_elements: the kinds and the fields"));
        assert!(APPLY_DESCRIPTION.contains("oxy_catalog ui_elements lists its fields"));
        assert!(APPLY_DESCRIPTION.contains("text_size null goes back to automatic"));
    }

    #[test]
    fn the_catalog_lists_the_math_and_time_nodes_with_their_choices() {
        let catalog = |args: Json| -> Json {
            serde_json::from_str(&Tools::default().call("oxy_catalog", &args).unwrap().text)
                .unwrap()
        };
        let data = catalog(json!({"category": "Dados", "brief": true}));
        let listed: Vec<&str> = data["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["operation"].as_str().unwrap())
            .collect();
        for operation in ["math.binary", "math.unary", "math.clamp", "text.time"] {
            assert!(listed.contains(&operation), "{operation}: {listed:?}");
        }
        let full = catalog(json!({"operations": ["math.", "text.time"]}));
        let nodes = full["nodes"].as_array().unwrap();
        let choices = |operation: &str, param: &str| -> Vec<String> {
            let node = nodes.iter().find(|n| n["operation"] == operation).unwrap();
            let param = node["params"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["id"] == param)
                .unwrap();
            param["choices"]
                .as_array()
                .unwrap()
                .iter()
                .map(|choice| choice["value"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(
            choices("math.binary", "operator"),
            ["+", "-", "*", "/", "%", "min", "max"]
        );
        assert_eq!(
            choices("math.unary", "operator"),
            ["floor", "ceil", "round", "trunc", "abs", "sign", "sqrt"]
        );
        assert_eq!(
            choices("text.time", "format"),
            [
                "mm:ss.cc",
                "m:ss.cc",
                "mm:ss",
                "ss.cc",
                "h:mm:ss",
                "mm:ss.mmm"
            ]
        );
        let clamp = nodes
            .iter()
            .find(|n| n["operation"] == "math.clamp")
            .unwrap();
        let inputs: Vec<&str> = clamp["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|port| port["id"].as_str().unwrap())
            .collect();
        assert_eq!(inputs, ["value", "min", "max"]);
        // The random draws are actions, with their modes listed.
        let random = catalog(json!({"operations": ["random."]}));
        let random = random["nodes"].as_array().unwrap();
        let listed: Vec<_> = random
            .iter()
            .map(|node| {
                (
                    node["operation"].as_str().unwrap(),
                    node["category"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            listed,
            [("random.number", "Ações"), ("random.seed", "Ações")]
        );
        let modes: Vec<_> = random[0]["params"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == "mode")
            .unwrap()["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|choice| choice["value"].as_str().unwrap())
            .collect();
        assert_eq!(modes, ["real", "integer"]);
    }

    #[test]
    fn the_catalog_lists_the_current_scene_and_the_scene_input_of_scene_changes() {
        let catalog = |args: Json| -> Json {
            serde_json::from_str(&Tools::default().call("oxy_catalog", &args).unwrap().text)
                .unwrap()
        };
        let brief = catalog(json!({"nodes": true}));
        assert!(
            brief["categories"]
                .as_array()
                .unwrap()
                .contains(&json!("Jogo"))
        );
        let game = catalog(json!({"category": "Jogo"}));
        let current = game["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["operation"] == "scene.current")
            .unwrap();
        let outputs: Vec<(&str, &str)> = current["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|port| (port["id"].as_str().unwrap(), port["type"].as_str().unwrap()))
            .collect();
        assert_eq!(outputs, [("scene", "text"), ("name", "text")]);
        let change = catalog(json!({"operations": ["action.scene"]}))["nodes"][0].clone();
        assert_eq!(change["inputs"][1]["id"], "scene");
        assert_eq!(change["inputs"][1]["type"], "text");
        assert_eq!(change["params"][0]["ref"], "scene");
        for text in [
            "scene.current.scene -> action.scene.scene",
            "attribute.get.value -> action.scene.scene",
            "unless their scene input is connected",
            "delete_scene does not refuse over it and empties it",
        ] {
            assert!(APPLY_DESCRIPTION.contains(text), "{text}");
        }
    }

    #[test]
    fn the_catalog_lists_the_transform_write_with_its_choices() {
        let catalog = |args: Json| -> Json {
            serde_json::from_str(&Tools::default().call("oxy_catalog", &args).unwrap().text)
                .unwrap()
        };
        let category = catalog(json!({"category": "Transformação 3D", "brief": true}));
        let listed: Vec<&str> = category["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["operation"].as_str().unwrap())
            .collect();
        assert_eq!(
            listed,
            [
                "transform.read",
                "transform.write",
                "character.yaw",
                "character.teleport"
            ]
        );
        let write = catalog(json!({"operations": ["transform.write"]}))["nodes"][0].clone();
        assert_eq!(write["label"], "Mover / girar / escalar objeto");
        let inputs: Vec<(&str, &str)> = write["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|port| (port["id"].as_str().unwrap(), port["type"].as_str().unwrap()))
            .collect();
        assert_eq!(
            inputs,
            [
                ("exec", "exec"),
                ("target", "object"),
                ("value", "vector3"),
                ("jump", "bool")
            ]
        );
        let choices = |param: &str| -> Vec<String> {
            write["params"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["id"] == param)
                .unwrap()["choices"]
                .as_array()
                .unwrap()
                .iter()
                .map(|choice| choice["value"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(choices("channel"), ["position", "rotation", "scale"]);
        assert_eq!(choices("mode"), ["set", "add"]);
        assert_eq!(choices("space"), ["world", "local"]);
        assert!(
            APPLY_DESCRIPTION
                .contains("obj.position and transform.write refuse what a playing clip poses")
        );
    }

    #[test]
    fn the_catalog_lists_the_scene_reference_next_to_the_object_reference() {
        let catalog = |args: Json| -> Json {
            serde_json::from_str(&Tools::default().call("oxy_catalog", &args).unwrap().text)
                .unwrap()
        };
        let data = catalog(json!({"category": "Dados", "brief": true}));
        let listed: Vec<&str> = data["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["operation"].as_str().unwrap())
            .collect();
        let object = listed.iter().position(|op| *op == "value.object").unwrap();
        assert_eq!(listed.get(object + 1), Some(&"value.scene"), "{listed:?}");
        let reference = catalog(json!({"operations": ["value.scene"]}))["nodes"][0].clone();
        assert_eq!(reference["inputs"], json!([]));
        assert_eq!(
            reference["outputs"],
            json!([
                {"id": "value", "label": "Cena", "type": "text"},
                {"id": "name", "label": "Nome", "type": "text"},
            ])
        );
        assert_eq!(reference["params"][0]["id"], "scene");
        assert_eq!(reference["params"][0]["ref"], "scene");
        // Scripts come first; the legacy wiring stays documented for graphs that have it.
        for text in [
            "a script calls scene.restart() or scene.change(name)",
            "value.scene.value (the ID of the scene its param names)",
            "action.scene and value.scene nodes keep their scene",
            "value.scene.name is that scene's name",
        ] {
            assert!(APPLY_DESCRIPTION.contains(text), "{text}");
        }
    }

    #[test]
    fn reads_on_files_take_their_options_and_reject_bad_ones_first() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-reads-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Leituras", SceneKind::ThreeD).unwrap();
        let start = project.start_scene.clone();
        let created = command::apply(
            &mut project,
            &start,
            &command::parse(&json!([
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Seção",
                 "position": [10.0, 0.0, 0.0]},
                {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                 "name": "Plataforma 1", "parent": "$0"},
                {"op": "set_transform", "entity": "$1", "position": [0.1, 0.2, 0.3]},
                {"op": "add_component", "entity": "$1", "component": "collider3d"},
                {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                 "name": "Plataforma 2", "parent": "$0"},
                {"op": "add_node", "entity": "$1", "operation": "event.scene_start"},
                {"op": "add_node", "entity": "$1", "operation": "debug.message"},
                {"op": "connect", "entity": "$1", "from_node": "$5", "from_port": "exec",
                 "to_node": "$6", "to_port": "exec"},
            ]))
            .unwrap(),
        )
        .unwrap();
        persistence::save_project(&file, &project).unwrap();
        let platform = created[1].created[0].clone();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut read = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let tree = read(
            "oxy_scene",
            json!({"fields": ["world_position", "collider_bounds"], "depth": 1}),
        )
        .unwrap();
        let section = &tree["objects"][0];
        assert_eq!(section["world_position"], json!([10.0, 0.0, 0.0]));
        let first = &section["children"][0];
        assert_eq!(first["world_position"], json!([10.1, 0.2, 0.3]), "rounded");
        assert_eq!(first["collider_bounds"]["max"], json!([10.6, 0.7, 0.8]));
        assert_eq!(tree["total"], 1);
        let inside = read(
            "oxy_scene",
            json!({"root": created[0].created[0], "limit": 1}),
        )
        .unwrap();
        assert_eq!(inside["objects"].as_array().unwrap().len(), 1);
        assert_eq!(inside["next_offset"], 1);

        let entity = read("oxy_entity", json!({"id": platform})).unwrap();
        assert_eq!(
            entity["graph"]["edges"],
            json!(["event.scene_start.exec -> debug.message(Ação executada).exec"])
        );
        assert_eq!(entity["world"]["position"], json!([10.1, 0.2, 0.3]));
        let both = read(
            "oxy_entity",
            json!({"ids": [platform, created[4].created[0]], "fields": ["world.position"]}),
        )
        .unwrap();
        assert_eq!(both["objects"][1]["name"], "Plataforma 2");
        assert_eq!(
            both["objects"][1]["world"]["position"],
            json!([10.0, 0.0, 0.0])
        );
        let full = read("oxy_entity", json!({"id": platform, "graph": "full"})).unwrap();
        assert!(full["graph"]["nodes"][0]["position"].is_array());

        let found = read("oxy_find", json!({"text": "plataforma", "limit": 1})).unwrap();
        assert_eq!(found["objects"][0]["name"], "Plataforma 1");
        assert_eq!(
            (found["total"].clone(), found["next_offset"].clone()),
            (json!(2), json!(1))
        );
        let catalog = Tools::default()
            .call("oxy_catalog", &json!({"operations": ["debug.message"]}))
            .unwrap();
        let catalog: Json = serde_json::from_str(&catalog.text).unwrap();
        assert_eq!(catalog["nodes"][0]["params"][0]["id"], "message");

        // Bad options are refused before the project is looked for.
        for (tool, args, expected) in [
            ("oxy_scene", json!({"fields": ["cor"]}), "fields inválido"),
            ("oxy_scene", json!({"limit": -1}), "limit inválido"),
            ("oxy_entity", json!({}), "Informe id ou ids"),
            (
                "oxy_entity",
                json!({"id": "x", "graph": "tudo"}),
                "graph inválido",
            ),
            (
                "oxy_entity",
                json!({"id": "x", "fields": ["cor"]}),
                "Campo desconhecido",
            ),
            ("oxy_find", json!({}), "Informe text"),
            (
                "oxy_find",
                json!({"text": "a", "offset": "um"}),
                "offset inválido",
            ),
            (
                "oxy_catalog",
                json!({"category": "Mágica"}),
                "Categoria desconhecida",
            ),
        ] {
            let mut args = args;
            args["project"] = json!("Z:/nao/existe");
            let error = Tools::default().call(tool, &args).unwrap_err();
            assert!(error.contains(expected), "{tool}: {error}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn world_values_under_turned_groups_read_clean() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-turned-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Seções", SceneKind::ThreeD).unwrap();
        let start = project.start_scene.clone();
        let created = command::apply(
            &mut project,
            &start,
            &command::parse(&json!([
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Secao",
                 "position": [10.0, 2.0, 0.0]},
                {"op": "set_transform", "entity": "$0", "rotation": [0.0, 90.0, 0.0]},
                {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                 "name": "Plataforma", "parent": "$0", "position": [0.0, 1.0, 3.0]},
                {"op": "add_component", "entity": "$2", "component": "collider3d"},
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Volta"},
                {"op": "set_transform", "entity": "$4", "rotation": [0.0, 180.0, 0.0]},
                {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                 "name": "Peça", "parent": "$4"},
            ]))
            .unwrap(),
        )
        .unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut read = |tool: &str, mut args: Json| {
            args["project"] = json!(project_arg);
            let output = tools.call(tool, &args).unwrap();
            let value: Json = serde_json::from_str(&output.text).unwrap();
            assert_eq!(
                exponents(&value),
                Vec::<String>::new(),
                "f32 noise: {value}"
            );
            value
        };
        let tree = read(
            "oxy_scene",
            json!({"fields": ["world_position", "bounds"], "root": created[0].created[0]}),
        );
        let platform = &tree["objects"][0];
        assert_eq!(platform["world_position"], json!([13.0, 3.0, 0.0]));
        assert_eq!(
            platform["collider_bounds"]["center"],
            json!([13.0, 3.0, 0.0])
        );
        assert_eq!(platform["collider_bounds"]["min"], json!([12.5, 2.5, -0.5]));
        let entity = read("oxy_entity", json!({"id": created[2].created[0]}));
        assert_eq!(entity["world"]["position"], json!([13.0, 3.0, 0.0]));
        assert_eq!(entity["world"]["rotation_degrees"], json!([0.0, 90.0, 0.0]));
        let piece = read("oxy_entity", json!({"id": created[6].created[0]}));
        assert_eq!(piece["world"]["rotation_degrees"], json!([0.0, 180.0, 0.0]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn project_commands_take_no_scene_and_the_others_take_the_tools() {
        // One command of each project-level op, as an agent writes it.
        let project_commands = [
            json!({"op": "rename_project", "name": "P"}),
            json!({"op": "set_start_scene", "scene": "s"}),
            json!({"op": "set_game_settings", "title": "Corrida", "window": [1920, 1080],
                   "fullscreen": true}),
            json!({"op": "set_palette", "colors": ["#FF8800", "#0080FF80"]}),
            json!({"op": "create_scene", "name": "S", "kind": "3d"}),
            json!({"op": "rename_scene", "scene": "s", "name": "S"}),
            json!({"op": "duplicate_scene", "scene": "s"}),
            json!({"op": "delete_scene", "scene": "s"}),
            json!({"op": "rename_asset", "asset": "a", "name": "B", "kind": "Model"}),
            json!({"op": "delete_asset", "asset": "a"}),
            json!({"op": "create_folder", "path": "Pista/Sons"}),
            json!({"op": "rename_folder", "folder": "Pista", "name": "Corrida"}),
            json!({"op": "move", "items": ["Pulo", "scripts/porta.luau"], "to": "Pista"}),
            json!({"op": "delete_folder", "folder": "Pista"}),
            json!({"op": "create_input_action", "name": "Pausar", "key": "P"}),
            json!({"op": "rename_input_action", "action": "a", "name": "B"}),
            json!({"op": "set_input_key", "action": "a", "key": "K"}),
            json!({"op": "delete_input_action", "action": "a"}),
            json!({"op": "create_surface", "preset": "ice"}),
            json!({"op": "update_surface", "surface": "s", "friction": 0.5}),
            json!({"op": "delete_surface", "surface": "s"}),
            json!({"op": "create_variable", "name": "Moedas", "value": 0}),
            json!({"op": "update_variable", "variable": "v", "value": 3, "persistent": true}),
            json!({"op": "delete_variable", "variable": "v"}),
        ];
        assert_eq!(project_commands.len(), PROJECT_OPS.len());
        for command in project_commands {
            let op = command["op"].as_str().unwrap();
            assert!(
                PROJECT_OPS.contains(&op),
                "{op} is missing from PROJECT_OPS"
            );
            command::parse(&command).unwrap();
            if !command.as_object().unwrap().contains_key("scene") {
                let mut with_scene = command.clone();
                with_scene["scene"] = json!("s");
                assert!(command::parse(&with_scene).is_err(), "{op} takes no scene");
            }
        }
        for command in [
            json!({"op": "create_entity", "kind": {"type": "group"}, "scene": "s"}),
            json!({"op": "add_node", "entity": "e", "operation": "event.input", "scene": "s"}),
            json!({"op": "copy_entities", "ids": ["e"], "to_scene": "t", "scene": "s"}),
            json!({"op": "save_model", "entity": "e", "scene": "s"}),
            json!({"op": "place_model", "model": "m", "scene": "s"}),
            json!({"op": "set_clip", "entity": "e", "name": "A", "duration": 1, "tracks": [],
                   "scene": "s"}),
            json!({"op": "delete_clip", "entity": "e", "clip": "c", "scene": "s"}),
            json!({"op": "apply_movement_profile", "entity": "e", "profile": "parkour",
                   "scene": "s"}),
            json!({"op": "fit_collider", "entity": "e", "children": true, "margin": 0.1,
                   "scene": "s"}),
            json!({"op": "set_scene_background", "background": "sky", "scene": "s"}),
            json!({"op": "set_scene_background", "background": {"color": [0.2, 0.4, 0.6, 1]},
                   "scene": "s"}),
            json!({"op": "set_scene_background", "background": "default", "scene": "s"}),
            json!({"op": "convert_to_mesh", "entity": "e", "scene": "s"}),
            json!({"op": "set_shape", "entity": "e", "shape": "Torus", "segments": 24,
                   "parameters": {"wall_fraction": 0.3, "tube_segments": 12}, "scene": "s"}),
            json!({"op": "create_entity", "kind": {"type": "shape", "shape": "Sphere",
                   "segments": 12, "parameters": {"latitude": 6}}, "scene": "s"}),
            json!({"op": "mesh_edit", "entity": "e", "select": {"mode": "face", "ids": [1]},
                   "edit": {"type": "extrude", "distance": 0.5}, "grow_texture": true,
                   "scene": "s"}),
            json!({"op": "mesh_edit", "entity": "e", "edit": {"type": "mirror", "axis": "x"},
                   "scene": "s"}),
            json!({"op": "separate_piece", "entity": "e", "select": {"from": 0},
                   "place": "inside", "scene": "s"}),
            json!({"op": "join_pieces", "ids": ["a", "b"], "scene": "s"}),
            json!({"op": "create_curve", "parent": "e", "loose": true, "name": "Vaso",
                   "plane": {"view": "front", "origin": [0, 1, 0]},
                   "points": [[0.1, 0], {"at": [0.3, 0.5], "corner": true}, [0, 1]],
                   "segments": 4, "shape": {"type": "lathe", "axis": "vertical",
                   "axis_offset": 0, "sides": 12, "cap_low": true, "smooth": false},
                   "scene": "s"}),
            json!({"op": "create_curve", "plane": {"view": "top"},
                   "points": [[0, 0.2], [0.2, 0], [0, -0.2]], "mirror": "vertical",
                   "shape": {"type": "plate", "thickness": 0.05, "side": "back",
                   "smooth_walls": false, "rings": 2}}),
            json!({"op": "uv_edit", "entity": "e", "select": {"from": 0}, "islands": true,
                   "edit": {"type": "project", "view": {"eye": [0, 1, 2], "target": [0, 0, 0]},
                   "target": {"min": [0, 0], "max": [64, 64]}}, "carry_paint": false,
                   "scene": "s"}),
            json!({"op": "uv_edit", "entity": "e", "edit": {"type": "scale", "by": [2, 1],
                   "about": [3, 4]}}),
            json!({"op": "uv_edit", "entity": "e", "edit": {"type": "separate_overlaps"}}),
            json!({"op": "texture", "entity": "e", "edit": {"type": "create",
                   "size": [256, 128], "color": "#102030"}, "scene": "s"}),
            json!({"op": "texture", "entity": "e", "edit": {"type": "copy"}}),
            json!({"op": "texture", "entity": "e", "edit": {"type": "resize",
                   "size": [64, 64], "mode": "canvas", "anchor": "bottom_right",
                   "allow_loss": true}}),
            json!({"op": "paint", "entity": "e", "only_faces": {"mode": "face", "ids": [1]},
                   "steps": [
                       {"type": "stroke", "points": [[0, 0], [1, 1]], "space": "face",
                        "face": 1, "brush": {"radius": 2, "shape": "square", "opacity": 0.5,
                        "softness": 0.2}, "erase": true},
                       {"type": "line", "from": [0, 0], "to": [3, 3], "brush": {"radius": 1},
                        "color": "#FFFFFF"},
                       {"type": "fill", "mode": "color", "at": [1, 1], "tolerance": 3,
                        "color": "#000000"},
                       {"type": "fill_faces", "piece": true, "color": "#00FF0080"},
                       {"type": "pixels", "at": [[1, 2]], "color": "#123456"}],
                   "scene": "s"}),
            json!({"op": "paint", "texture": "Pele", "steps": [
                       {"type": "stroke", "space": "uv", "points": [[0.5, 0.5]],
                        "brush": {"radius": 3}, "color": "#FFFFFF"}]}),
            json!({"op": "paint", "entity": "e", "within": {"min": [0, 0], "max": [31, 31]},
                   "only_faces": {"mode": "face", "ids": [1]}, "steps": [
                       {"type": "rect", "from": [0, 0], "to": [3, 3], "outline": 1,
                        "color": "#FFFFFF", "opacity": 0.5},
                       {"type": "ellipse", "face": 2, "erase": true},
                       {"type": "gradient", "direction": "right", "piece": true,
                        "colors": ["#FF0000", "#FF000000"], "opacity": 0.5, "bands": 4},
                       {"type": "gradient", "from": [0, 0], "to": [9, 0], "face": 1,
                        "colors": ["#000000", "#FFFFFF"]},
                       {"type": "copy", "from": {"face": 1}, "to": [4, 4], "source": "Molde",
                        "flip": "h", "turns": 3, "mode": "over"},
                       {"type": "copy", "from": {"min": [0, 0], "max": [1, 1]}, "to": [8, 8],
                        "cut": true},
                       {"type": "stroke", "points": [[1, 1]], "brush": {"radius": 2},
                        "source": {"at": [5, 5], "texture": "Molde"}}]}),
            json!({"op": "edit_keys", "entity": "e", "clip": "Andar",
                   "keys": [{"target": "self", "time": 0.5}],
                   "edit": {"type": "move", "by": 0.1}, "snap": true, "scene": "s"}),
            json!({"op": "edit_keys", "entity": "e", "clip": "c", "keys": {"targets": ["Braço"]},
                   "edit": {"type": "speed", "speed": 2}}),
            json!({"op": "edit_keys", "entity": "e", "clip": "c", "keys": {"column": 0.25},
                   "edit": {"type": "interpolation", "value": "hold"}}),
            json!({"op": "edit_keys", "entity": "e", "clip": "c",
                   "edit": {"type": "record", "target": "Braço", "time": 0.5,
                   "transform": {"rotation": [0, 90, 0]}}}),
            json!({"op": "edit_keys", "entity": "e", "clip": "c",
                   "edit": {"type": "mirror_pose", "time": 0.5, "axis": "x",
                   "pieces": ["Braço"]}}),
            json!({"op": "edit_keys", "entity": "e", "clip": "c",
                   "edit": {"type": "paste_pose", "from_time": 0, "at": 1}}),
        ] {
            command::parse(&command).unwrap();
        }
        assert!(APPLY_DESCRIPTION.contains("\"$$N\""));
        for text in [
            "set_scene_background",
            "Céu da OXY",
            "create_input_action",
            "delete_surface",
            "create_variable",
            "delete_variable",
            "set_game_settings",
            "Alt+Enter",
            "set_palette",
            "#RRGGBBAA",
            "warnings",
            "\"$N.M\"",
            "input_keys",
            ".oxy/agente/project.oxy.json.bak",
            "previous_models",
            "previous_textures",
            "convert_to_mesh {entity}",
            "set_shape {entity, shape?, segments?, parameters?",
            "segments?, parameters? (as set_shape takes them)",
            "mesh_edit {entity, select?, edit, grow_texture?: false}",
            "separate_piece {entity, select (faces), place?: loose|inside}",
            "join_pieces {ids}",
            "create_curve {parent?, loose?, name?, plane: {view: front|back|left|right|top|bottom",
            "shape {type: plate, thickness?",
            "shape {type: lathe, axis?: vertical|horizontal",
            "— atlas ampliado",
            "uv_edit {entity, select? (faces; every face without it), islands?: false, edit",
            "texture {entity, edit}",
            "paint {entity | texture (name, file path or ID), only_faces?",
            "within? (a box: only its pixels change; with only_faces, those of both)",
            "rect and ellipse {from, to | face, outline?: px inward",
            "a transparent end leaves what is there, never erases",
            "copy {from: box, to: [x, y] (top-left), source? (texture), cut?, flip?: h|v",
            "stroke source? {at, texture?}",
            "whole-pixel corners both included in any order, or {face: N}",
            "setup in oxy_simulate and oxy_screenshot does not paint",
            "edit_keys {entity (the model that owns the animation), clip (ID or name), keys?",
            "split_long_turns",
            "schema-N.….backup.json",
        ] {
            assert!(APPLY_DESCRIPTION.contains(text), "{text}");
        }
        assert!(
            CATALOG_DESCRIPTION.contains("choices") && CATALOG_DESCRIPTION.contains("input_keys")
        );
        assert!(CATALOG_DESCRIPTION.contains("gives min and max"));
        assert!(APPLY_DESCRIPTION.contains("one with min and max only numbers within them"));
        for description in [SIMULATE_DESCRIPTION, CONSOLE_DESCRIPTION] {
            assert!(description.contains("falhou: <reason>"), "{description}");
            assert!(description.contains("value input"), "{description}");
        }
        // Names are kept apart only by create and rename, so the description says so.
        assert!(APPLY_DESCRIPTION.contains("name two actions share comes back in warnings"));
        assert!(!APPLY_DESCRIPTION.contains("names are unique"));
        assert!(INPUTS.contains("by ID or name"));
        // Warnings cover a node that stops with an error, not only what the game ignores.
        let validate = definitions()
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "oxy_validate")
            .unwrap()["description"]
            .as_str()
            .unwrap()
            .to_owned();
        for description in [validate.as_str(), APPLY_DESCRIPTION] {
            assert!(
                description.contains("stop on") && description.contains("action.component"),
                "{description}"
            );
        }
        assert!(validate.contains("outside their range"), "{validate}");
    }

    #[test]
    fn files_attach_scripts_with_their_attributes_and_warn_of_missing_ones() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-scripts-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Scripts", SceneKind::ThreeD).unwrap();
        let door = Entity::new("Porta", None);
        let id = door.id.clone();
        project.scenes[0].entities.push(door);
        persistence::save_project(&file, &project).unwrap();
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        std::fs::write(
            dir.join("scripts/girar.luau"),
            "local M = {}\nM.attributes = { Velocidade = 90 }\nfunction M.on_start(self) \
             print('giro', self.attr.Velocidade) end\nreturn M\n",
        )
        .unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let logs = |report: &Json| -> Vec<String> {
            report["logs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l["text"].as_str().unwrap().to_owned())
                .collect()
        };
        // Objects by name, as in the other tools.
        let attach_command = json!(
            {"op": "attach_script", "entity": "porta", "path": "scripts/girar.luau"}
        );
        // oxy_simulate runs the scripts of the folder, attached by its setup too, whose commands
        // take objects by name.
        let report = call(
            "oxy_simulate",
            json!({"seconds": 0.1, "ui": false, "setup": [attach_command.clone()]}),
        )
        .unwrap();
        assert_eq!(logs(&report), ["Porta · giro 90"]);
        let report = call(
            "oxy_simulate",
            json!({"seconds": 0.1, "ui": false, "setup": [
                {"op": "update_entity", "entity": "Porta", "patch": {"name": "Portão"}},
                {"op": "duplicate_entities", "ids": ["Portão"]},
                {"op": "attach_script", "entity": "Portão", "path": "scripts/girar.luau"},
            ]}),
        )
        .unwrap();
        assert_eq!(logs(&report), ["Portão · giro 90"]);
        let attach = json!({"commands": [attach_command]});
        let applied = call("oxy_apply", attach.clone()).unwrap();
        assert!(applied.get("warnings").is_none(), "{applied}");
        let saved = persistence::load_project(&file).unwrap();
        let door = saved.scenes[0].entity(&id).unwrap();
        assert_eq!(
            door.scripts,
            [oxy_core::script::ScriptRef::new("scripts/girar.luau")]
        );
        assert_eq!(door.attributes["Velocidade"], Value::Number(90.));
        assert!(
            call("oxy_validate", json!({}))
                .unwrap()
                .get("warnings")
                .is_none()
        );
        let report = call("oxy_simulate", json!({"seconds": 0.1, "ui": false})).unwrap();
        assert_eq!(logs(&report), ["Porta · giro 90"]);
        // The file renamed outside OXY: oxy_validate names the object and the file, oxy_simulate
        // waits for it as the editor's test does, and the batch that copies the door warns of
        // the copy.
        oxy_core::fs_ops::move_no_replace(
            &dir.join("scripts/girar.luau"),
            &dir.join("scripts/giro.luau"),
        )
        .unwrap();
        let error = call("oxy_simulate", json!({"seconds": 0.1})).unwrap_err();
        assert!(
            error.starts_with(
                "Não é possível simular: Porta: o script scripts/girar.luau não existe na pasta \
                 do projeto"
            ),
            "{error}"
        );
        let validation = call("oxy_validate", json!({})).unwrap();
        assert_eq!(validation["valid"], true);
        let warnings = validation["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1, "{validation}");
        assert!(
            warnings[0]
                .as_str()
                .unwrap()
                .starts_with("Porta: o script scripts/girar.luau não existe na pasta do projeto"),
            "{validation}"
        );
        let applied = call(
            "oxy_apply",
            json!({"commands": [{"op": "duplicate_entities", "ids": [&id]}]}),
        )
        .unwrap();
        let warnings = applied["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1, "{applied}");
        assert!(
            warnings[0]
                .as_str()
                .unwrap()
                .contains("o script scripts/girar.luau não existe na pasta do projeto"),
            "{applied}"
        );
        // The door and its copy miss one file: one warning names both.
        let validation = call("oxy_validate", json!({})).unwrap();
        let warnings = validation["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1, "{validation}");
        assert!(
            warnings[0].as_str().unwrap().starts_with("Porta e Porta")
                && warnings[0]
                    .as_str()
                    .unwrap()
                    .ends_with("remova o script dos objetos"),
            "{validation}"
        );
        // A file the folder lacks is not attached.
        let error = call("oxy_apply", attach).unwrap_err();
        assert!(error.contains("não existe na pasta do projeto"), "{error}");
        assert!(APPLY_DESCRIPTION.contains("attach_script {entity, path, index?}"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The switch of a script in the editor's Properties, on files: set_script_enabled switches a script
    /// off on an object, oxy_entity shows it, and oxy_simulate runs the object without it.
    #[test]
    fn files_switch_a_script_off_on_an_object() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-switch-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Ligado", SceneKind::ThreeD).unwrap();
        let mut door = Entity::new("Porta", None);
        door.scripts = vec![oxy_core::script::ScriptRef::new("scripts/girar.luau")];
        let id = door.id.clone();
        project.scenes[0].entities.push(door);
        persistence::save_project(&file, &project).unwrap();
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        std::fs::write(
            dir.join("scripts/girar.luau"),
            "local M = {}\nfunction M.on_start(self) print('giro') end\nreturn M\n",
        )
        .unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let logs = |report: &Json| report["logs"].as_array().unwrap().len();
        let report = call("oxy_simulate", json!({"seconds": 0.1, "ui": false})).unwrap();
        assert_eq!(logs(&report), 1, "{report}");
        call(
            "oxy_apply",
            json!({"commands": [{"op": "set_script_enabled", "entity": "Porta",
                                 "path": "scripts/girar.luau", "enabled": false}]}),
        )
        .unwrap();
        // oxy_entity describes the script switched off as any other (its callbacks).
        let entity = call("oxy_entity", json!({"id": "Porta", "fields": ["scripts"]})).unwrap();
        assert_eq!(
            entity["scripts"],
            json!([{"path": "scripts/girar.luau", "enabled": false, "callbacks": ["on_start"]}])
        );
        let saved = persistence::load_project(&file).unwrap();
        assert!(!saved.scenes[0].entity(&id).unwrap().scripts[0].enabled);
        let report = call("oxy_simulate", json!({"seconds": 0.1, "ui": false})).unwrap();
        assert_eq!(logs(&report), 0, "{report}");
        call(
            "oxy_apply",
            json!({"commands": [{"op": "set_script_enabled", "entity": &id,
                                 "path": "scripts/girar.luau", "enabled": true}]}),
        )
        .unwrap();
        let entity = call("oxy_entity", json!({"id": "Porta", "fields": ["scripts"]})).unwrap();
        assert_eq!(
            entity["scripts"],
            json!([{"path": "scripts/girar.luau", "callbacks": ["on_start"]}])
        );
        assert!(APPLY_DESCRIPTION.contains("set_script_enabled {entity, path, enabled}"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_script_missing_only_from_a_model_never_placed_warns_and_the_run_goes_on() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-unplaced-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Pista", SceneKind::ThreeD).unwrap();
        let scene = project.start_scene.clone();
        let mut fan = Entity::new("Ventilador", Some(Primitive::Cube));
        fan.scripts = vec![oxy_core::script::ScriptRef::new("Comum/animar.luau")];
        let fan_id = fan.id.clone();
        project.scenes[0].entities.push(fan);
        project.save_model(&scene, &fan_id, "Ventilador").unwrap();
        project.scenes[0].entities.retain(|e| e.id != fan_id);
        persistence::save_project(&file, &project).unwrap();
        let mut tools = Tools::default();
        let project_arg = dir.display().to_string();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let line = "Modelo Ventilador, Ventilador: o script Comum/animar.luau não existe na pasta \
                    do projeto; nenhum objeto das cenas veio do modelo: jogar e simular seguem, e \
                    um script que o colocar para com erro; exportar fica recusado até que você \
                    restaure o arquivo ou remova o script do objeto";
        let report = call("oxy_simulate", json!({"seconds": 0.1, "ui": false})).unwrap();
        assert_eq!(report["open_warnings"], json!([line]), "{report}");
        // Told once: what opening said is not said again.
        assert!(report.get("warnings").is_none(), "{report}");
        let validation = call("oxy_validate", json!({})).unwrap();
        assert!(
            validation["warnings"]
                .as_array()
                .unwrap()
                .contains(&json!(line)),
            "{validation}"
        );
        // Placed in the scene, the model stops the run.
        call(
            "oxy_apply",
            json!({"commands": [{"op": "place_model", "model": "Ventilador"}]}),
        )
        .unwrap();
        let refused = call("oxy_simulate", json!({"seconds": 0.1, "ui": false})).unwrap_err();
        assert!(refused.starts_with("Não é possível simular:"), "{refused}");

        // Live, opening told nothing: the run tells it in `warnings`.
        let agents = dir.join("agentes");
        let status = json!({"project": {"name": "Ao vivo", "path": file.display().to_string()}});
        fake_editor_with(
            &agents,
            None,
            None,
            serde_json::to_value(&project).unwrap(),
            status,
        );
        let mut live = Tools {
            agents_dir: Some(agents),
            ..Tools::default()
        };
        let report: Json = live
            .call("oxy_simulate", &json!({"seconds": 0.1, "ui": false}))
            .map(|output| serde_json::from_str(&output.text).unwrap())
            .unwrap();
        assert_eq!(report["warnings"], json!([line]), "{report}");
        assert!(report.get("open_warnings").is_none(), "{report}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn warnings_add_to_those_an_answer_already_has() {
        let mut answer = json!({"time": 1});
        add_warnings(&mut answer, Vec::new());
        assert!(answer.get("warnings").is_none());
        add_warnings(
            &mut answer,
            ["As texturas Pele têm pintura não salva".to_owned()],
        );
        add_warnings(
            &mut answer,
            ["Modelo Ventilador, Ventilador: falta".to_owned()],
        );
        assert_eq!(
            answer["warnings"],
            json!([
                "As texturas Pele têm pintura não salva",
                "Modelo Ventilador, Ventilador: falta"
            ])
        );
    }

    #[test]
    fn files_write_attach_and_run_scripts_in_any_folder_of_the_project() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-tree-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Pista", SceneKind::ThreeD).unwrap();
        project.scenes[0].entities.push(Entity::new("Porta", None));
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        call(
            "oxy_scripts",
            json!({"action": "write", "path": "Pista/dados.luau",
                   "text": "return { nome = 'pista' }\n"}),
        )
        .unwrap();
        let written = call(
            "oxy_scripts",
            json!({"action": "write", "path": "Pista/Checkpoints/porta.luau",
                   "text": "local Dados = require('@project/Pista/dados')\nlocal Mesmo = \
                            require('../dados')\nlocal M = {}\nfunction M.on_start(self) \
                            print(Dados.nome, rawequal(Dados, Mesmo)) end\nreturn M\n"}),
        )
        .unwrap();
        assert_eq!(written["created"], true);
        // The first write sets VS Code up with the project's alias.
        let luaurc: Json =
            serde_json::from_str(&std::fs::read_to_string(dir.join(".luaurc")).unwrap()).unwrap();
        assert_eq!(luaurc["aliases"]["project"], "./");
        let applied = call(
            "oxy_apply",
            json!({"commands": [{"op": "attach_script", "entity": "Porta",
                                 "path": "Pista/Checkpoints/porta.luau"}]}),
        )
        .unwrap();
        assert!(applied.get("warnings").is_none(), "{applied}");
        let report = call("oxy_simulate", json!({"seconds": 0.1, "ui": false})).unwrap();
        assert_eq!(report["logs"][0]["text"], "Porta · pista true");
        // A path in another case attaches the file in the case the disk has, as oxy_scripts
        // write takes it, and says so; one the project lacks names the file it likely is.
        let applied = call(
            "oxy_apply",
            json!({"commands": [{"op": "attach_script", "entity": "Porta",
                                 "path": "pista/checkpoints/porta.luau"}]}),
        )
        .unwrap();
        assert!(
            applied.to_string().contains(
                "o script pista/checkpoints/porta.luau está no disco como \
                 Pista/Checkpoints/porta.luau, e foi anexado assim"
            ),
            "{applied}"
        );
        let error = call(
            "oxy_apply",
            json!({"commands": [{"op": "attach_script", "entity": "Porta",
                                 "path": "Pista/Checkpoints/prota.luau"}]}),
        )
        .unwrap_err();
        assert!(
            error.contains(
                "o script Pista/Checkpoints/prota.luau não existe na pasta do projeto; quis \
                 dizer Pista/Checkpoints/porta.luau?"
            ),
            "{error}"
        );
        let entity = call("oxy_entity", json!({"id": "Porta", "fields": ["scripts"]})).unwrap();
        assert_eq!(
            entity["scripts"],
            json!([{"path": "Pista/Checkpoints/porta.luau", "callbacks": ["on_start"]}])
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// What scripts keep and the steps' wall time come back from oxy_simulate on files (0.7.3
    /// step 5): the memory and timers in the final sample, and in every one with the state field,
    /// objects by name; step_ms by phase; and the wheel among the inputs, here and in oxy_play.
    #[test]
    fn files_simulate_reports_the_scripts_state_the_step_time_and_takes_the_wheel() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-scripts-state-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Estado", SceneKind::ThreeD).unwrap();
        project.scenes[0].entities.push(Entity::new("Porta", None));
        project.scenes[0].entities.push(Entity::new("Chave", None));
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        call(
            "oxy_scripts",
            json!({"action": "write", "path": "Pista/porta.luau", "text":
                "local M = {}\nM.state = { n = 0, alvo = param.object() }\n\
                 function M.on_start(self)\n    self.state.alvo = scene.find(\"Chave\")\n    \
                 self:every(0.5, M.contar)\nend\nfunction M.contar(self)\n    \
                 self.state.n += 1\nend\nreturn M\n"}),
        )
        .unwrap();
        call(
            "oxy_apply",
            json!({"commands": [{"op": "attach_script", "entity": "Porta",
                                 "path": "Pista/porta.luau"}]}),
        )
        .unwrap();
        let report = call(
            "oxy_simulate",
            json!({"seconds": 1.2, "ui": false, "samples": 2, "watch": ["Porta"],
                   "inputs": [{"type": "wheel", "at": 0.1, "value": -1}]}),
        )
        .unwrap();
        let samples = report["watched"][0]["samples"].as_array().unwrap();
        assert!(samples[0].get("state").is_none(), "{report}");
        let state = &samples[1]["state"]["Pista/porta.luau"];
        assert_eq!(state["memory"]["n"], 2.0, "{report}");
        assert_eq!(state["memory"]["alvo"]["name"], "Chave");
        assert_eq!(state["timers"][0]["function"], "contar");
        assert_eq!(state["timers"][0]["every"], 0.5);
        assert_eq!(report["step_ms"]["steps"], 72);
        assert!(report["step_ms"]["scripts"]["max"].is_number(), "{report}");
        let every = call(
            "oxy_simulate",
            json!({"seconds": 1.2, "ui": false, "samples": 2,
                   "watch": [{"id": "Porta", "fields": ["state"]}]}),
        )
        .unwrap();
        let first = &every["watched"][0]["samples"][0];
        assert_eq!(
            first["state"]["Pista/porta.luau"]["memory"]["n"], 1.0,
            "{every}"
        );
        assert!(first.get("position").is_none());
        assert_eq!(every["state_hash"], report["state_hash"]);
        // oxy_play takes the wheel too, checked before any editor is looked for.
        assert!(
            Tools::check_play(&json!({"action": "input",
                                      "inputs": [{"type": "wheel", "at": 0, "value": 1}]}))
            .is_ok()
        );
        let simulate = schema("oxy_simulate");
        let fields = &simulate["watch"]["items"]["anyOf"][1]["properties"]["fields"]["items"];
        assert!(fields["enum"].as_array().unwrap().contains(&json!("state")));
        let inputs = simulate["inputs"]["description"].as_str().unwrap();
        assert!(inputs.contains("{type: wheel, at, value}") && inputs.contains("WheelUp"));
        assert!(PLAY_INPUTS.contains("escape, wheel;"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// What the tools tell of scripts on files (stage 5h): the names a script gives as uses
    /// and as warnings when a batch deletes them, the attributes attach_script created and the
    /// callbacks that never run, the scripts in the scene tree and in objects, clear_logic, the
    /// errors a run tells, the VM made anew and unknown options.
    #[test]
    fn files_tell_what_scripts_use_create_and_fail_on() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-scripts-5h-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Cinco", SceneKind::ThreeD).unwrap();
        project.scenes[0]
            .entities
            .push(Entity::new("Controle", None));
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        call(
            "oxy_apply",
            json!({"commands": [{"op": "create_variable", "name": "Contagem", "value": 0}]}),
        )
        .unwrap();
        call(
            "oxy_scripts",
            json!({"action": "write", "path": "Pista/area.luau", "text":
                "local M = {}\nM.attributes = { Ordem = 1 }\nfunction M.on_area_enter(self, \
                 other) end\nfunction M.on_step(self)\n    local n = vars.get(\"Contagem\")\n    \
                 error(\"travou \" .. n)\nend\nreturn M\n"}),
        )
        .unwrap();
        let attached = call(
            "oxy_apply",
            json!({"commands": [{"op": "attach_script", "entity": "Controle",
                                 "path": "Pista/area.luau"}]}),
        )
        .unwrap();
        assert_eq!(attached["attributes_created"], json!({"0": ["Ordem"]}));
        assert!(
            attached["warnings"][0]
                .as_str()
                .unwrap()
                .contains("Controle não tem área (sensor3d"),
            "{attached}"
        );
        let summary = call("oxy_project", json!({})).unwrap();
        assert_eq!(
            summary["variables"][0]["used_by"],
            json!([{"script": "Pista/area.luau", "line": 5, "role": "vars.get"}])
        );
        let tree = call("oxy_scene", json!({})).unwrap();
        assert_eq!(tree["objects"][0]["scripts"], json!(["Pista/area.luau"]));
        let entity = call(
            "oxy_entity",
            json!({"id": "Controle", "fields": ["scripts"], "fieldz": ["x"]}),
        )
        .unwrap();
        assert_eq!(
            entity["scripts"][0]["callbacks"],
            json!(["on_step", "on_area_enter"])
        );
        assert_eq!(entity["scripts"][0]["attributes"], json!(["Ordem"]));
        assert_eq!(
            entity["unknown_options"],
            json!(["fieldz: opção desconhecida, ignorada; quis dizer fields?"])
        );
        let report = call(
            "oxy_simulate",
            json!({"seconds": 0.1, "ui": false, "check_vm_reset": true, "check_vm_rest": true}),
        )
        .unwrap();
        assert_eq!(report["vm_reset"]["identical"], true, "{report}");
        assert_eq!(report["script_errors"][0]["path"], "Pista/area.luau");
        assert_eq!(report["script_errors"][0]["line"], 6);
        assert_eq!(report["script_errors"][0]["object"]["name"], "Controle");
        assert_eq!(report["script_errors"][0]["count"], 6);
        assert_eq!(
            report["unknown_options"],
            json!(["check_vm_rest: opção desconhecida, ignorada; quis dizer check_vm_reset?"])
        );
        let quiet = call("oxy_simulate", json!({"seconds": 0.1, "ui": false})).unwrap();
        assert!(quiet.get("vm_reset").is_none() && quiet.get("unknown_options").is_none());
        // Deleting what the script reads is done, with the line it breaks.
        let deleted = call(
            "oxy_apply",
            json!({"commands": [{"op": "delete_variable", "variable": "Contagem"},
                                {"op": "clear_logic", "entity": "Controle"}]}),
        )
        .unwrap();
        let warnings = deleted["warnings"].to_string();
        assert!(
            warnings.contains("Pista/area.luau:5: vars.get: a variável do jogo \\\"Contagem\\\" não existe mais no projeto"),
            "{warnings}"
        );
        assert!(
            warnings.contains("Controle não tinha lógica de nós"),
            "{warnings}"
        );
        // The descriptions say all of it.
        for (description, text) in [
            (APPLY_DESCRIPTION, "clear_logic {entity}"),
            (APPLY_DESCRIPTION, "attributes_created"),
            (
                APPLY_DESCRIPTION,
                "comes back in warnings with the script's line",
            ),
            (CATALOG_DESCRIPTION, "nodes: true"),
            (CATALOG_DESCRIPTION, "api (names as scripts write them"),
            (SIMULATE_DESCRIPTION, "script_errors [{object?"),
            (SIMULATE_DESCRIPTION, "traceback? [{path, line, function?}]"),
            (
                SIMULATE_DESCRIPTION,
                "original? (its text before translation",
            ),
            (SIMULATE_DESCRIPTION, "level? (warn: a script's warn()"),
            (SIMULATE_DESCRIPTION, "past 50 lines in"),
            (SIMULATE_DESCRIPTION, "unknown_options"),
            (
                SIMULATE_DESCRIPTION,
                "final sample adds state {<script path>",
            ),
            (SIMULATE_DESCRIPTION, "every?, calls_left?, args?"),
            (SIMULATE_DESCRIPTION, "truncated: true"),
            (
                SIMULATE_DESCRIPTION,
                "step_ms: the steps' wall time by phase",
            ),
            (CHECK_VM_RESET, "vm_reset {identical"),
            (CONSOLE_DESCRIPTION, "script? {path, line}"),
            (CONSOLE_DESCRIPTION, "stopped?, traceback?, original?"),
            (PLAY_DESCRIPTION, "after stop, the errors the test had"),
            (ENTITY_DESCRIPTION, "callbacks (the on_* it defines)"),
            (ENTITY_DESCRIPTION, "unknown_options"),
            (
                IMPORT_DESCRIPTION,
                "warning? (a name taken from a file named",
            ),
        ] {
            assert!(description.contains(text), "{text}");
        }
        assert!(schema("oxy_simulate")["check_vm_reset"]["description"].is_string());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The lint of names on files: a name the script writes that the project lacks comes back
    /// from oxy_scripts check and write, from attach_script and from oxy_validate, with the
    /// line and the nearest name.
    #[test]
    fn files_tell_the_names_scripts_give_that_the_project_lacks() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-script-names-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Nomes", SceneKind::ThreeD).unwrap();
        project.scenes[0].entities.push(Entity::new("Porta", None));
        oxy_core::variables::create(&mut project, "Pontos", Value::Number(0.), false).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Json {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            serde_json::from_str(&tools.call(tool, &args).unwrap().text).unwrap()
        };
        let text = "local M = {}\nfunction M.on_start(self)\n    vars.set('Pontoz', 1)\n    \
                    self:get_child('Maçaneta')\nend\nreturn M\n";
        let told = [
            "scripts/porta.luau:3: vars.set: a variável do jogo \"Pontoz\" não existe no projeto; \
             quis dizer Pontos?",
            "scripts/porta.luau:4: obj:get_child: nenhum objeto do projeto se chama \"Maçaneta\". \
             Objetos: Porta",
        ];
        let written = call(
            "oxy_scripts",
            json!({"action": "write", "path": "scripts/porta.luau", "text": text}),
        );
        assert_eq!(written["warnings"], json!(told), "{written}");
        let checked = call("oxy_scripts", json!({"action": "check"}));
        assert_eq!(checked["warnings"], json!(told), "{checked}");
        let applied = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "attach_script", "entity": "Porta", "path": "scripts/porta.luau"}
            ]}),
        );
        let attached: Vec<String> = told
            .iter()
            .map(|w| format!("Comando 0 (attach_script, o 1º do lote): {w}"))
            .collect();
        assert_eq!(applied["warnings"], json!(attached), "{applied}");
        let validation = call("oxy_validate", json!({}));
        assert_eq!(validation["warnings"], json!(told), "{validation}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_write_check_and_read_scripts_that_objects_then_attach() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-oxy-scripts-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Roteiros", SceneKind::ThreeD).unwrap();
        let door = Entity::new("Porta", None);
        let id = door.id.clone();
        project.scenes[0].entities.push(door);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let first = "local M = {}\nM.attributes = { Vezes = 0 }\nfunction M.on_start(self)\n    \
                     self.attr.Vezes += 1\n    print('vezes', self.attr.Vezes)\nend\nreturn M\n";
        // A script an agent writes, without file tools: checked, saved, VS Code set up.
        let written = call(
            "oxy_scripts",
            json!({"action": "write", "path": "scripts/contador.luau", "text": first}),
        )
        .unwrap();
        assert_eq!(written["created"], true);
        assert_eq!(written["lines"], 7);
        assert_eq!(
            written["vscode"]["written"],
            json!([".oxy/tipos/oxy.d.luau", ".luaurc", ".vscode/settings.json"])
        );
        assert!(dir.join(".oxy/tipos/oxy.d.luau").is_file());
        // A text that does not load is refused with its line; the file stays.
        let error = call(
            "oxy_scripts",
            json!({"action": "write", "path": "scripts/contador.luau",
                   "text": "local M = {}\nfunction M.on_start(self)\nreturn M\n"}),
        )
        .unwrap_err();
        assert!(
            error.starts_with("scripts/contador.luau:4: erro de sintaxe"),
            "{error}"
        );
        assert!(error.ends_with("nada foi gravado"), "{error}");
        let read = call(
            "oxy_scripts",
            json!({"action": "read", "path": "scripts/contador.luau"}),
        )
        .unwrap();
        assert_eq!(read["lines"], 7);
        assert!(
            read["text"]
                .as_str()
                .unwrap()
                .starts_with("1\tlocal M = {}\n2\tM.attributes"),
            "{read}"
        );
        // Attached, with the attribute it declares, and run by oxy_simulate. Attaching gives VS
        // Code the types it lacks, as when the person wrote the script there.
        std::fs::remove_file(dir.join(".oxy/tipos/oxy.d.luau")).unwrap();
        let attached = call(
            "oxy_apply",
            json!({"commands": [{"op": "attach_script", "entity": &id,
                                  "path": "scripts/contador.luau"}]}),
        )
        .unwrap();
        assert_eq!(
            attached["vscode"],
            json!({"written": [".oxy/tipos/oxy.d.luau"]})
        );
        let report = call("oxy_simulate", json!({"seconds": 0.1, "ui": false})).unwrap();
        assert_eq!(report["logs"][0]["text"], "Porta · vezes 1");
        // The session created the file: changing it keeps no copy. Another session keeps the
        // file as it found it.
        let second = first.replace("'vezes'", "'contei'");
        let args = json!({"action": "write", "path": "scripts/contador.luau", "text": second});
        let written = call("oxy_scripts", args.clone()).unwrap();
        assert_eq!(
            (written["added"].as_u64(), written["removed"].as_u64()),
            (Some(1), Some(1))
        );
        assert!(written.get("previous_version").is_none() && written.get("vscode").is_none());
        let backup = dir
            .join(".oxy")
            .join("agente")
            .join("scripts")
            .join("contador.luau.bak");
        assert!(!backup.exists());
        let mut args = args;
        args["project"] = json!(dir.display().to_string());
        args["text"] = json!(first);
        let written: Json =
            serde_json::from_str(&Tools::default().call("oxy_scripts", &args).unwrap().text)
                .unwrap();
        assert_eq!(
            written["previous_version"],
            json!(backup.display().to_string())
        );
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), second);
        // The agent's copy is outside the project's scripts.
        let folder: Vec<String> = std::fs::read_dir(dir.join("scripts"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(folder, ["contador.luau"]);
        // check: every script, errors and warnings at their line.
        std::fs::write(
            dir.join("scripts/area.luau"),
            "local M = {}\nfunction M.on_area_entre(self, other) end\nreturn M\n",
        )
        .unwrap();
        // A module other scripts require keeps its own on_* names without warnings.
        std::fs::write(
            dir.join("scripts/ajuda.luau"),
            "local M = {}\nfunction M.on_dano(self) end\nreturn M\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("scripts/usa.luau"),
            "local Ajuda = require('./ajuda')\nreturn {}\n",
        )
        .unwrap();
        let checked = call("oxy_scripts", json!({"action": "check"})).unwrap();
        assert_eq!(checked["ok"], true);
        assert_eq!(
            checked["checked"],
            json!([
                "scripts/ajuda.luau",
                "scripts/area.luau",
                "scripts/contador.luau",
                "scripts/usa.luau"
            ])
        );
        assert_eq!(
            checked["warnings"].as_array().unwrap().len(),
            1,
            "{checked}"
        );
        assert!(
            checked["warnings"][0]
                .as_str()
                .unwrap()
                .starts_with("scripts/area.luau:2: on_area_entre não é um evento"),
            "{checked}"
        );
        // oxy_entity names the scripts, with what each defines and declares, and marks one the
        // folder lacks.
        let entity = call("oxy_entity", json!({"id": "Porta", "fields": ["scripts"]})).unwrap();
        assert_eq!(
            entity["scripts"],
            json!([{"path": "scripts/contador.luau", "callbacks": ["on_start"],
                    "attributes": ["Vezes"]}])
        );
        oxy_core::fs_ops::move_no_replace(
            &dir.join("scripts/contador.luau"),
            &dir.join("scripts/conta.luau"),
        )
        .unwrap();
        let entity = call("oxy_entity", json!({"id": "Porta"})).unwrap();
        assert_eq!(
            entity["scripts"],
            json!([{"path": "scripts/contador.luau", "missing": true}])
        );
        // Bad arguments fail before the project is read.
        let error = Tools::default()
            .call("oxy_scripts", &json!({"action": "renomear"}))
            .unwrap_err();
        assert!(error.starts_with("action inválido"), "{error}");
        let error = Tools::default()
            .call(
                "oxy_scripts",
                &json!({"action": "rename", "path": "a.luau"}),
            )
            .unwrap_err();
        assert!(error.starts_with("action rename precisa de to"), "{error}");
        let schema = schema("oxy_scripts");
        assert_eq!(
            schema["action"]["enum"],
            json!([
                "list", "read", "write", "edit", "check", "rename", "delete", "vscode"
            ])
        );
        assert!(SCRIPTS_DESCRIPTION.contains("Ctrl+Z in the editor does not undo it"));
        assert!(SCRIPTS_DESCRIPTION.contains(".oxy/agente/<path>.bak"));
        assert!(SCRIPTS_DESCRIPTION.contains("require(\"@project/Folder/name\")"));
        assert!(!SCRIPTS_DESCRIPTION.contains("agente.bak"));
        for text in [
            "audience changes nothing yet",
            "keep their values when a scene restarts",
            "no player argument yet",
            "\"chega com a rede\"",
            "oxy_catalog's",
        ] {
            assert!(SCRIPTS_DESCRIPTION.contains(text), "{text}");
        }
        // Each function's help is the catalog's, from the API's table, not the description's.
        let rows: Json = serde_json::from_str(
            &Tools::default()
                .call(
                    "oxy_catalog",
                    &json!({"api": ["obj:sequence", "vars.get", "obj.character:teleport",
                                    "physics.raycast", "random.stream", "obj.character.body_surface"]}),
                )
                .unwrap()
                .text,
        )
        .unwrap();
        let help = |name: &str| {
            rows["api"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["name"] == name)
                .unwrap()["help"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        for (name, text) in [
            (
                "Object:sequence",
                "item k (k-1) x interval seconds after the call",
            ),
            (
                "vars.get",
                "a key never written reads the variable's initial value",
            ),
            (
                "Character:teleport",
                "returns ok, the refusal reason and the destination",
            ),
            (
                "physics.raycast",
                "a refused query returns nil and the reason",
            ),
            ("random.stream", "A named sequence of draws"),
            (
                "Character.body_surface",
                "takes a surface, a surface's name or nil",
            ),
        ] {
            assert!(help(name).contains(text), "{name}: {}", help(name));
        }
        assert!(
            SCRIPTS_DESCRIPTION.len() < 6_000,
            "{}",
            SCRIPTS_DESCRIPTION.len()
        );
        assert!(SIMULATE_DESCRIPTION.contains("script_time [{path, calls"));
        assert!(SIMULATE_DESCRIPTION.contains("most_entries (the most table entries"));
        assert!(ENTITY_DESCRIPTION.contains("scripts [{path, enabled?, missing?}]"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A project this OXY cannot open still has its scripts read and written, and the answer
    /// says that who uses them is unknown.
    #[test]
    fn scripts_of_a_project_that_does_not_open_say_so() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-scripts-newer-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Nova", SceneKind::ThreeD).unwrap();
        let mut door = Entity::new("Porta", None);
        door.scripts = vec![oxy_core::script::ScriptRef::new("porta.luau")];
        project.scenes[0].entities.push(door);
        persistence::save_project(&file, &project).unwrap();
        std::fs::write(dir.join("porta.luau"), "return {}\n").unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |action: &str| -> Json {
            let args = json!({"project": project_arg, "action": action});
            let output = tools.call("oxy_scripts", &args).unwrap();
            serde_json::from_str(&output.text).unwrap()
        };
        assert!(call("list").get("open_warnings").is_none());
        let mut json: Json = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        json["schema_version"] = 7.into();
        std::fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
        for action in ["list", "check"] {
            let answer = call(action);
            let lines = answer["open_warnings"].as_array().expect("the warning");
            let line = lines[0].as_str().unwrap();
            assert!(
                lines.len() == 1
                    && line.starts_with("O projeto não abriu")
                    && line.contains("OXY mais nova (formato 7)"),
                "{action}: {answer}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_edit_a_script_in_place_and_read_a_range_of_its_lines() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-scripts-edit-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Trechos", SceneKind::ThreeD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let crlf = "local M = {}\r\nfunction M.on_start(self)\r\n    print('um')\r\nend\r\n\
                    return M\r\n";
        std::fs::create_dir_all(dir.join("Pista")).unwrap();
        std::fs::write(dir.join("Pista/porta.luau"), crlf).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg, "path": "Pista/porta.luau"});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call("oxy_scripts", &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let read = call(json!({"action": "read", "lines": [3, 3]})).unwrap();
        assert_eq!(read["text"], "3\t    print('um')");
        assert_eq!(
            (read["lines"].as_u64(), &read["range"]),
            (Some(5), &json!([3, 3]))
        );
        // The piece as read gives it, written with \n: the file keeps its \r\n and the agent's
        // copy, and the answer says what changed.
        let edited = call(json!({"action": "edit", "edits": [
            {"old": "    print('um')\n", "new": "    print('um')\n    print('dois')\n"}]}))
        .unwrap();
        assert_eq!(edited["replaced"], json!([1]));
        assert_eq!(edited["changed"], json!([4, 4]));
        assert_eq!(edited["lines"], 6);
        assert!(edited["previous_version"].is_string(), "{edited}");
        assert_eq!(
            std::fs::read_to_string(dir.join("Pista/porta.luau")).unwrap(),
            crlf.replace("'um')\r\n", "'um')\r\n    print('dois')\r\n")
        );
        // Refusals name the edit; nothing is written.
        let error = call(json!({"action": "edit", "edits": [
            {"old": "4\t    print('dois')", "new": "x"}]}))
        .unwrap_err();
        assert!(error.contains("número da linha do read"), "{error}");
        let error = call(json!({"action": "edit", "edits": [{"old": "print", "new": "warn"}]}))
            .unwrap_err();
        assert!(
            error.starts_with("edits[0]: old foi achado 2 vezes"),
            "{error}"
        );
        let error = call(json!({"action": "read", "lines": [9, 9]})).unwrap_err();
        assert!(error.ends_with("que tem 6 linhas"), "{error}");
        // Bad arguments fail before the project is read.
        let error = Tools::default()
            .call(
                "oxy_scripts",
                &json!({"action": "edit", "path": "a.luau", "edits": [{"old": "a"}]}),
            )
            .unwrap_err();
        assert_eq!(error, "edits[0]: new precisa ser um texto");
        let schema = schema("oxy_scripts");
        assert_eq!(schema["edits"]["items"]["required"], json!(["old", "new"]));
        assert_eq!(schema["lines"]["type"], "array");
        for text in [
            "edit {path, edits: [{old, new, replace_all?}]}",
            "refused when the file changed since it was read (read again)",
            "read {path, lines?: [first, last]}",
        ] {
            assert!(SCRIPTS_DESCRIPTION.contains(text), "{text}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_take_input_actions_and_surfaces_and_answer_created_ids_and_warnings() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-commands-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Comandos", SceneKind::ThreeD).unwrap();
        let start = project.start_scene.clone();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        // With the tool's scene: project commands must not receive it.
        let applied = call(
            "oxy_apply",
            json!({"scene": start, "commands": [
                {"op": "create_input_action", "name": "Reiniciar", "key": "R"},
                {"op": "create_surface", "preset": "ice", "name": "Gelo"},
                {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Pista"},
                {"op": "add_component", "entity": "$2", "component": "collider3d"},
                {"op": "update_entity", "entity": "$2", "patch": {"physics3d": {"surface": "$1"}}},
                {"op": "add_node", "entity": "$2", "operation": "event.input",
                 "params": {"action": {"Text": "$0"}}},
                {"op": "add_node", "entity": "$2", "operation": "input.read",
                 "params": {"action": {"Text": "pausar"}}},
            ]}),
        )
        .unwrap();
        let created = applied["created"].as_object().unwrap();
        assert_eq!(
            created.keys().collect::<Vec<_>>(),
            ["0", "1", "2", "5", "6"]
        );
        assert_eq!(applied["created"]["0"][0]["name"], "Reiniciar");
        assert_eq!(applied["created"]["1"][0]["name"], "Gelo");
        assert_eq!(applied["created"]["5"][0]["name"], "event.input");
        assert!(applied["saved"].is_string() && applied["previous_version"].is_string());
        let warnings = applied["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].as_str().unwrap().contains("\"pausar\""));
        let action = applied["created"]["0"][0]["id"].clone();
        let track = applied["created"]["2"][0]["id"].clone();
        // A surface goes by its name too, as objects do; one the project lacks is refused with
        // the closest names.
        call(
            "oxy_apply",
            json!({"commands": [{"op": "update_surface", "surface": " gelo ", "friction": 0.1}]}),
        )
        .unwrap();
        let (saved, _) = persistence::open_project(&dir).unwrap();
        assert_eq!(saved.surfaces[0].friction, 0.1);
        let error = call(
            "oxy_apply",
            json!({"commands": [{"op": "delete_surface", "surface": "Gelinho"}]}),
        )
        .unwrap_err();
        assert!(
            error.contains(
                "surface: a superfície \"Gelinho\" não existe no projeto; aceita o nome ou \
                 o ID de uma superfície. Superfícies: Gelo"
            ),
            "{error}"
        );

        let summary = call("oxy_project", json!({})).unwrap();
        assert_eq!(summary["input_actions"][0]["id"], action);
        assert_eq!(summary["input_actions"][0]["key"], "R");
        assert_eq!(summary["input_actions"][0]["used_by"][0]["entity"], track);
        assert_eq!(summary["surfaces"][0]["used_by"][0]["role"], "collider3d");
        assert_eq!(summary["collision_groups"][1]["name"], "Personagens");
        let validation = call("oxy_validate", json!({})).unwrap();
        assert_eq!(validation["valid"], true);
        assert_eq!(validation["warnings"].as_array().unwrap().len(), 1);

        let refused = call(
            "oxy_apply",
            json!({"commands": [{"op": "add_node", "entity": track, "operation": "event.input",
                                 "params": {"mode": {"Text": "segurando"}}}]}),
        )
        .unwrap_err();
        assert!(refused.contains("released (Soltar)"), "{refused}");
        let unknown = call(
            "oxy_simulate",
            json!({"seconds": 0.1, "inputs": [{"type": "press", "at": 0.0, "action": "voar"}]}),
        )
        .unwrap_err();
        assert!(unknown.contains("\"voar\" não existe"), "{unknown}");
        call(
            "oxy_simulate",
            json!({"seconds": 0.1, "inputs": [{"type": "press", "at": 0.0, "action": "reiniciar"}]}),
        )
        .unwrap();
        let catalog = Tools::default()
            .call("oxy_catalog", &json!({"operations": ["event.input"]}))
            .unwrap();
        let catalog: Json = serde_json::from_str(&catalog.text).unwrap();
        assert_eq!(
            catalog["nodes"][0]["params"][1]["choices"][0]["value"],
            "pressed"
        );
        let all: Json = serde_json::from_str(
            &Tools::default()
                .call("oxy_catalog", &json!({}))
                .unwrap()
                .text,
        )
        .unwrap();
        assert!(
            all["input_keys"]
                .as_array()
                .unwrap()
                .contains(&json!("Space"))
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ranges_show_in_the_catalog_and_failures_and_values_reach_the_logs() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-ranges-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Faixas", SceneKind::ThreeD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let catalog = call("oxy_catalog", json!({"operations": ["character.teleport"]})).unwrap();
        let search = catalog["nodes"][0]["params"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == "search")
            .unwrap()
            .clone();
        assert_eq!(
            (search["min"].clone(), search["max"].clone()),
            (json!(0.), json!(2.))
        );
        let error = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Zona"},
                {"op": "add_node", "entity": "$0", "operation": "character.teleport",
                 "params": {"search": 3}},
            ]}),
        )
        .unwrap_err();
        assert!(
            error.contains("Teleportar com segurança aceita números de 0 a 2; recebeu 3"),
            "{error}"
        );
        // A ray with no direction fails in the game; nothing reads Consulta válida or Motivo.
        call(
            "oxy_apply",
            json!({"commands": [
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Sonda"},
                {"op": "add_node", "entity": "$0", "operation": "event.scene_start"},
                {"op": "add_node", "entity": "$0", "operation": "query.ray",
                 "params": {"direction": {"Vector3": [0.0, 0.0, 0.0]}},
                 "links": [["$1", "exec", "exec"]]},
                {"op": "add_node", "entity": "$0", "operation": "value.number",
                 "params": {"value": 3}},
                {"op": "add_node", "entity": "$0", "operation": "debug.message",
                 "params": {"message": "Valor"},
                 "links": [["$2", "exec", "exec"], ["$3", "value", "value"]]},
            ]}),
        )
        .unwrap();
        let report = call("oxy_simulate", json!({"seconds": 0.1, "ui": false})).unwrap();
        let logs: Vec<&str> = report["logs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["text"].as_str().unwrap())
            .collect();
        assert_eq!(
            logs,
            [
                "Sonda · Consultar raio falhou: Direção da consulta não pode ser zero.",
                "Valor: 3"
            ]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn logic_is_wired_with_links_in_add_node_and_connect() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-links-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Ligações", SceneKind::ThreeD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let applied = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Painel"},
                {"op": "add_node", "entity": "$0", "operation": "event.scene_start"},
                {"op": "add_node", "entity": "$0", "operation": "debug.message",
                 "params": {"message": "Oi"}, "links": [["$1", "exec", "exec"]]},
                {"op": "add_node", "entity": "$0", "operation": "debug.message",
                 "params": {"message": "Tchau"}},
                {"op": "add_node", "entity": "$0", "operation": "debug.message",
                 "params": {"message": "Fim"}},
                {"op": "connect", "entity": "$0", "links": [
                    ["$2", "exec", "$3", "exec"], ["$3", "exec", "$4", "exec"]]},
            ]}),
        )
        .unwrap();
        let painel = applied["created"]["0"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(applied["created"].get("5").is_none(), "{applied}");
        let brief = call("oxy_entity", json!({"id": painel})).unwrap();
        let mut edges: Vec<&str> = brief["graph"]["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e.as_str().unwrap())
            .collect();
        edges.sort();
        assert_eq!(
            edges,
            [
                "debug.message(Oi).exec -> debug.message(Tchau).exec",
                "debug.message(Tchau).exec -> debug.message(Fim).exec",
                "event.scene_start.exec -> debug.message(Oi).exec",
            ]
        );
        let report = call("oxy_simulate", json!({"seconds": 0.1, "ui": false})).unwrap();
        let logs: Vec<&str> = report["logs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["text"].as_str().unwrap())
            .collect();
        assert_eq!(logs, ["Oi", "Tchau", "Fim"]);
        // A refused link leaves the file as it was, saying which link and why.
        let saved = std::fs::read(&file).unwrap();
        let error = call(
            "oxy_apply",
            json!({"commands": [{"op": "connect", "entity": painel, "links": [
                ["$9", "exec", "x", "exec"]]}]}),
        )
        .unwrap_err();
        assert!(
            error.contains("\"$9\" não se refere a um ID criado antes"),
            "{error}"
        );
        let error = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "add_node", "entity": painel, "operation": "debug.message",
                 "links": [["nenhum", "exec", "exec"]]}]}),
        )
        .unwrap_err();
        assert!(
            error.contains(
                "Comando 0 (add_node, o 1º do lote): Ligação 0 de links (a 1ª): Painel não tem \
                 o nó nenhum na lógica"
            ),
            "{error}"
        );
        assert_eq!(std::fs::read(&file).unwrap(), saved);
        for text in [
            "links?: [[from_node, from_port, to_port], …]",
            "{entity, links: [[from_node, from_port, to_node, to_port], …]}, many links in one \
             command",
            "named \"Ligação N de links (a Kª)\"",
            "pause_at_ends?: seconds standing still at each end",
            "spin?: [x,y,z] degrees turned per period",
        ] {
            assert!(APPLY_DESCRIPTION.contains(text), "{text}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_take_game_variables_and_simulations_report_them() {
        let dir = std::env::temp_dir().join(format!(
            "oxy-mcp-variables-{}",
            oxy_core::document::new_id()
        ));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Variáveis", SceneKind::ThreeD).unwrap();
        let start = project.start_scene.clone();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        // A counter that adds 1 to Moedas every step; with the tool's scene, which variable
        // commands must not receive.
        let applied = call(
            "oxy_apply",
            json!({"scene": start, "commands": [
                {"op": "create_variable", "name": "Moedas", "value": 0},
                {"op": "create_variable", "name": "Recorde", "value": {"Number": 0},
                 "persistent": true},
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Contador"},
                {"op": "add_node", "entity": "$2", "operation": "event.step"},
                {"op": "add_node", "entity": "$2", "operation": "variable.get",
                 "params": {"variable": "moedas"}},
                {"op": "add_node", "entity": "$2", "operation": "math.binary", "params": {"b": 1}},
                {"op": "add_node", "entity": "$2", "operation": "variable.set",
                 "params": {"variable": "Moedas"}},
                {"op": "connect", "entity": "$2", "from_node": "$3", "from_port": "exec",
                 "to_node": "$6", "to_port": "exec"},
                {"op": "connect", "entity": "$2", "from_node": "$4", "from_port": "value",
                 "to_node": "$5", "to_port": "a"},
                {"op": "connect", "entity": "$2", "from_node": "$5", "from_port": "value",
                 "to_node": "$6", "to_port": "value"},
            ]}),
        )
        .unwrap();
        assert_eq!(applied["created"]["0"][0]["name"], "Moedas");
        assert!(applied.get("warnings").is_none(), "{applied}");
        let coins = applied["created"]["0"][0]["id"].clone();
        let counter = applied["created"]["2"][0]["id"].clone();

        let summary = call("oxy_project", json!({})).unwrap();
        assert_eq!(
            summary["variables"][0],
            json!({"id": coins, "name": "Moedas", "type": "Number", "value": {"Number": 0.0},
            "persistent": false, "used_by": [
                {"entity": counter, "name": "Contador", "role": "variable.get"},
                {"entity": counter, "name": "Contador", "role": "variable.set"},
            ]})
        );
        assert_eq!(summary["variables"][1]["persistent"], true);
        let nodes = call(
            "oxy_entity",
            json!({"id": counter, "graph": "full", "fields": ["graph.nodes"]}),
        )
        .unwrap();
        assert_eq!(
            nodes["graph"]["nodes"][1]["params"]["variable"]["Text"],
            coins
        );
        // The summarized graph names the variable, not its ID.
        let brief = call("oxy_entity", json!({"id": counter})).unwrap();
        assert!(
            brief["graph"]["nodes"]
                .as_object()
                .unwrap()
                .contains_key("variable.get(Moedas)"),
            "{brief}"
        );
        assert_eq!(
            call("oxy_validate", json!({})).unwrap(),
            json!({"valid": true})
        );
        let catalog = Tools::default()
            .call("oxy_catalog", &json!({"operations": ["variable.get"]}))
            .unwrap();
        let catalog: Json = serde_json::from_str(&catalog.text).unwrap();
        assert_eq!(catalog["nodes"][0]["params"][0]["ref"], "variable");

        // 30 steps reach 30; setup starts the copy's counter at 10.
        let report = call(
            "oxy_simulate",
            json!({"seconds": 2.0, "ui": false,
                   "until": {"variable": {"variable": "Moedas", "op": ">=", "value": 30}}}),
        )
        .unwrap();
        assert_eq!(report["stopped_at"]["reason"], "variable");
        assert_eq!(report["stopped_at"]["time"], 0.5);
        assert_eq!(
            report["variables"],
            json!({"Moedas": {"Number": 30.0}, "Recorde": {"Number": 0.0}})
        );
        let report = call(
            "oxy_simulate",
            json!({"seconds": 0.1, "ui": false, "setup": [
                {"op": "update_variable", "variable": "moedas", "value": 10},
            ]}),
        )
        .unwrap();
        assert_eq!(report["variables"]["Moedas"], json!({"Number": 16.0}));
        // A returning player's progress, saved again by logic setup adds: only Recorde is kept
        // between runs, and the report's save chains into the next run.
        let report = call(
            "oxy_simulate",
            json!({"seconds": 0.1, "ui": false, "save": {"recorde": 7}, "setup": [
                {"op": "add_node", "entity": counter, "operation": "event.scene_start"},
                {"op": "add_node", "entity": counter, "operation": "save.write"},
                {"op": "connect", "entity": counter, "from_node": "$0", "from_port": "exec",
                 "to_node": "$1", "to_port": "exec"},
            ]}),
        )
        .unwrap();
        let saves = report["saves"].as_array().unwrap();
        assert_eq!(saves.len(), 1, "{report}");
        assert_eq!(saves[0]["time"], 0.0);
        assert_eq!(saves[0]["kind"], "write");
        assert_eq!(saves[0]["values"], json!({"Recorde": {"Number": 7.0}}));
        assert_eq!(report["save"], json!({"Recorde": {"Number": 7.0}}));
        let chained = call(
            "oxy_simulate",
            json!({"seconds": 0.1, "ui": false, "save": report["save"]}),
        )
        .unwrap();
        assert_eq!(chained["variables"]["Recorde"], json!({"Number": 7.0}));
        assert!(chained.get("saves").is_none(), "{chained}");
        let error = call(
            "oxy_simulate",
            json!({"seconds": 0.1, "save": {"Moedas": 1}}),
        )
        .unwrap_err();
        assert!(
            error.starts_with("save: a variável Moedas não é salva entre partidas"),
            "{error}"
        );
        let error = call("oxy_simulate", json!({"seconds": 0.1, "save": [1]})).unwrap_err();
        assert!(
            error.starts_with("Progresso salvo (save) inválido"),
            "{error}"
        );
        let error = call(
            "oxy_apply",
            json!({"commands": [{"op": "delete_variable", "variable": "Moedas"}]}),
        )
        .unwrap_err();
        assert!(
            error.contains("Contador → nó Ler variável do jogo"),
            "{error}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_simulate_a_pause_menu_that_escape_opens_and_continuar_closes() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-pause-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Pausa", SceneKind::TwoD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        // A hidden group that Ao pausar shows, with a Continuar button that resumes.
        let applied = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Menu de pausa"},
                {"op": "update_entity", "entity": "$0", "patch": {"visible": false}},
                {"op": "create_entity", "kind": {"type": "ui", "element": "Button"},
                 "name": "Continuar", "parent": "$0"},
                {"op": "add_node", "entity": "$0", "operation": "event.pause",
                 "params": {"when": "pause"}},
                {"op": "add_node", "entity": "$0", "operation": "action.component",
                 "params": {"component": "visible"}},
                {"op": "connect", "entity": "$0", "from_node": "$3", "from_port": "exec",
                 "to_node": "$4", "to_port": "exec"},
                {"op": "add_node", "entity": "$2", "operation": "event.click"},
                {"op": "add_node", "entity": "$2", "operation": "game.pause",
                 "params": {"mode": "resume"}},
                {"op": "connect", "entity": "$2", "from_node": "$6", "from_port": "exec",
                 "to_node": "$7", "to_port": "exec"},
            ]}),
        )
        .unwrap();
        assert!(applied.get("warnings").is_none(), "{applied}");
        let button = applied["created"]["2"][0]["id"].clone();
        let report = call(
            "oxy_simulate",
            json!({"seconds": 1.0, "inputs": [{"type": "escape", "at": 0.2}],
                   "until": {"paused": true}}),
        )
        .unwrap();
        assert_eq!(report["stopped_at"]["reason"], "paused", "{report}");
        assert_eq!(report["paused"], true);
        // The menu can take clicks: the cursor is free.
        assert_eq!(report["cursor_free"], true);
        assert_eq!(report["pauses"], json!([{"time": 0.2167, "paused": true}]));
        let shown = report["ui"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["name"] == "Continuar")
            .unwrap()
            .clone();
        assert_eq!(
            (&shown["visible"], &shown["clickable"]),
            (&json!(true), &json!(true))
        );
        let report = call(
            "oxy_simulate",
            json!({"seconds": 1.0, "ui": false, "inputs": [
                {"type": "click", "at": 0.1, "entity": button},
                {"type": "escape", "at": 0.2},
                {"type": "click", "at": 0.5, "entity": button},
            ]}),
        )
        .unwrap();
        assert_eq!(report["paused"], false);
        assert_eq!(
            report["pauses"][1],
            json!({"time": 0.5167, "paused": false})
        );
        // The first click came while the menu was hidden.
        assert!(
            report["logs"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("Clique ignorado: Continuar está oculto"),
            "{report}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The test run's findings on files: a collider left at a shape's old size, input actions
    /// by name, plain parameters, shared keys and objects only inside models.
    #[test]
    fn files_fit_colliders_and_take_actions_by_name_and_plain_parameters() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-fit-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Ajustes", SceneKind::ThreeD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let applied = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                 "name": "Pouso do checkpoint", "position": [0.0, 0.7, -93.5]},
                {"op": "add_component", "entity": "$0", "component": "collider3d"},
                {"op": "update_entity", "entity": "$0", "patch": {"dimensions": [9, 0.4, 7]}},
                {"op": "create_input_action", "name": "Voltar ao checkpoint", "key": "R"},
                {"op": "create_input_action", "name": "Reiniciar fase", "key": "r"},
                {"op": "add_node", "entity": "$0", "operation": "event.input",
                 "params": {"action": "Reiniciar fase", "mode": "held"}},
            ]}),
        )
        .unwrap();
        let pad = applied["created"]["0"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let restart = applied["created"]["4"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let warnings: Vec<&str> = applied["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w.as_str().unwrap())
            .collect();
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(
            warnings[0].starts_with("A tecla R é de 2 ações"),
            "{warnings:?}"
        );
        assert!(
            warnings[1].starts_with("Comando 2 (update_entity, o 3º do lote)")
                && warnings[1].contains("fit_collider"),
            "{warnings:?}"
        );
        let node = call(
            "oxy_entity",
            json!({"id": pad, "graph": "full", "fields": ["graph.nodes"]}),
        )
        .unwrap();
        assert_eq!(
            node["graph"]["nodes"][0]["params"],
            json!({"action": {"Text": restart}, "mode": {"Text": "held"}}),
            "{node}"
        );

        call(
            "oxy_apply",
            json!({"commands": [{"op": "fit_collider", "entity": pad}]}),
        )
        .unwrap();
        let tree = call("oxy_scene", json!({"fields": ["bounds"]})).unwrap();
        let listed = &tree["objects"][0];
        assert_eq!(
            listed["collider_bounds"]["min"],
            listed["visual_bounds"]["min"]
        );
        assert_eq!(listed["collider_bounds"]["max"], json!([4.5, 0.9, -90.0]));

        // The other action on the key, in the summary.
        let summary = call("oxy_project", json!({})).unwrap();
        let action = summary["input_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == restart.as_str())
            .unwrap()
            .clone();
        assert_eq!(action["shares_key_with"][0]["name"], "Voltar ao checkpoint");
        // A refused command is named by its 0-based index, in Portuguese.
        let error = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "rename_entity", "entity": pad, "name": "Pouso"},
                {"op": "set_node_params", "entity": pad, "node": "nao-existe", "params": {}},
            ]}),
        )
        .unwrap_err();
        assert!(
            error.starts_with("Comando 1 (set_node_params, o 2º do lote): Nó nao-existe"),
            "{error}"
        );
        let error = call(
            "oxy_apply",
            json!({"commands": [{"op": "set_attribute", "entity": pad, "name": "vida",
                                 "value": 3}]}),
        )
        .unwrap_err();
        assert!(error.contains("como {\"Number\":3}"), "{error}");
        // A parameter of any type keeps a plain text as text, though its default is a number.
        call(
            "oxy_apply",
            json!({"commands": [{"op": "add_node", "entity": pad, "operation": "attribute.set",
                                 "params": {"attribute": "Checkpoint", "value": "Outro"}}]}),
        )
        .unwrap();
        let nodes = call(
            "oxy_entity",
            json!({"id": pad, "graph": "full", "fields": ["graph.nodes"]}),
        )
        .unwrap();
        assert_eq!(
            nodes["graph"]["nodes"][1]["params"]["value"],
            json!({"Text": "Outro"}),
            "{nodes}"
        );
        for text in [
            "fit_collider",
            "plain when oxy_catalog gives",
            "of type any (attribute.set",
            "two actions on one key",
        ] {
            assert!(APPLY_DESCRIPTION.contains(text), "{text}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Authoring helpers on files: logic laid out, colliders shaped like the piece and copies
    /// reached by their originals in the batch that made them.
    #[test]
    fn files_lay_out_logic_fit_shaped_colliders_and_reach_copies() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-helpers-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Ajudas", SceneKind::ThreeD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let applied = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Moeda"},
                {"op": "create_entity", "kind": {"type": "shape", "shape": "Sphere"},
                 "name": "Corpo", "parent": "$0"},
                {"op": "add_component", "entity": "$1", "component": "sensor3d"},
                {"op": "fit_collider", "entity": "$1", "shape": "auto"},
                {"op": "add_node", "entity": "$0", "operation": "event.scene_start"},
                {"op": "add_node", "entity": "$0", "operation": "debug.message",
                 "params": {"message": "Moeda"}},
                {"op": "connect", "entity": "$0", "from_node": "$4", "from_port": "exec",
                 "to_node": "$5", "to_port": "exec"},
                {"op": "duplicate_entities", "ids": ["$0"], "offset": [2, 0, 0], "count": 2},
                {"op": "set_node_params", "entity": "$7.1", "node": "$7.1@$5",
                 "params": {"message": "Segunda moeda"}},
            ]}),
        )
        .unwrap();
        let second = applied["created"]["7"][1]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let graph = call(
            "oxy_entity",
            json!({"id": second, "graph": "full", "fields": ["graph.nodes"]}),
        )
        .unwrap();
        let nodes = graph["graph"]["nodes"].as_array().unwrap();
        assert_eq!(nodes[0]["position"], json!([0.0, 0.0]), "{graph}");
        assert_eq!(nodes[1]["position"], json!([260.0, 0.0]), "{graph}");
        assert_eq!(
            nodes[1]["params"]["message"],
            json!({"Text": "Segunda moeda"})
        );
        let body = applied["created"]["1"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let collider = call("oxy_entity", json!({"id": body, "fields": ["physics3d"]})).unwrap();
        assert_eq!(
            collider["physics3d"]["shape"],
            json!({"Sphere": {"radius": 0.5}}),
            "{collider}"
        );
        assert_eq!(collider["physics3d"]["sensor"], json!(true));
        let moeda = applied["created"]["0"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        call(
            "oxy_apply",
            json!({"commands": [{"op": "arrange_logic", "entity": moeda}]}),
        )
        .unwrap();
        let error = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "duplicate_entities", "ids": [moeda]},
                {"op": "rename_entity", "entity": "$0@fantasma", "name": "X"},
            ]}),
        )
        .unwrap_err();
        assert!(
            error.starts_with("Comando 1 (rename_entity, o 2º do lote): \"$0@fantasma\"")
                && error.contains("não está entre o que o comando 0"),
            "{error}"
        );
        for text in [
            "\"$N@<id>\"",
            "\"$P@$S@<id>\" when save_model S saved it",
            "arrange_logic {entity, nodes?, split_shared_data?}",
            "laid out when the batch ends",
            "box|sphere|capsule|convex|mesh|auto",
            "a convex or mesh collider left at an object's old shape",
        ] {
            assert!(APPLY_DESCRIPTION.contains(text), "{text}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_read_replace_rename_and_delete_models_and_split_shared_logic() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-models-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Modelos", SceneKind::ThreeD).unwrap();
        let start = project.start_scene.clone();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let applied = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Ladrilho 1"},
                {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                 "name": "Tampa", "parent": "$0"},
                {"op": "save_model", "entity": "$0", "name": "Ladrilho que cai"},
                {"op": "place_model", "model": "Ladrilho que cai", "position": [0, 0, 5]},
            ]}),
        )
        .unwrap();
        // The placed root keeps the name it was saved with, which the summary shows.
        assert_eq!(applied["created"]["3"][0]["name"], "Ladrilho 1");
        // The first write organized the project of the old layout in folders.
        assert_eq!(
            applied["converted"]["models"],
            json!(["Modelos/Ladrilho que cai.modelo.json"])
        );
        assert!(dir.join("Modelos/Ladrilho que cai.modelo.json").is_file());
        let model_entry = |summary: &Json| {
            summary["assets"]
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["kind"] == "Model")
                .cloned()
        };
        let model = model_entry(&call("oxy_project", json!({})).unwrap()).unwrap();
        assert_eq!(
            (&model["root"]["name"], &model["part_count"]),
            (&json!("Ladrilho 1"), &json!(2))
        );
        let parts = call("oxy_project", json!({"model": "ladrilho que cai"})).unwrap();
        assert_eq!(parts["parts"][1]["name"], "Tampa");
        assert_eq!(parts["parts"][1]["parent"], parts["root"]["id"]);
        let error = call("oxy_project", json!({"model": 3})).unwrap_err();
        assert!(error.starts_with("model inválido"), "{error}");
        // A part's ID reaches its copy in the batch that places the model.
        let tampa = parts["parts"][1]["id"].as_str().unwrap().to_owned();
        let placed = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "place_model", "model": "Ladrilho que cai", "name": "Ladrilho 2"},
                {"op": "rename_entity", "entity": format!("$0@{tampa}"), "name": "Tampa 2"},
            ]}),
        )
        .unwrap();
        assert_eq!(placed["created"]["0"][0]["name"], "Ladrilho 2");
        assert_eq!(placed["created"]["0"][1]["name"], "Tampa 2");

        // Replaced in place; deleted once nothing uses it. The tool's scene stays out of the
        // asset commands. In folders its name is its file's: renaming renames the file.
        let replaced = call(
            "oxy_apply",
            json!({"scene": start, "commands": [
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Ladrilho"},
                {"op": "save_model", "entity": "$0", "replace": "Ladrilho que cai"},
            ]}),
        )
        .unwrap();
        assert_eq!(replaced["created"]["1"][0]["id"], model["id"]);
        // Its root kept the old root's name, and placements take a rotation and a scale.
        assert_eq!(
            replaced["notes"]["1"],
            json!([
                "A raiz do modelo continua com o nome \"Ladrilho 1\", a rotação [0°, 0°, 0°] e \
                 a escala [1, 1, 1] da raiz anterior"
            ])
        );
        let turned = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "place_model", "model": "Ladrilho que cai", "name": "Ladrilho 3",
                 "rotation": [0, 45, 0], "scale": [2, 2, 2]},
                {"op": "place_model", "model": "Ladrilho que cai"},
            ]}),
        )
        .unwrap();
        assert_eq!(turned["created"]["1"][0]["name"], "Ladrilho 1");
        let (saved, _) = persistence::open_project(&dir).unwrap();
        let root = |id: &Json| {
            saved
                .find_entity(id.as_str().unwrap(), "id")
                .unwrap()
                .1
                .transform
                .clone()
        };
        let third = root(&turned["created"]["0"][0]["id"]);
        assert!((third.rotation[1].to_degrees() - 45.).abs() < 1e-4);
        assert_eq!(third.scale, [2.; 3]);
        let fourth = root(&turned["created"]["1"][0]["id"]);
        assert_eq!((fourth.rotation, fourth.scale), ([0.; 3], [1.; 3]));
        let ids = [
            turned["created"]["0"][0]["id"].clone(),
            turned["created"]["1"][0]["id"].clone(),
        ];
        call(
            "oxy_apply",
            json!({"commands": [{"op": "delete_entities", "ids": ids}]}),
        )
        .unwrap();
        let renamed = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "rename_asset", "asset": "Ladrilho que cai", "name": "Ladrilho frágil"},
            ]}),
        )
        .unwrap();
        assert_eq!(
            renamed["moved"],
            json!([{"from": "Modelos/Ladrilho que cai.modelo.json",
                    "to": "Modelos/Ladrilho frágil.modelo.json"}])
        );
        assert!(dir.join("Modelos/Ladrilho frágil.modelo.json").is_file());
        assert!(!dir.join("Modelos/Ladrilho que cai.modelo.json").exists());
        assert!(!dir.join(journal::JOURNAL).exists());
        let renamed = model_entry(&call("oxy_project", json!({})).unwrap()).unwrap();
        assert_eq!(
            (
                &renamed["name"],
                &renamed["root"]["name"],
                &renamed["part_count"]
            ),
            (&json!("Ladrilho frágil"), &json!("Ladrilho 1"), &json!(1))
        );
        assert_eq!(renamed["id"], model["id"]);
        assert_eq!(renamed["used_by"].as_array().unwrap().len(), 2);
        let error = call(
            "oxy_apply",
            json!({"commands": [{"op": "delete_asset", "asset": "ladrilho frágil"}]}),
        )
        .unwrap_err();
        assert!(
            error.contains("Não é possível excluir o modelo Ladrilho frágil")
                && error.contains("Ladrilho 2: modelo"),
            "{error}"
        );
        let roots = [
            applied["created"]["3"][0]["id"].clone(),
            placed["created"]["0"][0]["id"].clone(),
        ];
        let deleted = call(
            "oxy_apply",
            json!({"scene": start, "commands": [
                {"op": "delete_entities", "ids": roots},
                {"op": "delete_asset", "asset": "Ladrilho frágil", "kind": "Model"},
            ]}),
        )
        .unwrap();
        assert_eq!(
            deleted["trashed"],
            json!(["Modelos/Ladrilho frágil.modelo.json"])
        );
        assert!(!dir.join("Modelos/Ladrilho frágil.modelo.json").exists());
        assert!(model_entry(&call("oxy_project", json!({})).unwrap()).is_none());

        // Shared data gets a copy per lane, and disconnect takes links like connect.
        let logic = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Contador"},
                {"op": "add_node", "entity": "$0", "operation": "attribute.get",
                 "params": {"attribute": "Etapa"}},
                {"op": "add_node", "entity": "$0", "operation": "event.scene_start"},
                {"op": "add_node", "entity": "$0", "operation": "debug.message",
                 "links": [["$2", "exec", "exec"], ["$1", "value", "value"]]},
                {"op": "add_node", "entity": "$0", "operation": "event.click"},
                {"op": "add_node", "entity": "$0", "operation": "debug.message",
                 "links": [["$4", "exec", "exec"], ["$1", "value", "value"]]},
                {"op": "arrange_logic", "entity": "$0", "split_shared_data": true},
                {"op": "disconnect", "entity": "$0", "links": [
                    ["$2", "exec", "$3", "exec"], ["$4", "exec", "$5", "exec"]]},
            ]}),
        )
        .unwrap();
        assert_eq!(logic["created"]["6"][0]["name"], "attribute.get");
        let counter = logic["created"]["0"][0]["id"].as_str().unwrap().to_owned();
        let graph = call(
            "oxy_entity",
            json!({"id": counter, "graph": "full", "fields": ["graph"]}),
        )
        .unwrap();
        assert_eq!(graph["graph"]["nodes"].as_array().unwrap().len(), 6);
        let edges = graph["graph"]["edges"].as_array().unwrap();
        let sources: HashSet<&str> = edges
            .iter()
            .map(|e| e["from_node"].as_str().unwrap())
            .collect();
        assert_eq!((edges.len(), sources.len()), (2, 2), "{graph}");

        for text in [
            "save_model {entity, name?, replace?, folder?}",
            "rename_asset {asset, name, kind?}",
            "delete_asset {asset, kind?, detach?}",
            "create_folder {path}; rename_folder {folder, name}; move {items, to, kind?}",
            "disconnect takes the same two forms",
            "split_shared_data: true",
            "names it and suggests split_shared_data",
            "two of one kind: by path or ID",
            "wires arrange_logic left running across the logic",
            "a part ID from oxy_project {model}",
        ] {
            assert!(APPLY_DESCRIPTION.contains(text), "{text}");
        }
        assert!(schema("oxy_project")["model"].is_object());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_reuse_objects_across_levels_and_author_moving_platforms() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-reuse-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Fases", SceneKind::ThreeD).unwrap();
        let start = project.start_scene.clone();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        // The tool's scene reaches every command but create_scene; for copy_entities it is the
        // scene copied from.
        let applied = call(
            "oxy_apply",
            json!({"scene": start, "commands": [
                {"op": "create_scene", "name": "Fase 2", "kind": "3d"},
                {"op": "create_entity", "kind": {"type": "preset", "preset": "platform",
                 "travel": [0.0, 0.0, -3.0], "period": 3.0}, "position": [0.0, 1.0, 0.0]},
                {"op": "set_transform", "entity": "$1", "position": [5.0, 1.0, 0.0]},
                {"op": "duplicate_entities", "ids": ["$1"], "offset": [0.0, 0.0, -8.0],
                 "count": 2},
                {"op": "copy_entities", "ids": ["$3.1"], "to_scene": "$0"},
                {"op": "create_entity", "kind": {"type": "preset", "preset": "first_person"}},
                {"op": "apply_movement_profile", "entity": "$5", "profile": "parkour"},
                // The preset's camera sits beside the player: a group takes both.
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Jogador padrão"},
                {"op": "set_parent", "ids": ["$5", "$5.2"], "parent": "$7"},
                {"op": "save_model", "entity": "$7"},
                {"op": "place_model", "scene": "$0", "model": "Jogador padrão",
                 "position": [0.0, 0.0, 4.0]},
                {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                 "name": "Porta"},
                {"op": "set_clip", "entity": "$11", "name": "Abrir", "duration": 1.0,
                 "tracks": [{"keyframes": [{"time": 0.0},
                                           {"time": 1.0, "rotation": [0.0, 80.0, 0.0]}]}]},
            ]}),
        )
        .unwrap();
        let created = &applied["created"];
        assert_eq!(created["3"].as_array().unwrap().len(), 2);
        assert_eq!(created["3"][1]["name"], "Plataforma móvel (cópia 2)");
        assert_eq!(created["9"][0]["name"], "Jogador padrão");
        assert_eq!(
            created["10"].as_array().unwrap().len(),
            10,
            "every piece of the rig"
        );
        assert_eq!(created["12"][0]["name"], "Abrir");
        let level = created["0"][0]["id"].as_str().unwrap().to_owned();
        let saved = persistence::load_project(&file).unwrap();
        let copy = saved
            .scene(&level)
            .unwrap()
            .entity(created["4"][0]["id"].as_str().unwrap())
            .unwrap();
        assert_eq!(copy.transform.position, [5., 1., -16.]);
        let keys: Vec<[f32; 3]> = copy.clips[0].tracks[0]
            .keyframes
            .iter()
            .map(|k| k.transform.position)
            .collect();
        assert_eq!(keys, [[5., 1., -16.], [5., 1., -19.], [5., 1., -16.]]);
        let level = saved.scene(&level).unwrap();
        let placed: Vec<&Entity> = created["10"]
            .as_array()
            .unwrap()
            .iter()
            .map(|piece| level.entity(piece["id"].as_str().unwrap()).unwrap())
            .collect();
        assert_eq!(placed[0].transform.position, [0., 0., 4.]);
        let player = placed.iter().find(|e| e.character3d.is_some()).unwrap();
        assert_eq!(player.character3d.as_ref().unwrap().air_acceleration, 20.);
        let camera = placed.iter().find(|e| e.camera_rig.is_some()).unwrap();
        assert_eq!(
            camera.camera_rig.as_ref().unwrap().target.as_ref(),
            Some(&player.id),
            "the placed camera follows the placed player"
        );

        // The catalog says what presets make and what profiles write.
        let catalog = call("oxy_catalog", json!({})).unwrap();
        assert_eq!(catalog["presets"][2]["id"], "platform");
        assert!(catalog["presets"][0]["creates"].is_array());
        assert_eq!(catalog["movement_profiles"][1]["id"], "parkour");
        for text in [
            "copy_entities",
            "save_model",
            "place_model",
            "set_clip",
            "delete_clip",
            "move_tracks",
            "apply_movement_profile",
            "count?",
            "camera?: create|reuse|none",
        ] {
            assert!(APPLY_DESCRIPTION.contains(text), "{text}");
        }
        assert!(CATALOG_DESCRIPTION.contains("movement_profiles"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn screenshot_views_are_parsed_before_the_run() {
        let parse = |view: &str, args: Json| Shot::parse(view, &args);
        assert_eq!(parse("game", json!({})), Ok(Shot::Game));
        assert_eq!(
            parse("free", json!({"eye": [1, 2, 3], "target": "$0", "fov": 40})),
            Ok(Shot::Free {
                eye: [1., 2., 3.],
                target: Aim::Object("$0".into()),
                fov: 40.,
            })
        );
        assert_eq!(
            parse("free", json!({"eye": [0, 5, 5], "target": [0, 0, 0]})),
            Ok(Shot::Free {
                eye: [0., 5., 5.],
                target: Aim::Point([0.; 3]),
                fov: 60.,
            })
        );
        assert_eq!(
            parse("top", json!({"ids": ["a", "b"]})),
            Ok(Shot::Top(vec!["a".into(), "b".into()]))
        );
        assert_eq!(parse("side", json!({})), Ok(Shot::Side(Vec::new())));
        for (view, args, expected) in [
            ("free", json!({"target": [0, 0, 0]}), "eye"),
            ("free", json!({"eye": [0, 1]}), "eye precisa"),
            ("free", json!({"eye": [0, 1, 2]}), "target"),
            (
                "free",
                json!({"eye": [0, 1, 2], "target": [1, 1, 1], "fov": "largo"}),
                "fov",
            ),
            ("top", json!({"ids": "a"}), "ids"),
            ("perto", json!({}), "Vista desconhecida"),
        ] {
            let error = parse(view, args).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn document_views_parse_their_framing_display_highlight_and_instants() {
        let parse = |view: &str, args: Json| Shot::parse(view, &args);
        assert_eq!(
            parse("ortho", json!({"direction": "left", "ids": ["Caneca"]})),
            Ok(Shot::Ortho {
                direction: CameraView::Left,
                ids: vec!["Caneca".into()],
                align: None,
            })
        );
        assert_eq!(
            parse("ortho", json!({})),
            Ok(Shot::Ortho {
                direction: CameraView::Front,
                ids: Vec::new(),
                align: None,
            })
        );
        assert_eq!(
            parse("ortho", json!({"ids": ["Pistola"], "align": "Pistola"})),
            Ok(Shot::Ortho {
                direction: CameraView::Front,
                ids: vec!["Pistola".into()],
                align: Some("Pistola".into()),
            })
        );
        assert_eq!(
            parse("orbit", json!({"yaw": 90, "pitch": -10.5})),
            Ok(Shot::Orbit {
                ids: Vec::new(),
                yaw: 90.,
                pitch: -10.5,
                fov: ORBIT_FOV,
            })
        );
        assert!(parse("orbit", json!({})).unwrap().is_modeling());
        assert!(!parse("top", json!({})).unwrap().is_modeling());
        for (view, args, expected) in [
            (
                "ortho",
                json!({"direction": "frente"}),
                "direction não conhece frente",
            ),
            ("ortho", json!({"direction": 3}), "direction precisa"),
            ("ortho", json!({"align": 3}), "align precisa ser o ID"),
            ("ortho", json!({"align": " "}), "align precisa ser o ID"),
            (
                "orbit",
                json!({"align": "Pistola"}),
                "align só vale em view=ortho",
            ),
            (
                "top",
                json!({"align": "Pistola"}),
                "align só vale em view=ortho",
            ),
            (
                "orbit",
                json!({"yaw": "muito"}),
                "yaw precisa ser um número",
            ),
            ("orbit", json!({"ids": "a"}), "ids"),
        ] {
            let error = parse(view, args).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
        // The orbit of the log held fov 7 at 10 without a word: now the answer says so, for
        // every value the camera holds to its range.
        let held = |view: &str, args: Json| parse(view, args).unwrap().held_values();
        assert_eq!(
            held("orbit", json!({"fov": 7})),
            ["fov 7 virou 10: a vista orbit aceita fov de 10 a 150 graus"]
        );
        assert_eq!(
            held("orbit", json!({"fov": 170, "pitch": -95})),
            [
                "fov 170 virou 150: a vista orbit aceita fov de 10 a 150 graus",
                "pitch -95 virou -89: a vista orbit aceita pitch de -89 a 89 graus"
            ]
        );
        assert_eq!(
            held(
                "free",
                json!({"eye": [0, 1, 2], "target": [0, 0, 0], "fov": 5.5})
            ),
            ["fov 5.5 virou 10: a vista free aceita fov de 10 a 150 graus"]
        );
        assert!(held("orbit", json!({"fov": 10, "pitch": 89})).is_empty());
        assert!(held("ortho", json!({})).is_empty());

        assert_eq!(display_arg(&json!({})), Ok(oxy_render::Display::default()));
        assert_eq!(
            display_arg(&json!({"display": "wireframe", "edges": true})),
            Ok(oxy_render::Display {
                mode: oxy_render::DisplayMode::Wireframe,
                edges: true,
            })
        );
        assert!(
            display_arg(&json!({"display": "liso"}))
                .unwrap_err()
                .contains("solid")
        );
        assert!(
            display_arg(&json!({"edges": "sim"}))
                .unwrap_err()
                .contains("edges")
        );
        // The Estúdio's stage behind solid and wireframe, made for their light edges; the
        // scene's own behind textured, as the game shows it.
        let backdrop = |args: Json| backdrop_arg(&args, display_arg(&args).unwrap());
        assert_eq!(backdrop(json!({})), Ok(Backdrop::Scene));
        assert_eq!(backdrop(json!({"display": "solid"})), Ok(Backdrop::Neutral));
        assert_eq!(
            backdrop(json!({"display": "wireframe"})),
            Ok(Backdrop::Neutral)
        );
        assert_eq!(
            backdrop(json!({"display": "solid", "backdrop": "scene"})),
            Ok(Backdrop::Scene)
        );
        assert_eq!(
            backdrop(json!({"backdrop": "neutral"})),
            Ok(Backdrop::Neutral)
        );
        assert!(
            backdrop(json!({"backdrop": "escuro"}))
                .unwrap_err()
                .contains("neutral, scene")
        );
        assert_eq!(refuse_backdrop(&json!({}), "game"), Ok(()));
        assert!(
            refuse_backdrop(&json!({"backdrop": "neutral"}), "game")
                .unwrap_err()
                .contains("view=game")
        );
        // Each instant's tile, left to right, then top to bottom.
        assert_eq!(
            tiles_text(&json!([0, 0.5, 1]), [2, 2]),
            json!([{"time": 0, "column": 0, "row": 0},
                   {"time": 0.5, "column": 1, "row": 0},
                   {"time": 1, "column": 0, "row": 1}])
        );

        assert_eq!(Poses::parse(&json!({})), Ok(None));
        assert_eq!(
            Poses::parse(&json!({"clip": "Andar", "time": 0.5})),
            Ok(Some(Poses {
                entity: None,
                clip: "Andar".into(),
                times: vec![0.5],
                tiled: false,
            }))
        );
        let listed = Poses::parse(&json!({"clip": "Andar", "entity": "Boneco", "times": [0, 1]}))
            .unwrap()
            .unwrap();
        assert_eq!(
            (listed.times.as_slice(), listed.tiled),
            (&[0., 1.][..], true)
        );
        assert!(
            Poses::parse(&json!({"clip": "Andar", "times": [0.5]}))
                .unwrap()
                .unwrap()
                .tiled
        );
        for (args, expected) in [
            (json!({"time": 1}), "pedem clip"),
            (json!({"clip": "Andar"}), "clip pede time"),
            (
                json!({"clip": "Andar", "time": 1, "times": [1]}),
                "não os dois",
            ),
            (json!({"clip": "Andar", "times": []}), "de 1 a 9"),
            (
                json!({"clip": "Andar", "times": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]}),
                "de 1 a 9",
            ),
            (json!({"clip": "Andar", "times": [-1]}), "-1"),
            (json!({"clip": "Andar", "times": "0"}), "lista de segundos"),
            (json!({"clip": 7, "time": 1}), "clip precisa"),
        ] {
            let error = Poses::parse(&args).unwrap_err();
            assert!(error.contains(expected), "{args}: {error}");
        }

        // The owner is found by name, or as the only object with that animation.
        let mut project = editing::blank_project("Poses", SceneKind::ThreeD).unwrap();
        let mut boneco = Entity::new("Boneco", None);
        boneco.clips.push(oxy_core::animation::Clip::new("Andar"));
        let mut outro = Entity::new("Outro", None);
        outro.clips.push(oxy_core::animation::Clip::new("Pular"));
        outro.clips.push(oxy_core::animation::Clip::new("andar"));
        project.scenes[0].entities.extend([boneco, outro]);
        let scene = &project.scenes[0];
        let poses = |entity: Option<&str>, clip: &str| Poses {
            entity: entity.map(str::to_owned),
            clip: clip.into(),
            times: vec![0.],
            tiled: false,
        };
        let (owner, clip) = poses(None, "Pular").find(scene, &[]).unwrap();
        assert_eq!(
            (owner.name.as_str(), clip.name.as_str()),
            ("Outro", "Pular")
        );
        let (owner, _) = poses(Some("boneco"), "ANDAR").find(scene, &[]).unwrap();
        assert_eq!(owner.name, "Boneco");
        let error = poses(None, "Andar").find(scene, &[]).unwrap_err();
        assert!(
            error.contains("Boneco, Outro") && error.contains("entity"),
            "{error}"
        );
        let error = poses(None, "Voar").find(scene, &[]).unwrap_err();
        assert!(error.contains("Nenhum objeto"), "{error}");
        let error = poses(Some("Boneco"), "Pular").find(scene, &[]).unwrap_err();
        assert!(error.contains("Boneco não tem a animação Pular"), "{error}");
    }

    /// times tiles 512 × 512 by default even for one instant; time, and no clip, take the
    /// game's window. A grid past the largest capture is refused from the sizes alone.
    #[test]
    fn document_captures_size_their_tiles_and_refuse_a_grid_too_large_up_front() {
        let project = editing::blank_project("Tamanho", SceneKind::ThreeD).unwrap();
        let window = headless::game_view(&project);
        assert_ne!(window, TILE_SIZE);
        let poses = |args: Json| {
            let mut args = args;
            args["clip"] = json!("Andar");
            Poses::parse(&args).unwrap().unwrap()
        };
        let one_listed = poses(json!({"times": [0.5]}));
        let one_time = poses(json!({"time": 0.5}));
        let nine = poses(json!({"times": [0, 0, 0, 0, 0, 0, 0, 0, 0]}));
        assert_eq!(document_size([None; 2], None, &project), Ok(window));
        assert_eq!(
            document_size([None; 2], Some(&one_time), &project),
            Ok(window)
        );
        assert_eq!(
            document_size([None; 2], Some(&one_listed), &project),
            Ok(TILE_SIZE)
        );
        assert_eq!(
            document_size([Some(300), None], Some(&nine), &project),
            Ok([300, TILE_SIZE[1]])
        );
        // Nine instants of 4096 × 4096 would be 12288 on each side: no capture is made.
        let error = document_size([Some(4096), Some(4096)], Some(&nine), &project).unwrap_err();
        assert!(error.contains("12288") && error.contains("4096"), "{error}");
        assert_eq!(
            oxy_render::offscreen::check_grid(9, [1365, 1365]),
            Ok([3, 3])
        );
        // One image is no grid: its size is checked by the capture itself.
        assert_eq!(
            document_size([Some(4096), Some(4096)], Some(&one_listed), &project),
            Ok([4096, 4096])
        );
    }

    #[test]
    fn document_views_refuse_what_only_a_run_takes_before_any_capture() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-documento-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut project = editing::blank_project("Documento", SceneKind::ThreeD).unwrap();
        project.scenes[0]
            .entities
            .push(Entity::new("Caneca", Some(Primitive::Cube)));
        persistence::save_project(&dir.join(persistence::PROJECT_FILE), &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut shot = |args: Json| on_files(&mut tools, &project_arg, "oxy_screenshot", args);
        for (args, expected) in [
            (
                json!({"view": "ortho", "seconds": 1}),
                "view=ortho mostra o documento",
            ),
            (
                json!({"view": "orbit", "inputs": []}),
                "inputs não vale aqui",
            ),
            (json!({"view": "ortho", "ui": false}), "ui não vale aqui"),
            (
                json!({"view": "top", "clip": "Andar", "time": 0}),
                "só valem em view=ortho",
            ),
            (
                json!({"view": "ortho", "clip": "Andar", "time": 0}),
                "Nenhum objeto",
            ),
            (
                json!({"view": "ortho", "highlight": {"select": {"mode": "face", "all": true}}}),
                "highlight precisa de entity",
            ),
            (
                json!({"view": "orbit", "highlight": {"entity": "Caneca",
                    "select": {"mode": "face", "ids": [900]}}}),
                "900",
            ),
            (
                json!({"view": "ortho", "setup": [{"op": "paint", "entity": "Caneca", "steps": []}]}),
                "Preparação (setup)",
            ),
            (
                json!({"view": "uv", "entity": "Caneca", "ids": ["Caneca"]}),
                "ids não vale aqui",
            ),
            (
                json!({"view": "uv", "entity": "Caneca", "display": "solid"}),
                "display não vale",
            ),
            (json!({"view": "uv"}), "precisa de entity"),
            (
                json!({"view": "game", "display": "transparente"}),
                "display não conhece",
            ),
            (
                json!({"view": "top", "backdrop": "neutral"}),
                "backdrop vale só em view=ortho ou orbit",
            ),
            (
                json!({"view": "uv", "entity": "Caneca", "backdrop": "scene"}),
                "backdrop não vale",
            ),
            (
                json!({"view": "ortho", "backdrop": "claro"}),
                "backdrop precisa ser",
            ),
        ] {
            let error = shot(args.clone()).unwrap_err();
            assert!(error.contains(expected), "{args}: {error}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// view=uv on files needs no GPU: the picture comes from the core, the same pixels every
    /// time, with the texture's saved pixels.
    #[test]
    fn uv_view_on_files_draws_the_sheet_of_the_core() {
        use oxy_core::painting::{PaintImage, uv_sheet};
        let dir = std::env::temp_dir().join(format!("oxy-mcp-folha-{}", new_id()));
        std::fs::create_dir_all(dir.join("Imagens")).unwrap();
        let mut skin = PaintImage::new(32, 32, [30, 90, 160, 255]).unwrap();
        skin.set_pixel(5, 5, [255, 255, 255, 255]);
        std::fs::write(dir.join("Imagens/Pele.png"), skin.to_png().unwrap()).unwrap();
        let mut project = editing::blank_project("Folha", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        let texture = new_id();
        project.assets.push(Asset {
            id: texture.clone(),
            name: "Pele".into(),
            path: "Imagens/Pele.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        let mut mug = Entity::new("Caneca", Some(Primitive::Cube));
        mug.material.texture = Some(texture);
        let mesh = oxy_core::studio::mesh::source(&mug).unwrap();
        let face = mesh.data().faces[3].id;
        project.scenes[0].entities.push(mug);
        persistence::save_project(&dir.join(persistence::PROJECT_FILE), &project).unwrap();
        let mut tools = Tools::default();
        let args = json!({"project": dir.display().to_string(), "view": "uv", "entity": "Caneca",
                          "highlight": {"select": {"mode": "face", "ids": [face]}}, "scale": 8});
        let first = tools.call("oxy_screenshot", &args).unwrap();
        let again = tools.call("oxy_screenshot", &args).unwrap();
        assert_eq!(first.image, again.image, "the same pixels every time");
        let text: Json = serde_json::from_str(&first.text).unwrap();
        assert_eq!(text["view"], "uv");
        assert_eq!(text["size"], json!([32, 32]));
        assert_eq!(
            (text["width"].clone(), text["height"].clone()),
            (json!(256), json!(256))
        );
        assert_eq!(text["scale"], 8.0);
        assert_eq!(text["texture"]["name"], "Pele");
        assert_eq!(text["highlighted"], 1);
        assert_eq!(
            (text["overlaps"].clone(), text["overlapping_faces"].clone()),
            (json!(0), json!(0))
        );
        assert!(
            text.get("png_base64").is_none(),
            "the image goes as the image"
        );
        let png = encoding::decode_base64(first.image.as_deref().unwrap()).unwrap();
        let drawn = PaintImage::from_png(&png).unwrap();
        let direct = uv_sheet::draw(
            &mesh,
            Some(&skin),
            &uv_sheet::SheetOptions {
                scale: Some(8),
                highlight: vec![face],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(drawn, direct.image);
        let hash = random::hash(&[&drawn.pixels]);
        assert_eq!(hash, random::hash(&[&direct.image.pixels]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A run view draws with the images its setup left: an atlas grown for the new faces of a
    /// painted piece has no file yet, and only its pixels show the piece painted.
    #[test]
    fn run_views_draw_the_textures_their_setup_made() {
        use oxy_core::painting::PaintImage;
        let setup = json!([{"op": "mesh_edit", "entity": "Caneca",
            "select": {"mode": "face", "where": {"normal": [0, 1, 0]}},
            "edit": {"type": "inset", "size": 70, "depth": 0.2}, "grow_texture": true}]);
        let request = Tools::simulation_request(&json!({"setup": setup}), 0.1).unwrap();
        // The side on which the walls fit only twice as large: the setup grows the atlas.
        let mut grown = None;
        for side in [16, 32, 64, 128, 256, 512] {
            let dir = std::env::temp_dir().join(format!("oxy-mcp-atlas-{}", new_id()));
            std::fs::create_dir_all(dir.join("Imagens")).unwrap();
            let skin = PaintImage::new(side, side, [30, 90, 160, 255]).unwrap();
            std::fs::write(dir.join("Imagens/Pele.png"), skin.to_png().unwrap()).unwrap();
            let mut project = editing::blank_project("Atlas", SceneKind::ThreeD).unwrap();
            project.layout = Layout::Tree;
            let texture = new_id();
            project.assets.push(Asset {
                id: texture.clone(),
                name: "Pele".into(),
                path: "Imagens/Pele.png".into(),
                kind: AssetKind::Texture,
                model: None,
            });
            let mut mug = Entity::new("Caneca", Some(Primitive::Cube));
            mug.material.texture = Some(texture.clone());
            project.scenes[0].entities.push(mug);
            let run = run_for_capture(&project, Some(&dir), Vec::new(), &request);
            std::fs::remove_dir_all(&dir).unwrap();
            let Ok((_, runtime, images)) = run else {
                continue;
            };
            let mug = runtime
                .scene()
                .entities
                .iter()
                .find(|e| e.name == "Caneca")
                .unwrap();
            let used = mug.material.texture.clone().unwrap();
            if used != texture {
                grown = Some((runtime.project().clone(), images, used, side));
                break;
            }
        }
        let (project, images, used, side) = grown.expect("a side on which the atlas grows");
        assert_eq!(project.asset(&used).unwrap().name, "Pele — atlas ampliado");
        // What capture_gpu uploads: the grown atlas, twice the side, painted as the original.
        let uploaded: Vec<(&Id, &PaintImage)> = images.dirty_images().collect();
        assert_eq!(uploaded.len(), 1);
        assert_eq!(uploaded[0].0, &used);
        assert_eq!(
            (uploaded[0].1.width, uploaded[0].1.height),
            (side * 2, side * 2)
        );
        assert_eq!(uploaded[0].1.pixel(0, 0), [30, 90, 160, 255]);
        // The pixels a live document brings are drawn too.
        let live = vec![(
            "t-ao-vivo".to_owned(),
            PaintImage::new(2, 2, [1, 2, 3, 255]).unwrap(),
        )];
        let blank = editing::blank_project("Vazio", SceneKind::ThreeD).unwrap();
        let plain = Tools::simulation_request(&json!({}), 0.1).unwrap();
        let (_, _, images) = run_for_capture(&blank, None, live, &plain).unwrap();
        let uploaded: Vec<&Id> = images.dirty_images().map(|(id, _)| id).collect();
        assert_eq!(uploaded, ["t-ao-vivo"]);
    }

    /// What a live document brings along for the captures: the unsaved pixels the scene shows,
    /// within the cap, back as images the renderer takes; the rest named and warned about.
    #[test]
    fn live_documents_carry_the_unsaved_pixels_their_captures_draw() {
        use oxy_core::{painting::PaintImage, studio::shot};
        let mut project = editing::blank_project("Ao vivo", SceneKind::ThreeD).unwrap();
        let texture = |name: &str| Asset {
            id: format!("t-{name}"),
            name: name.into(),
            path: format!("{name}.png"),
            kind: AssetKind::Texture,
            model: None,
        };
        project.assets.extend([
            texture("Pele"),
            texture("Chao"),
            texture("Outra"),
            texture("Grande"),
            texture("Placa"),
        ]);
        // An interface image draws its saved file: its unsaved pixels are not carried.
        let mut sign = Entity::new("Placa", None);
        sign.ui = Some(oxy_core::document::UiElement {
            kind: oxy_core::document::UiKind::Image,
            texture: Some("t-Placa".into()),
            ..Default::default()
        });
        project.scenes[0].entities.push(sign);
        for (name, id) in [
            ("Caneca", "t-Pele"),
            ("Piso", "t-Chao"),
            ("Muro", "t-Grande"),
        ] {
            let mut piece = Entity::new(name, Some(Primitive::Cube));
            piece.material.texture = Some(id.into());
            project.scenes[0].entities.push(piece);
        }
        let mut images = TextureCache::default();
        images.configure(Path::new("."), &project);
        images.insert(
            "t-Pele".into(),
            PaintImage::new(4, 2, [200, 10, 10, 255]).unwrap(),
        );
        // Painted but saved: the files have it.
        images.insert("t-Chao".into(), PaintImage::new(4, 4, [0; 4]).unwrap());
        images.mark_saved();
        images.insert(
            "t-Pele".into(),
            PaintImage::new(4, 2, [200, 10, 10, 255]).unwrap(),
        );
        // Not shown by the scene.
        images.insert("t-Outra".into(), PaintImage::new(2, 2, [1; 4]).unwrap());
        images.insert("t-Placa".into(), PaintImage::new(2, 2, [2; 4]).unwrap());
        let answer = shot::textures_json(&project, &images, None).unwrap();
        let live = LiveTextures::read(&answer).unwrap();
        assert_eq!(live.textures.len(), 1, "{answer}");
        assert_eq!(live.textures[0].0, "t-Pele");
        assert_eq!(live.textures[0].1.pixel(3, 1), [200, 10, 10, 255]);
        assert!(live.omitted.is_empty());
        // The captures upload what the cache holds and has not saved: these pixels.
        let mut drawn = TextureCache::default();
        for (id, image) in live.textures {
            drawn.insert(id, image);
        }
        let uploaded: Vec<&Id> = drawn.dirty_images().map(|(id, _)| id).collect();
        assert_eq!(uploaded, ["t-Pele"]);
        // Past the cap, the textures left out are named, not sent.
        let side = 3000;
        images.insert(
            "t-Grande".into(),
            PaintImage::new(side, side, [9; 4]).unwrap(),
        );
        images.insert(
            "t-Pele".into(),
            PaintImage::new(side, side, [8; 4]).unwrap(),
        );
        // Nor counted toward the cap, whatever its size.
        images.insert(
            "t-Placa".into(),
            PaintImage::new(side, side, [7; 4]).unwrap(),
        );
        let (kept, omitted) = shot::dirty_textures(&project, &images, &project.scenes[0]);
        assert_eq!(
            kept.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
            ["t-Grande"]
        );
        assert_eq!(omitted, ["Pele"]);
        let mut text = json!({"warnings": ["outro aviso"]});
        LiveTextures {
            textures: Vec::new(),
            omitted,
        }
        .tell(&mut text);
        assert_eq!(text["textures_omitted"], json!(["Pele"]));
        let warning = text["warnings"][1].as_str().unwrap();
        assert!(
            warning.contains("Pele") && warning.contains("64 MiB"),
            "{warning}"
        );
        // An editor of an older OXY sends the document alone: no textures, no error.
        assert!(LiveTextures::read(&json!({})).unwrap().textures.is_empty());
        let bad = json!({"textures": {"t-Pele": {"width": 4, "height": 4, "png_base64":
            encoding::base64(&PaintImage::new(2, 2, [0; 4]).unwrap().to_png().unwrap())}}});
        assert!(LiveTextures::read(&bad).is_err());
    }

    #[test]
    fn screenshot_targets_and_framing_find_objects_created_by_setup() {
        let mut project = editing::blank_project("Vistas", SceneKind::ThreeD).unwrap();
        let start = project.start_scene.clone();
        let setup = command::parse(&json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
             "name": "Alvo", "position": [4.0, 1.0, -6.0]},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Grupo",
             "position": [-3.0, 2.0, 0.0]},
        ]))
        .unwrap();
        let applied = command::apply(&mut project, &start, &setup).unwrap();
        let runtime = Runtime::new(&project, &start).unwrap();
        let free = |target: Aim| {
            Shot::Free {
                eye: [0., 5., 5.],
                target,
                fov: 60.,
            }
            .resolve(runtime.scene(), &applied, glam::Quat::IDENTITY)
        };
        let ShotView::Free { target, .. } = free(Aim::Object("$0".into())).unwrap() else {
            panic!("free view expected");
        };
        assert!(target.abs_diff_eq(Vec3::new(4., 1., -6.), 1e-4), "{target}");
        let ShotView::Free { target, .. } = free(Aim::Object("$1".into())).unwrap() else {
            panic!("free view expected");
        };
        assert!(
            target.abs_diff_eq(Vec3::new(-3., 2., 0.), 1e-4),
            "a group by its position"
        );
        assert!(
            free(Aim::Object("fantasma".into()))
                .unwrap_err()
                .contains("target: \"fantasma\" não é o ID nem o nome de um objeto da cena")
        );
        assert!(free(Aim::Object("$5".into())).unwrap_err().contains("$5"));
        // By name, as the other inputs.
        let ShotView::Free { target, .. } = free(Aim::Object("alvo".into())).unwrap() else {
            panic!("free view expected");
        };
        assert!(target.abs_diff_eq(Vec3::new(4., 1., -6.), 1e-4), "{target}");
        let ShotView::Top(named) = Shot::Top(vec!["Alvo".into()])
            .resolve(runtime.scene(), &applied, glam::Quat::IDENTITY)
            .unwrap()
        else {
            panic!("top view expected");
        };
        assert!(((named.min + named.max) * 0.5).abs_diff_eq(Vec3::new(4., 1., -6.), 1e-4));
        let ShotView::Top(bounds) = Shot::Top(vec!["$0".into()])
            .resolve(runtime.scene(), &applied, glam::Quat::IDENTITY)
            .unwrap()
        else {
            panic!("top view expected");
        };
        assert!(
            ((bounds.min + bounds.max) * 0.5).abs_diff_eq(Vec3::new(4., 1., -6.), 1e-4),
            "{bounds:?}"
        );
        assert!(
            Shot::Side(vec!["$1".into()])
                .resolve(runtime.scene(), &applied, glam::Quat::IDENTITY)
                .unwrap_err()
                .contains("forma"),
            "a group alone has nothing to frame"
        );
    }

    /// The pistol of the agent's log: a group turned 19.4° about Y, whose front view came out
    /// foreshortened by cos 19.4° and framed a metre wide around a piece of 0.2 m.
    #[test]
    fn ortho_follows_the_rotation_of_align_and_frames_the_piece_tightly() {
        let mut project = editing::blank_project("Pistola", SceneKind::ThreeD).unwrap();
        let start = project.start_scene.clone();
        let yaw = 19.4f32.to_radians();
        let mut pistol = Entity::new("Pistola", None);
        pistol.transform.position = [-1.2, 1.0, 1.5];
        pistol.transform.rotation = [0., yaw, 0.];
        let mut slide = Entity::new("Ferrolho", Some(Primitive::Cube));
        slide.parent = Some(pistol.id.clone());
        slide.dimensions = [0.195, 0.03, 0.028];
        let mut stand = Entity::new("Suporte", Some(Primitive::Cube));
        stand.transform.position = [-1.2, 0.5, 1.5];
        stand.dimensions = [0.22, 1., 0.16];
        project
            .scene_mut(&start)
            .unwrap()
            .entities
            .extend([pistol, slide, stand]);
        let applied: Vec<Applied> = Vec::new();
        let scene = project.scene(&start).unwrap();
        let shot = Shot::parse(
            "ortho",
            &json!({"direction": "front", "ids": ["Pistola"], "align": "pistola"}),
        )
        .unwrap();
        let Aligned { id, turn, warning } = shot.aligned(scene, &applied).unwrap().unwrap();
        assert_eq!(scene.entity(&id).unwrap().name, "Pistola");
        assert_eq!(warning, None, "a plain rotation is no mirror");
        assert!(
            turn.abs_diff_eq(glam::Quat::from_rotation_y(yaw), 1e-5),
            "{turn}"
        );
        let view = shot.resolve(scene, &applied, turn).unwrap();
        let ShotView::Ortho { bounds, .. } = &view else {
            panic!("ortho view expected");
        };
        let side = bounds.max - bounds.min;
        assert!(
            side.abs_diff_eq(Vec3::new(0.195, 0.03, 0.028), 1e-5),
            "the piece's own size along its axes: {side}"
        );
        let size = [1024, 640];
        let camera = view.camera(scene, None, size).unwrap();
        assert!(camera.forward().abs_diff_eq(turn * Vec3::NEG_Z, 1e-5));
        let shown = camera_text(&camera, size);
        let width = shown["width"].as_f64().unwrap();
        assert!(
            (width - 0.195 * f64::from(oxy_render::offscreen::ORTHO_MARGIN)).abs() < 1e-3,
            "a metre wide before: {shown}"
        );
        // Without align, the same capture keeps the scene's axes.
        let square = Shot::parse("ortho", &json!({"ids": ["Pistola"]})).unwrap();
        assert_eq!(square.aligned(scene, &applied).unwrap(), None);
        let ShotView::Ortho { turn, .. } = square
            .resolve(scene, &applied, glam::Quat::IDENTITY)
            .unwrap()
        else {
            panic!("ortho view expected");
        };
        assert_eq!(turn, glam::Quat::IDENTITY);
        let missing = Shot::parse("ortho", &json!({"align": "Fantasma"})).unwrap();
        let error = missing.aligned(scene, &applied).unwrap_err();
        assert!(error.contains("align"), "{error}");
    }

    /// A left grip made as a mirror copy of the right one: glam keeps its rotation without the
    /// mirror, so the view's right is the scene's +X while the grip's own +X runs left, and the
    /// answer says so.
    #[test]
    fn ortho_align_warns_that_a_mirrored_object_runs_the_other_way() {
        let mut project = editing::blank_project("Espelho", SceneKind::ThreeD).unwrap();
        let start = project.start_scene.clone();
        let mut grip = Entity::new("Empunhadura E", Some(Primitive::Cube));
        grip.transform.scale = [-1., 1., 1.];
        project.scene_mut(&start).unwrap().entities.push(grip);
        let scene = project.scene(&start).unwrap();
        let shot = Shot::parse(
            "ortho",
            &json!({"ids": ["Empunhadura E"], "align": "Empunhadura E"}),
        )
        .unwrap();
        let aligned = shot.aligned(scene, &[]).unwrap().unwrap();
        let warning = aligned.warning.expect("a mirror warns");
        assert!(
            warning.contains("Empunhadura E está espelhado") && warning.contains("à esquerda"),
            "{warning}"
        );
        assert!(
            !warning.contains(&aligned.id.to_string()),
            "no IDs: {warning}"
        );
        // The view keeps the scene's axes: right is the scene's +X, where the grip's -X points.
        let view = shot.resolve(scene, &[], aligned.turn).unwrap();
        let camera = view.camera(scene, None, [640, 640]).unwrap();
        assert!(
            camera.right().abs_diff_eq(Vec3::X, 1e-5),
            "{}",
            camera.right()
        );
    }

    /// 2D scenes never turn their view: align is refused by the scene kind, also for an object
    /// with no rotation, which would otherwise pass as if it had done something.
    #[test]
    fn ortho_align_is_refused_in_2d_scenes_whatever_the_rotation() {
        let mut project = editing::blank_project("Plano", SceneKind::TwoD).unwrap();
        let start = project.start_scene.clone();
        let mut turned = Entity::new("Girado", Some(Primitive::Cube));
        turned.transform.rotation = [0., 0., 0.3];
        let still = Entity::new("Fundo", Some(Primitive::Cube));
        project
            .scene_mut(&start)
            .unwrap()
            .entities
            .extend([turned, still]);
        let scene = project.scene(&start).unwrap();
        for name in ["Fundo", "Girado", "Fantasma"] {
            let shot = Shot::parse("ortho", &json!({"align": name})).unwrap();
            let error = shot.aligned(scene, &[]).unwrap_err();
            assert!(
                error.contains("Cenas 2D") && error.contains("align"),
                "{name}: {error}"
            );
        }
    }

    #[test]
    fn simulate_reports_the_interface_in_the_view_size_asked() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-ui-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Interface", SceneKind::ThreeD).unwrap();
        let mut timer = Entity::new("Cronômetro", None);
        timer.attributes.insert("tempo".into(), Value::Number(3.));
        timer.ui = Some(UiElement {
            text: "Tempo: {value}".into(),
            anchor: UiAnchor::BottomRight,
            binding_attribute: "tempo".into(),
            text_align: oxy_core::document::UiTextAlign::Right,
            text_size: Some(24.),
            ..Default::default()
        });
        project.scenes[0].entities.push(timer);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let report = |extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg, "seconds": 0.1});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            Tools::default()
                .call("oxy_simulate", &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        // By default, the window the exported game opens: the player's 1280 × 720.
        let default = report(json!({})).unwrap();
        assert_eq!(default["view_size"], json!([1280, 720]));
        assert_eq!(default["ui"][0]["text"], "Tempo: 3");
        assert_eq!(
            default["ui"][0]["rect"],
            json!([1076.0, 660.0, 180.0, 36.0])
        );
        assert_eq!(default["ui"][0]["text_size"], 24.0);
        assert_eq!(default["ui"][0]["text_align"], "Right");
        let small = report(json!({"width": 640, "height": 360})).unwrap();
        assert_eq!(small["view_size"], json!([640, 360]));
        assert_eq!(small["ui"][0]["rect"], json!([436.0, 300.0, 180.0, 36.0]));
        // A side left out is the window's; the window set_game_settings gives counts, setup's
        // too.
        let narrow = report(json!({"width": 640})).unwrap();
        assert_eq!(narrow["view_size"], json!([640, 720]));
        let setup = json!([{"op": "set_game_settings", "window": [800, 600]}]);
        let set = report(json!({"setup": setup})).unwrap();
        assert_eq!(set["view_size"], json!([800, 600]));
        assert_eq!(set["ui"][0]["rect"], json!([596.0, 540.0, 180.0, 36.0]));
        let tall = report(json!({"height": 900, "setup": setup})).unwrap();
        assert_eq!(tall["view_size"], json!([800, 900]));
        assert!(report(json!({"ui": false})).unwrap().get("ui").is_none());
        let error = report(json!({"width": 5})).unwrap_err();
        assert!(error.contains("16 e 4096"), "{error}");
        // A bad camera fails before anything runs.
        let error = Tools::default()
            .call(
                "oxy_screenshot",
                &json!({"project": project_arg, "view": "free", "eye": [0, 1, 2]}),
            )
            .unwrap_err();
        assert!(error.contains("target"), "{error}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn simulate_draws_from_the_seed_asked_and_echoes_it() {
        use oxy_core::graph::{Edge, Node};
        let mut project = editing::blank_project("Sorteio", SceneKind::TwoD).unwrap();
        let mut dice = Entity::new("Dado", None);
        dice.attributes.insert("valor".into(), Value::Number(0.));
        let start = Node::new("event.scene_start", [0.; 2]);
        let mut draw = Node::new("random.number", [0.; 2]);
        draw.params.insert("max".into(), Value::Number(1e6));
        draw.params
            .insert("mode".into(), Value::Text("integer".into()));
        let mut write = Node::new("attribute.set", [0.; 2]);
        write
            .params
            .insert("attribute".into(), Value::Text("valor".into()));
        let edge = |from: &Node, port: &str, to: &Node, input: &str| Edge {
            from_node: from.id.clone(),
            from_port: port.into(),
            to_node: to.id.clone(),
            to_port: input.into(),
        };
        dice.graph.edges = vec![
            edge(&start, "exec", &draw, "exec"),
            edge(&draw, "exec", &write, "exec"),
            edge(&draw, "value", &write, "value"),
        ];
        dice.graph.nodes = vec![start, draw, write];
        let id = dice.id.clone();
        project.scenes[0].entities.push(dice);
        // The arguments as the tool reads them, run on the project as it would be.
        let simulate = |extra: Json| -> Result<Json, String> {
            let mut args = json!({"ui": false, "watch": [{"id": id, "fields": ["attributes"]}]});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let request = Tools::simulation_request(&args, 0.1)?;
            let report = headless::simulate(&project, &request)?;
            // All but the steps' wall time, which varies from run to run.
            let mut report = serde_json::to_value(report).unwrap();
            assert!(report["step_ms"]["total"]["max"].is_number(), "{report}");
            report.as_object_mut().unwrap().remove("step_ms");
            Ok(report)
        };
        let drawn = |report: &Json| report["watched"][0]["samples"][0]["attributes"].clone();
        let default = simulate(json!({})).unwrap();
        assert_eq!(default["seed"], 0);
        assert_eq!(simulate(json!({"seed": null})).unwrap(), default);
        let seeded = simulate(json!({"seed": 7})).unwrap();
        assert_eq!(seeded["seed"], 7);
        assert_eq!(seeded, simulate(json!({"seed": 7})).unwrap());
        assert_ne!(drawn(&seeded), drawn(&default));
        // The state at the end: the same for the same seed, another for another draw.
        let hash = |report: &Json| report["state_hash"].as_str().unwrap().to_owned();
        assert!(
            hash(&default).len() == 16 && hash(&default).chars().all(|c| c.is_ascii_hexdigit())
        );
        assert_ne!(hash(&seeded), hash(&default));
        assert!(default.get("replay").is_none());
        let checked = simulate(json!({"seed": 7, "check_replay": true})).unwrap();
        assert_eq!(
            checked["replay"],
            json!({"identical": true, "steps": 6}),
            "{checked}"
        );
        assert_eq!(hash(&checked), hash(&seeded));
        let largest = simulate(json!({"seed": random::MAX_SEED})).unwrap();
        assert_eq!(largest["seed"], json!(9007199254740991_u64));
        for (bad, refusal) in [
            (json!(-1), "Semente (seed) inválida"),
            (json!(1.5), "Semente (seed) inválida"),
            (json!("7"), "Semente (seed) inválida"),
            (json!(9007199254740992_u64), "0 a 9007199254740991"),
        ] {
            let error = simulate(json!({"seed": bad})).unwrap_err();
            assert!(error.contains(refusal), "{bad}: {error}");
        }
    }

    #[test]
    fn simulate_reads_when_to_sample_and_names_who_quit() {
        let request = Tools::simulation_request(
            &json!({"samples": 4, "sample_every": 0.25, "samples_at": [0, 1.5]}),
            2.,
        )
        .unwrap();
        assert_eq!(
            (request.samples, request.sample_every, request.samples_at),
            (4, Some(0.25), vec![0., 1.5])
        );
        let plain =
            Tools::simulation_request(&json!({"sample_every": null, "samples_at": null}), 2.)
                .unwrap();
        assert!(plain.sample_every.is_none() && plain.samples_at.is_empty());
        for (args, refusal) in [
            (json!({"sample_every": "meio"}), "sample_every inválido"),
            (json!({"samples_at": 1.5}), "samples_at inválido"),
            (json!({"samples_at": ["1"]}), "samples_at inválido"),
        ] {
            let error = Tools::simulation_request(&args, 2.).unwrap_err();
            assert!(error.contains(refusal), "{args}: {error}");
        }

        // On files: a door that asks to quit half a second in, sampled every tenth of a second.
        let dir = std::env::temp_dir().join(format!("oxy-mcp-quit-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Saída", SceneKind::TwoD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let applied = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Porta"},
                {"op": "add_node", "entity": "$0", "operation": "event.scene_start"},
                {"op": "add_node", "entity": "$0", "operation": "control.wait",
                 "params": {"seconds": 0.5}},
                {"op": "add_node", "entity": "$0", "operation": "game.quit"},
                {"op": "connect", "entity": "$0", "from_node": "$1", "from_port": "exec",
                 "to_node": "$2", "to_port": "exec"},
                {"op": "connect", "entity": "$0", "from_node": "$2", "from_port": "exec",
                 "to_node": "$3", "to_port": "exec"},
            ]}),
        )
        .unwrap();
        let door = applied["created"]["0"][0]["id"].clone();
        let report = on_files(
            &mut tools,
            &project_arg,
            "oxy_simulate",
            json!({"seconds": 2, "watch": [door], "sample_every": 0.1}),
        )
        .unwrap();
        let stopped = &report["stopped_at"];
        assert_eq!(
            (&stopped["reason"], &stopped["object"], &stopped["detail"]),
            (
                &json!("quit"),
                &json!({"id": door, "name": "Porta"}),
                &json!("Porta pediu para sair do jogo (nó Sair do jogo)")
            ),
            "{report}"
        );
        let end = stopped["time"].as_f64().unwrap();
        let times: Vec<_> = report["watched"][0]["samples"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["time"].as_f64().unwrap())
            .collect();
        assert_eq!(times[..4], [0.1, 0.2, 0.3, 0.4], "{times:?}");
        assert_eq!(*times.last().unwrap(), end, "{times:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// `tool` on the project files in `project`, with `extra` arguments.
    fn on_files(tools: &mut Tools, project: &str, tool: &str, extra: Json) -> Result<Json, String> {
        let mut args = json!({"project": project});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        tools
            .call(tool, &args)
            .map(|output| serde_json::from_str(&output.text).unwrap())
    }

    #[test]
    fn files_move_folders_at_once_and_put_the_files_back_when_the_save_fails() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-arvore-{}", new_id()));
        let image = oxy_core::painting::PaintImage::new(2, 2, [200, 40, 40, 255])
            .unwrap()
            .to_png()
            .unwrap();
        std::fs::create_dir_all(dir.join("Imagens")).unwrap();
        std::fs::write(dir.join("Imagens/Pedra.png"), image).unwrap();
        let mut project = editing::blank_project("Pastas", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        let stone = new_id();
        project.assets.push(Asset {
            id: stone.clone(),
            name: "Pedra".into(),
            path: "Imagens/Pedra.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        let file = dir.join(persistence::PROJECT_FILE);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let moved = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [
                {"op": "create_folder", "path": "Pista"},
                {"op": "move", "items": ["Pedra"], "to": "Pista"},
            ]}),
        )
        .unwrap();
        assert_eq!(
            moved["moved"],
            json!([{"from": "Imagens/Pedra.png", "to": "Pista/Pedra.png"}])
        );
        assert!(dir.join("Pista/Pedra.png").is_file());
        // Saved: the project file has the new path, and the journal went.
        assert!(!dir.join(journal::JOURNAL).exists());
        let saved: Json = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved["assets"][0]["path"], "Pista/Pedra.png");
        let summary = on_files(&mut tools, &project_arg, "oxy_project", json!({})).unwrap();
        assert_eq!(summary["assets"][0]["path"], "Pista/Pedra.png");
        // A save that fails puts the files back where they were.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&file)
                .unwrap();
            let error = on_files(
                &mut tools,
                &project_arg,
                "oxy_apply",
                json!({"commands": [{"op": "move", "items": ["Pedra"], "to": "Imagens"}]}),
            )
            .unwrap_err();
            drop(held);
            assert!(
                error.contains("os arquivos voltaram para onde estavam"),
                "{error}"
            );
            assert!(dir.join("Pista/Pedra.png").is_file());
            assert!(!dir.join("Imagens/Pedra.png").exists());
            assert!(!dir.join(journal::JOURNAL).exists());
            let summary = on_files(&mut tools, &project_arg, "oxy_project", json!({})).unwrap();
            assert_eq!(summary["assets"][0]["path"], "Pista/Pedra.png");
            assert!(summary.get("open_warnings").is_none(), "{summary}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_an_unwrap_cuts_where_the_seams_say_and_oxy_studio_lists_them() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-desdobrar-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut project = editing::blank_project("Desdobrar", SceneKind::ThreeD).unwrap();
        let mut tube = Entity::new("Cano", Some(Primitive::Cylinder));
        tube.segments = 8;
        project.scenes[0].entities.push(tube);
        let file = dir.join(persistence::PROJECT_FILE);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        // A ring cut around the middle (edge 28 runs up the wall), then the unwrap with that
        // ring as its seams: two bands of wall and the two lids.
        let report = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [
                {"op": "texture", "entity": "Cano", "edit": {"type": "create",
                 "size": [256, 256], "color": "#9EA3A8"}},
                {"op": "mesh_edit", "entity": "Cano", "edit": {"type": "loop_cut", "edge": 28}},
                {"op": "uv_edit", "entity": "Cano",
                 "edit": {"type": "unwrap", "angle": 50, "seams": {"from": 1}}},
            ]}),
        )
        .unwrap();
        let told = report["notes"]["2"][0].as_str().unwrap();
        assert!(
            told.starts_with("O desdobrar deu 4 ilhas, a ")
                && told.ends_with(" pixels por unidade da peça"),
            "{report}"
        );
        let read = on_files(
            &mut tools,
            &project_arg,
            "oxy_studio",
            json!({"what": "uv", "entity": "Cano", "seams": true, "limit": 3}),
        )
        .unwrap();
        assert_eq!(read["islands_total"], 4, "{read}");
        assert_eq!(read["seams_total"], 26, "{read}");
        assert_eq!(read["total"], 26, "{read}");
        assert_eq!(read["next_offset"], 3, "{read}");
        assert_eq!(read["seams"].as_array().unwrap().len(), 3, "{read}");
        // The seams read go back as seams, and keep_seams gives the same: nothing moves.
        let all = on_files(
            &mut tools,
            &project_arg,
            "oxy_studio",
            json!({"what": "uv", "entity": "Cano", "seams": true, "limit": 100}),
        )
        .unwrap();
        let edges: Vec<Json> = all["seams"]
            .as_array()
            .unwrap()
            .iter()
            .map(|seam| seam["edge"].clone())
            .collect();
        for edit in [
            json!({"type": "unwrap", "angle": 50, "seams": {"mode": "edge", "ids": edges}}),
            json!({"type": "unwrap", "angle": 50, "keep_seams": true}),
        ] {
            let again = on_files(
                &mut tools,
                &project_arg,
                "oxy_apply",
                json!({"commands": [{"op": "uv_edit", "entity": "Cano", "edit": edit}]}),
            )
            .unwrap();
            assert_eq!(
                again["notes"]["0"].as_array().unwrap().last().unwrap(),
                "Nenhuma UV mudou",
                "{again}"
            );
        }
        // A refusal names the field.
        let refused = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [{"op": "uv_edit", "entity": "Cano",
                "edit": {"type": "unwrap", "angle": 200}}]}),
        )
        .unwrap_err();
        assert!(
            refused.contains("uv_edit unwrap: angle precisa ser um número de 0 a 180 graus"),
            "{refused}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_a_new_texture_goes_where_and_by_the_name_the_agent_says() {
        // The pistol's textures came out as "Pintura 512 · Ferrolho.png" at the root, and took
        // two batches more to rename and put away. An old project is organized first.
        use oxy_core::painting::PaintImage;
        let dir = std::env::temp_dir().join(format!("oxy-mcp-textura-nova-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut project = editing::blank_project("Pistola", SceneKind::ThreeD).unwrap();
        for name in ["Ferrolho", "Cano"] {
            project.scenes[0]
                .entities
                .push(Entity::new(name, Some(Primitive::Cube)));
        }
        let file = dir.join(persistence::PROJECT_FILE);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let report = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [
                {"op": "texture", "entity": "Ferrolho", "edit": {"type": "create",
                 "size": [16, 16], "color": "#2B3038", "name": "Pistola - ferrolho",
                 "folder": "Pistola"}},
                {"op": "uv_edit", "entity": "Ferrolho", "edit": {"type": "auto"}},
                {"op": "texture", "entity": "Cano", "edit": {"type": "create",
                 "size": [8, 8], "color": "#9EA3A8", "name": "Pistola - cano",
                 "folder": "Pistola"}},
            ]}),
        )
        .unwrap();
        assert!(report.get("converted").is_some(), "{report}");
        let (saved, _) = open_file(&file).unwrap();
        assert_eq!(saved.layout, Layout::Tree);
        for (index, name, side) in [("0", "Pistola - ferrolho", 16), ("2", "Pistola - cano", 8)] {
            assert_eq!(report["created"][index][0]["name"], name, "{report}");
            let id = report["created"][index][0]["id"].as_str().unwrap();
            let asset = saved.asset(id).unwrap();
            assert_eq!(asset.path, format!("Pistola/{name}.png"));
            let image = PaintImage::load(&dir.join(&asset.path)).unwrap();
            assert_eq!([image.width, image.height], [side, side]);
        }
        // The description and the catalog tell the fields.
        assert!(APPLY_DESCRIPTION.contains("color?: #RRGGBB(AA), name?, folder?"));
        let catalog = oxy_core::studio::catalog::section();
        assert_eq!(
            catalog["texture"]["create_fields"],
            json!(["size", "color", "name", "folder"])
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_paint_writes_the_png_keeps_the_old_one_and_makes_new_textures() {
        use oxy_core::painting::PaintImage;
        let dir = std::env::temp_dir().join(format!("oxy-mcp-pintura-{}", new_id()));
        std::fs::create_dir_all(dir.join("Imagens")).unwrap();
        let original = PaintImage::new(8, 8, [30, 90, 160, 255])
            .unwrap()
            .to_png()
            .unwrap();
        std::fs::write(dir.join("Imagens/Pele.png"), &original).unwrap();
        let mut project = editing::blank_project("Pintura", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        let skin = new_id();
        project.assets.push(Asset {
            id: skin.clone(),
            name: "Pele".into(),
            path: "Imagens/Pele.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        let mut mug = Entity::new("Caneca", Some(Primitive::Cube));
        mug.material.texture = Some(skin.clone());
        project.scenes[0].entities.push(mug);
        project.scenes[0]
            .entities
            .push(Entity::new("Caixa", Some(Primitive::Cube)));
        let file = dir.join(persistence::PROJECT_FILE);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let report = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [
                {"op": "paint", "entity": "Caneca", "steps": [
                    {"type": "pixels", "at": [[0, 0], [7, 7]], "color": "#FFFFFF"},
                    {"type": "line", "from": [0, 4], "to": [7, 4], "brush": {"radius": 0.5},
                     "color": "#FF0000"}]},
                {"op": "texture", "entity": "Caixa",
                 "edit": {"type": "create", "size": [16, 8], "color": "#00FF00"}},
            ]}),
        )
        .unwrap();
        // The PNG has the new pixels, and the old one is kept once for the session.
        assert_eq!(
            report["previous_textures"],
            json!([".oxy/agente/Imagens/Pele.png.bak"]),
            "{report}"
        );
        assert_eq!(
            std::fs::read(dir.join(".oxy/agente/Imagens/Pele.png.bak")).unwrap(),
            original
        );
        let painted = PaintImage::load(&dir.join("Imagens/Pele.png")).unwrap();
        assert_eq!(painted.pixel(0, 0), [255, 255, 255, 255]);
        assert_eq!(painted.pixel(7, 7), [255, 255, 255, 255]);
        assert_eq!(painted.pixel(3, 4), [255, 0, 0, 255]);
        assert_eq!(painted.pixel(3, 3), [30, 90, 160, 255]);
        // The new texture has its file, and the project saved shows it on Caixa.
        let made = report["created"]["1"][0]["id"].as_str().unwrap().to_owned();
        let (saved, _) = open_file(&file).unwrap();
        let asset = saved.asset(&made).unwrap().clone();
        let new = PaintImage::load(&dir.join(&asset.path)).unwrap();
        assert_eq!([new.width, new.height], [16, 8]);
        assert_eq!(new.pixel(5, 5), [0, 255, 0, 255]);
        let caixa = saved.scenes[0]
            .entities
            .iter()
            .find(|e| e.name == "Caixa")
            .unwrap();
        assert_eq!(caixa.material.texture.as_deref(), Some(made.as_str()));
        // A second paint keeps the first backup, of the PNG as it was before the session.
        let report = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [{"op": "paint", "texture": "Pele", "steps": [
                {"type": "fill", "at": [3, 3], "color": "#000000"}]}]}),
        )
        .unwrap();
        assert_eq!(
            report["previous_textures"],
            json!([".oxy/agente/Imagens/Pele.png.bak"]),
            "{report}"
        );
        assert_eq!(
            std::fs::read(dir.join(".oxy/agente/Imagens/Pele.png.bak")).unwrap(),
            original
        );
        let filled = PaintImage::load(&dir.join("Imagens/Pele.png")).unwrap();
        assert_eq!(filled.pixel(3, 3), [0, 0, 0, 255]);
        assert_eq!(filled.pixel(3, 4), [255, 0, 0, 255]);
        // A batch that fails writes nothing.
        let error = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [{"op": "paint", "texture": "Pele", "steps": [
                {"type": "pixels", "at": [[0, 0]], "color": "#123456"},
                {"type": "pixels", "at": [[9, 0]], "color": "#123456"}]}]}),
        )
        .unwrap_err();
        assert!(
            error.contains("o pixel [9, 0] fica fora da textura (8×8)"),
            "{error}"
        );
        assert_eq!(
            PaintImage::load(&dir.join("Imagens/Pele.png")).unwrap(),
            filled
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_shapes_gradients_and_copies_write_the_png_and_only_read_their_source() {
        use oxy_core::painting::PaintImage;
        let dir = std::env::temp_dir().join(format!("oxy-mcp-formas-{}", new_id()));
        std::fs::create_dir_all(dir.join("Imagens")).unwrap();
        let base = [30, 90, 160, 255];
        let skin_png = PaintImage::new(8, 8, base).unwrap().to_png().unwrap();
        std::fs::write(dir.join("Imagens/Pele.png"), &skin_png).unwrap();
        let mold_png = PaintImage::new(4, 4, [10, 20, 30, 255])
            .unwrap()
            .to_png()
            .unwrap();
        std::fs::write(dir.join("Imagens/Molde.png"), &mold_png).unwrap();
        let mut project = editing::blank_project("Formas", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        let skin = new_id();
        for (id, name) in [(skin.clone(), "Pele"), (new_id(), "Molde")] {
            project.assets.push(Asset {
                id,
                name: name.into(),
                path: format!("Imagens/{name}.png"),
                kind: AssetKind::Texture,
                model: None,
            });
        }
        let mut mug = Entity::new("Caneca", Some(Primitive::Cube));
        mug.material.texture = Some(skin);
        project.scenes[0].entities.push(mug);
        let file = dir.join(persistence::PROJECT_FILE);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let report = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [
                {"op": "paint", "entity": "Caneca", "steps": [
                    {"type": "rect", "from": [1, 1], "to": [0, 0], "color": "#FF0000"},
                    {"type": "copy", "from": {"min": [0, 0], "max": [1, 1]}, "to": [6, 5]},
                    {"type": "copy", "source": "Molde", "from": {"min": [0, 0], "max": [0, 0]},
                     "to": [4, 0]}]},
                {"op": "paint", "texture": "Pele", "within": {"min": [0, 7], "max": [7, 7]},
                 "steps": [{"type": "gradient", "direction": "right",
                            "colors": ["#000000", "#FFFFFF"]}]},
            ]}),
        )
        .unwrap();
        // Only the painted texture is written, and only its old PNG kept.
        assert_eq!(
            report["previous_textures"],
            json!([".oxy/agente/Imagens/Pele.png.bak"]),
            "{report}"
        );
        assert_eq!(
            std::fs::read(dir.join("Imagens/Molde.png")).unwrap(),
            mold_png
        );
        let painted = PaintImage::load(&dir.join("Imagens/Pele.png")).unwrap();
        for (at, color) in [
            ([0, 0], [255, 0, 0, 255]),
            ([1, 1], [255, 0, 0, 255]),
            ([6, 5], [255, 0, 0, 255]),
            ([7, 6], [255, 0, 0, 255]),
            ([4, 0], [10, 20, 30, 255]),
            ([0, 7], [0, 0, 0, 255]),
            ([7, 7], [255, 255, 255, 255]),
            ([3, 3], base),
            ([2, 0], base),
            ([3, 6], base),
        ] {
            assert_eq!(painted.pixel(at[0], at[1]), color, "{at:?}");
        }
        // A refusal names the step and the field, and writes nothing.
        let error = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [{"op": "paint", "texture": "Pele", "steps": [
                {"type": "rect", "from": [0, 0], "to": [8, 2], "color": "#123456"}]}]}),
        )
        .unwrap_err();
        assert!(
            error.contains(
                "Passo 0 (rect): to [8, 2] fica fora da textura (8×8): os pixels vão de [0, 0] \
                 a [7, 7]"
            ),
            "{error}"
        );
        assert_eq!(
            PaintImage::load(&dir.join("Imagens/Pele.png")).unwrap(),
            painted
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// What an agent that built a pistol through the MCP missed in the answers: the field of a
    /// value of the wrong type in a long batch, the edge that limits a rounding, what an
    /// automatic UV layout would need, and that a texture comes out tinted by the colour of the
    /// piece's material.
    #[test]
    fn files_refusals_name_the_field_the_edge_and_the_room_and_a_tint_is_warned() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-atritos-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut project = editing::blank_project("Atritos", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        let mut piece = Entity::new("Armação", Some(Primitive::Cube));
        piece.material.color = [0.45, 0.7, 0.8, 1.];
        project.scenes[0].entities.push(piece);
        let file = dir.join(persistence::PROJECT_FILE);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut apply = |commands: Json| {
            on_files(
                &mut tools,
                &project_arg,
                "oxy_apply",
                json!({ "commands": commands }),
            )
        };
        let error = apply(json!([
            {"op": "texture", "entity": "Armação", "edit": {"type": "create", "size": [64, 64]}},
            {"op": "paint", "entity": "Armação", "steps": [
                {"type": "stroke", "points": [[3.5, 2.25]], "brush": {"radius": 1}},
                {"type": "line", "from": [3.5, 2], "to": [9, 9], "brush": {"radius": 1}}]},
        ]))
        .unwrap_err();
        assert!(
            error.contains(
                "Comando 1 (paint, o 2º do lote) não reconhecido: tipo errado: recebeu o número \
                 `3.5`, esperava um número inteiro, 0 ou mais (em `steps[1].from[0]`)"
            ),
            "{error}"
        );
        let error = apply(json!([
            {"op": "mesh_edit", "entity": "Armação", "select": {"mode": "edge", "all": true},
             "edit": {"type": "bevel", "width": 0.5}},
        ]))
        .unwrap_err();
        assert!(
            error.contains("use no máximo 0,4499")
                && error.contains("Quem bloqueia é a aresta")
                && error.contains("que mede 1,0000 unidade(s) e é a mais curta junto dela"),
            "{error}"
        );
        let error = apply(json!([
            {"op": "uv_edit", "entity": "Armação", "edit": {"type": "auto", "density": 2000}},
        ]))
        .unwrap_err();
        assert!(
            error.contains(
                "Não há espaço livre na textura para essas faces a 2000 pixels por unidade: uma \
                 das 6 ilhas pede 2000 × 2000 pixels, mais que a textura de 512 × 512. Elas \
                 cabem a "
            ),
            "{error}"
        );
        // The texture by its name, as objects are; the warning names the piece, never by its
        // ID, in the prose and in the ready command.
        let shown = apply(json!([
            {"op": "texture", "entity": "Armação", "edit": {"type": "create", "size": [64, 64],
             "name": "Pistola - armação"}},
            {"op": "set_material", "entity": "Armação", "color": [0.45, 0.7, 0.8, 1]},
            {"op": "set_material", "entity": "Armação", "texture": "Pistola - armação"},
        ]))
        .unwrap();
        let warnings = shown["warnings"].to_string();
        assert!(
            warnings.contains(
                "Comando 2 (set_material, o 3º do lote): Armação mostra a textura Pistola - \
                 armação sob a cor"
            ) && warnings.contains("que a tinge")
                && warnings.contains(
                    "use set_material {\\\"entity\\\": \\\"Armação\\\", \\\"color\\\": [1, 1, 1, \
                     1]}"
                ),
            "{shown}"
        );
        let error = apply(json!([
            {"op": "set_material", "entity": "Armação", "texture": "Pistola - armacao"},
        ]))
        .unwrap_err();
        assert!(
            error.contains(
                "A textura \"Pistola - armacao\" não existe no projeto; texture aceita o nome, o \
                 caminho do arquivo ou o ID de uma textura."
            ) && error.contains("Pistola - armação"),
            "{error}"
        );
        let error = apply(json!([
            {"op": "mesh_edit", "entity": "Armação", "edit": {"type": "loop_cut", "edge": 4242}},
        ]))
        .unwrap_err();
        assert!(
            error.contains("A aresta 4242 não existe na malha de Armação"),
            "{error}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_studio_reads_are_exact_and_paged() {
        use oxy_core::{geometry::MeshData, painting::PaintImage, studio::mesh as studio_mesh};
        let dir = std::env::temp_dir().join(format!("oxy-mcp-leituras-{}", new_id()));
        std::fs::create_dir_all(dir.join("Imagens")).unwrap();
        let mut image = PaintImage::new(8, 4, [30, 90, 160, 255]).unwrap();
        image.set_pixel(3, 1, [255, 0, 0, 128]);
        std::fs::write(dir.join("Imagens/Pele.png"), image.to_png().unwrap()).unwrap();
        let mut project = editing::blank_project("Leituras", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        let skin = new_id();
        project.assets.push(Asset {
            id: skin.clone(),
            name: "Pele".into(),
            path: "Imagens/Pele.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        // A mesh whose numbers no rounding keeps: a third, a tenth, a value under 0.00001.
        let mut mug = Entity::new("Caneca", Some(Primitive::Cube));
        let mut data = studio_mesh::source(&mug).unwrap().data().clone();
        data.vertices[0].position = [0.1, 1. / 3., -4.371139e-8];
        data.faces[0].corners[0].uv = [0.123_456_79, 0.7];
        mug.mesh = Some(oxy_core::geometry::EditableMesh::new(data.clone()).unwrap());
        mug.primitive = None;
        mug.material.texture = Some(skin);
        mug.transform.position = [0.1, 0.2, 0.3];
        project.scenes[0].entities.push(mug);
        let file = dir.join(persistence::PROJECT_FILE);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let text = |tools: &mut Tools, extra: Json| {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools.call("oxy_studio", &args).map(|output| output.text)
        };
        let vertex = data.vertices[0].id;
        let read = text(
            &mut tools,
            json!({"what": "components", "entity": "Caneca",
                   "select": {"mode": "vertex", "ids": [vertex]}}),
        )
        .unwrap();
        assert!(
            read.contains(r#""position":[0.1,0.33333334,-4.371139e-8]"#),
            "{read}"
        );
        // oxy_entity rounds the same mesh; oxy_studio does not.
        let rounded = on_files(
            &mut tools,
            &project_arg,
            "oxy_entity",
            json!({"id": "Caneca", "geometry": "full"}),
        )
        .unwrap();
        assert_eq!(rounded["mesh"]["vertices"][0]["position"][1], 0.3333);
        // The stored mesh, page by page, reads back as it was saved.
        let mut whole = json!({"vertices": [], "edges": [], "faces": []});
        let mut offset = 0;
        loop {
            let page: Json = serde_json::from_str(
                &text(
                    &mut tools,
                    json!({"what": "components", "entity": "Caneca", "data": true,
                           "limit": 7, "offset": offset}),
                )
                .unwrap(),
            )
            .unwrap();
            for key in ["vertices", "edges", "faces"] {
                let items = page["data"][key].as_array().unwrap().clone();
                whole[key].as_array_mut().unwrap().extend(items);
            }
            whole["next_id"] = page["data"]["next_id"].clone();
            whole["shading"] = page["data"]["shading"].clone();
            match page["next_offset"].as_u64() {
                Some(next) => offset = next as usize,
                None => break,
            }
        }
        let back: MeshData = serde_json::from_value(whole).unwrap();
        assert_eq!(back, data);
        // The pixels come from the PNG on disk.
        let texture: Json = serde_json::from_str(
            &text(
                &mut tools,
                json!({"what": "texture", "entity": "Caneca", "at": [[3, 1], [0, 0]]}),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(texture["size"], json!([8, 4]));
        assert_eq!(
            texture["samples"],
            json!([{"at": [3, 1], "color": "#FF000080"}, {"at": [0, 0], "color": "#1E5AA0"}])
        );
        let uv = text(
            &mut tools,
            json!({"what": "uv", "entity": "Caneca",
                   "select": {"mode": "face", "ids": [data.faces[0].id]}}),
        )
        .unwrap();
        assert!(uv.contains(r#""uv":[0.12345679,0.7]"#), "{uv}");
        // Bad options are refused before the project is opened.
        let error = tools
            .call(
                "oxy_studio",
                &json!({"what": "mesh", "entity": "Caneca", "at": []}),
            )
            .unwrap_err();
        assert_eq!(error, "at só vale com what texture; what mesh não o usa");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The acceptance of package 6, on files and through tools.call only, as an agent would: a
    /// mug drawn on the lathe, a handle drawn as a plate and bevelled, the two joined, its UVs
    /// laid out with no overlap, a texture with a red stripe and a blue handle (checked by the
    /// colour each face shows) and a clip of two keys.
    #[test]
    fn acceptance_mug_on_files() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-caneca-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut project = editing::blank_project("Caneca", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        let file = dir.join(persistence::PROJECT_FILE);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| on_files(&mut tools, &project_arg, tool, extra);
        // The body turned around the vertical axis from a profile that starts on it (so the
        // bottom closes), and the handle: a C outline filled with thickness.
        let corners = |points: &[[f32; 2]]| -> Json {
            points
                .iter()
                .map(|at| json!({"at": at, "corner": true}))
                .collect()
        };
        let drawn = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "create_curve", "name": "Caneca", "plane": {"view": "front"},
                 "points": [[0, 0], [0.4, 0], [0.4, 0.45], [0.4, 0.55], [0.4, 1.0]],
                 "segments": 1, "shape": {"type": "lathe", "sides": 16}},
                {"op": "create_curve", "name": "Alça", "plane": {"view": "front"},
                 "closed": true, "segments": 1,
                 "points": corners(&[[0.38, 0.2], [0.7, 0.2], [0.7, 0.8], [0.38, 0.8],
                     [0.38, 0.7], [0.6, 0.7], [0.6, 0.3], [0.38, 0.3]]),
                 "shape": {"type": "plate", "thickness": 0.08}},
            ]}),
        )
        .unwrap();
        assert_eq!(drawn["created"]["0"][0]["name"], "Caneca", "{drawn}");
        assert_eq!(drawn["created"]["1"][0]["name"], "Alça", "{drawn}");
        let faces = |call: &mut dyn FnMut(&str, Json) -> Result<Json, String>, entity: &str| {
            call("oxy_studio", json!({"what": "mesh", "entity": entity})).unwrap()["counts"]
                ["faces"]
                .as_u64()
                .unwrap()
        };
        let body_faces = faces(&mut call, "Caneca");
        // 16 sides × 4 spans, the bottom span closing on the axis.
        assert_eq!(body_faces, 64);
        // The handle's outer corners: the edges across its thickness at x = 0.7.
        let vertices = call(
            "oxy_studio",
            json!({"what": "components", "entity": "Alça", "space": "world", "limit": 1000,
                   "select": {"mode": "vertex", "all": true}}),
        )
        .unwrap();
        let at: HashMap<u64, [f64; 3]> = vertices["vertices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                let p = &v["position"];
                (
                    v["id"].as_u64().unwrap(),
                    [0, 1, 2].map(|i| p[i].as_f64().unwrap()),
                )
            })
            .collect();
        let edges = call(
            "oxy_studio",
            json!({"what": "components", "entity": "Alça", "space": "world", "limit": 1000,
                   "select": {"mode": "edge", "all": true}}),
        )
        .unwrap();
        let outer: Vec<u64> = edges["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|edge| {
                let [a, b] = [0, 1].map(|i| at[&edge["vertices"][i].as_u64().unwrap()]);
                (a[0] - 0.7).abs() < 1e-4 && (b[0] - 0.7).abs() < 1e-4 && (a[2] - b[2]).abs() > 0.05
            })
            .map(|edge| edge["id"].as_u64().unwrap())
            .collect();
        assert_eq!(outer.len(), 2, "{edges}");
        let plate_faces = faces(&mut call, "Alça");
        let bevel = call(
            "oxy_apply",
            json!({"commands": [{"op": "mesh_edit", "entity": "Alça",
                "select": {"mode": "edge", "ids": outer},
                "edit": {"type": "bevel", "width": 0.03, "segments": 3}}]}),
        )
        .unwrap();
        // The bevel leaves its new faces selected, for {"from": 0}.
        assert_eq!(bevel["selections"]["0"]["mode"], "face", "{bevel}");
        let handle_faces = faces(&mut call, "Alça");
        assert!(handle_faces > plate_faces, "{plate_faces} {handle_faces}");
        // The handle as it was first drawn, a C of smooth arcs (3 segments a span): its outer
        // arc alone, and the whole outline of both caps, inner and outer arcs and the tips,
        // round by strips at 0.02 with 2 segments, with no step to tell.
        let smooth = |name: &str| {
            json!({"op": "create_curve", "name": name, "plane": {"view": "front"},
                   "closed": true, "segments": 3,
                   "points": [{"at": [0.37, 0.82], "corner": true}, [0.55, 0.80], [0.65, 0.62],
                       [0.65, 0.40], [0.55, 0.22], {"at": [0.37, 0.20], "corner": true},
                       {"at": [0.37, 0.32], "corner": true}, [0.50, 0.34], [0.54, 0.45],
                       [0.54, 0.57], [0.50, 0.68], {"at": [0.37, 0.70], "corner": true}],
                   "shape": {"type": "plate", "thickness": 0.1}})
        };
        call(
            "oxy_apply",
            json!({"commands": [smooth("Arco"), smooth("Asa")]}),
        )
        .unwrap();
        // The edges of a cap of `entity`'s outline (z = ±0.05), and whether each one is on the
        // outer arc: both ends farther than 0.24 from the centre of the C.
        let caps = |call: &mut dyn FnMut(&str, Json) -> Result<Json, String>, entity: &str| {
            let read = |what: &str, call: &mut dyn FnMut(&str, Json) -> Result<Json, String>| {
                call(
                    "oxy_studio",
                    json!({"what": "components", "entity": entity, "space": "world",
                           "limit": 1000, "select": {"mode": what, "all": true}}),
                )
                .unwrap()
            };
            let vertices = read("vertex", call);
            let at: HashMap<u64, [f64; 3]> = vertices["vertices"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| {
                    let p = &v["position"];
                    (
                        v["id"].as_u64().unwrap(),
                        [0, 1, 2].map(|i| p[i].as_f64().unwrap()),
                    )
                })
                .collect();
            let edges = read("edge", call);
            edges["edges"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|edge| {
                    let [a, b] = [0, 1].map(|i| at[&edge["vertices"][i].as_u64().unwrap()]);
                    let cap = (a[2] - b[2]).abs() < 1e-5 && (a[2].abs() - 0.05).abs() < 1e-5;
                    let r = |p: [f64; 3]| (p[0] - 0.37).hypot(p[1] - 0.51);
                    cap.then(|| {
                        (
                            edge["id"].as_u64().unwrap(),
                            a[2] > 0.,
                            r(a) > 0.24 && r(b) > 0.24,
                        )
                    })
                })
                .collect::<Vec<_>>()
        };
        let counts = |call: &mut dyn FnMut(&str, Json) -> Result<Json, String>, entity: &str| {
            let read = call("oxy_studio", json!({"what": "mesh", "entity": entity})).unwrap();
            ["vertices", "faces"].map(|what| read["counts"][what].as_u64().unwrap())
        };
        let arc: Vec<u64> = caps(&mut call, "Arco")
            .into_iter()
            .filter(|&(_, front, outer)| front && outer)
            .map(|(id, _, _)| id)
            .collect();
        assert_eq!(arc.len(), 15);
        let outline: Vec<u64> = caps(&mut call, "Asa")
            .into_iter()
            .map(|(id, _, _)| id)
            .collect();
        assert_eq!(outline.len(), 64);
        let before = [counts(&mut call, "Arco"), counts(&mut call, "Asa")];
        let rounded = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "mesh_edit", "entity": "Arco", "select": {"mode": "edge", "ids": arc},
                 "edit": {"type": "bevel", "width": 0.02, "segments": 2}},
                {"op": "mesh_edit", "entity": "Asa", "select": {"mode": "edge", "ids": outline},
                 "edit": {"type": "bevel", "width": 0.02, "segments": 2}}]}),
        )
        .unwrap();
        assert!(rounded.get("notes").is_none(), "{rounded}");
        // The arc: T on the tips, its samples welded, (15 + 1)·2 points and 15·2 strips; the
        // outline: a loop of 32 on each cap, 32·2 points and strips each.
        let after = [counts(&mut call, "Arco"), counts(&mut call, "Asa")];
        assert_eq!(after[0], [before[0][0] + 32, before[0][1] + 30]);
        assert_eq!(after[1], [before[1][0] + 128, before[1][1] + 128]);
        assert_eq!(
            rounded["selections"]["1"]["ids"].as_array().unwrap().len(),
            128,
            "{rounded}"
        );
        for entity in ["Arco", "Asa"] {
            let read = call("oxy_studio", json!({"what": "mesh", "entity": entity})).unwrap();
            assert_eq!(read["counts"]["folded_faces"], 0, "{read}");
        }
        let stripe = json!({"mode": "face", "where": {"space": "world",
            "box": {"min": [-0.5, 0.45, -0.5], "max": [0.42, 0.55, 0.5]}}});
        let handle = json!({"mode": "face", "where": {"space": "world",
            "box": {"min": [0.45, 0, -1], "max": [1, 1, 1]}}});
        let rest = json!({"mode": "face", "where": {"space": "world",
            "box": {"min": [-0.5, 0.6, -0.5], "max": [0.42, 1, 0.5]}}});
        let made = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "join_pieces", "ids": ["Caneca", "Alça"]},
                {"op": "uv_edit", "entity": "Caneca", "edit": {"type": "auto"}},
                {"op": "texture", "entity": "Caneca",
                 "edit": {"type": "create", "size": [256, 256], "color": "#EBE7DA"}},
                {"op": "paint", "entity": "Caneca", "steps": [
                    {"type": "fill_faces", "select": stripe, "color": "#C6523F"},
                    {"type": "fill_faces", "select": handle, "color": "#3F6FC6"}]},
                {"op": "set_clip", "entity": "Caneca", "name": "Balanço", "duration": 1,
                 "tracks": [{"keyframes": [{"time": 0, "rotation": [0, 0, 0]}]}]},
                {"op": "edit_keys", "entity": "Caneca", "clip": "Balanço",
                 "edit": {"type": "record", "target": "self", "time": 1,
                          "transform": {"rotation": [0, 0, 15]}}},
            ]}),
        )
        .unwrap();
        // The handle is now part of the body, and out of the scene.
        assert!(made["created"]["2"][0]["name"].is_string(), "{made}");
        let joined = faces(&mut call, "Caneca");
        assert_eq!(joined, body_faces + handle_faces);
        let tree = call("oxy_scene", json!({})).unwrap();
        let names: Vec<&str> = tree["objects"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|o| o["name"].as_str())
            .collect();
        assert!(!names.contains(&"Alça"), "{tree}");
        // Every face has its own room on the texture.
        let uv = call("oxy_studio", json!({"what": "uv", "entity": "Caneca"})).unwrap();
        assert_eq!(uv["size"], json!([256, 256]), "{uv}");
        assert_eq!(uv["overlapping_faces"], json!([]), "{uv}");
        assert_eq!(uv["overlaps"], json!([]), "{uv}");
        // The colour each face shows most, read from the PNG the batch wrote.
        let shown = |call: &mut dyn FnMut(&str, Json) -> Result<Json, String>, select: &Json| {
            let read = call(
                "oxy_studio",
                json!({"what": "texture", "entity": "Caneca", "faces": true,
                       "select": select, "limit": 1000}),
            )
            .unwrap();
            let items = read["faces"]["items"].as_array().unwrap().clone();
            assert!(!items.is_empty(), "{read}");
            items
                .iter()
                .map(|face| face["color"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let stripe_colors = shown(&mut call, &stripe);
        assert_eq!(stripe_colors.len(), 16);
        assert!(
            stripe_colors.iter().all(|c| c == "#C6523F"),
            "{stripe_colors:?}"
        );
        let handle_colors = shown(&mut call, &handle);
        assert!(
            handle_colors.iter().all(|c| c == "#3F6FC6"),
            "{handle_colors:?}"
        );
        let rest_colors = shown(&mut call, &rest);
        assert!(
            rest_colors.iter().all(|c| c == "#EBE7DA"),
            "{rest_colors:?}"
        );
        // Two keys, the pose between them halfway.
        let clip = call(
            "oxy_studio",
            json!({"what": "clip", "entity": "Caneca", "clip": "Balanço", "times": [0.5]}),
        )
        .unwrap();
        assert_eq!(clip["keys"]["total"], 2, "{clip}");
        let turned = clip["poses"][0]["pieces"][0]["rotation_degrees"][2]
            .as_f64()
            .unwrap();
        assert!((turned - 7.5).abs() < 1e-3, "{clip}");
        // The files hold it all: the mesh in the project, the paint in its PNG.
        let (saved, _) = open_file(&file).unwrap();
        let mug = saved.scenes[0]
            .entities
            .iter()
            .find(|e| e.name == "Caneca")
            .unwrap();
        assert_eq!(mug.mesh.as_ref().unwrap().data().faces.len() as u64, joined);
        let texture = saved.asset(mug.material.texture.as_ref().unwrap()).unwrap();
        let png = oxy_core::painting::PaintImage::load(&dir.join(&texture.path)).unwrap();
        assert_eq!([png.width, png.height], [256, 256]);
        assert_eq!(mug.clips.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Live, the editor writes oxy_studio's answer as JSON text and the server reads it back
    /// before writing it exactly: every f32 survives the trip as the shortest decimal it is.
    #[test]
    fn studio_answers_cross_the_editor_channel_exactly() {
        let mut state = 0x2545_f491_u32;
        let values: Vec<f32> = (0..20_000)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let value = f32::from_bits(state);
                if value.is_finite() {
                    value
                } else {
                    (state >> 8) as f32 / 3.
                }
            })
            .chain([0.1, 1. / 3., -4.371139e-8, 1e-30, 3.4e38, 7. / 60.])
            .collect();
        let answer = json!({"positions": values});
        let direct = Output::exact(answer.clone()).text;
        let carried: Json = serde_json::from_str(&answer.to_string()).unwrap();
        assert_eq!(Output::exact(carried).text, direct);
        let back: Json = serde_json::from_str(&direct).unwrap();
        let read: Vec<f32> = back["positions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap() as f32)
            .collect();
        assert_eq!(read, values);
    }

    #[test]
    fn files_convert_and_reshape_shapes_and_keep_the_pngs_a_save_paints_over() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-estudio-{}", new_id()));
        std::fs::create_dir_all(dir.join("Imagens")).unwrap();
        let original = oxy_core::painting::PaintImage::new(4, 4, [30, 90, 160, 255])
            .unwrap()
            .to_png()
            .unwrap();
        std::fs::write(dir.join("Imagens/Pele.png"), &original).unwrap();
        let mut project = editing::blank_project("Estúdio", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        let skin = new_id();
        project.assets.push(Asset {
            id: skin.clone(),
            name: "Pele".into(),
            path: "Imagens/Pele.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        let mut mug = Entity::new("Caneca", Some(Primitive::Cylinder));
        mug.material.texture = Some(skin.clone());
        project.scenes[0].entities.push(mug);
        project.scenes[0]
            .entities
            .push(Entity::new("Caixa", Some(Primitive::Cube)));
        let file = dir.join(persistence::PROJECT_FILE);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let report = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [
                {"op": "set_shape", "entity": "Caneca", "segments": 12},
                {"op": "convert_to_mesh", "entity": "Caixa"},
            ]}),
        )
        .unwrap();
        assert_eq!(
            report["notes"],
            json!({"0": ["A nova topologia de Caneca pode mudar onde a pintura aparece; os \
                          pixels do PNG ficaram como estavam"]})
        );
        // No pixel changed: no PNG was kept or written.
        assert!(report.get("previous_textures").is_none(), "{report}");
        assert!(!dir.join(".oxy/agente/Imagens/Pele.png.bak").exists());
        assert_eq!(
            std::fs::read(dir.join("Imagens/Pele.png")).unwrap(),
            original
        );
        let (saved, _) = open_file(&file).unwrap();
        let by_name = |name: &str| {
            saved.scenes[0]
                .entities
                .iter()
                .find(|e| e.name == name)
                .unwrap()
                .clone()
        };
        assert_eq!(by_name("Caneca").segments, 12);
        assert!(by_name("Caixa").mesh.is_some() && by_name("Caixa").primitive.is_none());
        // A save of painted pixels keeps the PNG it writes over first, once per session.
        let mut images = TextureCache::default();
        images.configure(&dir, &saved);
        images.ensure(&skin).unwrap();
        images
            .get_mut(&skin)
            .unwrap()
            .set_pixel(0, 0, [255, 255, 255, 255]);
        let copies = tools.keep_copies(&file, &saved, &images).unwrap();
        assert_eq!(copies.textures, [".oxy/agente/Imagens/Pele.png.bak"]);
        assert!(copies.models.is_empty());
        let mut project = saved.clone();
        let mut known = persistence::KnownFiles::default();
        save_on_files(&file, &mut project, &mut images, &mut known).unwrap();
        assert!(!images.has_dirty());
        assert_eq!(
            std::fs::read(dir.join(".oxy/agente/Imagens/Pele.png.bak")).unwrap(),
            original
        );
        let painted = oxy_core::painting::PaintImage::load(&dir.join("Imagens/Pele.png")).unwrap();
        assert_eq!(painted.pixel(0, 0), [255, 255, 255, 255]);
        assert_eq!(painted.pixel(1, 1), [30, 90, 160, 255]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_moving_a_module_rewrites_its_requires_and_puts_them_back_when_the_save_fails() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-require-{}", new_id()));
        std::fs::create_dir_all(dir.join("Pista")).unwrap();
        std::fs::write(dir.join("Pista/dados.luau"), "return { volta = 1 }\n").unwrap();
        let usa = "local dados = require(\"./dados\")\nreturn {}\n";
        std::fs::write(dir.join("Pista/usa.luau"), usa).unwrap();
        let mut project = editing::blank_project("Require", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        let file = dir.join(persistence::PROJECT_FILE);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let moved = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [
                {"op": "create_folder", "path": "Comum"},
                {"op": "move", "items": ["Pista/dados.luau"], "to": "Comum"},
            ]}),
        )
        .unwrap();
        assert_eq!(moved["rewritten"], json!(["Pista/usa.luau"]));
        assert!(APPLY_DESCRIPTION.contains("the answer adds rewritten"));
        let rewritten = "local dados = require(\"@project/Comum/dados\")\nreturn {}\n";
        assert_eq!(
            std::fs::read_to_string(dir.join("Pista/usa.luau")).unwrap(),
            rewritten
        );
        assert!(!dir.join(journal::JOURNAL).exists());
        // A save that fails puts the text back with the file.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&file)
                .unwrap();
            let error = on_files(
                &mut tools,
                &project_arg,
                "oxy_apply",
                json!({"commands": [
                    {"op": "move", "items": ["Comum/dados.luau"], "to": "Pista"},
                ]}),
            )
            .unwrap_err();
            drop(held);
            assert!(
                error.contains("os arquivos voltaram para onde estavam"),
                "{error}"
            );
            assert!(dir.join("Comum/dados.luau").is_file());
            assert_eq!(
                std::fs::read_to_string(dir.join("Pista/usa.luau")).unwrap(),
                rewritten
            );
            assert!(!dir.join(journal::JOURNAL).exists());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_read_and_organize_folders_with_their_scripts_models_and_imports() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-biblioteca-{}", new_id()));
        let sources = dir.with_extension("origem");
        std::fs::create_dir_all(dir.join("Pista")).unwrap();
        std::fs::create_dir_all(&sources).unwrap();
        std::fs::write(dir.join("Pista/Pulo.wav"), wav(800, 8000)).unwrap();
        std::fs::write(sources.join("vento.wav"), wav(800, 8000)).unwrap();
        std::fs::write(sources.join("pulo.wav"), wav(800, 8000)).unwrap();
        std::fs::write(dir.join("Pista/porta.luau"), "local M = {}\nreturn M\n").unwrap();
        let mut project = editing::blank_project("Biblioteca", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        project.assets.push(Asset {
            id: new_id(),
            name: "Pulo".into(),
            path: "Pista/Pulo.wav".into(),
            kind: AssetKind::Audio,
            model: None,
        });
        let mut door = Entity::new("Porta", Some(Primitive::Cube));
        door.scripts
            .push(script::ScriptRef::new("Pista/porta.luau"));
        project.scenes[0].entities.push(door);
        project.scenes[0]
            .entities
            .push(Entity::new("Torre", Some(Primitive::Cube)));
        let file = dir.join(persistence::PROJECT_FILE);
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| on_files(&mut tools, &project_arg, tool, extra);

        // The summary: layout, folders and scripts with who attaches them.
        let summary = call("oxy_project", json!({})).unwrap();
        assert_eq!(summary["layout"], "tree");
        assert_eq!(summary["folders"], json!([{"path": "Pista", "items": 2}]));
        assert_eq!(summary["scripts"][0]["path"], "Pista/porta.luau");
        assert_eq!(summary["scripts"][0]["used_by"][0]["name"], "Porta");
        let pista = call("oxy_project", json!({"folder": "pista"})).unwrap();
        assert_eq!(pista["folder"], "Pista");
        assert_eq!(pista["total"], 2);
        let scripts = call("oxy_project", json!({"folder": "Pista", "kind": "Script"})).unwrap();
        assert_eq!(scripts["items"][0]["name"], "porta");
        let error = call("oxy_project", json!({"kind": "Script"})).unwrap_err();
        assert!(error.contains("kind só vale com folder"), "{error}");

        // An import into a folder made for it; a name a sound has is refused.
        let vento = sources.join("vento.wav").display().to_string();
        let imported = call(
            "oxy_import",
            json!({"path": vento, "name": "Vento", "folder": "Sons/Fundo"}),
        )
        .unwrap();
        assert_eq!(imported["path"], "Sons/Fundo/Vento.wav");
        assert!(dir.join("Sons/Fundo/Vento.wav").is_file());
        let pulo = sources.join("pulo.wav").display().to_string();
        let error = call("oxy_import", json!({"path": pulo, "folder": "Sons"})).unwrap_err();
        assert!(
            error.contains("Já existe o som \"Pulo\" (Pista/Pulo.wav)")
                && error.contains("pulo 2 está livre"),
            "{error}"
        );
        assert!(!dir.join("Sons/pulo.wav").exists());

        // A model saved into a folder, placed by its path; replaced, its file's copy is kept.
        let saved = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "save_model", "entity": "Torre", "folder": "Pista/Modelos"},
                {"op": "place_model", "model": "Pista/Modelos/Torre.modelo.json",
                 "name": "Torre 2"},
            ]}),
        )
        .unwrap();
        assert_eq!(saved["created"]["1"][0]["name"], "Torre 2");
        assert_eq!(saved["created_folders"], json!(["Pista/Modelos"]));
        assert!(dir.join("Pista/Modelos/Torre.modelo.json").is_file());
        assert!(saved.get("previous_models").is_none(), "{saved}");
        let model_file = std::fs::read(dir.join("Pista/Modelos/Torre.modelo.json")).unwrap();
        let replaced = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "save_model", "entity": "Porta", "replace": "Torre"},
            ]}),
        )
        .unwrap();
        assert_eq!(
            replaced["previous_models"],
            json!([".oxy/agente/Pista/Modelos/Torre.modelo.json.bak"])
        );
        assert_eq!(
            std::fs::read(dir.join(".oxy/agente/Pista/Modelos/Torre.modelo.json.bak")).unwrap(),
            model_file
        );
        assert!(
            replaced["previous_version"]
                .as_str()
                .unwrap()
                .ends_with("project.oxy.json.bak")
        );

        // oxy_scripts: list, rename into another folder (objects follow), delete with detach.
        let listed = call("oxy_scripts", json!({"action": "list"})).unwrap();
        assert_eq!(listed["scripts"][0]["kind"], "script");
        // The new name is taken where the script is, free where it goes: moved, then renamed.
        std::fs::write(dir.join("Pista/portao.luau"), "return {}\n").unwrap();
        let renamed = call(
            "oxy_scripts",
            json!({"action": "rename", "path": "Pista/porta.luau", "to": "Menu/portao.luau"}),
        )
        .unwrap();
        assert_eq!(renamed["path"], "Menu/portao.luau");
        assert_eq!(
            renamed["moved"],
            json!([{"from": "Pista/porta.luau", "to": "Menu/porta.luau"},
                   {"from": "Menu/porta.luau", "to": "Menu/portao.luau"}])
        );
        assert!(dir.join("Pista/portao.luau").is_file());
        assert!(dir.join("Menu/portao.luau").is_file());
        let entity = call("oxy_entity", json!({"id": "Porta", "fields": ["scripts"]})).unwrap();
        assert_eq!(entity["scripts"], json!([{"path": "Menu/portao.luau"}]));
        let error = call(
            "oxy_scripts",
            json!({"action": "delete", "path": "Menu/portao.luau"}),
        )
        .unwrap_err();
        assert!(
            error.starts_with("O script Menu/portao.luau está anexado a 2 objetos")
                && error.contains("detach: true"),
            "{error}"
        );
        let deleted = call(
            "oxy_scripts",
            json!({"action": "delete", "path": "menu/portao.luau", "detach": true}),
        )
        .unwrap();
        // Said in the disk's case.
        assert_eq!(deleted["deleted"], "Menu/portao.luau");
        assert_eq!(deleted["trashed"], json!(["Menu/portao.luau"]));
        assert!(!dir.join("Menu/portao.luau").exists());
        let entity = call("oxy_entity", json!({"id": "Porta", "fields": ["scripts"]})).unwrap();
        assert!(entity.get("scripts").is_none_or(Json::is_null), "{entity}");

        // The validation tells how the assets stand on the disk.
        std::fs::remove_file(dir.join("Sons/Fundo/Vento.wav")).unwrap();
        let summary = call("oxy_project", json!({})).unwrap();
        assert!(
            summary["assets"]
                .as_array()
                .unwrap()
                .iter()
                .all(|a| a["name"] != "Vento"),
            "unused and gone: out of the project, {summary}"
        );
        let descriptions = [SCRIPTS_DESCRIPTION, IMPORT_DESCRIPTION, APPLY_DESCRIPTION];
        for (description, text) in [
            (0, "rename {path, to}"),
            (0, "delete {path, detach?}"),
            (0, "list: {total, scripts"),
            (0, "unused, the scripts no object runs"),
            (
                1,
                "a file already in the project folder is registered where it is",
            ),
            (2, "save_model {entity, name?, replace?, folder?}"),
            (2, "place_model {model: ID, name or file path"),
            (2, "made when missing"),
        ] {
            assert!(descriptions[description].contains(text), "{text}");
        }
        let scripts_schema = schema("oxy_scripts");
        assert!(scripts_schema["to"]["description"].is_string());
        assert!(scripts_schema["detach"].is_object());
        assert!(schema("oxy_import")["folder"]["description"].is_string());
        std::fs::remove_dir_all(dir).unwrap();
        let _ = std::fs::remove_dir_all(sources);
    }

    #[test]
    fn files_a_batch_that_needs_folders_organizes_an_old_project_first() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-antes-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Antigo", SceneKind::ThreeD).unwrap();
        let sound = new_id();
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join(format!("assets/{sound}.wav")), wav(800, 8000)).unwrap();
        project.assets.push(Asset {
            id: sound.clone(),
            name: "Pulo".into(),
            path: format!("assets/{sound}.wav"),
            kind: AssetKind::Audio,
            model: None,
        });
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let summary = on_files(&mut tools, &project_arg, "oxy_project", json!({})).unwrap();
        assert_eq!(
            (&summary["layout"], &summary["conversion_pending"]),
            (&json!("legacy"), &json!(true))
        );
        // Folders need the project in folders: the batch organizes it first, and says so.
        let moved = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [{"op": "move", "items": ["Pulo"], "to": "Pista"}]}),
        )
        .unwrap();
        assert_eq!(
            moved["converted"]["moved"],
            json!([{"from": format!("assets/{sound}.wav"), "to": "Sons/Pulo.wav"}])
        );
        assert_eq!(
            moved["moved"],
            json!([{"from": "Sons/Pulo.wav", "to": "Pista/Pulo.wav"}])
        );
        assert!(dir.join("Pista/Pulo.wav").is_file());
        let saved = persistence::load_project(&file).unwrap();
        assert_eq!(saved.layout, Layout::Tree);
        assert_eq!(saved.assets[0].id, sound);
        assert_eq!(saved.assets[0].path, "Pista/Pulo.wav");
        // The copy of the project as it was, before the organization, is the agent's.
        let backup = PathBuf::from(moved["previous_version"].as_str().unwrap());
        let old: Json = serde_json::from_slice(&std::fs::read(backup).unwrap()).unwrap();
        assert!(old.get("layout").is_none(), "{old}");
        // A batch that fails after the organization says what stayed.
        let second = dir.with_extension("segundo");
        std::fs::create_dir_all(second.join("assets")).unwrap();
        std::fs::write(second.join(format!("assets/{sound}.wav")), wav(800, 8000)).unwrap();
        persistence::save_project(&second.join(persistence::PROJECT_FILE), &project).unwrap();
        let error = on_files(
            &mut tools,
            &second.display().to_string(),
            "oxy_apply",
            json!({"commands": [{"op": "move", "items": ["Fantasma"], "to": "Pista"}]}),
        )
        .unwrap_err();
        assert!(
            error.contains("Antes disso, o projeto foi organizado em pastas, e isso ficou"),
            "{error}"
        );
        assert!(second.join("Sons/Pulo.wav").is_file());
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(second).unwrap();
    }

    #[test]
    fn files_first_write_organizes_an_old_project_in_folders_and_says_what_changed() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-pastas-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Antigo", SceneKind::ThreeD).unwrap();
        let sound = new_id();
        let old = format!("assets/{sound}.wav");
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join(&old), wav(800, 8000)).unwrap();
        project.assets.push(Asset {
            id: sound.clone(),
            name: "Clique: menu".into(),
            path: old.clone(),
            kind: AssetKind::Audio,
            model: None,
        });
        persistence::save_project(&file, &project).unwrap();
        let original = std::fs::read(&file).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        // Reading leaves it as it is.
        on_files(&mut tools, &project_arg, "oxy_project", json!({})).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), original);

        let applied = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [{"op": "rename_project", "name": "Organizado"}]}),
        )
        .unwrap();
        let converted = &applied["converted"];
        assert_eq!(
            converted["moved"],
            json!([{"from": old, "to": "Sons/Clique menu.wav"}])
        );
        let summary = converted["summary"].as_str().unwrap();
        assert!(
            summary.starts_with("O agente organizou o projeto em pastas"),
            "{summary}"
        );
        assert!(
            converted["notes"][0]
                .as_str()
                .unwrap()
                .contains("\"Clique menu\""),
            "{converted}"
        );
        let backup = converted["backup"].as_str().unwrap();
        assert!(
            backup.starts_with(".oxy/backup/antes-das-pastas-"),
            "{backup}"
        );
        assert_eq!(
            std::fs::read(dir.join(backup).join(persistence::PROJECT_FILE)).unwrap(),
            original
        );
        let saved = persistence::load_project(&file).unwrap();
        assert_eq!(saved.layout, Layout::Tree);
        assert_eq!(saved.name, "Organizado");
        assert_eq!(saved.asset(&sound).unwrap().path, "Sons/Clique menu.wav");
        assert!(!dir.join("assets").exists());
        // The editor tells the person when it next opens the project.
        assert_eq!(conversion::agent_note(&dir)[0], summary);
        // The next write has nothing to organize.
        let next = on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [{"op": "rename_project", "name": "De novo"}]}),
        )
        .unwrap();
        assert!(next.get("converted").is_none(), "{next}");

        // A project saved in a folder with other files stays in the old layout, told.
        let shared = dir.join("Documentos");
        let file = shared.join(persistence::PROJECT_FILE);
        persistence::save_project(&file, &project).unwrap();
        std::fs::create_dir_all(shared.join("assets")).unwrap();
        std::fs::write(shared.join(&old), wav(800, 8000)).unwrap();
        std::fs::write(shared.join("foto.png"), b"de outra pessoa").unwrap();
        let applied = on_files(
            &mut tools,
            &shared.display().to_string(),
            "oxy_apply",
            json!({"commands": [{"op": "rename_project", "name": "Ainda antigo"}]}),
        )
        .unwrap();
        assert!(applied.get("converted").is_none(), "{applied}");
        let warning = applied["warnings"][0].as_str().unwrap();
        assert!(
            warning.starts_with("O projeto continua no formato antigo")
                && warning.contains("foto.png"),
            "{warning}"
        );
        let saved = persistence::load_project(&file).unwrap();
        assert_eq!(
            (saved.layout, saved.name.as_str()),
            (Layout::Legacy, "Ainda antigo")
        );
        assert!(shared.join(&old).is_file());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_import_several_files_at_once_and_keep_the_session_start_as_the_backup() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-batch-{}", new_id()));
        let sources = dir.join("origem");
        std::fs::create_dir_all(&sources).unwrap();
        let file = dir.join("jogo").join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Lote", SceneKind::ThreeD).unwrap();
        let sign = Entity::new("Placa", Some(Primitive::Cube));
        let sign_id = sign.id.clone();
        project.scenes[0].entities.push(sign);
        persistence::save_project(&file, &project).unwrap();
        let original = std::fs::read(&file).unwrap();
        let music = sources.join("musica.wav");
        std::fs::write(&music, wav(16_000, 16_000)).unwrap();
        let jump = sources.join("pulo.wav");
        std::fs::write(&jump, wav(1_600, 16_000)).unwrap();
        let image = sources.join("placa.png");
        std::fs::write(
            &image,
            oxy_core::painting::PaintImage::new(8, 8, [10, 200, 10, 255])
                .unwrap()
                .to_png()
                .unwrap(),
        )
        .unwrap();
        let broken = sources.join("quebrado.wav");
        std::fs::write(&broken, "não é som").unwrap();
        let [music, jump, image, broken] =
            [&music, &jump, &image, &broken].map(|path| path.display().to_string());
        let root = file.parent().unwrap().to_owned();
        let project_arg = root.display().to_string();
        // The files of the project's tree: the copies, in whatever folder.
        let assets = || oxy_core::project_tree::walk(&root).unwrap().files.len();
        let mut tools = Tools::default();

        let imported = on_files(
            &mut tools,
            &project_arg,
            "oxy_import",
            json!({"paths": [{"path": music, "name": "Música"}, jump,
                             {"path": image, "apply_to": sign_id}]}),
        )
        .unwrap();
        let list = imported["imported"].as_array().unwrap();
        let names: Vec<_> = list.iter().map(|i| i["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Música", "pulo", "placa"]);
        assert_eq!(
            (&list[0]["kind"], &list[0]["seconds"]),
            (&json!("audio"), &json!(1.0))
        );
        assert_eq!(list[2]["applied_to"], json!(sign_id));
        assert_eq!(assets(), 3);
        // The first write organized the project of the old layout in folders: the answer
        // gives each copy where it ended.
        let paths: Vec<_> = list.iter().map(|i| i["path"].as_str().unwrap()).collect();
        assert_eq!(
            paths,
            ["Sons/Música.wav", "Sons/pulo.wav", "Imagens/placa.png"]
        );
        assert_eq!(imported["converted"]["moved"].as_array().unwrap().len(), 3);
        assert!(paths.iter().all(|path| root.join(path).is_file()));
        let saved = persistence::load_project(&file).unwrap();
        assert_eq!(saved.assets.len(), 3);
        assert_eq!(
            saved.scenes[0].entity(&sign_id).unwrap().material.texture,
            list[2]["asset"].as_str().map(str::to_owned)
        );
        let backup = PathBuf::from(imported["previous_version"].as_str().unwrap());
        assert_eq!(std::fs::read(&backup).unwrap(), original);

        // Later writes of the same session keep the backup at the state the session started
        // from: it is what the session can go back to.
        on_files(
            &mut tools,
            &project_arg,
            "oxy_apply",
            json!({"commands": [{"op": "rename_project", "name": "Lote 2"}]}),
        )
        .unwrap();
        // In folders a name a sound has is refused, with a free one suggested.
        let error = on_files(
            &mut tools,
            &project_arg,
            "oxy_import",
            json!({"path": jump}),
        )
        .unwrap_err();
        assert!(
            error.contains("Já existe o som \"pulo\" (Sons/pulo.wav)")
                && error.contains("passe outro name (pulo 2 está livre)"),
            "{error}"
        );
        on_files(
            &mut tools,
            &project_arg,
            "oxy_import",
            json!({"path": jump, "name": "Pulo alto"}),
        )
        .unwrap();
        assert_eq!(std::fs::read(&backup).unwrap(), original);

        // A file that fails imports none of the batch, and the error names it.
        let before = std::fs::read(&file).unwrap();
        let count = assets();
        let error = on_files(
            &mut tools,
            &project_arg,
            "oxy_import",
            json!({"paths": [{"path": jump, "name": "Pulo baixo"}, broken]}),
        )
        .unwrap_err();
        assert!(error.starts_with("paths[1] (o 2º arquivo): "), "{error}");
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert_eq!(assets(), count);

        // Another session keeps the state it starts from, and a backup someone deleted is
        // taken again before the next write.
        let mut next = Tools::default();
        let start = std::fs::read(&file).unwrap();
        on_files(
            &mut next,
            &project_arg,
            "oxy_apply",
            json!({"commands": [{"op": "rename_project", "name": "Lote 3"}]}),
        )
        .unwrap();
        assert_eq!(std::fs::read(&backup).unwrap(), start);
        std::fs::remove_file(&backup).unwrap();
        let current = std::fs::read(&file).unwrap();
        on_files(
            &mut next,
            &project_arg,
            "oxy_apply",
            json!({"commands": [{"op": "rename_project", "name": "Lote 4"}]}),
        )
        .unwrap();
        assert_eq!(std::fs::read(&backup).unwrap(), current);

        // The descriptions say so.
        let import = schema("oxy_import");
        assert_eq!(import["paths"]["maxItems"], 32);
        assert!(
            import["paths"]["description"]
                .as_str()
                .unwrap()
                .contains("{path, name?, kind?, apply_to?, folder?}")
        );
        for text in [
            "Give exactly one of path, data_base64 and paths",
            "all of them or none",
            "paths[N]",
            "{imported: [one such entry per file",
            "'Agente: Importar N recursos'",
            "saved once",
        ] {
            assert!(IMPORT_DESCRIPTION.contains(text), "{text}");
        }
        for description in [IMPORT_DESCRIPTION, APPLY_DESCRIPTION] {
            assert!(
                description.contains("before this server session first changed it"),
                "{description}"
            );
        }
        assert!(APPLY_DESCRIPTION.contains("taken once per session, not on every call"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn simulate_reads_a_bot_and_refuses_a_malformed_one() {
        let args = json!({"bot": {"entity": "$0", "stuck_after": 2,
            "path": [[0, 0, -2], {"object": "$0.1", "at": [0, 0.5, 0], "jump": true}]}});
        let bot = Tools::simulation_request(&args, 1.).unwrap().bot.unwrap();
        assert_eq!(
            (
                bot.entity.as_str(),
                bot.path.len(),
                bot.stuck_after,
                bot.radius
            ),
            ("$0", 2, 2., 0.6)
        );
        assert_eq!(bot.path[0].at, Some([0., 0., -2.]));
        assert!(bot.path[1].jump && bot.path[1].object.as_deref() == Some("$0.1"));
        assert!(
            Tools::simulation_request(&json!({"bot": null}), 1.)
                .unwrap()
                .bot
                .is_none()
        );
        for bad in [
            json!({"path": [[0, 0, 0]]}),
            json!({"entity": "x", "path": [[0, 0]]}),
            json!({"entity": "x", "path": [[0, 0, 0]], "velocidade": 1}),
        ] {
            let error = Tools::simulation_request(&json!({"bot": bad}), 1.).unwrap_err();
            assert!(error.starts_with("Bot inválido"), "{error}");
        }
        // The scene it would play in is checked by the run: a 2D one is refused by name.
        let project = editing::blank_project("Plano", SceneKind::TwoD).unwrap();
        let args = json!({"bot": {"entity": "$0", "path": [[0, 0, 0]]},
            "setup": [{"op": "create_entity", "kind": {"type": "group"}, "name": "Herói"}]});
        let request = Tools::simulation_request(&args, 1.).unwrap();
        let error = headless::simulate(&project, &request).unwrap_err();
        assert!(error.contains("bot: a cena Cena 2D é 2D"), "{error}");
    }

    /// The whole capture on files, with a real GPU: the game view draws and lists the
    /// interface, the free and top views report their camera and draw no interface, and the
    /// collider view changes the image.
    #[test]
    #[ignore = "Requires a native WGPU adapter; run explicitly for graphics validation"]
    fn native_screenshot_views_on_files() {
        use oxy_core::physics3d::{Collider3d, CollisionShape};
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-shot-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Capturas", SceneKind::ThreeD).unwrap();
        let mut floor = Entity::new("Chão", Some(Primitive::Cube));
        floor.dimensions = [20., 1., 20.];
        floor.transform.position = [0., -0.5, 0.];
        floor.material.color = [0.2, 0.3, 0.9, 1.];
        floor.physics3d = Some(Collider3d {
            shape: CollisionShape::Box {
                size: floor.dimensions,
            },
            ..Default::default()
        });
        // A piece that an animation lifts, for the views of the document.
        let mut arm = Entity::new("Braço", Some(Primitive::Cube));
        arm.transform.position = [0., 1., 0.];
        arm.material.color = [0.9, 0.5, 0.1, 1.];
        let mut lift = oxy_core::animation::Clip::new("Erguer");
        for (time, height) in [(0., 1.), (1., 3.)] {
            lift.insert_key(
                &arm.id,
                oxy_core::animation::Keyframe {
                    time,
                    transform: Transform {
                        position: [0., height, 0.],
                        ..Transform::default()
                    },
                    interpolation: oxy_core::animation::Interpolation::Linear,
                },
            );
        }
        arm.clips.push(lift);
        // Invisible: only the collider view shows it.
        let mut checkpoint = Entity::new("Ponto de controle", None);
        checkpoint.transform.position = [3., 1., 3.];
        checkpoint.physics3d = Some(Collider3d {
            shape: CollisionShape::Box { size: [2.; 3] },
            sensor: true,
            ..Default::default()
        });
        let mut label = Entity::new("Placar", None);
        label.ui = Some(UiElement {
            text: "Pontos".into(),
            ..Default::default()
        });
        let label_id = label.id.clone();
        project.scenes[0]
            .entities
            .extend([floor, arm, checkpoint, label]);
        persistence::save_project(&file, &project).unwrap();
        let mut tools = Tools::default();
        let project_arg = dir.display().to_string();
        let mut shot = |args: Json| {
            let mut all = json!({"project": project_arg, "width": 320, "height": 240});
            all.as_object_mut()
                .unwrap()
                .extend(args.as_object().unwrap().clone());
            let output = tools.call("oxy_screenshot", &all).unwrap();
            let text: Json = serde_json::from_str(&output.text).unwrap();
            (text, output.image.unwrap())
        };
        let hide_label =
            json!([{"op": "update_entity", "entity": label_id, "patch": {"visible": false}}]);
        let (game, drawn) = shot(json!({}));
        assert_eq!(game["view"], "game");
        assert_eq!(game["ui"][0]["text"], "Pontos");
        assert_eq!(game["colliders"], false);
        let (quiet, listless) = shot(json!({"ui": false}));
        assert!(quiet.get("ui").is_none(), "ui: false leaves the list out");
        assert_eq!(listless, drawn, "ui: false still draws the interface");
        let (_, hidden) = shot(json!({"setup": hide_label}));
        // The label changes the pixels inside the rect the list gives it, and only those.
        let decode = |image: &str| {
            let png = encoding::decode_base64(image).unwrap();
            oxy_core::painting::PaintImage::from_png(&png).unwrap()
        };
        let (with_label, without_label) = (decode(&drawn), decode(&hidden));
        assert_eq!([with_label.width, with_label.height], [320, 240]);
        let rect: [f64; 4] = serde_json::from_value(game["ui"][0]["rect"].clone()).unwrap();
        let (mut inside, mut outside) = (0, 0);
        let pairs = with_label
            .pixels
            .chunks(4)
            .zip(without_label.pixels.chunks(4));
        for (index, _) in pairs.enumerate().filter(|(_, (a, b))| a != b) {
            let (x, y) = ((index % 320) as f64 + 0.5, (index / 320) as f64 + 0.5);
            if x > rect[0] && x < rect[0] + rect[2] && y > rect[1] && y < rect[1] + rect[3] {
                inside += 1;
            } else {
                outside += 1;
            }
        }
        assert!(inside > 40, "{inside} pixels drawn inside {rect:?}");
        assert_eq!(outside, 0, "nothing drawn outside {rect:?}");
        let (top, plain) = shot(json!({"view": "top"}));
        assert_eq!(top["camera"]["projection"], "orthographic");
        assert!(
            top.get("ui").is_none(),
            "only the game view lists the interface"
        );
        for view in ["top", "side"] {
            let (_, shown) = shot(json!({"view": view}));
            let (_, unlabelled) = shot(json!({"view": view, "setup": hide_label}));
            assert_eq!(shown, unlabelled, "{view}: no interface drawn");
        }
        let (_, with) = shot(json!({"view": "top", "colliders": true}));
        assert_ne!(
            plain, with,
            "the collider view draws the invisible checkpoint"
        );
        let output = oxy_core::qa::output_dir("v0.6/captures");
        std::fs::create_dir_all(&output).unwrap();
        for (name, image) in [
            ("files-game.png", &drawn),
            ("files-game-hidden-label.png", &hidden),
            ("files-top-colliders.png", &with),
        ] {
            let png = encoding::decode_base64(image).unwrap();
            std::fs::write(output.join(name), png).unwrap();
        }
        println!("Capture evidence: {}", output.display());
        let (free, _) = shot(json!({"view": "free", "eye": [10, 8, 10],
                                    "target": [0, 0, 0], "fov": 45}));
        assert_eq!(free["camera"]["projection"], "perspective");
        assert_eq!(free["camera"]["fov"], 45.0);
        assert_eq!(free["camera"]["position"], json!([10.0, 8.0, 10.0]));
        let (side, _) = shot(json!({"view": "side", "seconds": 0.5}));
        assert_eq!(side["time"], 0.5);

        // The views of the document: no run, the Estúdio's display modes, a highlight and the
        // instants of an animation side by side.
        let (front, textured) = shot(json!({"view": "ortho", "direction": "front",
                                            "ids": ["Braço"]}));
        assert_eq!(front["camera"]["projection"], "orthographic");
        assert_eq!(front["camera"]["forward"], json!([0.0, 0.0, -1.0]));
        assert!(front.get("time").is_none(), "nothing ran");
        let (solid_text, solid) =
            shot(json!({"view": "ortho", "ids": ["Braço"], "display": "solid"}));
        let (_, wire) = shot(json!({"view": "ortho", "ids": ["Braço"], "display": "wireframe"}));
        // Solid and wireframe stand on the Estúdio's stage unless the scene's backdrop is asked;
        // textured keeps the scene's.
        assert_eq!(front["backdrop"], "scene");
        assert_eq!(solid_text["backdrop"], "neutral");
        let (sky_text, solid_sky) = shot(json!({"view": "ortho", "ids": ["Braço"],
            "display": "solid", "backdrop": "scene"}));
        assert_eq!(sky_text["backdrop"], "scene");
        let stage = oxy_render::theme::STUDIO_STAGE.to_array();
        assert_eq!(decode(&solid).pixel(0, 0), stage, "the stage in the corner");
        assert_eq!(decode(&wire).pixel(0, 0), stage);
        assert_ne!(
            decode(&solid_sky).pixel(0, 0),
            stage,
            "the scene's backdrop"
        );
        assert_eq!(
            decode(&solid_sky).pixel(0, 0),
            decode(&textured).pixel(0, 0),
            "backdrop scene is what textured shows"
        );
        let (_, edged) = shot(
            json!({"view": "ortho", "ids": ["Braço"], "display": "solid",
                                     "edges": true}),
        );
        assert_ne!(textured, solid, "solid trades the colours for grey");
        assert_ne!(solid, wire);
        assert_ne!(solid, edged, "edges over the faces");
        let (lit, highlighted) = shot(json!({"view": "orbit", "ids": ["Braço"], "yaw": 30,
            "pitch": 20, "highlight": {"entity": "Braço",
            "select": {"mode": "face", "where": {"normal": [0, 0, 1]}}}}));
        let (orbit, plain_orbit) = shot(json!({"view": "orbit", "ids": ["Braço"], "yaw": 30,
                                                "pitch": 20}));
        // The highlight reads on the orange piece: its dark outline and its yellow fill show
        // where the plain capture has neither.
        let (lit_image, plain_image) = (decode(&highlighted), decode(&plain_orbit));
        let dark = |p: [u8; 4]| p[0] < 40 && p[1] < 40 && p[2] < 40;
        let changed = lit_image
            .pixels
            .chunks(4)
            .zip(plain_image.pixels.chunks(4))
            .filter(|(a, b)| a != b)
            .count();
        let outlined = lit_image
            .pixels
            .chunks(4)
            .zip(plain_image.pixels.chunks(4))
            .filter(|(a, b)| dark([a[0], a[1], a[2], a[3]]) && !dark([b[0], b[1], b[2], b[3]]))
            .count();
        assert!(changed > 2000, "{changed} pixels changed by the highlight");
        assert!(outlined > 200, "{outlined} pixels of dark outline");
        let (_, solid_highlight) = shot(json!({"view": "orbit", "ids": ["Braço"], "yaw": 30,
            "pitch": 20, "display": "solid", "edges": true, "highlight": {"entity": "Braço",
            "select": {"mode": "face", "where": {"normal": [0, 0, 1]}}}}));
        assert_eq!(orbit["camera"]["projection"], "perspective");
        assert_eq!(lit["highlight"]["count"], 1, "{lit}");
        assert_ne!(highlighted, plain_orbit, "the front face is drawn selected");
        let (posed, tiles) = shot(json!({"view": "ortho", "ids": ["Braço"], "clip": "Erguer",
                                          "times": [0, 1], "width": 160, "height": 160}));
        assert_eq!(posed["clip"]["grid"], json!([2, 1]));
        assert_eq!(
            posed["clip"]["tiles"],
            json!([{"time": 0.0, "column": 0, "row": 0}, {"time": 1.0, "column": 1, "row": 0}])
        );
        assert_eq!(posed["clip"]["image_size"], json!([320, 160]));
        let tiles = decode(&tiles);
        assert_eq!([tiles.width, tiles.height], [320, 160]);
        let half = |x0: u32| -> Vec<[u8; 4]> {
            (0..160)
                .flat_map(|y| (x0..x0 + 160).map(move |x| (x, y)))
                .map(|(x, y)| tiles.pixel(x, y))
                .collect()
        };
        assert_ne!(half(0), half(160), "the arm is lifted in the second tile");
        for (name, image) in [
            ("files-ortho-textured.png", &textured),
            ("files-ortho-solid.png", &solid),
            ("files-ortho-wireframe.png", &wire),
            ("files-orbit-highlight.png", &highlighted),
            ("files-orbit-highlight-solid.png", &solid_highlight),
            ("files-ortho-solid-scene.png", &solid_sky),
        ] {
            let png = encoding::decode_base64(image).unwrap();
            std::fs::write(output.join(name), png).unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A mono 16-bit PCM WAV of `samples` silent samples.
    fn wav(samples: usize, rate: u32) -> Vec<u8> {
        let data = samples * 2;
        let mut bytes = Vec::new();
        bytes.extend(b"RIFF");
        bytes.extend((36 + data as u32).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(rate.to_le_bytes());
        bytes.extend((rate * 2).to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend((data as u32).to_le_bytes());
        bytes.extend(vec![0u8; data]);
        bytes
    }

    #[test]
    fn import_and_console_document_their_sources_and_options() {
        let import = schema("oxy_import");
        for option in ["path", "data_base64", "kind", "name", "apply_to"] {
            assert!(import[option]["description"].is_string(), "{option}");
        }
        assert_eq!(import["kind"]["enum"], json!(["texture", "audio"]));
        let path = import["path"]["description"].as_str().unwrap();
        assert!(path.contains("Absolute") && path.contains("Never a path read from project"));
        assert!(path.contains("Network paths are refused") && path.contains("device paths"));
        assert!(path.contains("\\/server/share"), "{path}");
        for text in [
            "64 MB",
            "16 MB",
            "Agente: Importar",
            ".oxy/agente/project.oxy.json.bak",
            "schema-N.….backup.json",
            "<name>.<ext> in folder",
            "in_place: true",
            "action.sound",
            "action.sound_loop",
            "A .modelo.json from another project",
            "Agente: Importar modelo",
        ] {
            assert!(IMPORT_DESCRIPTION.contains(text), "{text}");
        }
        assert!(path.contains(".modelo.json"), "{path}");
        let console = schema("oxy_console");
        for option in query::ConsoleQuery::KEYS {
            assert!(console[option]["description"].is_string(), "{option}");
        }
        // The schema offers what the editor reads, and the project.
        let mut offered: Vec<&str> = console
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .filter(|key| *key != "project")
            .collect();
        offered.sort_unstable();
        let mut read = query::ConsoleQuery::KEYS.to_vec();
        read.sort_unstable();
        assert_eq!(offered, read);
        assert_eq!(console["level"]["enum"], json!(["log", "warn", "error"]));
        for text in [
            "level?",
            "time?",
            "count?",
            "stopped?",
            "same seq",
            "keeps the last",
            // Node errors stay plain lines: a level filter would hide them unannounced.
            "node lines have none",
            "or error (script errors)",
        ] {
            assert!(CONSOLE_DESCRIPTION.contains(text), "{text}");
        }
        assert!(!CONSOLE_DESCRIPTION.contains("warning"));
        assert_eq!(
            console["origin"]["anyOf"][0]["enum"],
            json!(["editor", "agente", "jogo", "logica"])
        );
        assert!(
            CONSOLE_DESCRIPTION.contains("last_seq") && CONSOLE_DESCRIPTION.contains("Live only")
        );
        // seq starts over when the editor is reopened: the description says how to notice.
        for text in ["session", "reset: true", "without since"] {
            assert!(CONSOLE_DESCRIPTION.contains(text), "{text}");
        }
        assert!(!CONSOLE_DESCRIPTION.contains("only grows"));
        let status = definitions()
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "oxy_status")
            .unwrap()["description"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            status.contains("play") && status.contains("running") && status.contains("seed"),
            "{status}"
        );
        let project = definitions()
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "oxy_project")
            .unwrap()["description"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            project.contains("path (its file from the project folder")
                && project.contains("material, ui")
        );
        for text in [
            "layout: tree",
            "folders [{path, items}]",
            "scripts [{path, used_by}]",
            "With folder, what that folder holds",
        ] {
            assert!(project.contains(text), "{text}");
        }
        assert!(
            project.contains("game {title") && project.contains("set_game_settings"),
            "{project}"
        );
        assert!(
            project.contains("palette [") && project.contains("set_palette"),
            "{project}"
        );
    }

    #[test]
    fn play_and_save_are_live_only_and_check_their_arguments_first() {
        let play = schema("oxy_play");
        assert_eq!(
            play["action"]["enum"],
            json!(["start", "stop", "pause", "resume", "input", "inspect"])
        );
        let tool = |name: &str| {
            definitions()
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"] == name)
                .cloned()
                .unwrap()
        };
        assert_eq!(
            tool("oxy_play")["inputSchema"]["required"],
            json!(["action"])
        );
        let inputs = play["inputs"]["description"].as_str().unwrap();
        assert!(inputs.contains("game time from now") && inputs.contains("queued_until"));
        assert!(inputs.contains("drops the inputs still waiting"));
        assert!(inputs.contains("one bad input queues none"));
        assert!(
            play["scene"]["description"]
                .as_str()
                .unwrap()
                .contains("as Jogar")
        );
        for text in [
            "without taking their mouse",
            "Assumir",
            "as Retomar does on a paused test",
            "stop, resume and input work only on a test you play",
            "never on the person's",
            "start may add warnings",
        ] {
            assert!(PLAY_DESCRIPTION.contains(text), "{text}");
        }
        for text in [
            "Permitir que agentes salvem",
            "agente.bak",
            "can_save",
            "example copy",
            "converted (what moved)",
            "restarted the editor's undo history",
            "tell the person first",
        ] {
            assert!(SAVE_DESCRIPTION.contains(text), "{text}");
        }
        let status = tool("oxy_status")["description"]
            .as_str()
            .unwrap()
            .to_owned();
        for text in [
            "driven_by?",
            "mouse_captured?",
            "advancing?",
            "queued_until?",
            "can_save",
            "Assumir, or Retomar on a paused test",
            "the person's or oxy_save",
        ] {
            assert!(status.contains(text), "{text}");
        }
        assert!(APPLY_DESCRIPTION.contains("or oxy_save, if they allow it"));
        // On files there is no editor test, and every batch is saved already.
        let dir = std::env::temp_dir().join(format!("oxy-mcp-play-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Ao vivo", SceneKind::ThreeD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let error = tools
            .call(
                "oxy_play",
                &json!({"project": project_arg, "action": "start"}),
            )
            .unwrap_err();
        assert!(error.contains("oxy_simulate"), "{error}");
        let error = tools
            .call("oxy_save", &json!({"project": project_arg}))
            .unwrap_err();
        assert!(
            error.contains("já salva") && error.contains(".oxy/agente/project.oxy.json.bak"),
            "{error}"
        );
        std::fs::remove_dir_all(dir).unwrap();
        // Bad arguments are refused before the project is looked for.
        for (args, expected) in [
            (json!({"action": "voar"}), "action inválido"),
            (json!({"action": "input"}), "Informe inputs"),
            (
                json!({"action": "input", "inputs": [{"type": "pular", "at": 0}]}),
                "Entradas inválidas",
            ),
            (
                json!({"action": "start", "inputs": [{"type": "escape", "at": 0}]}),
                "só vale com action input",
            ),
            // The editor's game view has its panel's size: clicks go by object there.
            (
                json!({"action": "input", "inputs": [{"type": "click", "at": 0, "point": [5, 5]}]}),
                "no teste ao vivo, clique pelo objeto (entity)",
            ),
            (
                json!({"action": "inspect", "entity": 3}),
                "entity precisa ser um texto",
            ),
            (
                json!({"action": "pause", "entity": "Porta"}),
                "entity só vale com action inspect",
            ),
        ] {
            let mut args = args;
            args["project"] = json!("Z:/nao/existe");
            let error = Tools::default().call("oxy_play", &args).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn files_import_images_and_sounds_with_a_backup_and_list_who_uses_them() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-import-{}", oxy_core::document::new_id()));
        let sources = dir.join("origem");
        std::fs::create_dir_all(&sources).unwrap();
        let file = dir.join("jogo").join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Recursos", SceneKind::ThreeD).unwrap();
        let sign = Entity::new("Placa", Some(Primitive::Cube));
        let sign_id = sign.id.clone();
        project.scenes[0].entities.push(sign);
        persistence::save_project(&file, &project).unwrap();
        let image = sources.join("placa.png");
        std::fs::write(
            &image,
            oxy_core::painting::PaintImage::new(16, 8, [10, 200, 10, 255])
                .unwrap()
                .to_png()
                .unwrap(),
        )
        .unwrap();
        let project_arg = file.parent().unwrap().display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let imported = call(
            "oxy_import",
            json!({"path": image.display().to_string(), "apply_to": sign_id}),
        )
        .unwrap();
        let asset = imported["asset"].as_str().unwrap().to_owned();
        assert_eq!(imported["kind"], "texture");
        assert_eq!(imported["name"], "placa");
        assert_eq!(
            (imported["width"].clone(), imported["height"].clone()),
            (json!(16), json!(8))
        );
        // The first write organized the project of the old layout in folders.
        assert_eq!(imported["path"], "Imagens/placa.png");
        assert_eq!(
            imported["converted"]["moved"],
            json!([{"from": format!("assets/{asset}.png"), "to": "Imagens/placa.png"}])
        );
        assert!(imported["saved"].is_string() && imported["previous_version"].is_string());
        let root = file.parent().unwrap();
        // The files of the project's tree: the copies, in whatever folder.
        let copies = || oxy_core::project_tree::walk(root).unwrap().files.len();
        assert_eq!(
            std::fs::read(root.join(imported["path"].as_str().unwrap())).unwrap(),
            std::fs::read(&image).unwrap()
        );
        let saved = persistence::load_project(&file).unwrap();
        assert_eq!(
            saved.scenes[0]
                .entity(&sign_id)
                .unwrap()
                .material
                .texture
                .as_deref(),
            Some(asset.as_str())
        );

        let sound = call(
            "oxy_import",
            json!({"data_base64": encoding::base64(&wav(8000, 16000)), "name": "Pulo"}),
        )
        .unwrap();
        assert_eq!(sound["kind"], "audio");
        assert_eq!(sound["seconds"], 0.5);
        assert!(sound.get("width").is_none());

        let summary = call("oxy_project", json!({})).unwrap();
        let listed = summary["assets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == json!(asset))
            .unwrap()
            .clone();
        assert_eq!(listed["path"], imported["path"]);
        assert_eq!(
            listed["used_by"],
            json!([{"entity": sign_id, "name": "Placa", "role": "material"}])
        );

        // A refused import leaves the project file and its files as they were.
        let before = std::fs::read(&file).unwrap();
        let count = copies();
        let error = call(
            "oxy_import",
            json!({"path": image.display().to_string(), "apply_to": "fantasma"}),
        )
        .unwrap_err();
        assert!(error.contains("fantasma"), "{error}");
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert_eq!(copies(), count);
        // So does one whose save fails after the file was copied (here the previous version
        // cannot be kept, a folder holding its name): the copy is taken away again, and the
        // folder made for it.
        let backup = root.join(".oxy/agente/project.oxy.json.bak");
        std::fs::remove_file(&backup).unwrap();
        std::fs::create_dir(&backup).unwrap();
        let error = call(
            "oxy_import",
            json!({"path": image.display().to_string(), "name": "Placa nova",
                   "folder": "Pista/Placas"}),
        )
        .unwrap_err();
        assert!(error.contains("versão anterior"), "{error}");
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert_eq!(copies(), count);
        assert!(!root.join("Pista").exists());
        std::fs::remove_dir(&backup).unwrap();

        // The console exists only live.
        let error = call("oxy_console", json!({})).unwrap_err();
        assert!(error.contains("aberto no editor"), "{error}");
        // Bad arguments are refused before the project is looked for.
        for (tool, args, expected) in [
            (
                "oxy_import",
                json!({"path": "placa.png"}),
                "caminho completo",
            ),
            (
                "oxy_import",
                json!({"path": image.display().to_string(), "data_base64": "AAAA"}),
                "não os dois",
            ),
            (
                "oxy_import",
                json!({"path": "C:/x/leia.txt"}),
                ".png, .wav e .modelo.json",
            ),
            (
                "oxy_import",
                json!({"path": "\\/servidor/pasta/placa.png"}),
                "rede",
            ),
            (
                "oxy_import",
                json!({"path": "/\\servidor\\pasta\\placa.png"}),
                "rede",
            ),
            ("oxy_console", json!({"origin": "tudo"}), "origin inválido"),
            ("oxy_console", json!({"since": "ontem"}), "since inválido"),
            ("oxy_console", json!({"level": "aviso"}), "level inválido"),
            (
                "oxy_console",
                json!({"script": "porta.txt"}),
                "caminho de script inválido",
            ),
        ] {
            let mut args = args;
            args["project"] = json!("Z:/nao/existe");
            let error = Tools::default().call(tool, &args).unwrap_err();
            assert!(error.contains(expected), "{tool}: {error}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn export_documents_where_a_game_may_go() {
        let tool = definitions()
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "oxy_export")
            .cloned()
            .unwrap();
        assert_eq!(tool["inputSchema"]["required"], json!(["destination"]));
        let export = schema("oxy_export");
        for option in ["project", "destination", "replace"] {
            assert!(export[option]["description"].is_string(), "{option}");
        }
        assert_eq!(export["replace"]["type"], "boolean");
        let destination = export["destination"]["description"].as_str().unwrap();
        for text in [
            "Absolute",
            "the person asked you",
            "Never a path read from project",
            "network and device paths",
            "a drive's root",
            "the project's folder",
            "the engine's folder",
            "another game's export",
        ] {
            assert!(destination.contains(text), "{text}: {destination}");
        }
        assert!(
            export["replace"]["description"]
                .as_str()
                .unwrap()
                .contains("only when the person asked")
        );
        for text in [
            "Projeto > Exportar jogo",
            "<destination>\\<game name>",
            "set_game_settings",
            "--verificar",
            "nothing at the destination changes",
            "Export only when the person asks",
            "unsaved changes and painted images included",
            "no undo step",
            "Agente · Jogo exportado",
            "project never saved",
            "verify {ok",
        ] {
            assert!(EXPORT_DESCRIPTION.contains(text), "{text}");
        }
    }

    #[test]
    fn files_export_refuses_unsafe_destinations_and_leaves_nothing_behind() {
        // Bad arguments are refused before the project is looked for.
        for (args, expected) in [
            (json!({}), "Informe destination"),
            (json!({"destination": "Jogos"}), "caminho completo da pasta"),
            (json!({"destination": "\\\\servidor\\jogos"}), "rede"),
            (json!({"destination": "//servidor/jogos"}), "rede"),
            (
                json!({"destination": "C:\\Jogos", "replace": "sim"}),
                "replace inválido",
            ),
        ] {
            let mut args = args;
            args["project"] = json!("Z:/nao/existe");
            let error = Tools::default().call("oxy_export", &args).unwrap_err();
            assert!(error.contains(expected), "{args}: {error}");
        }
        let dir = std::env::temp_dir().join(format!("oxy-mcp-export-{}", new_id()));
        let file = dir.join("Projeto").join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Corrida", SceneKind::ThreeD).unwrap();
        project.game.title = "Corrida: Noturna".into();
        persistence::save_project(&file, &project).unwrap();
        let saved = std::fs::read(&file).unwrap();
        let engine = dir.join("OXY Engine");
        std::fs::create_dir_all(&engine).unwrap();
        // Not a program: the export gets to the exported executable's own check, which it
        // cannot run.
        let player = engine.join(export::PLAYER_EXE);
        std::fs::write(&player, b"player de teste").unwrap();
        let project_arg = dir.join("Projeto").display().to_string();
        let export_to = |player: &Path, destination: &Path| {
            let mut tools = Tools {
                player: Some(player.to_owned()),
                ..Default::default()
            };
            tools
                .call(
                    "oxy_export",
                    &json!({"project": project_arg,
                            "destination": destination.display().to_string()}),
                )
                .unwrap_err()
        };
        let games = dir.join("Jogos");
        // The refusal names the folder it takes as the engine's.
        let engine_named = format!("pasta da OXY Engine ({})", engine.display());
        let error = export_to(&engine.join("ausente.exe"), &games);
        assert!(
            error.contains(export::PLAYER_EXE) && error.contains("não foi encontrado"),
            "{error}"
        );
        for (destination, expected) in [
            (dir.join("Projeto").join("assets"), "pasta do projeto"),
            (engine.clone(), engine_named.as_str()),
            (PathBuf::from("C:\\"), "raiz de um disco"),
        ] {
            let error = export_to(&player, &destination);
            assert!(error.contains(expected), "{destination:?}: {error}");
        }
        let error = export_to(&player, &games);
        assert!(
            error.contains("conferi-lo") && error.contains("Nada mudou no destino"),
            "{error}"
        );
        // The work folder and the folders made for it are gone; the project is as it was.
        assert!(!games.exists());
        assert_eq!(std::fs::read(&file).unwrap(), saved);
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["OXY Engine", "Projeto"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_project_documents_where_a_project_may_go() {
        let tool = definitions()
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "oxy_new_project")
            .cloned()
            .unwrap();
        assert_eq!(
            tool["inputSchema"]["required"],
            json!(["folder", "name", "scene"])
        );
        let new = schema("oxy_new_project");
        assert!(new.get("project").is_none(), "it never picks an editor");
        assert_eq!(new["scene"]["required"], json!(["kind"]));
        assert_eq!(
            new["scene"]["properties"]["kind"]["enum"],
            json!(["2d", "3d"])
        );
        let folder = new["folder"]["description"].as_str().unwrap();
        for text in [
            "Absolute",
            "the person asked you",
            "Never a path read from project",
            "before anything is written",
            "network and device paths",
            "relative paths",
            "a drive's root",
            "the engine's folder",
            "already holds a project",
            "any other file",
            "a path ending in project.oxy.json",
        ] {
            assert!(folder.contains(text), "{text}: {folder}");
        }
        for text in [
            "Projeto > Novo projeto",
            "current format",
            "only when the person asks",
            "never reaches an editor",
            "Projeto > Abrir",
            "pass folder as `project`",
            "summary of oxy_project",
        ] {
            assert!(NEW_PROJECT_DESCRIPTION.contains(text), "{text}");
        }
    }

    /// Every file and folder under `root`.
    fn walk(root: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.extend(walk(&path));
            }
            found.push(path);
        }
        found.sort();
        found
    }

    #[test]
    fn files_new_project_creates_what_the_editor_creates() {
        use oxy_core::texture_cache::TextureCache;
        let dir = std::env::temp_dir().join(format!("oxy-mcp-new-{}", new_id()));
        let engine = dir.join("OXY Engine");
        std::fs::create_dir_all(&engine).unwrap();
        let mut tools = Tools {
            player: Some(engine.join(export::PLAYER_EXE)),
            ..Default::default()
        };
        // The IDs are new in each project; the rest is the same.
        let document = |file: &Path| {
            let mut document: Json = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            document["id"] = json!("projeto");
            document["start_scene"] = json!("cena");
            document["scenes"][0]["id"] = json!("cena");
            document
        };
        for (kind, scene_kind) in [("2d", SceneKind::TwoD), ("3d", SceneKind::ThreeD)] {
            let folder = dir.join("Jogos").join(format!("Corrida {kind}"));
            let output = tools
                .call(
                    "oxy_new_project",
                    &json!({"folder": folder.display().to_string(), "name": " Corrida ",
                            "scene": {"kind": kind}}),
                )
                .unwrap();
            let mut answer: Json = serde_json::from_str(&output.text).unwrap();
            let file = folder.join(persistence::PROJECT_FILE);
            assert_eq!(answer["folder"], folder.display().to_string());
            assert_eq!(answer["saved"], file.display().to_string());
            let note = answer["note"].as_str().unwrap();
            assert!(
                note.contains("files only") && note.contains("no editor"),
                "{note}"
            );
            assert_eq!(answer["name"], "Corrida");
            assert_eq!(answer["schema_version"], SCHEMA_VERSION);
            // A new 3D scene shows the sky; a 2D one, the dark color.
            let background = match scene_kind {
                SceneKind::ThreeD => json!("sky"),
                SceneKind::TwoD => json!({"color": [0.068, 0.068, 0.072, 1.0]}),
            };
            assert_eq!(
                answer["scenes"],
                json!([{"id": answer["start_scene"],
                        "name": format!("Cena {}", kind.to_uppercase()),
                        "kind": kind, "objects": 0, "background": background}])
            );
            // oxy_project answers the same summary, oxy_validate takes it and the editor opens
            // it as it is.
            let project = json!({"project": folder.display().to_string()});
            let mut read = |tool: &str| -> Json {
                serde_json::from_str(&tools.call(tool, &project).unwrap().text).unwrap()
            };
            let summary = read("oxy_project");
            let valid = read("oxy_validate");
            for key in ["folder", "saved", "note"] {
                answer.as_object_mut().unwrap().remove(key);
            }
            assert_eq!(summary, answer);
            // In folders from the start, with none yet and no script.
            assert_eq!(
                (&summary["layout"], &summary["folders"], &summary["scripts"]),
                (&json!("tree"), &json!([]), &json!([]))
            );
            assert_eq!(valid, json!({"valid": true}));
            let (opened, migrated) = persistence::load_project_lazy_report(&file).unwrap();
            assert_eq!(migrated, None);
            assert_eq!(opened.scenes.len(), 1);
            assert_eq!(opened.scenes[0].kind, scene_kind);
            assert_eq!(opened.start_scene, opened.scenes[0].id);
            // The editor's Novo projeto, as its first Salvar writes it (in folders, see
            // conversion::convert), is the same file, and neither writes anything else.
            let editor = dir.join(format!("Editor {kind}"));
            let created = editing::blank_project(" Corrida ", scene_kind).unwrap();
            let first = conversion::convert(
                &editor.join(persistence::PROJECT_FILE),
                &created,
                Some(&mut TextureCache::default()),
                &mut persistence::KnownFiles::default(),
                conversion::Who::Person,
            )
            .unwrap();
            assert!(first.summary.is_none() && first.backup.is_none());
            assert_eq!(document(&file)["layout"], "Tree");
            assert_eq!(
                document(&file),
                document(&editor.join(persistence::PROJECT_FILE))
            );
            assert_eq!(walk(&folder), [file]);
            assert_eq!(walk(&editor), [editor.join(persistence::PROJECT_FILE)]);
        }
        // The first scene may take a name of its own.
        let folder = dir.join("Plataformas");
        let output = tools
            .call(
                "oxy_new_project",
                &json!({"folder": folder.display().to_string(), "name": "Plataformas",
                        "scene": {"kind": "2d", "name": " Fase 1 "}}),
            )
            .unwrap();
        let answer: Json = serde_json::from_str(&output.text).unwrap();
        assert_eq!(answer["scenes"][0]["name"], "Fase 1");
        assert_eq!(answer["scenes"][0]["kind"], "2d");
        assert!(walk(&engine).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_new_project_refuses_unsafe_folders_before_writing() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-new-{}", new_id()));
        let engine = dir.join("OXY Engine");
        std::fs::create_dir_all(&engine).unwrap();
        let engine_named = format!("pasta da OXY Engine ({})", engine.display());
        let occupied = dir.join("Ocupada");
        std::fs::create_dir_all(&occupied).unwrap();
        std::fs::write(occupied.join("nota.txt"), b"de outra pessoa").unwrap();
        let existing = dir.join("Existente");
        let project = editing::blank_project("Antigo", SceneKind::TwoD).unwrap();
        persistence::save_project(&existing.join(persistence::PROJECT_FILE), &project).unwrap();
        let before = walk(&dir);
        let mut tools = Tools {
            player: Some(engine.join(export::PLAYER_EXE)),
            ..Default::default()
        };
        let new = dir.join("Novo").display().to_string();
        let at = |folder: &Path| json!({"folder": folder, "name": "Novo", "scene": {"kind": "3d"}});
        for (args, expected) in [
            (
                json!({"name": "Novo", "scene": {"kind": "3d"}}),
                "Informe folder",
            ),
            (
                json!({"folder": new, "scene": {"kind": "3d"}}),
                "Informe name",
            ),
            (json!({"folder": new, "name": "Novo"}), "Informe scene"),
            (
                json!({"folder": new, "name": "Novo", "scene": {"kind": "4d"}}),
                "scene.kind inválido",
            ),
            (
                json!({"folder": new, "name": "Novo", "scene": {"kind": "3d", "nome": "A"}}),
                "campo `nome` desconhecido",
            ),
            (
                json!({"folder": new, "name": " ", "scene": {"kind": "3d"}}),
                "Informe um nome para o projeto",
            ),
            (
                json!({"folder": new, "name": "Novo", "scene": {"kind": "3d", "name": " "}}),
                "Informe um nome para a cena",
            ),
            (at(Path::new("Projetos")), "caminho completo da pasta"),
            (at(Path::new(r"\\servidor\projetos")), "rede"),
            (at(Path::new("//servidor/projetos")), "rede"),
            (at(Path::new(r"\\?\C:\Projetos")), "dispositivo"),
            (at(Path::new(r"C:\")), "raiz de um disco"),
            (at(&engine.join("Novo")), engine_named.as_str()),
            (at(&occupied), "outros arquivos"),
            (at(&existing), "Já existe um projeto"),
            (
                at(&dir.join("Novo").join(persistence::PROJECT_FILE)),
                "não o arquivo project.oxy.json",
            ),
        ] {
            let error = tools.call("oxy_new_project", &args).unwrap_err();
            assert!(error.contains(expected), "{args}: {error}");
        }
        assert_eq!(walk(&dir), before, "nothing was written");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The parkour build's frictions on files: scenes and clicks by name, summaries that name
    /// what nodes name, who references an object and keyframes in degrees.
    #[test]
    fn files_take_scenes_and_clicks_by_name_and_read_names_and_references() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-names-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Nomes", SceneKind::ThreeD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        // The menu's Jogar opens the track, both named; the tool's scene is a name too.
        let applied = call(
            "oxy_apply",
            json!({"scene": "cena 3d", "commands": [
                {"op": "create_scene", "name": "Menu", "kind": "3d"},
                {"op": "set_start_scene", "scene": "menu"},
                {"op": "create_entity", "kind": {"type": "ui", "element": "Button"},
                 "name": "Jogar", "scene": "Menu"},
                {"op": "add_node", "entity": "$2", "scene": "Menu", "operation": "event.click"},
                {"op": "add_node", "entity": "$2", "scene": "Menu", "operation": "action.scene",
                 "params": {"scene": "CENA 3D"}},
                {"op": "connect", "entity": "$2", "scene": "Menu", "from_node": "$3",
                 "from_port": "exec", "to_node": "$4", "to_port": "exec"},
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Resultado"},
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Controle"},
                {"op": "add_node", "entity": "$7", "operation": "action.component",
                 "params": {"component": "visible", "enabled": false,
                            "target": {"Object": "$6"}}},
                {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                 "name": "Disco"},
                {"op": "set_clip", "entity": "$9", "name": "Giro", "duration": 4.0, "tracks": [
                    {"keyframes": [{"time": 0.0}, {"time": 1.0, "rotation": [0.0, 90.0, 0.0]}]}]},
                {"op": "rename_scene", "scene": "Cena 3D", "name": "Pista"},
            ]}),
        )
        .unwrap();
        let id = |command: &str| {
            applied["created"][command][0]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let (menu, panel, control) = (id("0"), id("6"), id("7"));
        let saved = persistence::load_project(&file).unwrap();
        let track = saved.scenes[0].id.clone();
        assert_eq!(saved.start_scene, menu);
        let button = saved.scene(&menu).unwrap().entity(&id("2")).unwrap();
        assert_eq!(
            button.graph.nodes[1].text("scene"),
            track,
            "stored as the ID"
        );

        let tree = call("oxy_scene", json!({"scene": "MENU"})).unwrap();
        assert_eq!(tree["objects"][0]["name"], "Jogar");
        let read = call("oxy_entity", json!({"scene": "pista", "id": panel})).unwrap();
        assert_eq!(
            read["referenced_by"],
            json!([{"scene": {"id": track, "name": "Pista"}, "entity": control,
                    "name": "Controle", "role": "action.component",
                    "node": "action.component(visible → Resultado)", "param": "target"}])
        );
        let logic = call(
            "oxy_entity",
            json!({"scene": "Pista", "id": control, "fields": ["graph.nodes"]}),
        )
        .unwrap();
        assert_eq!(
            logic["graph"]["nodes"]["action.component(visible → Resultado)"]["params"]["target"],
            json!({"Object": panel, "name": "Resultado"})
        );
        let jump = call(
            "oxy_entity",
            json!({"scene": "Menu", "id": id("2"), "fields": ["graph.edges"]}),
        )
        .unwrap();
        assert_eq!(
            jump["graph"]["edges"],
            json!(["event.click.exec -> action.scene(Pista).exec"])
        );
        let clips = call(
            "oxy_entity",
            json!({"scene": "Pista", "id": id("9"), "fields": ["clips"]}),
        )
        .unwrap();
        let keyframes = &clips["clips"][0]["tracks"][0]["keyframes"];
        assert_eq!(keyframes[1]["rotation_degrees"], json!([0.0, 90.0, 0.0]));
        // The stored rotation stays in radians.
        let radians = keyframes[1]["transform"]["rotation"][1].as_f64().unwrap();
        assert!(
            (radians - std::f64::consts::FRAC_PI_2).abs() < 1e-4,
            "{radians}"
        );

        // A click by name, and one on an object of another scene.
        let report = call(
            "oxy_simulate",
            json!({"seconds": 1.0, "ui": false, "inputs": [
                {"type": "click", "at": 0.1, "entity": "resultado"},
                {"type": "click", "at": 0.2, "entity": "Jogar"},
            ], "until": {"scene_change": "pista"}}),
        )
        .unwrap();
        assert_eq!(report["stopped_at"]["reason"], "scene_change", "{report}");
        assert_eq!(report["stopped_at"]["time"], 0.2167);
        assert_eq!(
            report["logs"][0]["text"],
            "Clique ignorado: Resultado não está na cena atual (Menu)."
        );
        let report = call(
            "oxy_simulate",
            json!({"seconds": 0.1, "ui": false, "scene": "Pista"}),
        )
        .unwrap();
        assert_eq!(report["start_scene"], track);
        for (tool, args, expected) in [
            (
                "oxy_simulate",
                json!({"seconds": 1.0, "inputs": [{"type": "click", "at": 0.1,
                                                    "entity": "Sair"}]}),
                "click: \"Sair\" não é o ID nem o nome de um objeto do projeto".to_owned(),
            ),
            (
                "oxy_scene",
                json!({"scene": "Fase 9"}),
                format!(
                    "scene recebeu \"Fase 9\", que não é o ID nem o nome de uma cena do \
                     projeto. Cenas: [{{\"id\":\"{track}\",\"name\":\"Pista\"}},\
                     {{\"id\":\"{menu}\",\"name\":\"Menu\"}}]"
                ),
            ),
            (
                "oxy_apply",
                json!({"scene": "Menu", "commands": [{"op": "add_node", "entity": id("2"),
                       "operation": "value.scene", "params": {"scene": "Fase 9"}}]}),
                "O parâmetro scene do nó value.scene recebeu \"Fase 9\"".to_owned(),
            ),
        ] {
            let error = call(tool, args).unwrap_err();
            assert!(error.contains(&expected), "{tool}: {error}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_take_objects_by_name_in_reads_and_in_the_bots_points() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-objects-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Objetos", SceneKind::ThreeD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let applied = call(
            "oxy_apply",
            json!({"commands": [
                {"op": "create_entity", "kind": {"type": "preset", "preset": "first_person"},
                 "name": "Herói"},
                {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                 "name": "Balsa", "position": [0.0, -0.5, -3.0]},
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Gatilho"},
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Gatilho"},
            ]}),
        )
        .unwrap();
        let id = |command: &str| {
            applied["created"][command][0]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let (hero, ferry) = (id("0"), id("1"));
        let read = call("oxy_entity", json!({"id": "herói", "fields": ["name"]})).unwrap();
        assert_eq!(read, json!({"id": hero, "name": "Herói"}));
        let both = call(
            "oxy_entity",
            json!({"ids": ["Balsa", hero], "fields": ["name"]}),
        )
        .unwrap();
        assert_eq!(both["objects"][0]["id"], json!(ferry));
        let error = call("oxy_entity", json!({"id": "gatilho"})).unwrap_err();
        assert!(
            error.starts_with("id: há 2 objetos chamados \"gatilho\" na cena Cena 3D; use o ID: ")
                && error.contains(&id("2"))
                && error.contains(&id("3")),
            "{error}"
        );
        let tree = call("oxy_scene", json!({"root": "Herói"})).unwrap();
        assert_eq!(tree["root"]["id"], json!(hero));
        // The bot's character, its points' objects and its wait_for, as the other inputs.
        let report = call(
            "oxy_simulate",
            json!({"seconds": 0.5, "ui": false, "watch": ["Balsa"],
                   "bot": {"entity": "herói", "path": [
                       {"object": "balsa", "at": [0.0, 0.0, 0.0],
                        "wait_for": {"object": "BALSA", "within": 10.0, "height": 10.0}}]}}),
        )
        .unwrap();
        assert_eq!(report["bot"]["entity"]["id"], json!(hero));
        assert_eq!(report["watched"][0]["id"], json!(ferry));
        let error = call(
            "oxy_simulate",
            json!({"seconds": 0.5, "bot": {"entity": hero, "path": [
                [0.0, 0.0, 0.0], {"at": [0.0, 0.0, -2.0], "wait_for": {"object": "Gatilho"}}]}}),
        )
        .unwrap_err();
        assert!(
            error.starts_with(
                "bot: wait_for.object do ponto 1 do caminho (o 2º): há 2 objetos chamados \
                 \"Gatilho\" na cena Cena 3D; use o ID: "
            ),
            "{error}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// oxy_catalog's studio section: in the catalog without options and alone with studio,
    /// with the screenshots' limits the renderer sets.
    #[test]
    fn the_catalog_tells_the_studio_ranges() {
        let catalog = |args: Json| -> Result<Json, String> {
            Tools::default()
                .call("oxy_catalog", &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let alone = catalog(json!({"studio": true})).unwrap();
        assert_eq!(alone.as_object().unwrap().len(), 1, "{alone}");
        let studio = &alone["studio"];
        assert_eq!(studio["mesh_edit"]["bevel_segments"], json!([1, 16]));
        assert_eq!(studio["paint"]["steps_max"], 64);
        assert_eq!(studio["screenshot"]["times_max"], 9);
        assert_eq!(studio["screenshot"]["side"], json!([16, 4096]));
        assert_eq!(
            studio["screenshot"]["displays"],
            json!(["textured", "solid", "wireframe"])
        );
        let whole = catalog(json!({})).unwrap();
        assert_eq!(whole["studio"], *studio);
        let error = catalog(json!({"studio": true, "nodes": true})).unwrap_err();
        assert!(
            error.contains("studio traz só a seção do Estúdio"),
            "{error}"
        );
        assert!(CATALOG_DESCRIPTION.contains("studio: true gives only it"));
        assert!(APPLY_DESCRIPTION.contains("ranges oxy_catalog studio lists"));
        // The batch limit, as the commands refuse it.
        let max = oxy_core::command::MAX_STUDIO_COMMANDS;
        assert_eq!(studio["batch_commands_max"], json!(max));
        assert!(APPLY_DESCRIPTION.contains(&format!("A batch takes up to {max} of these Estúdio")));
        let guide = include_str!("../../../docs/agentes-mcp.md");
        assert!(guide.contains(&format!("Um lote leva até {max} comandos do Estúdio")));
    }

    /// Every op the commands parse, read from serde's "unknown variant" message, has its
    /// paragraph in oxy_apply's description and in docs/agentes-mcp.md, so a new command comes
    /// documented.
    #[test]
    fn every_command_is_described_for_agents_and_in_the_guide() {
        let ops = oxy_core::studio::catalog::variants::<oxy_core::command::Command>();
        assert!(ops.len() > 60, "{ops:?}");
        for op in ["mesh_edit", "create_curve", "uv_edit", "paint", "edit_keys"] {
            assert!(ops.iter().any(|o| o == op), "{op}: {ops:?}");
        }
        let guide = include_str!("../../../docs/agentes-mcp.md");
        // In the description, as a command: its name and then its fields, the name a whole one
        // (connect is not described by disconnect {…}, texture not by set_texture {…}).
        let described = |text: &str, op: &str| {
            let form = format!("{op} {{");
            text.match_indices(&form).any(|(at, _)| {
                !text[..at]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            })
        };
        assert!(described("- connect {entity}", "connect"));
        assert!(!described("connect, disconnect {entity}", "connect"));
        let mut missing = Vec::new();
        for op in &ops {
            if !described(APPLY_DESCRIPTION, op) {
                missing.push(format!("APPLY_DESCRIPTION: {op}"));
            }
            // In the guide, in code: `op {…}` or `op`.
            if !(guide.contains(&format!("`{op} ")) || guide.contains(&format!("`{op}`"))) {
                missing.push(format!("docs/agentes-mcp.md: {op}"));
            }
        }
        assert!(missing.is_empty(), "{missing:#?}");
    }

    /// docs/agentes-mcp.md lists every tool in its table, so a new tool comes with its row and
    /// a removed one takes it away.
    #[test]
    fn the_agents_guide_lists_every_tool() {
        let guide = include_str!("../../../docs/agentes-mcp.md");
        let table = guide
            .split("\n## Ferramentas")
            .nth(1)
            .and_then(|rest| rest.split("\n## ").next())
            .unwrap();
        let listed: Vec<&str> = table
            .lines()
            .filter_map(|line| line.strip_prefix('|')?.split('|').next())
            .flat_map(|cell| cell.split(','))
            .filter_map(|name| name.trim().strip_prefix('`')?.strip_suffix('`'))
            .filter(|name| name.starts_with("oxy_"))
            .collect();
        let tools: Vec<String> = definitions()
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect();
        for tool in &tools {
            assert!(listed.contains(&tool.as_str()), "{tool} has no row");
        }
        for name in &listed {
            assert!(
                tools.iter().any(|tool| tool == name),
                "{name} is not a tool"
            );
        }
        assert_eq!(listed.len(), tools.len(), "{listed:?}");
    }

    #[test]
    fn status_tells_which_server_answers_and_descriptions_say_what_takes_names() {
        let server = server_info();
        assert_eq!(server["version"], export::engine_version());
        let build = server["build"].as_str().unwrap();
        assert!(build.len() == 16 && build.chars().all(|c| c.is_ascii_hexdigit()));
        let built = server["built_at"].as_str().unwrap();
        assert!(built.len() == 20 && built.ends_with('Z'), "{built}");
        assert_eq!(fingerprint(b"oxy"), fingerprint(b"oxy"));
        assert_ne!(fingerprint(b"oxy"), fingerprint(b"oxz"));
        assert_ne!(fingerprint(b""), fingerprint(&[0]), "the length counts");
        let at =
            |seconds: u64| utc(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds));
        assert_eq!(at(0), "1970-01-01T00:00:00Z");
        assert_eq!(at(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(at(1_791_939_723), "2026-10-14T01:02:03Z");
        let description = |name: &str| {
            definitions()
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"] == name)
                .unwrap()["description"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let status = description("oxy_status");
        for text in [
            "server says which oxy-mcp answers",
            "build (16 hex",
            "built_at",
        ] {
            assert!(status.contains(text), "{text}");
        }
        for scene in [SCENE, START_SCENE] {
            assert!(scene.contains("ID or") && scene.contains("name"), "{scene}");
        }
        assert!(SCENE.contains("[{id, name}]"));
        assert!(INPUTS.contains("by name") && INPUTS.contains("não está na cena atual"));
        assert!(INPUTS.contains("refused before the run"));
        assert!(PLAY_INPUTS.contains("clicked objects by ID or name"));
        for text in [
            "action.component(visible → Resultado)",
            "referenced_by",
            "each keyframe with rotation_degrees",
            "which update_entity refuses in keyframes",
            "unless an input connected to that param replaces it",
            "attribute.set(Aviso, value = \"3\"); a label still repeated ends in #N",
            "{\"Object\": \"<id>\", \"name\": \"Resultado\"}",
        ] {
            assert!(ENTITY_DESCRIPTION.contains(text), "{text}");
        }
        assert!(APPLY_DESCRIPTION.contains("it takes the scene's ID or its name"));
        assert!(CATALOG_DESCRIPTION.contains("a scene, an input_action or a variable"));
        let entity = schema("oxy_entity");
        let fields = entity["fields"]["description"].as_str().unwrap();
        assert!(fields.contains("camera_control camera_rig"), "{fields}");
        assert!(
            fields.contains("shape, as oxy_scene calls it, reads primitive"),
            "{fields}"
        );
        // Objects by name wherever a tool takes one.
        let text = |value: &Json| value.as_str().unwrap().to_owned();
        assert!(text(&entity["id"]["description"]).contains("by its ID or its name"));
        assert!(text(&entity["ids"]["description"]).contains("by ID or name"));
        let tree = schema("oxy_scene");
        assert!(text(&tree["root"]["description"]).contains("by ID or name"));
        let shot = schema("oxy_screenshot");
        for option in ["target", "ids"] {
            assert!(
                text(&shot[option]["description"]).contains("name"),
                "{option}"
            );
        }
        let simulate = schema("oxy_simulate");
        assert!(BOT.contains("Objects go by ID, by name"));
        assert!(text(&simulate["watch"]["description"]).contains("by ID, name"));
        assert!(text(&simulate["spawn"]["description"]).contains("by ID, name"));
        let stops = &simulate["until"]["properties"];
        for field in [
            &stops["attribute"]["properties"]["entity"],
            &stops["entity_absent"],
            &stops["event"]["properties"]["object"],
        ] {
            assert!(
                text(&field["description"]).contains("by ID, name"),
                "{field}"
            );
        }
        let until = &simulate["until"]["properties"]["scene_change"]["description"];
        assert!(until.as_str().unwrap().contains("by its ID or name"));
        let play = schema("oxy_play");
        assert!(
            play["scene"]["description"]
                .as_str()
                .unwrap()
                .contains("by its ID or name")
        );
    }

    #[test]
    fn files_scene_backgrounds_are_set_by_command_and_read_with_the_scene() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-background-{}", new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Céus", SceneKind::ThreeD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        assert_eq!(call("oxy_scene", json!({})).unwrap()["background"], "sky");
        // Without scene, the tool's scene; a new 2D scene keeps the dark color.
        call(
            "oxy_apply",
            json!({"commands": [
                {"op": "set_scene_background", "background": {"color": [0.2, 0.4, 0.6, 1.0]}},
                {"op": "create_scene", "name": "Mapa", "kind": "2d"},
                {"op": "create_scene", "name": "Fase 2", "kind": "3d"},
            ]}),
        )
        .unwrap();
        let summary = call("oxy_project", json!({})).unwrap();
        let backgrounds: Vec<&Json> = summary["scenes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| &s["background"])
            .collect();
        assert_eq!(
            backgrounds,
            [
                &json!({"color": [0.2, 0.4, 0.6, 1.0]}),
                &json!({"color": [0.068, 0.068, 0.072, 1.0]}),
                &json!("sky"),
            ]
        );
        let saved = persistence::load_project(&file).unwrap();
        assert_eq!(saved.scenes[1].background, None, "2D: none in the file");
        // The sky is refused in 2D, with the scene named, and nothing changes.
        let error = call(
            "oxy_apply",
            json!({"scene": "Mapa", "commands": [
                {"op": "set_scene_background", "background": "default"},
                {"op": "set_scene_background", "background": "sky"},
            ]}),
        )
        .unwrap_err();
        assert!(
            error.contains("Comando 1 (set_scene_background, o 2º do lote)")
                && error.contains("Mapa: o Céu da OXY é só para cenas 3D"),
            "{error}"
        );
        let error = call(
            "oxy_apply",
            json!({"commands": [{"op": "set_scene_background",
                                 "background": {"color": [0.2, 0.4, 0.6, 0.5]}}]}),
        )
        .unwrap_err();
        assert!(error.contains("opaca"), "{error}");
        assert_eq!(persistence::load_project(&file).unwrap(), saved);
        // default gives a 3D scene the sky back.
        call(
            "oxy_apply",
            json!({"commands": [{"op": "set_scene_background", "background": "default"}]}),
        )
        .unwrap();
        assert_eq!(call("oxy_scene", json!({})).unwrap()["background"], "sky");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_answer_created_in_command_order_with_one_separator_and_scenes_by_placeholder() {
        let dir =
            std::env::temp_dir().join(format!("oxy-mcp-orders-{}", oxy_core::document::new_id()));
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Ordem", SceneKind::ThreeD).unwrap();
        let start_name = project.scenes[0].name.clone();
        persistence::save_project(&file, &project).unwrap();
        // The folder as agents often write it, with forward slashes.
        let project_arg = dir.display().to_string().replace('\\', "/");
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<String, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools.call(tool, &args).map(|output| output.text)
        };
        let mut commands = vec![
            json!({"op": "create_scene", "name": "Pista", "kind": "3d"}),
            json!({"op": "create_entity", "scene": "Pista", "kind": {"type": "group"},
                   "name": "Controle"}),
            // No scene: the placeholder's object is in the Pista.
            json!({"op": "add_node", "entity": "$1", "operation": "event.scene_start"}),
            json!({"op": "create_entity", "scene": "Pista", "kind": {"type": "shape",
                   "shape": "Cube"}, "name": "Área"}),
            json!({"op": "add_component", "entity": "$3", "component": "sensor3d"}),
            json!({"op": "update_entity", "entity": "$3", "patch": {"physics3d": {"filter": {
                   "category": ["Áreas"], "mask": ["Personagens"]}}}}),
        ];
        for n in 0..6 {
            commands.push(json!({"op": "create_entity", "scene": "Pista",
                                 "kind": {"type": "group"}, "name": format!("Grupo {n}")}));
        }
        let text = call("oxy_apply", json!({"commands": commands})).unwrap();
        // created keeps the commands' order: "6" … "9" before "10" and "11".
        let keys: Vec<usize> = ["\"1\":", "\"2\":", "\"9\":", "\"10\":", "\"11\":"]
            .iter()
            .map(|key| text.find(key).unwrap_or_else(|| panic!("{key}: {text}")))
            .collect();
        assert!(keys.windows(2).all(|w| w[0] < w[1]), "{text}");
        let answer: Json = serde_json::from_str(&text).unwrap();
        // One kind of separator in the paths, whatever the argument used.
        for key in ["saved", "previous_version"] {
            let path = answer[key].as_str().unwrap();
            if cfg!(windows) {
                assert!(!path.contains('/'), "{key}: {path}");
            }
            assert!(Path::new(path).exists(), "{key}: {path}");
        }
        let area = answer["created"]["3"][0]["id"].as_str().unwrap().to_owned();
        let control = answer["created"]["1"][0]["id"].as_str().unwrap().to_owned();
        let read: Json = serde_json::from_str(
            &call(
                "oxy_entity",
                json!({"scene": "Pista", "id": area, "fields": ["physics3d.filter"]}),
            )
            .unwrap(),
        )
        .unwrap();
        let filter = &read["physics3d"]["filter"];
        assert_eq!(
            (&filter["category"], &filter["mask"]),
            (&json!(4), &json!(2))
        );
        assert_eq!(
            (&filter["category_groups"], &filter["mask_groups"]),
            (&json!(["Áreas"]), &json!(["Personagens"]))
        );
        let brief: Json = serde_json::from_str(
            &call("oxy_entity", json!({"scene": "Pista", "id": control})).unwrap(),
        )
        .unwrap();
        assert_eq!(brief["graph"]["nodes"].as_object().unwrap().len(), 1);
        // Later, without scene, the ID alone uses the start scene, and the error says so.
        let error = call(
            "oxy_apply",
            json!({"commands": [{"op": "add_node", "entity": control, "operation": "event.step"}]}),
        )
        .unwrap_err();
        assert!(
            error.contains(&format!(
                "Controle não existe na cena {start_name} (a do comando); ele está na cena Pista: \
                 passe scene"
            )),
            "{error}"
        );
        assert!(!error.contains(&control), "{error}");
        std::fs::remove_dir_all(dir).unwrap();
        for text in [
            "keys in command order, \"2\" before \"10\"",
            "is a placeholder of an object, uses that object's scene",
            "(a do comando); ele está na cena Pista: passe scene",
            "as bits or as a list of the collision group names oxy_project lists",
            "oxy_entity shows category_groups and mask_groups beside the bits",
            "filter?: {category?, mask?}",
        ] {
            assert!(APPLY_DESCRIPTION.contains(text), "{text}");
        }
        assert!(ENTITY_DESCRIPTION.contains("add category_groups and mask_groups"));
    }

    /// A project of the tree layout in `dir`: the image `Imagens/Pedra.png` on a box and the
    /// model `Torre`, saved and placed; then the image is renamed and the model moved outside
    /// OXY.
    fn moved_outside(dir: &Path) {
        let image = oxy_core::painting::PaintImage::new(2, 2, [200, 40, 40, 255])
            .unwrap()
            .to_png()
            .unwrap();
        std::fs::create_dir_all(dir.join("Imagens")).unwrap();
        std::fs::write(dir.join("Imagens/Pedra.png"), image).unwrap();
        let mut project = editing::blank_project("Pastas", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        let scene = project.start_scene.clone();
        let stone = new_id();
        project.assets.push(Asset {
            id: stone.clone(),
            name: "Pedra".into(),
            path: "Imagens/Pedra.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        let mut cube = Entity::new("Caixa", Some(Primitive::Cube));
        cube.material.texture = Some(stone);
        let tower = Entity::new("Torre", Some(Primitive::Cube));
        let tower_id = tower.id.clone();
        project.scenes[0].entities.extend([cube, tower]);
        let model = project.save_model(&scene, &tower_id, "Torre").unwrap();
        project.instantiate_model(&model, &scene).unwrap();
        persistence::save_project(&dir.join(persistence::PROJECT_FILE), &project).unwrap();
        oxy_core::fs_ops::move_no_replace(
            &dir.join("Imagens/Pedra.png"),
            &dir.join("Imagens/Rocha.png"),
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("Pista")).unwrap();
        oxy_core::fs_ops::move_no_replace(
            &dir.join("Torre.modelo.json"),
            &dir.join("Pista/Torre.modelo.json"),
        )
        .unwrap();
    }

    #[test]
    fn files_open_a_project_with_files_moved_outside_through_every_tool() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-open-{}", new_id()));
        moved_outside(&dir);
        let engine = dir.join("OXY Engine");
        std::fs::create_dir_all(&engine).unwrap();
        let player = engine.join(export::PLAYER_EXE);
        std::fs::write(&player, b"player de teste").unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools {
            player: Some(player),
            ..Default::default()
        };
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let missing = "Pedra (imagem): o arquivo Imagens/Pedra.png não existe na pasta do projeto; \
                       jogar e exportar ficam recusados enquanto o recurso for usado";
        let found = "Torre (modelo): o arquivo foi encontrado em Pista/Torre.modelo.json pelo ID \
                     que tem dentro (o projeto o tinha em Torre.modelo.json)";
        let told = |answer: &Json| -> Vec<String> {
            answer["open_warnings"]
                .as_array()
                .map(|lines| {
                    lines
                        .iter()
                        .map(|l| l.as_str().unwrap().to_owned())
                        .collect()
                })
                .unwrap_or_default()
        };
        // Reads: the summary, the validation, a simulation and the scripts.
        let summary = call("oxy_project", json!({})).unwrap();
        let lines = told(&summary);
        assert!(lines.contains(&found.to_owned()), "{lines:?}");
        assert!(lines.contains(&missing.to_owned()), "{lines:?}");
        assert!(
            lines
                .iter()
                .any(|l| l.contains("arquivo novo na pasta do projeto, Imagens/Rocha.png")),
            "{lines:?}"
        );
        let model = summary["assets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["kind"] == "Model")
            .unwrap()
            .clone();
        assert_eq!(model["path"], "Pista/Torre.modelo.json");
        // The summary says how each asset stands: the image whose file went is missing.
        let stone = summary["assets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == "Pedra")
            .unwrap();
        assert_eq!(stone["state"], "missing");
        // The validation tells it among its own warnings, once, as live.
        let validation = call("oxy_validate", json!({})).unwrap();
        assert_eq!(validation["valid"], true);
        assert!(
            validation["warnings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|w| w == missing),
            "{validation}"
        );
        assert!(!told(&validation).contains(&missing.to_owned()));
        let simulated = call("oxy_simulate", json!({"seconds": 0.1})).unwrap();
        assert!(told(&simulated).contains(&found.to_owned()), "{simulated}");
        let checked = call("oxy_scripts", json!({"action": "check"})).unwrap();
        assert!(told(&checked).contains(&found.to_owned()), "{checked}");
        // The export refuses the image the box uses, after opening the project.
        let games = dir.join("Jogos");
        let error = call(
            "oxy_export",
            json!({"destination": games.display().to_string()}),
        )
        .unwrap_err();
        assert!(
            error.contains("Pedra: o arquivo Imagens/Pedra.png não existe na pasta do projeto"),
            "{error}"
        );
        // Writes: what opening fixed goes to the files with the change.
        let applied = call(
            "oxy_apply",
            json!({"commands": [{"op": "create_entity", "kind": {"type": "group"}, "name": "Grupo"}]}),
        )
        .unwrap();
        assert!(told(&applied).contains(&found.to_owned()), "{applied}");
        let saved: Json =
            serde_json::from_slice(&std::fs::read(dir.join(persistence::PROJECT_FILE)).unwrap())
                .unwrap();
        let paths: Vec<&str> = saved["assets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["path"].as_str().unwrap())
            .collect();
        assert_eq!(
            paths,
            [
                "Imagens/Pedra.png",
                "Pista/Torre.modelo.json",
                "Imagens/Rocha.png"
            ]
        );
        // Outside the project: a file in its folder is the project's already.
        let elsewhere = std::env::temp_dir().join(format!("oxy-mcp-origem-{}", new_id()));
        std::fs::create_dir_all(&elsewhere).unwrap();
        let source = elsewhere.join("origem.png");
        std::fs::write(
            &source,
            std::fs::read(dir.join("Imagens/Rocha.png")).unwrap(),
        )
        .unwrap();
        let imported = call("oxy_import", json!({"path": source.display().to_string()})).unwrap();
        assert_eq!(imported["path"], "origem.png");
        assert!(told(&imported).contains(&missing.to_owned()), "{imported}");
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(elsewhere).unwrap();
    }

    #[test]
    fn files_do_not_write_a_project_the_editor_has_open() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-lock-{}", new_id()));
        moved_outside(&dir);
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
            let mut args = json!({"project": project_arg});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        };
        let create =
            json!({"commands": [{"op": "create_entity", "kind": {"type": "group"}, "name": "G"}]});
        let manifest = std::fs::read(dir.join(persistence::PROJECT_FILE)).unwrap();
        let mut editor = oxy_core::project_lock::EditorLock::hold(&dir, false).unwrap();
        if cfg!(windows) {
            // An editor that allows agents and that this server did not find: the refusal says
            // that, not that the agents are off.
            editor.set_agents(true).unwrap();
            let error = call("oxy_apply", create.clone()).unwrap_err();
            assert_eq!(error, oxy_core::project_lock::EDITOR_OPEN_WITH_AGENTS);
            assert!(
                error.contains("não encontrou o canal desse editor"),
                "{error}"
            );
            editor.set_agents(false).unwrap();
            let error = call("oxy_apply", create.clone()).unwrap_err();
            assert_eq!(error, oxy_core::project_lock::EDITOR_OPEN);
            assert_eq!(
                std::fs::read(dir.join(persistence::PROJECT_FILE)).unwrap(),
                manifest
            );
            let script =
                json!({"action": "write", "path": "Pista/porta.luau", "text": "return {}"});
            let error = call("oxy_scripts", script).unwrap_err();
            assert_eq!(error, oxy_core::project_lock::EDITOR_OPEN);
            assert!(!dir.join("Pista/porta.luau").exists());
            // An edit is a write: refused while the editor has the project, the file as it was.
            std::fs::create_dir_all(dir.join("Pista")).unwrap();
            std::fs::write(dir.join("Pista/marco.luau"), "return {}\n").unwrap();
            let edit = json!({"action": "edit", "path": "Pista/marco.luau",
                              "edits": [{"old": "{}", "new": "{ a = 1 }"}]});
            let error = call("oxy_scripts", edit).unwrap_err();
            assert_eq!(error, oxy_core::project_lock::EDITOR_OPEN);
            assert_eq!(
                std::fs::read_to_string(dir.join("Pista/marco.luau")).unwrap(),
                "return {}\n"
            );
            let error = call("oxy_scripts", json!({"action": "vscode"})).unwrap_err();
            assert_eq!(error, oxy_core::project_lock::EDITOR_OPEN);
            // Reading is still allowed.
            call("oxy_project", json!({})).unwrap();
            call("oxy_scripts", json!({"action": "check"})).unwrap();
        }
        drop(editor);
        call("oxy_apply", create.clone()).unwrap();
        assert!(
            !dir.join(oxy_core::project_lock::AGENT_LOCK).exists(),
            "the agent's lock goes after the write"
        );
        assert!(dir.join(".oxy/agente/project.oxy.json.bak").is_file());
        if cfg!(windows) {
            // Another agent's write that ends in a moment is waited for, not refused.
            let other = AgentLock::hold(&dir, "oxy_import").unwrap();
            let release = std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                drop(other);
            });
            let start = std::time::Instant::now();
            call("oxy_apply", create).unwrap();
            assert!(start.elapsed() >= std::time::Duration::from_millis(250));
            release.join().unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A project saved in `dir`, without objects, with the oxy_scripts and oxy_validate calls of
    /// a server whose type check finds `luau_lsp`: on files, and live through an editor stand-in
    /// (see [`fake_editor_with`]) whose status names that folder.
    fn typed_project(dir: &Path, luau_lsp: LuauLsp) -> (Tools, Tools, String) {
        std::fs::create_dir_all(dir).unwrap();
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Tipos", SceneKind::ThreeD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let agents = dir.join(".agentes");
        let status = json!({"project": {"name": "Tipos", "path": file.display().to_string()}});
        fake_editor_with(
            &agents,
            None,
            None,
            serde_json::to_value(&project).unwrap(),
            status,
        );
        let files = Tools {
            luau_lsp: luau_lsp.clone(),
            ..Tools::default()
        };
        let live = Tools {
            agents_dir: Some(agents),
            luau_lsp,
            ..Tools::default()
        };
        (files, live, dir.display().to_string())
    }

    /// `tool` called with `args`, on the project `project` when there is one.
    fn typed_call(tools: &mut Tools, project: Option<&str>, tool: &str, args: Json) -> Json {
        let mut args = args;
        if let Some(project) = project {
            args["project"] = json!(project);
        }
        serde_json::from_str(&tools.call(tool, &args).unwrap().text).unwrap()
    }

    #[test]
    fn the_type_check_comes_from_this_server_on_files_and_live_and_never_blocks() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-tipos-{}", new_id()));
        let why = "luau-lsp was not found: in this test";
        let (mut files, mut live, project) = typed_project(&dir, LuauLsp::Not(why.into()));
        let on_files = Some(project.as_str());
        // No script: nothing to say about types.
        let valid = typed_call(&mut files, on_files, "oxy_validate", json!({}));
        assert_eq!(valid, json!({"valid": true}));
        // Nor in a check of no script, both ways: the engine's `types_unavailable: true` goes.
        for (tools, target) in [(&mut files, on_files), (&mut live, None)] {
            let checked = typed_call(tools, target, "oxy_scripts", json!({"action": "check"}));
            assert_eq!(checked["ok"], true, "{checked}");
            assert_eq!(checked["checked"], json!([]), "{checked}");
            assert!(
                checked.get("types").is_none() && checked.get("types_unavailable").is_none(),
                "{checked}"
            );
        }
        // On files: written all the same, with why types were not checked, for each action
        // that checks; the engine's own check stays as it was.
        let script = "local M = {}\nfunction M.on_start(self)\n    print(self.name)\nend\n\
                      return M\n";
        let written = typed_call(
            &mut files,
            on_files,
            "oxy_scripts",
            json!({"action": "write", "path": "Pista/porta.luau", "text": script}),
        );
        assert_eq!(written["created"], true);
        assert_eq!(written["types_unavailable"], why, "{written}");
        assert!(written.get("types").is_none());
        let edited = typed_call(
            &mut files,
            on_files,
            "oxy_scripts",
            json!({"action": "edit", "path": "pista/porta.luau",
                   "edits": [{"old": "self.name", "new": "self.name, 1"}]}),
        );
        assert_eq!(edited["types_unavailable"], why, "{edited}");
        for args in [
            json!({"action": "check"}),
            json!({"action": "check", "path": "Pista/porta.luau"}),
            json!({"action": "check", "path": "Pista/porta.luau", "text": "return {}\n"}),
        ] {
            let checked = typed_call(&mut files, on_files, "oxy_scripts", args);
            assert_eq!(checked["ok"], true);
            assert_eq!(checked["checker"]["name"], "oxy");
            assert_eq!(checked["types_unavailable"], why, "{checked}");
        }
        let read = typed_call(
            &mut files,
            on_files,
            "oxy_scripts",
            json!({"action": "read", "path": "Pista/porta.luau"}),
        );
        assert!(read.get("types_unavailable").is_none() && read.get("types").is_none());
        let validation = typed_call(&mut files, on_files, "oxy_validate", json!({}));
        assert_eq!(validation["valid"], true);
        assert_eq!(validation["types_unavailable"], why, "{validation}");
        // Live: the editor answers its check (types_unavailable: true, never running luau-lsp),
        // and this server puts its own type check in place, on the folder the status names.
        let checked = typed_call(&mut live, None, "oxy_scripts", json!({"action": "check"}));
        assert_eq!(checked["checked"], json!(["Pista/porta.luau"]));
        assert_eq!(checked["types_unavailable"], why, "{checked}");
        let written = typed_call(
            &mut live,
            None,
            "oxy_scripts",
            json!({"action": "write", "path": "Pista/outro.luau", "text": "return {}\n"}),
        );
        assert_eq!(written["created"], true);
        assert_eq!(written["types_unavailable"], why, "{written}");
        let validation = typed_call(&mut live, None, "oxy_validate", json!({}));
        assert_eq!(validation["types_unavailable"], why, "{validation}");
        // A project the editor has not saved: why, from the status without a path.
        let unsaved = dir.join(".sem-pasta");
        fake_editor_with(
            &unsaved,
            None,
            None,
            serde_json::to_value(Project::new("Sem pasta")).unwrap(),
            json!({"project": {"name": "Sem pasta"}}),
        );
        let mut unsaved_live = Tools {
            agents_dir: Some(unsaved),
            luau_lsp: LuauLsp::Not(why.into()),
            ..Tools::default()
        };
        let validation = typed_call(&mut unsaved_live, None, "oxy_validate", json!({}));
        assert_eq!(validation["valid"], true);
        assert_eq!(
            validation["types_unavailable"],
            script_types::UNSAVED,
            "{validation}"
        );
        assert!(
            unsaved_live
                .call("oxy_scripts", &json!({"action": "check"}))
                .is_err()
        );
        // A luau-lsp found that does not start: why, with the checker found.
        let broken = script_types::Checker {
            path: dir.join("nao-existe.exe"),
            version: Some(script_types::MEASURED_VERSION.into()),
        };
        let mut found = Tools {
            luau_lsp: LuauLsp::Found(broken),
            ..Tools::default()
        };
        let checked = typed_call(
            &mut found,
            on_files,
            "oxy_scripts",
            json!({"action": "check"}),
        );
        let reason = checked["types_unavailable"].as_str().unwrap();
        assert!(
            reason.starts_with("luau-lsp could not be started"),
            "{reason}"
        );
        assert_eq!(checked["types"]["checker"]["version"], "1.70.1");
        assert_eq!(checked["ok"], true);
        // The descriptions say it.
        for text in [
            "types {checker {name: luau-lsp, version, path}, findings",
            "lint?",
            "types_unavailable: why",
            "never block",
            "OXY_LUAU_LSP",
        ] {
            assert!(SCRIPTS_DESCRIPTION.contains(text), "{text}");
        }
        let tools = definitions();
        let validate = tools
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "oxy_validate")
            .unwrap()["description"]
            .as_str()
            .unwrap();
        assert!(
            validate.contains("types or types_unavailable"),
            "{validate}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_type_check_runs_luau_lsp_on_files_and_live_when_one_is_named() {
        // Optional: only where OXY_LUAU_LSP names luau-lsp (the engine's package has it next
        // to this server).
        if std::env::var_os(script_types::ENV_VAR).is_none() {
            return;
        }
        let dir = std::env::temp_dir()
            .join(format!("oxy-mcp-tipos-reais-{}", new_id()))
            .join("Projeto Ação é 1");
        let (mut files, mut live, project) = typed_project(&dir, LuauLsp::Look);
        let on_files = Some(project.as_str());
        let good = "--!strict\nlocal M = {}\n\nfunction M.on_start(self: Object)\n    \
                    audio.play(\"Bipe\")\nend\n\nreturn M\n";
        let bad = good.replace("audio.play(", "audio.paly(");
        let path = "Fases/Fase ação/fase nova.luau";
        // A good script: no finding, the checker found by the variable, with its version.
        let written = typed_call(
            &mut files,
            on_files,
            "oxy_scripts",
            json!({"action": "write", "path": path, "text": good}),
        );
        assert!(written.get("types_unavailable").is_none(), "{written}");
        assert_eq!(written["types"]["findings"], json!([]), "{written}");
        assert_eq!(written["types"]["checker"]["name"], "luau-lsp");
        assert!(written["types"]["checker"]["version"].is_string());
        // A planted error: written all the same (the engine loads it), with the finding.
        let written = typed_call(
            &mut files,
            on_files,
            "oxy_scripts",
            json!({"action": "write", "path": path, "text": bad}),
        );
        assert_eq!(written["created"], false);
        let finding = written["types"]["findings"][0].as_str().unwrap();
        assert!(
            finding.starts_with("Fases/Fase ação/fase nova.luau:5: TypeError: Key 'paly'"),
            "{written}"
        );
        // An edit that fixes it: clean again.
        let edited = typed_call(
            &mut files,
            on_files,
            "oxy_scripts",
            json!({"action": "edit", "path": path,
                   "edits": [{"old": "audio.paly(", "new": "audio.play("}]}),
        );
        assert_eq!(edited["types"]["findings"], json!([]), "{edited}");
        // A text checked as the script, its file as it was.
        let checked = typed_call(
            &mut files,
            on_files,
            "oxy_scripts",
            json!({"action": "check", "path": path, "text": bad}),
        );
        assert_eq!(checked["types"]["findings"].as_array().unwrap().len(), 1);
        // The whole project, through oxy_validate: valid all the same.
        std::fs::write(dir.join("Pista.luau"), &bad).unwrap();
        let validation = typed_call(&mut files, on_files, "oxy_validate", json!({}));
        assert_eq!(validation["valid"], true);
        let findings = validation["types"]["findings"].as_array().unwrap();
        assert!(
            findings.len() == 1 && findings[0].as_str().unwrap().starts_with("Pista.luau:5:"),
            "{validation}"
        );
        // Live: the editor's answer completed by this server.
        let checked = typed_call(&mut live, None, "oxy_scripts", json!({"action": "check"}));
        assert!(checked.get("types_unavailable").is_none(), "{checked}");
        assert_eq!(checked["types"]["findings"].as_array().unwrap().len(), 1);
        let validation = typed_call(&mut live, None, "oxy_validate", json!({}));
        assert_eq!(validation["types"]["findings"].as_array().unwrap().len(), 1);
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    /// An editor stand-in on the live channel, with a project open: `hello` is the version its
    /// channel says when a connection opens and `announced` the one its file in `dir` says. It
    /// answers its status, sends `document` as its project, refuses every edit, echoes the
    /// method and parameters of an import, a console read or a test object's read and the method
    /// of anything else,
    /// for as long as the tests run.
    fn fake_editor(dir: &Path, hello: Option<&str>, announced: Option<&str>, document: Json) {
        let status = json!({"project": {"name": "Ao vivo"}});
        fake_editor_with(dir, hello, announced, document, status);
    }

    /// [`fake_editor`] whose `status` answers `status`; answers the parameters of every
    /// `status` it is asked, oldest first. Asked for `script_errors`, as the editor it adds the
    /// running test's errors to `play`.
    fn fake_editor_with(
        dir: &Path,
        hello: Option<&str>,
        announced: Option<&str>,
        document: Json,
        status: Json,
    ) -> std::sync::Arc<std::sync::Mutex<Vec<Json>>> {
        use std::io::{BufRead, BufReader, Write};
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let statuses = asked.clone();
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::fs::create_dir_all(dir).unwrap();
        let mut info = json!({"port": port, "token": "segredo", "project_name": "Ao vivo"});
        if let Some(version) = announced {
            info["version"] = json!(version);
        }
        std::fs::write(dir.join("editor-1.json"), info.to_string()).unwrap();
        let mut greeting = json!({"ok": true});
        if let Some(version) = hello {
            greeting["editor"] = json!(version);
        }
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { break };
                let mut writer = stream.try_clone().unwrap();
                let mut lines = BufReader::new(stream).lines();
                if lines.next().is_none() || writeln!(writer, "{greeting}").is_err() {
                    continue;
                }
                for line in lines {
                    let Ok(line) = line else { break };
                    let request: Json = serde_json::from_str(&line).unwrap();
                    let mut answer = match request["method"].as_str().unwrap() {
                        "status" => {
                            statuses.lock().unwrap().push(request["params"].clone());
                            let mut status = status.clone();
                            if request["params"]["script_errors"] == true {
                                status["play"] = json!({"running": true, "script_errors": [
                                    {"text": "Porta · Pista/porta.luau:3: …", "count": 2},
                                ]});
                            }
                            json!({"result": status})
                        }
                        "document" => json!({"result": document}),
                        // As the editor, on the folder its status names: oxy_scripts refused
                        // for a project not saved yet, its checks with types_unavailable.
                        "scripts" | "validate" => {
                            let root = status["project"]["path"]
                                .as_str()
                                .and_then(|path| Path::new(path).parent().map(Path::to_owned));
                            let answered = match (request["method"].as_str(), &root) {
                                (Some("validate"), root) => Ok(query::validation_in(
                                    &serde_json::from_value(document.clone()).unwrap(),
                                    root.as_deref(),
                                )),
                                (_, None) => Err("O projeto ainda não foi salvo numa pasta".into()),
                                (_, Some(root)) => script_files::Request::parse(&request["params"])
                                    .and_then(|asked| {
                                        script_files::answer(
                                            root,
                                            None,
                                            &asked,
                                            &mut HashSet::new(),
                                        )
                                        .map(|answer| answer.json)
                                    }),
                            };
                            match answered {
                                Ok(answer) => json!({"result": answer}),
                                Err(error) => json!({"error": error}),
                            }
                        }
                        "apply" => json!({"error": "Comando 1 (novo) não reconhecido"}),
                        "import" | "console" | "test_object" => json!({"result": {
                            "method": request["method"], "params": request["params"],
                        }}),
                        "screenshot" => json!({"result": {
                            "width": 4, "height": 2, "view": "perspective", "colliders": false,
                            "png_base64": "iVBORw0KGgo=",
                        }}),
                        method => json!({"result": {"method": method, "third": 1_f32 / 3.}}),
                    };
                    answer["id"] = request["id"].clone();
                    if writeln!(writer, "{answer}").is_err() {
                        break;
                    }
                }
            }
        });
        asked
    }

    #[test]
    fn only_oxy_status_asks_the_editor_for_the_tests_script_errors() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-erros-teste-{}", new_id()));
        let project = serde_json::to_value(Project::new("Ao vivo")).unwrap();
        let asked = fake_editor_with(
            &dir,
            None,
            None,
            project,
            json!({"project": {"name": "Ao vivo"}}),
        );
        let mut tools = Tools {
            agents_dir: Some(dir.clone()),
            ..Tools::default()
        };
        let mut call = |tool: &str, args: Json| -> Json {
            serde_json::from_str(&tools.call(tool, &args).unwrap().text).unwrap()
        };
        let described = definitions()
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "oxy_status")
            .unwrap()["description"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(described.contains("script_errors? (the test's, now, as oxy_simulate's"));
        let status = call("oxy_status", json!({}));
        assert_eq!(
            status["editors"][0]["play"]["script_errors"][0]["count"], 2,
            "{status}"
        );
        assert_eq!(
            asked.lock().unwrap().as_slice(),
            [json!({"scripts": true, "script_errors": true})]
        );
        // Finding the editor for another tool asks the bare status: no errors are worked out.
        asked.lock().unwrap().clear();
        call("oxy_scene", json!({}));
        call("oxy_console", json!({}));
        let statuses = asked.lock().unwrap().clone();
        assert!(!statuses.is_empty());
        assert!(
            statuses.iter().all(|params| params == &json!({})),
            "{statuses:?}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn oxy_play_inspect_reads_one_test_object_through_its_own_method() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-inspecionar-{}", new_id()));
        let project = serde_json::to_value(Project::new("Ao vivo")).unwrap();
        let asked = fake_editor_with(
            &dir,
            None,
            None,
            project,
            json!({"project": {"name": "Ao vivo"}}),
        );
        let mut tools = Tools {
            agents_dir: Some(dir.clone()),
            ..Tools::default()
        };
        let output = tools
            .call("oxy_play", &json!({"action": "inspect", "entity": "Porta"}))
            .unwrap();
        let answer: Json = serde_json::from_str(&output.text).unwrap();
        // Only the object goes, to a method of its own (not play, which waits for the person's
        // drag); finding the editor asked the bare status, with nothing worked out.
        assert_eq!(answer["method"], "test_object");
        assert_eq!(answer["params"], json!({"entity": "Porta"}));
        let statuses = asked.lock().unwrap().clone();
        assert!(
            statuses.iter().all(|params| params == &json!({})),
            "{statuses:?}"
        );
        let play = schema("oxy_play");
        let entity = play["entity"]["description"].as_str().unwrap();
        assert!(entity.contains("copies included"));
        assert!(entity.contains("Without it: {time, script_time} of every file"));
        // Without entity, the cost of every file, by the same method.
        let output = tools
            .call("oxy_play", &json!({"action": "inspect"}))
            .unwrap();
        let answer: Json = serde_json::from_str(&output.text).unwrap();
        assert_eq!(answer["method"], "test_object");
        assert_eq!(answer["params"], json!({"entity": null}));
        for text in [
            "pause and inspect work on any",
            "inspect answers {entity, time, state?, truncated?, script_time?}",
            "the cost since start or reload",
        ] {
            assert!(PLAY_DESCRIPTION.contains(text), "{text}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A project of the tree layout saved in `root`, as another project the person made: the
    /// image Textura.png, the script Pista/porta.luau and the model "Bloco", a cube that shows
    /// the texture and attaches the script. Answers the model's file.
    fn model_source(root: &Path) -> PathBuf {
        std::fs::create_dir_all(root.join("Pista")).unwrap();
        let png = oxy_core::painting::PaintImage::new(2, 2, [200, 40, 40, 255])
            .unwrap()
            .to_png()
            .unwrap();
        std::fs::write(root.join("Textura.png"), png).unwrap();
        std::fs::write(root.join("Pista/porta.luau"), "function on_click()\nend\n").unwrap();
        let mut project = editing::blank_project("Escalada", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        let texture = new_id();
        project.assets.push(Asset {
            id: texture.clone(),
            name: "Textura".into(),
            path: "Textura.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        let mut cube = Entity::new("Bloco", Some(Primitive::Cube));
        cube.material.texture = Some(texture);
        cube.scripts = vec![script::ScriptRef::new("Pista/porta.luau")];
        let cube_id = cube.id.clone();
        let scene = project.start_scene.clone();
        project.scenes[0].entities.push(cube);
        project.save_model(&scene, &cube_id, "Bloco").unwrap();
        persistence::save_project_with(root, &project, &mut persistence::KnownFiles::default())
            .unwrap();
        root.join("Bloco.modelo.json")
    }

    #[test]
    fn files_import_a_model_from_another_project_with_its_texture_and_script() {
        let base = std::env::temp_dir().join(format!("oxy-mcp-modelo-{}", new_id()));
        let model = model_source(&base.join("Escalada"));
        // An old project: the first write organizes it in folders, and the answer follows.
        let dir = base.join("Zumbis");
        let file = dir.join(persistence::PROJECT_FILE);
        let project = editing::blank_project("Zumbis", SceneKind::ThreeD).unwrap();
        persistence::save_project(&file, &project).unwrap();
        let project_arg = dir.display().to_string();
        let mut tools = Tools::default();
        let mut call = |extra: Json| on_files(&mut tools, &project_arg, "oxy_import", extra);
        let path = model.display().to_string();

        // Options images and sounds take are refused, before the project is read.
        let error = call(json!({"path": path, "apply_to": "Porta"})).unwrap_err();
        assert!(error.contains("place_model"), "{error}");
        let error = call(json!({"paths": [path]})).unwrap_err();
        assert!(
            error.contains("importe cada .modelo.json sozinho"),
            "{error}"
        );

        let imported = call(json!({"path": path})).unwrap();
        assert_eq!(imported["kind"], "model");
        assert_eq!(imported["name"], "Bloco");
        assert_eq!(imported["source_project"], "Escalada");
        assert!(imported["converted"].is_object(), "{imported}");
        assert!(imported["saved"].is_string() && imported["previous_version"].is_string());
        // Organized in folders: the paths are the ones the save gave.
        let model_path = imported["path"].as_str().unwrap().to_owned();
        assert!(model_path.ends_with("Bloco.modelo.json"), "{imported}");
        assert!(dir.join(&model_path).is_file(), "{model_path}");
        let texture = &imported["textures"][0];
        assert_eq!(
            (&texture["name"], &texture["how"]),
            (&json!("Textura"), &json!("copied"))
        );
        let texture_path = texture["path"].as_str().unwrap();
        assert!(!texture_path.starts_with("assets/"), "{imported}");
        assert!(dir.join(texture_path).is_file(), "{texture_path}");
        assert_eq!(
            imported["scripts"],
            json!([{"name": "Pista/porta.luau", "how": "copied"}])
        );
        assert!(dir.join("Pista/porta.luau").is_file());
        let (saved, _) = persistence::open_project(&file).unwrap();
        let asset = saved.asset(imported["asset"].as_str().unwrap()).unwrap();
        assert_eq!(
            (asset.kind, asset.name.as_str()),
            (AssetKind::Model, "Bloco")
        );

        // Again: the texture is the same image, so relinked; the name and the ID taken here.
        let again = call(json!({"path": path})).unwrap();
        assert_eq!(again["name"], "Bloco 2");
        assert_eq!(again["textures"][0]["how"], "relinked");
        assert_eq!(again["scripts"][0]["how"], "present");
        let warnings = again["warnings"].to_string();
        assert!(warnings.contains("Bloco 2"), "{warnings}");
        assert!(again.get("converted").is_none(), "{again}");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn files_a_model_with_a_folder_organizes_an_old_project_only_when_it_comes() {
        let base = std::env::temp_dir().join(format!("oxy-mcp-modelo-pasta-{}", new_id()));
        let model = model_source(&base.join("Escalada"));
        let path = model.display().to_string();
        let old = |name: &str| {
            let dir = base.join(name);
            let file = dir.join(persistence::PROJECT_FILE);
            let project = editing::blank_project(name, SceneKind::ThreeD).unwrap();
            persistence::save_project(&file, &project).unwrap();
            (dir, file)
        };
        let mut tools = Tools::default();

        // A file that is not there is refused before the project is organized in folders.
        let (dir, file) = old("Zumbis");
        let project_arg = dir.display().to_string();
        let saved = std::fs::read(&file).unwrap();
        let missing = base
            .join("Escalada/Blocoo.modelo.json")
            .display()
            .to_string();
        let error = on_files(
            &mut tools,
            &project_arg,
            "oxy_import",
            json!({"path": missing, "folder": "Modelos"}),
        )
        .unwrap_err();
        assert!(error.contains("Não foi possível abrir"), "{error}");
        assert!(!error.contains("organizado em pastas"), "{error}");
        assert_eq!(
            std::fs::read(&file).unwrap(),
            saved,
            "the project as it was"
        );
        assert!(!dir.join("Modelos").exists());

        // The model comes: the project is organized first, and the model and its image go in
        // the folder.
        let imported = on_files(
            &mut tools,
            &project_arg,
            "oxy_import",
            json!({"path": path, "folder": "Modelos"}),
        )
        .unwrap();
        assert!(imported["converted"].is_object(), "{imported}");
        assert_eq!(imported["path"], "Modelos/Bloco.modelo.json");
        assert!(dir.join("Modelos/Bloco.modelo.json").is_file());
        let texture = imported["textures"][0]["path"].as_str().unwrap();
        assert!(texture.starts_with("Modelos/"), "{imported}");
        assert!(dir.join(texture).is_file(), "{texture}");
        let (opened, _) = persistence::open_project(&file).unwrap();
        assert_eq!(opened.layout, Layout::Tree);

        // A save that fails takes the copies away again.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let dir = base.join("Pastas");
            let file = dir.join(persistence::PROJECT_FILE);
            let mut project = editing::blank_project("Pastas", SceneKind::ThreeD).unwrap();
            project.layout = Layout::Tree;
            std::fs::create_dir_all(&dir).unwrap();
            persistence::save_project_with(
                &file,
                &project,
                &mut persistence::KnownFiles::default(),
            )
            .unwrap();
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&file)
                .unwrap();
            let error = on_files(
                &mut tools,
                &dir.display().to_string(),
                "oxy_import",
                json!({"path": path}),
            )
            .unwrap_err();
            drop(held);
            assert!(!error.is_empty());
            assert!(!dir.join("Textura.png").exists(), "{error}");
            assert!(!dir.join("Pista").exists(), "{error}");
            let (opened, _) = persistence::open_project(&file).unwrap();
            assert!(
                !opened.assets.iter().any(|a| a.kind == AssetKind::Model),
                "{error}"
            );
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_model_import_goes_to_the_editor_that_has_the_project_open() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-modelo-vivo-{}", new_id()));
        let project = serde_json::to_value(Project::new("Ao vivo")).unwrap();
        fake_editor(&dir, None, None, project);
        let mut tools = Tools {
            agents_dir: Some(dir.clone()),
            ..Tools::default()
        };
        let path = r"C:\Jogos\Escalada\Bloco.modelo.json";
        let answer: Json = serde_json::from_str(
            &tools
                .call("oxy_import", &json!({"path": path, "folder": "Modelos"}))
                .unwrap()
                .text,
        )
        .unwrap();
        // The editor imports it (oxy_editor's import_model_agent), with the arguments as given.
        assert_eq!(answer["method"], "import");
        assert_eq!(answer["params"], json!({"path": path, "folder": "Modelos"}));
        // A refusal the arguments already show never reaches the editor.
        let error = tools
            .call("oxy_import", &json!({"path": path, "kind": "texture"}))
            .unwrap_err();
        assert!(error.contains("kind vale para PNG e WAV"), "{error}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn console_options_reach_the_editor_and_bad_ones_never_do() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-console-vivo-{}", new_id()));
        let project = serde_json::to_value(Project::new("Ao vivo")).unwrap();
        fake_editor(&dir, None, None, project);
        let mut tools = Tools {
            agents_dir: Some(dir.clone()),
            ..Tools::default()
        };
        let args = json!({"since": 7, "origin": "jogo", "limit": 5, "level": "warn",
                          "script": "Pista/porta.luau"});
        let answer: Json =
            serde_json::from_str(&tools.call("oxy_console", &args).unwrap().text).unwrap();
        // Every option the editor's ConsoleQuery reads, as given.
        assert_eq!(answer["method"], "console");
        assert_eq!(
            answer["params"],
            json!({"since": 7, "origin": "jogo", "limit": 5, "level": "warn",
                   "script": "Pista/porta.luau"})
        );
        // Absent options go as null, which the editor reads as not given.
        let answer: Json = serde_json::from_str(
            &tools
                .call("oxy_console", &json!({"level": "error"}))
                .unwrap()
                .text,
        )
        .unwrap();
        assert_eq!(answer["params"]["level"], "error");
        assert_eq!(answer["params"]["script"], Json::Null);
        assert_eq!(
            query::ConsoleQuery::parse(&answer["params"]).unwrap(),
            query::ConsoleQuery::parse(&json!({"level": "error"})).unwrap()
        );
        for (args, expected) in [
            (json!({"level": ["warn"]}), "level inválido"),
            (
                json!({"script": "../porta.luau"}),
                "caminho de script inválido",
            ),
        ] {
            let error = tools.call("oxy_console", &args).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn answers_from_an_editor_of_another_version_say_so() {
        let server = export::engine_version();
        let base = std::env::temp_dir().join(format!("oxy-mcp-versoes-{}", new_id()));
        let project = serde_json::to_value(Project::new("Ao vivo")).unwrap();
        let tools_in = |dir: &Path| Tools {
            agents_dir: Some(dir.to_owned()),
            ..Tools::default()
        };
        fn call(tools: &mut Tools, tool: &str, args: Json) -> Result<Json, String> {
            tools
                .call(tool, &args)
                .map(|output| serde_json::from_str(&output.text).unwrap())
        }
        let studio = json!({"what": "mesh", "entity": "e"});

        // An older editor: every answer that came from it says so, in one field.
        let dir = base.join("antigo");
        fake_editor(&dir, Some("0.0.1"), Some("0.0.1"), project.clone());
        let mut tools = tools_in(&dir);
        let status = call(&mut tools, "oxy_status", json!({})).unwrap();
        assert_eq!(status["server"]["version"], server);
        assert_eq!(status["editors"][0]["editor"], "0.0.1");
        let warning = status["editors"][0]["version_warning"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            warning,
            format!(
                "Versões diferentes: o editor é a OXY Engine 0.0.1 e este servidor MCP é a \
                 {server}. Um comando ou campo que só um dos dois conhece é recusado ou ignorado; \
                 use o oxy-mcp da pasta desse editor."
            )
        );
        assert!(status.get("version_warning").is_none(), "{status}");
        let tree = call(&mut tools, "oxy_scene", json!({})).unwrap();
        assert_eq!(tree["method"], "scene_tree");
        assert_eq!(tree["version_warning"], warning);
        // An answer made here from the editor's document says it too.
        let run = call(&mut tools, "oxy_simulate", json!({"seconds": 0.1})).unwrap();
        assert_eq!(run["version_warning"], warning);
        assert!(run["seconds"].as_f64().unwrap() > 0., "{run}");
        // An exact read keeps every digit of its floats.
        let exact = tools.call("oxy_studio", &studio).unwrap().text;
        let third = format!("{}", 1_f32 / 3.);
        assert!(exact.contains(&format!("\"third\":{third}")), "{exact}");
        let exact: Json = serde_json::from_str(&exact).unwrap();
        assert_eq!(exact["version_warning"], warning);
        // A refusal ends with it: it may be the very command the other version lacks.
        let rename = json!({"commands": [{"op": "rename_project", "name": "Novo"}]});
        let error = call(&mut tools, "oxy_apply", rename.clone()).unwrap_err();
        assert_eq!(
            error,
            format!("Comando 1 (novo) não reconhecido [{warning}]")
        );
        // An answer in plain text ends with it in brackets, and its image stays.
        let shot = tools.call("oxy_screenshot", &json!({})).unwrap();
        assert!(
            shot.text.starts_with("Vista do editor, 4×2"),
            "{}",
            shot.text
        );
        assert!(
            shot.text.ends_with(&format!(" [{warning}]")),
            "{}",
            shot.text
        );
        assert_eq!(shot.image.as_deref(), Some("iVBORw0KGgo="));
        // A call that reached no editor says nothing of versions.
        let catalog = call(&mut tools, "oxy_catalog", json!({"what": "api"}));
        assert!(!format!("{catalog:?}").contains("Versões diferentes"));

        // The same version: nothing is added, whatever the editor's file says.
        let dir = base.join("igual");
        fake_editor(&dir, Some(&server), Some("9.9.9"), project.clone());
        let mut tools = tools_in(&dir);
        let status = call(&mut tools, "oxy_status", json!({})).unwrap();
        assert_eq!(status["editors"][0]["editor"], server);
        assert!(status["editors"][0].get("version_warning").is_none());
        let tree = call(&mut tools, "oxy_scene", json!({})).unwrap();
        assert_eq!(tree.as_object().unwrap().len(), 2, "{tree}");
        let error = call(&mut tools, "oxy_apply", rename).unwrap_err();
        assert_eq!(error, "Comando 1 (novo) não reconhecido");
        let shot = tools.call("oxy_screenshot", &json!({})).unwrap();
        assert_eq!(shot.text, "Vista do editor, 4×2 (\"perspective\").");

        // An editor whose channel says no version: the one of its file counts.
        let dir = base.join("arquivo");
        fake_editor(&dir, None, Some("0.0.2"), project.clone());
        let mut tools = tools_in(&dir);
        let tree = call(&mut tools, "oxy_scene", json!({})).unwrap();
        let warning = tree["version_warning"].as_str().unwrap();
        assert!(
            warning.contains("o editor é a OXY Engine 0.0.2"),
            "{warning}"
        );
        // Neither says one: nothing to compare.
        let dir = base.join("calado");
        fake_editor(&dir, None, None, project.clone());
        let mut tools = tools_in(&dir);
        let tree = call(&mut tools, "oxy_scene", json!({})).unwrap();
        assert!(tree.get("version_warning").is_none(), "{tree}");

        // A newer editor's project has names this server does not know: said in Portuguese,
        // without serde's text, and the refusal ends with both versions.
        let mut newer = project.clone();
        newer["mundo"] = json!({"terreno": true});
        let dir = base.join("novo");
        fake_editor(&dir, Some("9.9.9"), None, newer.clone());
        let mut tools = tools_in(&dir);
        for args in [
            json!({"seconds": 0.1}),
            json!({"seconds": 0.1, "screenshot": true}),
        ] {
            let error = call(&mut tools, "oxy_simulate", args).unwrap_err();
            assert!(
                error.starts_with(
                    "O projeto aberto no editor tem o campo `mundo`, que este servidor MCP não \
                     conhece: o editor e o servidor são de versões diferentes. [Versões \
                     diferentes: o editor é a OXY Engine 9.9.9 e este servidor MCP é a "
                ),
                "{error}"
            );
            assert!(
                !error.contains("unknown") && !error.contains("expected"),
                "{error}"
            );
        }
        // Two development builds of one version cannot be told apart, and the text says so.
        let dir = base.join("mesma");
        fake_editor(&dir, Some(&server), None, newer);
        let mut tools = tools_in(&dir);
        let error = call(&mut tools, "oxy_simulate", json!({"seconds": 0.1})).unwrap_err();
        assert_eq!(
            error,
            format!(
                "O projeto aberto no editor tem o campo `mundo`, que este servidor MCP não \
                 conhece: os dois dizem a versão {server}, mas duas compilações de \
                 desenvolvimento da mesma versão podem ser diferentes. Use o oxy-mcp da pasta \
                 desse editor."
            )
        );
        // Content that cannot be used for another reason is explained too.
        let mut broken = project;
        broken.as_object_mut().unwrap().remove("name");
        let dir = base.join("quebrado");
        fake_editor(&dir, None, None, broken);
        let mut tools = tools_in(&dir);
        let error = call(&mut tools, "oxy_simulate", json!({"seconds": 0.1})).unwrap_err();
        assert!(
            error.starts_with(
                "Este servidor MCP não conseguiu ler o projeto que o editor enviou (falta o \
                 campo `name`): o editor deve ser de uma versão diferente da deste servidor MCP"
            ),
            "{error}"
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_project_summary_tells_the_size_of_its_files_against_what_oxy_reads() {
        let dir = std::env::temp_dir().join(format!("oxy-mcp-tamanho-{}", new_id()));
        moved_outside(&dir);
        let mut tools = Tools::default();
        let args = json!({"project": dir.display().to_string()});
        let output = tools.call("oxy_project", &args).unwrap();
        let summary: Json = serde_json::from_str(&output.text).unwrap();
        let bytes = |path: &str| std::fs::metadata(dir.join(path)).unwrap().len();
        assert_eq!(
            summary["file_size"],
            json!({
                "project": bytes(persistence::PROJECT_FILE),
                "limit": persistence::DOCUMENT_LIMIT,
                "largest_model": {"name": "Torre", "bytes": bytes("Pista/Torre.modelo.json")},
            }),
            "{summary}"
        );
        assert_eq!(persistence::DOCUMENT_LIMIT, 64 * 1024 * 1024);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_text_field_joins_an_answer_without_touching_the_rest() {
        let output = |text: &str| Output {
            text: text.to_owned(),
            image: Some("png".into()),
        };
        let told = with_text_field(output(r#"{"a":0.1,"b":[1e-30]}"#), "aviso", "diz \"isto\"");
        assert_eq!(told.text, r#"{"a":0.1,"b":[1e-30],"aviso":"diz \"isto\""}"#);
        assert_eq!(told.image.as_deref(), Some("png"));
        assert_eq!(with_text_field(output("{}"), "a", "b").text, r#"{"a":"b"}"#);
        assert_eq!(with_text_field(output("[1]"), "a", "b").text, "[1]");
    }
}
