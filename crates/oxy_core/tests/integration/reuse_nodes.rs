//! The node graph in what is copied between levels: the references of the nodes, the copies'
//! nodes reached in the same batch, the clips and movement profiles nodes name. It goes with the
//! graph.
use oxy_core::{
    character::MovementProfile,
    command::{self, Applied, Command},
    document::*,
    editing, graph,
};
use serde_json::{Value as Json, json};

fn project(kind: SceneKind) -> (Project, Id) {
    let project = editing::blank_project("Reuso", kind).unwrap();
    let scene = project.start_scene.clone();
    (project, scene)
}

fn batch(value: Json) -> Vec<Command> {
    command::parse(&value).unwrap()
}

fn apply(project: &mut Project, scene: &str, value: Json) -> Vec<Applied> {
    command::apply(project, scene, &batch(value)).unwrap()
}

fn refused(project: &mut Project, scene: &str, value: Json) -> String {
    let before = project.clone();
    let error = command::apply(project, scene, &batch(value)).unwrap_err();
    assert_eq!(*project, before, "a refused batch changes nothing");
    error.message
}

fn entity<'a>(project: &'a Project, scene: &str, id: &str) -> &'a Entity {
    project.scene(scene).unwrap().entity(id).unwrap()
}

#[test]
fn copies_to_another_level_warn_about_logic_that_opens_the_level_they_left() {
    let (mut project, first) = project(SceneKind::ThreeD);
    let report = command::apply_and_report(
        &mut project,
        &first,
        &batch(json!([
            {"op": "create_scene", "name": "Fase 2", "kind": "3d"},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Controle da fase"},
            {"op": "add_node", "entity": "$1", "operation": "action.scene",
             "params": {"scene": first}},
            // Another level is a choice, not a leftover.
            {"op": "add_node", "entity": "$1", "operation": "action.scene",
             "params": {"scene": "$0"}},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Filho", "parent": "$1"},
            {"op": "add_node", "entity": "$4", "operation": "action.scene",
             "params": {"scene": first}},
            {"op": "copy_entities", "ids": ["$1"], "to_scene": "$0"},
            // Into the same level, the scene it opens is its own.
            {"op": "copy_entities", "ids": ["$1"], "to_scene": first},
        ])),
    )
    .unwrap();
    let second = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let copy = report["created"]["6"][0]["id"].as_str().unwrap().to_owned();
    let warnings = report["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let warning = warnings[0].as_str().unwrap();
    let node = &entity(&project, &second, &copy).graph.nodes[0];
    assert_eq!(
        node.text("scene"),
        first,
        "the copy still opens the old level"
    );
    // A piece inside the copy comes with its ID, which the answer does not give.
    let child = project
        .scene(&second)
        .unwrap()
        .entities
        .iter()
        .find(|e| e.parent.as_deref() == Some(copy.as_str()))
        .unwrap();
    assert!(
        warning.starts_with("Comando 6 (copy_entities, o 7º do lote): estes nós copiados")
            && warning.contains("ainda nomeiam Cena 3D, a cena de onde vieram")
            && warning.contains(&format!("{{\"Text\": \"{second}\"}}"))
            && warning.contains(&format!(
                "Controle da fase ({copy}) → nó action.scene ({})",
                node.id
            ))
            && warning.contains(&format!(
                "Filho ({}) → nó action.scene ({})",
                child.id, child.graph.nodes[0].id
            )),
        "{warning}"
    );
    assert_eq!(warning.matches("nó action.scene").count(), 2, "{warning}");
}

/// The logic of `id`'s object: each node's operation, message and position, in order.
fn logic(project: &Project, scene: &str, id: &str) -> Vec<(String, String, [f32; 2])> {
    entity(project, scene, id)
        .graph
        .nodes
        .iter()
        .map(|n| {
            (
                n.operation.clone(),
                n.text("message").to_owned(),
                n.position,
            )
        })
        .collect()
}

#[test]
fn copies_are_reached_in_the_same_batch_by_their_original() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    // A group with a child and logic, duplicated three times; the second copy's node and child,
    // and the third copy itself, are edited by their originals in the same batch.
    let applied = apply(
        &mut project,
        &scene,
        json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Marco"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Base",
             "parent": "$0"},
            {"op": "add_node", "entity": "$0", "operation": "event.scene_start"},
            {"op": "add_node", "entity": "$0", "operation": "debug.message",
             "params": {"message": "Original"}},
            {"op": "connect", "entity": "$0", "from_node": "$2", "from_port": "exec",
             "to_node": "$3", "to_port": "exec"},
            {"op": "duplicate_entities", "ids": ["$0"], "offset": [5.0, 0.0, 0.0], "count": 3},
            {"op": "set_node_params", "entity": "$5.1", "node": "$5.1@$3",
             "params": {"message": "Segunda"}},
            {"op": "rename_entity", "entity": "$5.1@$1", "name": "Base da segunda"},
            {"op": "set_attribute", "entity": "$5.2@$0", "name": "ordem",
             "value": {"Number": 3}},
            {"op": "set_attribute", "entity": "$0", "name": "rótulo", "value": {"Text": "$$5@x"}},
        ]),
    );
    let original = applied[0].created[0].clone();
    let copies = applied[5].created.clone();
    assert_eq!(copies.len(), 3);
    let messages: Vec<String> = [&original, &copies[0], &copies[1], &copies[2]]
        .iter()
        .map(|id| logic(&project, &scene, id)[1].1.clone())
        .collect();
    assert_eq!(messages, ["Original", "Original", "Segunda", "Original"]);
    // The copies took the logic laid out, as the original is.
    let laid_out: Vec<[f32; 2]> = logic(&project, &scene, &original)
        .iter()
        .map(|n| n.2)
        .collect();
    assert_eq!(laid_out[0], [0., 0.]);
    for copy in &copies {
        let positions: Vec<[f32; 2]> = logic(&project, &scene, copy).iter().map(|n| n.2).collect();
        assert_eq!(positions, laid_out);
    }
    let child_of = |project: &Project, root: &str| {
        project
            .scene(&scene)
            .unwrap()
            .entities
            .iter()
            .find(|e| e.parent.as_deref() == Some(root))
            .unwrap()
            .name
            .clone()
    };
    assert_eq!(child_of(&project, &copies[1]), "Base da segunda");
    assert_eq!(child_of(&project, &copies[0]), "Base");
    assert_eq!(
        entity(&project, &scene, &copies[2]).attributes["ordem"],
        Value::Number(3.)
    );
    assert!(
        !entity(&project, &scene, &copies[1])
            .attributes
            .contains_key("ordem")
    );
    assert_eq!(
        entity(&project, &scene, &original).attributes["rótulo"],
        Value::Text("$5@x".into()),
        "\"$$\" still escapes"
    );

    // Originals by their own IDs, from a batch before; copies to another scene and copies of
    // the scene itself.
    let child = applied[1].created[0].clone();
    let message = applied[3].created[0].clone();
    let copy_of = |command: &str, id: &str| format!("${command}@{id}");
    let applied = apply(
        &mut project,
        &scene,
        json!([
            {"op": "create_scene", "name": "Fase 2", "kind": "3d"},
            {"op": "copy_entities", "ids": [original], "to_scene": "$0"},
            {"op": "set_node_params", "scene": "$0", "entity": copy_of("1", &original),
             "node": copy_of("1", &message), "params": {"message": "Na fase 2"}},
            {"op": "rename_entity", "scene": "$0", "entity": copy_of("1", &child),
             "name": "Base da fase 2"},
            {"op": "duplicate_scene", "scene": scene},
            {"op": "set_node_params", "scene": "$4", "entity": copy_of("4", &original),
             "node": copy_of("4", &message), "params": {"message": "Na cópia da cena"}},
        ]),
    );
    let (second, copied) = (applied[0].created[0].clone(), applied[1].created[0].clone());
    assert_eq!(logic(&project, &second, &copied)[1].1, "Na fase 2");
    assert!(
        project
            .scene(&second)
            .unwrap()
            .entities
            .iter()
            .any(|e| e.name == "Base da fase 2" && e.parent.as_ref() == Some(&copied))
    );
    let third = applied[4].created[0].clone();
    let in_copy = project
        .scene(&third)
        .unwrap()
        .entities
        .iter()
        .find(|e| e.name == "Marco")
        .unwrap();
    assert_eq!(in_copy.graph.nodes[1].text("message"), "Na cópia da cena");
    assert_eq!(logic(&project, &scene, &original)[1].1, "Original");

    // place_model: the originals are the model's own pieces and nodes.
    let model = apply(
        &mut project,
        &scene,
        json!({"op": "save_model", "entity": original, "name": "Marco"}),
    )[0]
    .created[0]
        .clone();
    let pieces = project.asset(&model).unwrap().model.clone().unwrap();
    let root = pieces.iter().find(|e| e.parent.is_none()).unwrap();
    let model_message = root.graph.nodes[1].id.clone();
    let model_child = pieces
        .iter()
        .find(|e| e.parent.is_some())
        .unwrap()
        .id
        .clone();
    let applied = apply(
        &mut project,
        &scene,
        json!([
            {"op": "place_model", "model": model, "position": [0.0, 0.0, 20.0]},
            {"op": "place_model", "model": model, "position": [0.0, 0.0, 30.0]},
            {"op": "set_node_params", "entity": "$1", "node": copy_of("1.1", &model_message),
             "params": {"message": "Colocado"}},
            {"op": "rename_entity", "entity": copy_of("1", &model_child),
             "name": "Base colocada"},
        ]),
    );
    let (first_placed, placed) = (&applied[0].created, &applied[1].created);
    assert_eq!(logic(&project, &scene, &placed[0])[1].1, "Colocado");
    assert_eq!(logic(&project, &scene, &first_placed[0])[1].1, "Original");
    assert_eq!(entity(&project, &scene, &placed[1]).name, "Base colocada");

    // Reads never reach inside a model, but save_model maps what it saved: in the batch that
    // saves it, "$P@$S@<id>" is the placed copy of the scene's own piece or node.
    let applied = apply(
        &mut project,
        &scene,
        json!([
            {"op": "save_model", "entity": original, "name": "Marco salvo"},
            {"op": "place_model", "model": "$0", "position": [0.0, 0.0, 40.0]},
            {"op": "set_node_params", "entity": "$1", "node": format!("$1@$0@{message}"),
             "params": {"message": "Salvo e colocado"}},
            {"op": "rename_entity", "entity": format!("$1@$0@{child}"), "name": "Base salva"},
        ]),
    );
    let saved = project
        .asset(&applied[0].created[0])
        .unwrap()
        .model
        .as_ref()
        .unwrap();
    assert!(saved.iter().all(|piece| piece.name != "Base salva"));
    let placed = &applied[1].created;
    assert_eq!(logic(&project, &scene, &placed[0])[1].1, "Salvo e colocado");
    assert_eq!(entity(&project, &scene, &placed[1]).name, "Base salva");
    assert_eq!(logic(&project, &scene, &original)[1].1, "Original");

    // Two objects duplicated twice: the copies come round after round, each root in order
    // ([A1, B1, A2, B2]), and each round reaches what it copied of both.
    let applied = apply(
        &mut project,
        &scene,
        json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Poste"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
             "name": "Lâmpada", "parent": "$0"},
            {"op": "duplicate_entities", "ids": [original, "$0"], "count": 2},
            {"op": "rename_entity", "entity": "$2.1@$1", "name": "Lâmpada da primeira"},
            {"op": "set_node_params", "entity": "$2.2", "node": copy_of("2.2", &message),
             "params": {"message": "Segunda rodada"}},
        ]),
    );
    let rounds = &applied[2].created;
    assert_eq!(rounds.len(), 4);
    let names: Vec<&str> = rounds
        .iter()
        .map(|id| entity(&project, &scene, id).name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Marco (cópia 1)",
            "Poste (cópia 1)",
            "Marco (cópia 2)",
            "Poste (cópia 2)"
        ]
    );
    assert_eq!(child_of(&project, &rounds[1]), "Lâmpada da primeira");
    assert_eq!(child_of(&project, &rounds[3]), "Lâmpada");
    assert_eq!(logic(&project, &scene, &rounds[2])[1].1, "Segunda rodada");
    assert_eq!(logic(&project, &scene, &rounds[0])[1].1, "Original");

    // An original the command did not copy, or a command that copies nothing, is refused,
    // saying why, and nothing changes.
    let other = apply(
        &mut project,
        &scene,
        json!({"op": "create_entity", "kind": {"type": "group"}, "name": "Outro"}),
    )[0]
    .created[0]
        .clone();
    for (commands, expected) in [
        (
            json!([{"op": "duplicate_entities", "ids": [original]},
                   {"op": "rename_entity", "entity": copy_of("0", &other), "name": "X"}]),
            format!(
                "\"$0@{other}\": o objeto Outro ({other}) não está entre o que o comando 0 \
                 (duplicate_entities, o 1º do lote) copiou"
            ),
        ),
        (
            json!([{"op": "duplicate_entities", "ids": [original]},
                   {"op": "rename_entity", "entity": "$0@fantasma", "name": "X"}]),
            "fantasma (nenhum objeto, nó ou animação do projeto tem esse ID)".to_owned(),
        ),
        (
            json!([{"op": "duplicate_entities", "ids": [original]},
                   {"op": "rename_entity", "entity": copy_of("0.1", &original), "name": "X"}]),
            "o comando 0 (duplicate_entities, o 1º do lote) criou só 1 ID, \"$0.0\"".to_owned(),
        ),
        (
            json!([{"op": "duplicate_entities", "ids": [original, other], "count": 2},
                   {"op": "rename_entity", "entity": copy_of("0.4", &original), "name": "X"}]),
            "criou 4 IDs, de \"$0.0\" a \"$0.3\"".to_owned(),
        ),
        (
            json!([{"op": "create_entity", "kind": {"type": "group"}},
                   {"op": "rename_entity", "entity": copy_of("0", &original), "name": "X"}]),
            "não copia objetos".to_owned(),
        ),
        (
            json!([{"op": "duplicate_entities", "ids": [original]},
                   {"op": "rename_entity", "entity": "$0@$1", "name": "X"}]),
            "\"$1\" não se refere a um ID criado antes no lote".to_owned(),
        ),
    ] {
        let error = refused(&mut project, &scene, commands);
        assert!(error.contains(&expected), "{error}");
    }
}

#[test]
fn a_clip_a_node_plays_is_not_deleted() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let applied = apply(
        &mut project,
        &scene,
        json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Elevador"},
            {"op": "set_clip", "entity": "$0", "name": "Subir", "duration": 2.0,
             "tracks": [{"keyframes": [{"time": 0.0}]}]},
            {"op": "add_node", "entity": "$0", "operation": "action.animation",
             "params": {"clip": {"Text": "$1"}}},
        ]),
    );
    let (lift, play) = (applied[0].created[0].clone(), applied[2].created[0].clone());
    let error = refused(
        &mut project,
        &scene,
        json!({"op": "delete_clip", "entity": lift, "clip": applied[1].created[0]}),
    );
    assert!(
        error.contains("Reproduzir animação") && error.contains(&play),
        "{error}"
    );
    apply(
        &mut project,
        &scene,
        json!([
            {"op": "remove_node", "entity": lift, "node": play},
            {"op": "delete_clip", "entity": lift, "clip": "Subir"},
        ]),
    );
    assert!(entity(&project, &scene, &lift).clips.is_empty());
}

#[test]
fn what_nodes_name_goes_along_with_copies_and_models() {
    let (mut project, first) = project(SceneKind::ThreeD);
    let applied = apply(
        &mut project,
        &first,
        json!([
            {"op": "create_scene", "name": "Fase 2", "kind": "3d"},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Seção"},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Alavanca", "parent": "$1"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Bloco",
             "parent": "$1"},
            {"op": "add_node", "entity": "$2", "operation": "action.remove",
             "params": {"target": {"Object": "$3"}}},
        ]),
    );
    let id = |command: usize| applied[command].created[0].clone();
    let (second, section, lever) = (id(0), id(1), id(2));
    let error = refused(
        &mut project,
        &first,
        json!({"op": "copy_entities", "ids": [lever], "to_scene": second}),
    );
    assert!(
        error.contains("fora da cópia") && error.contains("nó action.remove (target)"),
        "{error}"
    );
    let copied = apply(
        &mut project,
        &first,
        json!([
            {"op": "copy_entities", "ids": [section], "to_scene": second},
            {"op": "save_model", "entity": section, "name": "Seção"},
            {"op": "place_model", "scene": second, "model": "$1"},
        ]),
    );
    let level = project.scene(&second).unwrap();
    for root in [&copied[0].created[0], &copied[2].created[0]] {
        let piece = |name: &str| {
            level
                .entities
                .iter()
                .find(|e| e.name == name && e.parent.as_ref() == Some(root))
                .unwrap()
        };
        assert_eq!(
            piece("Alavanca").graph.nodes[0].params["target"].object(),
            Some(piece("Bloco").id.as_str())
        );
    }
}

#[test]
fn the_profile_node_takes_the_names_commands_take() {
    assert_eq!(
        graph::choices("character.profile", "profile").unwrap(),
        MovementProfile::ALL.map(|profile| (profile.id(), profile.label()))
    );
    // Ágil com embalo was called Parkour: nodes of older projects keep its ID.
    graph::check_choices(
        "character.profile",
        [(&"profile".to_owned(), &Value::Text("parkour".into()))],
    )
    .unwrap();
}
