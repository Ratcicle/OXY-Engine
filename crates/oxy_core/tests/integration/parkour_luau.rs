//! The parkour in Luau (examples/parkour), played from the menu to the finish line by the bot
//! of the agents' guide (docs/agentes-mcp.md), and through its menus, pauses, falls, restarts
//! and records. What each run gives is kept in tests/fixtures/parkour-esperado.json (the bot's
//! points, the runner's Etapa, Tempo, Quedas and Checkpoint atual over time, the movement and
//! area events, the saves, the scene changes, the pauses, the game variables, the sounds and the
//! interface at the end), and its state at the finish line in `FINISH_STATE`.
use crate::expected;
use oxy_core::{
    document::{Project, Value},
    game_ui::UiState,
    headless::{self, SimulationReport, SimulationRequest},
    persistence,
    runtime::{FIXED_DT, Runtime, RuntimeOptions},
    script::ScriptSources,
};
use serde_json::{Value as Json, json};
use std::path::Path;
use std::sync::Arc;

/// The state of the parkour in Luau at the finish line. A change of what the parkour does, or of
/// what the hash reads (the form of an object's document, for one), made on purpose updates it
/// and says why; a refactor of the runtime leaves it as it is.
const FINISH_STATE: &str = "7d9095c9c61ce382";

fn point(at: [f64; 3], sprint: bool, jump: bool) -> Json {
    json!({ "at": at, "sprint": sprint, "jump": jump })
}

/// The course from the start line to the finish, as docs/agentes-mcp.md drives it: sprinting
/// and jumping over the gaps, crouching under the bars, riding the raft and the lift.
fn bot_path() -> Json {
    let mut path: Vec<Json> = [
        [0., 0., -5.4],
        [0., 0., -15.4],
        [0., 0., -23.4],
        [0., 0., -31.9],
        [0., 0.5, -39.9],
        [0., 1., -47.9],
    ]
    .into_iter()
    .map(|at| point(at, true, true))
    .collect();
    path.extend([
        point([1., 1.5, -53.5], true, false),
        point([0.2, 1.5, -56.], true, true),
        point([-1., 1., -64.4], true, true),
        point([0., 0.5, -76.], true, false),
        point([0., 0.5, -79.9], true, true),
        point([0., 0.5, -87.5], true, false),
    ]);
    for (under, past) in [
        (-93., -95.5),
        (-101., -103.5),
        (-109., -111.5),
        (-117., -118.5),
        (-127.5, -129.5),
    ] {
        path.push(json!({ "at": [0., 0.5, under], "sprint": true, "crouch": true }));
        path.push(point([0., 0.5, past], true, false));
    }
    path.extend([
        json!({ "at": [0., 0.5, -131.9] }),
        json!({ "object": "Balsa", "at": [0., 0.2, 0.], "wait_for": { "object": "Balsa" } }),
        json!({ "at": [0., 0.5, -158.], "wait_for": { "object": "Cais da balsa" } }),
        point([0., 0.5, -161.], true, false),
        point([0., 0.5, -165.3], true, true),
        point([0., 0.5, -175.2], true, true),
        point([0., 1., -185.7], true, true),
        point([0., 1., -192.], true, false),
        point([0., 1., -195.4], true, false),
        point([0., 1., -210.3], true, true),
        point([0., 1., -229.], true, false),
        point([0., 1., -232.], true, false),
        point([0., 1., -235.4], true, true),
        point([0.5, 1.75, -241.6], true, true),
        point([0.9, 2.5, -246.], true, false),
        point([0.4, 2.5, -248.1], true, true),
        point([-0.8, 3.25, -252.5], true, false),
        point([-0.8, 3.25, -254.6], true, true),
        point([0., 4., -262.], true, false),
        json!({ "at": [0., 4., -267.] }),
        json!({ "object": "Elevador", "at": [0., 0.2, 0.], "wait_for": { "object": "Elevador" } }),
        json!({ "at": [0., 8., -273.], "sprint": true, "wait_for": { "object": "Esteira" } }),
        point([0., 8., -294.2], true, true),
        point([0., 4., -309.], true, false),
    ]);
    Json::Array(path)
}

fn luau() -> (Project, Arc<ScriptSources>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/parkour");
    let project = persistence::load_project(&root.join(persistence::PROJECT_FILE)).unwrap();
    assert!(
        project
            .scenes
            .iter()
            .flat_map(|s| &s.entities)
            .all(|e| e.graph.nodes.is_empty()),
        "o parkour da 0.7 não tem lógica de nós"
    );
    let scripts = persistence::load_scripts(&root).unwrap();
    (project, Arc::new(scripts))
}

/// Runs `request` on the parkour in Luau.
fn run(request: Json) -> SimulationReport {
    let request: SimulationRequest = serde_json::from_value(request).unwrap();
    let (project, scripts) = luau();
    let (report, _) = headless::run_with_scripts(&project, scripts, &request).unwrap();
    assert!(
        report.script_errors.is_empty(),
        "{:?}",
        report.script_errors
    );
    report
}

/// Checks the run `name` against what it gave when it was kept, but for the text of the menu's
/// footer (see `interface`).
fn assert_kept(name: &str, scripted: &SimulationReport) {
    let mut report = scripted.clone();
    report.ui = interface(scripted);
    expected::assert_kept("parkour-esperado.json", name, &report);
}

/// The replay and a VM made anew every 30 steps (and at drawn steps) stayed the same as the
/// run, step for step: no script that ran keeps anything in its VM.
fn assert_keeps_no_state_in_its_vm(report: &SimulationReport, steps: usize) {
    for check in [&report.replay, &report.vm_reset] {
        let check = check.as_ref().unwrap();
        assert!(check.identical && check.steps == steps, "{check:?}");
    }
}

/// The runner, sampled as it goes.
fn runner() -> Json {
    json!([{
        "id": "Jogador",
        "fields": ["attributes"],
        "attributes": ["Etapa", "Tempo", "Quedas", "Checkpoint atual"]
    }])
}

/// The interface at the end, but for the text of the menu's footer, which names the version of
/// OXY.
fn interface(report: &SimulationReport) -> Vec<UiState> {
    let mut ui = report.ui.clone();
    for element in ui.iter_mut().filter(|u| u.name == "Rodapé") {
        element.text = None;
    }
    ui
}

/// From the menu to the finish line, or for as long as `seconds`; with `checks`, the replay and
/// the VM made anew too.
fn course(seconds: u32, checks: bool) -> Json {
    json!({
        "seconds": seconds,
        "seed": 0,
        "actions": "none",
        "check_replay": checks,
        "check_vm_reset": checks,
        "inputs": [{ "type": "click", "at": 0.5, "entity": "Jogar" }],
        "bot": { "entity": "Jogador", "start": 3.1, "path": bot_path() },
        "watch": runner(),
        "sample_every": 0.5,
        "until": {
            "attribute": { "entity": "Jogador", "name": "Etapa", "op": "==", "value": 3 },
            "bot": "stuck",
            "then_seconds": 1
        }
    })
}

#[test]
fn the_parkour_in_luau_runs_the_course() {
    let scripted = run(course(200, false));
    assert_kept("pista inteira", &scripted);
    assert_eq!(scripted.state_hash, FINISH_STATE);
    let bot = scripted.bot.as_ref().unwrap();
    assert_eq!(bot.done_at, Some(58.55), "{:?}", bot.stuck);
    assert_eq!(bot.held_by, ["chegada"]);
    let end = scripted.watched[0].samples.last().unwrap();
    let time = end.attributes.as_ref().unwrap()["Tempo"].number().unwrap();
    // 3300 steps of 1/60 s, summed as the step's length in f32 gives it.
    assert!((time - 55.).abs() < 1e-5, "{time}");
    // The finish as a player sees it: the time, the record it set and the result panel.
    let shown = |name: &str| {
        let element = scripted.ui.iter().find(|u| u.name == name).unwrap();
        (element.visible, element.text.clone().unwrap_or_default())
    };
    assert_eq!(shown("Tempo"), (true, "Tempo 00:55.00".into()));
    assert_eq!(shown("Seu tempo"), (true, "Seu tempo 00:55.00".into()));
    assert_eq!(
        shown("Recorde do resultado"),
        (true, "Recorde 00:55.00".into())
    );
    assert_eq!(shown("Novo recorde"), (true, "Novo recorde!".into()));
    assert!(!shown("Recorde mantido").0 && !shown("Recorde igualado").0);
}

/// The menu, the countdown and the course past its first checkpoint. The falling tiles and the
/// finish, further on, have their checks below; the whole course is in the heavy test.
#[test]
fn the_parkour_in_luau_keeps_no_state_in_its_vm() {
    let report = run(course(20, true));
    let end = report.watched[0].samples.last().unwrap();
    let passed = &end.attributes.as_ref().unwrap()["Checkpoint atual"];
    assert!(passed.number().unwrap() >= 1., "{passed:?}");
    assert_keeps_no_state_in_its_vm(&report, 1200);
}

#[test]
#[ignore = "heavy: the portable workflow runs it in release"]
fn heavy_the_parkour_in_luau_keeps_no_state_in_its_vm_over_the_whole_course() {
    assert_keeps_no_state_in_its_vm(&run(course(200, true)), 3573);
}

/// 3, 2, 1, Já!, a second each, and then the countdown hides its panel by itself.
#[test]
fn the_countdown_counts_the_seconds_and_hides_its_panel() {
    let (project, scripts) = luau();
    let course = project.scenes.iter().find(|s| s.name == "Pista").unwrap();
    let id = |name: &str| &course.entities.iter().find(|e| e.name == name).unwrap().id;
    let (control, panel) = (id("Controle da corrida"), id("Contagem"));
    let options = RuntimeOptions {
        scripts,
        ..Default::default()
    };
    let mut rt = Runtime::with_options(&project, &course.id, options).unwrap();
    let mut seen = Vec::new();
    for step in 0..=300 {
        if step > 0 {
            rt.advance(FIXED_DT, &Default::default());
        }
        let Value::Text(count) = &rt.scene().entity(control).unwrap().attributes["Aviso"] else {
            panic!("o Aviso não é um texto");
        };
        let shown = (count.clone(), rt.scene().entity(panel).unwrap().visible);
        if seen.last().is_none_or(|(_, last)| *last != shown) {
            seen.push((step, shown));
        }
    }
    let expected = [
        (0, "3", true),
        (60, "2", true),
        (120, "1", true),
        (180, "Já!", true),
        (240, "", false),
    ];
    assert_eq!(
        seen,
        expected.map(|(step, count, visible)| (step, (count.to_owned(), visible)))
    );
    assert!(rt.logs.is_empty(), "{:?}", rt.logs);
}

#[test]
fn the_falling_tiles_in_luau_keep_no_state_in_their_vm() {
    // Across the twelve tiles, from the pier before them: each one falls behind the runner and
    // comes back while the runner waits on the pier after them.
    let tiles: Vec<Json> = (1..=12)
        .map(|tile| json!({ "id": format!("Ladrilho {tile}"), "fields": ["visible"] }))
        .collect();
    let report = run(json!({
        "scene": "Pista",
        "seconds": 12,
        "seed": 0,
        "actions": "none",
        "check_replay": true,
        "check_vm_reset": true,
        "spawn": { "entity": "Jogador", "position": [0., 1.02, -192.] },
        "bot": { "entity": "Jogador", "start": 3.1, "path": [
            { "at": [0., 1., -195.4], "sprint": true },
            { "at": [0., 1., -210.3], "sprint": true, "jump": true },
            { "at": [0., 1., -229.], "sprint": true }
        ] },
        "watch": tiles,
        "sample_every": 0.25
    }));
    let bot = report.bot.as_ref().unwrap();
    assert!(bot.done_at.is_some(), "{:?}", bot.stuck);
    assert_kept("ladrilhos que caem", &report);
    assert_eq!(report.watched.len(), 12);
    for tile in &report.watched {
        let seen: Vec<_> = tile.samples.iter().map(|s| s.visible).collect();
        assert!(seen.contains(&Some(false)), "{} never fell", tile.name);
        assert_eq!(seen.last(), Some(&Some(true)), "{}", tile.name);
    }
    assert_keeps_no_state_in_its_vm(&report, 720);
}

#[test]
fn the_parkour_in_luau_answers_the_menus_pauses_falls_and_restarts() {
    let clicks = [
        (0.5, "Opções"),
        (0.8, "Música +"),
        (1.0, "Música -"),
        (1.2, "Música -"),
        (1.4, "Efeitos -"),
        (1.6, "Efeitos +"),
        (1.8, "Efeitos +"),
        (2.3, "Opções"),
        (2.5, "Voltar"),
        (2.8, "Jogar"),
        (4.5, "Continuar"),
        (14.3, "Reiniciar corrida"),
        (18.3, "Ir ao menu"),
        (19.0, "Sair"),
    ];
    let mut inputs: Vec<Json> = clicks
        .iter()
        .map(|(at, name)| json!({ "type": "click", "at": at, "entity": name }))
        .collect();
    // Esc in the menu closes the options; in the course it pauses, before each button of the
    // pause menu.
    for at in [2.0, 4.0, 14.0, 18.0] {
        inputs.push(json!({ "type": "escape", "at": at }));
    }
    inputs.push(json!({ "type": "press", "at": 12.0, "action": "Voltar ao checkpoint" }));
    inputs.push(json!({ "type": "release", "at": 12.1, "action": "Voltar ao checkpoint" }));
    let scripted = run(json!({
        "seconds": 30,
        "seed": 0,
        "actions": "none",
        "check_replay": true,
        "check_vm_reset": true,
        "inputs": inputs,
        // Running straight at the first gap without jumping: it falls, comes back and falls
        // again, until the course starts over.
        "bot": {
            "entity": "Jogador",
            "start": 3.2,
            "path": [{ "at": [0., 0., -15.4], "sprint": true }],
            "stuck_after": 30
        },
        "watch": runner(),
        "sample_every": 0.25
    }));
    assert_kept("menus, pausas, quedas e reinício", &scripted);
    assert_eq!(scripted.stopped_at.as_ref().unwrap().reason, "quit");
    assert_eq!(
        scripted
            .scene_changes
            .iter()
            .map(|c| (c.name.as_str(), c.reload))
            .collect::<Vec<_>>(),
        [("Pista", false), ("Pista", true), ("Menu", false)]
    );
    assert_eq!(scripted.saves.len(), 6);
    assert_eq!(scripted.pauses.len(), 8);
    let falls = scripted.sounds.iter().filter(|s| s.text == "Queda").count();
    assert_eq!(falls, 4);
    // A VM made anew in the menus, in the pause and across the restart changes nothing either.
    assert_keeps_no_state_in_its_vm(&scripted, 1141);
}

#[test]
fn the_parkour_in_luau_ties_keeps_and_beats_the_record() {
    // From the square before the finish line: a race of one second.
    let race = |save: Json, inputs: Json| {
        json!({
            "scene": "Pista",
            "seconds": 20,
            "seed": 0,
            "actions": "none",
            "save": save,
            "inputs": inputs,
            "spawn": { "entity": "Jogador", "position": [0., 4.02, -300.] },
            "bot": { "entity": "Jogador", "start": 3.1, "path": [{ "at": [0., 4., -309.] }] },
            "watch": runner(),
            "sample_every": 0.25,
            "until": {
                "attribute": { "entity": "Jogador", "name": "Etapa", "op": "==", "value": 3 },
                "then_seconds": 0.5
            }
        })
    };
    let result = |report: &SimulationReport| {
        report
            .ui
            .iter()
            .filter(|u| u.visible)
            .filter_map(|u| u.text.clone())
            .filter(|text| text.starts_with("Recorde") || text.starts_with("Novo"))
            .collect::<Vec<_>>()
    };
    for (best, shown) in [
        (
            json!(1.0),
            vec!["Recorde 00:01.00", "Recorde 00:01.00", "Recorde igualado!"],
        ),
        (
            json!(0.5),
            vec![
                "Recorde 00:00.50",
                "Recorde 00:00.50",
                "Recorde mantido · +00:00.50",
            ],
        ),
        (
            json!(2.0),
            vec!["Recorde 00:01.00", "Recorde 00:01.00", "Novo recorde!"],
        ),
    ] {
        let mut request = race(json!({ "Melhor tempo · Pista": best }), json!([]));
        // With the record beaten, a VM made anew across the finish line changes nothing either.
        let checks = best == json!(2.0);
        request["check_replay"] = checks.into();
        request["check_vm_reset"] = checks.into();
        let scripted = run(request);
        assert_kept(&format!("chegada com recorde de {best} s"), &scripted);
        assert_eq!(result(&scripted), shown, "{best}");
        if checks {
            assert_keeps_no_state_in_its_vm(&scripted, 272);
        }
    }
    // The buttons of the result panel: the menu shows the record just set, and the course
    // starts over with it.
    let after = |button: &str| json!([{ "type": "click", "at": 4.3, "entity": button }]);
    let scripted = run(race(json!({}), after("Menu do resultado")));
    assert_kept("chegada e volta ao menu", &scripted);
    let best = scripted
        .ui
        .iter()
        .find(|u| u.name == "Melhor tempo do menu")
        .unwrap();
    assert_eq!(best.text.as_deref(), Some("Melhor tempo 00:01.00"));
    let scripted = run(race(json!({}), after("Jogar de novo")));
    assert_kept("chegada e jogar de novo", &scripted);
    assert!(scripted.scene_changes.last().unwrap().reload);
}
