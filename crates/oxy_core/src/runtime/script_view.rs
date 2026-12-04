//! What scripts keep for an object while the game runs, as the tools read it: the memory of
//! each script (`Module.state`) and the timers it queued, as structured values. Objects and
//! surfaces a value holds read as `{id, name}`, so an agent can follow them and a person is
//! never shown an ID; vectors read as attributes are reported (`{"Vector3": [x, y, z]}`).
use super::{Runtime, TaskTarget};
use crate::document::Value;
use crate::script::memory::Key;
use crate::script::{Repeat, ScriptArg, ScriptTask, ScriptValue, Timer};
use serde::Serialize;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;

/// The name a value gives a surface the project no longer has.
const SURFACE_GONE: &str = "superfície removida";

/// What one script keeps for one object (see [`Runtime::script_state`]).
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct ScriptState {
    /// The fields of `Module.state` by name, each a JSON value: booleans, numbers and texts as
    /// they are, vectors as `{"Vector3": [x, y, z]}` (`{"Vector2": [x, y]}` for a field a
    /// `param.vector2` declares), an object or surface as `{id, name}` (null when empty), and a
    /// table as a list when its keys are 1 to n, else as an object whose whole-number keys read
    /// `"[n]"`.
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub memory: Map<String, Json>,
    /// The timers it queued, the next to run first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub timers: Vec<ScriptTimer>,
}

impl ScriptState {
    fn is_empty(&self) -> bool {
        self.memory.is_empty() && self.timers.is_empty()
    }
}

/// A timer a script queued (`self:after`, `self:every`, `self:sequence`, `self:schedule`).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ScriptTimer {
    /// The number `self:cancel` takes.
    pub id: u64,
    /// The function of the module its next call runs.
    pub function: String,
    /// Seconds of game time until that call, rounded to 0.1 ms; 0 when it runs in this step.
    #[serde(rename = "in")]
    pub next_in: f64,
    /// The seconds between calls: `self:every`'s, or a sequence's (its calls still to come all
    /// wait the same).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub every: Option<f64>,
    /// A sequence or schedule: the calls still to come after the next.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calls_left: Option<usize>,
    /// The values the next call is passed after `self`, as memory reads them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<Json>,
}

impl Runtime {
    /// What each script of `owner` keeps in the running scene, by path: its memory and the
    /// timers it queued; scripts with neither are left out, so an object without scripts has
    /// an empty map. `name` names an object a value holds (the host knows the names of copies
    /// the game made and removed); a surface is named by the project. Computed when asked, from
    /// the game's state: nothing here is kept.
    pub fn script_state(
        &self,
        owner: &str,
        name: &dyn Fn(&str) -> String,
    ) -> BTreeMap<String, ScriptState> {
        let view = View {
            runtime: self,
            name,
        };
        let mut states: BTreeMap<String, ScriptState> = BTreeMap::new();
        for (path, memory) in self.script_memory.get(owner).into_iter().flatten() {
            let fields: Map<String, Json> = memory
                .fields()
                .iter()
                .map(|(field, value)| (field.to_string(), view.data(value)))
                .collect();
            states.entry(path.to_string()).or_default().memory = fields;
        }
        let mut timers: Vec<(f64, &str, ScriptTimer)> = self
            .ready
            .iter()
            .chain(&self.waiting)
            .filter(|task| task.owner == owner)
            .filter_map(|task| match &task.target {
                TaskTarget::Script(ScriptTask {
                    script,
                    function,
                    args,
                    timer: Some(timer),
                }) => Some((
                    task.due,
                    &**script,
                    view.timer(task.due, function, args, timer),
                )),
                _ => None,
            })
            .collect();
        timers.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.id.cmp(&b.2.id)));
        for (_, path, timer) in timers {
            states
                .entry(path.to_owned())
                .or_default()
                .timers
                .push(timer);
        }
        states.retain(|_, state| !state.is_empty());
        states
    }
}

/// Seconds rounded to 0.1 ms, as the reports write times.
fn seconds(value: f64) -> f64 {
    (value * 10_000.).round() / 10_000.
}

struct View<'a> {
    runtime: &'a Runtime,
    name: &'a dyn Fn(&str) -> String,
}

impl View<'_> {
    fn object(&self, id: Option<&str>) -> Json {
        id.map_or(Json::Null, |id| json!({"id": id, "name": (self.name)(id)}))
    }

    fn surface(&self, id: Option<&str>) -> Json {
        id.map_or(Json::Null, |id| {
            let name = self
                .runtime
                .project
                .surfaces
                .iter()
                .find(|surface| surface.id == id)
                .map_or(SURFACE_GONE, |surface| surface.name.as_str());
            json!({"id": id, "name": name})
        })
    }

    fn data(&self, value: &ScriptValue) -> Json {
        match value {
            ScriptValue::Bool(b) => json!(b),
            ScriptValue::Number(n) => json!(n),
            ScriptValue::Text(text) => json!(&**text),
            ScriptValue::Vector(v) => json!({"Vector3": v}),
            ScriptValue::Vector2(v) => json!({"Vector2": v}),
            ScriptValue::Object(id) => self.object(id.as_deref()),
            ScriptValue::Surface(id) => self.surface(id.as_deref()),
            ScriptValue::Table(entries) => {
                let list = entries
                    .iter()
                    .enumerate()
                    .all(|(i, (key, _))| *key == Key::Int(i as i64 + 1));
                if list {
                    Json::Array(entries.iter().map(|(_, value)| self.data(value)).collect())
                } else {
                    Json::Object(
                        entries
                            .iter()
                            .map(|(key, value)| {
                                let key = match key {
                                    Key::Int(i) => format!("[{i}]"),
                                    Key::Text(text) => text.to_string(),
                                };
                                (key, self.data(value))
                            })
                            .collect(),
                    )
                }
            }
        }
    }

    fn value(&self, value: &Value) -> Json {
        match value {
            Value::Number(n) => json!(n),
            Value::Text(text) => json!(text),
            Value::Bool(b) => json!(b),
            Value::Object(id) => self.object(id.as_deref()),
            Value::Surface(id) => self.surface(id.as_deref()),
            Value::Vector2(v) => json!({"Vector2": v}),
            Value::Vector3(v) => json!({"Vector3": v}),
        }
    }

    fn arg(&self, arg: &ScriptArg) -> Json {
        match arg {
            ScriptArg::Nil => Json::Null,
            ScriptArg::Value(value) => self.value(value),
            ScriptArg::Record(fields) => Json::Object(
                fields
                    .iter()
                    .map(|(field, value)| ((*field).to_owned(), self.value(value)))
                    .collect(),
            ),
            ScriptArg::Data(value) => self.data(value),
        }
    }

    fn timer(&self, due: f64, function: &str, args: &[ScriptArg], timer: &Timer) -> ScriptTimer {
        let (every, calls_left) = match &timer.then {
            Repeat::Once => (None, None),
            Repeat::Every(interval) => (Some(seconds(*interval)), None),
            // A sequence's interval while calls are still to come; a schedule's when they all
            // wait the same.
            Repeat::Steps { rest, every } => {
                let first = rest.front().map(|step| step.delay);
                let even = first.filter(|first| rest.iter().all(|step| step.delay == *first));
                let every = if rest.is_empty() {
                    None
                } else {
                    every.or(even)
                };
                (every.map(seconds), Some(rest.len()))
            }
        };
        ScriptTimer {
            id: timer.id,
            function: function.to_owned(),
            next_in: seconds((due - self.runtime.game_time()).max(0.)),
            every,
            calls_left,
            args: args.iter().map(|arg| self.arg(arg)).collect(),
        }
    }
}
