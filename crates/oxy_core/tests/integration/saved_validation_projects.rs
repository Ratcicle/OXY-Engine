//! The Projeto de exemplo as it ships (examples/validacao, in folders, its logic in five
//! scripts), opened through the same loader as the player and played in its three scenes. Each
//! play gives what tests/fixtures/exemplo-esperado.json keeps: what the example's logic gave in
//! nodes too, when the scripts took its place.
use crate::expected;
use oxy_core::{
    document::{Layout, Project, Value},
    headless::{self, SimulationReport, SimulationRequest},
    persistence,
    script::{self, ScriptSources},
};
use serde_json::{Value as Json, json};
use std::{path::Path, sync::Arc};

const ROOM: &str = "A · Sala de plataforma 2D";
const WORKSHOP: &str = "B · Oficina 3D e golpe articulado";
const CARD: &str = "C · Carta, custo, energia e alvo";

const RUNNER: &str = "Personagem · placeholder local";

fn example() -> (Project, Arc<ScriptSources>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/validacao");
    let project = persistence::load_project(&root)
        .expect("The Projeto de exemplo and its files must ship with the source");
    let scripts = persistence::load_scripts(&root).unwrap();
    (project, Arc::new(scripts))
}

/// Key `action` held from `from` to `to`.
fn held(action: &str, from: f64, to: f64) -> [Json; 2] {
    [
        json!({ "type": "press", "at": from, "action": action }),
        json!({ "type": "release", "at": to, "action": action }),
    ]
}

/// Key `action` tapped at each time.
fn taps(action: &str, at: impl IntoIterator<Item = f64>) -> Vec<Json> {
    at.into_iter()
        .flat_map(|at| held(action, at, at + 0.05))
        .collect()
}

fn request(scene: &str, seconds: f64, inputs: Vec<Json>, watch: Json) -> SimulationRequest {
    serde_json::from_value(json!({
        "scene": scene,
        "seconds": seconds,
        "actions": "none",
        "check_replay": true,
        "check_vm_reset": true,
        "inputs": inputs,
        "watch": watch,
        "sample_every": 0.1
    }))
    .unwrap()
}

/// The 2D room from end to end: the door refuses without the key, the runner takes the key,
/// swings at nothing, hits the target until it has no life left (a tap in the middle of a swing
/// counts for nothing), opens the door, jumps over the target and runs through the doorway.
fn room() -> SimulationRequest {
    let mut inputs = taps("Interagir", [0.2]);
    inputs.extend(held("Mover à direita", 0.4, 1.2));
    inputs.extend(taps("Atacar", [1.3]));
    inputs.extend(held("Mover à direita", 2., 3.2));
    inputs.extend(taps("Atacar", [3.4, 3.5, 4., 4.6, 5.2, 5.8]));
    inputs.extend(taps("Interagir", [6.4]));
    inputs.extend(taps("Pular", [6.7]));
    inputs.extend(held("Mover à direita", 6.8, 8.));
    request(
        ROOM,
        8.5,
        inputs,
        json!([
            { "id": RUNNER, "fields": ["position", "attributes"] },
            { "id": "Braço articulado", "fields": ["rotation"] },
            { "id": "Alvo · Vida configurável", "fields": ["attributes"] },
            { "id": "afb6005d-a777-47f8-b849-9e5d2c194b42", "fields": ["visible"] }
        ]),
    )
}

/// The 3D workshop: the doll hits the target in front of it, walks away, misses, and comes back.
fn workshop() -> SimulationRequest {
    let mut inputs = taps("Atacar", [0.2, 0.9, 1.6]);
    inputs.extend(held("Mover à esquerda", 2.2, 3.2));
    inputs.extend(taps("Atacar", [3.4]));
    inputs.extend(held("Mover à direita", 4., 5.2));
    inputs.extend(held("Mover para frente", 5.3, 5.4));
    inputs.extend(taps("Atacar", [5.6, 6.3, 7., 7.7]));
    request(
        WORKSHOP,
        8.4,
        inputs,
        json!([
            { "id": "Boneco · modelo por peças", "fields": ["position", "attributes"] },
            { "id": "Braço direito · pivô no ombro", "fields": ["rotation"] },
            { "id": "Alvo 3D · Vida", "fields": ["attributes"] }
        ]),
    )
}

/// The card, clicked five times with energy for three.
fn card() -> SimulationRequest {
    let clicks = (1..=5)
        .map(|n| {
            json!({ "type": "click", "at": 0.2 * f64::from(n),
                    "entity": "00e5e6c0-2e96-4d42-a4b6-2f3e6bdeb249" })
        })
        .collect();
    request(
        CARD,
        1.5,
        clicks,
        json!([
            { "id": "Estado editável da interação", "fields": ["attributes"] },
            { "id": "Alvo da carta", "fields": ["attributes"] }
        ]),
    )
}

/// Plays `request`, kept as `name`, with a replay and a VM made anew that change nothing.
fn play(name: &str, request: &SimulationRequest) -> SimulationReport {
    let (project, scripts) = example();
    let (report, _) = headless::run_with_scripts(&project, scripts, request).unwrap();
    assert!(
        report.script_errors.is_empty(),
        "{:?}",
        report.script_errors
    );
    let replay = report.replay.as_ref().unwrap();
    assert!(replay.identical, "{replay:?}");
    let reset = report.vm_reset.as_ref().unwrap();
    assert!(reset.identical, "{reset:?}");
    expected::assert_kept("exemplo-esperado.json", name, &report);
    report
}

/// `attribute` of the object `name` at the end of the run.
fn end(report: &SimulationReport, name: &str, attribute: &str) -> Value {
    let watched = report.watched.iter().find(|w| w.name == name).unwrap();
    let sample = watched.samples.last().unwrap();
    sample.attributes.as_ref().unwrap()[attribute].clone()
}

fn said(report: &SimulationReport) -> Vec<&str> {
    report.logs.iter().map(|line| line.text.as_str()).collect()
}

#[test]
fn the_example_is_in_folders_and_its_logic_is_in_scripts_every_one_of_them_attached() {
    let (project, scripts) = example();
    assert_eq!(project.layout, Layout::Tree);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/validacao");
    let (_, report) = persistence::open_project(&root).unwrap();
    assert_eq!((report.migrated, report.lines().count()), (None, 0));
    let models = project.assets.iter().filter_map(|a| a.model.as_ref());
    let objects = project.scenes.iter().map(|s| &s.entities).chain(models);
    assert!(objects.flatten().all(|e| e.graph.nodes.is_empty()));
    assert!(scripts.unreadable.is_empty(), "{:?}", scripts.unreadable);
    let files: Vec<&String> = scripts.files.keys().collect();
    assert_eq!(
        files,
        [
            "Carta/carta.luau",
            "Comum/ataque.luau",
            "Comum/regiao_de_acerto.luau",
            "Sala 2D/coletavel.luau",
            "Sala 2D/porta.luau",
        ]
    );
    assert!(script::attached_paths(&project).iter().eq(files));
}

#[test]
fn the_2d_room_gives_the_key_opens_the_door_and_hits_through_the_marker() {
    let report = play("sala 2D", &room());
    assert_eq!(end(&report, RUNNER, "Chave"), Value::Bool(true));
    assert_eq!(
        end(&report, "Alvo · Vida configurável", "Vida"),
        Value::Number(0.)
    );
    let door = report.watched.last().unwrap();
    assert_eq!(door.samples.last().unwrap().visible, Some(false));
    // Through the doorway, 6.8 m to the right.
    let runner = report.watched[0].samples.last().unwrap();
    assert!(runner.position.unwrap()[0] > 7.2, "{runner:?}");
    assert_eq!(
        said(&report),
        [
            "Porta · abre com a chave · A porta precisa da chave amarela.",
            "Coletável · habilita Chave · Chave coletada: pressione E para abrir a porta.",
        ]
    );
    // One sound per swing that hit, and none for the swing at nothing.
    assert_eq!(report.sounds.len(), 5, "{:?}", report.sounds);
}

#[test]
fn the_3d_workshop_plays_the_textured_doll_by_the_same_rules() {
    let (project, _) = example();
    let scene = project.scenes.iter().find(|s| s.name == WORKSHOP).unwrap();
    let doll = scene
        .entities
        .iter()
        .find(|e| e.controller.is_some())
        .unwrap();
    assert!(scene.descendants(&doll.id).len() >= 8);
    assert!(scene.entities.iter().any(|e| e.material.texture.is_some()));
    // A copy of the model hits with its own area, not with that of the piece it was saved from.
    let mut placed = project.clone();
    let model = placed.assets.iter().find(|a| a.model.is_some()).unwrap();
    let copy = placed
        .instantiate_model(&model.id.clone(), &scene.id)
        .unwrap();
    let placed = placed.scene(&scene.id).unwrap();
    let Value::Object(Some(area)) = &placed.entity(&copy).unwrap().attributes["Região de acerto"]
    else {
        panic!("{copy}");
    };
    let area = placed.entity(area).unwrap();
    assert_eq!(area.parent.as_ref(), Some(&copy));
    assert_eq!(area.name, "Região de acerto 3D");
    let report = play("oficina 3D", &workshop());
    assert_eq!(end(&report, "Alvo 3D · Vida", "Vida"), Value::Number(0.));
    assert!(report.logs.is_empty(), "{:?}", report.logs);
}

#[test]
fn the_card_checks_its_cost_and_leaves_the_document_as_it_is() {
    let before = example().0;
    let report = play("carta", &card());
    let state = "Estado editável da interação";
    assert_eq!(end(&report, state, "Energia"), Value::Number(0.));
    assert_eq!(end(&report, "Alvo da carta", "Vida"), Value::Number(25.));
    let refused = "Carta · clique gasta energia · Energia insuficiente; o custo e o dano são \
                   atributos editáveis da carta.";
    assert_eq!(said(&report), [refused; 2]);
    assert_eq!(example().0, before);
}
