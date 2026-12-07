use oxy_core::{
    command::{self, Command},
    document::*,
    editing,
    history::CommandHistory,
    input_actions,
    physics3d::CollisionShape,
    query,
    script::{ScriptRef, ScriptSources},
    surface,
    texture_cache::TextureCache,
};
use serde_json::json;

fn project(kind: SceneKind) -> (Project, Id) {
    let project = editing::blank_project("Teste", kind).unwrap();
    let scene = project.start_scene.clone();
    (project, scene)
}

fn batch(value: serde_json::Value) -> Vec<Command> {
    command::parse(&value).unwrap()
}

#[test]
fn a_batch_builds_objects_components_and_scripts_with_placeholders() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let commands = batch(json!([
        {"op": "create_entity", "kind": {"type": "group"}, "name": "Porta"},
        {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "parent": "$0",
         "position": [0.0, 1.0, 0.0]},
        {"op": "add_component", "entity": "$1", "component": "collider3d"},
        {"op": "attach_script", "entity": "$0", "path": "porta.luau"},
    ]));
    let scripts =
        ScriptSources::from_texts([("porta.luau", "return { attributes = { aberta = false } }\n")]);
    let applied = command::apply_with_images(
        &mut project,
        &mut TextureCache::default(),
        &scene,
        &commands,
        &scripts,
    )
    .unwrap();
    assert_eq!(applied.len(), 4);
    let group = &applied[0].created[0];
    let cube = &applied[1].created[0];
    let scene = project.scene(&scene).unwrap();
    assert_eq!(scene.entity(cube).unwrap().parent.as_ref(), Some(group));
    assert!(scene.entity(cube).unwrap().physics3d.is_some());
    let door = scene.entity(group).unwrap();
    assert_eq!(door.scripts, [ScriptRef::new("porta.luau")]);
    assert_eq!(door.attributes["aberta"], Value::Bool(false));
    assert!(validate_project(&project).is_ok());
}

#[test]
fn a_failing_command_leaves_the_project_untouched() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let before = project.clone();
    let commands = batch(json!([
        {"op": "create_entity", "kind": {"type": "group"}},
        {"op": "rename_entity", "entity": "inexistente", "name": "X"},
    ]));
    let error = command::apply(&mut project, &scene, &commands).unwrap_err();
    assert_eq!(error.index, 1);
    assert_eq!(error.op, "rename_entity");
    // Counted from 0, as "$1" and created name it, and in words for the reader.
    assert!(
        error
            .to_string()
            .starts_with("Comando 1 (rename_entity, o 2º do lote): Objeto inexistente"),
        "{error}"
    );
    assert!(error.to_string().contains("Nada foi alterado"));
    assert_eq!(project, before);
    // Parsing counts the same way.
    let error = command::parse(&json!([
        {"op": "create_entity", "kind": {"type": "group"}},
        {"op": "voar"},
    ]))
    .unwrap_err();
    assert!(
        error.starts_with("Comando 1 (voar, o 2º do lote) não reconhecido: valor `voar`"),
        "{error}"
    );
    // A message that ends a sentence gets no second period.
    let error = command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "group"}},
            {"op": "duplicate_entities", "ids": ["$0"], "count": 0},
        ])),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.ends_with("entre 1 e 100. Nada foi alterado.") && !error.contains(".."),
        "{error}"
    );
}

#[test]
fn unknown_fields_and_wrong_scene_shapes_are_refused() {
    assert!(command::parse(&json!({"op": "rename_project", "nome": "X"})).is_err());
    assert!(command::parse(&json!({"op": "fly"})).is_err());
    let (mut project, scene) = project(SceneKind::TwoD);
    let cube = batch(json!({"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}}));
    let error = command::apply(&mut project, &scene, &cube).unwrap_err();
    assert!(error.message.contains("2D"), "{error}");
    let rectangle =
        batch(json!({"op": "create_entity", "kind": {"type": "shape", "shape": "Rectangle"}}));
    command::apply(&mut project, &scene, &rectangle).unwrap();
}

#[test]
fn update_entity_patches_fields_but_never_the_id() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let created = command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "create_entity", "kind": {"type": "shape", "shape": "Sphere"}})),
    )
    .unwrap();
    let id = created[0].created[0].clone();
    let patch = batch(json!({"op": "update_entity", "entity": id,
        "patch": {"name": "Bola", "dimensions": [2.0, 2.0, 2.0], "layer": 3}}));
    command::apply(&mut project, &scene, &patch).unwrap();
    let e = project.scene(&scene).unwrap().entity(&id).unwrap();
    assert_eq!(
        (e.name.as_str(), e.dimensions, e.layer),
        ("Bola", [2.; 3], 3)
    );
    for patch in [json!({"id": "outro"}), json!({"campo_inexistente": 1})] {
        let commands = batch(json!({"op": "update_entity", "entity": id, "patch": patch}));
        assert!(command::apply(&mut project, &scene, &commands).is_err());
    }
}

#[test]
fn update_entity_sets_and_clears_the_alignment_and_size_of_an_interface_text() {
    let (mut project, scene) = project(SceneKind::TwoD);
    let created = command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "create_entity", "name": "Título",
            "kind": {"type": "ui", "element": "Text"}})),
    )
    .unwrap();
    let id = created[0].created[0].clone();
    let ui = |project: &Project| {
        let element = project
            .scene(&scene)
            .unwrap()
            .entity(&id)
            .unwrap()
            .ui
            .clone();
        let element = element.unwrap();
        (element.text_align, element.text_size)
    };
    assert_eq!(ui(&project), (UiTextAlign::Left, None));
    let patch = |patch: serde_json::Value| {
        batch(json!({"op": "update_entity", "entity": id, "patch": {"ui": patch}}))
    };
    command::apply(
        &mut project,
        &scene,
        &patch(json!({"text_align": "Center", "text_size": 48})),
    )
    .unwrap();
    assert_eq!(ui(&project), (UiTextAlign::Center, Some(48.)));
    // The read gives them as stored, the form the patch takes.
    let read = query::entity(&project, &scene, &id).unwrap();
    let element = &read["ui"];
    assert_eq!(
        (&element["text_align"], &element["text_size"]),
        (&json!("Center"), &json!(48.0)),
        "{read}"
    );
    // Outside 10 to 96 px nothing changes; null goes back to automatic.
    let before = project.clone();
    let error = command::apply(&mut project, &scene, &patch(json!({"text_size": 120})))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Tamanho do texto de Título deve ficar entre 10 e 96 px; recebeu 120"),
        "{error}"
    );
    assert_eq!(project, before);
    command::apply(
        &mut project,
        &scene,
        &patch(json!({"text_size": null, "text_align": "Right"})),
    )
    .unwrap();
    assert_eq!(ui(&project), (UiTextAlign::Right, None));
    assert!(
        command::apply(
            &mut project,
            &scene,
            &patch(json!({"text_align": "Justify"}))
        )
        .is_err()
    );
}

#[test]
fn components_follow_the_editor_dependency_rules() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let commands = batch(json!([
        {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}},
        {"op": "add_component", "entity": "$0", "component": "platform"},
    ]));
    let id = command::apply(&mut project, &scene, &commands).unwrap()[0].created[0].clone();
    let remove_shape =
        batch(json!({"op": "remove_component", "entity": id, "component": "collider3d"}));
    let error = command::apply(&mut project, &scene, &remove_shape).unwrap_err();
    assert!(error.message.contains("Plataforma"), "{error}");
    let both = batch(json!([
        {"op": "remove_component", "entity": id, "component": "platform"},
        {"op": "remove_component", "entity": id, "component": "collider3d"},
    ]));
    command::apply(&mut project, &scene, &both).unwrap();
    let e = project.scene(&scene).unwrap().entity(&id).unwrap();
    assert!(e.platform.is_none() && e.physics3d.is_none());
}

#[test]
fn a_batch_is_one_undo_step_in_the_command_history() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let mut images = TextureCache::default();
    let before = project.clone();
    let mut history = CommandHistory::new();
    history.begin("Agente: 2 comandos", &project, &images);
    let commands = batch(json!([
        {"op": "create_entity", "kind": {"type": "camera"}},
        {"op": "set_transform", "entity": "$0", "position": [0.0, 2.0, 5.0],
         "rotation": [-15.0, 0.0, 0.0]},
    ]));
    let id = command::apply(&mut project, &scene, &commands).unwrap()[0].created[0].clone();
    let camera = project.scene(&scene).unwrap().entity(&id).unwrap();
    assert!((camera.transform.rotation[0] - (-15f32).to_radians()).abs() < 1e-6);
    history.commit(&project, &mut images).unwrap();
    assert_eq!(history.undo_label(), Some("Agente: 2 comandos"));
    history.undo(&mut project, &mut images).unwrap();
    assert_eq!(project, before);
}

#[test]
fn scenes_can_be_created_renamed_started_and_deleted() {
    let (mut project, first) = project(SceneKind::ThreeD);
    let commands = batch(json!([
        {"op": "create_scene", "name": "Fase 2", "kind": "2d"},
        {"op": "rename_scene", "scene": "$0", "name": "Fase dois"},
        {"op": "set_start_scene", "scene": "$0"},
    ]));
    let second = command::apply(&mut project, &first, &commands).unwrap()[0].created[0].clone();
    assert_eq!(project.start_scene, second);
    assert_eq!(project.scene(&second).unwrap().kind, SceneKind::TwoD);
    let delete_start = batch(json!({"op": "delete_scene", "scene": second}));
    assert!(command::apply(&mut project, &first, &delete_start).is_err());
    let delete_first = batch(json!({"op": "delete_scene", "scene": first}));
    command::apply(&mut project, &second, &delete_first).unwrap();
    assert_eq!(project.scenes.len(), 1);
}

#[test]
fn new_scenes_take_their_kinds_background_and_commands_change_it_in_the_history() {
    // New projects and scenes: the sky in 3D, none (the dark color) in 2D.
    let (mut project, first) = project(SceneKind::ThreeD);
    assert_eq!(project.scenes[0].background, Some(Background::Sky));
    let flat = editing::blank_project("Plano", SceneKind::TwoD).unwrap();
    assert_eq!(flat.scenes[0].background, None);
    assert_eq!(
        flat.scenes[0].shown_background(),
        Background::Color(Background::DARK)
    );
    let created = command::apply(
        &mut project,
        &first,
        &batch(json!([
            {"op": "create_scene", "name": "Mapa", "kind": "2d"},
            {"op": "create_scene", "name": "Fase 2", "kind": "3d"},
            {"op": "duplicate_scene", "scene": "$1"},
        ])),
    )
    .unwrap();
    let [map, level, copy] = [0, 1, 2].map(|i| created[i].created[0].clone());
    assert_eq!(project.scene(&map).unwrap().background, None);
    assert_eq!(
        project.scene(&level).unwrap().background,
        Some(Background::Sky)
    );
    assert_eq!(
        project.scene(&copy).unwrap().background,
        Some(Background::Sky)
    );

    // A color, the default of each kind, and a batch that is undone as one step.
    let before = project.clone();
    let mut history = CommandHistory::new();
    let mut images = TextureCache::default();
    history.begin("Agente: fundos", &project, &images);
    command::apply(
        &mut project,
        &first,
        &batch(json!([
            {"op": "set_scene_background", "background": {"color": [0.2, 0.4, 0.6, 1.0]}},
            {"op": "set_scene_background", "scene": "mapa", "background": {"color": [1, 1, 1, 1]}},
        ])),
    )
    .unwrap();
    history.commit(&project, &mut images).unwrap();
    assert_eq!(
        project.scene(&first).unwrap().background,
        Some(Background::Color([0.2, 0.4, 0.6, 1.]))
    );
    assert_eq!(
        project.scene(&map).unwrap().background,
        Some(Background::Color([1.; 4]))
    );
    let changed = project.clone();
    history.undo(&mut project, &mut images).unwrap();
    assert_eq!(project, before);
    history.redo(&mut project, &mut images).unwrap();
    assert_eq!(project, changed);
    command::apply(
        &mut project,
        &first,
        &batch(json!([
            {"op": "set_scene_background", "background": "default"},
            {"op": "set_scene_background", "scene": "Mapa", "background": "default"},
        ])),
    )
    .unwrap();
    assert_eq!(
        project.scene(&first).unwrap().background,
        Some(Background::Sky)
    );
    assert_eq!(project.scene(&map).unwrap().background, None);

    // Refused, and nothing changes: the sky in 2D, colors out of range or see-through, and
    // misspelled forms.
    let unchanged = project.clone();
    for (commands, expected) in [
        (
            json!({"op": "set_scene_background", "scene": "Mapa", "background": "sky"}),
            "Mapa: o Céu da OXY é só para cenas 3D",
        ),
        (
            json!({"op": "set_scene_background", "background": {"color": [2, 0, 0, 1]}}),
            "de 0 a 1",
        ),
        (
            json!({"op": "set_scene_background", "background": {"color": [0, 0, 0, 0]}}),
            "opaca",
        ),
    ] {
        let error = command::apply(&mut project, &first, &batch(commands))
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{error}");
        assert_eq!(project, unchanged);
    }
    for (commands, expected) in [
        (
            json!({"op": "set_scene_background", "background": "Sky"}),
            "escreva `sky`",
        ),
        (
            json!({"op": "set_scene_background", "background": {"color": [0, 0, 0]}}),
            "tamanho errado: 3 itens, esperava uma lista de 4 itens",
        ),
    ] {
        let error = command::parse(&commands).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }

    // Reads give it as the command takes it.
    let summary = query::project_summary(&project);
    assert_eq!(summary["scenes"][0]["background"], "sky");
    let tree = query::scene_tree(&project, &map, &Default::default()).unwrap();
    assert_eq!(
        serde_json::from_value::<command::BackgroundSpec>(tree["background"].clone()).unwrap(),
        command::BackgroundSpec::Color(Background::DARK)
    );
}

#[test]
fn game_settings_are_set_by_command_and_listed_in_the_summary() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let summary = query::project_summary(&project);
    assert_eq!(
        summary["game"],
        json!({"title": "Teste", "window": [1280, 720], "fullscreen": false})
    );
    let commands = batch(json!([
        {"op": "set_game_settings", "title": "  Corrida Noturna  ", "window": [1920, 1080]},
        {"op": "set_game_settings", "fullscreen": true},
    ]));
    assert_eq!(commands[0].label(), "Configurar jogo exportado");
    command::apply(&mut project, &scene, &commands).unwrap();
    assert_eq!(
        project.game,
        GameSettings {
            title: "Corrida Noturna".into(),
            window: [1920, 1080],
            fullscreen: true,
        }
    );
    assert_eq!(
        query::project_summary(&project)["game"],
        json!({"title": "Corrida Noturna", "window": [1920, 1080], "fullscreen": true})
    );
    // An empty title goes back to the project's name; renaming the project renames the game.
    command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "set_game_settings", "title": " "},
            {"op": "rename_project", "name": "Corrida"},
        ])),
    )
    .unwrap();
    assert_eq!(project.game.title, "");
    assert_eq!(query::project_summary(&project)["game"]["title"], "Corrida");
    // Limits are refused and the batch changes nothing.
    for (command, expected) in [
        (
            json!({"op": "set_game_settings", "window": [100, 100]}),
            "de 320×240 a 7680×4320 pixels; recebeu 100×100",
        ),
        (
            json!({"op": "set_game_settings", "title": "x".repeat(81)}),
            "mais de 80 caracteres",
        ),
        (
            json!({"op": "set_game_settings", "title": "Duas\nlinhas"}),
            "quebras de linha",
        ),
    ] {
        let before = project.clone();
        let error = command::apply(
            &mut project,
            &scene,
            &batch(json!([{"op": "set_game_settings", "fullscreen": false}, command])),
        )
        .unwrap_err();
        assert!(error.message.contains(expected), "{error}");
        assert_eq!(error.index, 1);
        assert_eq!(project, before);
    }
    // It takes no scene, like the other project commands.
    assert!(
        command::parse(&json!({"op": "set_game_settings", "title": "A", "scene": scene})).is_err()
    );
    assert!(command::parse(&json!({"op": "set_game_settings", "icon": "x"})).is_err());
}

#[test]
fn queries_describe_the_project_for_agents() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let commands = batch(json!([
        {"op": "create_entity", "kind": {"type": "preset", "preset": "third_person"},
         "name": "Herói"},
    ]));
    let hero = command::apply(&mut project, &scene, &commands).unwrap()[0].created[0].clone();
    let summary = query::project_summary(&project);
    assert_eq!(summary["scenes"][0]["kind"], "3d");
    let tree = query::scene_tree(&project, &scene, &query::TreeQuery::default()).unwrap();
    let names: Vec<_> = tree["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap().to_owned())
        .collect();
    assert!(names.contains(&"Herói".to_owned()), "{names:?}");
    let entity = query::entity(&project, &scene, &hero).unwrap();
    assert_eq!(entity["id"], hero.as_str());
    assert_eq!(
        query::find(&project, "herói", query::Page::ALL)["objects"][0]["id"],
        hero.as_str()
    );
}

#[test]
fn headless_simulation_reports_logs_and_watched_objects() {
    use oxy_core::headless::SimulationRequest;
    let (mut project, scene) = project(SceneKind::ThreeD);
    let commands = batch(json!([
        {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Caixa",
         "position": [1.0, 2.0, 3.0]},
        {"op": "create_input_action", "name": "Pular", "key": "Space"},
    ]));
    let cube = command::apply(&mut project, &scene, &commands).unwrap()[0].created[0].clone();
    oxy_core::qa::luau(
        project.scenes[0].entity_mut(&cube).unwrap(),
        r#"local M = {}
function M.on_start(self)
    print("Olá do teste")
end
function M.on_input(self, action, phase)
    print(action, phase)
end
return M
"#,
    );
    let before = project.clone();
    // An action by its name; the project has no other.
    let request: SimulationRequest = serde_json::from_value(json!({
        "seconds": 1.0, "watch": [cube], "samples": 4,
        "inputs": [{"type": "press", "at": 0.2, "action": "Pular"},
                   {"type": "release", "at": 0.4, "action": "pular"}],
    }))
    .unwrap();
    let report = oxy_core::qa::simulate(&project, &request).unwrap();
    assert_eq!(project, before, "the simulation runs on a copy");
    let lines: Vec<&str> = report.logs.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(
        lines,
        [
            "Caixa · Olá do teste",
            "Caixa · Pular pressed",
            "Caixa · Pular released"
        ]
    );
    let samples = &report.watched[0].samples;
    assert_eq!(samples.len(), 4);
    assert_eq!(samples.last().unwrap().position, Some([1., 2., 3.]));
    assert_eq!(report.final_scene, scene);
    let too_long = SimulationRequest {
        seconds: 9999.,
        ..request
    };
    assert!(oxy_core::qa::simulate(&project, &too_long).is_err());
}

#[test]
fn input_actions_are_created_renamed_rebound_and_deleted_by_command() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let created = command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_input_action", "name": " Reiniciar ", "key": "r"},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Controle"},
            {"op": "add_component", "entity": "$1", "component": "character"},
            {"op": "update_entity", "entity": "$1",
             "patch": {"character3d": {"sprint_action": "$0"}}},
        ])),
    )
    .unwrap();
    let (action, entity) = (created[0].created[0].clone(), created[1].created[0].clone());
    assert_eq!(
        project.input_bindings[&action], "R",
        "keys are stored as the game names them"
    );
    assert_eq!(input_actions::label(&project, &action), "Reiniciar");

    for (command, expected) in [
        (
            json!({"op": "create_input_action", "name": "reiniciar", "key": "K"}),
            "Já existe",
        ),
        (
            json!({"op": "create_input_action", "name": "Pausar", "key": "Escape"}),
            "reservada",
        ),
        (
            json!({"op": "create_input_action", "name": "Pausar", "key": "F3"}),
            "reservada",
        ),
        (
            json!({"op": "create_input_action", "name": "Pausar", "key": "Ctrl"}),
            "Tecla desconhecida",
        ),
        (
            json!({"op": "create_input_action", "name": " ", "key": "P"}),
            "nome",
        ),
        (
            json!({"op": "set_input_key", "action": "Inexistente", "key": "P"}),
            "não existe",
        ),
        (
            json!({"op": "delete_input_action", "action": action}),
            "Cena 3D → Controle → personagem 3D",
        ),
    ] {
        let before = project.clone();
        let error = command::apply(&mut project, &scene, &batch(command)).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
        assert_eq!(project, before);
    }

    // By name or by ID; renaming to its own name in other case is fine.
    command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "rename_input_action", "action": "reiniciar", "name": "REINICIAR"},
            {"op": "set_input_key", "action": action, "key": "ArrowUp"},
            {"op": "rename_input_action", "action": action, "name": "Recomeçar"},
        ])),
    )
    .unwrap();
    assert_eq!(project.input_bindings[&action], "Up");
    assert_eq!(input_actions::label(&project, &action), "Recomeçar");

    let summary = query::project_summary(&project);
    let listed = summary["input_actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == action.as_str())
        .unwrap();
    assert_eq!(listed["name"], "Recomeçar");
    assert_eq!(listed["key"], "Up");
    assert_eq!(
        listed["used_by"],
        json!([{"entity": entity, "name": "Controle", "role": "character"}])
    );

    command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "update_entity", "entity": entity,
             "patch": {"character3d": {"sprint_action": "correr"}}},
            {"op": "delete_input_action", "action": "recomeçar"},
        ])),
    )
    .unwrap();
    assert!(!project.input_bindings.contains_key(&action));
    assert!(!project.input_labels.contains_key(&action));
    assert!(validate_project(&project).is_ok());
}

#[test]
fn an_input_action_name_never_stands_for_another_action() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    // Older projects keep readable IDs, which commands and simulations take before names.
    for (id, key) in [("atacar", "J"), ("interagir", "E")] {
        project.input_bindings.insert(id.into(), key.into());
    }
    command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "rename_input_action", "action": "atacar", "name": "Golpear"})),
    )
    .unwrap();
    for (command, expected) in [
        (
            json!({"op": "create_input_action", "name": "Atacar", "key": "K"}),
            "é o ID da ação de entrada Golpear",
        ),
        (
            json!({"op": "rename_input_action", "action": "interagir", "name": "atacar"}),
            "é o ID da ação de entrada Golpear",
        ),
        (
            json!({"op": "rename_input_action", "action": "interagir", "name": "GOLPEAR"}),
            "Já existe uma ação de entrada chamada \"GOLPEAR\" (atacar)",
        ),
    ] {
        let before = project.clone();
        let error = command::apply(&mut project, &scene, &batch(command)).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
        assert_eq!(project, before);
    }
    // An action may take its own ID back as its name.
    command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "rename_input_action", "action": "Golpear", "name": "Atacar"})),
    )
    .unwrap();
    assert_eq!(input_actions::label(&project, "atacar"), "Atacar");
    assert_eq!(query::validation(&project), json!({"valid": true}));

    // Presets and components add their default actions without that check, so the batch
    // that leaves a name to two actions warns, and by name commands refuse it.
    let report = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_input_action", "name": "Pular", "key": "Space"},
            {"op": "create_entity", "kind": {"type": "preset", "preset": "first_person"}},
        ])),
    )
    .unwrap();
    let created = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(input_actions::label(&project, "pular"), "Pular");
    let warnings = report["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2, "the name and the key: {warnings:?}");
    let warning = warnings[0].as_str().unwrap();
    assert!(
        warning.contains("2 ações de entrada atendem pelo nome \"pular\"")
            && warning.contains(&format!("{created} (Pular)"))
            && warning.contains("pular (Pular)"),
        "{warning}"
    );
    assert!(
        warnings[1]
            .as_str()
            .unwrap()
            .starts_with("A tecla Space é de 2 ações de entrada"),
        "{warnings:?}"
    );
    let error = command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "set_input_key", "action": "Pular", "key": "K"})),
    )
    .unwrap_err();
    assert!(error.message.contains("Há 2 ações"), "{error}");
    // The game tells them apart, and projects may share a name on purpose (one label for
    // keys 1, 2 and 3), so validation leaves it out and a later batch does not repeat it.
    assert_eq!(query::validation(&project), json!({"valid": true}));
    assert_eq!(
        command::apply_and_report(
            &mut project,
            &scene,
            &batch(json!({"op": "set_input_key", "action": created, "key": "K"})),
        )
        .unwrap(),
        json!({"created": {}})
    );
    command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "rename_input_action", "action": created, "name": "Saltar"})),
    )
    .unwrap();
    assert_eq!(
        command::batch_warnings(&project),
        command::warnings(&project)
    );
}

#[test]
fn an_empty_batch_changes_nothing_and_repeats_no_warning() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    // A key the game ignores, left by hand in the file.
    project
        .input_bindings
        .insert("pausar".into(), "Escape".into());
    // One label for two keys, as some examples do.
    for (id, key) in [("1", "1"), ("2", "2")] {
        project.input_bindings.insert(id.into(), key.into());
        project
            .input_labels
            .insert(id.into(), "Escolher perfil".into());
    }
    assert_eq!(command::warnings(&project).len(), 1);
    assert_eq!(command::batch_warnings(&project).len(), 2);
    let before = project.clone();
    let answer = command::apply_and_report(&mut project, &scene, &[]).unwrap();
    assert_eq!(answer, json!({"created": {}}));
    assert_eq!(project, before);
    // The editor answers an empty batch without an undo step, from the same warnings.
    assert_eq!(
        command::report(&project, &[], &command::batch_warnings(&project)),
        answer
    );
}

#[test]
fn surfaces_are_created_assigned_through_patches_and_deleted_when_unused() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let created = command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_surface", "preset": "ice", "name": "Gelo fino", "friction": 0.01},
            {"op": "create_surface"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Pista"},
            {"op": "add_component", "entity": "$2", "component": "collider3d"},
            // "$0" inside a patch is the surface created above.
            {"op": "update_entity", "entity": "$2", "patch": {"physics3d": {"surface": "$0"}}},
        ])),
    )
    .unwrap();
    let (ice, common, track) = (
        created[0].created[0].clone(),
        created[1].created[0].clone(),
        created[2].created[0].clone(),
    );
    fn surface(project: &Project, id: &str) -> surface::SurfaceMaterial {
        project
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .clone()
    }
    let thin = surface(&project, &ice);
    assert_eq!(
        (thin.name.as_str(), thin.friction, thin.traction),
        ("Gelo fino", 0.01, 0.15),
        "the preset's values, then the ones given"
    );
    assert_eq!(surface(&project, &common).name, "Comum");
    let entity = project.scene(&scene).unwrap().entity(&track).unwrap();
    assert_eq!(
        entity.physics3d.as_ref().unwrap().surface.as_deref(),
        Some(ice.as_str())
    );

    command::apply(
        &mut project,
        &scene,
        &batch(
            json!({"op": "update_surface", "surface": common, "name": "Esteira lenta",
                      "conveyor": [1.0, 0.0, 0.0], "conveyor_space": "World",
                      "speed_multiplier": 0.8}),
        ),
    )
    .unwrap();
    let slow = surface(&project, &common);
    assert_eq!(slow.conveyor, [1., 0., 0.]);
    assert_eq!(slow.conveyor_space, surface::VelocitySpace::World);
    assert_eq!((slow.friction, slow.speed_multiplier), (1., 0.8));

    for (command, expected) in [
        (
            json!({"op": "update_surface", "surface": common, "friction": -1.0}),
            "negativos",
        ),
        (
            json!({"op": "update_surface", "surface": common, "name": ""}),
            "nome",
        ),
        (
            json!({"op": "update_surface", "surface": "nenhuma", "traction": 1.0}),
            "não existe",
        ),
        (json!({"op": "delete_surface", "surface": ice}), "em uso"),
        (json!({"op": "create_surface", "preset": "areia"}), ""),
    ] {
        let before = project.clone();
        let result = command::parse(&command)
            .map_err(|e| e.to_string())
            .and_then(|c| command::apply(&mut project, &scene, &c).map_err(|e| e.to_string()));
        let error = result.unwrap_err();
        assert!(error.contains(expected), "{error}");
        assert_eq!(project, before);
    }

    let summary = query::project_summary(&project);
    let listed = summary["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == ice.as_str())
        .unwrap()
        .clone();
    assert_eq!(listed["name"], "Gelo fino");
    assert_eq!(listed["conveyor_space"], "Local");
    assert_eq!(
        listed["used_by"],
        json!([{"entity": track, "name": "Pista", "role": "collider3d"}])
    );
    assert_eq!(
        summary["collision_groups"],
        json!([{"bit": 0, "name": "Cenário padrão"}, {"bit": 1, "name": "Personagens"},
               {"bit": 2, "name": "Áreas"}])
    );
    project.collision_groups.insert(5, "Inimigos".into());
    assert_eq!(
        query::project_summary(&project)["collision_groups"][3],
        json!({"bit": 5, "name": "Inimigos"})
    );

    command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "update_entity", "entity": track, "patch": {"physics3d": {"surface": null}}},
            {"op": "delete_surface", "surface": ice},
        ])),
    )
    .unwrap();
    assert_eq!(project.surfaces.len(), 1);
}

#[test]
fn placeholders_reach_every_created_id_patches_included_and_dollars_can_be_escaped() {
    use command::Placeholder;
    assert_eq!(
        Placeholder::parse("$3"),
        Some(Placeholder::Created { command: 3, nth: 0 })
    );
    assert_eq!(
        Placeholder::parse("$0.2"),
        Some(Placeholder::Created { command: 0, nth: 2 })
    );
    assert_eq!(
        Placeholder::parse("$$1.4"),
        Some(Placeholder::Escaped("$1.4"))
    );
    assert_eq!(
        Placeholder::parse("$5.1@abc"),
        Some(Placeholder::Copied {
            command: 5,
            nth: 1,
            original: "abc"
        })
    );
    assert_eq!(
        Placeholder::parse("$2@$0.1"),
        Some(Placeholder::Copied {
            command: 2,
            nth: 0,
            original: "$0.1"
        })
    );
    assert_eq!(
        Placeholder::parse("$$2@x"),
        Some(Placeholder::Escaped("$2@x"))
    );
    for text in [
        "$",
        "$$",
        "$x",
        "$1a",
        "$0.",
        "$.1",
        "$$$1",
        "$10 de bônus",
        "1",
        "a$1",
        "$2@",
        "$@x",
        "$2.@x",
        "a$2@x",
    ] {
        assert_eq!(Placeholder::parse(text), None, "{text}");
    }

    let (mut project, scene) = project(SceneKind::ThreeD);
    let created = command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "preset", "preset": "first_person"},
             "name": "Corredor"},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "A"},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "B"},
            {"op": "duplicate_entities", "ids": ["$1", "$2"]},
            // The second copy and the preset's camera, by "$N.M".
            {"op": "rename_entity", "entity": "$3.1", "name": "Segunda cópia"},
            {"op": "rename_entity", "entity": "$0.2", "name": "Câmera do corredor"},
            {"op": "update_entity", "entity": "$1",
             "patch": {"attributes": {"alvo": {"Object": "$2"}, "preço": {"Text": "$$5"},
                                      "aviso": {"Text": "$10 de bônus"}}}},
            {"op": "set_attribute", "entity": "$2", "name": "rótulo", "value": {"Text": "$$0.1"}},
        ])),
    )
    .unwrap();
    let pieces = &created[0].created;
    let scene_ref = project.scene(&scene).unwrap();
    assert_eq!(pieces.len(), 9, "root, look, camera and six body parts");
    assert!(
        scene_ref.entity(&pieces[0]).unwrap().character3d.is_some(),
        "root first"
    );
    assert_eq!(scene_ref.entity(&pieces[0]).unwrap().name, "Corredor");
    assert_eq!(
        scene_ref.entity(&pieces[2]).unwrap().name,
        "Câmera do corredor"
    );
    let copies = &created[3].created;
    assert_eq!(copies.len(), 2);
    assert_eq!(scene_ref.entity(&copies[1]).unwrap().name, "Segunda cópia");
    let a = scene_ref.entity(&created[1].created[0]).unwrap();
    assert_eq!(
        a.attributes["alvo"],
        Value::Object(Some(created[2].created[0].clone()))
    );
    assert_eq!(a.attributes["preço"], Value::Text("$5".into()));
    assert_eq!(a.attributes["aviso"], Value::Text("$10 de bônus".into()));
    let b = scene_ref.entity(&created[2].created[0]).unwrap();
    assert_eq!(b.attributes["rótulo"], Value::Text("$0.1".into()));

    let before = project.clone();
    for (commands, wrong) in [
        // A command cannot name itself or a later one, the first one included.
        (
            json!([{"op": "rename_entity", "entity": "$0", "name": "X"}]),
            "\"$0\"",
        ),
        (
            json!([{"op": "create_entity", "kind": {"type": "group"}},
                   {"op": "update_entity", "entity": "$0", "patch": {"name": "$7"}}]),
            "\"$$7\"",
        ),
        (
            json!([{"op": "create_entity", "kind": {"type": "group"}},
                   {"op": "rename_entity", "entity": "$0.1", "name": "X"}]),
            "\"$0.1\"",
        ),
    ] {
        let error = command::apply(&mut project, &scene, &batch(commands)).unwrap_err();
        assert!(error.message.contains(wrong), "{error}");
        assert_eq!(project, before);
    }
}

#[test]
fn the_report_names_what_each_command_created_and_the_warnings_it_added() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let report = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Porta"},
            {"op": "set_attribute", "entity": "$0", "name": "aberta", "value": {"Bool": false}},
            {"op": "create_input_action", "name": "Abrir", "key": "E"},
            {"op": "create_input_action", "name": "Fechar", "key": "E"},
            {"op": "create_surface", "preset": "mud"},
        ])),
    )
    .unwrap();
    let created = report["created"].as_object().unwrap();
    assert_eq!(
        created.keys().collect::<Vec<_>>(),
        ["0", "2", "3", "4"],
        "only the commands that created something"
    );
    assert_eq!(report["created"]["0"][0]["name"], "Porta");
    assert_eq!(report["created"]["2"][0]["name"], "Abrir");
    assert_eq!(report["created"]["3"][0]["name"], "Fechar");
    assert_eq!(report["created"]["4"][0]["name"], "Lama");
    let warnings = report["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0]
            .as_str()
            .unwrap()
            .starts_with("A tecla E é de 2 ações de entrada"),
        "{warnings:?}"
    );
    let door = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();

    // A value the game ignores, left by hand in the file, is warned of by validation.
    project
        .input_bindings
        .insert("pausar".into(), "Escape".into());
    let validation = query::validation(&project);
    assert_eq!(validation["valid"], true);
    let warnings = validation["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].as_str().unwrap().contains("Escape é reservada"),
        "{validation}"
    );
    // Both warnings stay in the project until fixed, but a later batch does not repeat them.
    let later = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!({"op": "rename_entity", "entity": door, "name": "Portão"})),
    )
    .unwrap();
    assert_eq!(later, json!({"created": {}}));
    assert_eq!(query::validation(&project), validation);
    command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "set_input_key", "action": "pausar", "key": "P"})),
    )
    .unwrap();
    assert_eq!(query::validation(&project), json!({"valid": true}));
}

#[test]
fn simulations_press_only_actions_the_project_has() {
    use oxy_core::headless::{self, SimulationRequest};
    let (mut project, _) = project(SceneKind::ThreeD);
    input_actions::create(&mut project, "Pular alto", "Space").unwrap();
    let run = |inputs: serde_json::Value, setup: serde_json::Value| {
        let request: SimulationRequest = serde_json::from_value(json!({
            "seconds": 0.2, "inputs": inputs, "setup": setup,
        }))
        .unwrap();
        headless::simulate(&project, &request)
    };
    let press = |action: &str| json!([{"type": "press", "at": 0.0, "action": action}]);
    run(press("pular alto"), json!([])).expect("by name, in any case");
    let error = run(press("voar"), json!([])).unwrap_err();
    assert!(
        error.contains("\"voar\" não existe") && error.contains("Pular alto"),
        "the error lists the actions: {error}"
    );
    // An action created by setup, by "$N" or by name.
    let setup = json!([{"op": "create_input_action", "name": "Voar", "key": "V"}]);
    run(press("$0"), setup.clone()).unwrap();
    run(press("Voar"), setup).unwrap();
}

fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
}

fn box_of(project: &Project, scene: &str, id: &str) -> ([f32; 3], [f32; 3]) {
    let collider = project
        .scene(scene)
        .unwrap()
        .entity(id)
        .unwrap()
        .physics3d
        .clone()
        .unwrap();
    match collider.shape {
        CollisionShape::Box { size } => (size, collider.center),
        other => panic!("box expected: {other:?}"),
    }
}

#[test]
fn fit_collider_wraps_the_shape_or_its_pieces_and_a_box_left_behind_is_warned() {
    use glam::Vec3;
    use oxy_core::spatial;
    let (mut project, scene) = project(SceneKind::ThreeD);
    // The collider was added before the dimensions changed: it keeps the old box.
    let report = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
             "name": "Pouso", "position": [0.0, 0.7, -93.5]},
            {"op": "add_component", "entity": "$0", "component": "collider3d"},
            {"op": "update_entity", "entity": "$0", "patch": {"dimensions": [9.0, 0.4, 7.0]}},
        ])),
    )
    .unwrap();
    let pad = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let warnings = report["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let warning = warnings[0].as_str().unwrap();
    assert!(
        warning.starts_with("Comando 2 (update_entity, o 3º do lote): Pouso")
            && warning.contains("[9, 0.4, 7]")
            && warning.contains("[1, 1, 1]")
            && warning.contains(&format!("fit_collider {{\"entity\": \"{pad}\"}}")),
        "{warning}"
    );
    let fitted = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!({"op": "fit_collider", "entity": pad})),
    )
    .unwrap();
    assert_eq!(fitted, json!({"created": {}}), "nothing left to warn");
    assert_eq!(box_of(&project, &scene, &pad), ([9., 0.4, 7.], [0.; 3]));

    // A fit later in the batch settles it, and a scale change needs none: the box follows it.
    let report = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}},
            {"op": "add_component", "entity": "$0", "component": "collider3d"},
            {"op": "update_entity", "entity": "$0", "patch": {"dimensions": [2.0, 3.0, 4.0]}},
            {"op": "fit_collider", "entity": "$0", "margin": 0.5},
            {"op": "set_transform", "entity": pad, "scale": [2.0, 1.0, 1.0]},
        ])),
    )
    .unwrap();
    assert!(report.get("warnings").is_none(), "{report}");
    let cube = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(box_of(&project, &scene, &cube).0, [3., 4., 5.]);

    // A fitted box is followed too: a plane's, as thin as allowed, and one with a margin.
    let report = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Plane"}, "name": "Piso"},
            {"op": "add_component", "entity": "$0", "component": "collider3d"},
            {"op": "fit_collider", "entity": "$0"},
        ])),
    )
    .unwrap();
    let floor = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    assert!(near(box_of(&project, &scene, &floor).0, [1., 0.001, 1.]));
    for entity in [&floor, &cube] {
        let report = command::apply_and_report(
            &mut project,
            &scene,
            &batch(json!({"op": "update_entity", "entity": entity,
                          "patch": {"dimensions": [20.0, 1.0, 20.0]}})),
        )
        .unwrap();
        let warning = report["warnings"][0].as_str().unwrap_or_default();
        assert!(
            warning.contains(&format!("({entity}) agora mede [20, 1, 20]"))
                && warning.contains("fit_collider"),
            "{report}"
        );
    }

    // With children: the pieces of a turned and scaled group, in the group's own axes.
    let applied = command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Seção",
             "position": [10.0, 0.0, 0.0]},
            {"op": "set_transform", "entity": "$0", "rotation": [0.0, 90.0, 0.0],
             "scale": [2.0, 2.0, 2.0]},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "parent": "$0",
             "position": [-2.0, 0.0, 0.0]},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "parent": "$0",
             "position": [3.0, 0.0, 0.0]},
            {"op": "add_component", "entity": "$0", "component": "sensor3d"},
            {"op": "fit_collider", "entity": "$0", "children": true, "margin": 0.2},
        ])),
    )
    .unwrap();
    let group = applied[0].created[0].clone();
    let (size, center) = box_of(&project, &scene, &group);
    // From -2.5 to 3.5 along the group's X, plus 0.2 m (0.1 at scale 2) on every side.
    assert!(near(size, [6.2, 1.2, 1.2]), "{size:?}");
    assert!(near(center, [0.5, 0., 0.]), "{center:?}");
    let level = project.scene(&scene).unwrap();
    let collider = level.entity(&group).unwrap().physics3d.as_ref().unwrap();
    assert!(collider.sensor, "a sensor stays a sensor");
    let (bounds, _) =
        spatial::collider3d_bounds(collider, level.world_matrix(&group).unwrap()).unwrap();
    let shown = spatial::visual_bounds(level, &level.descendants(&group)).unwrap();
    assert!(
        bounds.min.abs_diff_eq(shown.min - Vec3::splat(0.2), 1e-4)
            && bounds.max.abs_diff_eq(shown.max + Vec3::splat(0.2), 1e-4),
        "{bounds:?} / {shown:?}"
    );

    // What it cannot fit is refused, saying why.
    let others = command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Sphere"}, "name": "Bola"},
            {"op": "add_component", "entity": "$0", "component": "collider3d"},
            {"op": "update_entity", "entity": "$0",
             "patch": {"physics3d": {"shape": {"Box": null, "Sphere": {"radius": 0.5}}}}},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Solta"},
            {"op": "create_entity", "kind": {"type": "preset", "preset": "first_person"},
             "name": "Jogador"},
        ])),
    )
    .unwrap();
    let (ball, loose, player) = (
        others[0].created[0].clone(),
        others[3].created[0].clone(),
        others[4].created[0].clone(),
    );
    for (command, expected) in [
        (
            json!({"op": "fit_collider", "entity": group}),
            "Seção não tem forma própria; com children: true",
        ),
        (
            json!({"op": "fit_collider", "entity": ball, "shape": "convex", "children": true}),
            "O colisor convex usa a forma do próprio Bola, sem as peças dentro dele",
        ),
        (
            json!({"op": "fit_collider", "entity": loose}),
            "Solta não tem colisor",
        ),
        (
            json!({"op": "fit_collider", "entity": player}),
            "Personagem 3D",
        ),
        (
            json!({"op": "fit_collider", "entity": pad, "margin": -1.0}),
            "margin",
        ),
        (
            json!({"op": "fit_collider", "entity": "fantasma"}),
            "Objeto fantasma não existe",
        ),
    ] {
        let before = project.clone();
        let error = command::apply(&mut project, &scene, &batch(command)).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
        assert_eq!(project, before);
    }

    // The 2D box collider takes the world box, as the editor's Ajustar ao objeto does.
    let (mut flat, plane) = self::project(SceneKind::TwoD);
    let report = command::apply_and_report(
        &mut flat,
        &plane,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Rectangle"},
             "name": "Chão", "position": [1.0, 2.0, 0.0]},
            {"op": "add_component", "entity": "$0", "component": "collider2d"},
            {"op": "update_entity", "entity": "$0", "patch": {"dimensions": [4.0, 2.0, 1.0]}},
        ])),
    )
    .unwrap();
    assert!(
        report["warnings"][0].as_str().unwrap().contains("Chão"),
        "{report}"
    );
    let floor = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    command::apply(
        &mut flat,
        &plane,
        &batch(json!({"op": "fit_collider", "entity": floor, "margin": 0.5})),
    )
    .unwrap();
    let level = flat.scene(&plane).unwrap();
    let bounds = spatial::collider_bounds(level, &floor).unwrap();
    let shown = spatial::visual_bounds(level, std::slice::from_ref(&floor)).unwrap();
    for axis in 0..2 {
        assert!(
            (bounds.min[axis] - (shown.min[axis] - 0.5)).abs() < 1e-4,
            "{bounds:?}"
        );
        assert!(
            (bounds.max[axis] - (shown.max[axis] + 0.5)).abs() < 1e-4,
            "{bounds:?}"
        );
    }
    // Fitted, it is still followed.
    let report = command::apply_and_report(
        &mut flat,
        &plane,
        &batch(json!({"op": "update_entity", "entity": floor,
                      "patch": {"dimensions": [8.0, 2.0, 1.0]}})),
    )
    .unwrap();
    assert!(
        report["warnings"][0]
            .as_str()
            .unwrap_or_default()
            .contains("Chão"),
        "{report}"
    );
}

#[test]
fn a_key_bound_to_two_actions_is_warned_by_the_batch_and_listed_in_the_summary() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let mut run = |command: serde_json::Value| {
        command::apply_and_report(&mut project, &scene, &batch(command)).unwrap()
    };
    let back = run(
        json!({"op": "create_input_action", "name": "Voltar ao checkpoint",
                          "key": "R"}),
    );
    assert!(back.get("warnings").is_none(), "{back}");
    let back = back["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    // "r" is the key R.
    let report = run(json!({"op": "create_input_action", "name": "Reiniciar fase", "key": "r"}));
    let restart = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let warning = report["warnings"][0].as_str().unwrap().to_owned();
    assert!(
        warning.starts_with("A tecla R é de 2 ações de entrada")
            && warning.contains(&format!("{back} (Voltar ao checkpoint)"))
            && warning.contains(&format!("{restart} (Reiniciar fase)"))
            && warning.contains("set_input_key"),
        "{warning}"
    );
    let summary = query::project_summary(&project);
    let listed = |summary: &serde_json::Value, id: &str| {
        summary["input_actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(
        listed(&summary, &restart)["shares_key_with"],
        json!([{"id": back, "name": "Voltar ao checkpoint"}])
    );
    // Projects may share a key on purpose: validation leaves it out.
    assert_eq!(query::validation(&project), json!({"valid": true}));
    let mut run = |command: serde_json::Value| {
        command::apply_and_report(&mut project, &scene, &batch(command)).unwrap()
    };
    assert_eq!(
        run(json!({"op": "set_input_key", "action": "Reiniciar fase", "key": "K"})),
        json!({"created": {}})
    );
    // set_input_key warns the same way.
    let report = run(json!({"op": "set_input_key", "action": back, "key": "K"}));
    assert!(
        report["warnings"][0]
            .as_str()
            .unwrap()
            .starts_with("A tecla K é de 2 ações de entrada"),
        "{report}"
    );
    run(json!({"op": "set_input_key", "action": back, "key": "R"}));
    let summary = query::project_summary(&project);
    assert!(listed(&summary, &restart).get("shares_key_with").is_none());

    // Only a batch that adds an action to a shared key warns, not one that takes one away.
    let mut run = |command: serde_json::Value| {
        command::apply_and_report(&mut project, &scene, &batch(command)).unwrap()
    };
    assert!(
        run(json!({"op": "set_input_key", "action": back, "key": "K"}))
            .get("warnings")
            .is_some()
    );
    let third = run(json!({"op": "create_input_action", "name": "Recarregar", "key": "K"}));
    assert!(
        third["warnings"][0]
            .as_str()
            .unwrap()
            .starts_with("A tecla K é de 3 ações de entrada"),
        "{third}"
    );
    assert_eq!(
        run(json!({"op": "delete_input_action", "action": "Recarregar"})),
        json!({"created": {}})
    );
}

#[test]
fn values_without_their_type_and_wrong_fields_are_refused_in_portuguese() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let trap = command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "create_entity", "kind": {"type": "group"}, "name": "Armadilha"})),
    )
    .unwrap()[0]
        .created[0]
        .clone();
    // Attributes have no type of their own: their values are always tagged.
    for (value, expected) in [
        (json!(3), "como {\"Number\":3}; recebeu 3"),
        (
            json!({"number": 3}),
            "como {\"Number\":3}; recebeu {\"number\":3} (o nome do tipo começa com maiúscula)",
        ),
        (
            json!({"Number": "muito"}),
            "como {\"Number\":1}; recebeu {\"Number\":\"muito\"}",
        ),
        (json!([1, 2, 3]), "como {\"Vector3\":[1,2,3]}"),
        (json!("sim"), "como {\"Text\":\"sim\"}; recebeu \"sim\""),
    ] {
        let before = project.clone();
        let error = command::apply(
            &mut project,
            &scene,
            &batch(json!({"op": "set_attribute", "entity": trap, "name": "vida", "value": value})),
        )
        .unwrap_err();
        assert!(
            error.message.contains(&format!(
                "O atributo vida precisa de um valor marcado com o tipo, {expected}"
            )),
            "{error}"
        );
        assert_eq!(project, before);
    }
    // Other enums: in Portuguese, with the spelling when only the case differs.
    let error = command::parse(&json!(
        {"op": "apply_movement_profile", "entity": trap, "profile": "Parkour"}
    ))
    .unwrap_err();
    assert!(
        error.starts_with("Comando 0 (apply_movement_profile, o 1º do lote) não reconhecido")
            && error.contains("valor `Parkour` desconhecido")
            && error.contains("escreva `parkour`")
            && !error.contains("unknown variant"),
        "{error}"
    );
    let error =
        command::parse(&json!({"op": "rename_entity", "entity": trap, "nome": "X"})).unwrap_err();
    assert!(error.contains("campo `nome` desconhecido"), "{error}");
    // Wrong types and lengths, too.
    for (command, expected) in [
        (
            json!({"op": "set_transform", "entity": trap, "position": [1, 2]}),
            "não reconhecido: tamanho errado: 2 itens, esperava uma lista de 3 itens (em `position`)",
        ),
        (
            json!({"op": "rename_entity", "entity": trap, "name": [1]}),
            "não reconhecido: tipo errado: recebeu uma lista, esperava um texto (em `name`)",
        ),
        (
            json!("texto"),
            "não reconhecido: tipo errado: recebeu o texto \"texto\", esperava um comando, um \
             objeto com op",
        ),
        (
            json!({"op": "duplicate_entities", "ids": [trap], "count": -1}),
            "não reconhecido: valor inválido: recebeu o número `-1`, esperava um número inteiro, \
             0 ou mais (em `count`)",
        ),
    ] {
        let error = command::parse(&command).unwrap_err();
        assert!(error.ends_with(expected), "{error}");
    }
}

/// A value of the wrong type deep in a command is refused with the path of its field: an agent
/// whose paint of 65 steps gave a line a fractional pixel read only the number, and looked for
/// it in the file. The same number elsewhere, where it is right, is not named.
#[test]
fn a_refusal_of_a_value_names_the_path_of_its_field() {
    let brush = json!({"radius": 2});
    let fraction = 180.570020591585;
    let mut steps: Vec<serde_json::Value> = (0..5)
        .map(|_| json!({"type": "stroke", "points": [[fraction, 3.0], [4.5, fraction]], "brush": brush}))
        .collect();
    steps.push(json!({"type": "line", "from": [fraction, 4], "to": [10, 12], "brush": brush}));
    let paint = |steps: Vec<serde_json::Value>| {
        json!([
            {"op": "rename_entity", "entity": "Caixa", "name": "Peça"},
            {"op": "paint", "entity": "Peça", "steps": steps},
        ])
    };
    assert_eq!(
        command::parse(&paint(steps.clone())).unwrap_err(),
        "Comando 1 (paint, o 2º do lote) não reconhecido: tipo errado: recebeu o número \
         `180.570020591585`, esperava um número inteiro, 0 ou mais (em `steps[5].from[0]`)"
    );
    // Other shapes: a field unknown, one missing, a value of no choice, a list for an object.
    for (step, expected) in [
        (
            json!({"type": "line", "from": [1, 4], "to": [10, 12], "brush": brush, "colour": "#FFFFFF"}),
            "campo `colour` desconhecido; os aceitos são `from`, `to`, `brush`, `color`, \
             `erase` (em `steps[5]`)",
        ),
        (
            json!({"type": "line", "from": [1, 4], "brush": brush}),
            "falta o campo `to` (em `steps[5]`)",
        ),
        (
            json!({"type": "fill", "at": [1, 4], "mode": "conectado", "color": "#FFFFFF"}),
            "(em `steps[5].mode`)",
        ),
        (
            json!({"type": "line", "from": [1, 4], "to": [10, 12], "brush": "grande"}),
            "(em `steps[5].brush`)",
        ),
        (
            json!({"type": "line", "from": [1, 4, 5], "to": [10, 12], "brush": brush}),
            "tamanho errado: 3 itens, esperava uma lista de 2 itens (em `steps[5].from`)",
        ),
    ] {
        let mut steps = steps.clone();
        steps[5] = step;
        let error = command::parse(&paint(steps)).unwrap_err();
        assert!(error.ends_with(expected), "{error}");
    }
    // A field missing from a fill, after an eraser stroke that may leave the same field out:
    // the fill is named, not the stroke.
    let error = command::parse(&paint(vec![
        json!({"type": "stroke", "points": [[1, 1]], "brush": brush, "erase": true}),
        json!({"type": "line", "from": [0, 0], "to": [3, 3], "brush": brush, "erase": true}),
        json!({"type": "fill", "at": [0, 0]}),
    ]))
    .unwrap_err();
    assert!(
        error.ends_with("falta o campo `color` (em `steps[2]`)"),
        "{error}"
    );
    // A whole number written with a decimal point is a fraction to JSON: the refusal says how
    // to write it.
    let mut whole = steps.clone();
    whole[5] = json!({"type": "line", "from": [180.0, 4], "to": [10, 12], "brush": brush});
    assert!(command::parse(&paint(whole)).unwrap_err().ends_with(
        "recebeu o número `180.0`, esperava um número inteiro, 0 ou mais; escreva-o sem o \
             ponto decimal, como `180` (em `steps[5].from[0]`)"
    ));
    // A command of very many values gets few tries, and answers quickly: with the wrong value
    // past them, no path rather than a long wait.
    let points: Vec<serde_json::Value> = (0..4096).map(|i| json!([i % 64, i / 64])).collect();
    let mut many: Vec<serde_json::Value> = (0..64)
        .map(|_| json!({"type": "pixels", "at": points, "color": "#FF0000"}))
        .collect();
    many[1]["color"] = json!([255, 0, 0]);
    let started = std::time::Instant::now();
    let error = command::parse(&paint(many)).unwrap_err();
    assert!(
        error.contains("recebeu uma lista, esperava um texto"),
        "{error}"
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
    // A text where a number goes, the same text a name elsewhere.
    let error = command::parse(&json!({
        "op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "dois",
        "position": [0, "dois", 0]
    }))
    .unwrap_err();
    assert!(error.ends_with("(em `position[1]`)"), "{error}");
    // An unknown command names its op; a command that is not an object, no field.
    let error = command::parse(&json!({"op": "voar"})).unwrap_err();
    assert!(error.ends_with("(em `op`)"), "{error}");
    let error = command::parse(&json!("voar")).unwrap_err();
    assert!(!error.contains("(em `"), "{error}");
}

/// A texture given to a piece whose material is not white comes out tinted by it: the batch
/// says so, with the command that shows the texture as it is, unless the colour came with it or
/// a later command changed it.
#[test]
fn a_texture_under_a_colour_that_tints_it_is_warned() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let texture = new_id();
    project.assets.push(Asset {
        id: texture.clone(),
        name: "Pistola - armação".into(),
        path: "Pistola - armação.png".into(),
        kind: AssetKind::Texture,
        model: None,
    });
    let report = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Armação"},
            {"op": "set_material", "entity": "$0", "color": [0.45, 0.7, 0.8, 1.0]},
            {"op": "set_material", "entity": "$0", "texture": texture},
        ])),
    )
    .unwrap();
    let piece = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let warnings = report["warnings"].as_array().unwrap();
    // The prose names the piece, never by its ID; the command ready to paste names it too, since
    // the name is that piece's alone in the scene.
    assert_eq!(
        warnings,
        &[json!(
            "Comando 2 (set_material, o 3º do lote): Armação mostra a textura Pistola - armação \
             sob a cor [0.45, 0.7, 0.8, 1] do material, que a tinge: cada pixel sai multiplicado \
             por essa cor. Para ver a textura como ela é, use set_material {\"entity\": \
             \"Armação\", \"color\": [1, 1, 1, 1]}"
        )]
    );
    assert!(!warnings[0].as_str().unwrap().contains(&piece));
    // The command it gives shows the texture as it is.
    let report = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!({"op": "set_material", "entity": "Armação", "color": [1, 1, 1, 1]})),
    )
    .unwrap();
    assert_eq!(report, json!({"created": {}}));
    assert_eq!(
        project.scenes[0].entity(&piece).unwrap().material.color,
        [1.; 4]
    );
    // Two pieces of one name: the prose still names it, and only the ready command takes the
    // exact reference, which the name no longer is.
    let report = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Armação"},
            {"op": "set_material", "entity": "$0", "color": [0.5, 0.5, 0.5, 1.0]},
            {"op": "set_material", "entity": "$0", "texture": "Pistola - armação"},
        ])),
    )
    .unwrap();
    let twin = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let warning = report["warnings"][0].as_str().unwrap();
    assert!(
        warning.contains(": Armação mostra a textura Pistola - armação sob")
            && warning.ends_with(&format!(
                "use set_material {{\"entity\": \"{twin}\", \"color\": [1, 1, 1, 1]}}"
            )),
        "{warning}"
    );
    // On white, with the colour in the same command or changed later in the batch, no warning.
    for commands in [
        json!({"op": "set_material", "entity": piece, "texture": texture}),
        json!({"op": "set_material", "entity": piece, "texture": texture, "color": [1, 0, 0, 1]}),
        json!([
            {"op": "set_material", "entity": piece, "color": [0.2, 0.2, 0.2, 1]},
            {"op": "set_material", "entity": piece, "texture": texture},
            {"op": "set_material", "entity": piece, "color": [0.5, 0.5, 0.5, 1]},
        ]),
    ] {
        let report = command::apply_and_report(&mut project, &scene, &batch(commands)).unwrap();
        assert_eq!(report, json!({"created": {}}));
    }
    // update_entity's material.texture warns the same way, unless the patch gives the colour.
    let report = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "set_material", "entity": piece, "color": [0.45, 0.7, 0.8, 1.0], "clear_texture": true},
            {"op": "update_entity", "entity": piece,
             "patch": {"material": {"texture": "Pistola - armação"}}},
        ])),
    )
    .unwrap();
    let warning = report["warnings"][0].as_str().unwrap();
    assert!(
        warning.starts_with("Comando 1 (update_entity, o 2º do lote): Armação mostra a textura")
            && warning.ends_with(&format!(
                "use set_material {{\"entity\": \"{piece}\", \"color\": [1, 1, 1, 1]}}"
            ))
            && !warning.split("Para ver").next().unwrap().contains(&piece),
        "{warning}"
    );
    let report = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "set_material", "entity": piece, "clear_texture": true},
            {"op": "update_entity", "entity": piece,
             "patch": {"material": {"texture": texture, "color": [0.45, 0.7, 0.8, 1.0]}}},
        ])),
    )
    .unwrap();
    assert_eq!(report, json!({"created": {}}));
}

#[test]
fn game_variables_are_created_updated_and_deleted_by_command() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let commands = batch(json!([
        {"op": "create_variable", "name": " Moedas ", "value": 0},
        {"op": "create_variable", "name": "Fase atual", "value": "Início", "persistent": true},
        {"op": "create_variable", "name": "Ligado", "value": false},
        {"op": "create_variable", "name": "Saída", "value": {"Vector3": [0, 1, 0]}},
    ]));
    assert_eq!(commands[0].label(), "Criar variável do jogo");
    let before = command::batch_warnings(&project);
    let applied = command::apply(&mut project, &scene, &commands).unwrap();
    let id = |index: usize| applied[index].created[0].clone();
    let (coins, stage) = (id(0), id(1));
    let declared: Vec<_> = project
        .variables
        .iter()
        .map(|v| (v.id.clone(), v.name.as_str(), v.value.clone(), v.persistent))
        .collect();
    assert_eq!(
        declared,
        [
            (coins.clone(), "Moedas", Value::Number(0.), false),
            (
                stage.clone(),
                "Fase atual",
                Value::Text("Início".into()),
                true
            ),
            (id(2), "Ligado", Value::Bool(false), false),
            (id(3), "Saída", Value::Vector3([0., 1., 0.]), false),
        ]
    );
    // The answer names what was created.
    let report = command::report(&project, &applied, &before);
    assert_eq!(report["created"]["0"][0]["name"], "Moedas");
    assert!(report.get("warnings").is_none(), "{report}");

    for (command, expected) in [
        (
            json!({"op": "create_variable", "name": "MOEDAS", "value": 1}),
            "Já existe uma variável do jogo chamada \"Moedas\"",
        ),
        (
            json!({"op": "create_variable", "name": " ", "value": 1}),
            "nome",
        ),
        (
            json!({"op": "create_variable", "name": "Moedas · Fase", "value": 1}),
            "não pode ter ·",
        ),
        (
            json!({"op": "create_variable", "name": "Alvo", "value": {"Object": null}}),
            "não guarda objetos",
        ),
        (
            json!({"op": "create_variable", "name": "Ponto", "value": [1, 2, 3]}),
            "como {\"Vector3\":[1,2,3]}",
        ),
        (
            json!({"op": "update_variable", "variable": "Moedas", "value": "dez"}),
            "como {\"Number\":1}",
        ),
        (
            json!({"op": "update_variable", "variable": "Ligado", "name": "fase ATUAL"}),
            "Já existe",
        ),
        (
            json!({"op": "update_variable", "variable": "Vidas", "value": 3}),
            "A variável do jogo \"Vidas\" não existe no projeto. Variáveis: Moedas, Fase atual, \
             Ligado, Saída",
        ),
        (
            json!({"op": "delete_variable", "variable": "Vidas"}),
            "A variável do jogo \"Vidas\" não existe no projeto",
        ),
    ] {
        let before = project.clone();
        let error = command::apply(&mut project, &scene, &batch(command)).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
        assert_eq!(project, before);
    }

    // A plain value is read as the variable's type; a tagged one may change the type.
    command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "update_variable", "variable": "moedas", "value": 10, "persistent": true},
            {"op": "update_variable", "variable": "Ligado", "name": "Aceso", "value": true},
            {"op": "update_variable", "variable": stage, "value": {"Number": 1}},
        ])),
    )
    .unwrap();
    let coins_now = oxy_core::variables::get(&project, &coins).unwrap();
    assert_eq!(
        (&coins_now.value, coins_now.persistent),
        (&Value::Number(10.), true)
    );
    assert_eq!(project.variables[2].name, "Aceso");
    assert_eq!(project.variables[2].value, Value::Bool(true));
    assert_eq!(project.variables[1].value, Value::Number(1.));

    let summary = query::project_summary(&project);
    assert_eq!(
        summary["variables"][0],
        json!({"id": coins, "name": "Moedas", "type": "Number", "value": {"Number": 10.0},
               "persistent": true, "used_by": []})
    );
    assert_eq!(summary["variables"][3]["type"], "Vector3");

    // By its name or by the place in the batch that creates it.
    command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_variable", "name": "Sobra", "value": 0},
            {"op": "delete_variable", "variable": "$0"},
            {"op": "delete_variable", "variable": "Moedas"},
        ])),
    )
    .unwrap();
    assert!(oxy_core::variables::get(&project, &coins).is_none());
    assert_eq!(project.variables.len(), 3);
    assert!(validate_project(&project).is_ok());
}

#[test]
fn commands_take_a_scene_by_name_and_store_its_id() {
    let (mut project, start) = project(SceneKind::ThreeD);
    let applied = command::apply(
        &mut project,
        &start,
        &batch(json!([
            {"op": "create_scene", "name": "Menu", "kind": "3d"},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Porta", "scene": "menu"},
            {"op": "set_visible", "entity": "$1", "scene": " MENU ", "visible": false},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Placa"},
            {"op": "copy_entities", "ids": ["$3"], "to_scene": "menu"},
            {"op": "set_start_scene", "scene": "Menu"},
        ])),
    )
    .unwrap();
    let menu = applied[0].created[0].clone();
    assert_eq!(project.start_scene, menu);
    let door = project
        .scene(&menu)
        .unwrap()
        .entity(&applied[1].created[0])
        .unwrap();
    assert!(!door.visible);
    assert!(
        project
            .scene(&menu)
            .unwrap()
            .entity(&applied[4].created[0])
            .is_some()
    );
    // The default scene of a batch may be a name.
    let door_id = door.id.clone();
    command::apply(
        &mut project,
        "menu",
        &batch(json!([
            {"op": "set_visible", "entity": door_id, "visible": true},
            {"op": "rename_scene", "scene": "Cena 3D", "name": "Pista"},
        ])),
    )
    .unwrap();
    let door = project.scene(&menu).unwrap().entity(&door_id).unwrap();
    assert!(door.visible);
    assert_eq!(project.scene(&start).unwrap().name, "Pista");
    // A scene the project lacks: what received it, and the scenes.
    let scenes = format!(
        "Cenas: [{{\"id\":\"{start}\",\"name\":\"Pista\"}},{{\"id\":\"{menu}\",\"name\":\"Menu\"}}]"
    );
    let before = project.clone();
    for (commands, expected) in [
        (
            json!([{"op": "create_entity", "kind": {"type": "group"}, "scene": "Fase 9"}]),
            format!(
                "Comando 0 (create_entity, o 1º do lote): scene recebeu \"Fase 9\", que não é o \
                 ID nem o nome de uma cena do projeto. {scenes}. Nada foi alterado."
            ),
        ),
        (
            json!([{"op": "copy_entities", "ids": [door_id], "scene": "Menu",
                    "to_scene": "Fase 9"}]),
            format!(
                "Comando 0 (copy_entities, o 1º do lote): to_scene recebeu \"Fase 9\", que não é \
                 o ID nem o nome de uma cena do projeto. {scenes}. Nada foi alterado."
            ),
        ),
    ] {
        let error = command::apply(&mut project, &start, &batch(commands)).unwrap_err();
        assert_eq!(error.to_string(), expected);
        assert_eq!(project, before);
    }
    // Two scenes with one name: the name is refused, the ID taken.
    command::apply(
        &mut project,
        &start,
        &batch(json!([{"op": "create_scene", "name": "MENU", "kind": "2d"}])),
    )
    .unwrap();
    let error = command::apply(
        &mut project,
        &start,
        &batch(json!([{"op": "set_start_scene", "scene": "menu"}])),
    )
    .unwrap_err();
    assert!(
        error
            .message
            .starts_with("scene recebeu \"menu\", o nome de 2 cenas; use o ID: [{\"id\":"),
        "{error}"
    );
    command::apply(
        &mut project,
        &start,
        &batch(json!([{"op": "set_start_scene", "scene": menu}])),
    )
    .unwrap();
}

#[test]
fn update_entity_refuses_the_degrees_reads_add_to_keyframes() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let applied = command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Disco"},
            {"op": "set_clip", "entity": "$0", "name": "Giro", "duration": 1.0, "tracks": [
                {"keyframes": [{"time": 0.0}, {"time": 1.0, "rotation": [0.0, 90.0, 0.0]}]}]},
        ])),
    )
    .unwrap();
    let disc = applied[0].created[0].clone();
    let mut clips = query::entity(&project, &scene, &disc).unwrap()["clips"].clone();
    clips[0]["tracks"][0]["keyframes"][1]["rotation_degrees"] = json!([0.0, 45.0, 0.0]);
    let before = project.clone();
    let error = command::apply(
        &mut project,
        &scene,
        &batch(json!([{"op": "update_entity", "entity": disc, "patch": {"clips": clips}}])),
    )
    .unwrap_err();
    assert!(
        error
            .message
            .starts_with("Patch inválido: os quadros-chave das animações não guardam")
            && error.message.contains("use set_clip"),
        "{error}"
    );
    assert_eq!(project, before);
    // Without it, the keyframes as read go back as they were.
    for keyframe in clips[0]["tracks"][0]["keyframes"].as_array_mut().unwrap() {
        keyframe.as_object_mut().unwrap().remove("rotation_degrees");
    }
    command::apply(
        &mut project,
        &scene,
        &batch(json!([{"op": "update_entity", "entity": disc, "patch": {"clips": clips}}])),
    )
    .unwrap();
    assert_eq!(project, before);
}

#[test]
fn an_object_of_another_scene_is_named_with_both_scenes_and_placeholders_carry_their_scene() {
    let (mut project, start) = project(SceneKind::ThreeD);
    let start_name = project.scene(&start).unwrap().name.clone();
    // A command without scene whose entity is a "$N" works where the object was created.
    let applied = command::apply(
        &mut project,
        &start,
        &batch(json!([
            {"op": "create_scene", "name": "Pista", "kind": "3d"},
            {"op": "create_entity", "scene": "Pista", "kind": {"type": "group"},
             "name": "Controle da corrida"},
            {"op": "set_visible", "entity": "$1", "visible": false},
            {"op": "set_attribute", "entity": "$1", "name": "Etapa", "value": {"Number": 0}},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Bandeira",
             "parent": "$1"},
        ])),
    )
    .unwrap();
    let course = project.scenes.iter().find(|s| s.name == "Pista").unwrap();
    let control = course.entity(&applied[1].created[0]).unwrap();
    assert!(!control.visible);
    assert_eq!(control.attributes["Etapa"], Value::Number(0.));
    let flag = course.entity(&applied[4].created[0]).unwrap();
    assert_eq!(flag.parent.as_deref(), Some(control.id.as_str()));
    assert!(project.scene(&start).unwrap().entities.is_empty());
    let control = control.id.clone();
    // In a later batch, the ID alone uses the batch's scene: the error names it and the
    // object's own, by name.
    let error = command::apply(
        &mut project,
        &start,
        &batch(json!([{"op": "set_visible", "entity": control, "visible": true}])),
    )
    .unwrap_err()
    .to_string();
    assert_eq!(
        error,
        format!(
            "Comando 0 (set_visible, o 1º do lote): Controle da corrida não existe na cena \
             {start_name} (a do comando); ele está na cena Pista: passe scene. Nada foi alterado."
        )
    );
    let error = command::apply(
        &mut project,
        &start,
        &batch(json!([{"op": "rename_entity", "entity": "nada", "name": "Outro"}])),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains(&format!(
            "Objeto nada não existe na cena {start_name} (a do comando) nem em outra cena do \
             projeto"
        )),
        "{error}"
    );
    // A scene given to the command wins over the placeholder's.
    let error = command::apply(
        &mut project,
        &start,
        &batch(json!([
            {"op": "create_entity", "scene": "Pista", "kind": {"type": "group"}, "name": "Poste"},
            {"op": "set_visible", "scene": start, "entity": "$0", "visible": false},
        ])),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("Poste não existe na cena") && error.contains("ele está na cena Pista"),
        "{error}"
    );
}

#[test]
fn collision_filters_take_group_names_in_patches_and_presets_and_reads_name_them() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    project.collision_groups.insert(5, "Inimigos".into());
    let applied = command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Área"},
            {"op": "add_component", "entity": "$0", "component": "sensor3d"},
            {"op": "update_entity", "entity": "$0", "patch": {"physics3d": {"filter": {
                "category": ["áreas"], "mask": ["Personagens", "Inimigos"]}}}},
            {"op": "create_entity", "kind": {"type": "preset", "preset": "first_person",
             "camera": "none", "filter": {"category": ["Personagens"]}}},
            {"op": "create_entity", "kind": {"type": "preset", "preset": "platform",
             "filter": {"mask": "Personagens"}}},
            {"op": "update_entity", "entity": "$3", "patch": {"character3d": {"body": {
                "filter": {"mask": ["Cenário padrão", "Personagens"]}}}}},
            {"op": "create_entity", "kind": {"type": "preset", "preset": "platform",
             "filter": {"category": 2, "mask": 3}}},
        ])),
    )
    .unwrap();
    let level = project.scene(&scene).unwrap();
    let area = level.entity(&applied[0].created[0]).unwrap();
    let filter = &area.physics3d.as_ref().unwrap().filter;
    assert_eq!((filter.category, filter.mask), (4, 2 | 32));
    let player = level.entity(&applied[3].created[0]).unwrap();
    let body = &player.character3d.as_ref().unwrap().body.filter;
    assert_eq!((body.category, body.mask), (2, 1 | 2));
    let platform = level.entity(&applied[4].created[0]).unwrap();
    let solid = &platform.physics3d.as_ref().unwrap().filter;
    assert_eq!(
        (solid.category, solid.mask),
        (1, 2),
        "the category left out keeps the default"
    );
    // A preset takes bits too.
    let lift = level.entity(&applied[6].created[0]).unwrap();
    let solid = &lift.physics3d.as_ref().unwrap().filter;
    assert_eq!((solid.category, solid.mask), (2, 3));
    // Bits still work, and "all" is every group.
    let area_id = area.id.clone();
    command::apply(
        &mut project,
        &scene,
        &batch(
            json!([{"op": "update_entity", "entity": area_id, "patch": {"physics3d": {
            "filter": {"category": 8, "mask": "all"}}}}]),
        ),
    )
    .unwrap();
    let read = query::entity(&project, &scene, &area_id).unwrap();
    let filter = &read["physics3d"]["filter"];
    assert_eq!(
        (&filter["category"], &filter["mask"]),
        (&json!(8), &json!(u32::MAX))
    );
    assert_eq!(filter["category_groups"], json!(["Grupo 4"]));
    assert_eq!(filter["mask_groups"], json!("all"));
    let player = query::entity(&project, &scene, &applied[3].created[0]).unwrap();
    assert_eq!(
        player["character3d"]["body"]["filter"]["mask_groups"],
        json!(["Cenário padrão", "Personagens"])
    );
    // An unknown name is refused with the groups; so are other values.
    for (filter, expected) in [
        (
            json!({"category": ["Personagem"]}),
            "physics3d.filter.category: o grupo de colisão \"Personagem\" não existe; grupos: \
             Cenário padrão, Personagens, Áreas, Inimigos",
        ),
        (
            json!({"mask": [1]}),
            "physics3d.filter.mask: a lista leva nomes de grupos de colisão",
        ),
        (json!({"mask": true}), "informe um número (os bits)"),
        (
            json!({"category": -1}),
            "physics3d.filter.category: os bits são um número inteiro de 0 a 4294967295",
        ),
    ] {
        let error = command::apply(
            &mut project,
            &scene,
            &batch(json!([{"op": "update_entity", "entity": area_id,
                           "patch": {"physics3d": {"filter": filter}}}])),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains(expected), "{error}");
    }
    let error = command::apply(
        &mut project,
        &scene,
        &batch(
            json!([{"op": "create_entity", "kind": {"type": "preset", "preset": "platform",
                       "filter": {"category": ["Nada"]}}}]),
        ),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("filter.category: o grupo de colisão \"Nada\""),
        "{error}"
    );
}

#[test]
fn models_are_replaced_keeping_their_id_renamed_deleted_when_unused_and_read_by_part() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let report = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Checkpoint 1",
             "position": [3.0, 0.0, 0.0]},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
             "name": "Bandeira", "parent": "$0"},
            {"op": "save_model", "entity": "$0", "name": "Checkpoint"},
            {"op": "place_model", "model": "Checkpoint", "position": [0.0, 0.0, 10.0]},
        ])),
    )
    .unwrap();
    let model = report["created"]["2"][0]["id"].as_str().unwrap().to_owned();
    // The placed root keeps the name it was saved with, and the answer says it.
    assert_eq!(report["created"]["3"][0]["name"], "Checkpoint 1");
    let first: Vec<String> = report["created"]["3"]
        .as_array()
        .unwrap()
        .iter()
        .map(|piece| piece["id"].as_str().unwrap().to_owned())
        .collect();
    let listed = |project: &Project| {
        query::project_summary(project)["assets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == model.as_str())
            .unwrap()
            .clone()
    };
    let entry = listed(&project);
    assert_eq!(
        (&entry["part_count"], &entry["root"]["name"]),
        (&json!(2), &json!("Checkpoint 1"))
    );
    // The parts, by name or ID, each parent before its children.
    let parts =
        query::answer(&project, &scene, "summary", &json!({"model": "checkpoint"})).unwrap();
    let root = parts["root"]["id"].clone();
    assert_eq!(
        parts,
        json!({"id": model, "name": "Checkpoint", "root": {"id": root, "name": "Checkpoint 1"},
               "parts": [
                   {"id": root, "name": "Checkpoint 1", "parent": null, "kind": "group"},
                   {"id": parts["parts"][1]["id"], "name": "Bandeira", "parent": root,
                    "kind": "shape"}],
               "total": 2})
    );
    let page = query::answer(
        &project,
        &scene,
        "summary",
        &json!({"model": model, "limit": 1}),
    )
    .unwrap();
    assert_eq!(
        (
            page["parts"].as_array().unwrap().len(),
            &page["next_offset"]
        ),
        (1, &json!(1))
    );
    let error =
        query::answer(&project, &scene, "summary", &json!({"model": "Fantasma"})).unwrap_err();
    assert!(
        error.starts_with("Modelo Fantasma não existe no projeto. Modelos: Checkpoint ("),
        "{error}"
    );

    // Replaced, the model keeps its ID and name, and its root the old root's name ("Ponto"
    // becomes "Checkpoint 1"); the batch reaches the new content.
    let replaced = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Ponto"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Sphere"},
             "name": "Luz", "parent": "$0"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cylinder"},
             "name": "Haste", "parent": "$0"},
            {"op": "save_model", "entity": "$0", "replace": "Checkpoint"},
            {"op": "place_model", "model": "$3", "position": [0.0, 0.0, 20.0]},
            {"op": "rename_entity", "entity": "$4@$3@$1", "name": "Luz colocada"},
        ])),
    )
    .unwrap();
    assert_eq!(
        replaced["created"]["3"],
        json!([{"id": model, "name": "Checkpoint"}])
    );
    assert_eq!(
        replaced["notes"]["3"],
        json!([
            "A raiz do modelo continua com o nome \"Checkpoint 1\", a rotação [0°, 0°, 0°] e a \
             escala [1, 1, 1] da raiz anterior"
        ])
    );
    let second = replaced["created"]["4"].as_array().unwrap().clone();
    assert_eq!(second.len(), 3);
    assert_eq!(second[0]["name"], "Checkpoint 1");
    let level = project.scene(&scene).unwrap();
    let lamp = level
        .entities
        .iter()
        .find(|e| e.name == "Luz colocada")
        .unwrap();
    assert_eq!(lamp.parent.as_deref(), second[0]["id"].as_str());
    // The placement made before is a copy: it keeps its pieces and its origin.
    let kept: Vec<(&str, Option<&str>)> = first
        .iter()
        .map(|id| {
            let e = level.entity(id).unwrap();
            (e.name.as_str(), e.model_source.as_deref())
        })
        .collect();
    assert_eq!(
        kept,
        [
            ("Checkpoint 1", Some(model.as_str())),
            ("Bandeira", Some(model.as_str()))
        ]
    );
    let entry = listed(&project);
    assert_eq!(
        (&entry["part_count"], &entry["root"]["name"]),
        (&json!(3), &json!("Checkpoint 1"))
    );
    assert_eq!(entry["used_by"].as_array().unwrap().len(), 2);
    assert_eq!(
        batch(json!({"op": "save_model", "entity": "x", "replace": "m"}))[0].label(),
        "Substituir modelo"
    );

    // A name another model has, and an asset that is not a model, are refused.
    let ponto = replaced["created"]["0"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "save_model", "entity": ponto, "name": "Marco"})),
    )
    .unwrap();
    let texture = new_id();
    let audio = new_id();
    let stones = [new_id(), new_id()];
    for (id, name, path, kind) in [
        (&texture, "Placa", "assets/placa.png", AssetKind::Texture),
        (
            &audio,
            "Checkpoint",
            "assets/checkpoint.wav",
            AssetKind::Audio,
        ),
        (&stones[0], "Pedra", "assets/pedra.png", AssetKind::Texture),
        (
            &stones[1],
            "Pedra",
            "assets/pedra-2.png",
            AssetKind::Texture,
        ),
    ] {
        project.assets.push(Asset {
            id: id.clone(),
            name: name.into(),
            path: path.into(),
            kind,
            model: None,
        });
    }
    let before = project.clone();
    for (command, expected) in [
        (
            json!({"op": "save_model", "entity": ponto, "replace": model, "name": " marco "}),
            "Já existe um modelo chamado \"Marco\"",
        ),
        (
            json!({"op": "save_model", "entity": ponto, "replace": texture}),
            "O recurso Placa não é um modelo",
        ),
        (
            json!({"op": "rename_asset", "asset": "checkpoint", "name": "Outro"}),
            "\"checkpoint\" é o nome de 2 recursos: Checkpoint (modelo), Checkpoint (áudio); \
             passe kind (Model ou Audio)",
        ),
        (
            json!({"op": "rename_asset", "asset": "Checkpoint", "kind": "Model", "name": "marco"}),
            "Já existe um modelo com o nome \"Marco\"; escolha outro nome",
        ),
        (
            json!({"op": "save_model", "entity": ponto, "name": "checkpoint"}),
            "escolha outro nome com name, ou troque o conteúdo desse modelo com replace",
        ),
        (
            json!({"op": "rename_asset", "asset": "Placa", "kind": "Model", "name": "X"}),
            "O recurso Placa é uma textura, não um modelo",
        ),
        (
            json!({"op": "rename_asset", "asset": "Fantasma", "kind": "Model", "name": "X"}),
            "O recurso Fantasma não existe no projeto. Modelos: Checkpoint (modelo), Marco \
             (modelo)",
        ),
        (
            json!({"op": "rename_asset", "asset": "pedra", "name": "X"}),
            "\"pedra\" é o nome de 2 recursos: Pedra (textura, assets/pedra.png), Pedra \
             (textura, assets/pedra-2.png); passe o ID que o oxy_project lista",
        ),
        (
            json!({"op": "rename_asset", "asset": texture, "kind": "Audio", "name": "X"}),
            "O recurso Placa é uma textura, não um áudio",
        ),
        (
            json!({"op": "rename_asset", "asset": "Placa", "name": "  "}),
            "Informe um nome para o recurso",
        ),
        (
            json!({"op": "delete_asset", "asset": "Checkpoint", "kind": "Model"}),
            "Não é possível excluir o modelo Checkpoint, que ainda está em uso; tire estes usos \
             antes (as colocações do modelo saem com delete_entities das raízes listadas):\n\
             Cena 3D → Checkpoint 1: modelo\nCena 3D → Checkpoint 1: modelo",
        ),
    ] {
        let error = command::apply(&mut project, &scene, &batch(command))
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{error}");
        assert!(
            stones.iter().all(|id| !error.contains(id.as_str())),
            "{error}"
        );
        assert_eq!(project, before, "a refused batch changes nothing");
    }
    // Many assets of the kind asked for: the first ten, and how many more.
    let mut crowded = project.clone();
    crowded.assets.extend((1..=11).map(|n| Asset {
        id: new_id(),
        name: format!("Ladrilho {n}"),
        path: format!("assets/ladrilho-{n}.png"),
        kind: AssetKind::Texture,
        model: None,
    }));
    let error = command::apply(
        &mut crowded,
        &scene,
        &batch(json!({"op": "delete_asset", "asset": "Fantasma", "kind": "Texture"})),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("Texturas: Placa (textura), Pedra (textura)")
            && error.contains("Ladrilho 7 (textura), … e mais 4"),
        "{error}"
    );
    let error =
        command::parse(&json!({"op": "delete_asset", "asset": "a", "kind": "model"})).unwrap_err();
    assert!(error.contains("escreva `Model`"), "{error}");

    // Renaming keeps the ID and the file; a name of another kind is fine; as one undo step.
    let mut images = TextureCache::default();
    let mut history = CommandHistory::new();
    let start = project.clone();
    history.begin("Agente: 4 comandos", &project, &images);
    let applied = command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "rename_asset", "asset": "checkpoint", "kind": "Audio",
             "name": "Som do checkpoint"},
            {"op": "rename_asset", "asset": texture, "name": "Checkpoint"},
            {"op": "delete_asset", "asset": "Checkpoint", "kind": "Texture"},
            {"op": "update_entity", "entity": ponto, "patch": {"material": {"texture": stones[0]}}},
        ])),
    )
    .unwrap();
    history.commit(&project, &mut images).unwrap();
    assert!(applied.iter().take(3).all(|a| a.created.is_empty()));
    let sound = project.asset(&audio).unwrap();
    assert_eq!(
        (sound.name.as_str(), sound.path.as_str()),
        ("Som do checkpoint", "assets/checkpoint.wav")
    );
    assert!(project.asset(&texture).is_none(), "an unused asset goes");
    let error = command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "delete_asset", "asset": stones[0]})),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("Não é possível excluir a textura Pedra")
            && error.contains("Cena 3D → Ponto: material")
            && !error.contains("delete_entities"),
        "{error}"
    );
    history.undo(&mut project, &mut images).unwrap();
    assert_eq!(project, start, "one undo step");
    for (command, label) in [
        (
            json!({"op": "rename_asset", "asset": "a", "name": "b"}),
            "Renomear recurso",
        ),
        (
            json!({"op": "delete_asset", "asset": "a"}),
            "Excluir recurso",
        ),
    ] {
        assert_eq!(batch(command)[0].label(), label);
    }

    // Once its placements are gone, the model goes too.
    let roots = [
        first[0].clone(),
        second[0]["id"].as_str().unwrap().to_owned(),
    ];
    command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "delete_entities", "ids": roots},
            {"op": "delete_asset", "asset": model},
        ])),
    )
    .unwrap();
    assert!(project.asset(&model).is_none());
    validate_project(&project).unwrap();
}
