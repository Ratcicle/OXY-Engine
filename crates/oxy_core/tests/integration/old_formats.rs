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
//! The first two open, convert and organize in folders; the third opens and is saved in the
//! current format; the last ones are refused and left as they are.
use crate::conversion::{copy_of, files};
use oxy_core::{
    conversion,
    document::{Layout, Project},
    headless::{self, SimulationReport, SimulationRequest},
    migration, old_nodes,
    persistence::{self, AssetState},
};
use serde_json::{Value as Json, json};
use std::{
    collections::BTreeMap,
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

/// Every file and folder under `root`, hidden ones included, with the bytes of each file: what a
/// refused opening must leave as it was.
fn everything(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut found = BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let bytes = if path.is_dir() {
                pending.push(path.clone());
                None
            } else {
                Some(fs::read(&path).unwrap())
            };
            found.insert(path.strip_prefix(root).unwrap().to_owned(), bytes);
        }
    }
    found
}

/// The folders where the saves of the project at `root` kept files of an older format.
pub(crate) fn format_copies(root: &Path) -> Vec<PathBuf> {
    let Ok(kept) = fs::read_dir(root.join(".oxy/backup")) else {
        return vec![];
    };
    let mut folders: Vec<PathBuf> = kept
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with("formato-")
        })
        .collect();
    folders.sort();
    folders
}

fn write(root: &Path, path: &str, bytes: &[u8]) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}

/// Each way of opening the project at `root` refuses it with `text` and leaves every byte as it
/// was, with no file or folder made or taken away.
fn assert_refused(root: &Path, text: &str) {
    let before = everything(root);
    let file = root.join(persistence::PROJECT_FILE);
    for path in [root, &file] {
        for opened in [
            persistence::open_project(path).map(drop),
            persistence::load_project(path).map(drop),
            persistence::load_project_lazy(path).map(drop),
            persistence::refuse_nodes(path),
        ] {
            assert_eq!(opened.unwrap_err().to_string(), text);
        }
    }
    assert_eq!(everything(root), before);
}

#[test]
fn a_project_with_nodes_is_refused_with_its_numbers_and_left_as_it_was() {
    for (format, name, nodes) in [
        (1, "Carta com nós", "18 nós em 3 objetos"),
        (5, "Disco com nós", "11 nós em 2 objetos"),
        (6, "Disco com nós", "11 nós em 2 objetos"),
    ] {
        let source = fixture(&format!("com-nos/formato-{format}"));
        let root = copy_of(&source, "com-nos");
        let saved: Json =
            serde_json::from_slice(&fs::read(root.join(persistence::PROJECT_FILE)).unwrap())
                .unwrap();
        assert_eq!(saved["schema_version"], format);
        assert_eq!(saved["name"], name);
        let text = format!(
            "{name} tem {nodes}, e esta versão da OXY não usa mais nós. Nada foi alterado. Para \
             abrir este projeto, use a OXY 0.7.2."
        );
        assert_refused(&root, &text);
        // Nor is it written over: the project file says it is of nodes, even in folders.
        let before = everything(&root);
        let other = Project::new("Outro");
        assert!(persistence::save_project(&root, &other).is_err());
        assert_eq!(everything(&root), before);
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn nothing_an_opening_does_comes_before_the_refusal() {
    // Locks whose OXY is gone, which looking at them takes away, and an organization in folders
    // that stopped, which opening finishes or undoes.
    let root = copy_of(&fixture("com-nos/formato-6"), "com-nos-parado");
    write(&root, ".oxy/editor.lock", b"{\"pid\": 4294967295}");
    write(&root, ".oxy/agente.lock", b"{\"pid\": 4294967295}");
    write(&root, conversion::JOURNAL, b"{}");
    assert_refused(
        &root,
        "Disco com nós tem 11 nós em 2 objetos, e esta versão da OXY não usa mais nós. Nada foi \
         alterado. Para abrir este projeto, use a OXY 0.7.2.",
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_nodes_of_the_models_files_count_also_those_the_project_file_does_not_list() {
    let root = copy_of(&fixture("formato-6"), "com-nos-nos-modelos");
    let model = fs::read(fixture("com-nos/modelos/formato-6.modelo.json")).unwrap();
    write(&root, "Sala/Novo/Ladrilho.modelo.json", &model);
    let found = old_nodes::in_project(&root).unwrap();
    assert_eq!((found.nodes(), found.objects.len()), (9, 1));
    let (object, _) = &found.objects[0];
    assert!(object.starts_with("Ladrilho → "), "{object}");
    assert_eq!(
        found.where_they_are(),
        format!("Objetos com nós: {object} (9).")
    );
    let text = persistence::refuse_nodes(&root).unwrap_err().to_string();
    assert!(text.contains(" tem 9 nós em 1 objeto, e esta"), "{text}");
    assert_refused(&root, &text);
    // A file of that name that is no model of OXY says nothing of the project.
    let mut other: Json = serde_json::from_slice(&model).unwrap();
    other.as_object_mut().unwrap().remove("oxy");
    write(
        &root,
        "Sala/Novo/Ladrilho.modelo.json",
        &serde_json::to_vec(&other).unwrap(),
    );
    persistence::open_project(&root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

/// A project of the current format is no project of nodes: 0.7.2 would not open it. The model's
/// file is one more that cannot be used, and stays as it is.
#[test]
fn a_model_with_nodes_in_a_project_of_the_current_format_is_unavailable_and_kept() {
    let root = copy_of(&fixture("formato-6"), "modelo-com-nos");
    let (project, _) = persistence::open_project(&root).unwrap();
    persistence::save_project(&root, &project).unwrap();
    let model = fs::read(fixture("com-nos/modelos/formato-6.modelo.json")).unwrap();
    write(&root, "Sala/Ladrilho.modelo.json", &model);
    let (mut project, report) = persistence::open_project(&root).unwrap();
    let asset = project
        .assets
        .iter()
        .find(|asset| asset.name == "Ladrilho")
        .unwrap()
        .clone();
    assert_eq!(asset.model, None);
    let AssetState::Broken(why) = &report.assets[&asset.id] else {
        panic!("{:?}", report.assets);
    };
    assert!(
        why.contains("tem 9 nós em 1 objeto, e esta versão da OXY não usa mais nós")
            && why.contains("0.7.2"),
        "{why}"
    );
    let scene = project.start_scene.clone();
    let placed = project.instantiate_model(&asset.id, &scene);
    assert!(placed.is_err(), "{placed:?}");
    persistence::save_project(&root, &project).unwrap();
    assert_eq!(
        fs::read(root.join("Sala/Ladrilho.modelo.json")).unwrap(),
        model
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn only_nodes_are_nodes() {
    let source = fs::read(fixture("formato-6").join(persistence::PROJECT_FILE)).unwrap();
    let saved: Json = serde_json::from_slice(&source).unwrap();
    let (expected, _) = migration::read_report(&source).unwrap();
    let with = |graph: Json| {
        let mut saved = saved.clone();
        saved["scenes"][0]["entities"][0]["graph"] = graph;
        serde_json::to_vec(&saved).unwrap()
    };
    let edge = json!({"from_node": "a", "from_port": "exec", "to_node": "b", "to_port": "exec"});
    for graph in [
        Json::Null,
        json!({}),
        json!({"nodes": [], "edges": []}),
        json!({"nodes": [], "edges": [edge], "comments": ["Aqui abre a porta"], "groups": [{}]}),
    ] {
        let (project, from) = migration::read_report(&with(graph)).unwrap();
        assert_eq!((project, from), (expected.clone(), Some(6)));
    }
    let name = saved["name"].as_str().unwrap();
    let error = migration::read(&with(json!({"nodes": [{}]}))).unwrap_err();
    assert_eq!(
        error.to_string(),
        format!(
            "{name} tem 1 nó em 1 objeto, e esta versão da OXY não usa mais nós. Nada foi \
             alterado. Para abrir este projeto, use a OXY 0.7.2."
        )
    );
    // What cannot be told to have none is not thrown away.
    for graph in [json!([]), json!("nós"), json!({"nodes": {"a": {}}})] {
        let error = migration::read(&with(graph)).unwrap_err().to_string();
        assert!(
            error.starts_with("Documento OXY inválido: o campo `graph` de "),
            "{error}"
        );
    }
}

/// The shape of the projects people have, without nodes.
#[test]
fn a_project_of_format_6_in_folders_opens_plays_and_its_first_save_keeps_it_as_it_was() {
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
    let untouched = everything(&root);
    let (project, report) = persistence::open_project(&root).unwrap();
    assert_eq!(project.layout, Layout::Tree);
    assert_eq!(report.migrated, Some(6));
    assert!(report.lines().next().is_none(), "{report:?}");
    let request = serde_json::from_value(json!({ "seconds": 1 })).unwrap();
    let scripts = persistence::load_scripts(&root).unwrap();
    let (played, rt) =
        headless::run_with_scripts(&project, std::sync::Arc::new(scripts), &request).unwrap();
    assert_eq!(rt.script_errors().count(), 0, "{:?}", rt.logs);
    assert_eq!(played.sounds.len(), 2);
    let doors = rt.scene().entities.iter().filter(|e| e.name == "Porta");
    let heights: Vec<f32> = doors.map(|e| e.transform.position[1]).collect();
    assert_eq!(heights, [2., 2.]);
    assert_eq!(everything(&root), untouched, "opening writes nothing");

    // The first save: the same but for the format and the empty graphs, and what it rewrote kept
    // as it was, each file at its own path.
    let mut known = report.known;
    persistence::save_project_with(&root, &project, &mut known).unwrap();
    let after = files(&root);
    assert!(after.keys().eq(before.keys()), "{:?}", after.keys());
    for (path, bytes) in &after {
        if path.ends_with(".json") {
            assert_eq!(
                serde_json::from_slice::<Json>(bytes).unwrap(),
                without_graphs(&before[path]),
                "{path}"
            );
        } else {
            assert_eq!(bytes, &before[path], "{path}");
        }
    }
    let kept = format_copies(&root);
    assert_eq!(kept.len(), 1, "{kept:?}");
    let name = kept[0].file_name().unwrap().to_string_lossy();
    assert!(name.starts_with("formato-6-2"), "{name}");
    let rewritten: BTreeMap<String, Vec<u8>> = before
        .iter()
        .filter(|(path, _)| path.ends_with(".json"))
        .map(|(path, bytes)| (path.clone(), bytes.clone()))
        .collect();
    assert_eq!(files(&kept[0]), rewritten);
    // A second save, also of a changed model, makes no other copy.
    let (mut project, report) = persistence::open_project(&root).unwrap();
    assert_eq!(report.migrated, None);
    assert!(report.lines().next().is_none(), "{report:?}");
    let model = project.assets.iter_mut().find_map(|a| a.model.as_mut());
    model.unwrap()[0].name = "Porta nova".into();
    let mut known = report.known;
    persistence::save_project_with(&root, &project, &mut known).unwrap();
    assert_eq!(format_copies(&root), kept);
    assert!(!root.join(".oxy/backup/modelos").exists());
    // Put back over the project, the copy makes it what it was.
    for (path, bytes) in files(&kept[0]) {
        write(&root, &path, &bytes);
    }
    assert_eq!(files(&root), before);
    fs::remove_dir_all(root).unwrap();
}

/// `bytes`, a file of format 6, as format 7 has it.
fn without_graphs(bytes: &[u8]) -> Json {
    fn strip(value: &mut Json) {
        match value {
            Json::Object(fields) => {
                fields.remove("graph");
                fields.values_mut().for_each(strip);
            }
            Json::Array(values) => values.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut value: Json = serde_json::from_slice(bytes).unwrap();
    strip(&mut value);
    value["schema_version"] = 7.into();
    value
}

#[test]
fn a_project_of_format_6_in_folders_is_not_organized_again() {
    let root = copy_of(&fixture("formato-6"), "formato-6-sem-conversao");
    let before = files(&root);
    let (project, report) = persistence::open_project(&root).unwrap();
    let mut known = report.known;
    let file = root.join(persistence::PROJECT_FILE);
    let converted = conversion::convert(&file, &project, None, &mut known, conversion::Who::Person);
    assert!(converted.is_err(), "already in folders");
    assert_eq!(files(&root), before);
    assert!(!root.join(".oxy/backup").exists());
    fs::remove_dir_all(root).unwrap();
}

/// A model's file of format 6 changed outside OXY while the project is open: the model did not
/// change in OXY, so the file stays as it is, though its bytes are not those OXY would write.
#[test]
fn a_model_of_format_6_changed_outside_stays_until_it_changes_here() {
    let root = copy_of(&fixture("formato-6"), "formato-6-mudado-fora");
    let (mut project, report) = persistence::open_project(&root).unwrap();
    let mut known = report.known;
    let path = "Sala/Porta.modelo.json";
    let mut outside: Json = serde_json::from_slice(&fs::read(root.join(path)).unwrap()).unwrap();
    outside["entities"][0]["name"] = "Porta de fora".into();
    let outside = serde_json::to_vec_pretty(&outside).unwrap();
    write(&root, path, &outside);
    let told = persistence::save_project_with(&root, &project, &mut known).unwrap();
    assert!(
        told.iter().any(|line| line.contains("mudou fora da OXY")),
        "{told:?}"
    );
    assert_eq!(fs::read(root.join(path)).unwrap(), outside);
    let kept = format_copies(&root);
    assert_eq!(kept.len(), 1);
    assert_eq!(
        files(&kept[0]).keys().collect::<Vec<_>>(),
        ["project.oxy.json"]
    );
    // Changed here too, it is replaced, with the version from outside kept first.
    let model = project.assets.iter_mut().find_map(|a| a.model.as_mut());
    model.unwrap()[0].name = "Porta daqui".into();
    let told = persistence::save_project_with(&root, &project, &mut known).unwrap();
    assert!(
        told.iter().any(|line| line.contains("foi guardada em")),
        "{told:?}"
    );
    let copies: Vec<Vec<u8>> = files(&root.join(".oxy/backup/modelos"))
        .into_values()
        .collect();
    assert_eq!(copies, [outside]);
    assert_eq!(format_copies(&root), kept);
    fs::remove_dir_all(root).unwrap();
}
