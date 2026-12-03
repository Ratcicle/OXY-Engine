//! Progresso do teste: what Salvar progresso recorded in the editor's tests. It lives in memory
//! for the editor session, so Parar and Jogar keep it, and opening another project or Apagar
//! progresso do teste clears it. The exported game keeps its own file, which the editor never
//! reads or writes.
use super::*;
use oxy_core::{
    save::{SaveRequest, SaveSlot},
    variables,
};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// Values a Console line names before it counts the rest.
const LINE_VALUES: usize = 5;
/// The Console tells about the test's saves at most once in this time (L13).
const SAVE_LINE_EVERY: Duration = Duration::from_secs(1);

/// The values one or more writes of Salvar progresso changed, in one Console line.
#[derive(Debug, PartialEq)]
pub(crate) struct SavedValues {
    writes: usize,
    /// Each value changed, with the last value written.
    values: BTreeMap<(Id, String), Value>,
}

/// When the Console tells about the test's saves, so a game that saves every few seconds (or
/// every step) does not push the other lines out (L13). A write that changed nothing has no
/// line. The first write after a quiet second shows at once; the writes in the second after a
/// line wait, together, for one line when that second ends, which names each value changed with
/// its last value and how many writes there were. What still waits when the test stops, or
/// before Apagar progresso, shows then: no write goes untold.
#[derive(Debug, Default)]
pub(crate) struct SaveLines {
    /// When the last line about writes showed.
    shown: Option<Instant>,
    waiting: Option<SavedValues>,
}

impl SaveLines {
    /// A write that changed `values`, at `now`: the line to show now, if any.
    pub(crate) fn write(
        &mut self,
        now: Instant,
        values: BTreeMap<(Id, String), Value>,
    ) -> Option<SavedValues> {
        if values.is_empty() {
            return None;
        }
        if let Some(waiting) = &mut self.waiting {
            waiting.writes += 1;
            waiting.values.extend(values);
            return self.due(now);
        }
        let quiet = self
            .shown
            .is_none_or(|shown| now.saturating_duration_since(shown) >= SAVE_LINE_EVERY);
        let saved = SavedValues { writes: 1, values };
        if quiet {
            self.shown = Some(now);
            Some(saved)
        } else {
            self.waiting = Some(saved);
            None
        }
    }

    /// The writes that waited, once a second passed since the last line.
    pub(crate) fn due(&mut self, now: Instant) -> Option<SavedValues> {
        let shown = self.shown?;
        if self.waiting.is_none() || now.saturating_duration_since(shown) < SAVE_LINE_EVERY {
            return None;
        }
        self.shown = Some(now);
        self.waiting.take()
    }

    /// What waits, whatever the time: the test stops, or the progress is cleared.
    pub(crate) fn flush(&mut self) -> Option<SavedValues> {
        self.waiting.take()
    }
}

impl PlaySession {
    /// How a new test starts: draws from `seed`, and the progress earlier tests saved.
    pub(crate) fn options(&self, seed: u64) -> RuntimeOptions {
        RuntimeOptions {
            seed,
            save: Some(self.test_save.clone()),
            ..Default::default()
        }
    }

    /// Carries the running test's Salvar progresso and Apagar progresso into the test progress,
    /// oldest first, with the Console lines `SaveLines` lets through.
    pub(crate) fn take_saves(&mut self, project: &Project) -> Vec<String> {
        self.take_saves_at(project, Instant::now())
    }

    /// `take_saves` at `now`.
    pub(crate) fn take_saves_at(&mut self, project: &Project, now: Instant) -> Vec<String> {
        let text = |saved: SavedValues| saved.text(project);
        let mut lines = Vec::new();
        if let Some(runtime) = &mut self.runtime {
            for request in std::mem::take(&mut runtime.save_requests) {
                match &request {
                    SaveRequest::Write(values) => {
                        let changed = changed_values(project, &self.test_save, values);
                        lines.extend(self.save_lines.write(now, changed).map(text));
                    }
                    SaveRequest::Clear => {
                        lines.extend(self.save_lines.flush().map(text));
                        lines.push("Teste: progresso apagado".into());
                    }
                }
                self.test_save.apply(request);
            }
        }
        lines.extend(self.save_lines.due(now).map(text));
        lines
    }

    /// The Console line of the writes still waiting, as the test stops.
    pub(crate) fn flush_saves(&mut self, project: &Project) -> Option<String> {
        self.save_lines.flush().map(|saved| saved.text(project))
    }
}

impl SavedValues {
    /// "Teste: progresso salvo — Name · key = value, …", or "salvo 3 vezes — …" for writes
    /// that waited together.
    fn text(&self, project: &Project) -> String {
        let (changed, _) = variables::labeled(project, &self.values, usize::MAX);
        let mut named: Vec<String> = changed
            .iter()
            .take(LINE_VALUES)
            .map(|(label, value)| format!("{label} = {}", shown(value)))
            .collect();
        if changed.len() > LINE_VALUES {
            named.push(format!("e mais {}", changed.len() - LINE_VALUES));
        }
        let times = match self.writes {
            1 => String::new(),
            n => format!(" {n} vezes"),
        };
        format!("Teste: progresso salvo{times} — {}", named.join(", "))
    }
}

impl Editor {
    /// The running test's progress requests into the test progress, with their Console lines.
    pub(super) fn take_test_saves(&mut self) {
        for line in self.play.take_saves(&self.state.project) {
            self.log(line);
        }
    }

    /// The test stops: its last progress requests, and the line of the writes still waiting.
    pub(super) fn take_last_test_saves(&mut self) {
        self.take_test_saves();
        if let Some(line) = self.play.flush_saves(&self.state.project) {
            self.log(line);
        }
    }
}

/// The values a write changed: from what the test progress held, or from the initial value
/// where it held none. Values of variables the project no longer has are left out.
fn changed_values(
    project: &Project,
    before: &SaveSlot,
    values: &BTreeMap<(Id, String), Value>,
) -> BTreeMap<(Id, String), Value> {
    values
        .iter()
        .filter(|(entry, value)| {
            variables::get(project, &entry.0).is_some_and(|variable| {
                before.values.get(*entry).unwrap_or(&variable.value) != *value
            })
        })
        .map(|(entry, value)| (entry.clone(), value.clone()))
        .collect()
}

/// The values of `slot` as the Variáveis do jogo dialog lists them: name, key and value, the
/// variables in the project's order, each one's own value before its keys. Values of variables
/// the project no longer has are left out.
pub(crate) fn saved_rows(project: &Project, slot: &SaveSlot) -> Vec<(String, String, String)> {
    project
        .variables
        .iter()
        .flat_map(|variable| {
            slot.values
                .range((variable.id.clone(), String::new())..)
                .take_while(move |((id, _), _)| *id == variable.id)
                .map(move |((_, key), value)| (variable.name.clone(), key.clone(), shown(value)))
        })
        .collect()
}

/// A saved value as the Console and the dialog show it: numbers with at most 4 decimals, since
/// a time the game measured has many more, and vectors with ";" between their numbers.
fn shown(value: &Value) -> String {
    let number = |number: f64| {
        let text = format!("{number:.4}");
        match text.trim_end_matches('0').trim_end_matches('.') {
            "-0" => "0".to_owned(),
            text => text.to_owned(),
        }
    };
    let vector = |numbers: &[f32]| {
        numbers
            .iter()
            .map(|&n| number(n.into()))
            .collect::<Vec<_>>()
            .join("; ")
    };
    match value {
        Value::Number(n) => number(*n),
        Value::Vector2(v) => vector(v),
        Value::Vector3(v) => vector(v),
        other => logic::value_text(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::graph::{Edge, Node};

    /// The Console line of one write after a quiet second, if it changed anything.
    fn saved_line(
        project: &Project,
        before: &SaveSlot,
        values: &BTreeMap<(Id, String), Value>,
    ) -> Option<String> {
        SaveLines::default()
            .write(Instant::now(), changed_values(project, before, values))
            .map(|saved| saved.text(project))
    }

    /// A game whose start logic adds 1 to the saved Recorde, keyed by Fase when `keyed`, and
    /// saves; Tentativas counts too, but is never saved.
    fn counter() -> (Project, Id) {
        let mut project = Project::new("Contagem");
        let record = variables::create(&mut project, "Recorde", Value::Number(0.), true).unwrap();
        let tries =
            variables::create(&mut project, "Tentativas", Value::Number(0.), false).unwrap();
        let mut entity = Entity::new("Contador", None);
        let node = |entity: &mut Entity, operation: &str, params: &[(&str, Value)]| {
            let mut node = Node::new(operation, [0.; 2]);
            for (key, value) in params {
                node.params.insert((*key).into(), value.clone());
            }
            let id = node.id.clone();
            entity.graph.nodes.push(node);
            id
        };
        let wire = |entity: &mut Entity, from: &str, port: &str, to: &str, input: &str| {
            entity.graph.edges.push(Edge {
                from_node: from.into(),
                from_port: port.into(),
                to_node: to.into(),
                to_port: input.into(),
            });
        };
        let start = node(&mut entity, "event.scene_start", &[]);
        let key = ("key", Value::Text("Fase".into()));
        let variable = |id: &Id| ("variable", Value::Text(id.clone()));
        let read = node(
            &mut entity,
            "variable.get",
            &[variable(&record), key.clone()],
        );
        let add = node(&mut entity, "math.binary", &[("b", Value::Number(1.))]);
        let write = node(&mut entity, "variable.set", &[variable(&record), key]);
        let count = node(
            &mut entity,
            "variable.set",
            &[variable(&tries), ("value", Value::Number(5.))],
        );
        let save = node(&mut entity, "save.write", &[]);
        wire(&mut entity, &start, "exec", &write, "exec");
        wire(&mut entity, &read, "value", &add, "a");
        wire(&mut entity, &add, "value", &write, "value");
        wire(&mut entity, &write, "exec", &count, "exec");
        wire(&mut entity, &count, "exec", &save, "exec");
        project.scenes[0].entities.push(entity);
        validate_project(&project).unwrap();
        (project, record)
    }

    #[test]
    fn the_test_progress_survives_parar_and_jogar_until_cleared() {
        let (project, record) = counter();
        let scene = project.start_scene.clone();
        let mut play = PlaySession::default();
        for expected in [1., 2., 3.] {
            // Jogar: the test starts from what the earlier ones saved.
            play.runtime = Some(Runtime::with_options(&project, &scene, play.options(7)).unwrap());
            assert_eq!(
                play.take_saves(&project),
                [format!(
                    "Teste: progresso salvo — Recorde · Fase = {expected}"
                )]
            );
            assert!(play.take_saves(&project).is_empty());
            // Parar.
            assert_eq!(play.flush_saves(&project), None);
            play.end();
        }
        assert!(play.test_save.exists);
        assert_eq!(
            play.test_save.values[&(record.clone(), "Fase".to_owned())],
            Value::Number(3.)
        );
        let row = |key: &str, value: &str| ("Recorde".to_owned(), key.to_owned(), value.to_owned());
        // Only the persistent variable is kept, its own value first.
        assert_eq!(
            saved_rows(&project, &play.test_save),
            [row("", "0"), row("Fase", "3")]
        );
        // A write that changes nothing has no line; Apagar progresso empties it.
        let unchanged = play.test_save.values.clone();
        assert_eq!(saved_line(&project, &play.test_save, &unchanged), None);
        play.runtime = Some(Runtime::with_options(&project, &scene, play.options(7)).unwrap());
        play.runtime
            .as_mut()
            .unwrap()
            .save_requests
            .push(SaveRequest::Clear);
        let lines = play.take_saves(&project);
        assert_eq!(lines.last().unwrap(), "Teste: progresso apagado");
        assert!(!play.test_save.exists && play.test_save.values.is_empty());
        assert!(saved_rows(&project, &play.test_save).is_empty());
    }

    #[test]
    fn another_project_starts_without_the_test_progress() {
        let (project, record) = counter();
        let mut play = PlaySession::default();
        let runtime = Runtime::with_options(&project, &project.start_scene, play.options(7));
        play.runtime = Some(runtime.unwrap());
        play.seed = Some(7);
        play.capture = true;
        play.take_saves(&project);
        assert!(
            play.test_save
                .values
                .contains_key(&(record, "Fase".to_owned()))
        );
        play.forget_project();
        assert!(play.runtime.is_none() && !play.capture && play.seed.is_none());
        assert_eq!(play.test_save, SaveSlot::default());
        assert_eq!(play.options(3).save, Some(SaveSlot::default()));
    }

    #[test]
    fn saved_numbers_show_at_most_four_decimals() {
        let mut project = Project::new("Tempos");
        let time = variables::create(&mut project, "Tempo", Value::Number(0.), true).unwrap();
        let spot = variables::create(&mut project, "Ponto", Value::Vector2([0.; 2]), true).unwrap();
        // A time measured by the game, in steps of 1/60 s, and a vector of f32 noise.
        let values: BTreeMap<(Id, String), Value> = [
            ((time.clone(), "Fase".into()), Value::Number(61. / 60.)),
            ((time, String::new()), Value::Number(-0.00001)),
            ((spot, String::new()), Value::Vector2([0.1, 2.5])),
        ]
        .into();
        assert_eq!(
            saved_line(&project, &SaveSlot::default(), &values).unwrap(),
            "Teste: progresso salvo — Ponto = 0.1; 2.5, Tempo = 0, Tempo · Fase = 1.0167"
        );
        let slot = SaveSlot {
            values,
            exists: true,
            ..SaveSlot::default()
        };
        let shown: Vec<_> = saved_rows(&project, &slot)
            .into_iter()
            .map(|(_, _, value)| value)
            .collect();
        assert_eq!(shown, ["0", "1.0167", "0.1; 2.5"]);
    }

    #[test]
    fn console_lines_name_at_most_five_values() {
        let mut project = Project::new("Muitas");
        let id = variables::create(&mut project, "Pontos", Value::Number(0.), true).unwrap();
        let values: BTreeMap<(Id, String), Value> = (1..=7)
            .map(|level| ((id.clone(), format!("F{level}")), Value::Number(10.5)))
            .collect();
        assert_eq!(
            saved_line(&project, &SaveSlot::default(), &values).unwrap(),
            "Teste: progresso salvo — Pontos · F1 = 10.5, Pontos · F2 = 10.5, Pontos · F3 = \
             10.5, Pontos · F4 = 10.5, Pontos · F5 = 10.5, e mais 2"
        );
    }

    /// A write of `value` to Recorde (and Tentativas, never changed) as the runtime asks it.
    fn record_write(record: &Id, value: f64) -> SaveRequest {
        SaveRequest::Write(BTreeMap::from([(
            (record.clone(), String::new()),
            Value::Number(value),
        )]))
    }

    #[test]
    fn writes_show_at_most_one_line_a_second_and_none_is_lost() {
        let (mut project, record) = counter();
        // Without the start logic: the test only writes what the test asks below.
        project.scenes[0].entities.clear();
        let scene = project.start_scene.clone();
        let mut play = PlaySession::default();
        play.runtime = Some(Runtime::with_options(&project, &scene, play.options(7)).unwrap());
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let frame = |play: &mut PlaySession, ms: u64, requests: Vec<SaveRequest>| {
            play.runtime
                .as_mut()
                .unwrap()
                .save_requests
                .extend(requests);
            play.take_saves_at(&project, at(ms))
        };
        // The first write of a quiet second shows at once.
        assert_eq!(
            frame(&mut play, 0, vec![record_write(&record, 1.)]),
            ["Teste: progresso salvo — Recorde = 1"]
        );
        // One that changes nothing has no line and holds none back.
        assert!(frame(&mut play, 100, vec![record_write(&record, 1.)]).is_empty());
        // Within the second, the writes wait, every frame included.
        assert!(frame(&mut play, 200, vec![record_write(&record, 2.)]).is_empty());
        assert!(
            frame(
                &mut play,
                500,
                vec![record_write(&record, 3.), record_write(&record, 4.)]
            )
            .is_empty()
        );
        assert!(frame(&mut play, 999, Vec::new()).is_empty());
        // The second ends: one line with the last value and how many writes it folds.
        assert_eq!(
            frame(&mut play, 1000, Vec::new()),
            ["Teste: progresso salvo 3 vezes — Recorde = 4"]
        );
        assert!(frame(&mut play, 1500, Vec::new()).is_empty());
        // A write in the next second waits for its end, then a quiet one shows at once.
        assert!(frame(&mut play, 1800, vec![record_write(&record, 5.)]).is_empty());
        assert_eq!(
            frame(&mut play, 2000, Vec::new()),
            ["Teste: progresso salvo — Recorde = 5"]
        );
        assert_eq!(
            frame(&mut play, 3500, vec![record_write(&record, 6.)]),
            ["Teste: progresso salvo — Recorde = 6"]
        );
        // Apagar progresso tells what waited first, then itself, at once.
        assert_eq!(
            frame(
                &mut play,
                3600,
                vec![record_write(&record, 7.), SaveRequest::Clear]
            ),
            [
                "Teste: progresso salvo — Recorde = 7",
                "Teste: progresso apagado"
            ]
        );
        // Parar: the write still waiting is told then.
        assert!(frame(&mut play, 3700, vec![record_write(&record, 8.)]).is_empty());
        assert_eq!(
            play.flush_saves(&project).as_deref(),
            Some("Teste: progresso salvo — Recorde = 8")
        );
        assert_eq!(play.flush_saves(&project), None);
        assert_eq!(
            play.test_save.values[&(record, String::new())],
            Value::Number(8.)
        );
    }

    #[test]
    fn the_throttle_counts_from_the_last_line_shown() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let value = |n: f64| BTreeMap::from([(("v".to_owned(), String::new()), Value::Number(n))]);
        let mut lines = SaveLines::default();
        assert_eq!(lines.write(at(0), value(1.)).map(|s| s.writes), Some(1));
        assert_eq!(lines.write(at(10), value(2.)), None);
        // A write that comes after the second passed takes the waiting ones with it.
        let saved = lines.write(at(1200), value(3.)).unwrap();
        assert_eq!(saved.writes, 2);
        assert_eq!(
            saved.values[&("v".to_owned(), String::new())],
            Value::Number(3.)
        );
        // That line opened a new second.
        assert_eq!(lines.write(at(2100), value(4.)), None);
        assert_eq!(lines.due(at(2199)), None);
        assert_eq!(lines.due(at(2200)).map(|s| s.writes), Some(1));
        assert_eq!(lines.flush(), None);
        assert_eq!(lines.write(at(2300), BTreeMap::new()), None);
        assert_eq!(lines.due(at(9000)), None, "nothing waits");
    }
}
