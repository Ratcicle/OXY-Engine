//! Names where commands took only IDs (surfaces, object and surface values, interface
//! bindings, camera targets, animation tracks, input actions in patches) and place_model's
//! rotation and scale with save_model replace keeping the model's root.
use oxy_core::{
    command::{self, Command},
    document::*,
    editing,
    texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};

fn project() -> (Project, Id) {
    let project = editing::blank_project("Nomes", SceneKind::ThreeD).unwrap();
    let scene = project.start_scene.clone();
    (project, scene)
}

fn batch(value: Json) -> Vec<Command> {
    command::parse(&value).unwrap()
}

fn named<'a>(project: &'a Project, scene: &str, name: &str) -> &'a Entity {
    let found = project.scene(scene).unwrap().entities_named(name);
    assert_eq!(found.len(), 1, "{name}");
    found[0]
}

/// The batch fails whole with a message holding `expected`, and the project stays.
fn refused(project: &mut Project, scene: &str, value: Json, expected: &str) {
    let before = project.clone();
    let error = command::apply(project, scene, &batch(value.clone())).unwrap_err();
    assert!(error.message.contains(expected), "{value}: {error}");
    assert_eq!(*project, before);
}

#[test]
fn surfaces_objects_bindings_cameras_tracks_and_actions_go_by_name() {
    let (mut project, scene) = project();
    command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_surface", "preset": "ice", "name": "Gelo escorregadio"},
            {"op": "create_surface", "preset": "mud", "name": "Lama"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Degrau"},
            {"op": "add_component", "entity": "Degrau", "component": "collider3d"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Porta"},
            {"op": "create_entity", "kind": {"type": "ui", "element": "Bar"}, "name": "Vida"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Herói"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Sphere"},
             "name": "Cabeça", "parent": "Herói"},
            {"op": "add_component", "entity": "Herói", "component": "character"},
            {"op": "create_entity", "kind": {"type": "camera"}, "name": "Câmera"},
            {"op": "add_component", "entity": "Câmera", "component": "camera_control"},
            {"op": "create_input_action", "name": "Disparar", "key": "F"},
        ])),
    )
    .unwrap();
    let ice = project.surfaces[0].id.clone();
    let mud = project.surfaces[1].id.clone();
    let shoot = command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "create_input_action", "name": "Mirar", "key": "G"})),
    )
    .unwrap()[0]
        .created[0]
        .clone();
    // L11: update_surface took only the ID ("Superfície Gelo escorregadio não existe no
    // projeto"); now the name, in any case and with spaces around it.
    command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "update_surface", "surface": " gelo ESCORREGADIO ", "friction": 0.05},
            {"op": "update_entity", "entity": "Degrau",
             "patch": {"physics3d": {"surface": "Gelo escorregadio"}}},
            {"op": "update_entity", "entity": "Herói",
             "patch": {"character3d": {"body": {"surface": "lama"},
                                        "sprint_action": "mirar",
                                        "actions": {"jump": "Disparar"}}}},
            {"op": "set_attribute", "entity": "Porta", "name": "Alvo",
             "value": {"Object": "herói"}},
            {"op": "set_attribute", "entity": "Porta", "name": "Piso",
             "value": {"Surface": "Lama"}},
            {"op": "update_entity", "entity": "Vida",
             "patch": {"ui": {"binding_object": "Herói", "binding_attribute": "Vida"},
                       "attributes": {"Dono": {"Object": "Porta"}, "Chão": {"Surface": "lama"}}}},
            {"op": "update_entity", "entity": "Câmera",
             "patch": {"camera_rig": {"target": "Herói", "hidden": ["Cabeça"],
                                      "shoulder_action": "Disparar"}}},
            {"op": "set_clip", "entity": "Herói", "name": "Aceno", "duration": 1,
             "tracks": [{"target": "cabeça", "keyframes": [{"time": 0},
                                                            {"time": 1, "scale": [2, 2, 2]}]}]},
        ])),
    )
    .unwrap();
    let hero = named(&project, &scene, "Herói").id.clone();
    let head = named(&project, &scene, "Cabeça").id.clone();
    let door = named(&project, &scene, "Porta").id.clone();
    let disparar = oxy_core::input_actions::find(&project, "Disparar").unwrap();
    assert_eq!(project.surfaces[0].friction, 0.05);
    let step = named(&project, &scene, "Degrau");
    assert_eq!(step.physics3d.as_ref().unwrap().surface, Some(ice.clone()));
    let body = named(&project, &scene, "Herói")
        .character3d
        .as_ref()
        .unwrap();
    assert_eq!(body.body.surface, Some(mud.clone()));
    assert_eq!(
        (&body.sprint_action, &body.actions.jump),
        (&shoot, &disparar)
    );
    let porta = named(&project, &scene, "Porta");
    assert_eq!(porta.attributes["Alvo"], Value::Object(Some(hero.clone())));
    assert_eq!(porta.attributes["Piso"], Value::Surface(Some(mud.clone())));
    let bar = named(&project, &scene, "Vida");
    assert_eq!(bar.ui.as_ref().unwrap().binding_object, Some(hero.clone()));
    assert_eq!(bar.attributes["Dono"], Value::Object(Some(door.clone())));
    assert_eq!(bar.attributes["Chão"], Value::Surface(Some(mud.clone())));
    let rig = named(&project, &scene, "Câmera")
        .camera_rig
        .as_ref()
        .unwrap();
    assert_eq!(
        (&rig.target, &rig.hidden, &rig.shoulder_action),
        (&Some(hero.clone()), &vec![head.clone()], &disparar)
    );
    let clip = &named(&project, &scene, "Herói").clips[0];
    assert_eq!(clip.tracks[0].target, head);

    // An action no action has stays as given, as node parameters keep it.
    command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "update_entity", "entity": "Herói",
                      "patch": {"character3d": {"crouch_action": "agachar_custom"}}})),
    )
    .unwrap();
    assert_eq!(
        named(&project, &scene, "Herói")
            .character3d
            .as_ref()
            .unwrap()
            .crouch_action,
        "agachar_custom"
    );

    // Refusals say what was asked, by name; a name two share is refused.
    command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_surface", "preset": "ice"},
            {"op": "create_surface", "preset": "ice"},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Porta"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Sphere"},
             "name": "Cabeça", "parent": "Herói"},
        ])),
    )
    .unwrap();
    for (value, expected) in [
        (
            json!({"op": "update_surface", "surface": "Gelo escorregado", "friction": 0.1}),
            "surface: a superfície \"Gelo escorregado\" não existe no projeto; aceita o nome ou o \
             ID de uma superfície. Superfícies: Gelo escorregadio, Gelo, Lama",
        ),
        (
            json!({"op": "delete_surface", "surface": "gelo"}),
            "surface: há 2 superfícies chamadas \"gelo\"; passe o ID que o oxy_project lista",
        ),
        (
            json!({"op": "update_entity", "entity": "Degrau",
                   "patch": {"physics3d": {"surface": "Areia"}}}),
            "physics3d.surface: a superfície \"Areia\" não existe no projeto; aceita o nome ou o \
             ID de uma superfície",
        ),
        (
            json!({"op": "set_attribute", "entity": "Vida", "name": "Piso",
                   "value": {"Surface": "Gelo2"}}),
            "O atributo Piso: a superfície \"Gelo2\" não existe no projeto; aceita o nome ou o ID \
             de uma superfície",
        ),
        (
            json!({"op": "set_attribute", "entity": "Vida", "name": "Alvo",
                   "value": {"Object": "Fantasma"}}),
            "O atributo Alvo: \"Fantasma\" não é o ID nem o nome de um objeto da cena Cena 3D",
        ),
        (
            json!({"op": "set_attribute", "entity": "Vida", "name": "Alvo",
                   "value": {"Object": "porta"}}),
            "O atributo Alvo: há 2 objetos chamados \"porta\" na cena Cena 3D; use o ID",
        ),
        (
            json!({"op": "update_entity", "entity": "Vida",
                   "patch": {"ui": {"binding_object": "Fantasma"}}}),
            "ui.binding_object: \"Fantasma\" não é o ID nem o nome de um objeto",
        ),
        (
            json!({"op": "update_entity", "entity": "Vida",
                   "patch": {"attributes": {"Dono": {"Object": "Porta"}}}}),
            "attributes.Dono: há 2 objetos chamados \"Porta\"",
        ),
        (
            json!({"op": "update_entity", "entity": "Câmera",
                   "patch": {"camera_rig": {"hidden": ["Fantasma"]}}}),
            "camera_rig.hidden: \"Fantasma\" não é o ID nem o nome",
        ),
        (
            json!({"op": "set_clip", "entity": "Herói", "name": "Outro", "duration": 1,
                   "tracks": [{"target": "Porta", "keyframes": [{"time": 0}]}]}),
            "Uma trilha anima o próprio objeto (\"self\") ou uma peça dentro de Herói; Porta não é",
        ),
        (
            json!({"op": "set_clip", "entity": "Herói", "name": "Outro", "duration": 1,
                   "tracks": [{"target": "cabeça", "keyframes": [{"time": 0}]}]}),
            "2 peças de Herói se chamam cabeça; use o ID de uma delas",
        ),
    ] {
        refused(&mut project, &scene, value, expected);
    }
    // An exact ID still wins over a name.
    let first = project.surfaces[2].id.clone();
    command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "delete_surface", "surface": first})),
    )
    .unwrap();
    // One left by that name: by name again.
    command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "delete_surface", "surface": "Gelo"})),
    )
    .unwrap();
    assert_eq!(project.surfaces.len(), 2);
    validate_project(&project).unwrap();
}

/// A transform's rotation in degrees and scale, rounded to a thousandth.
fn turned(e: &Entity) -> ([f32; 3], [f32; 3]) {
    let round = |v: f32| (v * 1000.).round() / 1000. + 0.;
    (
        e.transform.rotation.map(|r| round(r.to_degrees())),
        e.transform.scale.map(round),
    )
}

/// The batch of the L33 test: save a model, place it as it is and placed turned and scaled,
/// edit the turned copy, replace the model from it, and place it again.
fn place_edit_replace(
    project: &mut Project,
    scene: &str,
    apply: &mut dyn FnMut(&mut Project, &str, &[Command]) -> Json,
) {
    let saved = apply(
        project,
        scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Cadeira",
             "position": [4.0, 0.0, 0.0]},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Assento",
             "parent": "$0", "position": [0.0, 0.5, 0.0]},
            {"op": "set_transform", "entity": "$0", "rotation": [0.0, 0.0, 10.0],
             "scale": [1.5, 1.5, 1.5]},
            // The root's own animation, which placing turned turns and replacing turns back.
            {"op": "set_clip", "entity": "$0", "name": "Ir", "duration": 1,
             "tracks": [{"keyframes": [{"time": 0},
                                       {"time": 1, "position": [1.0, 0.0, 0.0]}]}]},
            {"op": "save_model", "entity": "$0", "name": "Cadeira"},
            {"op": "place_model", "model": "Cadeira", "name": "Antes"},
            {"op": "place_model", "model": "Cadeira", "name": "Cadeira 1",
             "position": [2.0, 0.0, 0.0], "rotation": [0.0, 90.0, 0.0],
             "scale": [2.0, 2.0, 2.0]},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Encosto",
             "parent": "$6", "position": [0.0, 1.0, -0.5]},
        ])),
    );
    assert!(saved.get("notes").is_none(), "{saved}");
    let model_root_keys = |project: &Project| -> Vec<oxy_core::animation::Keyframe> {
        let model = project.model_named("Cadeira").unwrap();
        let root = model
            .model
            .as_ref()
            .unwrap()
            .iter()
            .find(|e| e.parent.is_none())
            .unwrap();
        root.clips[0].tracks[0].keyframes.clone()
    };
    let stored = model_root_keys(project);
    // The turned copy's path turned with it.
    let turned_keys = &named(project, scene, "Cadeira 1").clips[0].tracks[0].keyframes;
    assert_ne!(
        turned_keys[1].transform.rotation,
        stored[1].transform.rotation
    );
    let before = named(project, scene, "Antes");
    assert_eq!(turned(before), ([0., 0., 10.], [1.5, 1.5, 1.5]));
    let placed = named(project, scene, "Cadeira 1");
    assert_eq!(placed.transform.position, [2., 0., 0.]);
    assert_eq!(turned(placed), ([0., 90., 0.], [2., 2., 2.]));
    let back = named(project, scene, "Encosto").transform.clone();
    let replaced = apply(
        project,
        scene,
        &batch(json!([
            {"op": "save_model", "entity": "Cadeira 1", "replace": "Cadeira"},
            {"op": "place_model", "model": "Cadeira", "name": "Depois"},
        ])),
    );
    assert_eq!(
        replaced["notes"]["0"],
        json!([
            "A raiz do modelo continua com o nome \"Cadeira\", a rotação [0°, 0°, 10°] e a \
             escala [1.5, 1.5, 1.5] da raiz anterior"
        ])
    );
    // Placed again without rotation or scale: as a placement before the update, with the
    // piece the turned copy gained, under the root as it was there.
    let after = named(project, scene, "Depois");
    assert_eq!(turned(after), turned(named(project, scene, "Antes")));
    let pieces: Vec<&Entity> = project
        .scene(scene)
        .unwrap()
        .entities
        .iter()
        .filter(|e| e.parent.as_deref() == Some(after.id.as_str()))
        .collect();
    let mut names: Vec<&str> = pieces.iter().map(|e| e.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Assento", "Encosto"]);
    let copy = pieces.iter().find(|e| e.name == "Encosto").unwrap();
    assert_eq!(copy.transform, back);
    // The model's root kept its name: a placement without name is "Cadeira", not "Cadeira 1".
    let model = project.model_named("Cadeira").unwrap();
    let root = model
        .model
        .as_ref()
        .unwrap()
        .iter()
        .find(|e| e.parent.is_none())
        .unwrap();
    assert_eq!(root.name, "Cadeira");
    assert_eq!(turned(root), ([0., 0., 10.], [1.5, 1.5, 1.5]));
    assert_eq!(root.transform.position, [0.; 3]);
    // The root's animation came back with its rotation and scale: as saved first, and a
    // placement goes the path one before the update went.
    let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
    let keys = model_root_keys(project);
    assert_eq!(keys.len(), stored.len());
    for (key, first) in keys.iter().zip(&stored) {
        for (a, b) in [
            (key.transform.position, first.transform.position),
            (key.transform.rotation, first.transform.rotation),
            (key.transform.scale, first.transform.scale),
        ] {
            assert!(near(a, b), "{keys:?} != {stored:?}");
        }
    }
    let path = |e: &Entity| -> Vec<Transform> {
        e.clips[0].tracks[0]
            .keyframes
            .iter()
            .map(|key| {
                let mut transform = key.transform.clone();
                for (axis, rest) in transform.position.iter_mut().zip(e.transform.position) {
                    *axis -= rest;
                }
                transform
            })
            .collect()
    };
    let (now, then) = (path(after), path(named(project, scene, "Antes")));
    for (a, b) in now.iter().zip(&then) {
        assert!(
            near(a.position, b.position) && near(a.rotation, b.rotation) && near(a.scale, b.scale),
            "{now:?} != {then:?}"
        );
    }
    // The copy it came from stays as it was.
    let placed = named(project, scene, "Cadeira 1");
    assert_eq!(turned(placed), ([0., 90., 0.], [2., 2., 2.]));
}

#[test]
fn a_model_placed_turned_and_scaled_and_replaced_from_that_copy_keeps_its_root() {
    // On the path without the editor (files) and the editor's own, which keeps the images.
    let (mut project, scene) = project();
    place_edit_replace(&mut project, &scene, &mut |project, scene, commands| {
        command::apply_and_report(project, scene, commands).unwrap()
    });
    let (mut project, scene) = self::project();
    let mut images = TextureCache::default();
    place_edit_replace(&mut project, &scene, &mut |project, scene, commands| {
        command::apply_and_report_live(project, &mut images, scene, commands, &Default::default())
            .unwrap()
    });
}

#[test]
fn place_model_checks_its_rotation_and_scale_and_turns_the_roots_animations() {
    let (mut project, scene) = project();
    command::apply(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Pá"},
            {"op": "set_clip", "entity": "$0", "name": "Ir", "duration": 1,
             "tracks": [{"keyframes": [{"time": 0}, {"time": 1, "position": [1.0, 0.0, 0.0]}]}]},
            {"op": "save_model", "entity": "$0", "name": "Pá"},
        ])),
    )
    .unwrap();
    for (value, expected) in [
        (
            json!({"op": "place_model", "model": "Pá", "scale": [1.0, 0.0, 1.0]}),
            "Escala não pode ser zero",
        ),
        (
            json!({"op": "place_model", "model": "Pá", "rotation": [0.0, 1e40, 0.0]}),
            "Rotação precisa de números finitos",
        ),
        (
            json!({"op": "place_model", "model": "Pá", "rotation": [0.0, 90.0]}),
            "não reconhecido",
        ),
    ] {
        let before = project.clone();
        let error = command::parse(&value)
            .map_err(|error| error.to_string())
            .and_then(|commands| {
                command::apply(&mut project, &scene, &commands).map_err(|e| e.to_string())
            })
            .unwrap_err();
        assert!(error.contains(expected), "{value}: {error}");
        assert_eq!(project, before);
    }
    command::apply(
        &mut project,
        &scene,
        &batch(json!({"op": "place_model", "model": "Pá", "name": "Girada",
                      "position": [0.0, 0.0, 5.0], "rotation": [0.0, 90.0, 0.0]})),
    )
    .unwrap();
    // The path of its animation turns with it: it goes towards -Z from where it stands.
    let placed = named(&project, &scene, "Girada");
    let end = placed.clips[0].tracks[0].keyframes[1].transform.position;
    let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
    assert!(near(end, [0., 0., 4.]), "{end:?}");
}

#[test]
fn replacing_a_model_of_several_roots_names_its_root_after_the_model() {
    let (mut project, scene) = project();
    // A model saved before models had one root: two roots, which placements put in a group.
    let mut pieces = vec![
        Entity::new("Pedra A", Some(Primitive::Cube)),
        Entity::new("Pedra B", Some(Primitive::Cube)),
    ];
    pieces[1].transform.rotation = [0., 1., 0.];
    let model = new_id();
    project.assets.push(Asset {
        id: model.clone(),
        name: "Pedras".into(),
        path: String::new(),
        kind: AssetKind::Model,
        model: Some(pieces),
    });
    let report = command::apply_and_report(
        &mut project,
        &scene,
        &batch(json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Monte",
             "position": [1.0, 0.0, 0.0]},
            {"op": "set_transform", "entity": "$0", "rotation": [0.0, 45.0, 0.0],
             "scale": [3.0, 3.0, 3.0]},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "parent": "$0"},
            {"op": "save_model", "entity": "$0", "replace": "Pedras"},
        ])),
    )
    .unwrap();
    assert_eq!(
        report["notes"]["3"],
        json!([
            "O modelo tinha 2 objetos na raiz, que as colocações punham num grupo: a raiz nova \
             se chama \"Pedras\", como o modelo, sem rotação e com escala 1"
        ])
    );
    let root = project.asset(&model).unwrap().model.as_ref().unwrap()[0].clone();
    assert_eq!(root.name, "Pedras");
    assert_eq!(turned(&root), ([0.; 3], [1.; 3]));
}
