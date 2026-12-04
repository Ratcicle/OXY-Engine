//! What scripts keep while the game runs, as the tools read it: the memory and the timers of an
//! object's scripts as values (objects by `{id, name}`), in the final sample of a simulation
//! and, when asked, in every one, within a byte cap; one object of a running test as the
//! editor's live read gives it, copies included; the scripts' cost, counted again when a reload
//! renews a file; the wall time of the steps by phase, which no check compares; and the mouse
//! wheel of a simulation, read as the window reads it.
use oxy_core::{
    document::*,
    headless::{self, MAX_STATE_BYTES, SimulationReport},
    runtime::{FIXED_DT, InputFrame, PHASE_NAMES, Runtime, RuntimeOptions},
    script::{ScriptRef, ScriptSources},
};
use serde_json::{Value as Json, json};
use std::{sync::Arc, time::Duration};

const DOOR: &str = "Pista/porta.luau";

/// Memory with an object, a vector, a list holding a record and a table with mixed keys, and
/// a timer of each kind.
const DOOR_SOURCE: &str = r#"local M = {}
M.state = { n = 0, alvo = param.object(), canto = vector.create(1, 2, 3), lista = {}, mapa = {} }
function M.on_start(self)
    self.state.alvo = self.attr.Alvo
    self.state.lista = { 1, "dois", { x = 3 } }
    self.state.mapa = { a = 1, [5] = true }
    self:after(0.5, M.marcar, "depois", self.attr.Alvo)
    self:every(0.25, M.marcar)
    self:sequence(0.1, M.marcar, { "s1", "s2", "s3" })
end
function M.marcar(self, rotulo)
    self.state.n += 1
end
return M
"#;

/// Twelve texts of 4000 bytes: 48 KB of memory, past the 32 KB cap of the scripts' states.
const BIG_SOURCE: &str = r#"local M = {}
M.state = { a = "", b = "", c = "", d = "", e = "", f = "", g = "", h = "", i = "", j = "", k = "", l = "" }
function M.on_start(self)
    for _, name in { "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l" } do
        self.state[name] = string.rep("x", 4000)
    end
end
return M
"#;

fn sources(files: &[(&str, &str)]) -> Arc<ScriptSources> {
    Arc::new(ScriptSources::from_texts(files.iter().copied()))
}

/// The door, whose script keeps the key in its memory, and the key.
fn project() -> (Project, Id, Id) {
    let mut project = Project::new("Estado");
    let key = Entity::new("Chave", None);
    let mut door = Entity::new("Porta", None);
    door.attributes
        .insert("Alvo".into(), Value::Object(Some(key.id.clone())));
    door.scripts = vec![ScriptRef::new(DOOR)];
    let (door_id, key_id) = (door.id.clone(), key.id.clone());
    project.scenes[0].entities.extend([door, key]);
    (project, door_id, key_id)
}

fn step(rt: &mut Runtime, steps: usize) {
    for _ in 0..steps {
        rt.advance(FIXED_DT, &InputFrame::default());
    }
}

fn simulate(project: &Project, files: &[(&str, &str)], request: Json) -> SimulationReport {
    let request = serde_json::from_value(request).unwrap();
    headless::run_with_scripts(project, sources(files), &request)
        .unwrap()
        .0
}

#[test]
fn the_reader_gives_memory_and_timers_as_values() {
    let (project, door, key) = project();
    let options = RuntimeOptions {
        scripts: sources(&[(DOOR, DOOR_SOURCE)]),
        ..Default::default()
    };
    let mut rt = Runtime::with_options(&project, &project.start_scene, options).unwrap();
    // 0.05 s in: the sequence's first call ran on the first step.
    step(&mut rt, 3);
    // That call is timed as the scripts' phase, part of the logic's.
    let phase = |name| PHASE_NAMES.iter().position(|n| *n == name).unwrap();
    let times = rt.step_times();
    let (logic, scripts) = (times.phases[phase("logic")], times.phases[phase("scripts")]);
    assert!(scripts.max > Duration::ZERO, "{times:?}");
    assert!(
        logic.max > Duration::ZERO && logic.total >= scripts.total,
        "{times:?}"
    );
    let named = |id: &str| {
        if id == key {
            "Chave".to_owned()
        } else {
            "?".to_owned()
        }
    };
    let state = rt.script_state(&door, &named);
    assert_eq!(state.keys().collect::<Vec<_>>(), [DOOR]);
    let state = serde_json::to_value(&state[DOOR]).unwrap();
    assert_eq!(
        state["memory"],
        json!({
            "alvo": {"id": key, "name": "Chave"},
            "canto": {"Vector3": [1.0, 2.0, 3.0]},
            "lista": [1.0, "dois", {"x": 3.0}],
            "mapa": {"[5]": true, "a": 1.0},
            "n": 1.0,
        })
    );
    // The next to run first: the sequence's second item, 0.1 s after it was asked (its first
    // ran on the first step), with one more to come; then every, then after with its values.
    let left = |at: f64| ((at - 3. / 60.) * 10_000.).round() / 10_000.;
    assert_eq!(
        state["timers"],
        json!([
            {"id": 3, "function": "marcar", "in": left(0.1), "every": 0.1,
             "calls_left": 1, "args": ["s2"]},
            {"id": 2, "function": "marcar", "in": left(0.25), "every": 0.25},
            {"id": 1, "function": "marcar", "in": left(0.5),
             "args": ["depois", {"id": key, "name": "Chave"}]},
        ])
    );
    // An object without scripts keeps nothing.
    assert!(rt.script_state(&key, &named).is_empty());
    // Once the sequence and the after ran, only every is left; its next call is due within
    // its interval.
    step(&mut rt, 30);
    let state = serde_json::to_value(&rt.script_state(&door, &named)[DOOR]).unwrap();
    let timers = state["timers"].as_array().unwrap();
    assert_eq!(timers.len(), 1, "{state}");
    assert_eq!(timers[0]["id"], 2);
    let next = timers[0]["in"].as_f64().unwrap();
    assert!((0.0..=0.25).contains(&next), "{next}");
}

#[test]
fn a_simulation_reports_the_state_at_the_end_and_in_every_sample_when_asked() {
    let (project, door, key) = project();
    let files = [(DOOR, DOOR_SOURCE)];
    let plain = simulate(
        &project,
        &files,
        json!({"seconds": 1, "watch": ["Porta", "Chave"], "samples": 3}),
    );
    let samples = &plain.watched[0].samples;
    assert_eq!(samples.len(), 3);
    assert!(samples[..2].iter().all(|s| s.state.is_none()));
    let end = serde_json::to_value(samples[2].state.as_ref().unwrap()).unwrap();
    // At 1 s: after (1) and the sequence (3) ran, and every four times.
    assert_eq!(end[DOOR]["memory"]["n"], 8.0);
    assert_eq!(
        end[DOOR]["memory"]["alvo"],
        json!({"id": key, "name": "Chave"})
    );
    assert_eq!(end[DOOR]["timers"].as_array().unwrap().len(), 1);
    // The key keeps nothing: no state at all.
    assert!(plain.watched[1].samples.iter().all(|s| s.state.is_none()));
    assert!(!plain.truncated.contains_key("state"));
    // Asked as a field: every sample has it, and the counter goes up.
    let every = simulate(
        &project,
        &files,
        json!({"seconds": 1, "samples": 3,
               "watch": [{"id": door, "fields": ["state"]}]}),
    );
    let counts: Vec<f64> = every.watched[0]
        .samples
        .iter()
        .map(|s| {
            let state = serde_json::to_value(s.state.as_ref().unwrap()).unwrap();
            state[DOOR]["memory"]["n"].as_f64().unwrap()
        })
        .collect();
    assert_eq!(counts.len(), 3);
    assert!(counts.windows(2).all(|w| w[0] <= w[1]), "{counts:?}");
    assert_eq!(counts[2], 8.0);
    assert!(every.watched[0].samples[0].position.is_none());
    // The state is the game's, so the hash is the same with or without it.
    assert_eq!(every.state_hash, plain.state_hash);
}

#[test]
fn timers_count_on_the_game_clock_and_stand_still_in_the_pause() {
    let source = r#"local M = {}
function M.on_start(self)
    self:after(5, M.abrir)
end
function M.abrir(self)
end
return M
"#;
    let mut project = Project::new("Pausa");
    let mut door = Entity::new("Porta", None);
    door.scripts = vec![ScriptRef::new(DOOR)];
    let id = door.id.clone();
    project.scenes[0].entities.push(door);
    let options = RuntimeOptions {
        scripts: sources(&[(DOOR, source)]),
        ..Default::default()
    };
    let mut rt = Runtime::with_options(&project, &project.start_scene, options).unwrap();
    let left = |rt: &Runtime| {
        let state = serde_json::to_value(&rt.script_state(&id, &|_| String::new())[DOOR]).unwrap();
        state["timers"][0]["in"].as_f64().unwrap()
    };
    let near = |a: f64, b: f64| (a - b).abs() < 0.02;
    step(&mut rt, 60);
    assert!(near(left(&rt), 4.), "{}", left(&rt));
    // Two seconds of pause: the timer does not move.
    assert!(rt.set_game_paused(true));
    for _ in 0..4 {
        step(&mut rt, 30);
        assert!(near(left(&rt), 4.), "{}", left(&rt));
    }
    assert!(rt.set_game_paused(false));
    step(&mut rt, 60);
    // 4 s run, 2 of them paused: 3 s are left, not 1.
    assert!(near(left(&rt), 3.), "{}", left(&rt));
    // The live read gives the clock the `in` counts from: the game's.
    let read = headless::object_state(&rt, "Porta").unwrap();
    assert!(
        near(read.time, 2.) && near(rt.time, 4.),
        "{} {}",
        read.time,
        rt.time
    );
    assert!(near(read.time, rt.game_time()));
}

#[test]
fn a_sequence_of_two_reads_its_interval_before_its_first_call() {
    let source = r#"local M = {}
function M.on_start(self)
    self:sequence(1, M.contar, { 3, 2 })
end
function M.contar(self, n)
end
return M
"#;
    let mut project = Project::new("Sequencia");
    let mut door = Entity::new("Porta", None);
    door.scripts = vec![ScriptRef::new(DOOR)];
    let id = door.id.clone();
    project.scenes[0].entities.push(door);
    let options = RuntimeOptions {
        scripts: sources(&[(DOOR, source)]),
        ..Default::default()
    };
    let rt = Runtime::with_options(&project, &project.start_scene, options).unwrap();
    // Its second call waits one step less than the interval after the first, which has not run:
    // the interval read is still the one the script gave.
    let state = serde_json::to_value(&rt.script_state(&id, &|_| String::new())[DOOR]).unwrap();
    let timer = &state["timers"][0];
    assert_eq!(timer["every"], 1.0, "{state}");
    assert_eq!(timer["calls_left"], 1, "{state}");
    assert_eq!(timer["args"], json!([3.0]), "{state}");
}

#[test]
fn big_memory_is_cut_to_the_cap_newest_first_and_says_so() {
    let mut project = Project::new("Grande");
    let mut box_ = Entity::new("Caixa", None);
    box_.scripts = vec![ScriptRef::new("scripts/caixa.luau")];
    project.scenes[0].entities.push(box_);
    let report = simulate(
        &project,
        &[("scripts/caixa.luau", BIG_SOURCE)],
        json!({"seconds": 0.5, "samples": 4,
               "watch": [{"id": "Caixa", "fields": ["state"]}]}),
    );
    let samples = &report.watched[0].samples;
    assert_eq!(samples.len(), 4);
    // The final state comes first: part of its memory fits, and it says it lost the rest.
    let end = samples[3]
        .state
        .as_ref()
        .expect("the final state keeps what fits");
    let kept = end["scripts/caixa.luau"].memory.len();
    assert!((1..12).contains(&kept), "{kept}");
    assert!(samples[3].truncated);
    // Nothing is left for the others.
    assert!(
        samples[..3]
            .iter()
            .all(|s| s.state.is_none() && s.truncated)
    );
    assert_eq!(report.truncated.get("state"), Some(&4));
    let written = serde_json::to_string(&report.watched).unwrap();
    assert!(written.len() < MAX_STATE_BYTES + 2048, "{}", written.len());
    let first = serde_json::to_value(&samples[0]).unwrap();
    assert_eq!(first["truncated"], true);
    assert!(first.get("state").is_none());
}

#[test]
fn every_objects_final_state_is_fitted_before_any_earlier_sample() {
    const SMALL: &str = "scripts/pequeno.luau";
    const BIG: &str = "scripts/caixa.luau";
    let small = r#"local M = {}
M.state = { t = "" }
function M.on_start(self)
    self.state.t = string.rep("y", 300)
end
return M
"#;
    let mut project = Project::new("Dois");
    let mut little = Entity::new("Pequeno", None);
    little.scripts = vec![ScriptRef::new(SMALL)];
    let mut box_ = Entity::new("Caixa", None);
    box_.scripts = vec![ScriptRef::new(BIG)];
    project.scenes[0].entities.extend([little, box_]);
    // The small one first, with 40 samples: listed object by object, its earlier samples would
    // take the room the box's final state has.
    let report = simulate(
        &project,
        &[(SMALL, small), (BIG, BIG_SOURCE)],
        json!({"seconds": 1, "samples": 40,
               "watch": [{"id": "Pequeno", "fields": ["state"]},
                         {"id": "Caixa", "fields": ["state"]}]}),
    );
    let (little, big) = (&report.watched[0].samples, &report.watched[1].samples);
    assert_eq!((little.len(), big.len()), (40, 40));
    let end = little.last().unwrap();
    assert!(end.state.is_some() && !end.truncated);
    // The box's final state keeps all that fits after the other final state: 8 of its 12
    // texts of 4000 bytes.
    let end = big.last().unwrap();
    let kept = end.state.as_ref().unwrap()[BIG].memory.len();
    assert!((7..12).contains(&kept), "{kept}");
    assert!(end.truncated);
    assert!(big[..39].iter().all(|s| s.state.is_none() && s.truncated));
    assert!(
        little[..39]
            .iter()
            .any(|s| s.state.is_none() && s.truncated)
    );
    let cut = little.iter().chain(big).filter(|s| s.truncated).count();
    assert_eq!(report.truncated.get("state"), Some(&cut));
    // The states together stay within the cap (the 80 samples' other fields are apart).
    let states: usize = little
        .iter()
        .chain(big)
        .filter_map(|s| s.state.as_ref())
        .map(|state| serde_json::to_string(state).unwrap().len())
        .sum();
    assert!(states <= MAX_STATE_BYTES, "{states}");
}

#[test]
fn each_earlier_sample_is_cut_to_its_share_as_it_is_taken() {
    const BIG: &str = "scripts/caixa.luau";
    // Twelve texts of 2000 bytes, emptied before the end: the final state is small, and only
    // the share of each earlier sample bounds them.
    let source = r#"local M = {}
local NAMES = { "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l" }
M.state = { a = "", b = "", c = "", d = "", e = "", f = "", g = "", h = "", i = "", j = "", k = "", l = "" }
function M.on_start(self)
    for _, name in NAMES do
        self.state[name] = string.rep("x", 2000)
    end
    self:after(0.45, M.limpar)
end
function M.limpar(self)
    for _, name in NAMES do
        self.state[name] = ""
    end
end
return M
"#;
    let mut project = Project::new("Fatias");
    let mut box_ = Entity::new("Caixa", None);
    box_.scripts = vec![ScriptRef::new(BIG)];
    project.scenes[0].entities.push(box_);
    let report = simulate(
        &project,
        &[(BIG, source)],
        json!({"seconds": 0.5, "samples": 4,
               "watch": [{"id": "Caixa", "fields": ["state"]}]}),
    );
    let samples = &report.watched[0].samples;
    assert_eq!(samples.len(), 4);
    // Three samples before the final state: each keeps at most a third of the cap, though the
    // report had room for more.
    let share = MAX_STATE_BYTES.div_ceil(3);
    for sample in &samples[..3] {
        let state = sample.state.as_ref().expect("part of the memory fits");
        let kept = state[BIG].memory.len();
        assert!((1..12).contains(&kept), "{kept}");
        assert!(serde_json::to_string(state).unwrap().len() <= share);
        assert!(sample.truncated);
    }
    let end = &samples[3];
    assert_eq!(end.state.as_ref().unwrap()[BIG].memory.len(), 12);
    assert!(!end.truncated);
    assert_eq!(report.truncated.get("state"), Some(&3));
}

#[test]
fn the_steps_wall_time_is_reported_by_phase_and_no_check_compares_it() {
    let (project, _, _) = project();
    let files = [(DOOR, DOOR_SOURCE)];
    let request = json!({"seconds": 1, "check_replay": true, "check_vm_reset": true});
    let first = simulate(&project, &files, request.clone());
    let second = simulate(&project, &files, request);
    for report in [&first, &second] {
        assert!(report.replay.as_ref().unwrap().identical);
        assert!(report.vm_reset.as_ref().unwrap().identical);
        let times = serde_json::to_value(report.step_ms.as_ref().unwrap()).unwrap();
        // Only this run's steps: the copies of the checks keep their own.
        assert_eq!(times["steps"], 60);
        for phase in PHASE_NAMES {
            let (avg, max) = (
                times[phase]["avg"].as_f64().unwrap(),
                times[phase]["max"].as_f64().unwrap(),
            );
            assert!(avg >= 0. && max >= avg, "{phase}: {times}");
        }
        assert!(times["total"]["max"].as_f64().unwrap() > 0., "{times}");
        let total = times["total"]["avg"].as_f64().unwrap();
        assert!(times["logic"]["avg"].as_f64().unwrap() <= total + 0.001);
        // The door's timers run Luau: the scripts' phase has time, within the logic's.
        assert!(times["scripts"]["max"].as_f64().unwrap() > 0., "{times}");
        assert!(
            times["scripts"]["avg"].as_f64().unwrap()
                <= times["logic"]["avg"].as_f64().unwrap() + 0.001,
            "{times}"
        );
    }
    assert_eq!(first.state_hash, second.state_hash);
}

#[test]
fn the_wheel_taps_an_action_bound_to_it_and_otherwise_turns_the_wheel() {
    let source = r#"local M = {}
function M.on_step(self)
    if input.wheel() ~= 0 then
        self.attr.Roda += input.wheel()
    end
end
function M.on_input(self, action, phase)
    self.attr.Registro ..= action .. ":" .. phase .. " "
end
return M
"#;
    let mut project = Project::new("Roda");
    project
        .input_bindings
        .insert("aproximar".into(), "WheelUp".into());
    project
        .input_labels
        .insert("aproximar".into(), "Aproximar".into());
    let mut reader = Entity::new("Leitor", None);
    reader.attributes.insert("Roda".into(), Value::Number(0.));
    reader
        .attributes
        .insert("Registro".into(), Value::Text(String::new()));
    reader.scripts = vec![ScriptRef::new("scripts/leitor.luau")];
    project.scenes[0].entities.push(reader);
    let files = [("scripts/leitor.luau", source)];
    let report = simulate(
        &project,
        &files,
        json!({"seconds": 0.5, "watch": ["Leitor"], "check_replay": true,
               "inputs": [{"type": "wheel", "at": 0.1, "value": 2},
                          {"type": "wheel", "at": 0.2, "value": -1.5}]}),
    );
    let attributes = report.watched[0].samples[0].attributes.as_ref().unwrap();
    // Up is bound: the action is pressed and released in one step, and the wheel stays
    // still. Down is not: it turns the wheel the script reads (and a camera's zoom).
    assert_eq!(
        attributes["Registro"],
        Value::Text("Aproximar:pressed Aproximar:released ".into())
    );
    assert_eq!(attributes["Roda"], Value::Number(-1.5));
    assert!(report.replay.unwrap().identical);
    // A wheel that is not a finite number is refused before the run.
    let request = serde_json::from_value(json!({"seconds": 0.5,
        "inputs": [{"type": "wheel", "at": 0.1, "value": 1e39}]}))
    .unwrap();
    let Err(refused) = headless::run_with_scripts(&project, sources(&files), &request) else {
        panic!("a wheel of 1e39 runs");
    };
    assert!(refused.contains("wheel"), "{refused}");
}

#[test]
fn a_files_cost_starts_again_when_a_reload_renews_it_or_a_module_it_requires() {
    const LAMP: &str = "Pista/lampada.luau";
    const HELPER: &str = "Pista/ajuda.luau";
    let door = "local M = {}\nfunction M.on_step(self)\nend\nreturn M\n";
    let lamp = "local H = require(\"./ajuda\")\nlocal M = {}\n\
                function M.on_step(self)\n    local _ = H.passo\nend\nreturn M\n";
    let helper = "local H = {}\nH.passo = 1\nreturn H\n";
    let mut project = Project::new("Custo");
    for (name, path) in [("Porta", DOOR), ("Lâmpada", LAMP)] {
        let mut entity = Entity::new(name, None);
        entity.scripts = vec![ScriptRef::new(path)];
        project.scenes[0].entities.push(entity);
    }
    let files = |door: &str, helper: &str| sources(&[(DOOR, door), (LAMP, lamp), (HELPER, helper)]);
    let options = RuntimeOptions {
        scripts: files(door, helper),
        ..Default::default()
    };
    let mut rt = Runtime::with_options(&project, &project.start_scene, options).unwrap();
    let steps = |rt: &Runtime| -> Vec<(String, u64)> {
        rt.script_costs()
            .into_iter()
            .map(|cost| (cost.path, cost.steps))
            .collect()
    };
    step(&mut rt, 10);
    assert_eq!(steps(&rt), [(LAMP.into(), 10), (DOOR.into(), 10)]);
    // The same texts again renew nothing: the counts go on.
    let report = rt.reload_scripts(files(door, helper));
    assert!(report.reloaded.is_empty(), "{report:?}");
    // A new text of the door: its cost starts again, the lamp's goes on.
    let fixed = "local M = {}\nfunction M.on_step(self)\n    local _ = 1\nend\nreturn M\n";
    let report = rt.reload_scripts(files(fixed, helper));
    assert_eq!(report.reloaded, [DOOR]);
    assert_eq!(steps(&rt), [(LAMP.into(), 10)]);
    step(&mut rt, 3);
    assert_eq!(steps(&rt), [(LAMP.into(), 13), (DOOR.into(), 3)]);
    // A new text of the module the lamp requires renews the lamp.
    let report = rt.reload_scripts(files(fixed, "local H = {}\nH.passo = 2\nreturn H\n"));
    assert_eq!(report.reloaded, [HELPER]);
    assert_eq!(steps(&rt), [(DOOR.into(), 3)]);
    step(&mut rt, 2);
    assert_eq!(steps(&rt), [(LAMP.into(), 2), (DOOR.into(), 5)]);
    // As oxy_simulate and the editor's live read report it.
    let times = headless::script_times(&rt);
    assert_eq!(times.len(), 2);
    assert_eq!((times[0].path.as_str(), times[0].steps), (LAMP, 2));
}

#[test]
fn the_live_read_finds_an_object_or_a_copy_of_the_running_scene_and_refuses_shared_names() {
    const MAKER: &str = "Pista/fonte.luau";
    const BOX: &str = "scripts/caixa.luau";
    // The source makes two copies and keeps the first; the copies keep their order and tick,
    // and the first one removes itself after 0.2 s.
    let maker = r#"local M = {}
M.state = { ordem = 0, alvo = param.object() }
function M.on_start(self)
    if self.attr.Copia then
        self.state.ordem = self.attr.Ordem
        self:every(0.5, M.tique)
        if self.attr.Ordem == 1 then
            self:after(0.2, M.sumir)
        end
        return
    end
    self.state.alvo = self:clone({ attributes = { Copia = true, Ordem = 1 } })
    self:clone({ attributes = { Copia = true, Ordem = 2 } })
end
function M.tique(self)
end
function M.sumir(self)
    self:destroy()
end
return M
"#;
    let mut project = Project::new("Ao vivo");
    let mut source = Entity::new("Fonte", None);
    source.attributes.insert("Copia".into(), Value::Bool(false));
    source.attributes.insert("Ordem".into(), Value::Number(0.));
    source.scripts = vec![ScriptRef::new(MAKER)];
    let mut big = Entity::new("Caixa", None);
    big.scripts = vec![ScriptRef::new(BOX)];
    let source_id = source.id.clone();
    project.scenes[0].entities.extend([source, big]);
    let options = RuntimeOptions {
        scripts: sources(&[(MAKER, maker), (BOX, BIG_SOURCE)]),
        ..Default::default()
    };
    let mut rt = Runtime::with_options(&project, &project.start_scene, options).unwrap();
    step(&mut rt, 3);
    // The source by its name: the copy it keeps, named by the running scene.
    let read = headless::object_state(&rt, "Fonte").unwrap();
    assert_eq!(read.entity.id, source_id);
    assert_eq!(read.entity.name, "Fonte");
    assert!((read.time - rt.time).abs() < 1e-12);
    assert!(!read.truncated);
    let answer = serde_json::to_value(&read).unwrap();
    let first = answer["state"][MAKER]["memory"]["alvo"].clone();
    assert_eq!(first["name"], "Fonte (cópia)", "{answer}");
    let first = first["id"].as_str().unwrap().to_owned();
    assert!(answer.get("truncated").is_none());
    // Its script's cost, since the test began.
    assert_eq!(read.script_time.len(), 1, "{answer}");
    assert_eq!(read.script_time[0].path, MAKER);
    assert!(read.script_time[0].steps >= 1, "{answer}");
    // The copies share a name: refused, with their IDs, as everywhere a name is ambiguous.
    let copies: Vec<Id> = rt
        .scene()
        .entities
        .iter()
        .filter(|e| e.name == "Fonte (cópia)")
        .map(|e| e.id.clone())
        .collect();
    assert_eq!(copies.len(), 2);
    let refused = headless::object_state(&rt, "Fonte (cópia)").unwrap_err();
    assert!(
        refused.starts_with("entity: há 2 objetos chamados \"Fonte (cópia)\""),
        "{refused}"
    );
    assert!(
        copies.iter().all(|id| refused.contains(id.as_str())),
        "{refused}"
    );
    // A copy by its ID: its memory and its timers.
    let second = copies.iter().find(|id| **id != first).unwrap();
    let copy = serde_json::to_value(headless::object_state(&rt, second).unwrap()).unwrap();
    assert_eq!(copy["entity"]["name"], "Fonte (cópia)");
    assert_eq!(copy["state"][MAKER]["memory"]["ordem"], 2.0, "{copy}");
    let timers = copy["state"][MAKER]["timers"].as_array().unwrap();
    assert_eq!(timers.len(), 1, "{copy}");
    assert_eq!(
        (&timers[0]["function"], &timers[0]["every"]),
        (&json!("tique"), &json!(0.5))
    );
    // Unknown names are refused by the scene they were looked for in.
    let refused = headless::object_state(&rt, "Nada").unwrap_err();
    assert_eq!(
        refused,
        format!(
            "entity: \"Nada\" não é o ID nem o nome de um objeto da cena {}",
            rt.scene().name
        )
    );
    // Big memory: what fits in the cap, and it says it was cut.
    let cut = headless::object_state(&rt, "Caixa").unwrap();
    assert!(cut.truncated);
    let kept = cut.state[BOX].memory.len();
    assert!((1..12).contains(&kept), "{kept}");
    let written = serde_json::to_string(&cut).unwrap();
    assert!(written.len() < MAX_STATE_BYTES + 1024, "{}", written.len());
    assert_eq!(serde_json::to_value(&cut).unwrap()["truncated"], true);
    // The first copy removed itself: the source's value no longer names it by its ID, and the
    // copy itself is not found any more.
    step(&mut rt, 15);
    assert!(rt.scene().entity(&first).is_none());
    let answer = serde_json::to_value(headless::object_state(&rt, "Fonte").unwrap()).unwrap();
    assert_eq!(
        answer["state"][MAKER]["memory"]["alvo"],
        json!({"id": first, "name": "objeto removido"})
    );
    assert!(headless::object_state(&rt, &first).is_err());
    // The one copy left is found by its name now.
    let left = headless::object_state(&rt, "Fonte (cópia)").unwrap();
    assert_eq!(&left.entity.id, second);
}
