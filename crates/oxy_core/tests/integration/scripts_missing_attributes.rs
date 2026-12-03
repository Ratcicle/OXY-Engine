//! Attributes a script declares that objects attaching it lack (stage 3 of 0.7.3): a script
//! that declares an attribute after it was attached leaves the objects without it. The core
//! finds them, in scenes and models, with the type conflicts (`script::attribute_gaps`); the
//! tools warn of them (oxy_validate, oxy_scripts check and write, oxy_entity); and the batch
//! command create_missing_attributes creates them on objects of scenes, by attach_script's rule,
//! in one undo step, live and on files.
use oxy_core::{
    command::{self, Command},
    document::*,
    edit_history::CommandHistory,
    persistence::{self, KnownFiles},
    query,
    script::{self, ScriptRef, ScriptSources},
    script_files::{self, Request},
    texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

const CHECKPOINT: &str = "Pista/checkpoint.luau";
const DOOR: &str = "Pista/porta.luau";

/// The checkpoint as it is now: it declares Ordem and, added after it was attached, Aviso.
const CHECKPOINT_TEXT: &str = "local M = {}\nM.attributes = { Ordem = 1, Aviso = \"\" }\nfunction M.on_start(self) end\nreturn M\n";
/// The door declares Aberta, and Ordem as a text.
const DOOR_TEXT: &str =
    "local M = {}\nM.attributes = { Aberta = false, Ordem = \"a\" }\nreturn M\n";

fn sources() -> ScriptSources {
    ScriptSources::from_texts([(CHECKPOINT, CHECKPOINT_TEXT), (DOOR, DOOR_TEXT)])
}

/// Four checkpoints that attach the checkpoint with Ordem only (they were attached before
/// Aviso came), one of them with Ordem as a text; a door that attaches the door and the
/// checkpoint and has nothing; a floor without scripts; and a model Bloco whose piece attaches
/// the door without Aberta. Answers the project and the IDs of the checkpoints, the door and
/// the floor.
fn project() -> (Project, Vec<Id>, Id, Id) {
    let mut project = Project::new("Atributos");
    let mut checkpoints = Vec::new();
    for n in 1..=4 {
        let mut e = Entity::new(format!("Checkpoint {n}"), Some(Primitive::Cube));
        e.scripts = vec![ScriptRef::new(CHECKPOINT)];
        let ordem = if n == 4 {
            Value::Text("quatro".into())
        } else {
            Value::Number(n as f64)
        };
        e.attributes.insert("Ordem".into(), ordem);
        checkpoints.push(e);
    }
    let ids = checkpoints.iter().map(|e| e.id.clone()).collect();
    let mut door = Entity::new("Porta", Some(Primitive::Cube));
    door.scripts = vec![ScriptRef::new(DOOR), ScriptRef::new(CHECKPOINT)];
    let door_id = door.id.clone();
    let floor = Entity::new("Chão", Some(Primitive::Plane));
    let floor_id = floor.id.clone();
    project.scenes[0].entities.extend(checkpoints);
    project.scenes[0].entities.extend([door, floor]);
    let mut piece = Entity::new("Porta", Some(Primitive::Cube));
    piece.scripts = vec![ScriptRef::new(DOOR)];
    piece
        .attributes
        .insert("Ordem".into(), Value::Text("b".into()));
    project.assets.push(Asset {
        id: new_id(),
        name: "Bloco".into(),
        path: String::new(),
        kind: AssetKind::Model,
        model: Some(vec![piece]),
    });
    (project, ids, door_id, floor_id)
}

/// What the tools warn of `project()` with `sources()`, in the order of the gaps.
fn project_warnings() -> Vec<&'static str> {
    vec![
        // The door lacks what the checkpoints lack: one line.
        "Checkpoint 1, Checkpoint 2, Checkpoint 3 e mais 2 objetos não têm o atributo Aviso, que \
         Pista/checkpoint.luau declara (ler dá nil); create_missing_attributes do oxy_apply o \
         cria com o padrão",
        "Porta não tem os atributos Aberta e Ordem, que Pista/porta.luau declara (ler dá nil); \
         create_missing_attributes do oxy_apply os cria com o padrão",
        "Modelo Bloco, Porta não tem o atributo Aberta, que Pista/porta.luau declara (ler dá \
         nil); peças de modelo mudam pelo modelo: crie-o numa cópia colocada \
         (create_missing_attributes) e salve com save_model replace",
        "Checkpoint 4: o atributo Ordem é texto, mas Pista/checkpoint.luau o declara como \
         número; nada o troca sozinho: mude o valor (set_attribute) ou a declaração",
    ]
}

fn commands(value: Json) -> Vec<Command> {
    serde_json::from_value(value).unwrap()
}

/// A folder of its own under the system's temporary folder, with the scripts, removed by the
/// test.
fn folder(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("oxy-atributos-{label}-{}", new_id()));
    for (path, text) in [(CHECKPOINT, CHECKPOINT_TEXT), (DOOR, DOOR_TEXT)] {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    root
}

fn scripts_answer(root: &Path, project: &Project, args: Json) -> Json {
    let request = Request::parse(&args).unwrap();
    script_files::answer(root, Some(project), &request, &mut HashSet::new())
        .unwrap()
        .json
}

#[test]
fn the_core_lists_each_object_and_script_with_what_it_lacks_and_the_types_that_differ() {
    let (project, checkpoints, door, floor) = project();
    let gaps = script::attribute_gaps(&project, &sources(), |_| true);
    let listed: Vec<(&str, &str, Vec<&str>, usize, bool)> = gaps
        .iter()
        .map(|gap| {
            (
                gap.name.as_str(),
                gap.gap.path.as_str(),
                gap.gap.missing.iter().map(|(n, _)| n.as_str()).collect(),
                gap.gap.conflicts.len(),
                gap.scene.is_some(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("Checkpoint 1", CHECKPOINT, vec!["Aviso"], 0, true),
            ("Checkpoint 2", CHECKPOINT, vec!["Aviso"], 0, true),
            ("Checkpoint 3", CHECKPOINT, vec!["Aviso"], 0, true),
            ("Checkpoint 4", CHECKPOINT, vec!["Aviso"], 1, true),
            // The door's Ordem comes from its first script, a text; the checkpoint's own
            // declaration of it, a number, is then not told again as missing.
            ("Porta", DOOR, vec!["Aberta", "Ordem"], 0, true),
            ("Porta", CHECKPOINT, vec!["Aviso"], 0, true),
            ("Modelo Bloco, Porta", DOOR, vec!["Aberta"], 0, false),
        ]
    );
    assert_eq!(gaps[3].object, checkpoints[3]);
    assert_eq!(gaps[4].object, door);
    assert!(gaps.iter().all(|gap| gap.object != floor));
    assert_eq!(
        gaps[3].gap.conflicts,
        [("Ordem".to_owned(), "texto", "número")]
    );
    // The defaults are the declared ones.
    assert_eq!(
        gaps[4].gap.missing,
        [
            ("Aberta".to_owned(), Value::Bool(false)),
            ("Ordem".to_owned(), Value::Text("a".into()))
        ]
    );
    assert_eq!(script::gap_warnings(&gaps), project_warnings());
    // Only the scripts asked for.
    let doors = script::attribute_gaps(&project, &sources(), |path| path == DOOR);
    assert_eq!(doors.len(), 2);
    // A script that does not load is left out: its check tells why.
    let broken =
        ScriptSources::from_texts([(CHECKPOINT, "local M = {\nreturn M\n"), (DOOR, DOOR_TEXT)]);
    let gaps = script::attribute_gaps(&project, &broken, |_| true);
    assert!(gaps.iter().all(|gap| gap.gap.path == DOOR), "{gaps:?}");
}

#[test]
fn create_missing_attributes_on_one_object_is_one_undo_step_live() {
    let (mut project, checkpoints, door, _) = project();
    let scene = project.start_scene.clone();
    let before = project.clone();
    let mut images = TextureCache::default();
    let mut history = CommandHistory::new();
    let batch = commands(json!([{"op": "create_missing_attributes", "entity": "Porta"}]));
    assert_eq!(batch[0].label(), "Criar atributos que faltam");
    // Hosts read the project's scripts for it, live (the editor's agent channel) and on files.
    assert!(command::needs_scripts(&batch));
    history.begin(batch[0].label(), &project, &images);
    let report =
        command::apply_and_report_live(&mut project, &mut images, &scene, &batch, &sources())
            .unwrap();
    history.commit(&project, &mut images).unwrap();
    let e = project.scenes[0].entity(&door).unwrap();
    assert_eq!(
        e.attributes.iter().collect::<Vec<_>>(),
        [
            (&"Aberta".to_owned(), &Value::Bool(false)),
            (&"Aviso".to_owned(), &Value::Text(String::new())),
            (&"Ordem".to_owned(), &Value::Text("a".into())),
        ]
    );
    // Its scripts stay as they were.
    assert_eq!(
        e.scripts,
        [ScriptRef::new(DOOR), ScriptRef::new(CHECKPOINT)]
    );
    assert_eq!(
        report["attributes_created"],
        json!({"0": ["Aberta", "Aviso", "Ordem"]})
    );
    assert_eq!(
        report["notes"],
        json!({"0": ["Porta: Aberta, Ordem, Aviso"]})
    );
    // The checkpoint declares Ordem as a number, and the door has it as the text its first
    // script declares: told, never changed.
    assert_eq!(
        report["warnings"],
        json!([
            "Comando 0 (create_missing_attributes, o 1º do lote): Porta: os scripts declaram o \
             atributo Ordem com tipos diferentes (Pista/porta.luau: texto; \
             Pista/checkpoint.luau: número); o atributo ficou como estava (texto)"
        ])
    );
    // Nothing else changed.
    for id in &checkpoints {
        assert_eq!(
            project.scenes[0].entity(id),
            before.scenes[0].entity(id),
            "{id}"
        );
    }
    assert_eq!(history.undo_label(), Some("Criar atributos que faltam"));
    history.undo(&mut project, &mut images).unwrap();
    assert_eq!(project, before);

    // Again: nothing to create, the batch passes and says so.
    let mut done = before.clone();
    let mut filled = done.clone();
    command::apply_and_report_live(&mut filled, &mut images, &scene, &batch, &sources()).unwrap();
    let again =
        command::apply_and_report_live(&mut filled, &mut images, &scene, &batch, &sources())
            .unwrap();
    assert!(again.get("attributes_created").is_none(), "{again}");
    assert!(
        again["warnings"]
            .to_string()
            .contains("Porta já tem os atributos que os scripts dele declaram; nada mudou"),
        "{again}"
    );
    // Refused: both forms, neither, an object without scripts.
    for (args, says) in [
        (
            json!({"entity": "Porta", "all": true}),
            "create_missing_attributes leva entity (um objeto) ou all: true (todos), não os dois",
        ),
        (
            json!({}),
            "create_missing_attributes precisa de entity (um objeto, pelo ID ou pelo nome) ou de \
             all: true (todos os objetos)",
        ),
        (
            json!({"entity": "Chão"}),
            "Chão não anexa nenhum script: não há atributos declarados para criar",
        ),
    ] {
        let mut op = args;
        op["op"] = json!("create_missing_attributes");
        let error = command::apply_and_report_live(
            &mut done,
            &mut images,
            &scene,
            &commands(json!([op])),
            &sources(),
        )
        .unwrap_err();
        assert!(error.message.contains(says), "{}", error.message);
        assert_eq!(done, before);
    }
}

#[test]
fn create_missing_attributes_on_all_objects_fills_the_scenes_and_warns_of_the_models() {
    let (mut project, checkpoints, door, floor) = project();
    let scene = project.start_scene.clone();
    let before = project.clone();
    let mut images = TextureCache::default();
    let report = command::apply_and_report_live(
        &mut project,
        &mut images,
        &scene,
        &commands(json!([{"op": "create_missing_attributes", "all": true}])),
        &sources(),
    )
    .unwrap();
    for id in checkpoints.iter().chain([&door]) {
        let e = project.scenes[0].entity(id).unwrap();
        assert_eq!(e.attributes.get("Aviso"), Some(&Value::Text(String::new())));
    }
    // A type that differs stays.
    assert_eq!(
        project.scenes[0]
            .entity(&checkpoints[3])
            .unwrap()
            .attributes
            .get("Ordem"),
        Some(&Value::Text("quatro".into()))
    );
    assert_eq!(
        project.scenes[0].entity(&floor),
        before.scenes[0].entity(&floor)
    );
    // The model's piece is not changed.
    assert_eq!(project.assets, before.assets);
    // With all, the names created are in notes, by object.
    assert!(report.get("attributes_created").is_none(), "{report}");
    assert_eq!(
        report["notes"],
        json!({"0": [
            "Checkpoint 1: Aviso",
            "Checkpoint 2: Aviso",
            "Checkpoint 3: Aviso",
            "Checkpoint 4: Aviso",
            "Porta: Aberta, Ordem, Aviso"
        ]})
    );
    let warnings: Vec<String> = serde_json::from_value(report["warnings"].clone()).unwrap();
    let label = "Comando 0 (create_missing_attributes, o 1º do lote): ";
    assert_eq!(
        warnings,
        [
            format!(
                "{label}Checkpoint 4: o atributo Ordem é texto, mas Pista/checkpoint.luau o \
                 declara como número; o atributo ficou como estava"
            ),
            format!(
                "{label}Porta: os scripts declaram o atributo Ordem com tipos diferentes \
                 (Pista/porta.luau: texto; Pista/checkpoint.luau: número); o atributo ficou \
                 como estava (texto)"
            ),
            format!("{label}{}", project_warnings()[2]),
        ]
    );
    // What is left: the model's piece and the types that differ, the door's Ordem now among
    // them (created as its first script declares it, a text).
    let left = script::gap_warnings(&script::attribute_gaps(&project, &sources(), |_| true));
    assert_eq!(
        left,
        [
            project_warnings()[2],
            project_warnings()[3],
            "Porta: o atributo Ordem é texto, mas Pista/checkpoint.luau o declara como número; \
             nada o troca sozinho: mude o valor (set_attribute) ou a declaração"
        ]
    );

    // With a scene, only its objects, and the models are not looked at.
    let mut other = before.clone();
    let second = Scene::new("Fase 2", SceneKind::ThreeD);
    let second_id = second.id.clone();
    other.scenes.push(second);
    let mut late = Entity::new("Checkpoint 5", None);
    late.scripts = vec![ScriptRef::new(CHECKPOINT)];
    let late_id = late.id.clone();
    other.scenes[1].entities.push(late);
    let report = command::apply_and_report_live(
        &mut other,
        &mut images,
        &scene,
        &commands(json!([{"op": "create_missing_attributes", "all": true, "scene": "Fase 2"}])),
        &sources(),
    )
    .unwrap();
    assert_eq!(
        report["notes"],
        json!({"0": ["Checkpoint 5: Aviso, Ordem"]})
    );
    assert!(report.get("warnings").is_none(), "{report}");
    assert_eq!(other.scenes[0], before.scenes[0]);
    let late = other.scene(&second_id).unwrap().entity(&late_id).unwrap();
    assert_eq!(late.attributes.get("Ordem"), Some(&Value::Number(1.)));
}

/// The warnings of a batch's answer, as texts.
fn warnings_of(report: &Json) -> Vec<String> {
    serde_json::from_value(report["warnings"].clone()).unwrap_or_default()
}

#[test]
fn create_missing_attributes_tells_the_scripts_it_could_not_read_and_never_says_all_is_there() {
    let label = "Comando 0 (create_missing_attributes, o 1º do lote): ";
    let all = commands(json!([{"op": "create_missing_attributes", "all": true}]));
    let mut images = TextureCache::default();

    // A script that does not load: the others still create, it is told once, nothing refused.
    let (mut project, checkpoints, door, _) = project();
    let scene = project.start_scene.clone();
    let before = project.clone();
    let broken =
        ScriptSources::from_texts([(CHECKPOINT, "local M = {\nreturn M\n"), (DOOR, DOOR_TEXT)]);
    let report =
        command::apply_and_report_live(&mut project, &mut images, &scene, &all, &broken).unwrap();
    let e = project.scenes[0].entity(&door).unwrap();
    assert_eq!(e.attributes.get("Aberta"), Some(&Value::Bool(false)));
    assert!(!e.attributes.contains_key("Aviso"));
    for id in &checkpoints {
        assert_eq!(
            project.scenes[0].entity(id),
            before.scenes[0].entity(id),
            "{id}"
        );
    }
    assert_eq!(report["notes"], json!({"0": ["Porta: Aberta, Ordem"]}));
    let warnings = warnings_of(&report);
    let unread: Vec<&String> = warnings
        .iter()
        .filter(|w| w.contains("os atributos que Pista/checkpoint.luau declara não foram criados"))
        .collect();
    assert_eq!(unread.len(), 1, "{warnings:#?}");
    assert!(
        unread[0].starts_with(label)
            && unread[0].ends_with("corrija o script e rode create_missing_attributes de novo"),
        "{}",
        unread[0]
    );
    // Again: nothing created, and it does not claim nothing was missing.
    let again =
        command::apply_and_report_live(&mut project, &mut images, &scene, &all, &broken).unwrap();
    assert!(again.get("notes").is_none(), "{again}");
    let warnings = warnings_of(&again);
    assert!(
        warnings.contains(&format!(
            "{label}nada mudou; os scripts que foram lidos não declaram atributos faltando"
        )),
        "{warnings:#?}"
    );
    assert!(
        !warnings
            .iter()
            .any(|w| w.contains("nenhum objeto das cenas")),
        "{warnings:#?}"
    );
    // With every script read and nothing left to create, it says so.
    command::apply_and_report_live(&mut project, &mut images, &scene, &all, &sources()).unwrap();
    let done = command::apply_and_report_live(&mut project, &mut images, &scene, &all, &sources())
        .unwrap();
    assert!(done.get("notes").is_none(), "{done}");
    assert!(
        warnings_of(&done).contains(&format!(
            "{label}nenhum objeto das cenas tinha atributos declarados faltando; nada mudou"
        )),
        "{done}"
    );

    // A script missing from the project folder: told, and the object is not said complete.
    let (mut project, checkpoints, door, _) = self::project();
    let scene = project.start_scene.clone();
    let only_door = ScriptSources::from_texts([(DOOR, DOOR_TEXT)]);
    let porta = commands(json!([{"op": "create_missing_attributes", "entity": "Porta"}]));
    let missing = format!(
        "{label}os atributos que Pista/checkpoint.luau declara não foram criados: o arquivo não \
         existe na pasta do projeto; restaure-o ou tire o script dos objetos (detach_script)"
    );
    let report =
        command::apply_and_report_live(&mut project, &mut images, &scene, &porta, &only_door)
            .unwrap();
    assert_eq!(
        report["attributes_created"],
        json!({"0": ["Aberta", "Ordem"]})
    );
    assert_eq!(warnings_of(&report), std::slice::from_ref(&missing));
    let again =
        command::apply_and_report_live(&mut project, &mut images, &scene, &porta, &only_door)
            .unwrap();
    assert!(again.get("attributes_created").is_none(), "{again}");
    assert_eq!(
        warnings_of(&again),
        [
            missing.clone(),
            format!(
                "{label}Porta: nada mudou; os scripts dele que foram lidos não declaram \
                 atributos faltando"
            )
        ]
    );
    // An object whose only script is missing.
    let first = commands(json!([{"op": "create_missing_attributes", "entity": "Checkpoint 1"}]));
    let report =
        command::apply_and_report_live(&mut project, &mut images, &scene, &first, &only_door)
            .unwrap();
    assert_eq!(
        warnings_of(&report),
        [missing, format!("{label}Checkpoint 1: nada mudou")]
    );
    let e = project.scenes[0].entity(&checkpoints[0]).unwrap();
    assert!(!e.attributes.contains_key("Aviso"));
    let e = project.scenes[0].entity(&door).unwrap();
    assert!(e.attributes.contains_key("Aberta") && !e.attributes.contains_key("Aviso"));
}

#[test]
fn create_missing_attributes_on_files_and_the_warnings_of_the_tools() {
    let (project, checkpoints, door, _) = project();
    let scene = project.start_scene.clone();
    let root = folder("arquivos");
    persistence::save_project(&root, &project).unwrap();

    // oxy_validate warns of every gap, after what the scripts' check tells.
    let validation = query::validation_in(&project, Some(&root));
    let warnings: Vec<String> =
        serde_json::from_value(validation["warnings"].clone()).unwrap_or_default();
    for line in project_warnings() {
        assert!(warnings.iter().any(|w| w == line), "{line}: {warnings:#?}");
    }

    // oxy_scripts check of one script tells its gaps; of all, every gap.
    let checked = scripts_answer(&root, &project, json!({"action": "check", "path": DOOR}));
    assert_eq!(
        checked["warnings"],
        json!([project_warnings()[1], project_warnings()[2]])
    );
    let all = scripts_answer(&root, &project, json!({"action": "check"}));
    assert_eq!(all["warnings"], json!(project_warnings()));
    // A write that declares one more attribute tells at once who lacks it.
    let written = scripts_answer(
        &root,
        &project,
        json!({"action": "write", "path": DOOR,
               "text": "local M = {}\nM.attributes = { Aberta = false, Ordem = \"a\", Trava = 0 }\nreturn M\n"}),
    );
    assert_eq!(
        written["warnings"],
        json!([
            "Porta não tem os atributos Aberta, Ordem e Trava, que Pista/porta.luau declara (ler \
             dá nil); create_missing_attributes do oxy_apply os cria com o padrão",
            "Modelo Bloco, Porta não tem os atributos Aberta e Trava, que Pista/porta.luau \
             declara (ler dá nil); peças de modelo mudam pelo modelo: crie-os numa cópia \
             colocada (create_missing_attributes) e salve com save_model replace"
        ])
    );

    // oxy_entity tells them under each script of the object.
    let mut answer = query::answer(&project, &scene, "entity", &json!({"id": "Porta"})).unwrap();
    query::describe_scripts(&mut answer, &project, &scene, &root);
    assert_eq!(
        answer["scripts"][0]["warnings"],
        json!([
            "Porta não tem os atributos Aberta, Ordem e Trava, que Pista/porta.luau declara (ler \
             dá nil); create_missing_attributes do oxy_apply os cria com o padrão"
        ])
    );
    assert_eq!(
        answer["scripts"][1]["warnings"],
        json!([
            "Porta não tem o atributo Aviso, que Pista/checkpoint.luau declara (ler dá nil); \
             create_missing_attributes do oxy_apply o cria com o padrão"
        ])
    );
    let mut answer =
        query::answer(&project, &scene, "entity", &json!({"id": "Checkpoint 4"})).unwrap();
    query::describe_scripts(&mut answer, &project, &scene, &root);
    assert_eq!(
        answer["scripts"][0]["warnings"],
        json!([
            "Checkpoint 4 não tem o atributo Aviso, que Pista/checkpoint.luau declara (ler dá \
             nil); create_missing_attributes do oxy_apply o cria com o padrão",
            project_warnings()[3]
        ])
    );

    // The command on files reads the scripts of the folder and saves.
    let mut saved = project.clone();
    let done = command::apply_on_files(
        &mut saved,
        &mut TextureCache::default(),
        &scene,
        &commands(json!([{"op": "create_missing_attributes", "all": true}])),
        &root,
        &mut KnownFiles::default(),
        "Agente: Criar atributos que faltam",
    )
    .unwrap();
    assert_eq!(
        done.report["notes"]["0"][4],
        "Porta: Aberta, Ordem, Trava, Aviso"
    );
    let e = saved.scenes[0].entity(&door).unwrap();
    assert_eq!(e.attributes.get("Trava"), Some(&Value::Number(0.)));
    for id in &checkpoints {
        let e = saved.scenes[0].entity(id).unwrap();
        assert!(e.attributes.contains_key("Aviso"), "{id}");
    }
    persistence::save_project(&root, &saved).unwrap();
    let reopened = persistence::load_project(&root.join(persistence::PROJECT_FILE)).unwrap();
    let validation = query::validation_in(&reopened, Some(&root));
    let warnings = validation["warnings"].to_string();
    assert!(
        !warnings.contains("create_missing_attributes do oxy_apply"),
        "{warnings}"
    );
    assert!(
        warnings.contains("Modelo Bloco, Porta não tem"),
        "{warnings}"
    );
    fs::remove_dir_all(&root).unwrap();
}
