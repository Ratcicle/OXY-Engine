//! Fixed-step, editor-independent execution of ordinary project documents.
//!
//! Runtime state has three lifetimes; a new field picks one and follows its rules:
//! - Per run: survives `change_scene` and dies with the `Runtime` (Parar, a new player run).
//!   The clock (`time`), activation serials, the host pause, the log with its count, the host
//!   queues (`sounds`, `save_requests`, `scene_starts`, `recording`), the quit request, the
//!   scripts' sources with the Luau VM that caches their modules and what each module hears (`stop`
//!   drops both), what each script file cost (measured, never state), and `run`, the `RunState`
//!   (the scripts' draws, copy counts and timer numbers, game variables, saved progress, time spent
//!   in the game pause, music and volumes, script errors told) that new run-wide state goes into.
//!   `stop` resets `run`.
//! - Per scene: cleared in `change_scene` and in `stop`, though `stop` leaves the scene copy
//!   and its lookups readable (`change_scene` re-reads the copy from `source`). Input
//!   in flight, tasks, controller bodies, animations, characters, cameras, stopped scripts,
//!   the scripts' memory and messages, area pairs, activations,
//!   hit leases, the game pause, the cursor shown by logic and the effect loops (kept with the
//!   music in `run`, which `change_scene` ends).
//! - Per object: the entries of per-scene structures keyed by an object, pruned in
//!   `remove_object` when it goes (the cameras' lazily, at the next presentation), and the
//!   run's counts of an object made during the run (see `forget_copies`).
//!
//! Two pauses are kept apart and may hold together: the host's (`paused`, the editor's Pausar
//! and the player's window) stops everything, while the game's own (`game_paused`, set by
//! logic or by Esc in a scene with a pause menu) freezes only the world. Gameplay clocks read
//! `game_time`, which stands still in the game pause; `time` keeps running for input and
//! hosts.
//!
//! Anything whose order reaches events, tasks, logs, the recording or physics is walked in
//! an order the scene fixes (scene order, as `emit` visits owners), a BTreeMap or a Vec,
//! never in the order of a HashMap or HashSet. The state digest (`state_hash.rs`) reads every
//! field that shapes the steps to come, so a new one goes there too or is left out on purpose.
use crate::scene_view::{SceneEvaluation, SceneIndex, SceneView};
use crate::{
    animation::AnimationPlayer,
    audio::SoundRequest,
    collision::{Aabb, move_and_slide},
    document::{Id, Project, Scene, SceneKind, Value, validate_project},
    script::{Callback, Callbacks, ScriptTask},
};
use glam::Vec3;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, Weak};
type HitLease = Arc<Mutex<HashSet<Id>>>;
mod cameras;
pub use cameras::{CameraDebug, CameraPreview};
mod audio;
mod characters;
mod game;
mod operations;
mod queries;
mod random;
mod script_state;
mod script_view;
mod scripts;
mod state_hash;
mod step_timing;
mod transforms;
pub use characters::SensorCrossing;
pub use operations::ObjectComponent;
pub use queries::{SceneQuery, SceneQueryShape};
pub use script_state::{SCRIPT_ENTRIES_WARNING, ScriptCost};
pub use script_view::{ScriptState, ScriptTimer};
pub use scripts::ScriptErrorCount;
pub use state_hash::{StateDifference, StateDigest, StatePart};
use step_timing::Phase;
pub use step_timing::{PHASE_NAMES, PhaseTime, StepTimes};
pub use transforms::{TransformPart, TransformSpace, look_of, yaw_of};

pub const FIXED_DT: f32 = 1.0 / 60.0;
pub const MAX_STEPS: usize = 8;
/// The longest a script's timer waits, in seconds: a day.
pub const MAX_WAIT: f64 = 86_400.;
/// Tasks queued at once: past them the queued ones are dropped, and a script's new timer is
/// refused (the calls still to come of its sequences count as tasks).
pub(crate) const MAX_TASKS: usize = 16384;
/// Save requests a host may leave queued before they are folded (see `request_save`).
const MAX_SAVE_REQUESTS: usize = 64;
/// Lines one script file may write with `print` and `warn` in one step, all its objects
/// together; the rest are dropped and one summary line at the end of the step says how many.
/// The log keeps the last 500 lines: a loop that prints thousands of lines in one call would
/// otherwise push every earlier line, errors included, out of the Console and of agents' reach
/// in a single step, and pay for each. Fifty still leaves room for a debug print on each of
/// dozens of objects sharing a script, and ten flooding files to fill the log only together.
pub const SCRIPT_LINES_PER_STEP: u32 = 50;

#[derive(Clone, Debug, Default)]
pub struct InputFrame {
    pub held: BTreeSet<String>,
    pub pressed: BTreeSet<String>,
    pub released: BTreeSet<String>,
    /// Optional analog intent: right and forward, clamped only to unit length.
    pub movement: [f32; 2],
    /// Relative device displacement. Not pointer position or points per second.
    pub look: [f32; 2],
    pub wheel: f32,
}
impl InputFrame {
    pub fn held(&self, action: &str) -> bool {
        self.held.contains(action)
    }
    pub fn pressed(&self, action: &str) -> bool {
        self.pressed.contains(action)
    }
}

#[derive(Clone, Debug)]
pub enum RuntimeEvent {
    FixedStep,
    Movement(crate::character::MovementRecord),
    SceneStart,
    Input(String),
    InputReleased(String),
    Click(Id),
    AreaEnter {
        area: Id,
        other: Id,
        activation: u64,
    },
    AreaExit {
        area: Id,
        other: Id,
        activation: u64,
    },
    Animation {
        object: Id,
        marker: String,
        /// The name of the clip whose marker it is.
        clip: String,
    },
    /// The game pause started (true) or ended.
    Pause(bool),
}
/// A line of the runtime's log. None of it enters the state hash: only how many lines were
/// written does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogLine {
    pub text: String,
    /// How serious it is: a script's `warn` is a warning, the script errors told once are
    /// errors, the rest (prints, the engine's own) plain lines.
    pub level: LogLevel,
    /// The game time when it was written ([`Runtime::time`], which advances at the start of
    /// each fixed step).
    pub time: f64,
    /// The object that wrote it, when known: a script's owner, the object an engine warning
    /// is about.
    pub object: Option<LogObject>,
    /// The script line that wrote it; none for the engine's own lines.
    pub script: Option<ScriptLocation>,
}
/// How serious a log line is, in increasing order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    #[default]
    Log,
    Warn,
    Error,
}
/// The object a log line came from, with its name as it was when the line was written: a
/// spawned copy may be gone by the time the line is read. People are shown the name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogObject {
    pub id: Id,
    pub name: String,
}
/// A line of a script file, which errors and the Console name as `scripts/porta.luau:12`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ScriptLocation {
    /// The file's path in the project, with forward slashes.
    pub path: String,
    pub line: u32,
}
/// An area crossing as the runtime emits it, for 2D triggers and 3D sensors alike.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AreaCrossing {
    pub area: Id,
    pub other: Id,
    pub entered: bool,
}
/// An object of a copy made while the game runs, enough to name it once it is gone.
#[derive(Clone, Debug)]
pub struct SpawnedObject {
    pub id: Id,
    pub name: String,
}
/// Kept only for a host that reports a run (see `Runtime::recorded`). The lists fill as things
/// happen, so logic that later in the same step removes the objects involved or changes scene
/// cannot erase them. The host takes them after each step.
#[derive(Debug, Default)]
pub struct Recording {
    /// The crossings the runtime emits, in order. 2D exits are kept under the same rules even
    /// when no logic listens for them (the runtime then skips emitting them).
    pub crossings: Vec<AreaCrossing>,
    /// Movement records of 3D characters, taken right after they move.
    pub movements: Vec<crate::character::MovementRecord>,
    /// Every object of each spawned copy.
    pub spawned: Vec<SpawnedObject>,
    /// Each change of the game pause, scene changes ending one included: the new state.
    pub pauses: Vec<bool>,
    /// What logic changed in what plays (loops, stops, volumes). As with `Runtime::sounds`, a
    /// scene that started and ended within a step leaves none of its effect loops: they ended
    /// with it unheard. Its changes to the music and the volumes stay, since they go on. In a
    /// step that changed scene, a loop started that no longer plays at its end, as an effect
    /// loop started right before the change or a music the next scene replaced, was never
    /// heard either: its start is left out.
    pub audio: Vec<crate::audio::AudioChange>,
    /// The object that first asked to quit the game.
    pub quit: Option<Id>,
}
#[derive(Clone, Debug)]
struct Context {
    other: Option<Id>,
    activation: u64,
    hits: Option<HitLease>,
    /// While an event waits to run: the character whose trajectory it comes from, and which
    /// one (see [`crate::character::CharacterState`]): the character of a movement event, the
    /// one that crossed an area, a character's own step and input events. Teleporting that
    /// character drops those events, since its old path no longer happened and its input for
    /// the step is spent. A timer the event's call asks for hangs on no trajectory, and goes
    /// on whoever is teleported later.
    trajectory: Option<(Id, u64)>,
}
/// A function of a script `owner` attaches, to call: a callback an event calls or a timer's.
#[derive(Clone, Debug)]
struct Task {
    due: f64,
    owner: Id,
    script: ScriptTask,
    context: Context,
}
/// The scripts an object attaches that hear an event, in its list's order.
type HearingScripts = Vec<(Arc<str>, Callbacks)>;
#[derive(Default)]
struct EventCatalog {
    /// What the scene's scripts hear, all together.
    heard: Callbacks,
    /// The objects with scripts that hear something, by their place in the scene, in its order.
    owners: Vec<(usize, HearingScripts)>,
}
/// What one script file wrote in the step in progress (see [`SCRIPT_LINES_PER_STEP`]).
#[derive(Debug, Default)]
struct ScriptLines {
    /// Lines kept.
    written: u32,
    /// Lines dropped past the room, and where the first of them was written.
    dropped: u32,
    first_dropped: Option<ScriptLocation>,
}
#[derive(Clone, Copy, Debug, Default)]
struct BodyState {
    velocity: Vec3,
    grounded: bool,
}
/// Run-lifetime state: `change_scene` keeps it and `stop` resets it. The home of the seeded
/// draws, the spawn counters, the game variables, the saved progress, the game-clock offset
/// and what plays. The counts of an object made during the run go with it (see
/// `Runtime::forget_copies`), and the effect loops with their scene.
#[derive(Debug, Default)]
pub(crate) struct RunState {
    /// What the scripts draw from. `random.seed` sets it and starts the counts over.
    seed: u64,
    /// The scripts' draws so far, by (owner, script, stream): one more draw in a script changes
    /// no one else's numbers.
    script_rolls: BTreeMap<(Id, String, String), u64>,
    /// The scripts' copies so far, by (owner, script), which name the IDs of the next one (see
    /// `spawn_ids`). The seed plays no part.
    script_spawns: BTreeMap<(Id, String), u64>,
    /// The last number a script's timer got.
    timers: u64,
    /// The game variables' values by (variable, key): the empty key is the variable's own
    /// value, which starts at the declared one; a key never written reads the declared value.
    variables: BTreeMap<(Id, String), Value>,
    /// The saved progress as the host gave it, then as `save.write` and `save.clear` left it;
    /// `save.exists` reads whether there is any.
    save: crate::save::SaveSlot,
    /// Seconds of `time` spent in the game pause, in every scene of the run: the game clock is
    /// `time` minus them (see `Runtime::game_time`).
    paused_for: f64,
    /// The music, the effect loops and the volumes, which the hosts play.
    audio: crate::audio::AudioState,
    /// The script errors the log told, by object (empty for a script that did not load) and
    /// place, with the line told and how many times each happened: a repeat only counts.
    script_errors: BTreeMap<(Id, scripts::ErrorPlace), (String, u64)>,
    /// By the same keys, what the first of each told error carried besides its line: the stack
    /// and the text Luau gave (see `ScriptError`). For the reports, never part of the state:
    /// it decides no line of the log, and it goes wherever its entry of `script_errors` goes.
    script_error_details: BTreeMap<(Id, scripts::ErrorPlace), scripts::ErrorDetail>,
}
impl RunState {
    /// A run's start: the draws from `seed`, every variable at its declared value.
    fn new(project: &Project, seed: u64) -> Self {
        Self {
            seed,
            variables: project
                .variables
                .iter()
                .map(|v| ((v.id.clone(), String::new()), v.value.clone()))
                .collect(),
            ..Default::default()
        }
    }
}
/// How a host starts a [`Runtime`]. The default is [`Runtime::new`].
#[derive(Clone, Debug, Default)]
pub struct RuntimeOptions {
    /// Keep a [`Recording`] from the scene start logic on, as [`Runtime::recorded`] does.
    pub record: bool,
    /// What the scripts draw from: hosts that play pass entropy, a headless run the seed
    /// asked for, 0 by default. The same seed and inputs give the same draws.
    pub seed: u64,
    /// The progress saved by earlier runs, which starts the persistent game variables before
    /// the scene start logic; none is a fresh install. Hosts read it from disk (see `save`).
    pub save: Option<crate::save::SaveSlot>,
    /// The project's scripts (see `persistence::load_scripts`); objects attaching one that is
    /// not here run without it.
    pub scripts: Arc<crate::script::ScriptSources>,
}

pub struct Runtime {
    project: Project,
    scene_id: Id,
    index: OnceLock<Result<SceneIndex, String>>,
    pub paused: bool,
    pub logs: Vec<LogLine>,
    /// Lines ever added to `logs`, those dropped or taken included: a host that reads them
    /// across frames finds the new ones with [`Runtime::logs_written`].
    logs_written: u64,
    /// What each script file wrote with `print` and `warn` in the step in progress, by path
    /// (an empty path for lines with no script line): see [`SCRIPT_LINES_PER_STEP`].
    script_lines: BTreeMap<String, ScriptLines>,
    /// Sounds requested since the host last took them, scene changes included: a sound
    /// played right before a restart is heard.
    pub sounds: Vec<SoundRequest>,
    /// How many of `sounds` came before the first scene change logic asked for in this step. A
    /// later one in the same step drops the rest: they belong to scenes that started and ended
    /// within the step, as in a scene that restarts itself as it starts until the work budget runs
    /// out.
    sounds_before_change: Option<usize>,
    /// The same for the recording's audio changes.
    audio_before_change: Option<usize>,
    /// How many of the recording's audio changes came before this step.
    audio_step_start: usize,
    /// What `save.write` and `save.clear` asked since the host last took them, oldest
    /// first. Unlike sounds, scene changes and `stop` never drop them: they are the game's state.
    pub save_requests: Vec<crate::save::SaveRequest>,
    /// Scenes started by `change_scene` (reloads included), oldest first, until a host takes them.
    pub scene_starts: Vec<Id>,
    /// Off unless the runtime was created with `recorded`.
    pub recording: Option<Recording>,
    /// Logic asked to quit: the player closes, the editor test stops, a simulation ends.
    pub quit_requested: bool,
    /// The run clock, which the game pause does not stop (see `game_time`).
    pub time: f64,
    /// The game's own pause (see the module docs); a scene starts without it.
    game_paused: bool,
    /// Logic showed the cursor: the mouse is free and turns no camera,
    /// while the game runs on. A scene starts with the camera's own capture.
    cursor_shown: bool,
    source: Project,
    accumulator: f32,
    pending_pressed: BTreeSet<String>,
    pending_released: BTreeSet<String>,
    pending_look: [f32; 2],
    pending_wheel: f32,
    characters: characters::Characters,
    cameras: cameras::Cameras,
    physics_dirty: bool,
    input_timeline: crate::input_timeline::InputTimeline,
    event_catalog: OnceLock<EventCatalog>,
    step_input: InputFrame,
    query_work: usize,
    ready: VecDeque<Task>,
    waiting: Vec<Task>,
    bodies: HashMap<Id, BodyState>,
    animations: HashMap<Id, AnimationPlayer>,
    overlap_pairs: HashSet<(Id, Id)>,
    area_activations: HashMap<Id, u64>,
    damage_hits: HashMap<(Id, u64), Weak<Mutex<HashSet<Id>>>>,
    area_hits: HashMap<Id, HitLease>,
    serial: u64,
    stopped: bool,
    run: RunState,
    /// The scripts the run's objects attach, as the host gave them.
    script_sources: Arc<crate::script::ScriptSources>,
    /// The Luau VM, once a scene attaches a script: a cache of compiled modules, never state.
    scripts: Option<crate::script::ScriptHost>,
    /// What each script attached so far hears, by path, with the path its tasks share (none
    /// for one that did not load, told once); read even while a call holds the VM.
    script_callbacks: HashMap<String, Option<(Arc<str>, crate::script::Callbacks)>>,
    /// What the queued script timers hold beyond their tasks, counted by the timers
    /// themselves.
    timer_room: Rc<crate::script::TimerRoom>,
    /// (object, script) pairs a limit of work or memory stopped.
    disabled_scripts: BTreeSet<(Id, String)>,
    /// What scripts keep in `self.state`, by object, with each script's in the order of paths.
    script_memory: BTreeMap<Id, Vec<(Arc<str>, crate::script::Memory)>>,
    /// Messages sent and not yet delivered, oldest first: the next logic phase delivers them.
    messages: Vec<crate::script::Message>,
    /// Messages the scene's scripts sent in this step, and those of each (object, script).
    messages_sent: usize,
    messages_by_script: HashMap<(Id, Arc<str>), usize>,
    /// What each script file cost; measured for the tools.
    script_costs: script_state::ScriptCosts,
    /// The wall time of the steps by phase; measured for the tools.
    step_timing: step_timing::StepTiming,
    /// A script's call holds the VM: copies made meanwhile start their scripts after it.
    in_script_call: bool,
    /// The copies made during the call in progress, whose scripts start when it ends.
    copies_to_start: Vec<HashSet<Id>>,
    /// The area and the hits of the area event whose script call runs: `first_hit` on that area
    /// counts in them.
    script_hits: Option<(Id, HitLease)>,
}

impl Runtime {
    pub fn new(project: &Project, scene_id: &str) -> Result<Self, String> {
        Self::with_options(project, scene_id, RuntimeOptions::default())
    }
    /// `new` with a `Recording`, kept from the scene start logic on.
    pub fn recorded(project: &Project, scene_id: &str) -> Result<Self, String> {
        Self::with_options(
            project,
            scene_id,
            RuntimeOptions {
                record: true,
                ..Default::default()
            },
        )
    }
    pub fn with_options(
        project: &Project,
        scene_id: &str,
        options: RuntimeOptions,
    ) -> Result<Self, String> {
        validate_project(project)?;
        if project.scene(scene_id).is_none() {
            return Err("Cena solicitada não existe.".into());
        }
        // A script switched off on an object is not there for the run.
        let project = crate::script::switched_on(project);
        let project = &*project;
        let mut runtime = Self {
            index: OnceLock::new(),
            project: project.clone(),
            scene_id: scene_id.into(),
            paused: false,
            logs: Vec::new(),
            logs_written: 0,
            script_lines: BTreeMap::new(),
            sounds: Vec::new(),
            sounds_before_change: None,
            audio_before_change: None,
            audio_step_start: 0,
            save_requests: Vec::new(),
            scene_starts: Vec::new(),
            recording: options.record.then(Recording::default),
            quit_requested: false,
            time: 0.0,
            game_paused: false,
            cursor_shown: false,
            source: project.clone(),
            accumulator: 0.0,
            pending_pressed: BTreeSet::new(),
            pending_released: BTreeSet::new(),
            pending_look: [0.; 2],
            pending_wheel: 0.,
            characters: Default::default(),
            cameras: Default::default(),
            physics_dirty: true,
            input_timeline: Default::default(),
            event_catalog: OnceLock::new(),
            step_input: InputFrame::default(),
            query_work: 0,
            ready: VecDeque::new(),
            waiting: Vec::new(),
            bodies: HashMap::new(),
            animations: HashMap::new(),
            overlap_pairs: HashSet::new(),
            area_activations: HashMap::new(),
            damage_hits: HashMap::new(),
            area_hits: HashMap::new(),
            serial: 0,
            stopped: false,
            // Before the scene start logic, which may read the variables.
            run: RunState::new(project, options.seed),
            script_sources: options.scripts,
            scripts: None,
            script_callbacks: HashMap::new(),
            timer_room: Rc::default(),
            disabled_scripts: BTreeSet::new(),
            script_memory: BTreeMap::new(),
            messages: Vec::new(),
            messages_sent: 0,
            messages_by_script: HashMap::new(),
            script_costs: Default::default(),
            step_timing: Default::default(),
            in_script_call: false,
            copies_to_start: Vec::new(),
            script_hits: None,
        };
        if let Some(slot) = options.save {
            runtime.load_save(slot);
        }
        runtime.initialize_character_states()?;
        runtime.begin_camera_input(&InputFrame::default());
        runtime.start_scripts();
        runtime.play_starting_animations(None);
        runtime.emit(RuntimeEvent::SceneStart);
        runtime.process_tasks();
        runtime.script_costs.end_step();
        runtime.summarize_script_lines();
        runtime.settle_audio_changes();
        Ok(runtime)
    }
    pub fn scene(&self) -> &Scene {
        self.project
            .scene(&self.scene_id)
            .expect("runtime scene invariant")
    }
    pub fn project(&self) -> &Project {
        &self.project
    }
    pub fn scene_id(&self) -> &str {
        &self.scene_id
    }
    fn index(&self) -> Option<&SceneIndex> {
        self.index
            .get_or_init(|| SceneIndex::new(self.scene()))
            .as_ref()
            .ok()
    }
    pub(crate) fn entity(&self, id: &str) -> Option<&crate::document::Entity> {
        self.index()?
            .position(id)
            .map(|i| &self.scene().entities[i])
    }
    fn entity_mut(&mut self, id: &str) -> Option<&mut crate::document::Entity> {
        let i = self.index()?.position(id)?;
        Some(&mut self.scene_mut_internal().entities[i])
    }
    pub fn scene_mut(&mut self) -> &mut Scene {
        self.physics_dirty = true;
        self.index.take();
        self.event_catalog.take();
        self.scene_mut_internal()
    }
    fn scene_mut_internal(&mut self) -> &mut Scene {
        self.project
            .scene_mut(&self.scene_id)
            .expect("runtime scene invariant")
    }
    pub fn pending_tasks(&self) -> usize {
        self.ready.len() + self.waiting.len()
    }
    /// Logical live-state counts, not resident RAM or allocator capacity.
    pub fn retained_counts(&self) -> [usize; 4] {
        [
            self.damage_hits
                .values()
                .filter_map(Weak::upgrade)
                .map(|hits| hits.lock().unwrap().len())
                .sum(),
            self.area_activations.len(),
            self.ready.len(),
            self.waiting.len(),
        ]
    }
    /// The run state as text, for the lifetime contract test
    /// (tests/integration/runtime_lifetimes.rs).
    #[doc(hidden)]
    pub fn run_state_debug(&self) -> String {
        format!("{:?}", self.run)
    }
    /// The per-scene structures holding anything, for the same test: none right after
    /// `change_scene` into a scene without start logic, characters or cameras, nor after `stop`.
    #[doc(hidden)]
    pub fn scene_state_in_use(&self) -> Vec<&'static str> {
        let InputFrame {
            held,
            pressed,
            released,
            movement,
            look,
            wheel,
        } = &self.step_input;
        [
            ("input_timeline", self.input_timeline.is_empty()),
            ("pending_pressed", self.pending_pressed.is_empty()),
            ("pending_released", self.pending_released.is_empty()),
            ("pending_look", self.pending_look == [0.; 2]),
            ("pending_wheel", self.pending_wheel == 0.),
            (
                "step_input",
                held.is_empty()
                    && pressed.is_empty()
                    && released.is_empty()
                    && *movement == [0.; 2]
                    && *look == [0.; 2]
                    && *wheel == 0.,
            ),
            (
                "characters",
                self.characters.states.is_empty() && self.characters.world.is_none(),
            ),
            (
                "cameras",
                self.cameras.worlds.is_none() && self.cameras.pose.is_none(),
            ),
            ("ready", self.ready.is_empty()),
            ("waiting", self.waiting.is_empty()),
            ("bodies", self.bodies.is_empty()),
            ("animations", self.animations.is_empty()),
            ("disabled_scripts", self.disabled_scripts.is_empty()),
            ("script_memory", self.script_memory.is_empty()),
            ("messages", self.messages.is_empty()),
            ("overlap_pairs", self.overlap_pairs.is_empty()),
            ("area_activations", self.area_activations.is_empty()),
            ("damage_hits", self.damage_hits.is_empty()),
            ("area_hits", self.area_hits.is_empty()),
            ("game_paused", !self.game_paused),
            ("cursor_shown", !self.cursor_shown),
            ("effect_loops", self.run.audio.loops.is_empty()),
        ]
        .into_iter()
        .filter_map(|(name, empty)| (!empty).then_some(name))
        .collect()
    }
    pub fn set_paused(&mut self, paused: bool) {
        self.input_timeline = Default::default();
        self.paused = paused;
        self.accumulator = 0.0;
        self.pending_pressed.clear();
        self.pending_released.clear();
        self.pending_look = [0.; 2];
        self.pending_wheel = 0.;
        self.characters.release_input();
        self.cameras.settle();
        self.step_input = InputFrame::default();
        self.update_presentation(0.);
    }
    pub fn stop(&mut self) {
        self.stopped = true;
        self.set_paused(true);
        self.ready.clear();
        self.waiting.clear();
        self.sounds.clear();
        self.animations.clear();
        self.disabled_scripts.clear();
        self.scripts = None;
        self.script_callbacks.clear();
        self.script_memory.clear();
        self.messages.clear();
        self.area_hits.clear();
        self.area_activations.clear();
        self.damage_hits.clear();
        self.overlap_pairs.clear();
        self.bodies.clear();
        self.characters = Default::default();
        self.cameras = Default::default();
        self.game_paused = false;
        self.cursor_shown = false;
        self.run = RunState::new(&self.source, 0);
        self.script_lines.clear();
    }
    /// A click on an object or on its interface element. An element hidden, by itself or by a
    /// group above it, takes no click, as a person could not click it: it is logged, as is a
    /// click on an object of another scene. In the game pause only interface elements take
    /// clicks.
    pub fn click(&mut self, entity: &str) {
        if self.paused || self.stopped {
            return;
        }
        if self.entity(entity).is_none() {
            // An object the game removed is named as the project had it; a copy not made
            // yet has no name, and its ID is not shown.
            let name = [&self.project, &self.source]
                .into_iter()
                .flat_map(|project| &project.scenes)
                .find_map(|s| s.entity(entity))
                .map_or_else(|| "o objeto clicado".to_owned(), |e| e.name.clone());
            let scene = self.scene().name.clone();
            self.log(format!(
                "Clique ignorado: {name} não está na cena atual ({scene})."
            ));
            return;
        }
        if let Some(e) = self.entity(entity).filter(|e| e.ui.is_some()) {
            if !self.shown(e) {
                let name = e.name.clone();
                self.log(format!(
                    "Clique ignorado: {name} está oculto (ele mesmo ou um grupo acima dele)."
                ));
                return;
            }
        } else if self.game_paused {
            return;
        }
        self.emit(RuntimeEvent::Click(entity.into()));
    }
    /// Whether `entity` and every group above it are visible.
    fn shown(&self, entity: &crate::document::Entity) -> bool {
        let mut current = Some(entity);
        for _ in 0..=self.scene().entities.len() {
            let Some(e) = current else { return true };
            if !e.visible {
                return false;
            }
            current = e.parent.as_deref().and_then(|id| self.entity(id));
        }
        false
    }
    pub fn advance(&mut self, elapsed: f32, input: &InputFrame) {
        // Lines scripts wrote outside a step (a scene the host changed, a call the host made,
        // in a paused test too) are summed up before the next step counts its own.
        self.summarize_script_lines();
        if self.stopped || self.paused {
            self.accumulator = 0.0;
            self.pending_pressed.clear();
            self.pending_released.clear();
            self.pending_look = [0.; 2];
            self.pending_wheel = 0.;
            self.update_presentation(0.);
            return;
        }
        if !elapsed.is_finite() || elapsed < 0.0 {
            return;
        }
        self.pending_pressed.extend(input.pressed.iter().cloned());
        self.pending_released.extend(input.released.iter().cloned());
        // In the game pause and with the cursor shown the camera stands still; the wheel still
        // reaches logic.
        if !self.look_held() && self.cameras.accepts_look(self.scene(), &self.characters) {
            for axis in 0..2 {
                if input.look[axis].is_finite() {
                    self.pending_look[axis] = (f64::from(self.pending_look[axis])
                        + f64::from(input.look[axis]))
                    .clamp(-f64::from(f32::MAX), f64::from(f32::MAX))
                        as f32;
                }
            }
        }
        if input.wheel.is_finite() {
            self.pending_wheel = (f64::from(self.pending_wheel) + f64::from(input.wheel))
                .clamp(-f64::from(f32::MAX), f64::from(f32::MAX))
                as f32;
        }
        self.accumulator = (self.accumulator + elapsed.min(0.25)).min(FIXED_DT * MAX_STEPS as f32);
        let mut steps = 0;
        while self.accumulator + f32::EPSILON >= FIXED_DT && steps < MAX_STEPS {
            let mut frame = InputFrame {
                held: input.held.clone(),
                pressed: std::mem::take(&mut self.pending_pressed),
                released: std::mem::take(&mut self.pending_released),
                movement: input.movement,
                look: std::mem::take(&mut self.pending_look),
                wheel: std::mem::take(&mut self.pending_wheel),
            };
            self.input_timeline
                .sample(self.time + f64::from(FIXED_DT), &mut frame);
            // A shown cursor is on the interface: its moves (timed ones included) turn nothing.
            if self.cursor_shown {
                frame.look = [0.; 2];
            }
            let started = self.step_timing.begin();
            crate::metrics::timed(|| self.fixed_step(&frame), |c, ns| c.fixed_step_ns += ns);
            self.step_timing.end(started);
            self.script_costs.end_step();
            self.summarize_script_lines();
            self.settle_audio_changes();
            self.accumulator = (self.accumulator - FIXED_DT).max(0.0);
            steps += 1;
        }
        self.update_presentation(elapsed);
    }
    /// One step. In the game pause only the clock, input events, logic and activations run:
    /// the camera, on_step, movement, animations and areas wait, and so do timers, whose due
    /// times are in game time. A pause that logic starts in the first logic phase skips the
    /// world phase of that same step; one it ends takes effect on the next step. Both logic
    /// phases share the scripts' work of the step, so a run does the same at any frame rate.
    fn fixed_step(&mut self, input: &InputFrame) {
        if let Some(host) = &self.scripts {
            host.begin_step();
        }
        self.messages_sent = 0;
        self.messages_by_script.clear();
        self.step_input = input.clone();
        self.query_work = 0;
        self.sounds_before_change = None;
        self.audio_before_change = None;
        self.audio_step_start = self.recording.as_ref().map_or(0, |r| r.audio.len());
        let paused = self.game_paused;
        if !paused {
            crate::metrics::timed(|| self.begin_camera_input(input), |c, ns| c.input_ns += ns);
        }
        self.collect_activations();
        crate::metrics::count(|c| c.steps += 1);
        self.time += f64::from(FIXED_DT);
        self.run.audio.prune(self.time);
        if paused {
            self.run.paused_for += f64::from(FIXED_DT);
        } else if self.hears(Callback::Step) {
            self.emit(RuntimeEvent::FixedStep);
        }
        for action in &input.pressed {
            self.emit(RuntimeEvent::Input(action.clone()));
        }
        if self.hears(Callback::Input) {
            for action in &input.released {
                self.emit(RuntimeEvent::InputReleased(action.clone()));
            }
        }
        self.timed_phase(Phase::Logic, |r| {
            crate::metrics::timed(|| r.process_tasks(), |c, ns| c.tasks_ns += ns);
        });
        if paused || self.game_paused {
            self.collect_activations();
            return;
        }
        let movement_input = self.step_input.clone();
        self.timed_phase(Phase::Movement, |r| {
            crate::metrics::timed(
                || r.move_controllers(&movement_input),
                |c, ns| c.movement_ns += ns,
            );
        });
        self.timed_phase(Phase::Animation, |r| {
            crate::metrics::timed(|| r.advance_animations(), |c, ns| c.animation_ns += ns);
        });
        self.timed_phase(Phase::Movement, |r| {
            crate::metrics::timed(
                || r.move_characters(&movement_input),
                |c, ns| c.movement_ns += ns,
            );
        });
        if let Some(mut recording) = self.recording.take() {
            recording
                .movements
                .extend_from_slice(self.movement_records());
            self.recording = Some(recording);
        }
        if self.hears(Callback::Character) {
            for record in self.movement_records().to_vec() {
                self.emit(RuntimeEvent::Movement(record));
            }
        }
        self.timed_phase(Phase::Areas, |r| {
            crate::metrics::timed(|| r.detect_areas(), |c, ns| c.areas_ns += ns);
            crate::metrics::timed(
                || r.detect_character_sensors(),
                |c, ns| {
                    c.areas_ns += ns;
                    c.character_sensors_ns += ns;
                },
            );
        });
        self.timed_phase(Phase::Logic, |r| {
            crate::metrics::timed(|| r.process_tasks(), |c, ns| c.tasks_ns += ns);
        });
        self.collect_activations();
    }
    /// Runs one top-level phase of a step, adding its wall time to the run's (see
    /// [`step_times`](Self::step_times)).
    fn timed_phase(&mut self, phase: Phase, run: impl FnOnce(&mut Self)) {
        let started = std::time::Instant::now();
        run(self);
        self.step_timing.add(phase, started.elapsed());
    }
    /// The wall time of the steps run so far, by top-level phase: measured for the tools, it
    /// varies from run to run and machine to machine and is never part of the state.
    pub fn step_times(&self) -> &StepTimes {
        self.step_timing.times()
    }
    pub fn queue_timed_input(
        &mut self,
        event: crate::input_timeline::TimedInput,
    ) -> Result<(), String> {
        self.input_timeline.push(event, self.time)
    }
    /// Queues timed inputs in time order: all of them or, when one is refused, none.
    pub fn queue_timed_inputs(
        &mut self,
        events: Vec<crate::input_timeline::TimedInput>,
    ) -> Result<(), String> {
        self.input_timeline.push_all(events, self.time)
    }
    /// The game time of the last queued timed input still waiting. A pause, a scene change or
    /// a restart drops them.
    pub fn timed_input_end(&self) -> Option<f64> {
        self.input_timeline.last_at()
    }
    /// Log lines written since the runtime started; the last `logs.len()` of them are in
    /// `logs`.
    pub fn logs_written(&self) -> u64 {
        self.logs_written
    }
    /// A plain log line of the engine's own, from no object.
    pub(crate) fn log(&mut self, message: String) {
        self.log_from(LogLevel::Log, message, None, None);
    }
    /// A line a script wrote with `print` or `warn`, within the step's room for its file (see
    /// [`SCRIPT_LINES_PER_STEP`]): past it the line is dropped, neither kept nor counted in
    /// [`Runtime::logs_written`], and the summary at the end of the step counts it.
    pub(crate) fn script_line(
        &mut self,
        level: LogLevel,
        message: String,
        object: Option<&str>,
        script: Option<ScriptLocation>,
    ) {
        let file = script.as_ref().map_or("", |at| at.path.as_str());
        let lines = match self.script_lines.get_mut(file) {
            Some(lines) => lines,
            None => self.script_lines.entry(file.to_owned()).or_default(),
        };
        if lines.written >= SCRIPT_LINES_PER_STEP {
            lines.dropped += 1;
            if lines.first_dropped.is_none() {
                lines.first_dropped = script;
            }
            return;
        }
        lines.written += 1;
        self.log_from(level, message, object, script);
    }
    /// One warning for each script file that wrote more lines than the step allows, "… mais N
    /// linhas de Pista/porta.luau neste passo", placed at the first line dropped; the step's
    /// counts start again. Called at the end of each step and of the scene start, before the
    /// host can read the log.
    fn summarize_script_lines(&mut self) {
        if self.script_lines.is_empty() {
            return;
        }
        for (file, lines) in std::mem::take(&mut self.script_lines) {
            if lines.dropped == 0 {
                continue;
            }
            let count = match lines.dropped {
                1 => "1 linha".to_owned(),
                n => format!("{n} linhas"),
            };
            let from = if file.is_empty() {
                "scripts".to_owned()
            } else {
                file
            };
            let text = format!("… mais {count} de {from} neste passo");
            self.log_from(LogLevel::Warn, text, None, lines.first_dropped);
        }
    }
    /// A log line from the object `object` (an ID; its name is kept with it while it is in the
    /// scene), with the script line that wrote it.
    pub(crate) fn log_from(
        &mut self,
        level: LogLevel,
        message: String,
        object: Option<&str>,
        script: Option<ScriptLocation>,
    ) {
        let object = object.and_then(|id| {
            self.entity(id).map(|e| LogObject {
                id: id.to_owned(),
                name: e.name.clone(),
            })
        });
        self.logs_written += 1;
        self.logs.push(LogLine {
            text: message,
            level,
            time: self.time,
            object,
            script,
        });
        if self.logs.len() > 500 {
            self.logs.drain(..100);
        }
    }
    fn next_serial(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1).max(1);
        self.serial
    }
    fn lease(&mut self, owner: &str, activation: u64) -> HitLease {
        let key = (owner.to_owned(), activation);
        if let Some(hits) = self.damage_hits.get(&key).and_then(Weak::upgrade) {
            return hits;
        }
        let hits = Arc::new(Mutex::new(HashSet::new()));
        self.damage_hits.insert(key, Arc::downgrade(&hits));
        hits
    }
    fn activate_area(&mut self, id: &str) -> u64 {
        let serial = self.next_serial();
        let hits = self.lease(id, serial);
        self.area_activations.insert(id.into(), serial);
        self.area_hits.insert(id.into(), hits);
        serial
    }
    fn collect_activations(&mut self) {
        let ended: Vec<_> = self
            .area_activations
            .keys()
            .filter(|id| {
                !self.entity(id).is_some_and(|e| {
                    e.collider
                        .as_ref()
                        .is_some_and(|c| c.enabled && c.is_trigger)
                        || e.physics3d.as_ref().is_some_and(|c| c.enabled && c.sensor)
                })
            })
            .cloned()
            .collect();
        for id in ended {
            self.area_activations.remove(&id);
            self.area_hits.remove(&id);
        }
        // Once per phase, never per action. Waiting/ready tasks and active areas
        // own strong leases; completed activations cannot accumulate here.
        self.damage_hits.retain(|_, hits| hits.strong_count() > 0);
    }
    pub fn step_input(&self) -> &InputFrame {
        &self.step_input
    }
    /// Queues the tasks of `event`: in scene order and, for each object, in the order of its list,
    /// the callbacks of its scripts that hear it.
    pub fn emit(&mut self, event: RuntimeEvent) {
        if self.stopped {
            return;
        }
        let generated_activation = self.next_serial();
        let mut found = Vec::new();
        for (index, scripts) in &self.event_catalog().owners {
            let entity = &self.scene().entities[*index];
            crate::metrics::count(|c| c.event_entity_visits += 1);
            self.script_event_tasks(&event, entity, scripts, generated_activation, &mut found);
        }
        // The call of an area's event holds the hits of its activation, which `first_hit`
        // counts in.
        if matches!(
            event,
            RuntimeEvent::AreaEnter { .. } | RuntimeEvent::AreaExit { .. }
        ) {
            for task in &mut found {
                task.context.hits = Some(self.lease(&task.owner, task.context.activation));
            }
        }
        self.ready.extend(found);
        if self.ready.len() + self.waiting.len() > MAX_TASKS {
            self.log(
                "Limite global de tarefas excedido; comportamentos pendentes foram cancelados."
                    .into(),
            );
            self.ready.clear();
            self.waiting.clear();
        }
    }
    /// What a task of `event` for `owner` keeps as the object it is about, its activation and the
    /// character trajectory it hangs on.
    fn event_context(
        &self,
        event: &RuntimeEvent,
        owner: &Id,
        generated_activation: u64,
    ) -> (Option<Id>, u64, Option<(Id, u64)>) {
        let (other, activation) = match event {
            RuntimeEvent::Movement(record) => (Some(record.object.clone()), generated_activation),
            RuntimeEvent::AreaEnter {
                other, activation, ..
            }
            | RuntimeEvent::AreaExit {
                other, activation, ..
            } => (Some(other.clone()), *activation),
            RuntimeEvent::Click(id) => (Some(id.clone()), generated_activation),
            RuntimeEvent::Animation { object, .. } => (Some(object.clone()), generated_activation),
            _ => (Some(owner.clone()), generated_activation),
        };
        let trajectory = match event {
            RuntimeEvent::Movement(record) => {
                Some((record.object.clone(), record.state.trajectory))
            }
            RuntimeEvent::AreaEnter { other, .. } | RuntimeEvent::AreaExit { other, .. } => self
                .characters
                .states
                .get(other)
                .map(|s| (other.clone(), s.trajectory)),
            RuntimeEvent::FixedStep | RuntimeEvent::Input(_) | RuntimeEvent::InputReleased(_) => {
                self.characters
                    .states
                    .get(owner)
                    .map(|s| (owner.clone(), s.trajectory))
            }
            _ => None,
        };
        (other, activation, trajectory)
    }
    fn process_tasks(&mut self) {
        let mut future = Vec::new();
        let now = self.game_time();
        for task in std::mem::take(&mut self.waiting) {
            if task.due <= now {
                self.ready.push_back(task);
            } else {
                future.push(task);
            }
        }
        self.waiting = future;
        // After the events and the timers due, the messages sent since the last phase.
        if !self.messages.is_empty() {
            self.deliver_messages();
        }
        while let Some(task) = self.ready.pop_front() {
            // An event of a trajectory that ended, or of a character gone, never runs.
            if task
                .context
                .trajectory
                .as_ref()
                .is_some_and(|(id, generation)| {
                    self.characters
                        .states
                        .get(id)
                        .is_none_or(|s| s.trajectory != *generation)
                })
            {
                continue;
            }
            if self.entity(&task.owner).is_none() {
                continue;
            }
            // The step's work for scripts ran out: this task and those after it go on in the
            // next step, in their order.
            if let Some(task) = self.run_script_task(task) {
                self.ready.push_front(task);
                break;
            }
        }
    }
    pub fn remove_object(&mut self, id: &str) {
        self.physics_dirty = true;
        let ids: HashSet<_> = self.scene().descendants(id).into_iter().collect();
        let mut characters = std::mem::take(&mut self.characters);
        characters.remove_entities(&ids, self.scene(), self.game_time());
        self.characters = characters;
        self.index.take();
        self.event_catalog.take();
        self.scene_mut_internal().remove_subtree(id);
        self.area_hits.retain(|owner, _| !ids.contains(owner));
        self.area_activations
            .retain(|owner, _| !ids.contains(owner));
        self.ready.retain(|task| !ids.contains(&task.owner));
        self.waiting.retain(|task| !ids.contains(&task.owner));
        self.bodies.retain(|owner, _| !ids.contains(owner));
        self.animations.retain(|owner, _| !ids.contains(owner));
        self.disabled_scripts
            .retain(|(owner, _)| !ids.contains(owner));
        if let Some(host) = &self.scripts {
            host.forget(&ids);
        }
        self.forget_script_state(&ids);
        self.overlap_pairs
            .retain(|(a, b)| !ids.contains(a) && !ids.contains(b));
        self.damage_hits.retain(|(a, _), hits| {
            if let Some(hits) = hits.upgrade() {
                hits.lock().unwrap().retain(|target| !ids.contains(target));
            }
            !ids.contains(a) && hits.strong_count() > 0
        });
        self.forget_copies(|owner| ids.contains(owner));
    }
    /// Drops the draw and copy counts of the objects `gone` names that the project lacks: an
    /// object made during the run never comes back, since copies get new IDs, while a scene
    /// reload brings back the project's own with their IDs, and their counts go on.
    fn forget_copies(&mut self, gone: impl Fn(&str) -> bool) {
        let source = &self.source;
        let mut authored: Option<HashSet<&str>> = None;
        let mut keep = |owner: &Id| {
            !gone(owner)
                || authored
                    .get_or_insert_with(|| {
                        source
                            .scenes
                            .iter()
                            .flat_map(|scene| &scene.entities)
                            .map(|entity| entity.id.as_str())
                            .collect()
                    })
                    .contains(owner.as_str())
        };
        self.run.script_rolls.retain(|(owner, ..), _| keep(owner));
        self.run.script_spawns.retain(|(owner, _), _| keep(owner));
        self.run
            .script_errors
            .retain(|(owner, _), _| owner.is_empty() || keep(owner));
        self.run
            .script_error_details
            .retain(|(owner, _), _| owner.is_empty() || keep(owner));
    }
    pub fn change_scene(&mut self, id: &str) -> Result<(), String> {
        self.index.take();
        self.event_catalog.take();
        let scene = self
            .source
            .scene(id)
            .ok_or("Cena de destino não existe")?
            .clone();
        *self
            .project
            .scene_mut(id)
            .ok_or("Cena de destino não existe")? = scene;
        self.scene_id = id.into();
        self.scene_starts.push(id.into());
        if self.scene_starts.len() > 64 {
            self.scene_starts.drain(..32);
        }
        // Per-scene state only (see the module docs): `run` carries over, but for the counts
        // of the copies left behind.
        self.forget_copies(|_| true);
        self.input_timeline = Default::default();
        self.characters = Default::default();
        self.cameras = Default::default();
        self.pending_look = [0.; 2];
        self.pending_wheel = 0.;
        self.ready.clear();
        self.waiting.clear();
        self.bodies.clear();
        self.animations.clear();
        self.disabled_scripts.clear();
        self.script_memory.clear();
        self.messages.clear();
        self.overlap_pairs.clear();
        self.area_activations.clear();
        self.damage_hits.clear();
        self.area_hits.clear();
        self.pending_pressed.clear();
        self.pending_released.clear();
        // The new scene starts unpaused, without calling on_pause: the menu that showed
        // the pause went with the old one.
        if std::mem::take(&mut self.game_paused)
            && let Some(recording) = &mut self.recording
        {
            recording.pauses.push(false);
        }
        // The camera of the new scene captures the mouse as it does by itself.
        self.cursor_shown = false;
        // Sounds already requested still play ("play a sound, then restart"): the host takes
        // them after the step. A change logic asks for drops those of scenes left within the step.
        // The music and the volumes go on; the effect loops end with the scene.
        self.run.audio.change_scene();
        self.physics_dirty = true;
        self.step_input = InputFrame::default();
        self.query_work = 0;
        self.initialize_character_states()?;
        self.begin_camera_input(&InputFrame::default());
        self.start_scripts();
        self.play_starting_animations(None);
        self.emit(RuntimeEvent::SceneStart);
        Ok(())
    }
    pub fn collider_box(&self, id: &str) -> Option<Aabb> {
        collider_box(self.scene(), id)
    }
    fn record_crossing(&mut self, area: &str, other: &str, entered: bool) {
        if let Some(recording) = &mut self.recording {
            recording.crossings.push(AreaCrossing {
                area: area.into(),
                other: other.into(),
                entered,
            });
        }
    }
    fn move_controllers(&mut self, input: &InputFrame) {
        let controllers: Vec<_> = self
            .scene()
            .entities
            .iter()
            .filter_map(|entity| {
                entity
                    .controller
                    .as_ref()
                    .filter(|controller| controller.enabled)
                    .map(|controller| (entity.id.clone(), controller.clone()))
            })
            .collect();
        if controllers.is_empty() {
            return;
        }
        let Ok(mut evaluated) = crate::metrics::timed(
            || SceneEvaluation::new(self.scene()),
            |c, ns| c.physics_prepare_ns += ns,
        ) else {
            return;
        };
        let dimensions = if self.scene().kind == SceneKind::TwoD {
            2
        } else {
            3
        };
        let mut spatial = crate::metrics::timed(
            || {
                crate::broadphase::Candidates::new(
                    evaluated.boxes.iter().enumerate().filter_map(|(i, b)| {
                        self.scene().entities[i]
                            .collider
                            .as_ref()
                            .filter(|c| c.enabled && !c.is_trigger)
                            .and_then(|_| b.map(|b| (i, b)))
                    }),
                    dimensions,
                )
            },
            |c, ns| c.physics_prepare_ns += ns,
        );
        for (id, controller) in controllers {
            let mut body_state = self.bodies.get(&id).copied().unwrap_or_default();
            let horizontal = i32::from(input.held(&controller.actions.right))
                - i32::from(input.held(&controller.actions.left));
            body_state.velocity.x = horizontal as f32 * controller.speed;
            body_state.velocity.z = if dimensions == 3 {
                (i32::from(input.held(&controller.actions.back))
                    - i32::from(input.held(&controller.actions.forward))) as f32
                    * controller.speed
            } else {
                0.0
            };
            body_state.velocity.y -= controller.gravity * FIXED_DT;
            if input.pressed(&controller.actions.jump) && body_state.grounded {
                body_state.velocity.y = controller.jump;
                body_state.grounded = false;
            }
            let displacement = if let Some(body) = evaluated
                .index
                .position(&id)
                .and_then(|i| evaluated.boxes[i])
            {
                let obstacles: Vec<_> = crate::metrics::timed(
                    || {
                        let eligible = |i: usize| {
                            let entity = &self.scene().entities[i];
                            entity.id != id
                                && !evaluated.index.related(self.scene(), &id, &entity.id)
                        };
                        spatial
                            .motion(body, body_state.velocity * FIXED_DT, |i| {
                                evaluated.boxes[i].is_some_and(|b| body.overlaps(b, dimensions))
                                    && eligible(i)
                            })
                            .into_iter()
                            .filter(|i| eligible(*i))
                            .filter_map(|i| evaluated.boxes[i])
                            .inspect(|_| crate::metrics::count(|c| c.candidates += 1))
                            .collect()
                    },
                    |c, ns| c.physics_filter_ns += ns,
                );
                let result = crate::metrics::timed(
                    || move_and_slide(body, body_state.velocity, FIXED_DT, &obstacles, dimensions),
                    |c, ns| c.physics_resolve_ns += ns,
                );
                body_state.velocity = result.velocity;
                body_state.grounded = result.grounded;
                result.delta
            } else {
                body_state.velocity * FIXED_DT
            };
            let local_delta = self
                .entity(&id)
                .and_then(|entity| entity.parent.as_deref())
                .and_then(|parent| {
                    evaluated
                        .index
                        .position(parent)
                        .and_then(|i| evaluated.worlds[i])
                })
                .map_or(displacement, |matrix| {
                    matrix.inverse().transform_vector3(displacement)
                });
            if let Some(entity) = self.entity_mut(&id) {
                entity.transform.position =
                    (Vec3::from(entity.transform.position) + local_delta).to_array();
            }
            evaluated.refresh_subtree(self.scene(), &id);
            for changed in evaluated.index.descendants(self.scene(), &id) {
                if let Some(i) = evaluated.index.position(&changed)
                    && self.scene().entities[i]
                        .collider
                        .as_ref()
                        .is_some_and(|c| c.enabled && !c.is_trigger)
                {
                    spatial.changed(i);
                }
            }
            self.bodies.insert(id, body_state);
        }
    }
    /// Plays the clips one step. A clip poses its targets only while it plays and on the step
    /// a clip that does not loop ends: one that ended or was paused leaves them where logic or
    /// anything else puts them.
    fn advance_animations(&mut self) {
        if self.animations.values().any(|player| player.playing)
            && self.scene().kind == SceneKind::ThreeD
        {
            self.physics_dirty = true;
        }
        let mut players = std::mem::take(&mut self.animations);
        // Scene order, as `emit` visits owners: the markers of one step and clips that share
        // a target never follow the map's order.
        let index = self.index();
        let mut ordered: Vec<_> = players
            .iter_mut()
            .filter(|(_, player)| player.playing)
            .collect();
        ordered.sort_by_key(|(owner, _)| index.and_then(|index| index.position(owner)));
        let mut events = Vec::new();
        for (owner, player) in ordered {
            let clip = self
                .entity(owner)
                .and_then(|entity| entity.clips.iter().find(|clip| clip.id == player.clip_id))
                .cloned();
            if let Some(mut clip) = clip {
                let previous_cycle = (player.time / f64::from(clip.duration)).floor();
                for marker in player.advance(&clip, FIXED_DT) {
                    events.push(RuntimeEvent::Animation {
                        object: owner.clone(),
                        marker,
                        clip: clip.name.clone(),
                    });
                }
                if clip.looping && (player.time / f64::from(clip.duration)).floor() > previous_cycle
                {
                    for track in &clip.tracks {
                        if let (Some(first), Some(last)) =
                            (track.keyframes.first(), track.keyframes.last())
                            && !first
                                .transform
                                .matrix()
                                .abs_diff_eq(last.transform.matrix(), 1e-4)
                        {
                            let descendants = self
                                .index()
                                .map(|i| i.descendants(self.scene(), &track.target))
                                .unwrap_or_default();
                            self.characters.looped.extend(descendants);
                        }
                    }
                }
                // The authored clip is never rewritten here.
                let mut ignored = Vec::new();
                clip.tracks.retain(|track| {
                    let keep = self.entity(&track.target).is_none_or(animated);
                    if !keep {
                        ignored.push(track.target.clone());
                    }
                    keep
                });
                for target in ignored {
                    if self.characters.ignored_tracks.insert((
                        owner.clone(),
                        clip.id.clone(),
                        target.clone(),
                    )) {
                        self.log(format!("Animação {}: trilha de {target} ignorada porque a raiz tem movimento físico próprio; anime as peças filhas.",clip.name));
                    }
                }
                player.sample(self.scene_mut_internal(), &clip);
            }
        }
        self.animations = players;
        for event in events {
            self.emit(event);
        }
    }
    fn detect_areas(&mut self) {
        if !self.scene().entities.iter().any(|e| {
            e.collider
                .as_ref()
                .is_some_and(|c| c.enabled && c.is_trigger)
        }) {
            self.overlap_pairs.clear();
            return;
        }
        let Ok(index) = SceneIndex::new(self.scene()) else {
            return;
        };
        let dimensions = if self.scene().kind == SceneKind::TwoD {
            2
        } else {
            3
        };
        let colliders: Vec<_> = {
            let view = SceneView::new(self.scene());
            self.scene()
                .entities
                .iter()
                .filter_map(|entity| {
                    let collider = entity.collider.as_ref()?;
                    if !collider.enabled {
                        return None;
                    }
                    Some((
                        entity.id.clone(),
                        collider.is_trigger,
                        view.collider_bounds(&entity.id).ok()?,
                    ))
                })
                .collect()
        };
        let spatial = crate::broadphase::Candidates::new(
            colliders.iter().enumerate().map(|(i, (_, _, b))| (i, *b)),
            dimensions,
        );
        let mut pairs = HashSet::new();
        let mut events = Vec::new();
        for (area, is_trigger, volume) in &colliders {
            if !is_trigger {
                continue;
            }
            for i in spatial.query(*volume) {
                let (other, _, target) = &colliders[i];
                crate::metrics::count(|c| c.candidates += 1);
                if area == other
                    || !volume.overlaps(*target, dimensions)
                    || index.related(self.scene(), area, other)
                {
                    continue;
                }
                let pair = (area.clone(), other.clone());
                crate::metrics::count(|c| c.overlaps += 1);
                if !self.overlap_pairs.contains(&pair) {
                    let activation = if let Some(activation) = self.area_activations.get(area) {
                        *activation
                    } else {
                        self.activate_area(area)
                    };
                    events.push(RuntimeEvent::AreaEnter {
                        area: area.clone(),
                        other: other.clone(),
                        activation,
                    });
                }
                pairs.insert(pair);
            }
        }
        // Preserve pair state for future listeners, but do not compute a full
        // difference of dense sets when no script hears exits (and no recording keeps them).
        let listened = self.hears(Callback::AreaExit);
        if listened || self.recording.is_some() {
            let mut exited: Vec<_> = self
                .overlap_pairs
                .difference(&pairs)
                .filter(|(area, other)| {
                    index.position(area).is_some_and(|i| {
                        self.scene().entities[i]
                            .collider
                            .as_ref()
                            .is_some_and(|c| c.enabled && c.is_trigger)
                    }) && index.position(other).is_some()
                })
                .cloned()
                .collect();
            exited.sort_by_key(|(a, b)| (index.position(a), index.position(b)));
            for (area, other) in exited {
                if let Some(&activation) = self.area_activations.get(&area) {
                    events.push(RuntimeEvent::AreaExit {
                        area,
                        other,
                        activation,
                    });
                }
            }
        }
        self.overlap_pairs = pairs;
        for event in events {
            match &event {
                RuntimeEvent::AreaEnter { area, other, .. } => {
                    self.record_crossing(area, other, true);
                }
                RuntimeEvent::AreaExit { area, other, .. } => {
                    self.record_crossing(area, other, false);
                    if !listened {
                        continue;
                    }
                }
                _ => {}
            }
            self.emit(event);
        }
    }
}

/// Whether a clip's track poses `target`. A physical root is owned by its controller (a 3D
/// character, a platform that moves by velocity): only its visual children are animated.
fn animated(target: &crate::document::Entity) -> bool {
    target.character3d.is_none()
        && !target
            .platform
            .as_ref()
            .is_some_and(|p| p.enabled && p.mode == crate::surface::PlatformMode::Velocity)
}

pub fn collider_box(scene: &Scene, id: &str) -> Option<Aabb> {
    let collider = scene.entity(id)?.collider.as_ref()?;
    if !collider.enabled {
        return None;
    }
    crate::spatial::collider_bounds(scene, id).ok()
}

/// The IDs of copy number `count` that the script of `(owner, script)` makes: each comes from the
/// ID of the original object or clip, so a run that makes the same copies gives them the same
/// IDs, in any order and whatever the seed. An ID the scene already has is asked again and
/// salted.
fn spawn_ids((owner, script): &(Id, String), count: u64) -> impl FnMut(&str) -> Id {
    let (owner, script) = (owner.clone(), script.clone());
    let mut salts: HashMap<Id, u64> = HashMap::new();
    move |original: &str| {
        let salt = salts.entry(original.into()).or_insert(0);
        let (count, extra) = (count.to_le_bytes(), salt.to_le_bytes());
        let mut parts = vec![
            b"oxy.script.spawn".as_slice(),
            owner.as_bytes(),
            script.as_bytes(),
            &count,
            original.as_bytes(),
        ];
        if *salt > 0 {
            parts.push(&extra);
        }
        *salt += 1;
        crate::random::derived_id(&parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::{Collider, Controller, Entity, Primitive},
        qa,
    };
    /// An object that writes 42 into its "contador" 0.1 s after the scene starts.
    fn waiting_project() -> (Project, Id) {
        let mut project = Project::new("Isolamento");
        let mut entity = Entity::new("Objeto", Some(Primitive::Rectangle));
        entity
            .attributes
            .insert("contador".into(), Value::Number(0.0));
        qa::luau(
            &mut entity,
            "local M = {}
            function M.on_start(self) self:after(0.1, M.finish) end
            function M.finish(self) self.attr.contador = 42 end
            return M",
        );
        let id = entity.id.clone();
        project.scenes[0].entities.push(entity);
        (project, id)
    }
    #[test]
    fn waits_nonblocking_play_isolated_and_stop_cancels() {
        let (project, id) = waiting_project();
        let mut runtime = qa::runtime(&project);
        assert_eq!(runtime.pending_tasks(), 1);
        runtime.advance(0.05, &InputFrame::default());
        assert_eq!(
            runtime.scene().entity(&id).unwrap().attributes["contador"],
            Value::Number(0.0)
        );
        runtime.advance(0.1, &InputFrame::default());
        assert_eq!(
            runtime.scene().entity(&id).unwrap().attributes["contador"],
            Value::Number(42.0)
        );
        assert_eq!(
            project.scenes[0].entity(&id).unwrap().attributes["contador"],
            Value::Number(0.0)
        );
        let mut runtime = qa::runtime(&project);
        runtime.stop();
        runtime.advance(10.0, &InputFrame::default());
        assert_eq!(runtime.pending_tasks(), 0);
        assert_eq!(
            runtime.scene().entity(&id).unwrap().attributes["contador"],
            Value::Number(0.0)
        );
    }
    #[test]
    fn deletion_scene_change_and_pause_cancel_or_suspend_waits() {
        let (mut project, id) = waiting_project();
        let next = Scene::new("Outra", SceneKind::TwoD);
        let next_id = next.id.clone();
        project.scenes.push(next);
        let mut runtime = qa::runtime(&project);
        runtime.set_paused(true);
        runtime.advance(1.0, &InputFrame::default());
        assert_eq!(runtime.time, 0.0);
        runtime.set_paused(false);
        runtime.remove_object(&id);
        assert_eq!(runtime.pending_tasks(), 0);
        let mut runtime = qa::runtime(&project);
        runtime.change_scene(&next_id).unwrap();
        assert_eq!(runtime.pending_tasks(), 0);
        // Hosts that never take the scene starts keep a bounded list.
        for _ in 0..100 {
            runtime.change_scene(&next_id).unwrap();
        }
        assert!(runtime.scene_starts.len() <= 64);
        assert!(runtime.scene_starts.iter().all(|id| *id == next_id));
        // The game pause holds the wait for as long as it lasts; it then ends on time.
        let mut runtime = qa::runtime(&project);
        assert!(runtime.set_game_paused(true));
        assert!(!runtime.set_game_paused(true), "already paused");
        runtime.advance(1.0, &InputFrame::default());
        for _ in 0..60 {
            runtime.advance(FIXED_DT, &InputFrame::default());
        }
        assert_eq!(runtime.pending_tasks(), 1);
        assert_eq!(runtime.game_time(), 0.0);
        assert!(runtime.time > 1.0);
        runtime.set_game_paused(false);
        for _ in 0..5 {
            runtime.advance(FIXED_DT, &InputFrame::default());
        }
        assert_eq!(
            runtime.scene().entity(&id).unwrap().attributes["contador"],
            Value::Number(0.0)
        );
        runtime.advance(FIXED_DT, &InputFrame::default());
        assert_eq!(
            runtime.scene().entity(&id).unwrap().attributes["contador"],
            Value::Number(42.0)
        );
    }

    /// A 2D scene that falls (a controller), counts steps and keeps each one's time, logs
    /// input and keeps the time `time.now` gives it, waits 0.1 s at the start, pauses on
    /// "pausar", has a world object and a Continuar button that resumes, a button hidden in a
    /// group, and logs each change of the game pause.
    fn pausing_project() -> (Project, [Id; 5]) {
        let mut project = Project::new("Pausa do jogo");
        project.input_bindings.insert("pausar".into(), "P".into());
        let mut faller = Entity::new("Móvel", Some(Primitive::Rectangle));
        faller.controller = Some(Controller::default());
        faller.collider = Some(Collider::default());
        faller.transform.position[1] = 50.0;
        let mut clock = Entity::new("Relógio", None);
        for attribute in ["contador", "tempo_passo", "tempo_entrada"] {
            clock
                .attributes
                .insert(attribute.into(), Value::Number(0.0));
        }
        qa::luau(
            &mut clock,
            "local M = {}
            function M.on_start(self) self:after(0.1, M.finish) end
            function M.finish(self) self.attr.contador = 42 end
            function M.on_step(self)
                print('passo')
                self.attr.tempo_passo = time.now()
            end
            function M.on_input(self, action, phase)
                if phase ~= 'pressed' then return end
                if action == 'Atacar' then
                    print('entrada')
                    self.attr.tempo_entrada = time.now()
                elseif action == 'pausar' then
                    game.pause()
                end
            end
            function M.on_pause(self, paused) print(if paused then 'pause' else 'resume') end
            return M",
        );
        let mut target = Entity::new("Alvo", Some(Primitive::Rectangle));
        target.transform.position[0] = 10.0;
        qa::on(&mut target, "on_click", "print('mundo')");
        let button = || crate::document::UiElement {
            kind: crate::document::UiKind::Button,
            ..Default::default()
        };
        let mut resume = Entity::new("Continuar", None);
        resume.ui = Some(button());
        qa::on(&mut resume, "on_click", "game.resume()");
        let mut group = Entity::new("Grupo oculto", None);
        group.visible = false;
        let mut hidden = Entity::new("Escondido", None);
        hidden.parent = Some(group.id.clone());
        hidden.ui = Some(button());
        qa::on(&mut hidden, "on_click", "print('oculto')");
        let ids = [
            faller.id.clone(),
            clock.id.clone(),
            target.id.clone(),
            resume.id.clone(),
            hidden.id.clone(),
        ];
        project.scenes[0].kind = SceneKind::TwoD;
        project.scenes[0]
            .entities
            .extend([faller, clock, target, resume, group, hidden]);
        validate_project(&project).unwrap();
        (project, ids)
    }
    #[test]
    fn game_pause_freezes_world_but_runs_input_and_ui_clicks() {
        let (mut project, [faller, clock, target, resume, hidden]) = pausing_project();
        let other = Scene::new("Outra", SceneKind::TwoD);
        let other_id = other.id.clone();
        project.scenes.push(other);
        let mut runtime = qa::runtime(&project);
        let count = |runtime: &Runtime, text: &str| {
            runtime
                .logs
                .iter()
                .filter(|l| l.text.ends_with(text))
                .count()
        };
        let height =
            |runtime: &Runtime| runtime.scene().entity(&faller).unwrap().transform.position[1];
        let attribute = |runtime: &Runtime, name: &str| {
            runtime.scene().entity(&clock).unwrap().attributes[name].clone()
        };
        let counter = |runtime: &Runtime| attribute(runtime, "contador");
        let pressed = |action: &str| InputFrame {
            pressed: [action.to_owned()].into(),
            ..Default::default()
        };
        for _ in 0..2 {
            runtime.advance(FIXED_DT, &InputFrame::default());
        }
        assert_eq!(count(&runtime, "passo"), 2);
        let falling = height(&runtime);
        assert!(falling < 50.0);
        assert_eq!(
            runtime.game_time(),
            runtime.time,
            "the same clock until a pause"
        );
        assert!(runtime.has_pause_menu());

        assert!(runtime.set_game_paused(true));
        let (time, game_time) = (runtime.time, runtime.game_time());
        for step in 0..60 {
            let input = if step == 30 {
                pressed("atacar")
            } else {
                InputFrame::default()
            };
            runtime.advance(FIXED_DT, &input);
        }
        assert!(runtime.game_paused());
        assert_eq!(count(&runtime, "pause"), 1, "{:?}", runtime.logs);
        assert_eq!(height(&runtime), falling, "the controller stands still");
        assert_eq!(count(&runtime, "passo"), 2, "on_step waits");
        assert_eq!(counter(&runtime), Value::Number(0.0), "the wait waits");
        assert_eq!(count(&runtime, "entrada"), 1, "input still runs");
        assert!((runtime.time - time - 1.0).abs() < 1e-3);
        assert_eq!(runtime.game_time(), game_time);
        // time.now, read half a second into the pause, gave the game clock that stood still.
        assert_eq!(
            attribute(&runtime, "tempo_entrada"),
            Value::Number(game_time)
        );

        // World objects take no click in the pause; hidden elements never do, with a line.
        runtime.click(&target);
        runtime.click(&hidden);
        runtime.advance(FIXED_DT, &InputFrame::default());
        assert_eq!(count(&runtime, "mundo"), 0);
        assert_eq!(count(&runtime, "oculto"), 0);
        let ignored = "Clique ignorado: Escondido está oculto (ele mesmo ou um grupo acima dele).";
        assert!(
            runtime.logs.iter().any(|l| l.text == ignored),
            "{:?}",
            runtime.logs
        );
        // The engine's pause over the game's: resuming it goes back to the game pause.
        runtime.set_paused(true);
        runtime.advance(1.0, &InputFrame::default());
        runtime.set_paused(false);
        assert!(runtime.game_paused());
        runtime.advance(FIXED_DT, &InputFrame::default());
        assert_eq!(height(&runtime), falling);

        // Continuar resumes; the world waits for the next step.
        runtime.click(&resume);
        runtime.advance(FIXED_DT, &InputFrame::default());
        assert!(!runtime.game_paused());
        assert_eq!(count(&runtime, "resume"), 1);
        assert_eq!(height(&runtime), falling);
        runtime.advance(FIXED_DT, &InputFrame::default());
        assert!(height(&runtime) < falling);
        assert_eq!(count(&runtime, "passo"), 3);
        // on_step reads the game clock as well, behind the run clock by the pause.
        assert_eq!(
            attribute(&runtime, "tempo_passo"),
            Value::Number(runtime.game_time())
        );
        assert!(runtime.time - runtime.game_time() > 1.0);
        runtime.click(&target);
        runtime.advance(FIXED_DT, &InputFrame::default());
        assert_eq!(count(&runtime, "mundo"), 1, "world clicks are back");
        // The wait counts game time only: 0.1 s (6 steps) from the start, 2 + 2 already gone.
        assert_eq!(counter(&runtime), Value::Number(0.0));
        runtime.advance(FIXED_DT, &InputFrame::default());
        assert_eq!(counter(&runtime), Value::Number(0.0), "5 steps");
        runtime.advance(FIXED_DT, &InputFrame::default());
        assert_eq!(counter(&runtime), Value::Number(42.0), "6 steps");

        // Logic that pauses within a step skips that step's world phase.
        let before = height(&runtime);
        runtime.advance(FIXED_DT, &pressed("pausar"));
        assert!(runtime.game_paused());
        assert_eq!(height(&runtime), before);
        assert_eq!(count(&runtime, "pause"), 2);
        // A scene change ends the pause, without the event.
        runtime.change_scene(&other_id).unwrap();
        assert!(!runtime.game_paused());
        assert!(!runtime.has_pause_menu());
        assert!(runtime.scene_state_in_use().is_empty());
        assert_eq!(runtime.script_errors().count(), 0);
    }
    #[test]
    fn controller_falls_lands_and_jump_does_not_tunnel() {
        let mut project = Project::new("Colisões");
        let mut entity = Entity::new("Móvel", Some(Primitive::Rectangle));
        entity.controller = Some(Controller::default());
        entity.collider = Some(Collider::default());
        entity.transform.position[1] = 3.0;
        let id = entity.id.clone();
        let mut floor = Entity::new("Chão", Some(Primitive::Rectangle));
        floor.transform.position[1] = -0.5;
        floor.collider = Some(Collider {
            size: [30.0, 1.0, 1.0],
            ..Collider::default()
        });
        project.scenes[0].entities = vec![entity, floor];
        let mut runtime = Runtime::new(&project, &project.start_scene).unwrap();
        for _ in 0..120 {
            runtime.advance(FIXED_DT, &InputFrame::default());
        }
        assert!((runtime.scene().entity(&id).unwrap().transform.position[1] - 0.5).abs() < 0.0001);
        let input = InputFrame {
            pressed: BTreeSet::from(["pular".into()]),
            held: BTreeSet::new(),
            released: BTreeSet::new(),
            ..Default::default()
        };
        runtime.advance(FIXED_DT, &input);
        assert!(runtime.scene().entity(&id).unwrap().transform.position[1] > 0.5);
        let before = runtime.time;
        runtime.advance(200.0, &InputFrame::default());
        assert!(runtime.time - before <= f64::from(FIXED_DT) * MAX_STEPS as f64 + 1e-6);
    }
    #[test]
    fn recording_keeps_crossings_whose_objects_logic_removes() {
        let mut project = Project::new("Gravação");
        let mut coin = Entity::new("Moeda", None);
        coin.collider = Some(Collider {
            is_trigger: true,
            ..Collider::default()
        });
        qa::on(&mut coin, "on_area_enter", "self:destroy()");
        let mut target = Entity::new("Caixa", None);
        target.collider = Some(Collider::default());
        let (coin_id, target_id) = (coin.id.clone(), target.id.clone());
        project.scenes[0].entities = vec![coin, target];
        let mut plain = qa::runtime(&project);
        plain.advance(FIXED_DT, &InputFrame::default());
        assert!(plain.recording.is_none(), "only hosts that ask record");
        let options = RuntimeOptions {
            scripts: qa::sources(&project),
            record: true,
            ..Default::default()
        };
        let mut runtime = Runtime::with_options(&project, &project.start_scene, options).unwrap();
        runtime.advance(FIXED_DT, &InputFrame::default());
        assert!(runtime.scene().entity(&coin_id).is_none());
        assert_eq!(
            runtime.recording.as_ref().unwrap().crossings,
            [AreaCrossing {
                area: coin_id,
                other: target_id,
                entered: true,
            }]
        );
    }

    #[test]
    fn spawned_root_translation_animation_retains_configured_spawn_offset() {
        use crate::animation::{Clip, Interpolation, Keyframe, sample_clip};
        let mut project = Project::new("Spawn animado");
        let mut entity = Entity::new("Base", None);
        entity.transform.position = [5.0, 2.0, 3.0];
        let mut clip = Clip::new("Translação da raiz");
        clip.insert_key(
            &entity.id,
            Keyframe {
                time: 0.0,
                transform: entity.transform.clone(),
                interpolation: Interpolation::Linear,
            },
        );
        let mut end = entity.transform.clone();
        end.position = [7.0, 4.0, 3.0];
        clip.insert_key(
            &entity.id,
            Keyframe {
                time: 1.0,
                transform: end,
                interpolation: Interpolation::Linear,
            },
        );
        entity.clips.push(clip);
        qa::on(
            &mut entity,
            "on_click",
            "self:clone({ offset = vector.create(4, 3, -2) })",
        );
        let original = entity.id.clone();
        project.scenes[0].entities.push(entity);
        let mut runtime = qa::runtime(&project);
        runtime.click(&original);
        runtime.advance(FIXED_DT, &InputFrame::default());
        let spawned = runtime
            .scene()
            .entities
            .iter()
            .find(|entity| entity.id != original)
            .unwrap();
        assert_eq!(spawned.transform.position, [9.0, 5.0, 1.0]);
        let id = spawned.id.clone();
        let clip = spawned.clips[0].clone();
        sample_clip(runtime.scene_mut(), &clip, 1.0);
        assert_eq!(
            runtime.scene().entity(&id).unwrap().transform.position,
            [11.0, 7.0, 1.0]
        );
        assert_eq!(
            runtime
                .scene()
                .entity(&original)
                .unwrap()
                .transform
                .position,
            [5.0, 2.0, 3.0]
        );
    }
}
