//! The guide's recipes in Luau (examples/guia-scripts, design §10 of 0.7): Primeira mensagem,
//! Porta com chave, Carta e energia, Ataque por marcador, Passagem entre cenas, Menu de pausa
//! and Recorde salvo, with the objects and IDs of the node recipes and their logic in scripts.
//! 02, 03 and 04 were built through the MCP, the others from the node projects by a one-off
//! program (the graphs cleared, the scripts attached). Each plays as its node recipe does and as
//! tests/fixtures/receitas-esperadas.json keeps it, repeats itself and keeps nothing in its VM.
use crate::expected;
use oxy_core::{
    command,
    document::{Layout, Project, Value, new_id},
    guide_recipes,
    headless::{self, SimulationReport, SimulationRequest},
    persistence,
    runtime::{FIXED_DT, InputFrame, LogLevel, Runtime, RuntimeOptions},
    save::{SaveRequest, SaveSlot},
    script::{self, ScriptSources},
};
use serde_json::json;
use std::{path::Path, sync::Arc};

/// Each script recipe's folder, which is its key, and the key of the node recipe it redoes,
/// in the order of `guide_recipes::script_recipes`.
const RECIPES: [(&str, &str); 7] = [
    ("01-primeira-mensagem", "01-primeiro-comportamento"),
    ("02-porta-com-chave", "02-porta-com-chave"),
    ("03-carta-e-energia", "03-carta-e-energia"),
    ("04-ataque-por-marcador", "04-ataque-por-marcador"),
    ("05-passagem-entre-cenas", "05-passagem-entre-cenas"),
    ("13-menu-de-pausa", "13-menu-de-pausa"),
    ("14-recorde-salvo", "14-recorde-salvo"),
];
const MESSAGE: &str = "01-primeira-mensagem";
const DOOR: &str = "02-porta-com-chave";
const CARD: &str = "03-carta-e-energia";
const ATTACK: &str = "04-ataque-por-marcador";
const PASSAGE: &str = "05-passagem-entre-cenas";
const PAUSE: &str = "13-menu-de-pausa";
const RECORD: &str = "14-recorde-salvo";

/// The node recipe `key`'s project.
fn node_recipe(key: &str) -> Project {
    let (index, _) = guide_recipes::recipe(key).unwrap();
    guide_recipes::load(index).unwrap()
}

fn id(n: u32) -> String {
    format!("02000000-0000-4000-8000-{n:012x}")
}
fn run(project: &Project, sources: ScriptSources) -> Runtime {
    let options = RuntimeOptions {
        scripts: Arc::new(sources),
        ..Default::default()
    };
    Runtime::with_options(project, &project.start_scene, options).unwrap()
}
fn value(runtime: &Runtime, n: u32, attribute: &str) -> Value {
    runtime.scene().entity(&id(n)).unwrap().attributes[attribute].clone()
}
fn ticks(runtime: &mut Runtime, n: usize) {
    for _ in 0..n {
        runtime.advance(FIXED_DT, &InputFrame::default());
    }
}
fn collider_on(runtime: &Runtime, n: u32) -> bool {
    let entity = runtime.scene().entity(&id(n)).unwrap();
    entity.collider.as_ref().unwrap().enabled
}

#[test]
fn script_recipes_are_projects_in_folders_with_the_objects_of_their_node_recipes() {
    let recipes = guide_recipes::script_recipes();
    assert_eq!(recipes.len(), RECIPES.len());
    for (index, (folder, nodes)) in RECIPES.into_iter().enumerate() {
        assert_eq!(recipes[index].key, folder);
        let node = guide_recipes::recipe(nodes).unwrap().1;
        assert_eq!(recipes[index].title, node.title);
        let (p, sources) = guide_recipes::load_script_recipe(folder).unwrap();
        assert_eq!(p.layout, Layout::Tree, "{folder}");
        // The same objects by ID, name and parent: what reads the node recipe's objects, as
        // the native guide checks do, reads these.
        let objects = |p: &Project| -> Vec<(String, String, Option<String>)> {
            p.scenes
                .iter()
                .flat_map(|s| &s.entities)
                .map(|e| (e.id.clone(), e.name.clone(), e.parent.clone()))
                .collect()
        };
        assert_eq!(objects(&p), objects(&node_recipe(nodes)));
        assert!(
            p.scenes
                .iter()
                .flat_map(|s| &s.entities)
                .all(|e| e.graph.nodes.is_empty()),
            "{folder} não tem lógica de nós"
        );
        // The scripts it carries are the files of its folder, each attached, loading without
        // warnings and naming only what the project has.
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/guia-scripts")
            .join(folder);
        assert_eq!(
            persistence::load_project(&root.join(persistence::PROJECT_FILE)).unwrap(),
            p
        );
        assert_eq!(persistence::load_scripts(&root).unwrap(), sources);
        let paths: Vec<&str> = sources.files.keys().map(String::as_str).collect();
        assert_eq!(
            script::attached_paths(&p).into_iter().collect::<Vec<_>>(),
            paths
        );
        for report in script::check_loading(&sources, paths.iter().copied(), |_| true) {
            assert!(
                report.error.is_none() && report.warnings.is_empty(),
                "{report:?}"
            );
        }
        let lint = script::lint(&sources, paths.iter().copied(), Some(&p));
        assert!(lint.is_empty(), "{lint:?}");
        assert!(command::warnings(&p).is_empty(), "{folder}");
        let missing = persistence::script_warnings(&p, &root);
        assert!(missing.is_empty(), "{missing:?}");
    }
}

/// What a person does in each recipe, as oxy_simulate takes it: press K twice, holding it the
/// second time; walk into the door's area with the key and without it; click the card twice;
/// attack three times; walk into the passage; pause, continue, restart and quit; reach the
/// finish with no record, a slower one and a faster one. Each play has the name its results are
/// kept under and what its runs have to reach, so that a play missing its branch in both
/// versions fails rather than comparing two runs that skipped it.
fn plays() -> Vec<(&'static str, &'static str, serde_json::Value, Expect)> {
    let walk = json!([
        { "type": "press", "at": 0, "action": "mover_direita" },
        { "type": "release", "at": 2, "action": "mover_direita" }
    ]);
    let door = json!([
        { "id": "Porta", "fields": ["visible"] },
        { "id": "Personagem", "fields": ["position", "attributes"] }
    ]);
    let menu = json!([
        { "id": "Menu de pausa", "fields": ["visible"] },
        { "id": "Personagem", "fields": ["position"] }
    ]);
    // The Placar's texts: the node recipe also keeps the start in its Início, which the script
    // keeps in its memory.
    let record = |save: Option<f64>| {
        let mut play = json!({
            "seconds": 2.5,
            "inputs": [
                { "type": "press", "at": 0, "action": "mover_direita" },
                { "type": "release", "at": 2.2, "action": "mover_direita" }
            ],
            "watch": [{ "id": "Placar", "fields": ["attributes"], "attributes": ["Tempo", "Recorde"] }],
            "samples_at": [0.1, 1, 2]
        });
        if let Some(best) = save {
            play["save"] = json!({ "Melhor tempo · Fase 1": best });
        }
        play
    };
    vec![
        (
            MESSAGE,
            "mensagem duas vezes",
            json!({
                "seconds": 1.5,
                "inputs": [
                    { "type": "press", "at": 0.2, "action": "Mostrar mensagem" },
                    { "type": "release", "at": 0.4, "action": "Mostrar mensagem" },
                    { "type": "press", "at": 0.8, "action": "Mostrar mensagem" }
                ],
                "watch": [{ "id": "Objeto responsável", "fields": ["visible"] }]
            }),
            |r| assert_eq!(r.logs.len(), 2, "{:?}", r.logs),
        ),
        (
            PASSAGE,
            "passagem",
            json!({
                "seconds": 2.5,
                "inputs": walk,
                "watch": [{ "id": "Personagem", "fields": ["position"] }],
                "samples_at": [0.5, 1]
            }),
            |r| assert_eq!(r.scene_changes.len(), 1, "{:?}", r.scene_changes),
        ),
        (
            PAUSE,
            "pausar, continuar e reiniciar",
            json!({
                "seconds": 3,
                "inputs": [
                    { "type": "press", "at": 0, "action": "mover_direita" },
                    { "type": "escape", "at": 0.3 },
                    { "type": "click", "at": 0.8, "entity": "Botão de continuar" },
                    { "type": "release", "at": 1, "action": "mover_direita" },
                    { "type": "escape", "at": 1.3 },
                    { "type": "escape", "at": 1.6 },
                    { "type": "escape", "at": 2 },
                    { "type": "click", "at": 2.3, "entity": "Botão de reiniciar" }
                ],
                "watch": menu,
                "samples_at": [0.5, 1, 1.5, 1.8, 2.2, 2.5]
            }),
            // Esc pauses and Continuar resumes; Esc pauses and Esc resumes; Esc pauses again
            // and Reiniciar resumes with a restart. The game plays on to the end.
            |r| {
                let paused: Vec<bool> = r.pauses.iter().map(|p| p.paused).collect();
                assert_eq!(
                    paused,
                    [true, false, true, false, true, false],
                    "{:?}",
                    r.pauses
                );
                assert!((r.pauses[1].time - 0.8).abs() < 0.05, "{:?}", r.pauses);
                assert!((r.pauses[5].time - 2.3).abs() < 0.05, "{:?}", r.pauses);
                assert!(r.stopped_at.is_none(), "{:?}", r.stopped_at);
            },
        ),
        (
            PAUSE,
            "pausar e sair",
            json!({
                "seconds": 1.5,
                "inputs": [
                    { "type": "escape", "at": 0.3 },
                    { "type": "click", "at": 0.6, "entity": "Botão de sair" }
                ],
                "watch": menu
            }),
            // Sair do jogo ends the run at the click.
            |r| {
                let stopped = r.stopped_at.as_ref().expect("Sair do jogo para o jogo");
                assert_eq!(stopped.reason, "quit");
                assert!((stopped.time - 0.6).abs() < 0.05, "{stopped:?}");
            },
        ),
        // No record, a slower one that falls and a faster one that stays.
        (RECORD, "sem recorde", record(None), saves_the_record),
        (
            RECORD,
            "recorde mais lento",
            record(Some(99.)),
            saves_the_record,
        ),
        (
            RECORD,
            "recorde mais rápido",
            record(Some(0.5)),
            keeps_the_record,
        ),
        (
            DOOR,
            "com a chave",
            json!({ "seconds": 2.5, "inputs": walk, "watch": door, "samples_at": [0.5, 1, 1.5, 2] }),
            no_check,
        ),
        (
            DOOR,
            "sem a chave",
            json!({
                "seconds": 2.5,
                "setup": [{
                    "op": "set_attribute",
                    "entity": "Personagem",
                    "name": "Chave",
                    "value": { "Bool": false }
                }],
                "inputs": walk,
                "watch": door,
                "samples_at": [0.5, 1, 1.5, 2]
            }),
            no_check,
        ),
        (
            CARD,
            "carta duas vezes",
            json!({
                "seconds": 1.5,
                "inputs": [
                    { "type": "click", "at": 0.5, "entity": "Carta Raio" },
                    { "type": "click", "at": 1, "entity": "Carta Raio" }
                ],
                "watch": [
                    { "id": "Estado da partida", "fields": ["attributes"] },
                    { "id": "Alvo", "fields": ["attributes"] }
                ],
                "samples_at": [0.25, 0.75, 1.25]
            }),
            no_check,
        ),
        (
            ATTACK,
            "três ataques",
            json!({
                "seconds": 3.5,
                "inputs": [
                    { "type": "press", "at": 0.1, "action": "Atacar" },
                    { "type": "release", "at": 1.2, "action": "Atacar" },
                    { "type": "press", "at": 1.5, "action": "Atacar" },
                    { "type": "release", "at": 1.6, "action": "Atacar" },
                    { "type": "press", "at": 2.5, "action": "Atacar" }
                ],
                "watch": [
                    { "id": "Alvo", "fields": ["attributes"] },
                    { "id": "Braço", "fields": ["rotation"] }
                ],
                "sample_every": 0.05
            }),
            no_check,
        ),
    ]
}

/// What both runs of a play have to reach.
type Expect = fn(&SimulationReport);

fn no_check(_: &SimulationReport) {}
/// The finish with no saved record, or a slower one: the time is saved and nothing printed.
fn saves_the_record(r: &SimulationReport) {
    assert_eq!(r.saves.len(), 1, "{:?}", r.saves);
    assert!(r.logs.is_empty(), "{:?}", r.logs);
}
/// The finish slower than the saved record: it is kept, nothing saved, and the log says so.
fn keeps_the_record(r: &SimulationReport) {
    assert!(r.saves.is_empty(), "{:?}", r.saves);
    assert_eq!(r.logs.len(), 1, "{:?}", r.logs);
}

#[test]
fn each_script_recipe_plays_as_its_node_recipe_repeats_itself_and_keeps_nothing_in_its_vm() {
    for (folder, _) in RECIPES {
        assert!(plays().iter().any(|(key, ..)| *key == folder), "{folder}");
    }
    for (key, name, mut request, expect) in plays() {
        request["actions"] = json!("none");
        request["check_replay"] = json!(true);
        request["check_vm_reset"] = json!(true);
        let request: SimulationRequest = serde_json::from_value(request).unwrap();
        let plain = SimulationRequest {
            check_replay: false,
            check_vm_reset: false,
            ..request.clone()
        };
        let (_, nodes) = RECIPES
            .into_iter()
            .find(|(folder, _)| *folder == key)
            .unwrap();
        let nodes = headless::simulate(&node_recipe(nodes), &plain).unwrap();
        // Each play reaches what it is meant to, so comparing it means something.
        expect(&nodes);
        let (p, sources) = guide_recipes::load_script_recipe(key).unwrap();
        let (scripted, _) = headless::run_with_scripts(&p, Arc::new(sources), &request).unwrap();
        assert!(
            scripted.script_errors.is_empty(),
            "{:?}",
            scripted.script_errors
        );
        expect(&scripted);
        expected::assert_kept(
            "receitas-esperadas.json",
            &format!("{key}: {name}"),
            &scripted,
        );
        let replay = scripted.replay.as_ref().unwrap();
        assert!(replay.identical, "{replay:?}");
        let reset = scripted.vm_reset.as_ref().unwrap();
        assert!(reset.identical, "{reset:?}");
        // Sair do jogo ends the run where it asked.
        let seconds = scripted
            .stopped_at
            .as_ref()
            .map_or(request.seconds, |s| s.time);
        assert_eq!(replay.steps, (seconds * 60.).round() as usize, "{key}");
        assert_eq!(reset.steps, replay.steps);
        assert_eq!(nodes.watched, scripted.watched, "{key}");
        assert_eq!(nodes.events, scripted.events, "{key}");
        assert_eq!(nodes.ui, scripted.ui, "{key}");
        assert_eq!(nodes.sounds, scripted.sounds, "{key}");
        assert_eq!(nodes.final_scene, scripted.final_scene, "{key}");
        assert_eq!(nodes.scene_changes, scripted.scene_changes, "{key}");
        assert_eq!(nodes.paused, scripted.paused, "{key}");
        assert_eq!(nodes.pauses, scripted.pauses, "{key}");
        assert_eq!(nodes.variables, scripted.variables, "{key}");
        assert_eq!(nodes.saves, scripted.saves, "{key}");
        assert_eq!(nodes.save, scripted.save, "{key}");
        assert_eq!(
            nodes.stopped_at.as_ref().map(|s| (s.time, s.reason)),
            scripted.stopped_at.as_ref().map(|s| (s.time, s.reason)),
            "{key}"
        );
        // A script's print says, after its object's name, what the node's message said.
        assert_eq!(nodes.logs.len(), scripted.logs.len(), "{:?}", scripted.logs);
        for (node, script) in nodes.logs.iter().zip(&scripted.logs) {
            assert_eq!(node.time, script.time);
            assert!(script.text.ends_with(&node.text), "{script:?}");
            assert!(script.script.is_some(), "{script:?}");
        }
    }
}

#[test]
fn doorway_in_luau_reads_the_entrant_key_and_keeps_invalid_visitors_out() {
    for valid in [false, true] {
        let (mut p, sources) = guide_recipes::load_script_recipe(DOOR).unwrap();
        let e = p.scenes[0].entity_mut(&id(210)).unwrap();
        e.attributes.insert("Chave".into(), Value::Bool(valid));
        e.transform.position = [1.3, 0., 0.];
        let mut r = run(&p, sources);
        ticks(&mut r, 2);
        let door = r.scene().entity(&id(211)).unwrap();
        assert_eq!(door.collider.as_ref().unwrap().enabled, !valid);
        assert_eq!(door.visible, !valid);
        assert_eq!(value(&r, 210, "Chave"), Value::Bool(valid));
        let refused = r.logs.iter().any(|l| l.text.contains("exige uma chave"));
        assert_eq!(refused, !valid, "{:?}", r.logs);
    }
}

#[test]
fn card_in_luau_spends_only_when_the_energy_is_enough() {
    let (p, sources) = guide_recipes::load_script_recipe(CARD).unwrap();
    let mut r = run(&p, sources);
    r.click(&id(312));
    ticks(&mut r, 1);
    assert_eq!(value(&r, 310, "Energia"), Value::Number(1.));
    assert_eq!(value(&r, 311, "Vida"), Value::Number(30.));
    r.click(&id(312));
    ticks(&mut r, 1);
    assert_eq!(value(&r, 310, "Energia"), Value::Number(1.));
    assert_eq!(value(&r, 311, "Vida"), Value::Number(30.));
    assert!(
        r.logs
            .iter()
            .any(|l| l.text.contains("Energia insuficiente"))
    );
}

#[test]
fn attack_in_luau_opens_and_closes_one_activation_per_marker() {
    let (p, sources) = guide_recipes::load_script_recipe(ATTACK).unwrap();
    let mut r = run(&p, sources);
    let input = InputFrame {
        pressed: [id(402)].into(),
        ..Default::default()
    };
    for life in [85., 70., 55.] {
        r.advance(FIXED_DT, &input);
        ticks(&mut r, 5);
        assert!(!collider_on(&r, 413));
        ticks(&mut r, 5);
        assert!(collider_on(&r, 413));
        ticks(&mut r, 5);
        assert_eq!(value(&r, 414, "Vida"), Value::Number(life));
        ticks(&mut r, 35);
        // The timer closed the area, and the target that stayed in it was hit once.
        assert_eq!(value(&r, 414, "Vida"), Value::Number(life));
        assert!(!collider_on(&r, 413));
        assert_eq!(r.pending_tasks(), 0);
        assert_eq!(r.retained_counts()[0], 0);
    }
    assert!(r.logs.is_empty(), "{:?}", r.logs);
}

fn walk_right(runtime: &mut Runtime, n: usize) {
    let input = InputFrame {
        held: ["mover_direita".into()].into(),
        ..Default::default()
    };
    for _ in 0..n {
        runtime.advance(FIXED_DT, &input);
    }
}
/// Neither an error of a script nor a node interrupted.
fn clean(runtime: &Runtime) -> bool {
    !runtime
        .logs
        .iter()
        .any(|l| l.level == LogLevel::Error || l.text.contains("interrompido"))
}

#[test]
fn first_message_in_luau_writes_once_per_press_of_its_action() {
    // The action of the node recipe, with its ID from format 2.
    const SHOW: &str = "aa93589e-96fd-4472-a624-f0489d382c8a";
    let (p, sources) = guide_recipes::load_script_recipe(MESSAGE).unwrap();
    assert_eq!(p.input_labels[SHOW], "Mostrar mensagem");
    assert_eq!(p.input_bindings[SHOW], "K");
    let mut r = run(&p, sources);
    let held = InputFrame {
        held: [SHOW.into()].into(),
        ..Default::default()
    };
    let pressed = InputFrame {
        pressed: [SHOW.into()].into(),
        ..held.clone()
    };
    let released = InputFrame {
        released: [SHOW.into()].into(),
        ..Default::default()
    };
    for presses in 1..=2 {
        r.advance(FIXED_DT, &pressed);
        // Holding K does not write it again, nor does letting it go.
        for _ in 0..30 {
            r.advance(FIXED_DT, &held);
        }
        r.advance(FIXED_DT, &released);
        ticks(&mut r, 5);
        assert_eq!(r.logs.len(), presses, "{:?}", r.logs);
    }
    for line in &r.logs {
        assert!(
            line.text.ends_with("Minha primeira ação funciona!"),
            "{line:?}"
        );
        let at = line.script.as_ref().unwrap();
        assert_eq!(at.path, "mensagem.luau");
    }
}

#[test]
fn passage_in_luau_opens_destino_by_its_name_and_cancels_old_work() {
    let (mut p, sources) = guide_recipes::load_script_recipe(PASSAGE).unwrap();
    p.scenes[0].entity_mut(&id(510)).unwrap().transform.position = [3., 0., 0.];
    let mut r = run(&p, sources.clone());
    ticks(&mut r, 2);
    assert_eq!(r.scene_id(), id(502));
    assert_eq!(r.pending_tasks(), 0);
    assert_eq!(r.retained_counts()[0], 0);
    assert!(clean(&r), "{:?}", r.logs);
    // The script names the scene, where the node kept its ID: the check finds Destino, and
    // warns of it once the scene has another name.
    let paths = ["passagem.luau"];
    assert!(script::lint(&sources, paths, Some(&p)).is_empty());
    p.scenes[1].name = "Segunda cena".into();
    let lint = script::lint(&sources, paths, Some(&p));
    assert!(format!("{lint:?}").contains("Destino"), "{lint:?}");
}

#[test]
fn pause_menu_in_luau_opens_with_the_game_pause_and_resumes_restarts_and_quits() {
    let (p, sources) = guide_recipes::load_script_recipe(PAUSE).unwrap();
    let mut r = run(&p, sources);
    let shown = |r: &Runtime| r.scene().entity(&id(610)).unwrap().visible;
    let x = |r: &Runtime| r.scene().entity(&id(616)).unwrap().transform.position[0];
    // on_pause in a script of the scene is its pause menu, as the node event was.
    assert!(r.has_pause_menu() && !shown(&r));
    walk_right(&mut r, 20);
    let walked = x(&r);
    assert!(walked > -2.5, "{walked}");
    r.toggle_game_pause();
    ticks(&mut r, 1);
    assert!(r.game_paused() && shown(&r));
    walk_right(&mut r, 20);
    assert_eq!(x(&r), walked);
    r.click(&id(613));
    ticks(&mut r, 1);
    assert!(!r.game_paused() && !shown(&r));
    walk_right(&mut r, 5);
    assert!(x(&r) > walked);
    // Esc again closes it as Continuar does.
    r.toggle_game_pause();
    ticks(&mut r, 1);
    assert!(shown(&r));
    r.toggle_game_pause();
    ticks(&mut r, 1);
    assert!(!r.game_paused() && !shown(&r));
    // Reiniciar opens the scene it is in again, as it began and out of the pause.
    r.toggle_game_pause();
    ticks(&mut r, 1);
    r.click(&id(614));
    ticks(&mut r, 1);
    assert_eq!(r.scene_id(), p.start_scene);
    assert!(!r.game_paused() && !shown(&r));
    assert!(x(&r) < -2.99, "{}", x(&r));
    r.toggle_game_pause();
    ticks(&mut r, 1);
    assert!(!r.quit_requested);
    r.click(&id(615));
    ticks(&mut r, 1);
    assert!(r.quit_requested);
    assert!(clean(&r), "{:?}", r.logs);
}

#[test]
fn record_in_luau_is_kept_by_scene_name_and_saved_only_when_it_improves() {
    let best = id(702);
    let placar = |r: &Runtime, attribute: &str| value(r, 711, attribute);
    let empty = Value::Text("--:--.--".into());
    let run_to_the_finish = |near: bool, save: Option<SaveSlot>| {
        let (mut p, sources) = guide_recipes::load_script_recipe(RECORD).unwrap();
        if near {
            p.scenes[0].entity_mut(&id(712)).unwrap().transform.position = [2.5, 0., 0.];
        }
        let options = RuntimeOptions {
            scripts: Arc::new(sources),
            save,
            ..Default::default()
        };
        let mut r = Runtime::with_options(&p, &p.start_scene, options).unwrap();
        let before = placar(&r, "Recorde");
        for _ in 0..300 {
            if placar(&r, "Tempo") != empty {
                break;
            }
            walk_right(&mut r, 1);
        }
        assert_ne!(placar(&r, "Tempo"), empty, "{:?}", r.logs);
        assert!(clean(&r), "{:?}", r.logs);
        (r, before)
    };
    // The start of the run is in the script's memory, not in an attribute of the Placar.
    let (p, _) = guide_recipes::load_script_recipe(RECORD).unwrap();
    let attributes = &p.scenes[0].entity(&id(711)).unwrap().attributes;
    assert!(!attributes.contains_key("Início"), "{attributes:?}");
    // The first time, the time becomes the record, kept under the scene's name and saved.
    let (r, before) = run_to_the_finish(true, None);
    assert_eq!(before, empty);
    let first = r.variable(&best, "Fase 1").and_then(Value::number).unwrap();
    assert!(first > 0. && first < 1., "{first}");
    assert_eq!(r.variable(&best, ""), Some(&Value::Number(0.)));
    let expected = [
        ((best.clone(), String::new()), Value::Number(0.)),
        ((best.clone(), "Fase 1".to_owned()), Value::Number(first)),
    ]
    .into();
    assert_eq!(r.save_requests, [SaveRequest::Write(expected)]);
    assert_eq!(placar(&r, "Recorde"), placar(&r, "Tempo"));
    assert!(r.logs.is_empty(), "{:?}", r.logs);
    // Back with that save, from the start: the record shows at once, and the slower run
    // keeps it, saves nothing and prints its time after the node's words.
    let (slower, before) = run_to_the_finish(false, Some(r.save_slot().clone()));
    assert_eq!(before, placar(&r, "Recorde"));
    assert!(slower.save_requests.is_empty());
    assert_eq!(
        slower.variable(&best, "Fase 1"),
        Some(&Value::Number(first))
    );
    assert_eq!(placar(&slower, "Recorde"), placar(&r, "Recorde"));
    let Value::Text(time) = placar(&slower, "Tempo") else {
        panic!("Tempo não é texto")
    };
    let line = format!("Recorde mantido, nada foi salvo. Seu tempo: {time}");
    assert_eq!(slower.logs.len(), 1, "{:?}", slower.logs);
    assert!(slower.logs[0].text.ends_with(&line), "{:?}", slower.logs);
    // A slower record falls and is saved again.
    let mut slow = SaveSlot {
        exists: true,
        ..SaveSlot::default()
    };
    slow.values
        .insert((best.clone(), "Fase 1".into()), Value::Number(99.));
    let (faster, before) = run_to_the_finish(true, Some(slow));
    assert_eq!(before, Value::Text("01:39.00".into()));
    let better = faster
        .variable(&best, "Fase 1")
        .and_then(Value::number)
        .unwrap();
    assert!(better < 1., "{better}");
    assert_eq!(faster.save_requests.len(), 1);
    assert_eq!(placar(&faster, "Recorde"), placar(&faster, "Tempo"));
}

#[test]
fn a_copy_of_a_script_recipe_opens_with_its_scripts_as_the_guide_writes_it() {
    for (key, _) in RECIPES {
        let folder = std::env::temp_dir().join(format!("oxy-guide-scripts-{}", new_id()));
        let file = guide_recipes::write_script_recipe(key, &folder).unwrap();
        assert_eq!(file, folder.join(persistence::PROJECT_FILE));
        let (p, sources) = guide_recipes::load_script_recipe(key).unwrap();
        let (opened, report) = persistence::open_project(&file).unwrap();
        assert_eq!(opened, p);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert_eq!(
            persistence::load_scripts_to_run(&opened, &folder).unwrap(),
            sources
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
