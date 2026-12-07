//! Projects saved by older versions, kept in tests/fixtures:
//!
//! - `formato-1`: the Projeto de exemplo of 0.1 (scenes 2D and 3D, two images, a sound and a
//!   model), without its nodes;
//! - `formato-5`: pieces of the parkour as 0.6 shipped it (the runner, three blocks, a disc
//!   with the animation of its spin and a checkpoint; three sounds and two models), without their nodes;
//! - `formato-6`: a room with two doors, in folders, as 0.7.2 writes it, with the empty `graph`
//!   of each object: one sound, one model in its own file (a door of two pieces, with a clip and
//!   a script), placed twice;
//! - `com-nos`: small projects and models that have nodes, in the formats 1, 5 and 6.
//!
//! The first two open, convert and organize in folders; the last ones are for what OXY does with
//! a project of nodes.
use crate::conversion::{copy_of, files};
use oxy_core::{
    document::{Entity, Layout, Project},
    headless::{self, SimulationReport, SimulationRequest},
    model_file, persistence,
};
use serde_json::{Value as Json, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The folder `name` of tests/fixtures.
pub(crate) fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// The runner of `formato-5` sprints over the gaps to the third block. The disc, further on,
/// spins meanwhile: its animation, which nothing in the project plays, is marked Tocar ao
/// iniciar here. The checkpoint's area is out of the runner's reach.
fn play(project: &Project) -> SimulationReport {
    let mut project = project.clone();
    let objects = project.scenes.iter_mut().flat_map(|s| &mut s.entities);
    let mut clips = objects.flat_map(|e| &mut e.clips);
    clips.find(|c| c.name == "Giro").unwrap().play_on_start = true;
    let point = |z: f64| json!({ "at": [0., 0., z], "sprint": true, "jump": true });
    let request: SimulationRequest = serde_json::from_value(json!({
        "scene": "Pista",
        "seconds": 6,
        "seed": 0,
        "actions": "none",
        "ui": false,
        "bot": { "entity": "Jogador", "path": [point(-5.4), point(-15.4), point(-23.4),
            { "at": [0., 0., -29.5] }] }
    }))
    .unwrap();
    headless::simulate(&project, &request).unwrap()
}

/// `saved`, the project of `formato-5` written another way, plays as the fixture does.
pub(crate) fn assert_plays_as_the_fixture(saved: &Project) {
    let original = play(&persistence::load_project(&fixture("formato-5")).unwrap());
    let report = play(saved);
    let bot = original.bot.as_ref().unwrap();
    assert!(bot.done_at.is_some(), "{:?}", bot.stuck);
    assert_eq!(report.bot, original.bot);
    assert_eq!(report.state_hash, original.state_hash);
}

/// How many nodes `entities` have, and in how many objects.
fn nodes<'a>(entities: impl IntoIterator<Item = &'a Entity>) -> (usize, usize) {
    entities
        .into_iter()
        .map(|e| e.graph.nodes.len())
        .filter(|n| *n > 0)
        .fold((0, 0), |(nodes, objects), n| (nodes + n, objects + 1))
}

#[test]
fn the_fixtures_with_nodes_have_them_in_a_scene_and_in_a_model() {
    for (format, layout, in_scene, in_model) in [
        (1, Layout::Legacy, (10, 1), (8, 2)),
        (5, Layout::Legacy, (2, 1), (9, 1)),
        (6, Layout::Tree, (2, 1), (9, 1)),
    ] {
        let folder = fixture(&format!("com-nos/formato-{format}"));
        let saved: Json =
            serde_json::from_slice(&fs::read(folder.join(persistence::PROJECT_FILE)).unwrap())
                .unwrap();
        assert_eq!(saved["schema_version"], format);
        let (project, report) = persistence::open_project(&folder).unwrap();
        assert_eq!(project.layout, layout, "{format}");
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert_eq!(nodes(&project.scenes[0].entities), in_scene, "{format}");
        let model = project.assets[0].model.as_ref().unwrap();
        assert_eq!(nodes(model), in_model, "{format}");
        // The same model in a file of its own, written in that format.
        let file = fixture(&format!("com-nos/modelos/formato-{format}.modelo.json"));
        let (id, pieces) = model_file::from_bytes(&fs::read(file).unwrap()).unwrap();
        assert_eq!((&id, &pieces), (&project.assets[0].id, model), "{format}");
    }
}

#[test]
fn the_other_old_projects_have_no_nodes() {
    for name in ["formato-1", "formato-5", "formato-6"] {
        let project = persistence::load_project(&fixture(name)).unwrap();
        let models = project.assets.iter().filter_map(|a| a.model.as_ref());
        let objects = project.scenes.iter().map(|s| &s.entities).chain(models);
        assert_eq!(nodes(objects.flatten()), (0, 0), "{name}");
    }
}

/// What the next format converts: the shape of the projects people have, without nodes.
#[test]
fn a_project_of_format_6_in_folders_opens_plays_and_is_written_as_it_was() {
    let source = fixture("formato-6");
    let before = files(&source);
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        [
            "Sala/Porta.modelo.json",
            "Sala/Porta.wav",
            "Sala/porta.luau",
            "project.oxy.json"
        ]
    );
    for (path, objects) in [("project.oxy.json", 5), ("Sala/Porta.modelo.json", 2)] {
        let text = std::str::from_utf8(&before[path]).unwrap();
        assert!(text.contains("\"schema_version\": 6"), "{path}");
        assert_eq!(text.matches("\"graph\"").count(), objects, "{path}");
    }
    let root = copy_of(&source, "formato-6-em-pastas");
    let (project, report) = persistence::open_project(&root).unwrap();
    assert_eq!(project.layout, Layout::Tree);
    assert!(report.lines().next().is_none(), "{report:?}");
    let request = serde_json::from_value(json!({ "seconds": 1 })).unwrap();
    let scripts = persistence::load_scripts(&root).unwrap();
    let (report, rt) =
        headless::run_with_scripts(&project, std::sync::Arc::new(scripts), &request).unwrap();
    assert_eq!(rt.script_errors().count(), 0, "{:?}", rt.logs);
    assert_eq!(report.sounds.len(), 2);
    let doors = rt.scene().entities.iter().filter(|e| e.name == "Porta");
    let heights: Vec<f32> = doors.map(|e| e.transform.position[1]).collect();
    assert_eq!(heights, [2., 2.]);
    persistence::save_project(&root, &project).unwrap();
    assert_eq!(files(&root), before);
    fs::remove_dir_all(root).unwrap();
}
