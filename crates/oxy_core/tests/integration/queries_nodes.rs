//! The node graph as agents read it: an object's logic summarized, the nodes that name an object
//! and the catalog of nodes. It goes with the graph.
use oxy_core::{
    command::{self, Applied},
    document::*,
    editing, graph,
    query::{self, EntityQuery},
};
use serde_json::{Value as Json, json};
use std::collections::HashSet;

fn project(kind: SceneKind) -> (Project, Id) {
    let project = editing::blank_project("Consultas", kind).unwrap();
    let scene = project.start_scene.clone();
    (project, scene)
}

fn apply(project: &mut Project, scene: &str, commands: Json) -> Vec<Applied> {
    command::apply(project, scene, &command::parse(&commands).unwrap()).unwrap()
}

/// An object with logic: an input starts two equal messages, then sets an attribute from a
/// number node.
fn scripted() -> (Project, Id, Id, Vec<Applied>) {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let applied = apply(
        &mut project,
        &scene,
        json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Caixa",
             "position": [0.0, 1.0, 0.0]},
            {"op": "add_node", "entity": "$0", "operation": "event.input",
             "params": {"action": {"Text": "reiniciar"}}},
            {"op": "add_node", "entity": "$0", "operation": "debug.message",
             "params": {"message": {"Text": "oi"}}},
            {"op": "add_node", "entity": "$0", "operation": "debug.message",
             "params": {"message": {"Text": "oi"}}},
            {"op": "add_node", "entity": "$0", "operation": "value.number",
             "params": {"value": {"Number": 5.0}}},
            {"op": "add_node", "entity": "$0", "operation": "attribute.set",
             "params": {"attribute": {"Text": "Pontos"}}},
            {"op": "connect", "entity": "$0", "from_node": "$1", "from_port": "exec",
             "to_node": "$2", "to_port": "exec"},
            {"op": "connect", "entity": "$0", "from_node": "$2", "from_port": "exec",
             "to_node": "$3", "to_port": "exec"},
            {"op": "connect", "entity": "$0", "from_node": "$3", "from_port": "exec",
             "to_node": "$5", "to_port": "exec"},
            {"op": "connect", "entity": "$0", "from_node": "$4", "from_port": "value",
             "to_node": "$5", "to_port": "value"},
            {"op": "set_attribute", "entity": "$0", "name": "Pontos", "value": {"Number": 0.0}},
        ]),
    );
    let id = applied[0].created[0].clone();
    (project, scene, id, applied)
}

#[test]
fn entities_summarize_logic_as_labelled_edges() {
    let (project, scene, id, applied) = scripted();
    let view = query::entity(&project, &scene, &id).unwrap();
    let summary = &view["graph"];
    assert_eq!(
        summary["edges"],
        json!([
            "event.input(reiniciar).exec -> debug.message(oi)#1.exec",
            "debug.message(oi)#1.exec -> debug.message(oi)#2.exec",
            "debug.message(oi)#2.exec -> attribute.set(Pontos).exec",
            "value.number(5).value -> attribute.set(Pontos).value",
        ])
    );
    let nodes = &summary["nodes"];
    assert_eq!(nodes.as_object().unwrap().len(), 5);
    assert_eq!(
        nodes["event.input(reiniciar)"],
        json!({"id": applied[1].created[0], "params": {"action": {"Text": "reiniciar"}}}),
        "only the parameters that differ from the defaults"
    );
    assert_eq!(
        nodes["debug.message(oi)#2"]["id"],
        applied[3].created[0].as_str()
    );
    assert_eq!(
        nodes["attribute.set(Pontos)"]["params"],
        json!({"attribute": {"Text": "Pontos"}})
    );
    assert_eq!(
        nodes["value.number(5)"]["params"],
        json!({"value": {"Number": 5.0}})
    );
    // Asked in full, the graph is the stored one.
    let full = query::entities(
        &project,
        &scene,
        &EntityQuery::parse(&json!({"id": id, "graph": "full"})).unwrap(),
    )
    .unwrap();
    let stored = &project.scene(&scene).unwrap().entity(&id).unwrap().graph;
    assert_eq!(full["graph"], serde_json::to_value(stored).unwrap());
    // Scenes and assets a node names show by name, long texts shortened.
    let mut named = graph::Graph::default();
    let mut change = graph::Node::new("action.scene", [0.; 2]);
    change
        .params
        .insert("scene".into(), Value::Text(scene.clone()));
    let mut long = graph::Node::new("debug.message", [0.; 2]);
    long.params.insert(
        "message".into(),
        Value::Text("Uma mensagem bem mais longa que o rótulo".into()),
    );
    named.nodes = vec![change, long];
    let labels = query::graph_summary(&project, project.scene(&scene).unwrap(), &named)["nodes"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(
        labels,
        [
            "action.scene(Cena 3D)",
            "debug.message(Uma mensagem bem mais l…)"
        ]
    );
}

#[test]
fn the_catalog_lists_the_nodes_brief_on_request_and_in_full_when_asked() {
    let registry = graph::registry();
    let brief = query::catalog_query(&json!({"nodes": true})).unwrap();
    let nodes = brief["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), registry.len());
    assert_eq!(brief["total"], registry.len());
    for node in nodes {
        assert_eq!(
            node.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["category", "description", "label", "operation"]
        );
    }
    let categories = brief["categories"].as_array().unwrap();
    assert!(categories.contains(&json!("Ações")) && categories.contains(&json!("Eventos")));
    for section in [
        "components",
        "shapes",
        "ui_elements",
        "presets",
        "value_format",
    ] {
        assert!(brief.get(section).is_some(), "{section}");
    }
    assert!(
        brief.to_string().len() * 2 < query::catalog().to_string().len(),
        "brief is far shorter"
    );
    // The interface elements, with the fields update_entity patches in an object's ui.
    let ui = &brief["ui_elements"];
    assert_eq!(ui["kinds"], json!(["Text", "Image", "Button", "Bar"]));
    let fields = ui["fields"].as_str().unwrap();
    assert!(
        fields.contains("text_align (Left, the default, Center or Right)")
            && fields.contains("text_size is the font size in pixels, 10 to 96")
            && fields.contains("null in a patch"),
        "{fields}"
    );
    // When data is read, which the descriptions of single nodes cannot say.
    let format = brief["value_format"].as_str().unwrap();
    assert!(
        format.contains("evaluated when the node that consumes them runs")
            && format.contains("fresh attribute.get")
            && format.contains("once per execution")
            && format.contains("stored as the ID; node parameters take IDs"),
        "{format}"
    );
    // The camera family, read brief, tells its nodes apart and gives their units.
    let cameras = query::catalog_query(&json!({"operations": ["camera."], "brief": true})).unwrap();
    let described: HashSet<&str> = cameras["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["description"].as_str().unwrap())
        .collect();
    assert_eq!(described.len(), cameras["total"].as_u64().unwrap() as usize);
    let read = cameras["nodes"][0]["description"].as_str().unwrap();
    assert!(read.contains("graus") && read.contains("−Z"), "{read}");

    let actions = query::catalog_query(&json!({"category": "ações"})).unwrap();
    let action_nodes = actions["nodes"].as_array().unwrap();
    assert!(!action_nodes.is_empty());
    assert!(
        action_nodes
            .iter()
            .all(|n| n["category"] == "Ações" && n["params"].is_array())
    );
    assert!(
        actions.get("components").is_none(),
        "only the nodes asked for"
    );

    let picked =
        query::catalog_query(&json!({"operations": ["event.input", "character."]})).unwrap();
    let operations: Vec<&str> = picked["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["operation"].as_str().unwrap())
        .collect();
    let characters = registry
        .iter()
        .filter(|op| op.id.starts_with("character."))
        .count();
    assert!(characters > 0);
    assert_eq!(operations.len(), characters + 1);
    assert!(operations.contains(&"event.input"));
    assert!(picked["nodes"][0]["inputs"].is_array(), "in full");
    let star = query::catalog_query(&json!({"operations": ["character.*"]})).unwrap();
    assert_eq!(star["total"], characters);
    let brief_picked =
        query::catalog_query(&json!({"operations": ["event.input"], "brief": true})).unwrap();
    assert!(brief_picked["nodes"][0].get("params").is_none());
    let window = query::catalog_query(&json!({"nodes": true, "limit": 3, "offset": 3})).unwrap();
    assert_eq!(window["nodes"][0]["operation"], registry[3].id);
    assert_eq!(window["next_offset"], 6);
    let everything = query::catalog_query(&json!({"brief": false})).unwrap();
    assert_eq!(everything["nodes"], query::catalog()["nodes"]);
    // Category and operations together: the operations of that category.
    let both = query::catalog_query(&json!({"category": "Eventos", "operations": ["event.input"]}))
        .unwrap();
    assert_eq!(both["total"], 1);
    assert_eq!(both["nodes"][0]["operation"], "event.input");

    for (args, expected) in [
        (
            json!({"category": "Mágica"}),
            "Categoria desconhecida: Mágica",
        ),
        (
            json!({"operations": ["voar"]}),
            "Operação desconhecida: voar",
        ),
        (
            json!({"operations": ["voo."]}),
            "Nenhuma operação começa com voo.",
        ),
        // An operation of another category is not unknown.
        (
            json!({"category": "Ações", "operations": ["event.input"]}),
            "event.input não é da categoria Ações, e sim de Eventos",
        ),
        (
            json!({"category": "ações", "operations": ["event."]}),
            "Nenhuma operação que começa com event. é da categoria Ações",
        ),
        (
            json!({"category": "Ações", "operations": ["voar"]}),
            "Operação desconhecida: voar",
        ),
        (json!({"operations": "event.input"}), "operations inválido"),
        (json!({"brief": "sim"}), "brief inválido"),
    ] {
        let error = query::catalog_query(&args).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

/// A level whose logic, attributes, interface, camera and animations name things: a menu scene,
/// an input action, a game variable, an animation, a panel, a first-person player and a door
/// whose animation moves its leaf.
fn named_level() -> (Project, Id, Vec<Applied>) {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let applied = apply(
        &mut project,
        &scene,
        json!([
            {"op": "create_scene", "name": "Menu", "kind": "3d"},
            {"op": "create_input_action", "name": "Reiniciar", "key": "R"},
            {"op": "create_variable", "name": "Recorde", "value": 0},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Resultado"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Disco"},
            {"op": "set_clip", "entity": "$4", "name": "Giro", "duration": 4.0, "tracks": [
                {"keyframes": [{"time": 0.0}, {"time": 1.0, "rotation": [0.0, 90.0, 0.0]}]}]},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Controle"},
            {"op": "add_node", "entity": "$6", "operation": "event.input",
             "params": {"action": "reiniciar"}},
            {"op": "add_node", "entity": "$6", "operation": "action.component",
             "params": {"component": "visible", "target": {"Object": "$3"}}},
            {"op": "add_node", "entity": "$6", "operation": "action.scene",
             "params": {"scene": "menu"}},
            {"op": "add_node", "entity": "$6", "operation": "action.animation",
             "params": {"clip": "$5", "target": {"Object": "$4"}}},
            {"op": "add_node", "entity": "$6", "operation": "variable.get",
             "params": {"variable": "Recorde"}},
            {"op": "add_node", "entity": "$6", "operation": "condition.branch"},
            {"op": "add_node", "entity": "$6", "operation": "value.bool"},
            {"op": "connect", "entity": "$6", "from_node": "$13", "from_port": "value",
             "to_node": "$12", "to_port": "condition"},
            {"op": "connect", "entity": "$6", "from_node": "$7", "from_port": "exec",
             "to_node": "$8", "to_port": "exec"},
            {"op": "set_attribute", "entity": "$4", "name": "Painel", "value": {"Object": "$3"}},
            {"op": "create_entity", "kind": {"type": "ui", "element": "Text"}, "name": "Placar"},
            {"op": "update_entity", "entity": "$17",
             "patch": {"ui": {"binding_object": "$3", "binding_attribute": "Pontos"}}},
            {"op": "create_entity", "kind": {"type": "preset", "preset": "first_person"}},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Porta"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Folha",
             "parent": "$20"},
            {"op": "set_clip", "entity": "$20", "name": "Abrir", "duration": 1.0, "tracks": [
                {"target": "$21", "keyframes": [{"time": 0.0},
                                                {"time": 1.0, "rotation": [0.0, 90.0, 0.0]}]}]},
        ]),
    );
    (project, scene, applied)
}

#[test]
fn summaries_name_what_nodes_name_and_leave_out_parameters_inputs_replace() {
    let (project, scene, applied) = named_level();
    let id = |command: usize| applied[command].created[0].clone();
    let view = query::entity(&project, &scene, &id(6)).unwrap();
    let nodes = view["graph"]["nodes"].as_object().unwrap();
    let mut labels: Vec<&str> = nodes.keys().map(String::as_str).collect();
    labels.sort_unstable();
    assert_eq!(
        labels,
        [
            "action.animation(Giro → Disco)",
            "action.component(visible → Resultado)",
            "action.scene(Menu)",
            // Its condition comes through the input: the parameter is not what it uses.
            "condition.branch",
            "event.input(Reiniciar)",
            "value.bool(false)",
            "variable.get(Recorde)",
        ]
    );
    assert_eq!(
        view["graph"]["edges"],
        json!([
            "value.bool(false).value -> condition.branch.condition",
            "event.input(Reiniciar).exec -> action.component(visible → Resultado).exec",
        ])
    );
    // Parameters keep the IDs the game reads, with the names beside them.
    assert_eq!(
        nodes["action.component(visible → Resultado)"]["params"],
        json!({"component": {"Text": "visible"},
               "target": {"Object": id(3), "name": "Resultado"}})
    );
    assert_eq!(
        nodes["action.scene(Menu)"]["params"],
        json!({"scene": {"Text": id(0), "name": "Menu"}})
    );
    assert_eq!(
        nodes["event.input(Reiniciar)"]["params"],
        json!({"action": {"Text": id(1), "name": "Reiniciar"}})
    );
    assert_eq!(
        nodes["action.animation(Giro → Disco)"]["params"]["clip"],
        json!({"Text": id(5), "name": "Giro"})
    );
    assert_eq!(
        nodes["variable.get(Recorde)"]["params"],
        json!({"variable": {"Text": id(2), "name": "Recorde"}})
    );
    // No ID in a label or an edge.
    let summary = view["graph"].to_string();
    let labels_and_edges = format!("{:?} {}", labels, view["graph"]["edges"]);
    for command in [0, 1, 2, 3, 4, 5] {
        assert!(!labels_and_edges.contains(&id(command)), "{summary}");
    }
    // In full, the graph is the stored one: IDs only.
    let full = query::entities(
        &project,
        &scene,
        &EntityQuery::parse(&json!({"id": id(6), "graph": "full"})).unwrap(),
    )
    .unwrap();
    assert!(
        !full["graph"].to_string().contains("\"name\""),
        "{}",
        full["graph"]
    );
}

#[test]
fn objects_list_what_references_them_with_the_scene() {
    let (project, scene, applied) = named_level();
    let id = |command: usize| applied[command].created[0].clone();
    let place = json!({"id": scene, "name": "Cena 3D"});
    let panel = query::entity(&project, &scene, &id(3)).unwrap();
    assert_eq!(
        panel["referenced_by"],
        json!([
            {"scene": place, "entity": id(4), "name": "Disco", "role": "attribute Painel"},
            {"scene": place, "entity": id(6), "name": "Controle", "role": "action.component",
             "node": "action.component(visible → Resultado)", "param": "target"},
            {"scene": place, "entity": id(17), "name": "Placar", "role": "ui"},
        ])
    );
    assert!(panel.get("referenced_by_total").is_none());
    // Another object's logic moves the disc; its own animation is not a reference.
    let disc = query::entity(&project, &scene, &id(4)).unwrap();
    assert_eq!(
        disc["referenced_by"],
        json!([{"scene": place, "entity": id(6), "name": "Controle",
                "role": "action.animation", "node": "action.animation(Giro → Disco)",
                "param": "target"}])
    );
    // The door's animation moves its leaf.
    assert_eq!(
        query::entity(&project, &scene, &id(21)).unwrap()["referenced_by"],
        json!([{"scene": place, "entity": id(20), "name": "Porta", "role": "animation",
                "clip": "Abrir"}])
    );
    // The preset's camera follows the player and hides its look.
    let player = &applied[19].created;
    let camera = json!({"scene": place, "entity": player[2], "name": "Câmera principal",
                        "role": "camera_control"});
    let mut target = camera.clone();
    target["param"] = json!("target");
    let mut hidden = camera;
    hidden["param"] = json!("hidden");
    let read = |object: &str| query::entity(&project, &scene, object).unwrap();
    assert_eq!(read(&player[0])["referenced_by"], json!([target]));
    assert_eq!(read(&player[1])["referenced_by"], json!([hidden]));
    // Nothing names the control: left out unless asked for.
    let control = read(&id(6));
    assert!(control.get("referenced_by").is_none(), "{control}");
    let asked = query::entities(
        &project,
        &scene,
        &EntityQuery::parse(&json!({"id": id(6), "fields": ["referenced_by"]})).unwrap(),
    )
    .unwrap();
    assert_eq!(
        asked,
        json!({"id": id(6), "name": "Controle", "referenced_by": []})
    );
}

#[test]
fn labels_tell_apart_nodes_that_share_one_and_inputs_replace_references() {
    let (mut project, scene) = project(SceneKind::ThreeD);
    let applied = apply(
        &mut project,
        &scene,
        json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Placa"},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Contagem"},
            {"op": "add_node", "entity": "$1", "operation": "attribute.set",
             "params": {"attribute": "Aviso", "value": {"Text": "3"}}},
            {"op": "add_node", "entity": "$1", "operation": "attribute.set",
             "params": {"attribute": "Aviso", "value": {"Text": "2"}}},
            {"op": "add_node", "entity": "$1", "operation": "attribute.set",
             "params": {"attribute": "Aviso", "value": {"Text": "3"}}},
            {"op": "add_node", "entity": "$1", "operation": "condition.branch"},
            {"op": "add_node", "entity": "$1", "operation": "condition.branch"},
            {"op": "add_node", "entity": "$1", "operation": "value.bool"},
            {"op": "connect", "entity": "$1", "from_node": "$7", "from_port": "value",
             "to_node": "$5", "to_port": "condition"},
            {"op": "connect", "entity": "$1", "from_node": "$7", "from_port": "value",
             "to_node": "$6", "to_port": "condition"},
            {"op": "add_node", "entity": "$1", "operation": "event.scene_start"},
            {"op": "add_node", "entity": "$1", "operation": "action.remove",
             "params": {"target": {"Object": "$0"}}},
            {"op": "connect", "entity": "$1", "from_node": "$10", "from_port": "self",
             "to_node": "$11", "to_port": "target"},
            {"op": "add_node", "entity": "$1", "operation": "action.component",
             "params": {"component": "visible", "target": {"Object": "$0"}}},
            {"op": "add_node", "entity": "$1", "operation": "action.component",
             "params": {"component": "visible", "enabled": false, "target": {"Object": "$0"}}},
        ]),
    );
    let id = |command: usize| applied[command].created[0].clone();
    let view = query::entity(&project, &scene, &id(1)).unwrap();
    let nodes = view["graph"]["nodes"].as_object().unwrap();
    let mut labels: Vec<&str> = nodes.keys().map(String::as_str).collect();
    labels.sort_unstable();
    assert_eq!(
        labels,
        [
            // What tells them apart, else their place in the graph.
            "action.component(visible → Placa, enabled = false)",
            "action.component(visible → Placa, enabled = true)",
            // Its target comes through the input.
            "action.remove",
            "attribute.set(Aviso, value = \"2\")",
            "attribute.set(Aviso, value = \"3\")#0",
            "attribute.set(Aviso, value = \"3\")#2",
            "condition.branch#3",
            "condition.branch#4",
            "event.scene_start",
            "value.bool(false)",
        ]
    );
    assert_eq!(
        nodes["attribute.set(Aviso, value = \"2\")"]["id"],
        json!(id(3))
    );
    // The removal's parameter names the panel, but the input decides: it is not a reference.
    let panel = query::entity(&project, &scene, &id(0)).unwrap();
    let place = json!({"id": scene, "name": "Cena 3D"});
    assert_eq!(
        panel["referenced_by"],
        json!([
            {"scene": place, "entity": id(1), "name": "Contagem", "role": "action.component",
             "node": "action.component(visible → Placa, enabled = true)", "param": "target"},
            {"scene": place, "entity": id(1), "name": "Contagem", "role": "action.component",
             "node": "action.component(visible → Placa, enabled = false)", "param": "target"},
        ])
    );
}

#[test]
fn the_logic_is_cut_to_the_parts_asked_for() {
    let (project, scene, id, _) = scripted();
    let cut = |mut args: Json| {
        args["id"] = json!(id);
        query::entities(&project, &scene, &EntityQuery::parse(&args)?)
    };
    let picked = cut(json!({"fields": ["graph.edges"]})).unwrap();
    assert_eq!(picked["graph"]["edges"].as_array().unwrap().len(), 4);
    assert!(picked["graph"].get("nodes").is_none());
    let error = cut(json!({"graph": "tudo"})).unwrap_err();
    assert!(error.contains("graph inválido"), "{error}");
    let parsed = EntityQuery::parse(&json!({"id": "a"})).unwrap();
    assert_eq!(parsed.graph, query::Detail::Summary);
    // Reading never changes the project.
    let before = project.clone();
    for (request, args) in [
        ("entity", json!({"id": id, "graph": "full"})),
        ("entity", json!({"ids": [id], "fields": ["graph"]})),
        ("catalog", json!({"category": "Eventos"})),
    ] {
        query::answer(&project, &scene, request, &args).unwrap();
    }
    assert_eq!(project, before);
}
