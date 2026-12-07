//! The node graph in the headless simulation: the actions the report lists, scene changes wired
//! to a scene and the IDs of the copies nodes make. It goes with the graph.
use crate::simulation::{derived_uuid, near, run, solid, trigger};
use oxy_core::{
    animation::Clip,
    command,
    document::*,
    graph::{Edge, Node},
    headless::{self, Actions, SimulationReport},
    runtime::{FIXED_DT, InputFrame, Runtime, RuntimeOptions},
};
use serde_json::json;
use std::collections::HashSet;

fn node(entity: &mut Entity, operation: &str, params: &[(&str, Value)]) -> Id {
    let mut node = Node::new(operation, [0.; 2]);
    for (key, value) in params {
        node.params.insert((*key).into(), value.clone());
    }
    let id = node.id.clone();
    entity.graph.nodes.push(node);
    id
}
fn link(entity: &mut Entity, from: &str, to: &str) {
    entity.graph.edges.push(Edge {
        from_node: from.into(),
        from_port: "exec".into(),
        to_node: to.into(),
        to_port: "exec".into(),
    });
}
/// A data link, e.g. an event's "context" into an action's "target".
fn wire(entity: &mut Entity, from: &str, from_port: &str, to: &str, to_port: &str) {
    entity.graph.edges.push(Edge {
        from_node: from.into(),
        from_port: from_port.into(),
        to_node: to.into(),
        to_port: to_port.into(),
    });
}
fn text(value: &str) -> Value {
    Value::Text(value.into())
}

/// A 2D scene where "reiniciar" plays "Bip" and then restarts the scene, with the restart wired:
/// Cena atual gives Mudar de cena the scene to open, and the node names none.
fn wired_restart() -> Project {
    let mut project = Project::new("Som e reinício");
    project
        .input_bindings
        .insert("reiniciar".into(), "R".into());
    project.assets.push(Asset {
        id: "00000000-0000-4000-8000-0000000000b1".into(),
        name: "Bip".into(),
        path: "assets/bip.wav".into(),
        kind: AssetKind::Audio,
        model: None,
    });
    let scene = &mut project.scenes[0];
    scene.kind = SceneKind::TwoD;
    let mut control = Entity::new("Controle", None);
    let event = node(
        &mut control,
        "event.input",
        &[("action", text("reiniciar"))],
    );
    let beep = node(
        &mut control,
        "action.sound",
        &[("asset", text("00000000-0000-4000-8000-0000000000b1"))],
    );
    let restart = node(&mut control, "action.scene", &[("scene", text(""))]);
    let current = node(&mut control, "scene.current", &[]);
    link(&mut control, &event, &beep);
    link(&mut control, &beep, &restart);
    wire(&mut control, &current, "scene", &restart, "scene");
    scene.entities.push(control);
    project
}

#[test]
fn a_restart_wired_to_the_current_scene_reloads_it() {
    let project = wired_restart();
    let scene = project.start_scene.clone();
    let report = run(
        &project,
        json!({"seconds": 2.0, "inputs": [
            {"type": "press", "at": 0.5, "action": "reiniciar"},
            {"type": "release", "at": 0.6, "action": "reiniciar"},
            {"type": "press", "at": 1.5, "action": "reiniciar"},
        ]}),
    );
    let changes: Vec<_> = report
        .scene_changes
        .iter()
        .map(|c| (c.scene.as_str(), c.reload))
        .collect();
    assert_eq!(changes, [(scene.as_str(), true), (scene.as_str(), true)]);
    assert!(
        near(report.scene_changes[0].time, 0.5) && near(report.scene_changes[1].time, 1.5),
        "{:?}",
        report.scene_changes
    );
    // The beep right before each restart is still heard, and each change has its action.
    assert_eq!(report.sounds.len(), 2, "{:?}", report.sounds);
    assert!(report.logs.is_empty(), "{:?}", report.logs);
    assert!(
        summary(&report).contains(&("Controle · Mudar de cena".into(), 2)),
        "{:?}",
        summary(&report)
    );
}

#[test]
fn a_wired_restart_copied_or_placed_in_another_scene_restarts_that_scene() {
    let mut project = wired_restart();
    let first = project.start_scene.clone();
    let control = project.scenes[0].entities[0].id.clone();
    let report = command::apply_and_report(
        &mut project,
        &first,
        &command::parse(&json!([
            {"op": "create_scene", "name": "Segunda", "kind": "2d"},
            {"op": "create_scene", "name": "Terceira", "kind": "2d"},
            {"op": "copy_entities", "ids": [control], "to_scene": "$0"},
            {"op": "save_model", "entity": control, "name": "Reinício"},
            {"op": "place_model", "model": "$3", "scene": "$1"},
        ]))
        .unwrap(),
    )
    .unwrap();
    // Nothing copied still opens the scene it came from.
    assert!(report.get("warnings").is_none(), "{report}");
    let created = |index: &str| {
        report["created"][index][0]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    for scene in [first, created("0"), created("1")] {
        let report = run(
            &project,
            json!({"scene": scene, "seconds": 1.0,
                   "inputs": [{"type": "press", "at": 0.5, "action": "reiniciar"}]}),
        );
        let changes: Vec<_> = report
            .scene_changes
            .iter()
            .map(|c| (c.scene.as_str(), c.reload))
            .collect();
        assert_eq!(changes, [(scene.as_str(), true)]);
        assert_eq!(report.final_scene, scene);
    }
}

/// Two scenes whose "Saída" opens, on "seguir", the scene its Text attribute "Próxima" names:
/// the first scene's leads to the second, and the second's back to the first.
fn next_scene_by_attribute() -> (Project, Id, Id) {
    let mut project = Project::new("Cenas em sequência");
    project.input_bindings.insert("seguir".into(), "N".into());
    project.scenes[0].kind = SceneKind::TwoD;
    let first = project.scenes[0].id.clone();
    let second_scene = Scene::new("Segunda", SceneKind::TwoD);
    let second = second_scene.id.clone();
    project.scenes.push(second_scene);
    for (index, next) in [(0, &second), (1, &first)] {
        let mut exit = Entity::new("Saída", None);
        exit.attributes.insert("Próxima".into(), text(next));
        let go = node(&mut exit, "event.input", &[("action", text("seguir"))]);
        let read = node(
            &mut exit,
            "attribute.get",
            &[("attribute", text("Próxima"))],
        );
        let change = node(&mut exit, "action.scene", &[]);
        link(&mut exit, &go, &change);
        wire(&mut exit, &read, "value", &change, "scene");
        project.scenes[index].entities.push(exit);
    }
    (project, first, second)
}

#[test]
fn a_text_attribute_chooses_the_next_scene() {
    let (project, first, second) = next_scene_by_attribute();
    let report = run(
        &project,
        json!({"seconds": 1.5, "inputs": [
            {"type": "press", "at": 0.5, "action": "seguir"},
            {"type": "release", "at": 0.6, "action": "seguir"},
            {"type": "press", "at": 1.0, "action": "seguir"},
        ]}),
    );
    let changes: Vec<_> = report
        .scene_changes
        .iter()
        .map(|c| (c.scene.as_str(), c.name.as_str(), c.reload))
        .collect();
    assert_eq!(
        changes,
        [
            (second.as_str(), "Segunda", false),
            (first.as_str(), project.scenes[0].name.as_str(), false)
        ]
    );
    assert!(report.logs.is_empty(), "{:?}", report.logs);
    assert_eq!(report.final_scene, first);
}

#[test]
fn a_scene_the_input_does_not_name_stops_the_node_with_a_clear_error() {
    let (project, first, _) = next_scene_by_attribute();
    let exit = project.scenes[0].entities[0].id.clone();
    let press =
        json!({"seconds": 1.0, "inputs": [{"type": "press", "at": 0.5, "action": "seguir"}]});
    for (value, expected) in [
        (
            text(""),
            "Cena de destino vazia: a entrada Cena recebeu um texto vazio",
        ),
        (
            text("cena-inexistente"),
            "Cena de destino não existe: a entrada Cena recebeu \"cena-inexistente\"",
        ),
        (
            text("Segunda"),
            "a entrada Cena recebeu \"Segunda\", o nome de uma cena; a entrada espera o \
             identificador (para reiniciar, a saída Cena de Cena atual; para outra cena, \
             Referência de cena)",
        ),
        (
            Value::Number(2.),
            "A entrada Cena precisa receber o identificador de uma cena, em texto",
        ),
    ] {
        let mut project = project.clone();
        let saida = project.scenes[0].entity_mut(&exit).unwrap();
        saida.attributes.insert("Próxima".into(), value);
        let report = run(&project, press.clone());
        assert!(
            report.scene_changes.is_empty(),
            "{:?}",
            report.scene_changes
        );
        assert_eq!(report.final_scene, first);
        let [log] = report.logs.as_slice() else {
            panic!("{:?}", report.logs);
        };
        assert!(log.text.contains(expected), "{}", log.text);
        assert_eq!(log.object.as_ref().unwrap().name, "Saída");
        assert_eq!(log.node.as_ref().unwrap().operation, "action.scene");
    }
    // Unconnected, an empty parameter stays an error, as before the input existed.
    let mut project = project;
    let saida = project.scenes[0].entity_mut(&exit).unwrap();
    saida.graph.edges.retain(|edge| edge.to_port != "scene");
    let report = run(&project, press);
    assert!(
        report.scene_changes.is_empty(),
        "{:?}",
        report.scene_changes
    );
    assert!(
        report.logs.len() == 1
            && report.logs[0]
                .text
                .starts_with("Cena de destino não existe."),
        "{:?}",
        report.logs
    );
}

/// Two scenes whose "Saída" opens, on "seguir", a scene picked in a Referência de cena: the
/// first's goes straight into the scene change; the second's is kept in the Text attribute
/// "Próxima" when the scene starts and read back on "seguir".
fn next_scene_by_reference() -> (Project, Id, Id) {
    let mut project = Project::new("Cenas escolhidas");
    project.input_bindings.insert("seguir".into(), "N".into());
    project.scenes[0].kind = SceneKind::TwoD;
    let first = project.scenes[0].id.clone();
    let second_scene = Scene::new("Segunda", SceneKind::TwoD);
    let second = second_scene.id.clone();
    project.scenes.push(second_scene);

    let mut exit = Entity::new("Saída", None);
    let go = node(&mut exit, "event.input", &[("action", text("seguir"))]);
    let next = node(&mut exit, "value.scene", &[("scene", text(&second))]);
    let change = node(&mut exit, "action.scene", &[]);
    link(&mut exit, &go, &change);
    wire(&mut exit, &next, "value", &change, "scene");
    project.scenes[0].entities.push(exit);

    let mut exit = Entity::new("Saída", None);
    exit.attributes.insert("Próxima".into(), text(""));
    let start = node(&mut exit, "event.scene_start", &[]);
    let back = node(&mut exit, "value.scene", &[("scene", text(&first))]);
    let keep = node(
        &mut exit,
        "attribute.set",
        &[("attribute", text("Próxima")), ("value", text(""))],
    );
    link(&mut exit, &start, &keep);
    wire(&mut exit, &back, "value", &keep, "value");
    let go = node(&mut exit, "event.input", &[("action", text("seguir"))]);
    let read = node(
        &mut exit,
        "attribute.get",
        &[("attribute", text("Próxima"))],
    );
    let change = node(&mut exit, "action.scene", &[]);
    link(&mut exit, &go, &change);
    wire(&mut exit, &read, "value", &change, "scene");
    project.scenes[1].entities.push(exit);
    validate_project(&project).unwrap();
    (project, first, second)
}

#[test]
fn a_scene_reference_gives_the_scene_change_the_scene_picked() {
    let (project, first, second) = next_scene_by_reference();
    let report = run(
        &project,
        json!({"seconds": 1.5, "inputs": [
            {"type": "press", "at": 0.5, "action": "seguir"},
            {"type": "release", "at": 0.6, "action": "seguir"},
            {"type": "press", "at": 1.0, "action": "seguir"},
        ]}),
    );
    let changes: Vec<_> = report
        .scene_changes
        .iter()
        .map(|c| (c.scene.as_str(), c.name.as_str(), c.reload))
        .collect();
    assert_eq!(
        changes,
        [
            (second.as_str(), "Segunda", false),
            (first.as_str(), project.scenes[0].name.as_str(), false)
        ]
    );
    assert!(report.logs.is_empty(), "{:?}", report.logs);
    assert_eq!(report.final_scene, first);

    // A reference left without a scene stops what reads it, naming the node.
    let mut project = project;
    let reference = project.scenes[0].entities[0]
        .graph
        .nodes
        .iter_mut()
        .find(|n| n.operation == "value.scene")
        .unwrap();
    reference.params.insert("scene".into(), text(""));
    validate_project(&project).unwrap();
    let report = run(
        &project,
        json!({"seconds": 1.0, "inputs": [{"type": "press", "at": 0.5, "action": "seguir"}]}),
    );
    assert!(
        report.scene_changes.is_empty(),
        "{:?}",
        report.scene_changes
    );
    let [log] = report.logs.as_slice() else {
        panic!("{:?}", report.logs);
    };
    assert!(
        log.text
            .contains("Referência de cena sem cena escolhida: escolha a cena no nó"),
        "{}",
        log.text
    );
    assert_eq!(log.object.as_ref().unwrap().name, "Saída");
    assert_eq!(log.node.as_ref().unwrap().operation, "action.scene");
}

/// "Relógio" runs logic every step and greets at the start; "Quebrado" fails at the start.
fn clock() -> (Project, Id, Id) {
    let mut project = Project::new("Relatório");
    project.scenes[0].kind = SceneKind::TwoD;
    let mut clock = Entity::new("Relógio", None);
    clock.attributes.insert("tempo".into(), Value::Number(0.));
    clock.attributes.insert("vida".into(), Value::Number(3.));
    let step = node(&mut clock, "event.step", &[]);
    let tick = node(
        &mut clock,
        "attribute.set",
        &[("attribute", text("tempo")), ("value", Value::Number(1.))],
    );
    link(&mut clock, &step, &tick);
    let start = node(&mut clock, "event.scene_start", &[]);
    let hello = node(&mut clock, "debug.message", &[("message", text("Olá"))]);
    link(&mut clock, &start, &hello);
    let mut broken = Entity::new("Quebrado", None);
    broken.attributes.insert("tempo".into(), Value::Number(0.));
    let start = node(&mut broken, "event.scene_start", &[]);
    let fail = node(
        &mut broken,
        "attribute.set",
        &[
            ("attribute", text("tempo")),
            ("value", text("não é número")),
        ],
    );
    link(&mut broken, &start, &fail);
    let ids = (clock.id.clone(), broken.id.clone());
    project.scenes[0].entities = vec![clock, broken];
    (project, ids.0, ids.1)
}
fn summary(report: &SimulationReport) -> Vec<(String, usize)> {
    match &report.actions {
        Some(Actions::Summary(lines)) => lines.iter().map(|l| (l.text.clone(), l.count)).collect(),
        other => panic!("expected a summary: {other:?}"),
    }
}

#[test]
fn the_report_summarizes_actions_and_names_logs() {
    let (project, clock, broken) = clock();
    let report = run(&project, json!({"seconds": 3.0, "watch": [clock]}));
    let lines = summary(&report);
    assert!(
        lines.contains(&("Relógio · Ao iniciar cena".into(), 1)),
        "{lines:?}"
    );
    assert!(lines.contains(&("Relógio · Mensagem de diagnóstico".into(), 1)));
    assert!(
        !lines
            .iter()
            .any(|(text, _)| text.contains("A cada passo") || text == "Relógio · Alterar atributo"),
        "per-step logic is left out by default: {lines:?}"
    );
    assert!(report.truncated.is_empty(), "{:?}", report.truncated);
    let hello = report.logs.iter().find(|l| l.text == "Olá").unwrap();
    assert_eq!(hello.object.as_ref().unwrap().name, "Relógio");
    assert_eq!(hello.node.as_ref().unwrap().operation, "debug.message");
    assert_eq!(hello.time, 0.);
    let failure = report
        .logs
        .iter()
        .find(|l| l.text.contains("incompatível"))
        .unwrap();
    assert_eq!(failure.object.as_ref().unwrap().id, broken);
    assert_eq!(failure.node.as_ref().unwrap().operation, "attribute.set");
    assert!(!failure.text.contains(&broken), "{}", failure.text);

    let everything = run(
        &project,
        json!({"seconds": 3.0, "actions_filter": {"exclude_operations": []}}),
    );
    let ticks = match &everything.actions {
        Some(Actions::Summary(lines)) => lines
            .iter()
            .find(|l| l.text == "Relógio · Alterar atributo")
            .cloned()
            .unwrap(),
        other => panic!("{other:?}"),
    };
    assert_eq!(ticks.count, 180);
    assert!(
        near(ticks.first, 1. / 60.) && near(ticks.last, 3.0),
        "{ticks:?}"
    );

    let all = run(
        &project,
        json!({"seconds": 3.0, "actions": "all", "actions_filter": {"exclude_operations": []}}),
    );
    let Some(Actions::All(actions)) = &all.actions else {
        panic!("{:?}", all.actions);
    };
    assert_eq!(actions.len(), headless::MAX_ENTRIES);
    assert!(all.truncated["actions"] > 0, "{:?}", all.truncated);
    assert!(near(actions.last().unwrap().time, 3.0));

    let only_broken = run(
        &project,
        json!({"seconds": 0.5, "actions_filter": {"objects": [broken]}}),
    );
    assert!(
        summary(&only_broken)
            .iter()
            .all(|(text, _)| text.starts_with("Quebrado · "))
    );
    let messages = run(
        &project,
        json!({"seconds": 0.5, "actions_filter": {"operations": ["debug.message"]}}),
    );
    assert_eq!(
        summary(&messages),
        [("Relógio · Mensagem de diagnóstico".to_owned(), 1)]
    );
    let none = run(&project, json!({"seconds": 0.5, "actions": "none"}));
    assert!(none.actions.is_none());
    let json = serde_json::to_value(&report).unwrap();
    assert!(json["actions"][0]["count"].is_number(), "{json}");
    assert!(json.get("truncated").is_none() && json.get("stopped_at").is_none());
}

fn looks_like_id(text: &str) -> bool {
    text.split([' ', '(', ')'])
        .any(|word| word.len() == 36 && word.matches('-').count() == 4)
}

#[test]
fn spawned_copies_removed_in_the_same_step_keep_names_and_the_summary_room() {
    let mut project = Project::new("Arma");
    for (action, key) in [("gerar", "G"), ("fim", "F")] {
        project.input_bindings.insert(action.into(), key.into());
    }
    let scene = &mut project.scenes[0];
    scene.kind = SceneKind::TwoD;
    let mut floor = solid("Chão", [0.; 3]);
    floor.collider.as_mut().unwrap().size = [100., 1., 1.];
    // A bullet spawned on the floor logs the hit and removes itself in the same step.
    let mut bullet = trigger("Bala", [0., 10., 0.]);
    bullet.collider.as_mut().unwrap().size = [0.2, 0.2, 1.];
    let enter = node(&mut bullet, "event.area_enter", &[]);
    let hit = node(
        &mut bullet,
        "debug.message",
        &[("message", text("acertou"))],
    );
    let remove = node(&mut bullet, "action.remove", &[]);
    link(&mut bullet, &enter, &hit);
    link(&mut bullet, &hit, &remove);
    // A trail copy removes itself on the next step, through per-step logic; the template
    // turns its own logic off at the start.
    let mut trail = Entity::new("Rastro", None);
    trail.transform.position = [0., 20., 0.];
    let start = node(&mut trail, "event.scene_start", &[]);
    let off = node(
        &mut trail,
        "action.component",
        &[
            ("component", text("behavior")),
            ("enabled", Value::Bool(false)),
        ],
    );
    link(&mut trail, &start, &off);
    let step = node(&mut trail, "event.step", &[]);
    let gone = node(&mut trail, "action.remove", &[]);
    link(&mut trail, &step, &gone);
    let mut gun = Entity::new("Arma", None);
    let fire = node(
        &mut gun,
        "event.input",
        &[("action", text("gerar")), ("mode", text("held"))],
    );
    let shot = node(
        &mut gun,
        "action.spawn",
        &[
            ("target", Value::Object(Some(bullet.id.clone()))),
            ("y", Value::Number(-10.)),
        ],
    );
    let mark = node(
        &mut gun,
        "action.spawn",
        &[("target", Value::Object(Some(trail.id.clone())))],
    );
    link(&mut gun, &fire, &shot);
    link(&mut gun, &shot, &mark);
    let mut end = Entity::new("Fim", None);
    let done = node(&mut end, "event.input", &[("action", text("fim"))]);
    let say = node(&mut end, "debug.message", &[("message", text("fim"))]);
    link(&mut end, &done, &say);
    scene.entities = vec![floor, bullet, trail, gun, end];
    let inputs = json!([
        {"type": "press", "at": 0.0, "action": "gerar"},
        {"type": "release", "at": 3.5, "action": "gerar"},
        {"type": "press", "at": 4.0, "action": "fim"},
    ]);
    let report = run(&project, json!({"seconds": 4.5, "inputs": inputs}));
    let lines = summary(&report);
    assert!(
        !lines.iter().any(|(text, _)| looks_like_id(text)),
        "{lines:?}"
    );
    let hits = lines
        .iter()
        .find(|(text, _)| text == "Bala (cópia) · Ao entrar na área")
        .unwrap_or_else(|| panic!("{lines:?}"));
    assert!(hits.1 > 200, "{hits:?}");
    assert!(
        lines.contains(&("Fim · Mensagem de diagnóstico".into(), 1)),
        "{lines:?}"
    );
    assert!(
        !lines
            .iter()
            .any(|(text, _)| text.starts_with("Rastro (cópia)")),
        "per-step logic of copies is left out too: {lines:?}"
    );
    assert!(report.truncated.is_empty(), "{:?}", report.truncated);
    let hit = report.logs.iter().find(|l| l.text == "acertou").unwrap();
    assert_eq!(hit.object.as_ref().unwrap().name, "Bala (cópia)");
    assert_eq!(hit.node.as_ref().unwrap().operation, "debug.message");
    // Each shot's copy and its logging node: named in the logs, so read as IDs, and the same
    // on every run, while every shot gets its own.
    let copies = |report: &SimulationReport| -> Vec<(Id, Id)> {
        report
            .logs
            .iter()
            .filter(|l| l.text == "acertou")
            .map(|l| {
                let (object, node) = (l.object.as_ref().unwrap(), l.node.as_ref().unwrap());
                assert_eq!(object.name, "Bala (cópia)");
                (object.id.clone(), node.id.clone())
            })
            .collect()
    };
    let shots = copies(&report);
    assert!(shots.len() > 200, "{}", shots.len());
    assert_eq!(
        shots,
        copies(&run(&project, json!({"seconds": 4.5, "inputs": inputs})))
    );
    let objects: HashSet<_> = shots.iter().map(|(object, _)| object).collect();
    let nodes: HashSet<_> = shots.iter().map(|(_, node)| node).collect();
    assert_eq!((objects.len(), nodes.len()), (shots.len(), shots.len()));
    for (object, node) in &shots {
        derived_uuid(object);
        derived_uuid(node);
    }
    assert!(
        report.events.iter().all(|e| !looks_like_id(&e.object.name)
            && e.other.as_ref().is_none_or(|o| !looks_like_id(&o.name))),
        "{:?}",
        report.events.first()
    );

    let all = run(
        &project,
        json!({"seconds": 1.0, "actions": "all", "inputs": inputs}),
    );
    let Some(Actions::All(actions)) = &all.actions else {
        panic!("{:?}", all.actions);
    };
    assert!(actions.iter().all(|a| !looks_like_id(&a.text)));
}

/// A Fábrica whose two Criar cópia nodes copy the Caixa (its Tampa, logic and animation
/// included) on each press of "gerar".
fn factory() -> Project {
    let mut project = Project::new("Fábrica");
    project.input_bindings.insert("gerar".into(), "G".into());
    project.scenes[0].kind = SceneKind::TwoD;
    let mut boxed = Entity::new("Caixa", None);
    let click = node(&mut boxed, "event.click", &[]);
    let say = node(&mut boxed, "debug.message", &[("message", text("aberta"))]);
    link(&mut boxed, &click, &say);
    boxed.clips.push(Clip::new("Abrir"));
    let mut lid = Entity::new("Tampa", None);
    lid.parent = Some(boxed.id.clone());
    let mut factory = Entity::new("Fábrica", None);
    let press = node(&mut factory, "event.input", &[("action", text("gerar"))]);
    let template = Value::Object(Some(boxed.id.clone()));
    let first = node(
        &mut factory,
        "action.spawn",
        &[("target", template.clone())],
    );
    let second = node(&mut factory, "action.spawn", &[("target", template)]);
    link(&mut factory, &press, &first);
    link(&mut factory, &first, &second);
    project.scenes[0].entities = vec![boxed, lid, factory];
    project
}
/// Each object the runtime copies when "gerar" is pressed twice in a run started with `seed`:
/// its ID, name, clip IDs and node IDs.
fn made(project: &Project, seed: u64) -> Vec<(Id, String, Vec<Id>, Vec<Id>)> {
    let options = RuntimeOptions {
        record: true,
        seed,
        ..Default::default()
    };
    let mut runtime = Runtime::with_options(project, &project.start_scene, options).unwrap();
    let press = InputFrame {
        pressed: ["gerar".into()].into(),
        ..Default::default()
    };
    for input in [&press, &InputFrame::default(), &press] {
        runtime.advance(FIXED_DT, input);
    }
    assert!(runtime.logs.is_empty(), "{:?}", runtime.logs);
    let spawned = runtime.recording.take().unwrap().spawned;
    spawned
        .into_iter()
        .map(|copy| {
            let clips = runtime.scene().entity(&copy.id).unwrap().clips.iter();
            let nodes = copy
                .graph
                .nodes
                .iter()
                .map(|node| node.id.clone())
                .collect();
            (
                copy.id,
                copy.name,
                clips.map(|clip| clip.id.clone()).collect(),
                nodes,
            )
        })
        .collect()
}

#[test]
fn spawned_copies_get_the_same_ids_on_every_run_and_others_per_node_and_count() {
    let project = factory();
    let copies = made(&project, 0);
    // Two presses, two nodes, the Caixa and its Tampa each time.
    let names: Vec<_> = copies.iter().map(|copy| copy.1.as_str()).collect();
    assert_eq!(names, ["Caixa (cópia)", "Tampa"].repeat(4));
    assert_eq!(copies, made(&project, 0));
    let originals: HashSet<_> = project.scenes[0]
        .entities
        .iter()
        .flat_map(|e| {
            let clips = e.clips.iter().map(|clip| &clip.id);
            let nodes = e.graph.nodes.iter().map(|node| &node.id);
            std::iter::once(&e.id).chain(clips).chain(nodes)
        })
        .collect();
    let mut ids = HashSet::new();
    for (id, name, clips, nodes) in &copies {
        let expected = if name == "Tampa" { (0, 0) } else { (1, 2) };
        assert_eq!((clips.len(), nodes.len()), expected, "{name}");
        for id in std::iter::once(id).chain(clips).chain(nodes) {
            derived_uuid(id);
            assert!(!originals.contains(id) && ids.insert(id), "{id}");
        }
    }

    // A copy whose ID the scene already has gets another one, the same on every run; the rest
    // of the copy keeps its IDs.
    let mut crowded = project.clone();
    let mut squatter = Entity::new("Ocupante", None);
    squatter.id = copies[0].0.clone();
    crowded.scenes[0].entities.push(squatter);
    let moved = made(&crowded, 0);
    assert_eq!(moved, made(&crowded, 0));
    assert_ne!(moved[0].0, copies[0].0);
    derived_uuid(&moved[0].0);
    assert!(!ids.contains(&moved[0].0));
    assert_eq!(
        (&moved[0].1, &moved[0].2, &moved[0].3),
        (&copies[0].1, &copies[0].2, &copies[0].3)
    );
    assert_eq!(moved[1..], copies[1..]);

    // The seed plays no part: neither the one the run starts with nor one the logic sets
    // before each press's copies, which starts the draws over but not the copy counts.
    assert_eq!(made(&project, 99), copies);
    let mut seeding = project.clone();
    let factory = seeding.scenes[0].entities.last_mut().unwrap();
    let (press, first) = (
        factory.graph.nodes[0].id.clone(),
        factory.graph.nodes[1].id.clone(),
    );
    let reseed = node(factory, "random.seed", &[("seed", Value::Number(12345.))]);
    let pressed = factory
        .graph
        .edges
        .iter_mut()
        .find(|e| e.from_node == press)
        .unwrap();
    pressed.to_node = reseed.clone();
    link(factory, &reseed, &first);
    assert_eq!(made(&seeding, 7), copies);
}

#[test]
fn a_scene_change_started_every_step_still_shows_in_the_summary() {
    let mut project = Project::new("Menu");
    project.scenes[0].kind = SceneKind::TwoD;
    let level = Scene::new("Fase", SceneKind::TwoD);
    let level_id = level.id.clone();
    let mut menu = Entity::new("Menu", None);
    let step = node(&mut menu, "event.step", &[]);
    let wait = node(&mut menu, "control.wait", &[("seconds", Value::Number(1.))]);
    let open = node(&mut menu, "action.scene", &[("scene", text(&level_id))]);
    link(&mut menu, &step, &wait);
    link(&mut menu, &wait, &open);
    project.scenes[0].entities.push(menu);
    project.scenes.push(level);
    let report = run(&project, json!({"seconds": 2.0}));
    assert_eq!(report.scene_changes.len(), 1);
    let lines = summary(&report);
    assert_eq!(lines, [("Menu · Mudar de cena".to_owned(), 1)]);
    let all = run(&project, json!({"seconds": 2.0, "actions": "all"}));
    let Some(Actions::All(actions)) = &all.actions else {
        panic!("{:?}", all.actions);
    };
    assert_eq!(actions.len(), 1);
    assert!(
        actions[0].text == "Menu · Mudar de cena" && near(actions[0].time, 1. + 1. / 60.),
        "{actions:?}"
    );
    // Listing the operation itself still leaves it out.
    let hidden = run(
        &project,
        json!({"seconds": 2.0, "actions_filter": {"exclude_operations": ["action.scene"]}}),
    );
    assert!(
        summary(&hidden)
            .iter()
            .all(|(text, _)| !text.contains("Mudar de cena"))
    );
}

#[test]
fn the_runtime_counts_every_trace_it_writes() {
    let mut project = oxy_core::editing::blank_project("Contagem", SceneKind::TwoD).unwrap();
    let scene = project.start_scene.clone();
    command::apply(
        &mut project,
        &scene,
        &command::parse(&json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Falante"},
            {"op": "add_node", "entity": "$0", "operation": "event.scene_start"},
            {"op": "add_node", "entity": "$0", "operation": "debug.message",
             "params": {"message": {"Text": "Olá"}}},
            {"op": "connect", "entity": "$0", "from_node": "$1", "from_port": "exec",
             "to_node": "$2", "to_port": "exec"},
        ]))
        .unwrap(),
    )
    .unwrap();
    let mut runtime = Runtime::new(&project, &scene).unwrap();
    assert_eq!(runtime.logs.len(), 1);
    assert!(
        runtime.logs[0].text.ends_with("] Olá"),
        "{:?}",
        runtime.logs
    );
    assert_eq!(runtime.logs_written(), 1);
    assert_eq!(runtime.traces_written(), runtime.traces.len() as u64);
    assert!(runtime.traces_written() >= 2);
    // A host that clears or takes the lines keeps the count.
    runtime.logs.clear();
    runtime.traces.clear();
    assert_eq!(runtime.logs_written(), 1);
    assert!(runtime.traces_written() >= 2);
}
