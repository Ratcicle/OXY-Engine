//! The console as agents read it (oxy_console): editor, agent, game and logic lines, each with a
//! number that grows while the editor stays open, so an agent asks only for what came after its
//! last read. Numbering starts over when the editor is reopened: `session` names each run, and
//! a `since` past the last line reads from the start again (`reset`). Lines are copied from the
//! console and from the play test once per frame, so the game's lines remain after the test
//! stops. A script error the test repeats is one line whose count, stack and untranslated text
//! are kept current in place while that test runs, so it never takes a new number. The Console
//! panel itself is unchanged.
use super::*;
use oxy_core::query::{ConsoleOrigin, ConsoleQuery};
use oxy_core::runtime::{LogLevel, LogLine, ScriptErrorCount, ScriptLocation};
use oxy_core::script::StackFrame;
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet, VecDeque};

/// Editor, agent and game lines kept.
const KEPT: usize = 1000;
/// Logic lines, kept apart: logic that runs every step would otherwise push the rest out.
const LOGIC_KEPT: usize = 300;

/// The object a game or logic line comes from, with the node that logged it or the
/// operation that ran.
struct Source {
    object: Id,
    name: String,
    node: Option<Id>,
    operation: Option<String>,
}

/// How often a script error happened so far, as its test counts it, and what the test keeps of
/// its first occurrence besides the line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Told {
    count: u64,
    /// Whether it stopped the script on its object (a limit went past).
    stopped: bool,
    /// The project's levels it went through, innermost first (see
    /// [`ScriptErrorCount::stack`]); empty until the test's count is read, and for the kinds
    /// that have none.
    stack: Vec<StackFrame>,
    /// Its text before translation, when the line does not already hold it (see
    /// [`oxy_core::headless::ScriptErrorReport::original`]).
    original: Option<String>,
}

struct Line {
    seq: u64,
    origin: ConsoleOrigin,
    text: String,
    /// A game line's level; an editor or agent message that also became a notice is a warning.
    level: LogLevel,
    /// The game time of a game or logic line.
    time: Option<f64>,
    /// A game error's count, which the test that told it keeps current.
    told: Option<Told>,
    source: Option<Source>,
    /// The script line a game line came from, or that an editor or agent line names.
    script: Option<ScriptLocation>,
}

impl Line {
    fn new(origin: ConsoleOrigin, text: String) -> Self {
        Self {
            seq: 0,
            origin,
            text,
            level: LogLevel::Log,
            time: None,
            told: None,
            source: None,
            script: None,
        }
    }
}

pub(crate) struct ConsoleFeed {
    lines: VecDeque<Line>,
    logic: VecDeque<Line>,
    last_seq: u64,
    /// Names this run of the editor: `seq` restarts from 1 in another.
    session: Id,
    /// What was already copied, counted as each source counts it: console messages (see
    /// [`ConsoleLog::written`]), and the play test's logs and node traces.
    editor_seen: u64,
    game_seen: u64,
    logic_seen: u64,
    /// The current test's errors by the text its log has of each: the object whose script it
    /// was (empty when none) and the number of its latest line, whose count follows the test's.
    told: HashMap<String, Vec<(Id, u64)>>,
}

impl Default for ConsoleFeed {
    fn default() -> Self {
        Self {
            lines: VecDeque::new(),
            logic: VecDeque::new(),
            last_seq: 0,
            session: new_id(),
            editor_seen: 0,
            game_seen: 0,
            logic_seen: 0,
            told: HashMap::new(),
        }
    }
}

/// Of `kept`, the last lines of the `written` a source ever wrote, those after the first
/// `seen`. Lines the source dropped or cleared before they were copied are not there to copy.
fn unseen<T>(kept: &[T], written: u64, seen: u64) -> &[T] {
    let first = written.saturating_sub(kept.len() as u64);
    &kept[(seen.clamp(first, written) - first) as usize..]
}

/// Game time rounded to 0.1 ms, as oxy_simulate reports it.
fn rounded(time: f64) -> f64 {
    (time * 10_000.).round() / 10_000.
}

impl ConsoleFeed {
    /// Numbers `line` as the next and keeps it; answers its number.
    fn push(&mut self, mut line: Line) -> u64 {
        self.last_seq += 1;
        line.seq = self.last_seq;
        let (list, kept) = if line.origin == ConsoleOrigin::Logica {
            (&mut self.logic, LOGIC_KEPT)
        } else {
            (&mut self.lines, KEPT)
        };
        list.push_back(line);
        while list.len() > kept {
            list.pop_front();
        }
        self.last_seq
    }
    /// A new play test: its logs and traces count from zero, and the last test's errors keep
    /// the counts they had.
    pub(crate) fn new_test(&mut self) {
        self.game_seen = 0;
        self.logic_seen = 0;
        self.told.clear();
    }
    /// The console was cleared: agents no longer read its lines either. Numbers keep growing.
    pub(crate) fn clear(&mut self) {
        self.lines.clear();
        self.logic.clear();
    }
    /// Copies the console messages written since the last copy. Those that also became notices
    /// (`warnings`) read as warnings, as in the Console.
    fn copy_console(&mut self, console: &ConsoleLog, warnings: &HashSet<&str>) {
        let written = console.written();
        for message in unseen(&console.messages, written, self.editor_seen) {
            let (origin, text) = match message.strip_prefix(agent::AGENT_PREFIX) {
                Some(text) => (ConsoleOrigin::Agente, text),
                None => (ConsoleOrigin::Editor, message.as_str()),
            };
            let mut line = Line::new(origin, text.to_owned());
            if warnings.contains(message.as_str()) {
                line.level = LogLevel::Warn;
            }
            // The script line a message names, as a reload that failed names it.
            line.script = oxy_core::script::location_in(message);
            self.push(line);
        }
        self.editor_seen = written;
    }
    /// Copies the play test's logs and the logic actions it ran since the last copy, and the
    /// current counts of its errors.
    fn copy_test(&mut self, rt: &Runtime) {
        // An object gone from the scene is named by the last trace that ran on it; its ID is
        // never shown.
        let name = |id: &str| {
            rt.scene()
                .entity(id)
                .map(|e| e.name.clone())
                .or_else(|| {
                    rt.traces
                        .iter()
                        .rev()
                        .find(|t| t.object == id)
                        .map(|t| t.name.clone())
                })
                .unwrap_or_else(|| "objeto removido".to_owned())
        };
        let written = rt.logs_written();
        for line in unseen(&rt.logs, written, self.game_seen) {
            self.copy_log(line, name);
        }
        self.game_seen = written;
        self.count_errors(&rt.script_error_counts());
        let written = rt.traces_written();
        let new = unseen(&rt.traces, written, self.logic_seen);
        if !new.is_empty() {
            let operations = oxy_core::graph::registry();
            for trace in new {
                let label = operations
                    .iter()
                    .find(|op| op.id == trace.operation)
                    .map_or("Ação não reconhecida", |op| op.label);
                // The name when the node ran: a copy may be gone already.
                let object = trace.name.clone();
                // As the Console writes them.
                let mut line = Line::new(
                    ConsoleOrigin::Logica,
                    format!("{:.3} s · {object} · {label}", trace.time),
                );
                line.time = Some(trace.time);
                line.source = Some(Source {
                    object: trace.object.clone(),
                    name: object,
                    node: Some(trace.node.clone()),
                    operation: Some(trace.operation.clone()),
                });
                self.push(line);
            }
        }
        self.logic_seen = written;
    }
    /// A play test's log line, with its level, time, object and the script line it came from.
    /// "[object / node] message" from debug.message, or a node's error: the IDs go to their own
    /// fields. An error starts counted once, until the test's count is read.
    fn copy_log(&mut self, log: &LogLine, name: impl Fn(&str) -> String) {
        let mut line = Line::new(ConsoleOrigin::Jogo, log.text.clone());
        line.level = log.level;
        line.time = Some(log.time);
        line.script = log.script.clone();
        // The object's name as it was when the line was written.
        let object = log.object.as_ref().map(|o| (o.id.clone(), o.name.clone()));
        line.source = match oxy_core::headless::node_line(&log.text) {
            Some((id, node, message)) => {
                line.text = message.to_owned();
                let (object, name) = object.unwrap_or_else(|| (id.to_owned(), name(id)));
                Some(Source {
                    object,
                    name,
                    node: Some(node.to_owned()),
                    operation: None,
                })
            }
            None => object.map(|(object, name)| Source {
                object,
                name,
                node: None,
                operation: None,
            }),
        };
        if log.level != LogLevel::Error {
            self.push(line);
            return;
        }
        line.told = Some(Told {
            count: 1,
            ..Told::default()
        });
        let owner = log
            .object
            .as_ref()
            .map(|o| o.id.clone())
            .unwrap_or_default();
        let seq = self.push(line);
        let lines = self.told.entry(log.text.clone()).or_default();
        lines.retain(|(id, _)| *id != owner);
        lines.push((owner, seq));
    }
    /// Gives the latest line of each of the test's `errors` its current count, stack and
    /// untranslated text: they are read here, at each copy and before each answer, so a line
    /// copied before the count grew has them too. A line whose error the test forgot (its
    /// script reloaded, its object went) keeps the last ones; a stack the test drops on a
    /// reload stays on the line until the error happens again with the new text.
    fn count_errors(&mut self, errors: &[ScriptErrorCount]) {
        for error in errors {
            let Some(lines) = self.told.get(&error.text) else {
                continue;
            };
            // By its object; one whose object the log could not name is told with none.
            let Some(&(_, seq)) = lines
                .iter()
                .find(|(id, _)| *id == error.object)
                .or_else(|| lines.iter().find(|(id, _)| id.is_empty()))
            else {
                continue;
            };
            let Ok(at) = self.lines.binary_search_by_key(&seq, |line| line.seq) else {
                continue;
            };
            if let Some(told) = &mut self.lines[at].told {
                told.count = told.count.max(error.count);
                told.stopped |= error.stopped;
                if !error.stack.is_empty() {
                    told.stack.clone_from(&error.stack);
                }
                if let Some(original) = &error.original
                    && !error.text.contains(original.as_str())
                {
                    told.original = Some(original.clone());
                }
            }
        }
    }
    /// The lines `query` asks for, oldest first, with `last_seq` for the next read, `session`,
    /// and `omitted` when the limit left older ones out.
    fn answer(&self, query: &ConsoleQuery) -> Json {
        // A since past the last line was read from an editor since closed, whose numbers went
        // further: the read starts from the oldest line kept instead of answering nothing.
        let since = query.since.filter(|since| *since <= self.last_seq);
        let reset = since != query.since;
        let query = ConsoleQuery {
            since,
            ..query.clone()
        };
        let mut wanted: Vec<&Line> = self
            .lines
            .iter()
            .chain(&self.logic)
            .filter(|line| {
                let script = line.script.as_ref().map(|s| s.path.as_str());
                query.wants(line.seq, line.origin, line.level, script)
            })
            .collect();
        wanted.sort_by_key(|line| line.seq);
        let omitted = wanted.len().saturating_sub(query.limit);
        let lines: Vec<Json> = wanted[omitted..]
            .iter()
            .map(|line| {
                let mut entry = json!({"seq": line.seq, "origin": line.origin, "text": line.text});
                if line.level != LogLevel::Log {
                    entry["level"] = json!(line.level);
                }
                if let Some(time) = line.time {
                    entry["time"] = json!(rounded(time));
                }
                if let Some(told) = &line.told {
                    entry["count"] = json!(told.count);
                    if told.stopped {
                        entry["stopped"] = json!(true);
                    }
                    if !told.stack.is_empty() {
                        entry["traceback"] = json!(told.stack);
                    }
                    if let Some(original) = &told.original {
                        entry["original"] = json!(original);
                    }
                }
                if let Some(source) = &line.source {
                    entry["object"] = json!({"id": source.object, "name": source.name});
                    if let Some(node) = &source.node {
                        entry["node"] = json!(node);
                    }
                    if let Some(operation) = &source.operation {
                        entry["operation"] = json!(operation);
                    }
                }
                if let Some(script) = &line.script {
                    entry["script"] = json!(script);
                }
                entry
            })
            .collect();
        let mut answer =
            json!({"lines": lines, "last_seq": self.last_seq, "session": self.session});
        if omitted > 0 {
            answer["omitted"] = json!(omitted);
        }
        if reset {
            answer["reset"] = json!(true);
        }
        answer
    }
}

impl Editor {
    /// Copies the console messages and the play test's logs and logic actions that arrived
    /// since the last copy, with the test's current error counts. Called every frame, before a
    /// test stops and when an agent reads.
    pub(crate) fn sync_console_feed(&mut self) {
        let warnings: HashSet<&str> = self.notices.texts().collect();
        self.console_feed.copy_console(&self.console, &warnings);
        if let Some(rt) = &self.play.runtime {
            self.console_feed.copy_test(rt);
        }
    }
    /// The console lines an agent asks for (oxy_console).
    pub(crate) fn console_answer(&mut self, params: &Json) -> Result<Json, String> {
        let query = ConsoleQuery::parse(params)?;
        self.sync_console_feed();
        Ok(self.console_feed.answer(&query))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::qa;
    use oxy_core::runtime::{FIXED_DT, InputFrame, LogObject};
    use oxy_core::script::{ScriptRef, ScriptSources};

    fn feed(lines: &[(ConsoleOrigin, &str)]) -> ConsoleFeed {
        let mut feed = ConsoleFeed::default();
        for (origin, text) in lines {
            feed.push(Line::new(*origin, (*text).into()));
        }
        feed
    }

    fn texts(feed: &ConsoleFeed, origin: ConsoleOrigin) -> Vec<&str> {
        let mut lines: Vec<&Line> = feed
            .lines
            .iter()
            .chain(&feed.logic)
            .filter(|line| line.origin == origin)
            .collect();
        lines.sort_by_key(|line| line.seq);
        lines.iter().map(|line| line.text.as_str()).collect()
    }

    /// A play test whose object "Falante" prints "Passo" every step.
    fn chatty_test() -> Runtime {
        let mut project = editing::blank_project("Console", SceneKind::TwoD).unwrap();
        let mut speaker = Entity::new("Falante", None);
        qa::on(&mut speaker, "on_step", "print('Passo')");
        project.scenes[0].entities.push(speaker);
        qa::runtime(&project)
    }
    /// `chatty_test` by nodes: two logic actions and one log line a step.
    fn chatty_nodes() -> Runtime {
        let mut project = editing::blank_project("Console", SceneKind::TwoD).unwrap();
        let scene = project.start_scene.clone();
        oxy_core::command::apply(
            &mut project,
            &scene,
            &oxy_core::command::parse(&json!([
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Falante"},
                {"op": "add_node", "entity": "$0", "operation": "event.step"},
                {"op": "add_node", "entity": "$0", "operation": "debug.message",
                 "params": {"message": {"Text": "Passo"}}},
                {"op": "connect", "entity": "$0", "from_node": "$1", "from_port": "exec",
                 "to_node": "$2", "to_port": "exec"},
            ]))
            .unwrap(),
        )
        .unwrap();
        Runtime::new(&project, &scene).unwrap()
    }

    const DOOR: &str = "scripts/porta.luau";
    const STUCK: &str = "scripts/trava.luau";
    /// Prints when it starts, then fails at line 6 every step.
    const FAILING_DOOR: &str = "local Porta = {}\nfunction Porta.on_start(self)\n    \
        print(\"pronta\")\nend\nfunction Porta.on_step(self)\n    self.attr.Nada = 1\nend\n\
        return Porta\n";
    /// Keeps a table past the memory's limit on its first step, which stops it.
    const STUCK_SCRIPT: &str = "local M = {}\nM.state = { items = {} }\n\
        function M.on_step(self)\n    local t = {} for i = 1, 1025 do t[i] = i end \
        self.state.items = t\nend\nreturn M\n";

    /// A test of the objects Porta, running `door`, and Trava, running the stuck script.
    fn scripted_test(door: &str) -> Runtime {
        let mut project = Project::new("Console");
        for (name, path) in [("Porta", DOOR), ("Trava", STUCK)] {
            let mut entity = Entity::new(name, None);
            entity.scripts = vec![ScriptRef::new(path)];
            project.scenes[0].entities.push(entity);
        }
        let options = RuntimeOptions {
            scripts: std::sync::Arc::new(ScriptSources::from_texts([
                (DOOR, door),
                (STUCK, STUCK_SCRIPT),
            ])),
            ..Default::default()
        };
        Runtime::with_options(&project, &project.start_scene, options).unwrap()
    }

    #[test]
    fn reads_take_the_lines_after_since_of_an_origin_up_to_the_limit() {
        use ConsoleOrigin::*;
        let feed = feed(&[
            (Editor, "Projeto aberto"),
            (Agente, "Criar objeto"),
            (Jogo, "Olá"),
            (Logica, "0.000 s · Porta · Mensagem"),
            (Jogo, "Tchau"),
        ]);
        let read = |args: Json| feed.answer(&ConsoleQuery::parse(&args).unwrap());
        let all = read(json!({}));
        assert_eq!(all["last_seq"], 5);
        assert_eq!(all["lines"].as_array().unwrap().len(), 5);
        assert_eq!(all["lines"][3]["origin"], "logica", "merged in seq order");
        assert!(all.get("omitted").is_none());
        let game = read(json!({"origin": "jogo", "since": 3}));
        assert_eq!(
            game["lines"],
            json!([{"seq": 5, "origin": "jogo", "text": "Tchau"}])
        );
        let last = read(json!({"origin": ["agente", "jogo"], "limit": 1}));
        assert_eq!(last["lines"][0]["text"], "Tchau");
        assert_eq!(last["omitted"], 2);
        assert!(ConsoleQuery::parse(&json!({"origin": "lógica"})).is_err());
        assert!(ConsoleQuery::parse(&json!({"since": -1})).is_err());
    }

    #[test]
    fn a_since_from_an_editor_since_closed_reads_from_the_start_and_says_so() {
        use ConsoleOrigin::*;
        // The editor was reopened: numbering started over, and the agent kept 120.
        let feed = feed(&[(Editor, "Projeto aberto"), (Jogo, "Apertei J")]);
        let read = |args: Json| feed.answer(&ConsoleQuery::parse(&args).unwrap());
        let stale = read(json!({"since": 120, "origin": "jogo"}));
        assert_eq!(stale["reset"], true);
        assert_eq!(
            stale["lines"],
            json!([{"seq": 2, "origin": "jogo", "text": "Apertei J"}])
        );
        assert_eq!(stale["last_seq"], 2);
        // A current since reads as before: nothing new, no reset.
        let current = read(json!({"since": 2}));
        assert_eq!(current["lines"], json!([]));
        assert!(current.get("reset").is_none());
        // Each run of the editor has its own session, the same on every read.
        assert!(stale["session"].as_str().is_some_and(|s| !s.is_empty()));
        assert_eq!(stale["session"], current["session"]);
        assert_ne!(
            read(json!({}))["session"],
            ConsoleFeed::default().answer(&ConsoleQuery::parse(&json!({})).unwrap())["session"]
        );
    }

    #[test]
    fn logic_lines_cannot_push_the_others_out_and_clearing_keeps_numbering() {
        let mut feed = feed(&[(ConsoleOrigin::Jogo, "Olá")]);
        for step in 0..LOGIC_KEPT + 50 {
            let mut line = Line::new(ConsoleOrigin::Logica, format!("passo {step}"));
            line.source = Some(Source {
                object: "porta".into(),
                name: "Porta".into(),
                node: Some("no".into()),
                operation: Some("event.step".into()),
            });
            feed.push(line);
        }
        let all = feed.answer(&ConsoleQuery::parse(&json!({"limit": 10_000})).unwrap());
        let lines = all["lines"].as_array().unwrap();
        assert_eq!(lines.len(), 1 + LOGIC_KEPT);
        assert_eq!(lines[0]["text"], "Olá");
        assert_eq!(lines[1]["object"], json!({"id": "porta", "name": "Porta"}));
        assert_eq!(lines[1]["operation"], "event.step");
        assert_eq!(lines[1]["node"], "no");
        feed.clear();
        let mut warning = Line::new(ConsoleOrigin::Editor, "Depois".into());
        warning.level = LogLevel::Warn;
        feed.push(warning);
        let after = feed.answer(&ConsoleQuery::parse(&json!({})).unwrap());
        assert_eq!(
            after["lines"],
            json!([{"seq": LOGIC_KEPT as u64 + 52, "origin": "editor", "text": "Depois",
                    "level": "warn"}])
        );
    }

    #[test]
    fn console_messages_are_copied_once_past_the_consoles_trims_and_clears() {
        let mut feed = ConsoleFeed::default();
        let mut console = ConsoleLog {
            messages: Vec::new(),
            dropped: 0,
        };
        let warned = format!("{}Erro do agente", agent::AGENT_PREFIX);
        let warnings = HashSet::from([warned.as_str()]);
        // Copied every frame, as the editor does, past the console's 600 kept.
        for n in 0..700 {
            console.push(format!("Mensagem {n}"));
            feed.copy_console(&console, &warnings);
        }
        let expected: Vec<String> = (0..700).map(|n| format!("Mensagem {n}")).collect();
        assert_eq!(texts(&feed, ConsoleOrigin::Editor), expected);
        // Many at once, across three trims: each copied once, in order.
        for n in 700..1000 {
            console.push(format!("Mensagem {n}"));
        }
        assert_eq!(console.dropped, 400);
        feed.copy_console(&console, &warnings);
        let expected: Vec<String> = (0..1000).map(|n| format!("Mensagem {n}")).collect();
        assert_eq!(texts(&feed, ConsoleOrigin::Editor), expected);
        assert_eq!(feed.last_seq, 1000, "no message copied twice");
        // A cleared console: only what comes after is copied, an agent's line by its origin.
        console.clear();
        feed.clear();
        console.push(warned.clone());
        console.push("Depois".into());
        feed.copy_console(&console, &warnings);
        feed.copy_console(&console, &warnings);
        let after = feed.answer(&ConsoleQuery::parse(&json!({})).unwrap());
        assert_eq!(
            after["lines"],
            json!([
                {"seq": 1001, "origin": "agente", "text": "Erro do agente", "level": "warn"},
                {"seq": 1002, "origin": "editor", "text": "Depois"},
            ])
        );
        // The level filter takes an editor's or agent's warning too.
        let problems = feed.answer(&ConsoleQuery::parse(&json!({"level": "warn"})).unwrap());
        assert_eq!(problems["lines"].as_array().unwrap().len(), 1);
        assert_eq!(problems["lines"][0]["seq"], 1001);
    }

    #[test]
    fn editor_and_agent_lines_name_the_script_line_they_point_at() {
        let mut feed = ConsoleFeed::default();
        let mut console = ConsoleLog {
            messages: Vec::new(),
            dropped: 0,
        };
        console.push(
            "Script não recarregado: Pista/porta.luau:12: erro de sintaxe. O teste segue com a \
             versão anterior."
                .into(),
        );
        console.push(format!(
            "{}Comando 0 (attach_script, o 1º do lote): Pista/porta.luau:3: audio.play: …",
            agent::AGENT_PREFIX
        ));
        console.push("Script recarregado: Pista/porta.luau (1 objeto)".into());
        feed.copy_console(&console, &HashSet::new());
        let read = feed.answer(&ConsoleQuery::parse(&json!({})).unwrap());
        let lines = read["lines"].as_array().unwrap();
        assert_eq!(
            lines[0]["script"],
            json!({"path": "Pista/porta.luau", "line": 12})
        );
        assert_eq!(lines[1]["origin"], "agente");
        assert_eq!(
            lines[1]["script"],
            json!({"path": "Pista/porta.luau", "line": 3})
        );
        assert!(lines[2].get("script").is_none(), "no line to open");
        // The script filter takes the lines that name the file, in any case.
        let door =
            feed.answer(&ConsoleQuery::parse(&json!({"script": "pista/PORTA.luau"})).unwrap());
        let seqs: Vec<&Json> = door["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|line| &line["seq"])
            .collect();
        assert_eq!(seqs, [1, 2]);
    }

    #[test]
    fn a_play_test_is_copied_once_past_the_runtimes_drains_clears_and_restarts() {
        let feed = copied_once(chatty_test, "Falante · Passo");
        assert!(feed.logic.is_empty(), "scripts have no logic lines");
        // Past the nodes' 256 traces too, whose lines are kept apart.
        let feed = copied_once(chatty_nodes, "Passo");
        assert_eq!(
            feed.logic.back().unwrap().source.as_ref().unwrap().name,
            "Falante"
        );
    }

    /// Copies tests made by `test`, which write `said` every step, as the editor does, and
    /// checks that each line is copied once.
    fn copied_once(test: fn() -> Runtime, said: &str) -> ConsoleFeed {
        let mut feed = ConsoleFeed::default();
        let mut runtime = test();
        let frame = |runtime: &mut Runtime, feed: &mut ConsoleFeed| {
            runtime.advance(FIXED_DT, &InputFrame::default());
            feed.copy_test(runtime);
        };
        // Copied every frame past the runtime's drain at 500 logs.
        for _ in 0..600 {
            frame(&mut runtime, &mut feed);
        }
        let logs = runtime.logs_written();
        assert!(logs > 500, "{logs}");
        let game = texts(&feed, ConsoleOrigin::Jogo);
        assert_eq!(game.len() as u64, logs, "every log line, once");
        assert!(game.iter().all(|text| *text == said), "{game:?}");
        assert_eq!(
            feed.last_seq,
            logs + runtime.traces_written(),
            "every line copied once, none lost"
        );
        let logic = (runtime.traces_written() as usize).min(LOGIC_KEPT);
        assert_eq!(texts(&feed, ConsoleOrigin::Logica).len(), logic);
        // Clearing the Console during the test (as clear_console does): the lines after it only.
        let seq = feed.last_seq;
        let (logs, traces) = (runtime.logs_written(), runtime.traces_written());
        runtime.logs.clear();
        feed.clear();
        feed.copy_test(&runtime);
        assert_eq!(feed.last_seq, seq, "nothing new, nothing copied again");
        for _ in 0..30 {
            frame(&mut runtime, &mut feed);
        }
        assert_eq!(
            texts(&feed, ConsoleOrigin::Jogo).len() as u64,
            runtime.logs_written() - logs
        );
        assert_eq!(
            feed.last_seq - seq,
            runtime.logs_written() - logs + runtime.traces_written() - traces
        );
        // A new test counts from zero; its lines come after the last one's.
        let seq = feed.last_seq;
        let mut runtime = test();
        feed.new_test();
        for _ in 0..10 {
            frame(&mut runtime, &mut feed);
        }
        assert_eq!(
            feed.last_seq - seq,
            runtime.logs_written() + runtime.traces_written()
        );
        assert!(runtime.logs_written() >= 9, "{}", runtime.logs_written());
        feed
    }

    #[test]
    fn logic_lines_name_an_object_removed_in_the_same_frame() {
        // Bala says "Passo" and removes itself on the first step, before the feed copies it.
        let mut project = editing::blank_project("Console", SceneKind::TwoD).unwrap();
        let scene = project.start_scene.clone();
        oxy_core::command::apply(
            &mut project,
            &scene,
            &oxy_core::command::parse(&json!([
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Bala"},
                {"op": "add_node", "entity": "$0", "operation": "event.step"},
                {"op": "add_node", "entity": "$0", "operation": "debug.message",
                 "params": {"message": {"Text": "Passo"}}},
                {"op": "add_node", "entity": "$0", "operation": "action.remove"},
                {"op": "connect", "entity": "$0", "from_node": "$1", "from_port": "exec",
                 "to_node": "$2", "to_port": "exec"},
                {"op": "connect", "entity": "$0", "from_node": "$2", "from_port": "exec",
                 "to_node": "$3", "to_port": "exec"},
            ]))
            .unwrap(),
        )
        .unwrap();
        let bullet = project.scenes[0]
            .entities
            .iter()
            .find(|e| e.name == "Bala")
            .unwrap()
            .id
            .clone();
        let mut runtime = Runtime::new(&project, &scene).unwrap();
        runtime.advance(FIXED_DT, &InputFrame::default());
        assert!(runtime.scene().entity(&bullet).is_none(), "removed");
        let mut feed = ConsoleFeed::default();
        feed.copy_test(&runtime);
        let read = feed.answer(&ConsoleQuery::parse(&json!({})).unwrap());
        let lines = read["lines"].as_array().unwrap();
        let logic: Vec<&Json> = lines.iter().filter(|l| l["origin"] == "logica").collect();
        assert_eq!(logic.len(), 3, "{lines:#?}");
        for line in &logic {
            assert_eq!(line["object"]["name"], "Bala");
            assert_eq!(line["object"]["id"], bullet.as_str());
            assert!(line["text"].as_str().unwrap().contains(" · Bala · "));
        }
        let said = lines.iter().find(|l| l["text"] == "Passo").unwrap();
        assert_eq!(said["object"]["name"], "Bala");
        // No text a person reads shows the ID.
        let shown = serde_json::to_string(
            &lines
                .iter()
                .map(|l| (&l["text"], &l["object"]["name"]))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert!(!shown.contains(bullet.as_str()), "{shown}");
        // The Console's panel names it the same way.
        let rows = super::super::console_panel::rows(
            &[],
            &HashSet::new(),
            Some(&runtime),
            &Default::default(),
        );
        let logic_rows: Vec<&str> = rows
            .iter()
            .filter(|r| r.mark == super::super::console_panel::Mark::Logica)
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(logic_rows.len(), 3, "{logic_rows:?}");
        assert!(
            logic_rows
                .iter()
                .all(|text| text.contains(" · Bala · ") && !text.contains(bullet.as_str())),
            "{logic_rows:?}"
        );
    }

    #[test]
    fn game_lines_keep_the_script_line_they_came_from() {
        let mut feed = ConsoleFeed::default();
        let name = |id: &str| id.to_owned();
        let line = |text: &str, script: Option<ScriptLocation>| LogLine {
            text: text.into(),
            script,
            ..LogLine::default()
        };
        feed.copy_log(&line("Abriu", None), name);
        let script = ScriptLocation {
            path: "scripts/porta.luau".into(),
            line: 12,
        };
        feed.copy_log(&line("Porta aberta", Some(script)), name);
        let read = feed.answer(&ConsoleQuery::parse(&json!({})).unwrap());
        assert_eq!(
            read["lines"],
            json!([
                {"seq": 1, "origin": "jogo", "text": "Abriu", "time": 0.0},
                {"seq": 2, "origin": "jogo", "text": "Porta aberta", "time": 0.0,
                 "script": {"path": "scripts/porta.luau", "line": 12}},
            ])
        );
    }

    #[test]
    fn game_lines_carry_their_level_time_and_the_objects_name_when_written() {
        let mut feed = ConsoleFeed::default();
        // The object was renamed or went since: the line keeps the name it had.
        let now = |_: &str| "Renomeada".to_owned();
        let porta = Some(LogObject {
            id: "porta".into(),
            name: "Porta".into(),
        });
        feed.copy_log(
            &LogLine {
                text: "Porta · cuidado".into(),
                level: LogLevel::Warn,
                time: 1.234_567,
                object: porta.clone(),
                script: Some(ScriptLocation {
                    path: DOOR.into(),
                    line: 4,
                }),
            },
            now,
        );
        // A node's line: the object as the line has it, the node from the text.
        feed.copy_log(
            &LogLine {
                text: "[porta / no-1] Abriu".into(),
                time: 2.,
                object: porta,
                ..LogLine::default()
            },
            now,
        );
        let read = feed.answer(&ConsoleQuery::parse(&json!({})).unwrap());
        assert_eq!(
            read["lines"],
            json!([
                {"seq": 1, "origin": "jogo", "text": "Porta · cuidado", "level": "warn",
                 "time": 1.2346, "object": {"id": "porta", "name": "Porta"},
                 "script": {"path": DOOR, "line": 4}},
                {"seq": 2, "origin": "jogo", "text": "Abriu", "time": 2.0,
                 "object": {"id": "porta", "name": "Porta"}, "node": "no-1"},
            ])
        );
    }

    #[test]
    fn an_errors_count_grows_on_its_line_and_stays_after_a_reload() {
        let mut feed = ConsoleFeed::default();
        let mut runtime = scripted_test(FAILING_DOOR);
        let frame = |runtime: &mut Runtime, feed: &mut ConsoleFeed| {
            runtime.advance(FIXED_DT, &InputFrame::default());
            feed.copy_test(runtime);
        };
        feed.copy_test(&runtime);
        for _ in 0..3 {
            frame(&mut runtime, &mut feed);
        }
        let read =
            |feed: &ConsoleFeed, args: Json| feed.answer(&ConsoleQuery::parse(&args).unwrap());
        fn count_of(runtime: &Runtime, object: &str) -> ScriptErrorCount {
            runtime
                .script_error_counts()
                .into_iter()
                .find(|e| runtime.scene().entity(&e.object).unwrap().name == object)
                .unwrap()
        }
        let first = read(&feed, json!({}));
        let lines = first["lines"].as_array().unwrap();
        let printed = lines
            .iter()
            .find(|l| l["text"] == "Porta · pronta")
            .unwrap();
        assert!(printed.get("level").is_none() && printed.get("count").is_none());
        assert_eq!(printed["time"], 0.0);
        assert_eq!(printed["object"]["name"], "Porta");
        assert_eq!(printed["script"], json!({"path": DOOR, "line": 3}));
        let errors = read(&feed, json!({"level": "error"}));
        let errors = errors["lines"].as_array().unwrap();
        assert_eq!(errors.len(), 2, "{errors:?}");
        let door = errors
            .iter()
            .find(|l| l["object"]["name"] == "Porta")
            .unwrap();
        let stuck = errors
            .iter()
            .find(|l| l["object"]["name"] == "Trava")
            .unwrap();
        assert_eq!(door["level"], "error");
        assert_eq!(door["script"], json!({"path": DOOR, "line": 6}));
        let door_count = count_of(&runtime, "Porta");
        assert!(door_count.count >= 3, "{door_count:?}");
        assert_eq!(door["count"], door_count.count);
        assert!(door.get("stopped").is_none());
        assert_eq!(stuck["count"], 1);
        assert_eq!(stuck["stopped"], true, "{stuck}");
        assert!(count_of(&runtime, "Trava").stopped);
        // The count grows on the same line: no new number.
        let (seq, last_seq) = (door["seq"].clone(), first["last_seq"].clone());
        for _ in 0..4 {
            frame(&mut runtime, &mut feed);
        }
        let later = read(&feed, json!({"script": DOOR, "level": "error"}));
        assert_eq!(later["last_seq"], last_seq, "{later}");
        assert_eq!(later["lines"].as_array().unwrap().len(), 1);
        assert_eq!(later["lines"][0]["seq"], seq);
        let grown = count_of(&runtime, "Porta").count;
        assert!(grown > door_count.count, "{grown}");
        assert_eq!(later["lines"][0]["count"], grown);
        // Fixed and reloaded, the runtime forgets the error: the line keeps its last count.
        let fixed = "local Porta = {}\nfunction Porta.on_start(self)\nend\nreturn Porta\n";
        let report = runtime.reload_scripts(std::sync::Arc::new(ScriptSources::from_texts([
            (DOOR, fixed),
            (STUCK, STUCK_SCRIPT),
        ])));
        assert_eq!(report.reloaded, [DOOR], "{report:?}");
        for _ in 0..3 {
            frame(&mut runtime, &mut feed);
        }
        let kept = read(&feed, json!({"script": DOOR, "level": "error"}));
        assert_eq!(kept["lines"][0]["seq"], seq);
        assert_eq!(kept["lines"][0]["count"], grown);
        // A new test that fails again tells it on a new line, counted from its own start; the
        // old line keeps what the last test counted.
        let mut runtime = scripted_test(FAILING_DOOR);
        feed.new_test();
        feed.copy_test(&runtime);
        frame(&mut runtime, &mut feed);
        let again = read(&feed, json!({"script": DOOR, "level": "error"}));
        let lines = again["lines"].as_array().unwrap();
        assert_eq!(lines.len(), 2, "{again}");
        assert_eq!(lines[0]["seq"], seq);
        assert_eq!(lines[0]["count"], grown);
        assert_eq!(lines[1]["count"], 1);
    }

    #[test]
    fn an_errors_stack_and_text_are_joined_when_read_and_stay_after_a_reload() {
        // `ler` is a field of the module, so the compiler keeps its level.
        const READING_DOOR: &str = "local Porta = {}\nfunction Porta.ler(valor)\n    \
            return valor.campo\nend\nfunction Porta.on_step(self)\n    Porta.ler(nil)\n\
            end\nreturn Porta\n";
        let mut feed = ConsoleFeed::default();
        let mut runtime = scripted_test(READING_DOOR);
        feed.copy_test(&runtime);
        // The error's line copied alone, before the test's count is read: no stack yet.
        runtime.advance(FIXED_DT, &InputFrame::default());
        let written = runtime.logs_written();
        for line in unseen(&runtime.logs, written, feed.game_seen) {
            feed.copy_log(line, |_| "objeto removido".to_owned());
        }
        feed.game_seen = written;
        let read = |feed: &ConsoleFeed| {
            let answer = feed.answer(&ConsoleQuery::parse(&json!({"script": DOOR})).unwrap());
            assert_eq!(answer["lines"].as_array().unwrap().len(), 1, "{answer}");
            answer["lines"][0].clone()
        };
        let early = read(&feed);
        assert!(early.get("traceback").is_none(), "{early}");
        // The next copy reads the count: the same line gets the stack and Luau's English text.
        for _ in 0..2 {
            runtime.advance(FIXED_DT, &InputFrame::default());
            feed.copy_test(&runtime);
        }
        let line = read(&feed);
        assert_eq!(line["seq"], early["seq"]);
        assert_eq!(line["count"], 3);
        let stack = json!([
            {"path": DOOR, "line": 3, "function": "ler"},
            {"path": DOOR, "line": 6, "function": "on_step"},
        ]);
        assert_eq!(line["traceback"], stack, "{line}");
        assert_eq!(line["original"], "attempt to index nil with 'campo'");
        assert!(
            line["text"]
                .as_str()
                .unwrap()
                .contains("tentou ler 'campo'")
        );
        // The memory limit's error has no stack, and the engine wrote its text itself.
        let errors = feed.answer(&ConsoleQuery::parse(&json!({"level": "error"})).unwrap());
        let stuck = errors["lines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["object"]["name"] == "Trava")
            .unwrap();
        assert_eq!(stuck["stopped"], true, "{stuck}");
        assert!(stuck.get("traceback").is_none() && stuck.get("original").is_none());
        // Reloaded with the fix, the test forgets the error: the line keeps what it had.
        let fixed = "local Porta = {}\nfunction Porta.on_step(self)\nend\nreturn Porta\n";
        runtime.reload_scripts(std::sync::Arc::new(ScriptSources::from_texts([
            (DOOR, fixed),
            (STUCK, STUCK_SCRIPT),
        ])));
        runtime.advance(FIXED_DT, &InputFrame::default());
        feed.copy_test(&runtime);
        assert!(
            runtime
                .script_error_counts()
                .iter()
                .all(|e| e.stack.is_empty())
        );
        let kept = read(&feed);
        assert_eq!(kept["traceback"], stack);
        assert_eq!(kept["original"], "attempt to index nil with 'campo'");
        // An API refusal is in Portuguese already: its line has the stack, and no original.
        let mut runtime = scripted_test(FAILING_DOOR);
        feed.new_test();
        feed.copy_test(&runtime);
        runtime.advance(FIXED_DT, &InputFrame::default());
        feed.copy_test(&runtime);
        let answer = feed.answer(&ConsoleQuery::parse(&json!({"script": DOOR})).unwrap());
        let refusal = answer["lines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["level"] == "error" && l["seq"] != early["seq"])
            .unwrap();
        assert_eq!(
            refusal["traceback"],
            json!([{"path": DOOR, "line": 6, "function": "on_step"}])
        );
        assert!(refusal.get("original").is_none(), "{refusal}");
    }

    #[test]
    fn a_script_errors_stack_stays_on_its_line_when_only_its_caller_is_reloaded() {
        const UTIL: &str = "scripts/util.luau";
        const UTIL_SCRIPT: &str = "local U = {}\nfunction U.ler(valor)\n    return valor.campo\n\
            end\nreturn U\n";
        let door = |blank: usize| {
            format!(
                "local util = require('./util')\n{}local Porta = {{}}\n\
                 function Porta.on_step(self)\n    util.ler(nil)\nend\nreturn Porta\n",
                "\n".repeat(blank)
            )
        };
        let texts = |door: &str| {
            std::sync::Arc::new(ScriptSources::from_texts([
                (DOOR, door),
                (UTIL, UTIL_SCRIPT),
                (STUCK, STUCK_SCRIPT),
            ]))
        };
        let mut project = Project::new("Console");
        for (name, path) in [("Porta", DOOR), ("Trava", STUCK)] {
            let mut entity = Entity::new(name, None);
            entity.scripts = vec![ScriptRef::new(path)];
            project.scenes[0].entities.push(entity);
        }
        let options = RuntimeOptions {
            scripts: texts(&door(0)),
            ..Default::default()
        };
        let mut runtime = Runtime::with_options(&project, &project.start_scene, options).unwrap();
        let mut feed = ConsoleFeed::default();
        feed.copy_test(&runtime);
        for _ in 0..3 {
            runtime.advance(FIXED_DT, &InputFrame::default());
            feed.copy_test(&runtime);
        }
        let read = |feed: &ConsoleFeed| {
            let answer = feed.answer(&ConsoleQuery::parse(&json!({"script": UTIL})).unwrap());
            assert_eq!(answer["lines"].as_array().unwrap().len(), 1, "{answer}");
            answer["lines"][0].clone()
        };
        let stack = |line: u32| {
            json!([
                {"path": UTIL, "line": 3, "function": "ler"},
                {"path": DOOR, "line": line, "function": "on_step"},
            ])
        };
        let line = read(&feed);
        assert_eq!(line["traceback"], stack(4), "{line}");
        assert_eq!(line["count"], 3);
        // Only the caller's new text: the module's error stays counted, without the stack that
        // went through the old text.
        let report = runtime.reload_scripts(texts(&door(2)));
        assert_eq!(report.reloaded, [DOOR], "{report:?}");
        let error = runtime
            .script_error_counts()
            .into_iter()
            .find(|e| e.path.as_deref() == Some(UTIL))
            .unwrap();
        assert!(
            error.stack.is_empty() && error.original.is_none(),
            "{error:?}"
        );
        assert_eq!(error.count, 3);
        // The line keeps the stack and the text it had until the error happens again.
        feed.copy_test(&runtime);
        let kept = read(&feed);
        assert_eq!(kept["seq"], line["seq"]);
        assert_eq!(kept["traceback"], stack(4), "{kept}");
        assert_eq!(kept["original"], "attempt to index nil with 'campo'");
        assert_eq!(kept["count"], 3);
        // Again, with the caller's new line.
        runtime.advance(FIXED_DT, &InputFrame::default());
        feed.copy_test(&runtime);
        let again = read(&feed);
        assert_eq!(again["seq"], line["seq"]);
        assert_eq!(again["traceback"], stack(6), "{again}");
        assert_eq!(again["count"], 4);
    }
}
