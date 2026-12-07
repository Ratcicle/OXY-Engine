//! Runs a game without a window for a simulated time and reports what happened: scene
//! changes, logs, logic actions, sounds and changes of what plays, movement and area events,
//! the game pause, the game camera, the game interface, the state of watched objects, the game
//! variables, the progress saved, what plays and a hash of the whole state at the end. Used by
//! the MCP server so an agent can test a change, and by tests. On request a second copy runs
//! alongside on the same inputs, to check that the run repeats itself step by step, and a bot
//! plays one character along a path of points (see [`crate::bot`]).
//!
//! Everything runs on a copy of the project: `setup` commands and `spawn` change only that
//! copy. Timed inputs live here, not in the runtime, so a scene change or reload neither
//! drops the inputs still to come nor releases the keys being held. Area crossings, movement
//! events and spawned objects come from the runtime's `Recording`, taken when they happen, so
//! logic that removes the objects involved in the same step cannot hide them.
use crate::{
    audio::{AudioChange, AudioSettings, ChangeKind, Channel},
    bot::{self, Bot, BotEvent, BotState, StuckReason},
    character::{CameraMode, CharacterState, MovementEvent, Posture},
    command::{self, Applied, Command},
    document::*,
    game_ui::{self, UiState},
    graph::{self, Edge, Graph, PortType},
    input_actions,
    input_timeline::{InputChange, InputTimeline, TimedInput},
    random,
    runtime::{
        FIXED_DT, InputFrame, LogLevel, LogLine, NodeTrace, PHASE_NAMES, Recording, Runtime,
        RuntimeOptions, ScriptErrorCount, ScriptLocation, ScriptState,
    },
    save::{self, SaveRequest, SaveSlot},
    script::{ScriptHost, ScriptSources, StackFrame},
    variables,
};
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    sync::Arc,
};

/// Longest simulation one request may ask for.
pub const MAX_SECONDS: f64 = 600.;
/// Most entries one report list keeps; older ones are dropped and counted in `truncated`.
pub const MAX_ENTRIES: usize = 300;
/// Smallest and largest side of the game view a run lays out the interface in, in pixels.
pub const MIN_VIEW: u32 = 16;
pub const MAX_VIEW: u32 = 4096;
/// Most samples a watched object reports, the final state included.
pub const MAX_SAMPLES: usize = 120;
/// About the most bytes of JSON the scripts' states (see [`Sample::state`]) take in one report:
/// room for a counter or a short list watched in every one of [`MAX_SAMPLES`] samples, or a
/// big table at the end, while an answer stays far from the megabytes that the memory of a few
/// objects (up to 64 KB for each object and script) in every sample could make. The final
/// states are fitted first, then the other samples from the most recent back. Each earlier
/// sample is also cut as it is taken, to its share of the cap (see `Sampler::state_room`), so
/// a big table does not pile up while the run goes.
pub const MAX_STATE_BYTES: usize = 32 * 1024;
/// Steps a run keeps to spread `samples` over the time it ran when `until` or Sair do jogo stops
/// it early: past it, every other one goes and only every second step after is kept, and so on.
pub const SPREAD_KEPT: usize = 1024;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum InputEvent {
    /// Starts holding an input action of the project: its ID, its name or `"$N"` from setup.
    /// Actions the project does not have are refused.
    Press {
        at: f64,
        action: String,
    },
    Release {
        at: f64,
        action: String,
    },
    /// Analog movement intent: right and forward, -1 to 1.
    Movement {
        at: f64,
        value: [f32; 2],
    },
    /// Relative look displacement.
    Look {
        at: f64,
        value: [f32; 2],
    },
    /// Clicks an object or its interface button, by its ID or name. A hidden element takes no
    /// click, nor does a world object in the game pause, as in the game, nor an object that is
    /// not in the running scene (a log line says so). Or clicks the game view at `point`, x and
    /// y in its pixels from the top-left corner: the topmost visible button there takes it, as
    /// in the game (see [`game_ui::button_at`]).
    Click {
        at: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entity: Option<Id>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        point: Option<[f32; 2]>,
    },
    /// What Esc does in the game: pauses or resumes it when the scene has a pause menu (logic
    /// listening to Ao pausar ou retomar); otherwise a log line says there is none.
    Escape {
        at: f64,
    },
    /// Turns the mouse wheel by `value` notches, up when positive, as the window reads it: the
    /// actions bound to WheelUp (or WheelDown) are pressed and released in that step, and when
    /// none is, the turn zooms the camera ([`InputFrame::wheel`]).
    Wheel {
        at: f64,
        value: f32,
    },
}
impl InputEvent {
    fn at(&self) -> f64 {
        match self {
            Self::Press { at, .. }
            | Self::Release { at, .. }
            | Self::Movement { at, .. }
            | Self::Look { at, .. }
            | Self::Click { at, .. }
            | Self::Escape { at }
            | Self::Wheel { at, .. } => *at,
        }
    }
}

/// How the report lists the logic actions that ran.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActionsMode {
    None,
    /// One entry per object name and action, with count and first and last time: objects
    /// that share a name, such as spawned copies, share a line. The `MAX_ENTRIES` lines most
    /// recently active stay.
    #[default]
    Summary,
    /// Every action with its time, the most recent `MAX_ENTRIES`.
    All,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ActionFilter {
    /// Only actions of these objects.
    #[serde(default)]
    pub objects: Vec<Id>,
    /// Only these operations (e.g. `action.scene`).
    #[serde(default)]
    pub operations: Vec<String>,
    /// Operations left out. An event operation also leaves out the actions that only it
    /// starts, except scene changes (`action.scene`). Absent: `event.step` (per-step logic and
    /// timers), unless `operations` is given.
    #[serde(default)]
    pub exclude_operations: Option<Vec<String>>,
}

/// What a sample of a watched object reports.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Position,
    Rotation,
    Scale,
    Visible,
    Attributes,
    Character,
    /// What the object's scripts keep: their memory and timers ([`Runtime::script_state`]), in
    /// every sample; the final state has it unasked.
    State,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub enum AttributeFilter {
    All(bool),
    Names(Vec<String>),
}

/// An object to report: its ID or name (see [`Project::find_entity`]), or `{id, fields?,
/// attributes?}`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(try_from = "Json")]
pub struct Watch {
    pub id: Id,
    /// Position, visible and attributes when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<Field>>,
    /// `false` leaves the attributes out; a list keeps only those names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attributes: Option<AttributeFilter>,
}
impl From<Id> for Watch {
    fn from(id: Id) -> Self {
        Self {
            id,
            fields: None,
            attributes: None,
        }
    }
}
impl TryFrom<Json> for Watch {
    type Error = String;
    fn try_from(value: Json) -> Result<Self, String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Detailed {
            id: Id,
            #[serde(default)]
            fields: Option<Vec<Field>>,
            #[serde(default)]
            attributes: Option<AttributeFilter>,
        }
        match value {
            Json::String(id) => Ok(id.into()),
            other => serde_json::from_value::<Detailed>(other)
                .map(|d| Self {
                    id: d.id,
                    fields: d.fields,
                    attributes: d.attributes,
                })
                .map_err(|e| e.to_string()),
        }
    }
}

/// Places an object of the start scene (by ID or name) before the run, in world space.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Spawn {
    pub entity: Id,
    pub position: [f32; 3],
    /// Turn around the vertical axis, degrees; the rotation is kept when absent.
    #[serde(default)]
    pub yaw: Option<f32>,
}

/// Stops the run at the first moment any condition holds; `seconds` stays the upper bound.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Until {
    /// `true`: any scene start, reloads included; a scene's ID or name: that scene starting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_change: Option<SceneCondition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_contains: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribute: Option<AttributeCondition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variable: Option<VariableCondition>,
    /// The object no longer exists in the running scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_absent: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<EventCondition>,
    /// `true`: the game pause starts; `false`: it ends (a scene change ending it included).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<bool>,
    /// A sound, by the audio's ID or name, starts playing: once or in a loop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
    /// The request's bot is done with its path, stuck, or either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<BotEnd>,
    /// Not a condition: once one holds, the run goes on this many seconds more (past `seconds`
    /// too, the whole run within [`MAX_SECONDS`]) before it ends, so the report and a capture
    /// show what came after; `stopped_at` still says when the condition held.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then_seconds: Option<f64>,
}
/// How a bot ends: at the end of its path or stuck; `Any` stands for either in `until`.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BotEnd {
    Done,
    Stuck,
    Any,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub enum SceneCondition {
    Any(bool),
    Scene(Id),
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AttributeCondition {
    pub entity: Id,
    pub name: String,
    pub op: Comparison,
    /// A plain number, boolean or text, or a tagged value such as `{"Number": 3}`, of the
    /// attribute's type. For an object attribute, a text is the object, by ID or name (`"$N"`
    /// too); for a surface one, its ID.
    #[serde(deserialize_with = "plain_or_tagged")]
    pub value: Value,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VariableCondition {
    /// The game variable's ID or name (`"$N"` too).
    pub variable: String,
    /// The key whose value is compared; empty or absent, the variable's own value.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    pub op: Comparison,
    /// A plain number, boolean or text, or a tagged value such as `{"Vector3": [0, 1, 0]}`, of
    /// the variable's type.
    #[serde(deserialize_with = "plain_or_tagged")]
    pub value: Value,
}
fn plain_or_tagged<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Value, D::Error> {
    match Json::deserialize(deserializer)? {
        Json::Number(n) => n
            .as_f64()
            .map(Value::Number)
            .ok_or_else(|| serde::de::Error::custom("número inválido")),
        Json::Bool(b) => Ok(Value::Bool(b)),
        Json::String(s) => Ok(Value::Text(s)),
        other => serde_json::from_value(other).map_err(serde::de::Error::custom),
    }
}
fn plain_or_tagged_values<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<BTreeMap<String, Value>>, D::Error> {
    let Some(values) = Option::<BTreeMap<String, Json>>::deserialize(deserializer)? else {
        return Ok(None);
    };
    values
        .into_iter()
        .map(|(label, value)| {
            let value = plain_or_tagged(value)
                .map_err(|error| serde::de::Error::custom(format!("{label}: {error}")))?;
            Ok((label, value))
        })
        .collect::<Result<_, D::Error>>()
        .map(Some)
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Comparison {
    #[serde(rename = "==")]
    Equal,
    #[serde(rename = "!=")]
    NotEqual,
    #[serde(rename = "<")]
    Less,
    #[serde(rename = "<=")]
    LessOrEqual,
    #[serde(rename = ">")]
    Greater,
    #[serde(rename = ">=")]
    GreaterOrEqual,
}
impl Comparison {
    fn symbol(self) -> &'static str {
        match self {
            Self::Equal => "==",
            Self::NotEqual => "!=",
            Self::Less => "<",
            Self::LessOrEqual => "<=",
            Self::Greater => ">",
            Self::GreaterOrEqual => ">=",
        }
    }
    fn ordered(self) -> bool {
        !matches!(self, Self::Equal | Self::NotEqual)
    }
    fn holds(self, a: &Value, b: &Value) -> bool {
        match self {
            Self::Equal => a == b,
            Self::NotEqual => a != b,
            _ => {
                let (Some(a), Some(b)) = (a.number(), b.number()) else {
                    return false;
                };
                match self {
                    Self::Less => a < b,
                    Self::LessOrEqual => a <= b,
                    Self::Greater => a > b,
                    _ => a >= b,
                }
            }
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EventCondition {
    pub kind: EventKind,
    /// Only events involving this object, on either side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<Id>,
}

/// Movement and area events, named as in the logic node "Evento de personagem".
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Jump,
    Land,
    Leave,
    Side,
    Surface,
    Posture,
    AreaEnter,
    AreaExit,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SimulationRequest {
    /// Scene to start in, by its ID or name; the project's start scene when absent.
    #[serde(default)]
    pub scene: Option<Id>,
    /// Simulated seconds; the upper bound when `until` is set.
    pub seconds: f64,
    #[serde(default)]
    pub inputs: Vec<InputEvent>,
    /// Objects reported in every sample.
    #[serde(default)]
    pub watch: Vec<Watch>,
    /// Evenly spaced samples of the watched objects, this many, the last one being the final
    /// state (0 or 1 report only the final state; at most [`MAX_SAMPLES`], and at most one per
    /// step). They are spaced across the time the run lasts: across `seconds`, or, when `until`
    /// or Sair do jogo stops it early, across the time it ran, each at the step nearest its
    /// place (in runs longer than [`SPREAD_KEPT`] steps, within 1/[`SPREAD_KEPT`] of the run
    /// from it).
    #[serde(default)]
    pub samples: u32,
    /// A sample every this many seconds of run time (at most one per step), in place of
    /// `samples`, and the final state: the most recent [`MAX_SAMPLES`] stay, the final state
    /// among them, and those dropped are counted in the report's `truncated`.
    #[serde(default)]
    pub sample_every: Option<f64>,
    /// Samples at these run times, in seconds from 0 to `seconds` (each at the step nearest it;
    /// 0 is the start), in place of `samples` and `sample_every`, and the final state: at most
    /// [`MAX_SAMPLES`] − 1 times, for [`MAX_SAMPLES`] with it. Times past the end of a run that
    /// stopped early are not taken.
    #[serde(default)]
    pub samples_at: Vec<f64>,
    /// Commands applied to the copy before the run, as in a batch; commands without a scene
    /// use the start scene. IDs they create are `"$N"` (or `"$N.M"`) in watch, inputs, spawn,
    /// bot and until. update_variable here gives a game variable another initial value.
    #[serde(default)]
    pub setup: Vec<Command>,
    #[serde(default)]
    pub spawn: Option<Spawn>,
    #[serde(default)]
    pub until: Option<Until>,
    #[serde(default)]
    pub actions: ActionsMode,
    #[serde(default)]
    pub actions_filter: ActionFilter,
    /// Width and height in pixels of the game view that lays out `ui` ([`MIN_VIEW`] to
    /// [`MAX_VIEW`] a side); a side absent is the window's of the exported game (see
    /// [`game_view`]) of the copy the run starts from, setup included.
    #[serde(default)]
    pub view_size: [Option<u32>; 2],
    /// Reports the game interface at the end; on unless `false`.
    #[serde(default = "on")]
    pub ui: bool,
    /// What Sortear número draws from, 0 to [`random::MAX_SEED`]: the same seed and inputs
    /// repeat the draws.
    #[serde(default)]
    pub seed: u64,
    /// Runs a second copy of the game alongside, with the same inputs, and compares the two
    /// states after every step: the report's `replay` says whether they stayed the same.
    #[serde(default)]
    pub check_replay: bool,
    /// Runs another copy alongside, with the same inputs, whose scripts' VM is made anew every
    /// 30 steps and at steps drawn from the step's number, keeping the game's state, and
    /// compares the two after every step: the report's `vm_reset` says whether they stayed the
    /// same. A script that keeps anything in its VM between calls, which a reload, a restore or
    /// the network would lose, makes them differ.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub check_vm_reset: bool,
    /// The progress a returning player has, which starts the persistent game variables: each
    /// one by ID or name (`"$N"` too), `"name · key"` for the value of a key, with a plain or
    /// tagged value of its type. Absent, the game runs as on a fresh install; the report's
    /// `save` has this shape, so a run can start where another left off.
    #[serde(default, deserialize_with = "plain_or_tagged_values")]
    pub save: Option<BTreeMap<String, Value>>,
    /// Plays one 3D character along a path of points, in place of the movement inputs, once
    /// the character's scene runs (any scene of the project); its objects go by ID, name or
    /// `"$N"` from setup. The report's `bot` says how it went.
    #[serde(default)]
    pub bot: Option<Bot>,
}
impl SimulationRequest {
    /// Reads a `save` given apart from the rest of a request, as the MCP tools take it.
    pub fn read_save(value: Json) -> Result<BTreeMap<String, Value>, serde_json::Error> {
        plain_or_tagged_values(value).map(Option::unwrap_or_default)
    }
}
fn on() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Named {
    pub id: Id,
    pub name: String,
}
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Sample {
    pub time: f64,
    pub present: bool,
    /// World position.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 3]>,
    /// World rotation, XYZ Euler degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<[f32; 3]>,
    /// World scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attributes: Option<BTreeMap<String, Value>>,
    /// Only for 3D characters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character: Option<CharacterSample>,
    /// What the object's scripts keep, by path: in the final state, and in every sample with
    /// [`Field::State`]; absent when they keep nothing. The states of a report hold about
    /// [`MAX_STATE_BYTES`] at most (see [`fit_states`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<BTreeMap<String, ScriptState>>,
    /// Part of `state`, or all of it, was left out to keep the report's states within
    /// [`MAX_STATE_BYTES`].
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct CharacterSample {
    /// Total velocity, a moving support's included.
    pub velocity: [f32; 3],
    /// Horizontal speed.
    pub speed: f32,
    pub grounded: bool,
    /// standing, crouched or sliding.
    pub posture: &'static str,
    pub sliding: bool,
    pub sprinting: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support: Option<SupportSample>,
    /// Body facing, camera turn and camera pitch, degrees.
    pub yaw: f32,
    pub look_yaw: f32,
    pub pitch: f32,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SupportSample {
    pub id: Id,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<Named>,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Watched {
    pub id: Id,
    pub name: String,
    pub samples: Vec<Sample>,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Event {
    pub time: f64,
    pub text: String,
}
/// A sound played once (no `kind`), or a change logic made to what plays.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SoundEvent {
    pub time: f64,
    /// The audio's name; for a stop of every loop, "Todos os sons do canal"; for a volume, the
    /// channel's label.
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ChangeKind>,
    /// A loop that starts (or starts over), not one already playing that only takes another
    /// volume, as a restarted scene asking for its music at another volume.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub started: bool,
    /// music or effects (always effects for a sound played once); all for a stop of both,
    /// master for the general volume.
    pub channel: &'static str,
    /// What a loop or a volume was set to; a one-shot's when below 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
    /// How loud it is heard: its volume times its channel's and the general volume, as they
    /// are when the step ends and the game plays it. For a volume, what a sound at full volume
    /// on that channel is heard at; 0 for a stop.
    pub effective_volume: f64,
    /// Seconds a loop fades in, or loops stopped fade out, when not at once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fade: Option<f64>,
}
/// A sound the game keeps playing at the end.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PlayingSound {
    pub asset: Id,
    pub name: String,
    pub volume: f64,
}
/// What the game keeps playing at the end, and the run's volumes.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AudioReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub music: Option<PlayingSound>,
    /// The effect loops.
    pub loops: Vec<PlayingSound>,
    pub volumes: AudioSettings,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SceneChange {
    pub time: f64,
    pub scene: Id,
    pub name: String,
    /// The scene that was already running started again.
    pub reload: bool,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Log {
    pub time: f64,
    pub text: String,
    /// warn (a script's warn(), the summary of the lines a script file wrote past its cap in a
    /// step) or error (a script error); none on plain lines, node lines included.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<LogLevel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<Named>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<NodeRef>,
    /// The script line that wrote it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<ScriptLocation>,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct NodeRef {
    pub id: Id,
    pub operation: String,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ActionSummary {
    /// "Object · Action".
    pub text: String,
    pub count: usize,
    pub first: f64,
    pub last: f64,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(untagged)]
pub enum Actions {
    Summary(Vec<ActionSummary>),
    All(Vec<Event>),
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct GameEvent {
    pub time: f64,
    pub kind: EventKind,
    /// The character, or the object that entered or left an area.
    pub object: Named,
    /// The area, the wall touched or the support landed on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other: Option<Named>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub posture: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<Named>,
    /// Impact speed of a landing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct CameraReport {
    pub active: Named,
    /// first_person, third_person or fixed.
    pub mode: &'static str,
    pub position: [f32; 3],
    pub forward: [f32; 3],
    /// Vertical field of view, degrees.
    pub fov: f32,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct StoppedAt {
    pub time: f64,
    /// The `until` condition that held.
    pub reason: &'static str,
    /// The event that met an `event` condition.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<EventKind>,
    /// For quit, the object whose logic asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<Named>,
    /// What happened, in words.
    pub detail: String,
    /// With `then_seconds`: when the run ended, that long after `time`, or sooner when Sair do
    /// jogo ended it (which `detail` then adds).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<f64>,
}
/// Two copies of the game run side by side on the same inputs, compared after every step.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ReplayCheck {
    /// The two stayed the same to the end.
    pub identical: bool,
    /// Steps compared: all of the run's, or up to the one where the two first differed. The
    /// start, before the first step, is compared too.
    pub steps: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_difference: Option<ReplayDifference>,
    /// Why the check stopped before the states differed: only the check of a VM made anew, whose
    /// VM did not start or whose scripts that ran did not load in the new one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ReplayDifference {
    pub time: f64,
    /// The object that differed; none for the run's own state (scene, time, input, tasks,
    /// areas, characters, random, variables.<name>, save, audio, camera).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<Named>,
    /// What differed, a part of [`crate::runtime::StateDigest`]: transform, attributes.<name>,
    /// document, character… for an object; exists when only one copy has it, order when both
    /// have it in another scene order.
    pub part: String,
}

/// A request of Salvar progresso (write, with the values saved) or Apagar progresso (clear).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SaveEvent {
    pub time: f64,
    pub kind: SaveKind,
    /// What a write saved, as in `variables`: up to `MAX_ENTRIES`, the variables' own values
    /// first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<BTreeMap<String, Value>>,
    /// Values of a write left out of `values`.
    #[serde(skip_serializing_if = "is_zero")]
    pub values_truncated: usize,
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SaveKind {
    Write,
    Clear,
}
fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// A change of the game pause: `paused` is the new state.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PauseEvent {
    pub time: f64,
    pub paused: bool,
}

/// How the request's bot went. The fields are those of its latest run: each new start of its
/// character's scene after it took over (a reload, or the game coming back to it) starts the
/// path over, and the run so far goes to `earlier`.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BotReport {
    /// The character it played.
    pub entity: Named,
    /// When it took over: `start` after the latest start of its character's scene. Absent, it
    /// never did: that scene never ran, or `start` came after the run ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<f64>,
    /// The points it reached, in order.
    pub reached: Vec<BotPoint>,
    /// When it left the last point, its wait and jump there done; or when logic began holding
    /// the character on the way to the last point (see `held_by`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done_at: Option<f64>,
    /// Where it gave up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stuck: Option<BotStuck>,
    /// The reasons logic held the character's movement by (Bloquear / liberar entrada) when the
    /// bot let go: with `stuck` reason held, or with `done_at` when the hold began on the way
    /// to the last point.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub held_by: Vec<String>,
    /// The runs before the latest, oldest first (the most recent `MAX_ENTRIES`): one that a new
    /// start of the scene cut short has neither `done_at` nor `stuck`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<BotRunReport>,
}
/// A run of the bot along its path that a new start of its character's scene ended, with the
/// fields of [`BotReport`].
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BotRunReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<f64>,
    pub reached: Vec<BotPoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done_at: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stuck: Option<BotStuck>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub held_by: Vec<String>,
}
/// A point the bot reached: its index in the path, from 0, and where the character stood.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BotPoint {
    pub index: usize,
    pub time: f64,
    pub position: [f32; 3],
}
/// The point the bot came no nearer to, where the character stood and how far from it, why
/// ([`StuckReason`]) and the object the character last stood on.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BotStuck {
    pub index: usize,
    pub time: f64,
    pub position: [f32; 3],
    pub distance: f32,
    pub reason: StuckReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_support: Option<Named>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SimulationReport {
    pub seconds: f64,
    pub start_scene: Id,
    pub final_scene: Id,
    /// The seed the draws came from, the one asked for.
    pub seed: u64,
    /// [`Runtime::state_hash`] at the end, 16 hex digits: runs that ended in the same state
    /// have the same one. The seed is part of the state, draws or not.
    pub state_hash: String,
    /// The replay check, when asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replay: Option<ReplayCheck>,
    /// The check of a VM made anew, when asked for (see `SimulationRequest::check_vm_reset`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vm_reset: Option<ReplayCheck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped_at: Option<StoppedAt>,
    /// Whether the game was in its own pause at the end.
    pub paused: bool,
    /// Each change of the game pause, oldest first (the most recent `MAX_ENTRIES`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pauses: Vec<PauseEvent>,
    /// What each setup command did, with the IDs it created.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub setup: Vec<Applied>,
    pub scene_changes: Vec<SceneChange>,
    pub logs: Vec<Log>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<Actions>,
    /// Sounds played once and changes of what plays, oldest first (the most recent
    /// `MAX_ENTRIES`). The one-shots and effect loops of a scene that started and ended within
    /// a step are left out, as the game never plays them, and so are the loops a step that
    /// changed scene started and no longer plays at its end (see `Recording::audio`).
    pub sounds: Vec<SoundEvent>,
    pub events: Vec<GameEvent>,
    /// The bot, when the request has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot: Option<BotReport>,
    /// The game camera at the end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraReport>,
    /// The game interface at the end, in drawing order (the topmost last).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ui: Vec<UiState>,
    /// With `ui`: whether a person's cursor would be free at the end, so that the buttons take
    /// clicks (see [`Runtime::wants_relative_mouse`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor_free: Option<bool>,
    /// The game view in pixels that `ui` rects and clicks at a point are measured in: each side
    /// the one asked for, else the game window's (see [`game_view`]).
    pub view_size: [u32; 2],
    pub watched: Vec<Watched>,
    /// The game variables at the end, by name, or "name · key" for the value of a key: the
    /// first `MAX_ENTRIES` of [`Runtime::variable_values`].
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub variables: BTreeMap<String, Value>,
    /// What Salvar progresso and Apagar progresso asked, oldest first (the most recent
    /// `MAX_ENTRIES`). The run never touches the disk.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub saves: Vec<SaveEvent>,
    /// The saved progress at the end, in the shape [`SimulationRequest::save`] takes (up to
    /// `MAX_ENTRIES` values); absent when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save: Option<BTreeMap<String, Value>>,
    /// What plays at the end and the volumes; absent when nothing loops and every volume is 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioReport>,
    /// What each script file cost in the run, by path; absent without scripts. Wall time,
    /// which varies from run to run and machine to machine.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub script_time: Vec<ScriptTime>,
    /// The wall time of the run's steps by phase ([`Runtime::step_times`]), which varies from
    /// run to run and machine to machine; absent when no step ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_ms: Option<StepTimeReport>,
    /// The script errors the run told, once per object and place, with how many times each
    /// happened; absent when none did.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub script_errors: Vec<ScriptErrorReport>,
    /// Entries dropped per list because it reached `MAX_ENTRIES`; for samples, those of
    /// `sample_every` each watched object dropped past [`MAX_SAMPLES`].
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub truncated: BTreeMap<&'static str, usize>,
}

/// The wall time of a run's steps (see [`crate::runtime::StepTimes`]): how many ran and, for
/// the whole step and each top-level phase, the average and the slowest in milliseconds,
/// rounded to 1 µs. The phases are those of [`PHASE_NAMES`]; scripts is the part of logic that
/// script calls took.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct StepTimeReport {
    pub steps: u64,
    #[serde(flatten)]
    pub phases: serde_json::Map<String, Json>,
}
impl StepTimeReport {
    fn new(times: &crate::runtime::StepTimes) -> Option<Self> {
        // Seconds to milliseconds rounded to 1 µs.
        let ms = |seconds: f64| (seconds * 1e6).round() / 1e3;
        (times.steps > 0).then(|| Self {
            steps: times.steps,
            phases: PHASE_NAMES
                .iter()
                .zip(&times.phases)
                .map(|(name, phase)| {
                    let avg = ms(phase.total.as_secs_f64() / times.steps as f64);
                    let max = ms(phase.max.as_secs_f64());
                    let value = serde_json::json!({"avg": avg, "max": max});
                    ((*name).to_owned(), value)
                })
                .collect(),
        })
    }
}

/// What a script file cost (see [`crate::runtime::ScriptCost`]), times rounded to 0.1 µs.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ScriptTime {
    pub path: String,
    pub calls: u64,
    /// Steps it ran in, a scene start counted as one.
    pub steps: u64,
    /// Microseconds of those steps: half took this long or less, and the slowest.
    pub p50_us: f64,
    pub max_us: f64,
    /// The most table entries it converted between Luau and the engine in one step.
    pub most_entries: u64,
    /// Why it may cost too much.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// What each script file of `runtime` cost, as a report gives it: since the run began, or since
/// the file, or a module it requires, last reloaded (see [`Runtime::reload_scripts`]). The
/// editor's live read of a test reports it too.
pub fn script_times(runtime: &Runtime) -> Vec<ScriptTime> {
    runtime
        .script_costs()
        .into_iter()
        .map(|cost| ScriptTime {
            warning: cost.warning(),
            path: cost.path,
            calls: cost.calls,
            steps: cost.steps,
            p50_us: (cost.p50_us * 10.).round() / 10.,
            max_us: (cost.max_us * 10.).round() / 10.,
            most_entries: cost.most_entries,
        })
        .collect()
}

/// A script error of the run (see [`crate::runtime::ScriptErrorCount`]): the object whose
/// script it was (none for a script that did not load), the file and line (no file for what the
/// engine tells of the scripts as a whole, as the step's work spent), the log line of the first
/// one, how many times it happened there, and the stack and untranslated text of the first one.
/// The editor's live test reports its errors in this shape too.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ScriptErrorReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<Named>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// 0 when only the file is known.
    #[serde(skip_serializing_if = "is_zero_line")]
    pub line: u32,
    pub text: String,
    pub count: u64,
    /// The error stopped the script on that object (a limit went past).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stopped: bool,
    /// The project's levels the first one went through, innermost first; empty for the kinds
    /// that have none (see [`crate::script::ScriptError::stack`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub traceback: Vec<StackFrame>,
    /// The text the first one came with before it was translated (Luau's, in English, without
    /// addresses); none when `text` already holds it, as an API refusal's does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
}
impl ScriptErrorReport {
    /// The report of `error`, its object (when it has one) named by `named`.
    pub fn new(error: ScriptErrorCount, named: impl FnOnce(&str) -> Named) -> Self {
        let original = error
            .original
            .filter(|original| !error.text.contains(original.as_str()));
        Self {
            object: (!error.object.is_empty()).then(|| named(&error.object)),
            path: error.path,
            line: error.line,
            text: error.text,
            count: error.count,
            stopped: error.stopped,
            traceback: error.stack,
            original,
        }
    }
}
fn is_zero_line(line: &u32) -> bool {
    *line == 0
}

/// Simulation time rounded to 0.1 ms, which keeps reports short.
fn rounded(time: f64) -> f64 {
    (time * 10_000.).round() / 10_000.
}

/// The game view of a run that asks for no size: the inside of the window the exported game
/// opens (`set_game_settings`, else the player's default), so the interface is laid out as the
/// player lays it out. A window wider or taller than [`MAX_VIEW`] is scaled down to fit,
/// keeping its shape.
pub fn game_view(project: &Project) -> [u32; 2] {
    let window = project.game.window;
    let largest = window[0].max(window[1]);
    if largest <= MAX_VIEW {
        return window;
    }
    let scale = f64::from(MAX_VIEW) / f64::from(largest);
    window.map(|side| ((f64::from(side) * scale).round() as u32).max(MIN_VIEW))
}

/// `"$N"` stands for the first ID created by setup command N, `"$N.M"` for the M-th,
/// `"$N@<id>"` for the copy of `<id>` it made, and `"$$N"` for the text "$N" (see
/// [`command::Placeholder`]); other text is an ID as it is.
pub fn resolve(id: &str, applied: &[Applied]) -> Result<Id, String> {
    match command::Placeholder::parse(id) {
        None => Ok(id.into()),
        Some(placeholder) => placeholder.resolve(applied).ok_or_else(|| {
            format!("\"{id}\" não se refere a um ID criado pela preparação (setup)")
        }),
    }
}

/// Finds objects by ID: in the running scene, in another scene of the run, or in the copy the
/// run started from (for objects removed since). Copies spawned during the run and already
/// removed keep only their name.
#[derive(Clone, Copy)]
struct Lookup<'a> {
    runtime: &'a Runtime,
    source: &'a Project,
    spawned: &'a HashMap<Id, String>,
}
impl<'a> Lookup<'a> {
    fn entity(self, id: &str) -> Option<&'a Entity> {
        self.runtime
            .scene()
            .entity(id)
            .or_else(|| {
                self.runtime
                    .project()
                    .scenes
                    .iter()
                    .find_map(|s| s.entity(id))
            })
            .or_else(|| self.source.scenes.iter().find_map(|s| s.entity(id)))
    }
    /// Names do not change during a run, so a copy's is found without a scan.
    fn name(self, id: &str) -> Option<&'a str> {
        self.spawned
            .get(id)
            .map(String::as_str)
            .or_else(|| self.entity(id).map(|e| e.name.as_str()))
    }
    fn named(self, id: &str) -> Named {
        Named {
            id: id.into(),
            name: self.name(id).unwrap_or(id).into(),
        }
    }
    /// The name of an object a script's value holds: never its ID, which a person must not
    /// see.
    fn object_name(self, id: &str) -> String {
        self.name(id).unwrap_or(REMOVED).into()
    }
}
/// The name of an object a value holds that no scene of the run has had.
const REMOVED: &str = "objeto removido";
fn surface(project: &Project, id: &str) -> Named {
    Named {
        id: id.into(),
        name: project
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .map_or_else(|| id.into(), |s| s.name.clone()),
    }
}
fn posture_name(posture: Posture) -> &'static str {
    match posture {
        Posture::Standing => "standing",
        Posture::Crouched => "crouched",
        Posture::Sliding => "sliding",
    }
}
fn value_text(value: &Value) -> String {
    match value {
        Value::Number(n) => n.to_string(),
        Value::Text(t) => format!("\"{t}\""),
        Value::Bool(b) => b.to_string(),
        other => format!("{other:?}"),
    }
}

/// Splits the runtime's log lines that name an object and a logic node: "[object / node]
/// message" from a diagnostic message and "Objeto object / nó node: error" from a failure.
/// The editor's console feed for agents splits them the same way.
pub fn node_line(line: &str) -> Option<(&str, &str, &str)> {
    if let Some(rest) = line.strip_prefix('[') {
        let (head, message) = rest.split_once("] ")?;
        let (object, node) = head.split_once(" / ")?;
        return Some((object, node, message));
    }
    let (object, rest) = line.strip_prefix("Objeto ")?.split_once(" / nó ")?;
    let (node, error) = rest.split_once(": ")?;
    Some((object, node, error))
}
fn is_id(bytes: &[u8]) -> bool {
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => *b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// `text` with each ID in it that `name` knows as that name.
fn with_names<'a>(text: &str, mut name: impl FnMut(&str) -> Option<&'a str>) -> String {
    let bytes = text.as_bytes();
    let mut named = String::with_capacity(text.len());
    let (mut start, mut i) = (0, 0);
    while i + 36 <= bytes.len() {
        if (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) && is_id(&bytes[i..i + 36]) {
            if let Some(name) = name(&text[i..i + 36]) {
                named.push_str(&text[start..i]);
                named.push_str(name);
                start = i + 36;
            }
            i += 36;
        } else {
            i += 1;
        }
    }
    named.push_str(&text[start..]);
    named
}

/// The text of a line of the log of `runtime` as a person reads it, without IDs: a node's as
/// "Objeto · mensagem", and the engine's own with the names of what it is about. A script's is
/// already so.
pub fn person_line(runtime: Option<&Runtime>, line: &LogLine) -> String {
    let text = line.text.as_str();
    if line.script.is_some() || line.level == LogLevel::Error {
        return text.to_owned();
    }
    let name = |id: &str| -> &str {
        if let Some(object) = line.object.as_ref().filter(|object| object.id == id) {
            return &object.name;
        }
        let Some(runtime) = runtime else {
            return REMOVED;
        };
        let project = runtime.project();
        let entity = runtime
            .scene()
            .entity(id)
            .or_else(|| project.scenes.iter().find_map(|scene| scene.entity(id)));
        entity
            .map(|entity| entity.name.as_str())
            .or_else(|| project.scene(id).map(|scene| scene.name.as_str()))
            .or_else(|| project.asset(id).map(|asset| asset.name.as_str()))
            .unwrap_or(REMOVED)
    };
    let named = |text: &str| with_names(text, |id| Some(name(id)));
    // A node that failed already starts with its object's name, which may be "Câmera principal":
    // no ID follows that "Câmera ".
    let starts_named = line
        .object
        .as_ref()
        .and_then(|object| text.strip_prefix(object.name.as_str()))
        .is_some_and(|rest| rest.starts_with(" · "));
    if starts_named {
        return named(text);
    }
    if let Some((object, _, message)) = node_line(text) {
        return format!("{} · {}", name(object), named(message));
    }
    // These name their object by its ID, whatever form it has.
    for what in ["Personagem ", "Câmera "] {
        if let Some((id, rest)) = text
            .strip_prefix(what)
            .and_then(|rest| rest.split_once(": "))
        {
            return format!("{what}{}: {}", name(id), named(rest));
        }
    }
    if text.starts_with("Animação ")
        && let Some((clip, rest)) = text.split_once(": trilha de ")
        && let Some((id, why)) = rest.split_once(" ignorada ")
    {
        return format!("{clip}: trilha de {} ignorada {why}", name(id));
    }
    named(text)
}

/// A runtime log line as an entry with names: object and node IDs become fields, and IDs of
/// objects and scenes left in the text become their names. `traces` are the step's own: they
/// name the node of a spawned copy that is already gone. A script's line keeps its file and
/// line.
fn log_entry(lookup: Lookup, traces: &[NodeTrace], time: f64, log: &LogLine) -> Log {
    let line = log.text.as_str();
    let mut entry = Log {
        time: rounded(time),
        text: line.into(),
        level: (log.level != LogLevel::Log).then_some(log.level),
        object: None,
        node: None,
        script: log.script.clone(),
    };
    if let Some((object, node, message)) = node_line(line)
        && let Some(name) = lookup.name(object)
    {
        entry.object = Some(Named {
            id: object.into(),
            name: name.into(),
        });
        entry.node = Some(NodeRef {
            id: node.into(),
            operation: lookup
                .entity(object)
                .and_then(|e| e.graph.nodes.iter().find(|n| n.id == node))
                .map(|n| n.operation.clone())
                .or_else(|| {
                    traces
                        .iter()
                        .rev()
                        .find(|t| t.node == node)
                        .map(|t| t.operation.clone())
                })
                .unwrap_or_default(),
        });
        entry.text = message.into();
    }
    let text = std::mem::take(&mut entry.text);
    entry.text = with_names(&text, |id| {
        if let Some(name) = lookup.name(id) {
            if entry.object.is_none() {
                entry.object = Some(Named {
                    id: id.into(),
                    name: name.into(),
                });
            }
            Some(name)
        } else {
            lookup.runtime.project().scene(id).map(|s| s.name.as_str())
        }
    });
    entry
}

/// Whether running a node of `operation` opens another scene: an action that names the scene
/// to open, as Mudar de cena does.
fn changes_scene(operation: &str) -> bool {
    graph::definition(operation).is_some_and(|def| {
        def.inputs.iter().any(|port| port.kind == PortType::Exec)
            && def
                .params
                .iter()
                .any(|param| graph::reference(def.id, param) == Some(graph::Reference::Scene))
    })
}

/// Nodes of `graph` that run only because of the given event operations: those events and
/// every node their execution flow reaches that no other event reaches.
fn reached_only_from(graph: &Graph, events: &[String]) -> HashSet<Id> {
    let registry = graph::registry();
    let flow: Vec<&Edge> = graph
        .edges
        .iter()
        .filter(|edge| {
            graph
                .nodes
                .iter()
                .find(|n| n.id == edge.from_node)
                .and_then(|n| registry.iter().find(|op| op.id == n.operation))
                .and_then(|op| op.outputs.iter().find(|port| port.id == edge.from_port))
                .is_some_and(|port| port.kind == PortType::Exec)
        })
        .collect();
    let reach = |listed: bool| {
        let mut seen: HashSet<Id> = graph
            .nodes
            .iter()
            .filter(|n| {
                n.operation.starts_with("event.") && events.contains(&n.operation) == listed
            })
            .map(|n| n.id.clone())
            .collect();
        let mut queue: Vec<Id> = seen.iter().cloned().collect();
        while let Some(id) = queue.pop() {
            for edge in flow.iter().filter(|e| e.from_node == id) {
                if seen.insert(edge.to_node.clone()) {
                    queue.push(edge.to_node.clone());
                }
            }
        }
        seen
    };
    let only = reach(true);
    let others = reach(false);
    only.difference(&others).cloned().collect()
}

/// Keeps the most recent `MAX_ENTRIES` items and counts the ones dropped.
struct Recent<T> {
    items: VecDeque<T>,
    dropped: usize,
}
impl<T> Default for Recent<T> {
    fn default() -> Self {
        Self {
            items: VecDeque::new(),
            dropped: 0,
        }
    }
}
impl<T> Recent<T> {
    fn push(&mut self, item: T) {
        if self.items.len() == MAX_ENTRIES {
            self.items.pop_front();
            self.dropped += 1;
        }
        self.items.push_back(item);
    }
    fn finish(self, name: &'static str, truncated: &mut BTreeMap<&'static str, usize>) -> Vec<T> {
        if self.dropped > 0 {
            truncated.insert(name, self.dropped);
        }
        self.items.into()
    }
}

/// What one step (or the start) produced, for the stop conditions.
#[derive(Default)]
struct Happened {
    scenes: Vec<Id>,
    logs: Vec<String>,
    events: Vec<GameEvent>,
    /// The game pause's changes, each its new state.
    pauses: Vec<bool>,
    /// The audios that started playing, once or in a loop.
    sounds: Vec<Id>,
    /// How the bot ended in the step (done or stuck), in words.
    bot: Option<(BotEnd, String)>,
    /// The object whose Sair do jogo ran.
    quit: Option<Named>,
}

/// "Object · Action", with the action's label.
fn action_text(lookup: Lookup, object: &str, operation: &str) -> String {
    let action = graph::registry()
        .iter()
        .find(|op| op.id == operation)
        .map_or(operation, |op| op.label);
    format!("{} · {action}", lookup.named(object).name)
}

/// The action summary, one line per visible text, so objects that share a name (spawned copies
/// among them) read as one line. It keeps at most `MAX_ENTRIES` lines: a new line takes the
/// place of the one idle the longest, which counts as dropped.
#[derive(Default)]
struct Summary {
    /// Each line with the order it first appeared in.
    lines: Vec<(u64, ActionSummary)>,
    by_text: HashMap<String, usize>,
    /// The line text of each (object, operation) already seen.
    texts: HashMap<(Id, String), String>,
    started: u64,
    dropped: usize,
}
impl Summary {
    fn count(
        &mut self,
        object: Id,
        operation: String,
        time: f64,
        text: impl FnOnce(&str, &str) -> String,
    ) {
        let text = self
            .texts
            .entry((object, operation))
            .or_insert_with_key(|(object, operation)| text(object, operation));
        if let Some(&i) = self.by_text.get(text.as_str()) {
            let line = &mut self.lines[i].1;
            line.count += 1;
            line.last = time;
            return;
        }
        self.started += 1;
        let line = (
            self.started,
            ActionSummary {
                text: text.clone(),
                count: 1,
                first: time,
                last: time,
            },
        );
        let i = if self.lines.len() < MAX_ENTRIES {
            self.lines.push(line);
            self.lines.len() - 1
        } else {
            let i = (0..self.lines.len())
                .min_by(|&a, &b| self.lines[a].1.last.total_cmp(&self.lines[b].1.last))
                .unwrap_or_default();
            self.by_text.remove(&self.lines[i].1.text);
            self.lines[i] = line;
            self.dropped += 1;
            i
        };
        self.by_text.insert(text.clone(), i);
    }
    /// The lines in the order they first appeared, and how many were dropped.
    fn finish(mut self) -> (Vec<ActionSummary>, usize) {
        self.lines.sort_by_key(|(order, _)| *order);
        (
            self.lines.into_iter().map(|(_, line)| line).collect(),
            self.dropped,
        )
    }
}

/// Collects what the runtime did, step by step, into the report lists.
struct Recorder<'a> {
    source: &'a Project,
    mode: ActionsMode,
    objects: HashSet<Id>,
    operations: HashSet<String>,
    exclude: Vec<String>,
    exclude_events: Vec<String>,
    excluded_nodes: HashMap<Id, HashSet<Id>>,
    /// Names of the copies spawned during the run, which may be gone when they are reported.
    spawned: HashMap<Id, String>,
    summary: Summary,
    actions: Recent<Event>,
    scene: Id,
    scene_changes: Recent<SceneChange>,
    logs: Recent<Log>,
    sounds: Recent<SoundEvent>,
    events: Recent<GameEvent>,
    saves: Recent<SaveEvent>,
    pauses: Recent<PauseEvent>,
}
impl Recorder<'_> {
    fn lookup<'b>(&'b self, runtime: &'b Runtime) -> Lookup<'b> {
        Lookup {
            runtime,
            source: self.source,
            spawned: &self.spawned,
        }
    }

    fn collect(&mut self, runtime: &mut Runtime) -> Happened {
        let time = runtime.time;
        let mut happened = Happened::default();
        let recording = runtime
            .recording
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        let scenes = std::mem::take(&mut runtime.scene_starts);
        let logs = std::mem::take(&mut runtime.logs);
        let traces = std::mem::take(&mut runtime.traces);
        let sounds = std::mem::take(&mut runtime.sounds);
        let saves = std::mem::take(&mut runtime.save_requests);
        let runtime = &*runtime;
        let Recording {
            crossings,
            movements,
            spawned,
            pauses,
            audio,
            quit,
        } = recording;
        for &paused in &pauses {
            self.pauses.push(PauseEvent {
                time: rounded(time),
                paused,
            });
        }
        happened.pauses = pauses;
        for object in spawned {
            // A copy's nodes have IDs of their own, so its exclusions come from its own graph.
            if self.mode != ActionsMode::None
                && !self.exclude_events.is_empty()
                && !object.graph.nodes.is_empty()
            {
                self.excluded_nodes.insert(
                    object.id.clone(),
                    reached_only_from(&object.graph, &self.exclude_events),
                );
            }
            self.spawned.insert(object.id, object.name);
        }
        for scene in scenes {
            self.scene_changes.push(SceneChange {
                time: rounded(time),
                name: runtime
                    .project()
                    .scene(&scene)
                    .map_or_else(|| scene.clone(), |s| s.name.clone()),
                reload: scene == self.scene,
                scene: scene.clone(),
            });
            self.scene = scene.clone();
            happened.scenes.push(scene);
        }
        for line in logs {
            let entry = log_entry(self.lookup(runtime), &traces, time, &line);
            happened.logs.push(entry.text.clone());
            happened.logs.push(line.text);
            self.logs.push(entry);
        }
        for trace in traces {
            self.action(runtime, trace);
        }
        let name = |asset: &str| {
            runtime
                .project()
                .asset(asset)
                .map_or_else(|| asset.to_owned(), |a| a.name.clone())
        };
        // The hosts play what a step asked at the volumes it ends with.
        let settings = runtime.audio().settings;
        for sound in sounds {
            let volume = f64::from(sound.volume);
            self.sounds.push(SoundEvent {
                time: rounded(time),
                text: name(&sound.asset),
                kind: None,
                started: false,
                channel: "effects",
                volume: (volume < 1.).then_some(volume),
                effective_volume: volume * settings.gain(Channel::Effects),
                fade: None,
            });
            happened.sounds.push(sound.asset);
        }
        for change in audio {
            self.sounds
                .push(sound_change(rounded(time), &change, &settings, name));
            if change.started
                && let Some(asset) = change.asset
            {
                happened.sounds.push(asset);
            }
        }
        for request in saves {
            let (kind, values) = match &request {
                SaveRequest::Write(values) => (SaveKind::Write, Some(values)),
                SaveRequest::Clear => (SaveKind::Clear, None),
            };
            let values = values.map(|values| variables::labeled(self.source, values, MAX_ENTRIES));
            self.saves.push(SaveEvent {
                time: rounded(time),
                kind,
                values_truncated: values.as_ref().map_or(0, |(_, left_out)| *left_out),
                values: values.map(|(values, _)| values),
            });
        }
        let lookup = Lookup {
            runtime,
            source: self.source,
            spawned: &self.spawned,
        };
        happened.quit = quit.map(|object| lookup.named(&object));
        let mut events = Vec::new();
        let event = |kind, object: &str, other: Option<&str>| GameEvent {
            time: rounded(time),
            kind,
            object: lookup.named(object),
            other: other.map(|id| lookup.named(id)),
            posture: None,
            surface: None,
            speed: None,
        };
        for record in &movements {
            let id = &record.object;
            events.push(match &record.event {
                MovementEvent::Jumped => event(EventKind::Jump, id, None),
                MovementEvent::Landed { impact_speed } => GameEvent {
                    speed: Some(*impact_speed),
                    ..event(
                        EventKind::Land,
                        id,
                        record.state.support.as_ref().map(|s| s.object.as_str()),
                    )
                },
                MovementEvent::LeftSupport => event(EventKind::Leave, id, None),
                MovementEvent::SurfaceChanged { current, .. } => GameEvent {
                    surface: current.as_deref().map(|s| surface(runtime.project(), s)),
                    ..event(EventKind::Surface, id, None)
                },
                MovementEvent::PostureChanged(posture) => GameEvent {
                    posture: Some(posture_name(*posture)),
                    ..event(EventKind::Posture, id, None)
                },
                MovementEvent::SideContact { object, .. } => {
                    event(EventKind::Side, id, Some(object.as_str()))
                }
            });
        }
        for crossing in &crossings {
            let kind = if crossing.entered {
                EventKind::AreaEnter
            } else {
                EventKind::AreaExit
            };
            events.push(event(kind, &crossing.other, Some(crossing.area.as_str())));
        }
        // A trigger seen both as a 2D area and as a 3D sensor reads as one event.
        let mut seen = HashSet::new();
        events.retain(|e| {
            seen.insert((
                e.kind,
                e.object.id.clone(),
                e.other.as_ref().map(|o| o.id.clone()),
            ))
        });
        for event in &events {
            self.events.push(event.clone());
        }
        happened.events = events;
        happened
    }

    fn action(&mut self, runtime: &Runtime, trace: NodeTrace) {
        if self.mode == ActionsMode::None
            || (!self.objects.is_empty() && !self.objects.contains(&trace.object))
            || (!self.operations.is_empty() && !self.operations.contains(&trace.operation))
            || self.exclude.contains(&trace.operation)
        {
            return;
        }
        // A scene change always shows, even from a chain an excluded event starts (a reset
        // on falling, checked every step), so each scene start has an action that explains it.
        if !self.exclude_events.is_empty() && !changes_scene(&trace.operation) {
            if !self.excluded_nodes.contains_key(&trace.object) {
                let nodes = self
                    .lookup(runtime)
                    .entity(&trace.object)
                    .map(|e| reached_only_from(&e.graph, &self.exclude_events))
                    .unwrap_or_default();
                self.excluded_nodes.insert(trace.object.clone(), nodes);
            }
            if self.excluded_nodes[&trace.object].contains(&trace.node) {
                return;
            }
        }
        let time = rounded(trace.time);
        let lookup = Lookup {
            runtime,
            source: self.source,
            spawned: &self.spawned,
        };
        if self.mode == ActionsMode::All {
            self.actions.push(Event {
                time,
                text: action_text(lookup, &trace.object, &trace.operation),
            });
            return;
        }
        self.summary
            .count(trace.object, trace.operation, time, |object, operation| {
                action_text(lookup, object, operation)
            });
    }

    fn finish(self, report: &mut SimulationReport) {
        let truncated = &mut report.truncated;
        report.scene_changes = self.scene_changes.finish("scene_changes", truncated);
        report.logs = self.logs.finish("logs", truncated);
        report.sounds = self.sounds.finish("sounds", truncated);
        report.events = self.events.finish("events", truncated);
        report.saves = self.saves.finish("saves", truncated);
        report.pauses = self.pauses.finish("pauses", truncated);
        report.actions = match self.mode {
            ActionsMode::None => None,
            ActionsMode::All => Some(Actions::All(self.actions.finish("actions", truncated))),
            ActionsMode::Summary => {
                let (lines, dropped) = self.summary.finish();
                if dropped > 0 {
                    truncated.insert("actions", dropped);
                }
                Some(Actions::Summary(lines))
            }
        };
    }
}

/// A change of what plays as the report lists it, heard at `settings`.
fn sound_change(
    time: f64,
    change: &AudioChange,
    settings: &AudioSettings,
    name: impl Fn(&str) -> String,
) -> SoundEvent {
    let text = match (change.kind, &change.asset) {
        (_, Some(asset)) => name(asset),
        (ChangeKind::Volume, None) => graph::VOLUME_CHANNELS
            .iter()
            .find(|(id, _)| *id == change.channel)
            .map_or(change.channel, |(_, label)| label)
            .to_owned(),
        _ => graph::empty_choice("action.sound_stop", "asset")
            .unwrap_or_default()
            .to_owned(),
    };
    let effective_volume = match change.kind {
        ChangeKind::Stop => 0.,
        ChangeKind::Loop if change.channel == "music" => {
            change.volume * settings.gain(Channel::Music)
        }
        ChangeKind::Loop => change.volume * settings.gain(Channel::Effects),
        // The general volume, or a channel's under it.
        ChangeKind::Volume if change.channel == "master" => change.volume,
        ChangeKind::Volume => change.volume * settings.master,
    };
    SoundEvent {
        time,
        text,
        kind: Some(change.kind),
        started: change.started,
        channel: change.channel,
        volume: (change.kind != ChangeKind::Stop).then_some(change.volume),
        effective_volume,
        fade: (change.fade > 0.).then_some(change.fade),
    }
}

/// What plays at the end, by name; none when nothing loops and every volume is 1.
fn audio_report(runtime: &Runtime) -> Option<AudioReport> {
    let audio = runtime.audio();
    let playing = |voice: &crate::audio::LoopVoice| PlayingSound {
        asset: voice.asset.clone(),
        name: runtime
            .project()
            .asset(&voice.asset)
            .map_or_else(|| voice.asset.clone(), |a| a.name.clone()),
        volume: voice.volume,
    };
    let report = AudioReport {
        music: audio.music.as_ref().map(playing),
        loops: audio.loops.values().map(playing).collect(),
        volumes: audio.settings,
    };
    let quiet = report.music.is_none()
        && report.loops.is_empty()
        && report.volumes == AudioSettings::default();
    (!quiet).then_some(report)
}

struct WatchPlan {
    id: Id,
    fields: BTreeSet<Field>,
    /// None: every attribute.
    attributes: Option<BTreeSet<String>>,
}

/// The steps a request samples before the final state, which always ends the lists:
/// `samples_at` when given, else `sample_every`, else `samples`.
enum SamplePlan {
    /// Sample k of `count` at the step nearest k/count of the planned run.
    Even { count: usize, next: usize },
    /// The steps asked, in order; 0 is the start.
    At { steps: Vec<usize>, next: usize },
    /// Sample k at the step nearest k × `every` seconds.
    Every { every: f64, next: usize },
}

/// A sample of every watched object, and the step it was taken at.
type Taken = (usize, Vec<Sample>);

/// Takes the samples of the watched objects as the run goes, and picks the ones reported.
struct Sampler {
    plan: SamplePlan,
    /// The steps the run lasts unless `until` or Sair do jogo stops it.
    steps: usize,
    /// The step the run now ends at, whose state is taken apart: `steps`, or later once a
    /// condition with `then_seconds` held.
    end: usize,
    taken: VecDeque<Taken>,
    /// Samples of `sample_every` dropped to keep the most recent.
    dropped: usize,
    /// With `samples`, every `stride`-th step (at most [`SPREAD_KEPT`]), to spread the samples
    /// over the time run when the run stops early.
    spread: Option<(usize, Vec<Taken>)>,
    /// Bytes of JSON the scripts' states of one sample (every watched object) keep as it is
    /// taken: its share of [`MAX_STATE_BYTES`] among the samples planned before the final state.
    state_room: usize,
}
impl Sampler {
    fn new(request: &SimulationRequest, steps: usize) -> Self {
        let plan = if !request.samples_at.is_empty() {
            let mut at: Vec<usize> = request
                .samples_at
                .iter()
                .map(|at| (at / f64::from(FIXED_DT)).round() as usize)
                .collect();
            at.sort_unstable();
            at.dedup();
            SamplePlan::At { steps: at, next: 0 }
        } else if let Some(every) = request.sample_every {
            // At most one per step.
            SamplePlan::Every {
                every: every.max(f64::from(FIXED_DT)),
                next: 1,
            }
        } else {
            SamplePlan::Even {
                count: request.samples.max(1) as usize,
                next: 1,
            }
        };
        // Any run may stop early: Sair do jogo ends it whatever `until` asks.
        let spread =
            matches!(plan, SamplePlan::Even { count, .. } if count > 1).then(|| (1, Vec::new()));
        let planned = match &plan {
            SamplePlan::Even { count, .. } => count.saturating_sub(1),
            SamplePlan::At { steps, .. } => steps.len(),
            SamplePlan::Every { every, .. } => {
                let reached = (steps as f64 * f64::from(FIXED_DT) / every).ceil() as usize;
                reached.min(MAX_SAMPLES - 1)
            }
        };
        Self {
            plan,
            steps,
            end: steps,
            taken: VecDeque::new(),
            dropped: 0,
            spread,
            state_room: MAX_STATE_BYTES.div_ceil(planned.max(1)),
        }
    }

    /// Samples the state after `step` when the plan asks for it; the last step's is the final
    /// state, taken apart.
    fn take(&mut self, step: usize, sample: impl FnOnce() -> Vec<Sample>) {
        if step >= self.end {
            return;
        }
        let steps = self.steps;
        let planned = match &mut self.plan {
            // With fewer steps than samples, every step has one.
            SamplePlan::Even { count, next } => {
                let due = |k: usize| (k * steps + *count / 2) / *count;
                while *next < *count && due(*next) < step {
                    *next += 1;
                }
                step > 0 && *next < *count && due(*next) == step
            }
            SamplePlan::At { steps, next } => {
                while *next < steps.len() && steps[*next] < step {
                    *next += 1;
                }
                *next < steps.len() && steps[*next] == step
            }
            SamplePlan::Every { every, next } => {
                let due = |k: usize| (k as f64 * *every / f64::from(FIXED_DT)).round() as usize;
                let reached = due(*next) <= step;
                while due(*next) <= step {
                    *next += 1;
                }
                reached
            }
        };
        let spread = step > 0
            && self
                .spread
                .as_ref()
                .is_some_and(|(stride, _)| step.is_multiple_of(*stride));
        if !planned && !spread {
            return;
        }
        let mut samples = sample();
        let mut room = self.state_room;
        for sample in &mut samples {
            if let Some(states) = &mut sample.state {
                sample.truncated |= fit_script_state(states, &mut room);
                if states.is_empty() {
                    sample.state = None;
                }
            }
        }
        if spread && let Some((stride, kept)) = &mut self.spread {
            kept.push((step, samples.clone()));
            if kept.len() >= SPREAD_KEPT {
                *stride *= 2;
                let stride = *stride;
                kept.retain(|(step, _)| step.is_multiple_of(stride));
            }
        }
        if planned {
            if matches!(self.plan, SamplePlan::Every { .. }) && self.taken.len() == MAX_SAMPLES - 1
            {
                self.taken.pop_front();
                self.dropped += 1;
            }
            self.taken.push_back((step, samples));
        }
    }

    /// Each watched object's samples, oldest first, the final state `end` (after step `last`)
    /// ending them, and how many `sample_every` dropped.
    fn finish(self, last: usize, end: Vec<Sample>) -> (Vec<Vec<Sample>>, usize) {
        let picked: Vec<Vec<Sample>> = match (self.spread, &self.plan) {
            // Stopped early, or later with then_seconds: the samples spread over the time the
            // run lasted.
            (Some((_, kept)), SamplePlan::Even { count, .. }) if last != self.steps => {
                let mut picks = BTreeSet::new();
                for k in 1..*count {
                    let due = (k * last + count / 2) / count;
                    let after = kept.partition_point(|(step, _)| *step < due);
                    let nearest = [after.checked_sub(1), Some(after)]
                        .into_iter()
                        .flatten()
                        .filter(|&i| i < kept.len())
                        .min_by_key(|&i| kept[i].0.abs_diff(due));
                    picks.extend(nearest);
                }
                kept.into_iter()
                    .enumerate()
                    .filter(|(i, _)| picks.contains(i))
                    .map(|(_, (_, samples))| samples)
                    .collect()
            }
            _ => self.taken.into_iter().map(|(_, samples)| samples).collect(),
        };
        let mut lists: Vec<Vec<Sample>> = end.iter().map(|_| Vec::new()).collect();
        for samples in picked.into_iter().chain([end]) {
            for (list, sample) in lists.iter_mut().zip(samples) {
                list.push(sample);
            }
        }
        (lists, self.dropped)
    }
}

/// A sample of `watch`; the final state (`last`) has what its scripts keep, asked or not.
fn sample(lookup: Lookup, watch: &WatchPlan, last: bool) -> Sample {
    let runtime = lookup.runtime;
    let time = rounded(runtime.time);
    let scene = runtime.scene();
    let Some(entity) = scene.entity(&watch.id) else {
        return Sample {
            time,
            ..Default::default()
        };
    };
    let has = |field| watch.fields.contains(&field);
    let world = scene
        .world_matrix(&watch.id)
        .ok()
        .map(|m| m.to_scale_rotation_translation());
    Sample {
        time,
        present: true,
        position: world
            .filter(|_| has(Field::Position))
            .map(|(_, _, position)| position.to_array()),
        rotation: world
            .filter(|_| has(Field::Rotation))
            // The same reading as oxy_scene and oxy_entity: nearest to the local angles, so a
            // character yawed past 90 degrees does not read as upside down.
            .map(|(_, rotation, _)| {
                crate::query::world_degrees(rotation, entity.transform.rotation)
            }),
        scale: world
            .filter(|_| has(Field::Scale))
            .map(|(scale, _, _)| scale.to_array()),
        visible: has(Field::Visible).then_some(entity.visible),
        attributes: has(Field::Attributes).then(|| {
            entity
                .attributes
                .iter()
                .filter(|(name, _)| watch.attributes.as_ref().is_none_or(|n| n.contains(*name)))
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        }),
        character: has(Field::Character)
            .then(|| runtime.character_state(&watch.id))
            .flatten()
            .map(|state| character(lookup, state)),
        state: (last || has(Field::State))
            .then(|| runtime.script_state(&watch.id, &|id| lookup.object_name(id)))
            .filter(|state| !state.is_empty()),
        truncated: false,
    }
}

/// Keeps the scripts' states of `lists` (each watched object's samples, the final state last)
/// within about [`MAX_STATE_BYTES`] of JSON: the final states first, then the other samples from
/// the most recent back, field by field and timer by timer; a sample that lost any of its state,
/// here or when it was taken, says so (`truncated`). Answers how many did.
fn fit_states(lists: &mut [Vec<Sample>]) -> usize {
    let mut room = MAX_STATE_BYTES;
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    // Back from the end: index 0 is each object's final state.
    for back in 0..longest {
        for list in lists.iter_mut() {
            let Some(i) = list.len().checked_sub(back + 1) else {
                continue;
            };
            let sample = &mut list[i];
            let Some(states) = &mut sample.state else {
                continue;
            };
            sample.truncated |= fit_script_state(states, &mut room);
            if states.is_empty() {
                sample.state = None;
            }
        }
    }
    lists
        .iter()
        .flatten()
        .filter(|sample| sample.truncated)
        .count()
}
/// Keeps of `states` (one object's, by path) what fits in `room` bytes of JSON, field by field
/// and timer by timer, and takes what was kept from `room`; scripts left with nothing go.
/// Answers whether anything was left out. A report's samples and the live read of a test object
/// ([`object_state`]) fit their states with it.
fn fit_script_state(states: &mut BTreeMap<String, ScriptState>, room: &mut usize) -> bool {
    let mut lost = false;
    for (path, state) in states.iter_mut() {
        // The path, its keys and braces, once anything of it is kept.
        let overhead = path.len() + 32;
        let mut used = overhead;
        state.memory.retain(|field, value| {
            let size = field.len() + 4 + json_len(value);
            let keep = used + size <= *room;
            used += if keep { size } else { 0 };
            lost |= !keep;
            keep
        });
        state.timers.retain(|timer| {
            let size = 1 + json_len(timer);
            let keep = used + size <= *room;
            used += if keep { size } else { 0 };
            lost |= !keep;
            keep
        });
        if used > overhead {
            *room = room.saturating_sub(used);
        }
    }
    states.retain(|_, state| !state.memory.is_empty() || !state.timers.is_empty());
    lost
}
/// One object of a running test, as the editor's live read gives it (oxy_play inspect): what its
/// scripts keep now, as a report's `state`, and what each of them cost so far.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ObjectState {
    pub entity: Named,
    /// The test's game time when it was read, the clock the timers' `in` counts from.
    pub time: f64,
    /// By script path (see [`Runtime::script_state`]); absent when its scripts keep nothing.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub state: BTreeMap<String, ScriptState>,
    /// Some of the state was left out to keep it within [`MAX_STATE_BYTES`].
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    /// The cost of the scripts attached to it, as a report's `script_time`: since the test
    /// began, or since a reload renewed the file.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub script_time: Vec<ScriptTime>,
}

/// The object `entity` (its ID, or the name of exactly one object) of the scene `runtime` is
/// running, copies the game made included, with what its scripts keep and cost (see
/// [`ObjectState`]). A name several objects share is refused with their IDs, as everywhere.
/// Objects a value holds are named by the running scene, then by the project's other scenes;
/// a copy already removed reads `objeto removido`, never its ID.
pub fn object_state(runtime: &Runtime, entity: &str) -> Result<ObjectState, String> {
    let scene = runtime.scene();
    let found = scene.find_entity(entity, "entity")?;
    let name = |id: &str| {
        scene
            .entity(id)
            .or_else(|| runtime.project().scenes.iter().find_map(|s| s.entity(id)))
            .map_or_else(|| REMOVED.to_owned(), |e| e.name.clone())
    };
    let mut state = runtime.script_state(&found.id, &name);
    let truncated = fit_script_state(&mut state, &mut { MAX_STATE_BYTES });
    let script_time = script_times(runtime)
        .into_iter()
        .filter(|time| found.scripts.iter().any(|script| script.path == time.path))
        .collect();
    Ok(ObjectState {
        entity: Named {
            id: found.id.clone(),
            name: found.name.clone(),
        },
        time: runtime.game_time(),
        state,
        truncated,
        script_time,
    })
}
/// The cost of every script file of a running test, as the editor's live read gives it with no
/// object asked (oxy_play inspect without entity).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TestCost {
    /// The test's game time when it was read.
    pub time: f64,
    /// As a report's `script_time`: since the test began, or since a reload renewed the file.
    pub script_time: Vec<ScriptTime>,
}

/// What every script file of the test `runtime` cost so far (see [`TestCost`]).
pub fn test_cost(runtime: &Runtime) -> TestCost {
    TestCost {
        time: runtime.game_time(),
        script_time: script_times(runtime),
    }
}
fn json_len(value: &impl Serialize) -> usize {
    serde_json::to_vec(value).map_or(0, |bytes| bytes.len())
}
fn character(lookup: Lookup, state: &CharacterState) -> CharacterSample {
    let velocity = state.total_velocity();
    CharacterSample {
        velocity: velocity.to_array(),
        speed: Vec3::new(velocity.x, 0., velocity.z).length(),
        grounded: state.grounded,
        posture: posture_name(state.posture),
        sliding: state.posture == Posture::Sliding,
        sprinting: state.sprinting,
        support: state.support.as_ref().map(|support| {
            let object = lookup.named(&support.object);
            SupportSample {
                id: object.id,
                name: object.name,
                surface: support
                    .surface
                    .as_deref()
                    .map(|id| surface(lookup.runtime.project(), id)),
            }
        }),
        yaw: state.yaw.to_degrees(),
        look_yaw: state.look_yaw.to_degrees(),
        pitch: state.pitch.to_degrees(),
    }
}
fn camera(runtime: &Runtime) -> Option<CameraReport> {
    let id = runtime.active_camera()?.to_owned();
    let entity = runtime.scene().entity(&id)?;
    let (position, rotation, fov) = match runtime.game_camera_pose() {
        Some(pose) => (pose.position, pose.rotation, pose.fov),
        None => {
            let (_, rotation, position) = runtime
                .scene()
                .world_matrix(&id)
                .ok()?
                .to_scale_rotation_translation();
            (position, rotation, entity.camera.as_ref()?.fov)
        }
    };
    Some(CameraReport {
        mode: match runtime.camera_mode(&id)? {
            CameraMode::FirstPerson => "first_person",
            CameraMode::ThirdPerson => "third_person",
            CameraMode::Fixed => "fixed",
        },
        active: Named {
            name: entity.name.clone(),
            id,
        },
        position: position.to_array(),
        forward: (rotation * Vec3::NEG_Z).to_array(),
        fov,
    })
}

/// Moves `spawn.entity` so its world position (and yaw, when given) is the requested one.
fn place(project: &mut Project, scene: &str, spawn: &Spawn, entity: &str) -> Result<(), String> {
    if !spawn.position.iter().all(|v| v.is_finite()) || spawn.yaw.is_some_and(|v| !v.is_finite()) {
        return Err("spawn precisa de números finitos".into());
    }
    let scene = project.scene_mut(scene).ok_or("Cena inicial não existe")?;
    if scene.entity(entity).is_none() {
        return Err(format!(
            "Objeto {entity} de spawn não existe na cena inicial"
        ));
    }
    let current = scene.world_matrix(entity)?;
    let (scale, rotation, _) = current.to_scale_rotation_translation();
    let rotation = spawn
        .yaw
        .map_or(rotation, |yaw| Quat::from_rotation_y(yaw.to_radians()));
    let target = Mat4::from_scale_rotation_translation(scale, rotation, Vec3::from(spawn.position));
    crate::editing::transform_selection(scene, &[entity.to_owned()], target * current.inverse())
}

/// `until` with IDs resolved and checked against the copy.
struct Stop {
    scene: Option<Option<Id>>,
    log: Option<String>,
    attribute: Option<(AttributeCondition, String)>,
    /// With the variable's ID, and its label in reports.
    variable: Option<(VariableCondition, String)>,
    absent: Option<(Id, String)>,
    event: Option<(EventKind, Option<Id>)>,
    paused: Option<bool>,
    /// The audio's ID and name.
    sound: Option<(Id, String)>,
    bot: Option<BotEnd>,
    /// Steps the run goes on once a condition held.
    then: Option<usize>,
}
impl Stop {
    fn new(
        until: &Until,
        project: &Project,
        start: &str,
        applied: &[Applied],
        bot: Option<&Bot>,
    ) -> Result<Self, String> {
        // Objects by ID, name or "$N".
        let entity = |text: &str, what: &str| {
            let text = resolve(text, applied)?;
            project
                .find_entity(&text, &format!("until: {what}"))
                .map(|(_, e)| e)
        };
        let scene = match &until.scene_change {
            None | Some(SceneCondition::Any(false)) => None,
            Some(SceneCondition::Any(true)) => Some(None),
            Some(SceneCondition::Scene(text)) => {
                let text = resolve(text, applied)?;
                let id = project.find_scene(&text, "until: scene_change")?.id.clone();
                Some(Some(id))
            }
        };
        if until.log_contains.as_deref().is_some_and(str::is_empty) {
            return Err("until: log_contains precisa de um texto".into());
        }
        let attribute = match &until.attribute {
            None => None,
            Some(condition) => {
                let target = entity(&condition.entity, "attribute.entity")?;
                let Some(current) = target.attributes.get(&condition.name) else {
                    return Err(format!(
                        "until: atributo {} não existe em {}",
                        condition.name, target.name
                    ));
                };
                if condition.op.ordered() && condition.value.number().is_none() {
                    return Err(format!(
                        "until: a comparação {} precisa de um número",
                        condition.op.symbol()
                    ));
                }
                // A text compared with an object or surface reference is its ID.
                let value = match (current, &condition.value) {
                    (Value::Object(_), Value::Text(id)) if id.is_empty() => Value::Object(None),
                    (Value::Object(_), Value::Text(id) | Value::Object(Some(id))) => {
                        Value::Object(Some(entity(id, "attribute.value")?.id.clone()))
                    }
                    (Value::Surface(_), Value::Text(id)) if id.is_empty() => Value::Surface(None),
                    (Value::Surface(_), Value::Text(id) | Value::Surface(Some(id))) => {
                        if !project.surfaces.iter().any(|s| s.id == *id) {
                            return Err(format!("until: superfície {id} não existe no projeto"));
                        }
                        Value::Surface(Some(id.clone()))
                    }
                    (_, value) => value.clone(),
                };
                if std::mem::discriminant(current) != std::mem::discriminant(&value) {
                    let kind = |value: &Value| graph::value_type(value).label().to_lowercase();
                    return Err(format!(
                        "until: o atributo {} de {} é {}, mas o valor informado é {}",
                        condition.name,
                        target.name,
                        kind(current),
                        kind(&value)
                    ));
                }
                Some((
                    AttributeCondition {
                        entity: target.id.clone(),
                        value,
                        ..condition.clone()
                    },
                    target.name.clone(),
                ))
            }
        };
        let variable = match &until.variable {
            None => None,
            Some(condition) => {
                let id = crate::variables::find(project, &resolve(&condition.variable, applied)?)
                    .map_err(|error| format!("until: {error}"))?;
                let declared = crate::variables::get(project, &id).expect("found above");
                if condition.op.ordered() && condition.value.number().is_none() {
                    return Err(format!(
                        "until: a comparação {} precisa de um número",
                        condition.op.symbol()
                    ));
                }
                if std::mem::discriminant(&declared.value)
                    != std::mem::discriminant(&condition.value)
                {
                    return Err(format!(
                        "until: a variável {} é {}, mas o valor informado é {}",
                        declared.name,
                        crate::variables::kind(&declared.value),
                        crate::variables::kind(&condition.value)
                    ));
                }
                Some((
                    VariableCondition {
                        variable: id,
                        ..condition.clone()
                    },
                    crate::variables::label(&declared.name, &condition.key),
                ))
            }
        };
        let absent = match &until.entity_absent {
            None => None,
            Some(text) => {
                let scene = project.scene(start).ok_or("Cena inicial não existe")?;
                let absent = scene.find_entity(&resolve(text, applied)?, "until: entity_absent")?;
                Some((absent.id.clone(), absent.name.clone()))
            }
        };
        let event = match &until.event {
            None => None,
            Some(condition) => {
                let object = match &condition.object {
                    Some(text) => Some(entity(text, "event.object")?.id.clone()),
                    None => None,
                };
                Some((condition.kind, object))
            }
        };
        let sound = match &until.sound {
            None => None,
            Some(text) => {
                let text = resolve(text, applied)?;
                let audios = || project.assets.iter().filter(|a| a.kind == AssetKind::Audio);
                let named: Vec<&Asset> = match audios().find(|a| a.id == text) {
                    Some(asset) => vec![asset],
                    None => audios()
                        .filter(|a| a.name.trim().to_lowercase() == text.trim().to_lowercase())
                        .collect(),
                };
                match named.as_slice() {
                    [asset] => Some((asset.id.clone(), asset.name.clone())),
                    [] => return Err(format!("until: o som \"{text}\" não existe no projeto")),
                    many => {
                        return Err(format!(
                            "until: há {} sons chamados \"{text}\"; use o ID: {}",
                            many.len(),
                            many.iter()
                                .map(|a| a.id.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                }
            }
        };
        if until.bot.is_some() && bot.is_none() {
            return Err("until: bot só vale com um bot no pedido (informe bot)".into());
        }
        // NaN is outside any range.
        if until
            .then_seconds
            .is_some_and(|then| !(0. ..=MAX_SECONDS).contains(&then))
        {
            return Err(format!(
                "until: then_seconds precisa ser um número de segundos de 0 a {MAX_SECONDS}"
            ));
        }
        if scene.is_none()
            && until.log_contains.is_none()
            && attribute.is_none()
            && variable.is_none()
            && absent.is_none()
            && event.is_none()
            && until.paused.is_none()
            && sound.is_none()
            && until.bot.is_none()
        {
            return Err("until: informe ao menos uma condição".into());
        }
        Ok(Self {
            scene,
            log: until.log_contains.clone(),
            attribute,
            variable,
            absent,
            event,
            paused: until.paused,
            sound,
            bot: until.bot,
            then: until
                .then_seconds
                .map(|then| (then / f64::from(FIXED_DT)).round() as usize),
        })
    }

    /// The first condition that holds now.
    fn check(&self, runtime: &Runtime, happened: &Happened) -> Option<StoppedAt> {
        let stopped = |reason, detail| StoppedAt {
            time: rounded(runtime.time),
            reason,
            kind: None,
            object: None,
            detail,
            ended_at: None,
        };
        if let Some(target) = &self.scene
            && let Some(scene) = happened
                .scenes
                .iter()
                .find(|s| target.as_ref().is_none_or(|t| t == *s))
        {
            let name = runtime
                .project()
                .scene(scene)
                .map_or(scene.as_str(), |s| &s.name);
            return Some(stopped("scene_change", format!("Cena {name} iniciou")));
        }
        if let Some(text) = &self.log
            && let Some(line) = happened.logs.iter().find(|l| l.contains(text.as_str()))
        {
            return Some(stopped("log_contains", line.clone()));
        }
        if let Some((condition, name)) = &self.attribute
            && let Some(value) = runtime
                .scene()
                .entity(&condition.entity)
                .and_then(|e| e.attributes.get(&condition.name))
            && condition.op.holds(value, &condition.value)
        {
            return Some(stopped(
                "attribute",
                format!(
                    "{name}.{} {} {} (valor {})",
                    condition.name,
                    condition.op.symbol(),
                    value_text(&condition.value),
                    value_text(value)
                ),
            ));
        }
        if let Some((condition, label)) = &self.variable
            && let Some(value) = runtime.variable(&condition.variable, &condition.key)
            && condition.op.holds(value, &condition.value)
        {
            return Some(stopped(
                "variable",
                format!(
                    "{label} {} {} (valor {})",
                    condition.op.symbol(),
                    value_text(&condition.value),
                    value_text(value)
                ),
            ));
        }
        if let Some((id, name)) = &self.absent
            && runtime.scene().entity(id).is_none()
        {
            return Some(stopped(
                "entity_absent",
                format!("{name} não existe mais na cena"),
            ));
        }
        if let Some((kind, object)) = &self.event
            && let Some(event) = happened.events.iter().find(|e| {
                e.kind == *kind
                    && object.as_ref().is_none_or(|id| {
                        e.object.id == *id || e.other.as_ref().is_some_and(|o| o.id == *id)
                    })
            })
        {
            return Some(StoppedAt {
                kind: Some(event.kind),
                ..stopped("event", event_detail(event))
            });
        }
        if let Some(paused) = self.paused
            && happened.pauses.contains(&paused)
        {
            let detail = if paused {
                "O jogo pausou"
            } else {
                "O jogo saiu da pausa"
            };
            return Some(stopped("paused", detail.into()));
        }
        if let Some((id, name)) = &self.sound
            && happened.sounds.contains(id)
        {
            return Some(stopped("sound", format!("O som {name} começou a tocar")));
        }
        if let Some(wanted) = self.bot
            && let Some((end, detail)) = &happened.bot
            && (wanted == BotEnd::Any || wanted == *end)
        {
            return Some(stopped("bot", detail.clone()));
        }
        None
    }
}

/// The request's bot as it plays, and what it did.
struct BotRun {
    bot: Bot,
    state: BotState,
    report: BotReport,
    earlier: Recent<BotRunReport>,
}
impl BotRun {
    /// The scenes a step started, for the bot waiting for its character's, or starting its
    /// path over when that scene starts again: the run so far goes to `earlier`.
    fn scenes(&mut self, runtime: &Runtime, happened: &Happened) {
        if !happened.scenes.is_empty() && self.state.scene_started(runtime, &self.bot) {
            let report = &mut self.report;
            self.earlier.push(BotRunReport {
                started_at: report.started_at.take(),
                reached: std::mem::take(&mut report.reached),
                done_at: report.done_at.take(),
                stuck: report.stuck.take(),
                held_by: std::mem::take(&mut report.held_by),
            });
        }
    }
    fn finish(self, truncated: &mut BTreeMap<&'static str, usize>) -> BotReport {
        BotReport {
            earlier: self.earlier.finish("bot_earlier", truncated),
            ..self.report
        }
    }
    /// Plays the coming step and records what happened; how the bot ended, if it did now.
    /// `lookup` names the objects it reports, removed ones included.
    fn steer(&mut self, lookup: Lookup, frame: &mut InputFrame) -> Option<(BotEnd, String)> {
        let runtime = lookup.runtime;
        let time = rounded(runtime.time);
        let name = &self.report.entity.name;
        let event = bot::steer(runtime, &self.bot, &mut self.state, frame);
        if self.report.started_at.is_none() {
            self.report.started_at = self.state.started_at().map(rounded);
        }
        match event {
            Some(BotEvent::Reached { index, position }) => self.report.reached.push(BotPoint {
                index,
                time,
                position: position.to_array(),
            }),
            Some(BotEvent::Stuck {
                index,
                position,
                distance,
                reason,
                last_support,
                held_by,
            }) => {
                let scene = runtime.scene();
                let last_support = last_support.map(|id| lookup.named(&id));
                let detail = match reason {
                    StuckReason::Fell => match &last_support {
                        Some(support) => format!(
                            "{name} caiu a caminho do ponto {index} do bot; pisou por último em \
                             {}",
                            support.name
                        ),
                        None => format!("{name} caiu a caminho do ponto {index} do bot"),
                    },
                    StuckReason::Held => format!(
                        "A lógica travou o movimento de {name} (motivos: {}) a caminho do ponto \
                         {index} do bot, a {distance:.2} m dele",
                        held_by.join(", ")
                    ),
                    StuckReason::Blocked => format!(
                        "{name} parou de avançar rumo ao ponto {index} do bot, a {distance:.2} m \
                         dele"
                    ),
                    StuckReason::Waiting => {
                        let wait = self.bot.path.get(index).and_then(|p| p.wait_for.as_ref());
                        let object = wait
                            .and_then(|wait| lookup.name(&wait.object))
                            .unwrap_or("o objeto");
                        format!(
                            "{name} esperou {} s por {object}, que não ficou ao alcance (wait_for \
                             do ponto {index} do bot)",
                            wait.map_or(0., |wait| wait.timeout)
                        )
                    }
                    StuckReason::Absent if scene.entity(&self.bot.entity).is_none() => format!(
                        "{name} não está na cena atual ({}); o bot desistiu do ponto {index}",
                        scene.name
                    ),
                    StuckReason::Absent => {
                        let point = self.bot.path.get(index);
                        let follows = point.and_then(|point| point.object.as_ref());
                        // The point's object is there: the one its wait_for waits for is not.
                        let waits = point
                            .and_then(|point| point.wait_for.as_ref())
                            .map(|wait| &wait.object)
                            .filter(|id| {
                                scene.entity(id).is_none()
                                    && follows.is_none_or(|id| scene.entity(id).is_some())
                            });
                        let called = |id: Option<&Id>| {
                            id.and_then(|id| lookup.name(id)).unwrap_or("um objeto")
                        };
                        match waits {
                            Some(id) => format!(
                                "O wait_for do ponto {index} do bot espera {}, que não está na \
                                 cena atual ({})",
                                called(Some(id)),
                                scene.name
                            ),
                            None => format!(
                                "O ponto {index} do bot segue {}, que não está na cena atual \
                                 ({})",
                                called(follows),
                                scene.name
                            ),
                        }
                    }
                };
                self.report.stuck = Some(BotStuck {
                    index,
                    time,
                    position: position.to_array(),
                    distance,
                    reason,
                    last_support,
                });
                self.report.held_by = held_by;
                return Some((BotEnd::Stuck, detail));
            }
            Some(BotEvent::Released { held_by }) => return Some(self.release(held_by, time)),
            None => {}
        }
        if self.state.done() && self.report.done_at.is_none() {
            self.report.done_at = Some(time);
            return Some((
                BotEnd::Done,
                format!("{name} percorreu o caminho do bot até o fim"),
            ));
        }
        None
    }
    /// After the step: logic that began holding the character in it on the way to the last
    /// point ends the path in this step (see [`bot::released`]).
    fn released(&mut self, runtime: &Runtime) -> Option<(BotEnd, String)> {
        let held_by = bot::released(runtime, &self.bot, &mut self.state)?;
        Some(self.release(held_by, rounded(runtime.time)))
    }
    /// The path done at `time` because logic holds the character by `held_by`.
    fn release(&mut self, held_by: Vec<String>, time: f64) -> (BotEnd, String) {
        let detail = format!(
            "A lógica travou o movimento de {} (motivos: {}) a caminho do último ponto do bot \
             ({}); o caminho conta como feito",
            self.report.entity.name,
            held_by.join(", "),
            self.bot.path.len() - 1
        );
        self.report.done_at = Some(time);
        self.report.held_by = held_by;
        (BotEnd::Done, detail)
    }
}

/// A movement or area event in words, e.g. "Jogador aterrissou em Pouso".
fn event_detail(event: &GameEvent) -> String {
    let object = &event.object.name;
    let other = event.other.as_ref().map(|o| o.name.as_str());
    match (event.kind, other) {
        (EventKind::Jump, _) => format!("{object} pulou"),
        (EventKind::Land, Some(other)) => format!("{object} aterrissou em {other}"),
        (EventKind::Land, None) => format!("{object} aterrissou"),
        (EventKind::Leave, _) => format!("{object} perdeu o apoio"),
        (EventKind::Side, Some(other)) => format!("{object} encostou de lado em {other}"),
        (EventKind::Side, None) => format!("{object} encostou de lado"),
        (EventKind::Surface, _) => match &event.surface {
            Some(surface) => format!("{object} passou para a superfície {}", surface.name),
            None => format!("{object} ficou sem superfície"),
        },
        (EventKind::Posture, _) => match event.posture {
            Some("crouched") => format!("{object} agachou"),
            Some("sliding") => format!("{object} começou a deslizar"),
            _ => format!("{object} ficou em pé"),
        },
        (EventKind::AreaEnter, _) => format!("{object} entrou em {}", other.unwrap_or("uma área")),
        (EventKind::AreaExit, _) => format!("{object} saiu de {}", other.unwrap_or("uma área")),
    }
}

/// An input given to the game itself rather than through its input actions, as a window does.
#[derive(Clone, Debug, PartialEq)]
pub enum Direct {
    Click(Id),
    /// A click at `point` of a game view of `view` pixels: the topmost visible button there
    /// takes it.
    ClickAt {
        point: [f32; 2],
        view: [f32; 2],
    },
    Escape,
}
impl Direct {
    pub fn apply(&self, runtime: &mut Runtime) {
        match self {
            Self::Click(entity) => runtime.click(entity),
            Self::ClickAt { point, view } => {
                let viewport = game_ui::ScreenRect::from_size(view[0], view[1]);
                match game_ui::button_at(runtime.scene(), viewport, *point) {
                    Some(button) => runtime.click(&button),
                    None => runtime.log(format!(
                        "Clique ignorado: nenhum botão visível da interface em ({}, {}).",
                        point[0], point[1]
                    )),
                }
            }
            Self::Escape if runtime.has_pause_menu() => runtime.toggle_game_pause(),
            Self::Escape => runtime.log(
                "Esc: a cena não tem menu de pausa (nenhum objeto usa Ao pausar ou retomar); no \
                 jogo, Esc abriria a pausa da engine."
                    .into(),
            ),
        }
    }
}

/// Inputs planned for a running game: the timed ones, and the clicks and Esc by game time.
pub type PlannedInputs = (Vec<TimedInput>, Vec<(f64, Direct)>);

/// The object a click names: the ID of an object of any scene of `project`, or the name (any
/// case) of exactly one. An ID no object has is refused, but for the copies `action.spawn`
/// makes, which exist only while the game runs ([`random::is_derived_id`]).
fn clicked(project: &Project, text: &str) -> Result<Id, String> {
    if random::is_derived_id(text) {
        return Ok(text.into());
    }
    project
        .find_entity(text, "click")
        .map(|(_, entity)| entity.id.clone())
}

/// `inputs` for a game whose clock reads `start`, each `at` counted from it: presses, releases,
/// movement and look as timed inputs in time order, for an [`InputTimeline`] or
/// [`Runtime::queue_timed_inputs`], and clicks and Esc, which the host gives the game once its
/// time comes ([`Direct::apply`]). Actions are found by ID or name, and `"$N"` in `applied`.
/// Clicks at a point take the game view of `view` pixels; without one they are refused.
pub fn plan_inputs(
    project: &Project,
    inputs: &[InputEvent],
    applied: &[Applied],
    start: f64,
    view: Option<[f32; 2]>,
) -> Result<PlannedInputs, String> {
    let mut events = inputs.to_vec();
    for event in &mut events {
        match event {
            InputEvent::Click {
                entity: Some(entity),
                point: None,
                ..
            } => {
                *entity = clicked(project, &resolve(entity, applied)?)?;
            }
            InputEvent::Click {
                entity: None,
                point: Some(point),
                ..
            } => {
                if point.iter().any(|v| !v.is_finite()) {
                    return Err("click: point precisa de dois números finitos, [x, y]".into());
                }
                if view.is_none() {
                    return Err(
                        "click: point só vale onde a vista do jogo tem tamanho conhecido \
                                (oxy_simulate e oxy_screenshot, com width × height); aqui, \
                                clique pelo objeto (entity)"
                            .into(),
                    );
                }
            }
            InputEvent::Click { .. } => {
                return Err(
                    "click: informe entity (o objeto) ou point ([x, y] na vista do jogo), um só"
                        .into(),
                );
            }
            // A name the project does not have would be pressed in vain.
            InputEvent::Press { action, .. } | InputEvent::Release { action, .. } => {
                *action = input_actions::find(project, &resolve(action, applied)?)?;
            }
            _ => {}
        }
    }
    events.sort_by(|a, b| a.at().total_cmp(&b.at()));
    if events.iter().any(|e| !e.at().is_finite() || e.at() < 0.) {
        return Err("Os tempos das entradas precisam ser números a partir de 0".into());
    }
    // A number too large for the game, such as 1e39, reads as infinite.
    if events.iter().any(|e| match e {
        InputEvent::Movement { value, .. } | InputEvent::Look { value, .. } => {
            value.iter().any(|v| !v.is_finite())
        }
        InputEvent::Wheel { value, .. } => !value.is_finite(),
        _ => false,
    }) {
        return Err("Os valores de movement, look e wheel precisam ser números finitos".into());
    }
    let mut timed = Vec::new();
    let mut directs = Vec::new();
    for event in events {
        let (at, change) = match event {
            InputEvent::Press { at, action } => (at, InputChange::Press(action)),
            InputEvent::Release { at, action } => (at, InputChange::Release(action)),
            InputEvent::Movement { at, value } => (at, InputChange::Movement(value)),
            InputEvent::Look { at, value } => (at, InputChange::Look(value)),
            InputEvent::Click { at, entity, point } => {
                let direct = match (entity, point, view) {
                    (Some(entity), _, _) => Direct::Click(entity),
                    (None, Some(point), Some(view)) => Direct::ClickAt { point, view },
                    // Refused above.
                    _ => continue,
                };
                directs.push((start + at, direct));
                continue;
            }
            InputEvent::Escape { at } => {
                directs.push((start + at, Direct::Escape));
                continue;
            }
            InputEvent::Wheel { at, value } => {
                // As the window reads it: an action bound to the wheel's way wins over the
                // camera's zoom.
                let way = if value > 0. { "WheelUp" } else { "WheelDown" };
                let bound: Vec<&String> = project
                    .input_bindings
                    .iter()
                    .filter(|(_, key)| value != 0. && key.as_str() == way)
                    .map(|(action, _)| action)
                    .collect();
                if bound.is_empty() {
                    (at, InputChange::Wheel(value))
                } else {
                    timed.extend(bound.into_iter().map(|action| TimedInput {
                        at: start + at,
                        change: InputChange::Tap(action.clone()),
                    }));
                    continue;
                }
            }
        };
        timed.push(TimedInput {
            at: start + at,
            change,
        });
    }
    Ok((timed, directs))
}

/// How the check of a VM made anew makes each VM (tests give it doubles).
type MakeHost = fn(Arc<ScriptSources>) -> Result<ScriptHost, String>;

/// The replay check: a second copy of the game, fed the same clicks and inputs in lockstep and
/// compared after every step until the two differ. With `remake`, the check of a VM made anew:
/// the copy's scripts get a new VM now and then (see [`vm_reset_at`]).
struct Twin {
    runtime: Option<Runtime>,
    check: ReplayCheck,
    remake: Option<MakeHost>,
}
/// Whether the check of a VM made anew makes it after `step` (0: the scene start): every 30
/// steps and at steps drawn from the step's number, so that no cycle of a script hides.
fn vm_reset_at(step: usize) -> bool {
    step.is_multiple_of(30)
        || random::hash(&[b"oxy.vm_reset", &(step as u64).to_le_bytes()]).is_multiple_of(17)
}
impl Twin {
    fn new(runtime: Option<Runtime>, remake: Option<MakeHost>) -> Self {
        Self {
            runtime,
            check: ReplayCheck {
                identical: true,
                steps: 0,
                first_difference: None,
                error: None,
            },
            remake,
        }
    }
    /// Makes the copy's VM anew after `step`, when its turn comes. A VM that cannot be made
    /// anew ends the check, which never passes without it.
    fn reset(&mut self, step: usize) {
        let (Some(twin), Some(remake)) = (&mut self.runtime, self.remake) else {
            return;
        };
        if !vm_reset_at(step) {
            return;
        }
        if let Err(error) = twin.recreate_script_host_with(&remake) {
            self.check.identical = false;
            self.check.steps = step;
            self.check.error = Some(error);
            self.runtime = None;
        }
    }
    fn direct(&mut self, direct: &Direct) {
        if let Some(twin) = &mut self.runtime {
            direct.apply(twin);
        }
    }
    fn advance(&mut self, frame: &InputFrame) {
        if let Some(twin) = &mut self.runtime {
            twin.advance(FIXED_DT, frame);
        }
    }
    /// Compares the copy with the first, both stepped `steps` times. `lookup` names the
    /// object that differs.
    fn compare(&mut self, lookup: Lookup, steps: usize) {
        let Some(twin) = &mut self.runtime else {
            return;
        };
        // The host's queues, taken as the recorder takes the first copy's.
        if let Some(recording) = &mut twin.recording {
            *recording = Recording::default();
        }
        twin.scene_starts.clear();
        twin.logs.clear();
        twin.traces.clear();
        twin.sounds.clear();
        twin.save_requests.clear();
        self.check.steps = steps;
        let runtime = lookup.runtime;
        if runtime.state_hash() == twin.state_hash() {
            return;
        }
        let difference = runtime
            .state_digest()
            .first_difference(&twin.state_digest());
        self.check.identical = false;
        self.check.first_difference = difference.map(|difference| ReplayDifference {
            time: rounded(runtime.time),
            object: difference.object.map(|id| {
                // An object only the second copy has is named by it.
                let name = lookup
                    .name(&id)
                    .or_else(|| twin.scene().entity(&id).map(|e| e.name.as_str()))
                    .unwrap_or(&id)
                    .to_owned();
                Named { id, name }
            }),
            part: difference.part,
        });
        self.runtime = None;
    }
}

/// The progress a request's `save` describes: each label a persistent variable of `project` by
/// ID or name (`"$N"` from setup too) and its key, with a value the variable takes.
fn saved_progress(
    project: &Project,
    values: &BTreeMap<String, Value>,
    applied: &[Applied],
) -> Result<SaveSlot, String> {
    let mut slot = SaveSlot {
        exists: true,
        ..SaveSlot::default()
    };
    let mut keys: HashMap<Id, usize> = HashMap::new();
    for (label, value) in values {
        let (variable, key) = variables::split_label(label);
        let id = variables::find(project, &resolve(variable, applied)?)
            .map_err(|error| format!("save: {error}"))?;
        let declared = save::check(project, &id, key, value).map_err(|error| {
            let hint = if error.contains("não é salva entre partidas") {
                "; marque-a com update_variable e persistent: true no setup, ou use \
                 update_variable no setup para mudar só o valor inicial"
            } else {
                ""
            };
            format!("save: {error}{hint}")
        })?;
        if !key.is_empty() {
            let count = keys.entry(id.clone()).or_default();
            *count += 1;
            if *count > variables::MAX_KEYS {
                return Err(format!(
                    "save: a variável {} passa de {} chaves",
                    declared.name,
                    variables::MAX_KEYS
                ));
            }
        }
        if slot
            .values
            .insert((id, key.to_owned()), value.clone())
            .is_some()
        {
            return Err(format!(
                "save: {} aparece duas vezes",
                variables::label(&declared.name, key)
            ));
        }
    }
    Ok(slot)
}

/// Runs `request` on a copy of `project`. Nothing in `project` changes.
pub fn simulate(
    project: &Project,
    request: &SimulationRequest,
) -> Result<SimulationReport, String> {
    run(project, request).map(|(report, _)| report)
}

/// Runs `request` with the replay check on (see [`SimulationRequest::check_replay`]).
pub fn check_replay(project: &Project, request: &SimulationRequest) -> Result<ReplayCheck, String> {
    let request = SimulationRequest {
        check_replay: true,
        ..request.clone()
    };
    let (report, _) = run(project, &request)?;
    Ok(report.replay.expect("the replay check was asked for"))
}

/// `simulate`, also returning the runtime at the end, e.g. to render the game view.
pub fn run(
    project: &Project,
    request: &SimulationRequest,
) -> Result<(SimulationReport, Runtime), String> {
    run_with_scripts(project, Default::default(), request)
}

/// `run` with the project's scripts (see `persistence::load_scripts`), which its objects run and
/// the setup's attach_script attaches; the replay check's twin runs them in a VM of its own.
/// The exported game's check runs this way.
pub fn run_with_scripts(
    project: &Project,
    scripts: Arc<ScriptSources>,
    request: &SimulationRequest,
) -> Result<(SimulationReport, Runtime), String> {
    run_with_images(
        project,
        scripts,
        &mut crate::texture_cache::TextureCache::default(),
        request,
    )
}

/// `run_with_scripts` with the project's `images`, which the setup's Estúdio commands measure
/// by: a mesh edit gives its new faces room on the piece's texture, and a UV edit that leaves
/// the paint lays the faces out in its pixels. The setup changes `images` in place, as the copy
/// of the project it runs on, so a capture of the run draws the textures it made (an atlas grown
/// for new faces, a separated piece's copy): pass a cache of your own, never one whose pixels must
/// stay as they are. Without the images those commands on a painted piece say which texture they
/// cannot read (see [`command::needs_images`]). A refused setup leaves `images` as it was.
pub fn run_with_images(
    project: &Project,
    scripts: Arc<ScriptSources>,
    images: &mut crate::texture_cache::TextureCache,
    request: &SimulationRequest,
) -> Result<(SimulationReport, Runtime), String> {
    if !request.seconds.is_finite() || request.seconds <= 0. || request.seconds > MAX_SECONDS {
        return Err(format!(
            "Informe uma duração entre 0 e {MAX_SECONDS} segundos"
        ));
    }
    if request.samples as usize > MAX_SAMPLES {
        return Err(format!("No máximo {MAX_SAMPLES} amostras"));
    }
    if request
        .sample_every
        .is_some_and(|every| !every.is_finite() || every <= 0.)
    {
        return Err("sample_every precisa ser um número de segundos maior que 0".into());
    }
    // The final state is one more sample.
    if request.samples_at.len() >= MAX_SAMPLES {
        return Err(format!(
            "samples_at: no máximo {} tempos (com o estado final, {MAX_SAMPLES} amostras)",
            MAX_SAMPLES - 1
        ));
    }
    if request
        .samples_at
        .iter()
        .any(|at| !at.is_finite() || *at < 0. || *at > request.seconds)
    {
        return Err(format!(
            "samples_at: os tempos precisam ser segundos de 0 a {} (seconds)",
            request.seconds
        ));
    }
    if request.seed > random::MAX_SEED {
        return Err(format!(
            "A semente (seed) deve ser um inteiro de 0 a {}",
            random::MAX_SEED
        ));
    }
    if request
        .view_size
        .iter()
        .flatten()
        .any(|side| !(MIN_VIEW..=MAX_VIEW).contains(side))
    {
        return Err(format!(
            "A vista do jogo deve ter entre {MIN_VIEW} e {MAX_VIEW} pixels de lado"
        ));
    }
    // Setup and spawn change only this copy.
    let mut copy = Cow::Borrowed(project);
    let asked = request
        .scene
        .as_deref()
        .map(|scene| project.find_scene(scene, "scene").map(|s| s.id.clone()))
        .transpose()?;
    let default_scene = asked.clone().unwrap_or_else(|| project.start_scene.clone());
    let applied = if request.setup.is_empty() {
        Vec::new()
    } else {
        command::refuse_painting(&request.setup).map_err(|e| format!("Preparação (setup): {e}"))?;
        command::apply_with_images(
            copy.to_mut(),
            images,
            &default_scene,
            &request.setup,
            &scripts,
        )
        .map_err(|e| format!("Preparação (setup): {e}"))?
    };
    let start = asked.unwrap_or_else(|| copy.start_scene.clone());
    if copy.scene(&start).is_none() {
        return Err(format!("Cena {start} não existe"));
    }
    if let Some(spawn) = &request.spawn {
        let scene = copy.scene(&start).expect("checked above");
        let entity = scene
            .find_entity(&resolve(&spawn.entity, &applied)?, "spawn")?
            .id
            .clone();
        place(copy.to_mut(), &start, spawn, &entity)?;
    }
    let source: &Project = &copy;
    let (window, [width, height]) = (game_view(source), request.view_size);
    let view_size = [width.unwrap_or(window[0]), height.unwrap_or(window[1])];
    let bot = request
        .bot
        .as_ref()
        .map(|bot| {
            let mut bot = bot.clone();
            let (scene, character) = source.find_entity(&resolve(&bot.entity, &applied)?, "bot")?;
            bot.entity = character.id.clone();
            // A point's objects are of the character's scene: a name is looked for there, and
            // an ID (or a name only another scene has) is left for the check to place.
            let point_object = |text: &str, what: String| {
                let text = resolve(text, &applied)?;
                if source.scenes.iter().any(|s| s.entity(&text).is_some()) {
                    return Ok(text);
                }
                if scene.entities_named(&text).is_empty()
                    && let Ok((_, elsewhere)) = source.find_entity(&text, &what)
                {
                    return Ok(elsewhere.id.clone());
                }
                scene.find_entity(&text, &what).map(|e| e.id.clone())
            };
            for (index, point) in bot.path.iter_mut().enumerate() {
                let what = |field: &str| {
                    format!(
                        "bot: {field} do ponto {index} do caminho (o {}º)",
                        index + 1
                    )
                };
                if let Some(object) = &mut point.object {
                    *object = point_object(object, what("object"))?;
                }
                if let Some(wait) = &mut point.wait_for {
                    wait.object = point_object(&wait.object, what("wait_for.object"))?;
                }
            }
            bot.check(source)?;
            Ok::<_, String>(bot)
        })
        .transpose()?;
    let view = view_size.map(|side| side as f32);
    let (timed, directs) = plan_inputs(source, &request.inputs, &applied, 0., Some(view))?;
    let mut timeline = InputTimeline::default();
    timeline.push_all(timed, 0.)?;
    let watches: Vec<(WatchPlan, String)> = request
        .watch
        .iter()
        .map(|watch| {
            let (_, entity) = source.find_entity(&resolve(&watch.id, &applied)?, "watch")?;
            let id = entity.id.clone();
            let mut fields: BTreeSet<Field> = watch.fields.as_ref().map_or_else(
                || [Field::Position, Field::Visible, Field::Attributes].into(),
                |fields| fields.iter().copied().collect(),
            );
            let mut attributes = None;
            match &watch.attributes {
                None => {}
                Some(AttributeFilter::All(false)) => {
                    fields.remove(&Field::Attributes);
                }
                Some(AttributeFilter::All(true)) => {
                    fields.insert(Field::Attributes);
                }
                Some(AttributeFilter::Names(names)) => {
                    if let Some(missing) =
                        names.iter().find(|n| !entity.attributes.contains_key(*n))
                    {
                        return Err(format!("Atributo {missing} não existe em {}", entity.name));
                    }
                    fields.insert(Field::Attributes);
                    attributes = Some(names.iter().cloned().collect());
                }
            }
            Ok((
                WatchPlan {
                    id,
                    fields,
                    attributes,
                },
                entity.name.clone(),
            ))
        })
        .collect::<Result<_, String>>()?;
    let stop = request
        .until
        .as_ref()
        .map(|until| Stop::new(until, source, &start, &applied, bot.as_ref()))
        .transpose()?;
    let filter = &request.actions_filter;
    let objects = filter
        .objects
        .iter()
        .map(|id| resolve(id, &applied))
        .collect::<Result<_, String>>()?;
    let exclude = filter.exclude_operations.clone().unwrap_or_else(|| {
        if filter.operations.is_empty() {
            vec!["event.step".into()]
        } else {
            Vec::new()
        }
    });
    let mut recorder = Recorder {
        source,
        mode: request.actions,
        objects,
        operations: filter.operations.iter().cloned().collect(),
        exclude_events: exclude
            .iter()
            .filter(|op| op.starts_with("event."))
            .cloned()
            .collect(),
        exclude,
        excluded_nodes: HashMap::new(),
        spawned: HashMap::new(),
        summary: Summary::default(),
        actions: Recent::default(),
        scene: start.clone(),
        scene_changes: Recent::default(),
        logs: Recent::default(),
        sounds: Recent::default(),
        events: Recent::default(),
        saves: Recent::default(),
        pauses: Recent::default(),
    };
    let save = request
        .save
        .as_ref()
        .map(|values| saved_progress(source, values, &applied))
        .transpose()?;
    let options = RuntimeOptions {
        record: true,
        seed: request.seed,
        save,
        scripts,
    };
    let mut runtime = Runtime::with_options(source, &start, options.clone())?;
    let mut bot = bot.map(|bot| BotRun {
        state: BotState::new(&runtime, &bot),
        report: BotReport {
            entity: Named {
                name: source
                    .scenes
                    .iter()
                    .find_map(|s| s.entity(&bot.entity))
                    .map_or_else(|| bot.entity.clone(), |e| e.name.clone()),
                id: bot.entity.clone(),
            },
            started_at: None,
            reached: Vec::new(),
            done_at: None,
            stuck: None,
            held_by: Vec::new(),
            earlier: Vec::new(),
        },
        earlier: Recent::default(),
        bot,
    });
    let copy = |asked: bool| {
        asked
            .then(|| Runtime::with_options(source, &start, options.clone()))
            .transpose()
    };
    let mut twin = Twin::new(copy(request.check_replay)?, None);
    let mut vm_twin = Twin::new(
        copy(request.check_vm_reset)?,
        Some(ScriptHost::new as MakeHost),
    );
    let mut report = SimulationReport {
        seconds: request.seconds,
        start_scene: start.clone(),
        final_scene: start,
        seed: request.seed,
        state_hash: String::new(),
        replay: None,
        vm_reset: None,
        stopped_at: None,
        paused: false,
        pauses: Vec::new(),
        setup: applied,
        scene_changes: Vec::new(),
        logs: Vec::new(),
        actions: None,
        sounds: Vec::new(),
        events: Vec::new(),
        bot: None,
        camera: None,
        ui: Vec::new(),
        cursor_free: None,
        view_size,
        watched: watches
            .iter()
            .map(|(watch, name)| Watched {
                id: watch.id.clone(),
                name: name.clone(),
                samples: Vec::new(),
            })
            .collect(),
        variables: BTreeMap::new(),
        saves: Vec::new(),
        save: None,
        audio: None,
        script_time: Vec::new(),
        step_ms: None,
        script_errors: Vec::new(),
        truncated: BTreeMap::new(),
    };
    let steps = (request.seconds / f64::from(FIXED_DT)).round().max(1.) as usize;
    let mut sampler = Sampler::new(request, steps);
    let take = |sampler: &mut Sampler, step: usize, runtime: &Runtime, recorder: &Recorder| {
        if !watches.is_empty() {
            sampler.take(step, || {
                let lookup = recorder.lookup(runtime);
                watches
                    .iter()
                    .map(|(watch, _)| sample(lookup, watch, false))
                    .collect()
            });
        }
    };
    let mut directs = directs.into_iter().peekable();
    // Sair do jogo ends the run whatever `until` asks.
    let quit = |runtime: &Runtime, happened: &Happened| {
        runtime.quit_requested.then(|| {
            let node = graph::definition("game.quit").map_or("Sair do jogo", |def| def.label);
            let asked = happened
                .quit
                .as_ref()
                .map_or("O jogo", |object| object.name.as_str());
            StoppedAt {
                time: rounded(runtime.time),
                reason: "quit",
                kind: None,
                object: happened.quit.clone(),
                detail: format!("{asked} pediu para sair do jogo (nó {node})"),
                ended_at: None,
            }
        })
    };
    let most = (MAX_SECONDS / f64::from(FIXED_DT)).round() as usize;
    // Whether the run ends after `step` (0: the start): Sair do jogo, or an until condition,
    // `then` steps later when it asks for them. The run lasts `end` steps until then.
    let settle = |runtime: &Runtime,
                  happened: &Happened,
                  step: usize,
                  stopped: &mut Option<StoppedAt>,
                  end: &mut usize| {
        if let Some(held) = stopped {
            // Going on after the condition: only Sair do jogo ends it sooner.
            if let Some(quit) = quit(runtime, happened) {
                held.detail = format!("{}; depois, {}", held.detail, quit.detail);
                return true;
            }
            return step >= *end;
        }
        let found = quit(runtime, happened)
            .or_else(|| stop.as_ref().and_then(|s| s.check(runtime, happened)));
        let Some(found) = found else {
            return step >= *end;
        };
        let then = stop
            .as_ref()
            .and_then(|s| s.then)
            .filter(|_| found.reason != "quit");
        *stopped = Some(found);
        match then {
            Some(then) => {
                *end = (step + then).min(most);
                step >= *end
            }
            None => true,
        }
    };
    let mut stopped = None;
    let mut end = steps;
    // What the scene start logic did happens at time 0.
    let started = recorder.collect(&mut runtime);
    if let Some(bot) = &mut bot {
        bot.scenes(&runtime, &started);
    }
    twin.compare(recorder.lookup(&runtime), 0);
    vm_twin.reset(0);
    vm_twin.compare(recorder.lookup(&runtime), 0);
    let mut ended = settle(&runtime, &started, 0, &mut stopped, &mut end);
    sampler.end = end;
    // Steps run.
    let mut last = 0;
    if !ended {
        take(&mut sampler, 0, &runtime, &recorder);
    }
    while !ended {
        let step = last + 1;
        last = step;
        while directs.peek().is_some_and(|(at, _)| *at <= runtime.time) {
            let (_, direct) = directs.next().unwrap();
            direct.apply(&mut runtime);
            twin.direct(&direct);
            vm_twin.direct(&direct);
        }
        let mut frame = InputFrame::default();
        timeline.sample(runtime.time + f64::from(FIXED_DT), &mut frame);
        let bot_ended = bot
            .as_mut()
            .and_then(|bot| bot.steer(recorder.lookup(&runtime), &mut frame));
        runtime.advance(FIXED_DT, &frame);
        twin.advance(&frame);
        vm_twin.advance(&frame);
        vm_twin.reset(step);
        let mut happened = recorder.collect(&mut runtime);
        if let Some(bot) = &mut bot {
            bot.scenes(&runtime, &happened);
        }
        happened.bot = bot_ended.or_else(|| bot.as_mut().and_then(|bot| bot.released(&runtime)));
        twin.compare(recorder.lookup(&runtime), step);
        vm_twin.compare(recorder.lookup(&runtime), step);
        ended = settle(&runtime, &happened, step, &mut stopped, &mut end);
        sampler.end = end;
        if !ended {
            take(&mut sampler, step, &runtime, &recorder);
        }
    }
    if let Some(stopped) = &mut stopped
        && stop.as_ref().is_some_and(|s| s.then.is_some())
        && stopped.reason != "quit"
    {
        stopped.ended_at = Some(rounded(runtime.time));
    }
    report.stopped_at = stopped;
    report.bot = bot.map(|bot| bot.finish(&mut report.truncated));
    report.paused = runtime.game_paused();
    let end = {
        let lookup = recorder.lookup(&runtime);
        watches
            .iter()
            .map(|(watch, _)| sample(lookup, watch, true))
            .collect()
    };
    let (mut lists, dropped) = sampler.finish(last, end);
    let cut = fit_states(&mut lists);
    for (watched, samples) in report.watched.iter_mut().zip(lists) {
        watched.samples = samples;
    }
    if dropped > 0 {
        report.truncated.insert("samples", dropped);
    }
    if cut > 0 {
        report.truncated.insert("state", cut);
    }
    report.camera = camera(&runtime);
    if request.ui {
        report.cursor_free = Some(!runtime.wants_relative_mouse());
        report.ui = game_ui::ui_state(
            runtime.project(),
            runtime.scene(),
            view_size.map(|side| side as f32),
        );
        // The topmost elements stay.
        let extra = report.ui.len().saturating_sub(MAX_ENTRIES);
        if extra > 0 {
            report.ui.drain(..extra);
            report.truncated.insert("ui", extra);
        }
    }
    {
        let lookup = recorder.lookup(&runtime);
        report.script_errors = runtime
            .script_error_counts()
            .into_iter()
            .map(|error| ScriptErrorReport::new(error, |id| lookup.named(id)))
            .collect();
    }
    recorder.finish(&mut report);
    let (variables, left_out) = runtime.variable_values(MAX_ENTRIES);
    report.variables = variables;
    if left_out > 0 {
        report.truncated.insert("variables", left_out);
    }
    let slot = runtime.save_slot();
    if slot.exists {
        let (save, left_out) = variables::labeled(source, &slot.values, MAX_ENTRIES);
        report.save = Some(save);
        if left_out > 0 {
            report.truncated.insert("save", left_out);
        }
    }
    report.audio = audio_report(&runtime);
    report.final_scene = runtime.scene_id().to_owned();
    report.state_hash = format!("{:016x}", runtime.state_hash());
    report.replay = request.check_replay.then_some(twin.check);
    report.vm_reset = request.check_vm_reset.then_some(vm_twin.check);
    report.script_time = script_times(&runtime);
    report.step_ms = StepTimeReport::new(runtime.step_times());
    Ok((report, runtime))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qa;

    fn project() -> (Project, Id) {
        let mut project = Project::new("Registros");
        let entity = Entity::new("Porta", None);
        let id = entity.id.clone();
        project.scenes[0].entities.push(entity);
        (project, id)
    }
    /// A line the engine or a node wrote, as the runtime keeps it.
    fn line(text: impl Into<String>) -> LogLine {
        LogLine {
            text: text.into(),
            ..LogLine::default()
        }
    }

    #[test]
    fn log_lines_name_their_object() {
        let (project, id) = project();
        let runtime = Runtime::new(&project, &project.start_scene).unwrap();
        let spawned = HashMap::new();
        let lookup = Lookup {
            runtime: &runtime,
            source: &project,
            spawned: &spawned,
        };
        let character = log_entry(
            lookup,
            &[],
            0.5,
            &line(format!("Personagem {id}: sem chão")),
        );
        assert_eq!(character.text, "Personagem Porta: sem chão");
        assert_eq!(character.object.unwrap().id, id);
        let scene = &project.start_scene;
        let camera = log_entry(lookup, &[], 0., &line(format!("Câmera {scene}: aviso")));
        assert_eq!(
            camera.text,
            format!("Câmera {}: aviso", project.scenes[0].name)
        );
        assert!(camera.object.is_none());
        let plain = log_entry(lookup, &[], 0., &line("Limite de tarefas"));
        // Lines without a script read as before; a script's line keeps its file and line.
        assert_eq!(
            serde_json::to_value(&plain).unwrap(),
            serde_json::json!({"time": 0., "text": "Limite de tarefas"})
        );
        assert_eq!(
            (plain.text.as_str(), plain.object),
            ("Limite de tarefas", None)
        );
        let scripted = log_entry(
            lookup,
            &[],
            0.5,
            &LogLine {
                script: Some(ScriptLocation {
                    path: "scripts/porta.luau".into(),
                    line: 12,
                }),
                ..line(format!("{id} abriu"))
            },
        );
        assert_eq!(scripted.text, "Porta abriu");
        assert_eq!(
            serde_json::to_value(&scripted).unwrap()["script"],
            serde_json::json!({"path": "scripts/porta.luau", "line": 12})
        );
    }

    #[test]
    fn inputs_for_a_running_game_count_from_its_clock() {
        let (mut project, door) = project();
        let open = input_actions::create(&mut project, "Abrir porta", "O").unwrap();
        let inputs: Vec<InputEvent> = serde_json::from_value(serde_json::json!([
            {"type": "release", "at": 0.5, "action": "abrir porta"},
            {"type": "click", "at": 0.25, "entity": door},
            {"type": "press", "at": 0.0, "action": open},
            {"type": "escape", "at": 0.0},
            {"type": "movement", "at": 0.5, "value": [0.0, 1.0]},
        ]))
        .unwrap();
        let (timed, directs) = plan_inputs(&project, &inputs, &[], 10., None).unwrap();
        let timed: Vec<_> = timed
            .iter()
            .map(|input| (input.at, format!("{:?}", input.change)))
            .collect();
        assert_eq!(
            timed,
            [
                (10., format!("Press({open:?})")),
                (10.5, format!("Release({open:?})")),
                (10.5, "Movement([0.0, 1.0])".to_owned()),
            ],
            "by name or ID, in time order, equal times as given"
        );
        assert_eq!(
            directs,
            [(10., Direct::Escape), (10.25, Direct::Click(door.clone()))]
        );
        let unknown: Vec<InputEvent> = serde_json::from_value(
            serde_json::json!([{"type": "press", "at": 0.0, "action": "voar"}]),
        )
        .unwrap();
        let error = plan_inputs(&project, &unknown, &[], 0., None).unwrap_err();
        assert!(error.contains("\"voar\" não existe"), "{error}");
        let early: Vec<InputEvent> =
            serde_json::from_value(serde_json::json!([{"type": "escape", "at": -1.0}])).unwrap();
        assert!(plan_inputs(&project, &early, &[], 5., None).is_err());
        let huge: Vec<InputEvent> = serde_json::from_value(
            serde_json::json!([{"type": "look", "at": 0.0, "value": [1e39, 0.0]}]),
        )
        .unwrap();
        let error = plan_inputs(&project, &huge, &[], 0., None).unwrap_err();
        assert!(error.contains("números finitos"), "{error}");
        // A click at a point needs the game view's size; an object or a point, one of them.
        let at: Vec<InputEvent> = serde_json::from_value(
            serde_json::json!([{"type": "click", "at": 1.0, "point": [560, 490]}]),
        )
        .unwrap();
        let (_, directs) = plan_inputs(&project, &at, &[], 0., Some([1280., 720.])).unwrap();
        assert_eq!(
            directs,
            [(
                1.,
                Direct::ClickAt {
                    point: [560., 490.],
                    view: [1280., 720.]
                }
            )]
        );
        let error = plan_inputs(&project, &at, &[], 0., None).unwrap_err();
        assert!(error.contains("clique pelo objeto (entity)"), "{error}");
        for click in [
            serde_json::json!({"type": "click", "at": 0.0}),
            serde_json::json!({"type": "click", "at": 0.0, "entity": door, "point": [1, 2]}),
        ] {
            let inputs: Vec<InputEvent> =
                serde_json::from_value(serde_json::json!([click])).unwrap();
            let error = plan_inputs(&project, &inputs, &[], 0., Some([960., 540.])).unwrap_err();
            assert!(error.contains("entity (o objeto) ou point"), "{error}");
        }
    }

    #[test]
    fn copies_already_removed_keep_their_name() {
        let (project, _) = project();
        let runtime = Runtime::new(&project, &project.start_scene).unwrap();
        let copy = new_id();
        let spawned = HashMap::from([(copy.clone(), "Bala (cópia)".to_owned())]);
        let lookup = Lookup {
            runtime: &runtime,
            source: &project,
            spawned: &spawned,
        };
        let entry = log_entry(
            lookup,
            &[],
            0.5,
            &line(format!("Personagem {copy}: sem chão")),
        );
        assert_eq!(entry.text, "Personagem Bala (cópia): sem chão");
        assert_eq!(entry.object.unwrap().name, "Bala (cópia)");
    }

    /// The lines of the nodes, which go with them.
    #[test]
    fn node_lines_name_their_object_and_node() {
        let (mut project, id) = project();
        let node = crate::graph::Node::new("debug.message", [0.; 2]);
        let node_id = node.id.clone();
        project.scenes[0].entities[0].graph.nodes.push(node);
        let runtime = Runtime::new(&project, &project.start_scene).unwrap();
        let copy = new_id();
        let spawned = HashMap::from([(copy.clone(), "Bala (cópia)".to_owned())]);
        let lookup = Lookup {
            runtime: &runtime,
            source: &project,
            spawned: &spawned,
        };
        let debug = log_entry(lookup, &[], 0.5, &line(format!("[{id} / {node_id}] Abriu")));
        assert_eq!(debug.text, "Abriu");
        assert_eq!(debug.object.as_ref().unwrap().name, "Porta");
        assert_eq!(debug.node.as_ref().unwrap().operation, "debug.message");
        let failure = log_entry(
            lookup,
            &[],
            0.5,
            &line(format!(
                "Objeto {id} / nó {node_id}: Divisão por zero. Comportamento interrompido."
            )),
        );
        assert_eq!(
            failure.text,
            "Divisão por zero. Comportamento interrompido."
        );
        assert_eq!(failure.node.unwrap().id, node_id);
        // A copy already removed: its node comes from the step's traces.
        let node = new_id();
        let traces = [NodeTrace {
            object: copy.clone(),
            name: "Bala (cópia)".into(),
            node: node.clone(),
            operation: "debug.message".into(),
            time: 0.5,
        }];
        let entry = log_entry(
            lookup,
            &traces,
            0.5,
            &line(format!("[{copy} / {node}] acertou")),
        );
        assert_eq!(entry.text, "acertou");
        assert_eq!(entry.object.unwrap().name, "Bala (cópia)");
        assert_eq!(entry.node.unwrap().operation, "debug.message");
        assert_eq!(
            action_text(lookup, &copy, "action.remove"),
            "Bala (cópia) · Remover objeto"
        );
    }

    #[test]
    fn the_summary_keeps_the_lines_most_recently_active() {
        let mut summary = Summary::default();
        // The text names the object by what comes before '#'.
        let text = |object: &str, operation: &str| {
            format!("{} · {operation}", object.split('#').next().unwrap())
        };
        // Two objects with the same name share a line.
        summary.count("Moeda#1".into(), "x".into(), 0., text);
        summary.count("Moeda#2".into(), "x".into(), 0.5, text);
        for i in 1..MAX_ENTRIES {
            summary.count(format!("Objeto {i}"), "x".into(), 1. + i as f64, text);
        }
        // The first line stays active; "Objeto 1" is now the one idle the longest.
        summary.count("Moeda#1".into(), "x".into(), 1000., text);
        summary.count("Novo".into(), "x".into(), 1001., text);
        let (lines, dropped) = summary.finish();
        assert_eq!((lines.len(), dropped), (MAX_ENTRIES, 1));
        assert_eq!(
            (lines[0].text.as_str(), lines[0].count, lines[0].first),
            ("Moeda · x", 3, 0.)
        );
        assert!(!lines.iter().any(|l| l.text == "Objeto 1 · x"));
        assert_eq!(lines.last().unwrap().text, "Novo · x");
    }

    #[test]
    fn the_replay_check_names_where_the_copies_part_and_stops_there() {
        // A Dado that writes a draw into its Valor every step.
        let mut project = Project::new("Dados");
        let mut die = Entity::new("Dado", None);
        die.attributes.insert("Valor".into(), Value::Number(0.));
        die.attributes.insert("Lado".into(), Value::Number(0.));
        qa::on(&mut die, "on_step", "self.attr.Valor = random.number(0, 1)");
        let die_id = die.id.clone();
        project.scenes[0].entities.push(die);
        let start = |seed| {
            let options = RuntimeOptions {
                scripts: qa::sources(&project),
                record: true,
                seed,
                ..Default::default()
            };
            Runtime::with_options(&project, &project.start_scene, options).unwrap()
        };
        let twin = |seed| Twin::new(Some(start(seed)), None);
        let spawned = HashMap::new();
        let compare = |twin: &mut Twin, runtime: &Runtime, steps| {
            let lookup = Lookup {
                runtime,
                source: &project,
                spawned: &spawned,
            };
            twin.compare(lookup, steps);
        };
        let frame = InputFrame::default();

        // Another seed: the draws part first, before the attribute they write.
        let mut main = start(0);
        let mut other = twin(1);
        main.advance(FIXED_DT, &frame);
        other.advance(&frame);
        compare(&mut other, &main, 1);
        let random = ReplayDifference {
            time: 0.0167,
            object: None,
            part: "random".into(),
        };
        assert_eq!(
            other.check,
            ReplayCheck {
                identical: false,
                steps: 1,
                first_difference: Some(random),
                error: None,
            }
        );
        assert!(other.runtime.is_none());

        // The same seed, with an attribute the logic leaves alone changed in the copy only:
        // the object by name, and the part.
        let mut main = start(0);
        let mut copy = twin(0);
        main.advance(FIXED_DT, &frame);
        copy.advance(&frame);
        compare(&mut copy, &main, 1);
        assert_eq!((copy.check.identical, copy.check.steps), (true, 1));
        main.advance(FIXED_DT, &frame);
        copy.advance(&frame);
        let changed = copy.runtime.as_mut().unwrap().scene_mut();
        changed
            .entity_mut(&die_id)
            .unwrap()
            .attributes
            .insert("Lado".into(), Value::Number(1.));
        compare(&mut copy, &main, 2);
        let parted = ReplayCheck {
            identical: false,
            steps: 2,
            first_difference: Some(ReplayDifference {
                time: 0.0333,
                object: Some(Named {
                    id: die_id,
                    name: "Dado".into(),
                }),
                part: "attributes.Lado".into(),
            }),
            error: None,
        };
        assert_eq!(copy.check, parted);
        assert!(copy.runtime.is_none());
        // Nothing more is compared after the first difference.
        main.advance(FIXED_DT, &frame);
        copy.advance(&frame);
        compare(&mut copy, &main, 3);
        assert_eq!(copy.check, parted);
    }

    /// A VM whose `test.count()` keeps a counter in the VM itself, which no game script may do.
    fn leaky_host(sources: Arc<ScriptSources>) -> Result<ScriptHost, String> {
        ScriptHost::with_extra(sources, &|lua, base, _| {
            let test = lua.create_table()?;
            let count = std::rc::Rc::new(std::cell::Cell::new(0.));
            test.raw_set(
                "count",
                lua.create_function(move |_, ()| {
                    count.set(count.get() + 1.);
                    Ok(count.get())
                })?,
            )?;
            base.raw_set("test", test)
        })
    }

    #[test]
    fn the_check_of_a_vm_made_anew_catches_hidden_state_and_never_passes_without_a_new_vm() {
        const PATH: &str = "scripts/conta.luau";
        let mut project = Project::new("Oráculo");
        let mut counter = Entity::new("Contador", None);
        counter
            .attributes
            .insert("Contagem".into(), Value::Number(0.));
        counter.scripts = vec![crate::script::ScriptRef::new(PATH)];
        let id = counter.id.clone();
        project.scenes[0].entities.push(counter);
        let start = |text: &str| {
            let sources = Arc::new(ScriptSources::from_texts([(PATH, text)]));
            let options = RuntimeOptions {
                scripts: sources.clone(),
                ..Default::default()
            };
            let mut runtime =
                Runtime::with_options(&project, &project.start_scene, options).unwrap();
            let host = leaky_host(sources).unwrap();
            host.begin_scene(runtime.scene().entities.iter().map(|e| e.id.as_str()));
            runtime.replace_script_host(host);
            runtime
        };
        let spawned = HashMap::new();
        let compare = |twin: &mut Twin, runtime: &Runtime, steps| {
            let lookup = Lookup {
                runtime,
                source: &project,
                spawned: &spawned,
            };
            twin.compare(lookup, steps);
        };
        // Stepped as `run_with_scripts` steps it: a new VM after the start and after the steps
        // whose turn comes, then the comparison.
        let check = |text: &str| {
            let mut main = start(text);
            let mut renewed = Twin::new(Some(start(text)), Some(leaky_host));
            renewed.reset(0);
            compare(&mut renewed, &main, 0);
            for step in 1..=60 {
                main.advance(FIXED_DT, &InputFrame::default());
                renewed.advance(&InputFrame::default());
                renewed.reset(step);
                compare(&mut renewed, &main, step);
            }
            renewed.check
        };
        let hidden = "local M = {}\nfunction M.on_step(self)\n    self.attr.Contagem = \
                      test.count()\nend\nreturn M\n";
        // The counter starts over in the new VM: the step after the first one with its turn
        // gives it away.
        let first = (1..).find(|&step| vm_reset_at(step)).unwrap();
        let caught = check(hidden);
        assert_eq!(
            (caught.identical, caught.steps, caught.error.as_deref()),
            (false, first + 1, None)
        );
        let difference = caught.first_difference.unwrap();
        assert_eq!(
            (difference.object.map(|o| o.id), difference.part.as_str()),
            (Some(id), "attributes.Contagem")
        );
        let kept = "local M = {}\nfunction M.on_step(self)\n    self.attr.Contagem += 1\nend\n\
                    return M\n";
        let passed = check(kept);
        assert!(passed.identical && passed.steps == 60, "{passed:?}");

        // A VM that cannot be made anew ends the check with why, never as identical.
        fn no_vm(_: Arc<ScriptSources>) -> Result<ScriptHost, String> {
            Err("não foi possível iniciar os scripts: teste".into())
        }
        let mut stuck = Twin::new(Some(start(kept)), Some(no_vm));
        stuck.reset(0);
        assert_eq!(
            stuck.check,
            ReplayCheck {
                identical: false,
                steps: 0,
                first_difference: None,
                error: Some("não foi possível iniciar os scripts: teste".into()),
            }
        );
        assert!(stuck.runtime.is_none());
    }

    #[test]
    fn a_person_reads_names_where_the_log_has_ids() {
        let (project, id) = project();
        let node = new_id();
        let runtime = Runtime::new(&project, &project.start_scene).unwrap();
        let scene = &project.scenes[0];
        let gone = crate::document::new_id();
        let line = |text: String, object: Option<(&str, &str)>| LogLine {
            text,
            object: object.map(|(id, name)| crate::runtime::LogObject {
                id: id.into(),
                name: name.into(),
            }),
            ..LogLine::default()
        };
        for (line, expected) in [
            (
                line(format!("[{id} / {node}] Abriu"), None),
                "Porta · Abriu".to_owned(),
            ),
            // A copy that already left keeps the name it had.
            (
                line(
                    format!("Objeto {gone} / nó {node}: falta {id}. Comportamento interrompido."),
                    Some((&gone, "Cópia")),
                ),
                "Cópia · falta Porta. Comportamento interrompido.".into(),
            ),
            (
                line(format!("[{gone} / {node}] Abriu"), None),
                "objeto removido · Abriu".into(),
            ),
            // IDs of any form, as the examples have.
            (
                line("Personagem corpo: parado.".into(), Some(("corpo", "Ana"))),
                "Personagem Ana: parado.".into(),
            ),
            (
                line(format!("Câmera {}: sem alvo.", scene.id), None),
                format!("Câmera {}: sem alvo.", scene.name),
            ),
            (
                line(
                    format!("Animação Andar: trilha de {id} ignorada porque a raiz se move."),
                    None,
                ),
                "Animação Andar: trilha de Porta ignorada porque a raiz se move.".into(),
            ),
            // A node that failed writes the name itself, which may read as the start of another
            // line.
            (
                line(
                    format!("Câmera 1: lado · Mudar de cena falhou: falta {id}"),
                    Some((&gone, "Câmera 1: lado")),
                ),
                "Câmera 1: lado · Mudar de cena falhou: falta Porta".into(),
            ),
            (
                line(
                    "Personagem azul · Saltar falhou: sem motivo informado".into(),
                    Some(("corpo", "Personagem azul")),
                ),
                "Personagem azul · Saltar falhou: sem motivo informado".into(),
            ),
            (
                line("Limite de trabalho atingido.".into(), None),
                "Limite de trabalho atingido.".into(),
            ),
        ] {
            assert_eq!(person_line(Some(&runtime), &line), expected);
        }
        // What a script printed stays as it printed it.
        let printed = LogLine {
            script: Some(crate::runtime::ScriptLocation {
                path: "a.luau".into(),
                line: 1,
            }),
            ..line(format!("Porta · {id}"), None)
        };
        assert_eq!(person_line(Some(&runtime), &printed), printed.text);
    }

    #[test]
    fn a_vm_is_made_anew_every_30_steps_and_at_drawn_steps() {
        assert!(vm_reset_at(0) && vm_reset_at(30) && vm_reset_at(60));
        let drawn = (1..300)
            .filter(|step| step % 30 != 0 && vm_reset_at(*step))
            .count();
        assert!((5..40).contains(&drawn), "{drawn}");
    }

    #[test]
    fn placeholders_name_setup_ids_and_leave_other_text_alone() {
        let applied = vec![Applied {
            op: "create_entity".into(),
            created: vec!["a".into(), "b".into()],
            ..Default::default()
        }];
        assert_eq!(resolve("$0", &applied).unwrap(), "a");
        assert_eq!(resolve("$0.1", &applied).unwrap(), "b");
        assert!(resolve("$1", &applied).is_err());
        assert!(resolve("$0.2", &applied).is_err());
        for literal in ["$", "$x", "$+1", "$0.", "id-comum"] {
            assert_eq!(resolve(literal, &applied).unwrap(), literal);
        }
    }

    #[test]
    fn step_only_nodes_exclude_chains_shared_with_other_events() {
        use crate::graph::Node;
        let mut graph = Graph::default();
        let step = Node::new("event.step", [0.; 2]);
        let click = Node::new("event.click", [0.; 2]);
        let timer = Node::new("attribute.set", [0.; 2]);
        let shared = Node::new("debug.message", [0.; 2]);
        let edge = |from: &Node, to: &Node| Edge {
            from_node: from.id.clone(),
            from_port: "exec".into(),
            to_node: to.id.clone(),
            to_port: "exec".into(),
        };
        graph.edges = vec![
            edge(&step, &timer),
            edge(&timer, &shared),
            edge(&click, &shared),
        ];
        graph.nodes = vec![step.clone(), click, timer.clone(), shared.clone()];
        let only = reached_only_from(&graph, &["event.step".into()]);
        assert!(only.contains(&step.id) && only.contains(&timer.id));
        assert!(!only.contains(&shared.id), "reached by a click too");
    }
}
