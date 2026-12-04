//! The `Runtime`'s side of scripts (see `crate::script`): the host, kept out of the state as a
//! cache and created only when a scene attaches a script; the callbacks events call and the
//! timers scripts ask for, which are tasks in the same queues as the graph's (in the state);
//! the scripts stopped on an object by a limit (per scene, in the state); and the errors told
//! once per run with how often they happened (in the run's state, since they decide which
//! lines the log gets).
use super::*;
use crate::character::{CharacterState, MovementEvent};
use crate::script::{
    Callback, Callbacks, Module, Repeat, ScriptArg, ScriptCall, ScriptError, ScriptHost,
    ScriptTask, Share, StackFrame, Timer, TimerStep, timers,
};
use std::borrow::Cow;
use std::collections::btree_map::Entry;
use std::rc::Rc;
use std::sync::LazyLock;

/// A script error a run told (see [`Runtime::script_error_counts`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptErrorCount {
    /// The object whose script it was; empty for a script that did not load.
    pub object: Id,
    /// The script file it points at; none for what the engine tells of the scripts as a whole
    /// (the step's work spent, a VM that does not start, two objects with one key).
    pub path: Option<String>,
    /// Its line, from 1; 0 when only the file is known.
    pub line: u32,
    /// The log line of the first one: the object, the file and line and the message.
    pub text: String,
    /// How many times it happened at that place.
    pub count: u64,
    /// Whether it stopped the script on the object (a limit went past).
    pub stopped: bool,
    /// The project's levels the first one went through, innermost first; empty for the kinds
    /// that have none (see [`ScriptError::stack`]).
    pub stack: Vec<StackFrame>,
    /// The text the first one came with before it was translated: Luau's, in English, or the
    /// refusal of an API function (see [`ScriptError::original`]).
    pub original: Option<String>,
}

/// What the first of a told error carried besides its line (see `RunState`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ErrorDetail {
    stack: Vec<StackFrame>,
    original: Option<String>,
}

impl ErrorDetail {
    /// Whether the stack goes through the script `path`.
    pub(super) fn goes_through(&self, path: &str) -> bool {
        self.stack.iter().any(|frame| frame.path == path)
    }
}

/// What tells a repeat of a script error on an object: the script line it happened at, and
/// whether it stopped the script, whatever values its message carries; the whole text for one
/// without a line (a script that did not load, a function the module lacks).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ErrorPlace {
    Line {
        path: String,
        line: u32,
        stops: bool,
    },
    Text(String),
}

impl ErrorPlace {
    /// Whether the place is in the script `path`.
    pub(super) fn is_in(&self, path: &str) -> bool {
        match self {
            Self::Line { path: p, .. } => p == path,
            Self::Text(text) => text.starts_with(&format!("{path}:")),
        }
    }

    fn of(error: &ScriptError) -> Self {
        match error.location() {
            Some(at) => Self::Line {
                path: at.path,
                line: at.line,
                stops: error.stops_script(),
            },
            None => Self::Text(error.to_string()),
        }
    }
}

/// `error` as a sentence: its text with a full stop unless it ends in one.
fn sentence(error: &ScriptError) -> String {
    if error.message.ends_with(['.', '?', '!']) {
        error.to_string()
    } else {
        format!("{error}.")
    }
}

/// The outputs of a script's task: none, shared.
pub(super) fn no_outputs() -> Arc<BTreeMap<(Id, String), Value>> {
    static NONE: LazyLock<Arc<BTreeMap<(Id, String), Value>>> = LazyLock::new(Arc::default);
    NONE.clone()
}

/// The callback `event` calls on the scripts of `owner`; none when it is not `owner`'s to hear.
fn callback_of(event: &RuntimeEvent, owner: &str) -> Option<Callback> {
    Some(match event {
        RuntimeEvent::SceneStart => Callback::Start,
        RuntimeEvent::FixedStep => Callback::Step,
        RuntimeEvent::Input(_) | RuntimeEvent::InputReleased(_) => Callback::Input,
        RuntimeEvent::Click(id) if id == owner => Callback::Click,
        RuntimeEvent::AreaEnter { area, .. } if area == owner => Callback::AreaEnter,
        RuntimeEvent::AreaExit { area, .. } if area == owner => Callback::AreaExit,
        RuntimeEvent::Animation { object, .. } if object == owner => Callback::Marker,
        RuntimeEvent::Movement(record) if record.object == owner => Callback::Character,
        RuntimeEvent::Pause(_) => Callback::Pause,
        _ => return None,
    })
}

/// What `event` passes its callback after `self`: an input action by its name in `project`, as
/// the person named it.
fn callback_args(event: &RuntimeEvent, time: f64, project: &Project) -> Vec<ScriptArg> {
    let text = |text: &str| ScriptArg::Value(Value::Text(text.to_owned()));
    let action = |id: &str| text(&crate::input_actions::label(project, id));
    match event {
        RuntimeEvent::FixedStep => vec![ScriptArg::Value(Value::Number(f64::from(FIXED_DT)))],
        RuntimeEvent::Input(id) => vec![action(id), text("pressed")],
        RuntimeEvent::InputReleased(id) => vec![action(id), text("released")],
        RuntimeEvent::AreaEnter { other, .. } | RuntimeEvent::AreaExit { other, .. } => {
            vec![ScriptArg::Value(Value::Object(Some(other.clone())))]
        }
        RuntimeEvent::Animation { marker, clip, .. } => vec![text(marker), text(clip)],
        RuntimeEvent::Movement(record) => vec![ScriptArg::Record(character_event(
            event,
            &record.event,
            &record.state,
            time,
        ))],
        RuntimeEvent::Pause(paused) => vec![ScriptArg::Value(Value::Bool(*paused))],
        _ => Vec::new(),
    }
}

/// The fields of `on_character`'s event (the `CharacterEvent` type): the kind, the values the
/// graph's Evento de personagem gives under its ports' names, which stay as synonyms, and the
/// names of `obj.character`'s properties. `support_point` and `support_normal` are always the
/// support's, zero in the air, as the properties read; in a "side" event the node's `point` and
/// `normal` are the contact's, and `contact_point` and `contact_normal` name them, present only
/// there. The node graph's values are left as they are: it is frozen.
fn character_event(
    event: &RuntimeEvent,
    movement: &MovementEvent,
    state: &CharacterState,
    time: f64,
) -> Vec<(&'static str, Value)> {
    let mut fields = vec![(
        "kind",
        Value::Text(movement_nodes::event_kind(movement).into()),
    )];
    let values = movement_nodes::event_values(event, time);
    let value = |key: &str| {
        values
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
            .expect("a field of the character event")
    };
    let state_value =
        |key: &str| movement_nodes::state_value(state, key).expect("a character state field");
    let mut aliases = vec![
        ("own_velocity", value("relative")),
        ("horizontal_velocity", value("horizontal")),
        ("support_point", state_value("point")),
        ("support_normal", state_value("normal")),
    ];
    if matches!(movement, MovementEvent::SideContact { .. }) {
        aliases.extend([
            ("contact_point", value("point")),
            ("contact_normal", value("normal")),
        ]);
    }
    fields.extend(values);
    fields.extend(aliases);
    fields
}

impl Runtime {
    /// Whether the host exists, creating it once a scene needs it. A VM that cannot start is
    /// told in the log, once.
    fn script_host_ready(&mut self) -> bool {
        if self.scripts.is_none() {
            match ScriptHost::new(self.script_sources.clone()) {
                Ok(host) => self.scripts = Some(host),
                Err(error) => {
                    self.tell_once(String::new(), ErrorPlace::Text(error.clone()), error, None);
                }
            }
        }
        self.scripts.is_some()
    }

    /// At a scene's start, before its start logic: the objects get their handles and each script
    /// they attach loads, in scene order. A script that does not load is told once and its
    /// objects run without it. A scene without scripts creates no VM. Within a step, the start
    /// logic of the scene spends that step's work; a new runtime's VM starts with all of it.
    pub(super) fn start_scripts(&mut self) {
        let paths = self.attached_scripts();
        if paths.is_empty() && self.scripts.is_none() {
            return;
        }
        if !self.script_host_ready() {
            return;
        }
        let host = self.scripts.as_ref().expect("script host");
        let collisions = host.begin_scene(self.scene().entities.iter().map(|e| e.id.as_str()));
        for (a, b) in collisions {
            let text = crate::script::collision(self, &a, &b);
            self.tell_once(String::new(), ErrorPlace::Text(text.clone()), text, None);
        }
        for path in paths {
            self.load_script(&path);
        }
    }

    /// The scripts the scene's objects attach, each once, in scene order.
    pub(super) fn attached_scripts(&self) -> Vec<String> {
        let mut paths: Vec<String> = Vec::new();
        for script in self.scene().entities.iter().flat_map(|e| &e.scripts) {
            if !paths.contains(&script.path) {
                paths.push(script.path.clone());
            }
        }
        paths
    }

    /// The module `path`, loading it unless it already was; none when it does not load or the
    /// VM is busy with a call. The first time a script reaches the runtime as one an object
    /// attaches, what it hears is registered, or why it did not load is told, whether or not a
    /// `require` loaded it before.
    fn load_script(&mut self, path: &str) -> Option<Rc<Module>> {
        let loaded = self.scripts.as_ref()?.load(path);
        if !self.script_callbacks.contains_key(path) {
            match &loaded {
                Ok(module) => self.register_script(module),
                Err(error) => {
                    self.script_callbacks.insert(path.to_owned(), None);
                    let text = format!(
                        "{} Os objetos com este script ficam sem ele.",
                        sentence(error)
                    );
                    self.tell_error_once(String::new(), error, text);
                }
            }
        }
        loaded.ok()
    }

    /// The callbacks of an attached script join what the scene hears; its functions named like
    /// callbacks that are none are told, and so is a `Module.attributes` that declares nothing
    /// attaching could create (the script runs all the same).
    fn register_script(&mut self, module: &Module) {
        let path = &*module.path;
        self.script_callbacks.insert(
            path.to_owned(),
            Some((module.path.clone(), module.callbacks)),
        );
        // What the scene hears may grow with it.
        self.event_operations.take();
        for (name, line, near) in &module.unknown {
            let error = crate::script::unknown_callback(path, name, *line, *near);
            self.tell_error_once(String::new(), &error, sentence(&error));
        }
        if let Err(message) = &module.attributes {
            let error = crate::script::undeclared_attributes(path, message);
            self.tell_error_once(String::new(), &error, sentence(&error));
        }
    }

    /// What the script `path` hears, loading it if the VM is free; none when it does not load.
    pub(super) fn script_heard(&mut self, path: &str) -> Option<(Arc<str>, Callbacks)> {
        if !self.script_callbacks.contains_key(path) {
            self.load_script(path);
        }
        self.script_callbacks.get(path).cloned().flatten()
    }

    /// Whether a limit stopped `path` on `owner`.
    pub(super) fn script_stopped(&self, owner: &str, path: &str) -> bool {
        !self.disabled_scripts.is_empty()
            && self
                .disabled_scripts
                .iter()
                .any(|(o, p)| o == owner && p == path)
    }

    /// The tasks `event` gives the scripts `entity` attaches (`scripts`, from the catalog), in
    /// their order, after its graph's.
    pub(super) fn script_event_tasks(
        &self,
        event: &RuntimeEvent,
        entity: &crate::document::Entity,
        scripts: &[(Arc<str>, Callbacks)],
        generated_activation: u64,
        found: &mut Vec<Task>,
    ) {
        let Some(callback) = callback_of(event, &entity.id) else {
            return;
        };
        let mut heard = None;
        for (script, callbacks) in scripts {
            if !callbacks.contains(callback) || self.script_stopped(&entity.id, script) {
                continue;
            }
            let ((other, activation, trajectory), args) = heard.get_or_insert_with(|| {
                (
                    self.event_context(event, &entity.id, generated_activation),
                    callback_args(event, self.game_time(), &self.project),
                )
            });
            found.push(Task {
                due: self.game_time(),
                owner: entity.id.clone(),
                target: TaskTarget::Script(ScriptTask {
                    script: script.clone(),
                    function: Cow::Borrowed(callback.name()),
                    args: args.clone(),
                    timer: None,
                }),
                context: Context {
                    owner: entity.id.clone(),
                    other: other.clone(),
                    activation: *activation,
                    outputs: no_outputs(),
                    hits: None,
                    trajectory: trajectory.clone(),
                },
            });
        }
    }

    /// The objects of a copy just made (`copied`, the copy's IDs) whose scripts hear on_start
    /// get it, in scene order, after what is already queued. A copy a script's call made waits
    /// for the call to end, which gives the VM back to load the copy's scripts.
    pub(super) fn start_copied_scripts(&mut self, copied: &HashSet<Id>) {
        if self.in_script_call {
            self.copies_to_start.push(copied.clone());
            return;
        }
        let attached: Vec<(Id, Vec<String>)> = self
            .scene()
            .entities
            .iter()
            .filter(|e| !e.scripts.is_empty() && copied.contains(&e.id))
            .map(|e| {
                (
                    e.id.clone(),
                    e.scripts.iter().map(|s| s.path.clone()).collect(),
                )
            })
            .collect();
        for (owner, paths) in attached {
            for path in paths {
                let Some((script, callbacks)) = self.script_heard(&path) else {
                    continue;
                };
                if !callbacks.contains(Callback::Start) || self.script_stopped(&owner, &path) {
                    continue;
                }
                self.ready.push_back(Task {
                    due: self.game_time(),
                    owner: owner.clone(),
                    target: TaskTarget::Script(ScriptTask {
                        script,
                        function: Cow::Borrowed(Callback::Start.name()),
                        args: Vec::new(),
                        timer: None,
                    }),
                    context: Context {
                        owner: owner.clone(),
                        other: Some(owner.clone()),
                        activation: 0,
                        outputs: no_outputs(),
                        hits: None,
                        trajectory: None,
                    },
                });
            }
        }
    }

    /// Runs a script's task from the queue; gives it back when the step's work for scripts ran
    /// out before it. A timer's next call is queued before this one runs, so that the call can
    /// cancel it.
    pub(super) fn run_script_task(&mut self, task: Task) -> Option<Task> {
        let Task {
            due,
            owner,
            target: TaskTarget::Script(script),
            context,
        } = task
        else {
            unreachable!("only a script's task reaches run_script_task");
        };
        if self.script_stopped(&owner, &script.script) {
            return None;
        }
        if self.scripts.as_ref().is_some_and(ScriptHost::step_spent) {
            let text = "Limite de trabalho dos scripts no passo atingido; demais tarefas retomam \
                        no próximo passo."
                .to_owned();
            self.tell_once(String::new(), ErrorPlace::Text(text.clone()), text, None);
            return Some(Task {
                due,
                owner,
                target: TaskTarget::Script(script),
                context,
            });
        }
        let ScriptTask {
            script: path,
            function,
            args,
            timer,
        } = script;
        // A timer whose function a reload took away falls, after telling it once.
        let vanished = timer.is_some()
            && self
                .load_script(&path)
                .is_some_and(|module| !module.functions.contains_key(&*function));
        if let Some(Timer {
            id,
            then,
            mut share,
        }) = timer.filter(|_| !vanished)
        {
            let next = match then {
                Repeat::Once => None,
                Repeat::Every(interval) => Some((
                    interval,
                    function.clone(),
                    args.clone(),
                    Repeat::Every(interval),
                )),
                Repeat::Steps { mut rest, every } => rest.pop_front().map(|step| {
                    // The next call holds the rest; this one's data leaves with it.
                    share.give_back(1, timers::text_of(&args));
                    (
                        step.delay,
                        Cow::Owned(step.function.to_string()),
                        step.args,
                        Repeat::Steps { rest, every },
                    )
                }),
            };
            if let Some((delay, function, args, then)) = next {
                let task = timer_task(
                    &owner,
                    path.clone(),
                    due + delay,
                    function,
                    args,
                    Timer { id, then, share },
                );
                self.waiting.push(task);
            }
        }
        let hits = context.hits.map(|hits| (owner.clone(), hits));
        self.call_script_with(&owner, &path, &function, &args, hits);
        None
    }

    /// Runs `function` of the script `path` that `owner` attaches, as
    /// `Module.function(self, ...args)`. An error stops only that call and is told once, with
    /// how often it happened; past a limit of work or memory the script also stops on `owner`.
    /// Provisional: the queue's tasks run through it, and tests call it directly.
    #[doc(hidden)]
    pub fn call_script(
        &mut self,
        owner: &str,
        path: &str,
        function: &str,
        args: &[Value],
    ) -> ScriptCall {
        if self.entity(owner).is_none() {
            return ScriptCall::Skipped;
        }
        let args: Vec<ScriptArg> = args.iter().cloned().map(ScriptArg::Value).collect();
        self.call_script_with(owner, path, function, &args, None)
    }

    /// `call_script` for an `owner` known to be in the scene; `hits`, the area and the hits of
    /// the area event the call answers.
    fn call_script_with(
        &mut self,
        owner: &str,
        path: &str,
        function: &str,
        args: &[ScriptArg],
        hits: Option<(Id, HitLease)>,
    ) -> ScriptCall {
        if self.stopped || self.script_stopped(owner, path) {
            return ScriptCall::Skipped;
        }
        if !self.script_host_ready() {
            return ScriptCall::Skipped;
        }
        let Some(module) = self.load_script(path) else {
            return ScriptCall::Skipped;
        };
        let host = self.scripts.take().expect("script host");
        let started = std::time::Instant::now();
        self.in_script_call = true;
        self.script_hits = hits;
        let call = host.call(self, owner, &module, function, args);
        self.in_script_call = false;
        self.script_hits = None;
        let spent = started.elapsed();
        let converted = host.take_converted();
        let scene = host.take_scene_change();
        self.scripts = Some(host);
        self.count_script_cost(&module.path, spent, converted);
        if let ScriptCall::Failed(error) = &call {
            self.report_script_error(owner, path, error);
        }
        // What the call left for its end: the copies' scripts start, then the scene it asked
        // for opens (dropping the tasks of this one, theirs included).
        for copied in std::mem::take(&mut self.copies_to_start) {
            self.start_copied_scripts(&copied);
        }
        // Defensive: scene.change already raises a script error for a scene the project lacks,
        // and the run's scenes are the project's, so a script does not normally get here.
        if let Some(scene) = scene
            && let Err(error) = self.change_scene_from_logic(&scene)
        {
            let line = format!("A troca de cena pedida por {path} falhou: {error}");
            self.log_from(LogLevel::Error, line, Some(owner), None);
        }
        call
    }

    fn report_script_error(&mut self, owner: &str, path: &str, error: &ScriptError) {
        let stops = error.stops_script();
        if stops {
            self.disabled_scripts
                .insert((owner.to_owned(), path.to_owned()));
            // Its tasks go; the graph and the object's other scripts go on.
            let its = |task: &Task| {
                task.owner == owner
                    && matches!(&task.target, TaskTarget::Script(s) if &*s.script == path)
            };
            self.ready.retain(|task| !its(task));
            self.waiting.retain(|task| !its(task));
        }
        let object = self
            .entity(owner)
            .map_or_else(|| "Objeto removido".to_owned(), |e| e.name.clone());
        let mut text = format!("{object} · {}", sentence(error));
        if stops {
            text.push_str(" Script interrompido neste objeto.");
        }
        self.tell_error_once(owner.to_owned(), error, text);
    }

    /// Queues a timer of the script `script` on `owner`: `first` after its delay of game time,
    /// then what `then` says. Its number, for `self:cancel`; with no `first`, a number for
    /// nothing. None when the queue has no room for it: the tasks queued and the calls still to
    /// come of sequences stay within [`MAX_TASKS`], and the text of the timers' data within
    /// [`timers::ROOM_TEXT`].
    pub(crate) fn add_script_timer(
        &mut self,
        owner: &str,
        script: &Arc<str>,
        first: Option<TimerStep>,
        then: Repeat,
    ) -> Option<u64> {
        let rest = match &then {
            Repeat::Steps { rest, .. } => Some(rest),
            Repeat::Once | Repeat::Every(_) => None,
        };
        let (calls, text) = rest.into_iter().flatten().fold(
            (
                0,
                first.as_ref().map_or(0, |step| timers::text_of(&step.args)),
            ),
            |(calls, text), step| (calls + 1, text + timers::text_of(&step.args)),
        );
        let queued = self.ready.len() + self.waiting.len() + self.timer_room.calls();
        if queued + usize::from(first.is_some()) + calls > MAX_TASKS
            || self.timer_room.text() + text > timers::ROOM_TEXT
        {
            return None;
        }
        self.run.timers += 1;
        let id = self.run.timers;
        if let Some(TimerStep {
            delay,
            function,
            args,
        }) = first
        {
            let due = self.game_time() + delay;
            let share = Share::new(&self.timer_room, calls, text);
            let task = timer_task(
                owner,
                script.clone(),
                due,
                Cow::Owned(function.to_string()),
                args,
                Timer { id, then, share },
            );
            self.waiting.push(task);
        }
        Some(id)
    }

    /// Drops what is left of the timer `id` on `owner`, whichever of its scripts asked for it
    /// (the numbers are the run's); whether any of it was still to come.
    pub(crate) fn cancel_script_timer(&mut self, owner: &str, id: u64) -> bool {
        let its = |task: &Task| {
            task.owner == owner
                && matches!(&task.target, TaskTarget::Script(s)
                    if s.timer.as_ref().is_some_and(|t| t.id == id))
        };
        let before = self.ready.len() + self.waiting.len();
        self.ready.retain(|task| !its(task));
        self.waiting.retain(|task| !its(task));
        self.ready.len() + self.waiting.len() != before
    }

    /// Logs `text` the first time `owner` gets an error at `place` in the run and counts every
    /// time.
    pub(super) fn tell_once(
        &mut self,
        owner: Id,
        place: ErrorPlace,
        text: String,
        script: Option<ScriptLocation>,
    ) {
        match self.run.script_errors.entry((owner, place)) {
            Entry::Occupied(mut told) => told.get_mut().1 += 1,
            Entry::Vacant(new) => {
                let owner = new.key().0.clone();
                new.insert((text.clone(), 1));
                let object = Some(owner.as_str()).filter(|id| !id.is_empty());
                self.log_from(LogLevel::Error, text, object, script);
            }
        }
    }

    /// [`tell_once`](Self::tell_once) for `error`, told as `text`, keeping out of the state the
    /// stack and Luau's text of the first one at its place: the first in the run, or the first
    /// since a reload renewed a script its stack went through (see `reload_scripts`).
    fn tell_error_once(&mut self, owner: Id, error: &ScriptError, text: String) {
        let place = ErrorPlace::of(error);
        if !error.stack.is_empty() || error.original.is_some() {
            self.run
                .script_error_details
                .entry((owner.clone(), place.clone()))
                .or_insert_with(|| ErrorDetail {
                    stack: error.stack.clone(),
                    original: error.original.clone(),
                });
        }
        self.tell_once(owner, place, text, error.location());
    }

    /// The script errors told in the run: the object (empty for a script that did not load),
    /// the line the log has of the first one at that place and how many times it happened.
    pub fn script_errors(&self) -> impl Iterator<Item = (&str, &str, u64)> {
        self.run
            .script_errors
            .iter()
            .map(|((owner, _), (text, count))| (owner.as_str(), text.as_str(), *count))
    }

    /// The script errors told in the run, as reports list them: each place an object got one,
    /// in the order of the object and the place, with the file and line, the log line of the
    /// first one and how many times it happened. The errors of a copy made during the run go
    /// with it, and those of a script whose new text reloaded are gone. The editor's Console
    /// and Properties read where each error happened here too.
    pub fn script_error_counts(&self) -> Vec<ScriptErrorCount> {
        self.run
            .script_errors
            .iter()
            .map(|((owner, place), (text, count))| {
                let (path, line, stopped) = match place {
                    ErrorPlace::Line { path, line, stops } => (Some(path.clone()), *line, *stops),
                    ErrorPlace::Text(told) => match crate::script::place_at_start(told) {
                        Some((path, line)) => (Some(path), line, false),
                        None => (None, 0, false),
                    },
                };
                let detail = self
                    .run
                    .script_error_details
                    .get(&(owner.clone(), place.clone()))
                    .cloned()
                    .unwrap_or_default();
                ScriptErrorCount {
                    object: owner.clone(),
                    path,
                    line,
                    text: text.clone(),
                    count: *count,
                    stopped,
                    stack: detail.stack,
                    original: detail.original,
                }
            })
            .collect()
    }

    /// Whether the run has a Luau VM: only once a scene attached a script.
    #[doc(hidden)]
    pub fn has_script_host(&self) -> bool {
        self.scripts.is_some()
    }

    /// The scripts stopped on an object by a limit, as (object, script).
    pub fn disabled_scripts(&self) -> impl Iterator<Item = (&str, &str)> {
        self.disabled_scripts
            .iter()
            .map(|(owner, path)| (owner.as_str(), path.as_str()))
    }

    /// The script timers still to come, as (object, script, number), in queue order.
    #[doc(hidden)]
    pub fn script_timers(&self) -> Vec<(&str, &str, u64)> {
        self.ready
            .iter()
            .chain(&self.waiting)
            .filter_map(|task| match &task.target {
                TaskTarget::Script(ScriptTask {
                    script,
                    timer: Some(timer),
                    ..
                }) => Some((task.owner.as_str(), &**script, timer.id)),
                _ => None,
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn script_host(&self) -> Option<&ScriptHost> {
        self.scripts.as_ref()
    }

    /// A VM made anew loads the attached scripts anew, and what they hear with them.
    #[cfg(test)]
    pub(crate) fn replace_script_host(&mut self, host: ScriptHost) {
        self.scripts = Some(host);
        self.script_callbacks.clear();
        self.event_operations.take();
        for path in self.attached_scripts() {
            self.load_script(&path);
        }
    }

    /// What the queued timers hold beyond their tasks: (calls, bytes of text).
    #[cfg(test)]
    pub(crate) fn timer_room(&self) -> (usize, usize) {
        (self.timer_room.calls(), self.timer_room.text())
    }
}

/// A timer's task: no event's context, so no trajectory or activation holds it back.
fn timer_task(
    owner: &str,
    script: Arc<str>,
    due: f64,
    function: Cow<'static, str>,
    args: Vec<ScriptArg>,
    timer: Timer,
) -> Task {
    Task {
        due,
        owner: owner.to_owned(),
        target: TaskTarget::Script(ScriptTask {
            script,
            function,
            args,
            timer: Some(timer),
        }),
        context: Context {
            owner: owner.to_owned(),
            other: None,
            activation: 0,
            outputs: no_outputs(),
            hits: None,
            trajectory: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::MovementRecord;
    use crate::script::registry::{TYPES, TypeDef};
    use std::collections::BTreeSet;

    /// The fields `CharacterEvent` declares, with whether each is optional.
    fn declared() -> Vec<(&'static str, bool)> {
        let ty = TYPES
            .iter()
            .find(|ty| ty.name == "CharacterEvent")
            .expect("the CharacterEvent type");
        let TypeDef::Table(fields) = ty.def else {
            panic!("CharacterEvent is a table of fields");
        };
        fields
            .iter()
            .map(|f| (f.name, f.ty.ends_with('?')))
            .collect()
    }

    /// The keys `on_character` gets for `movement`, in order.
    fn keys(movement: MovementEvent) -> Vec<&'static str> {
        let record = MovementRecord {
            object: "personagem".into(),
            event: movement,
            state: Arc::new(CharacterState::new(Vec3::ZERO, 0.)),
        };
        let event = RuntimeEvent::Movement(record.clone());
        character_event(&event, &record.event, &record.state, 0.)
            .into_iter()
            .map(|(key, _)| key)
            .collect()
    }

    /// The type luau-lsp reads (closed: a name it lacks is an error in `--!strict`) and the
    /// table the runtime builds name the same fields, without luau-lsp in the test.
    #[test]
    fn the_character_event_type_names_the_fields_the_runtime_gives() {
        let declared = declared();
        let names: BTreeSet<&str> = declared.iter().map(|(name, _)| *name).collect();
        assert_eq!(names.len(), declared.len(), "a field declared twice");
        let side = keys(MovementEvent::SideContact {
            object: "parede".into(),
            point: Vec3::X,
            normal: Vec3::X,
        });
        let side_set: BTreeSet<&str> = side.iter().copied().collect();
        assert_eq!(side_set.len(), side.len(), "a key given twice: {side:?}");
        assert_eq!(side_set, names);
        // In another event only contact_point and contact_normal are left out, and they are
        // typed optional (other optional fields are keys whose value may be nil).
        let landed = keys(MovementEvent::Landed { impact_speed: 1. });
        let landed_set: BTreeSet<&str> = landed.iter().copied().collect();
        assert_eq!(
            landed_set.len(),
            landed.len(),
            "a key given twice: {landed:?}"
        );
        let absent: BTreeSet<&str> = names.difference(&landed_set).copied().collect();
        assert_eq!(absent, BTreeSet::from(["contact_normal", "contact_point"]));
        for (name, optional) in &declared {
            assert!(
                !absent.contains(name) || *optional,
                "{name} is absent but not optional"
            );
        }
        assert!(landed_set.is_subset(&names));
    }
}
