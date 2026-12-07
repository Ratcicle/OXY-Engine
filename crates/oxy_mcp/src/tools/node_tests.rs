//! The node graph through the tools: the catalog of nodes, the commands that write logic, the
//! logic objects are read with. It goes with the graph.
use super::{tests::on_files, *};

#[test]
fn the_catalog_lists_the_math_and_time_nodes_with_their_choices() {
    let catalog = |args: Json| -> Json {
        serde_json::from_str(&Tools::default().call("oxy_catalog", &args).unwrap().text).unwrap()
    };
    let data = catalog(json!({"category": "Dados", "brief": true}));
    let listed: Vec<&str> = data["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["operation"].as_str().unwrap())
        .collect();
    for operation in ["math.binary", "math.unary", "math.clamp", "text.time"] {
        assert!(listed.contains(&operation), "{operation}: {listed:?}");
    }
    let full = catalog(json!({"operations": ["math.", "text.time"]}));
    let nodes = full["nodes"].as_array().unwrap();
    let choices = |operation: &str, param: &str| -> Vec<String> {
        let node = nodes.iter().find(|n| n["operation"] == operation).unwrap();
        let param = node["params"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == param)
            .unwrap();
        param["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|choice| choice["value"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        choices("math.binary", "operator"),
        ["+", "-", "*", "/", "%", "min", "max"]
    );
    assert_eq!(
        choices("math.unary", "operator"),
        ["floor", "ceil", "round", "trunc", "abs", "sign", "sqrt"]
    );
    assert_eq!(
        choices("text.time", "format"),
        [
            "mm:ss.cc",
            "m:ss.cc",
            "mm:ss",
            "ss.cc",
            "h:mm:ss",
            "mm:ss.mmm"
        ]
    );
    let clamp = nodes
        .iter()
        .find(|n| n["operation"] == "math.clamp")
        .unwrap();
    let inputs: Vec<&str> = clamp["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|port| port["id"].as_str().unwrap())
        .collect();
    assert_eq!(inputs, ["value", "min", "max"]);
    // The random draws are actions, with their modes listed.
    let random = catalog(json!({"operations": ["random."]}));
    let random = random["nodes"].as_array().unwrap();
    let listed: Vec<_> = random
        .iter()
        .map(|node| {
            (
                node["operation"].as_str().unwrap(),
                node["category"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [("random.number", "Ações"), ("random.seed", "Ações")]
    );
    let modes: Vec<_> = random[0]["params"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "mode")
        .unwrap()["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|choice| choice["value"].as_str().unwrap())
        .collect();
    assert_eq!(modes, ["real", "integer"]);
}

#[test]
fn the_catalog_lists_the_current_scene_and_the_scene_input_of_scene_changes() {
    let catalog = |args: Json| -> Json {
        serde_json::from_str(&Tools::default().call("oxy_catalog", &args).unwrap().text).unwrap()
    };
    let brief = catalog(json!({"nodes": true}));
    assert!(
        brief["categories"]
            .as_array()
            .unwrap()
            .contains(&json!("Jogo"))
    );
    let game = catalog(json!({"category": "Jogo"}));
    let current = game["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["operation"] == "scene.current")
        .unwrap();
    let outputs: Vec<(&str, &str)> = current["outputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|port| (port["id"].as_str().unwrap(), port["type"].as_str().unwrap()))
        .collect();
    assert_eq!(outputs, [("scene", "text"), ("name", "text")]);
    let change = catalog(json!({"operations": ["action.scene"]}))["nodes"][0].clone();
    assert_eq!(change["inputs"][1]["id"], "scene");
    assert_eq!(change["inputs"][1]["type"], "text");
    assert_eq!(change["params"][0]["ref"], "scene");
    for text in [
        "scene.current.scene -> action.scene.scene",
        "attribute.get.value -> action.scene.scene",
        "unless their scene input is connected",
        "delete_scene does not refuse over it and empties it",
    ] {
        assert!(APPLY_DESCRIPTION.contains(text), "{text}");
    }
}

#[test]
fn the_catalog_lists_the_transform_write_with_its_choices() {
    let catalog = |args: Json| -> Json {
        serde_json::from_str(&Tools::default().call("oxy_catalog", &args).unwrap().text).unwrap()
    };
    let category = catalog(json!({"category": "Transformação 3D", "brief": true}));
    let listed: Vec<&str> = category["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["operation"].as_str().unwrap())
        .collect();
    assert_eq!(
        listed,
        [
            "transform.read",
            "transform.write",
            "character.yaw",
            "character.teleport"
        ]
    );
    let write = catalog(json!({"operations": ["transform.write"]}))["nodes"][0].clone();
    assert_eq!(write["label"], "Mover / girar / escalar objeto");
    let inputs: Vec<(&str, &str)> = write["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|port| (port["id"].as_str().unwrap(), port["type"].as_str().unwrap()))
        .collect();
    assert_eq!(
        inputs,
        [
            ("exec", "exec"),
            ("target", "object"),
            ("value", "vector3"),
            ("jump", "bool")
        ]
    );
    let choices = |param: &str| -> Vec<String> {
        write["params"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == param)
            .unwrap()["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|choice| choice["value"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(choices("channel"), ["position", "rotation", "scale"]);
    assert_eq!(choices("mode"), ["set", "add"]);
    assert_eq!(choices("space"), ["world", "local"]);
    assert!(
        APPLY_DESCRIPTION
            .contains("obj.position and transform.write refuse what a playing clip poses")
    );
}

#[test]
fn the_catalog_lists_the_scene_reference_next_to_the_object_reference() {
    let catalog = |args: Json| -> Json {
        serde_json::from_str(&Tools::default().call("oxy_catalog", &args).unwrap().text).unwrap()
    };
    let data = catalog(json!({"category": "Dados", "brief": true}));
    let listed: Vec<&str> = data["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["operation"].as_str().unwrap())
        .collect();
    let object = listed.iter().position(|op| *op == "value.object").unwrap();
    assert_eq!(listed.get(object + 1), Some(&"value.scene"), "{listed:?}");
    let reference = catalog(json!({"operations": ["value.scene"]}))["nodes"][0].clone();
    assert_eq!(reference["inputs"], json!([]));
    assert_eq!(
        reference["outputs"],
        json!([
            {"id": "value", "label": "Cena", "type": "text"},
            {"id": "name", "label": "Nome", "type": "text"},
        ])
    );
    assert_eq!(reference["params"][0]["id"], "scene");
    assert_eq!(reference["params"][0]["ref"], "scene");
    // Scripts come first; the legacy wiring stays documented for graphs that have it.
    for text in [
        "a script calls scene.restart() or scene.change(name)",
        "value.scene.value (the ID of the scene its param names)",
        "action.scene and value.scene nodes keep their scene",
        "value.scene.name is that scene's name",
    ] {
        assert!(APPLY_DESCRIPTION.contains(text), "{text}");
    }
}

#[test]
fn reads_on_files_take_their_options_and_reject_bad_ones_first() {
    let dir = std::env::temp_dir().join(format!("oxy-mcp-reads-{}", oxy_core::document::new_id()));
    let file = dir.join(persistence::PROJECT_FILE);
    let mut project = editing::blank_project("Leituras", SceneKind::ThreeD).unwrap();
    let start = project.start_scene.clone();
    let created = command::apply(
        &mut project,
        &start,
        &command::parse(&json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Seção",
             "position": [10.0, 0.0, 0.0]},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
             "name": "Plataforma 1", "parent": "$0"},
            {"op": "set_transform", "entity": "$1", "position": [0.1, 0.2, 0.3]},
            {"op": "add_component", "entity": "$1", "component": "collider3d"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
             "name": "Plataforma 2", "parent": "$0"},
            {"op": "add_node", "entity": "$1", "operation": "event.scene_start"},
            {"op": "add_node", "entity": "$1", "operation": "debug.message"},
            {"op": "connect", "entity": "$1", "from_node": "$5", "from_port": "exec",
             "to_node": "$6", "to_port": "exec"},
        ]))
        .unwrap(),
    )
    .unwrap();
    persistence::save_project(&file, &project).unwrap();
    let platform = created[1].created[0].clone();
    let project_arg = dir.display().to_string();
    let mut tools = Tools::default();
    let mut read = |tool: &str, extra: Json| -> Result<Json, String> {
        let mut args = json!({"project": project_arg});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        tools
            .call(tool, &args)
            .map(|output| serde_json::from_str(&output.text).unwrap())
    };
    let tree = read(
        "oxy_scene",
        json!({"fields": ["world_position", "collider_bounds"], "depth": 1}),
    )
    .unwrap();
    let section = &tree["objects"][0];
    assert_eq!(section["world_position"], json!([10.0, 0.0, 0.0]));
    let first = &section["children"][0];
    assert_eq!(first["world_position"], json!([10.1, 0.2, 0.3]), "rounded");
    assert_eq!(first["collider_bounds"]["max"], json!([10.6, 0.7, 0.8]));
    assert_eq!(tree["total"], 1);
    let inside = read(
        "oxy_scene",
        json!({"root": created[0].created[0], "limit": 1}),
    )
    .unwrap();
    assert_eq!(inside["objects"].as_array().unwrap().len(), 1);
    assert_eq!(inside["next_offset"], 1);

    let entity = read("oxy_entity", json!({"id": platform})).unwrap();
    assert_eq!(
        entity["graph"]["edges"],
        json!(["event.scene_start.exec -> debug.message(Ação executada).exec"])
    );
    assert_eq!(entity["world"]["position"], json!([10.1, 0.2, 0.3]));
    let both = read(
        "oxy_entity",
        json!({"ids": [platform, created[4].created[0]], "fields": ["world.position"]}),
    )
    .unwrap();
    assert_eq!(both["objects"][1]["name"], "Plataforma 2");
    assert_eq!(
        both["objects"][1]["world"]["position"],
        json!([10.0, 0.0, 0.0])
    );
    let full = read("oxy_entity", json!({"id": platform, "graph": "full"})).unwrap();
    assert!(full["graph"]["nodes"][0]["position"].is_array());

    let found = read("oxy_find", json!({"text": "plataforma", "limit": 1})).unwrap();
    assert_eq!(found["objects"][0]["name"], "Plataforma 1");
    assert_eq!(
        (found["total"].clone(), found["next_offset"].clone()),
        (json!(2), json!(1))
    );
    let catalog = Tools::default()
        .call("oxy_catalog", &json!({"operations": ["debug.message"]}))
        .unwrap();
    let catalog: Json = serde_json::from_str(&catalog.text).unwrap();
    assert_eq!(catalog["nodes"][0]["params"][0]["id"], "message");

    // Bad options are refused before the project is looked for.
    for (tool, args, expected) in [
        ("oxy_scene", json!({"fields": ["cor"]}), "fields inválido"),
        ("oxy_scene", json!({"limit": -1}), "limit inválido"),
        ("oxy_entity", json!({}), "Informe id ou ids"),
        (
            "oxy_entity",
            json!({"id": "x", "graph": "tudo"}),
            "graph inválido",
        ),
        (
            "oxy_entity",
            json!({"id": "x", "fields": ["cor"]}),
            "Campo desconhecido",
        ),
        ("oxy_find", json!({}), "Informe text"),
        (
            "oxy_find",
            json!({"text": "a", "offset": "um"}),
            "offset inválido",
        ),
        (
            "oxy_catalog",
            json!({"category": "Mágica"}),
            "Categoria desconhecida",
        ),
    ] {
        let mut args = args;
        args["project"] = json!("Z:/nao/existe");
        let error = Tools::default().call(tool, &args).unwrap_err();
        assert!(error.contains(expected), "{tool}: {error}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn files_take_input_actions_and_surfaces_and_answer_created_ids_and_warnings() {
    let dir =
        std::env::temp_dir().join(format!("oxy-mcp-commands-{}", oxy_core::document::new_id()));
    let file = dir.join(persistence::PROJECT_FILE);
    let project = editing::blank_project("Comandos", SceneKind::ThreeD).unwrap();
    let start = project.start_scene.clone();
    persistence::save_project(&file, &project).unwrap();
    let project_arg = dir.display().to_string();
    let mut tools = Tools::default();
    let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
        let mut args = json!({"project": project_arg});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        tools
            .call(tool, &args)
            .map(|output| serde_json::from_str(&output.text).unwrap())
    };
    // With the tool's scene: project commands must not receive it.
    let applied = call(
        "oxy_apply",
        json!({"scene": start, "commands": [
            {"op": "create_input_action", "name": "Reiniciar", "key": "R"},
            {"op": "create_surface", "preset": "ice", "name": "Gelo"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Pista"},
            {"op": "add_component", "entity": "$2", "component": "collider3d"},
            {"op": "update_entity", "entity": "$2", "patch": {"physics3d": {"surface": "$1"}}},
            {"op": "add_node", "entity": "$2", "operation": "event.input",
             "params": {"action": {"Text": "$0"}}},
            {"op": "add_node", "entity": "$2", "operation": "input.read",
             "params": {"action": {"Text": "pausar"}}},
        ]}),
    )
    .unwrap();
    let created = applied["created"].as_object().unwrap();
    assert_eq!(
        created.keys().collect::<Vec<_>>(),
        ["0", "1", "2", "5", "6"]
    );
    assert_eq!(applied["created"]["0"][0]["name"], "Reiniciar");
    assert_eq!(applied["created"]["1"][0]["name"], "Gelo");
    assert_eq!(applied["created"]["5"][0]["name"], "event.input");
    assert!(applied["saved"].is_string() && applied["previous_version"].is_string());
    let warnings = applied["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].as_str().unwrap().contains("\"pausar\""));
    let action = applied["created"]["0"][0]["id"].clone();
    let track = applied["created"]["2"][0]["id"].clone();
    // A surface goes by its name too, as objects do; one the project lacks is refused with
    // the closest names.
    call(
        "oxy_apply",
        json!({"commands": [{"op": "update_surface", "surface": " gelo ", "friction": 0.1}]}),
    )
    .unwrap();
    let (saved, _) = persistence::open_project(&dir).unwrap();
    assert_eq!(saved.surfaces[0].friction, 0.1);
    let error = call(
        "oxy_apply",
        json!({"commands": [{"op": "delete_surface", "surface": "Gelinho"}]}),
    )
    .unwrap_err();
    assert!(
        error.contains(
            "surface: a superfície \"Gelinho\" não existe no projeto; aceita o nome ou \
             o ID de uma superfície. Superfícies: Gelo"
        ),
        "{error}"
    );

    let summary = call("oxy_project", json!({})).unwrap();
    assert_eq!(summary["input_actions"][0]["id"], action);
    assert_eq!(summary["input_actions"][0]["key"], "R");
    assert_eq!(summary["input_actions"][0]["used_by"][0]["entity"], track);
    assert_eq!(summary["surfaces"][0]["used_by"][0]["role"], "collider3d");
    assert_eq!(summary["collision_groups"][1]["name"], "Personagens");
    let validation = call("oxy_validate", json!({})).unwrap();
    assert_eq!(validation["valid"], true);
    assert_eq!(validation["warnings"].as_array().unwrap().len(), 1);

    let refused = call(
        "oxy_apply",
        json!({"commands": [{"op": "add_node", "entity": track, "operation": "event.input",
                             "params": {"mode": {"Text": "segurando"}}}]}),
    )
    .unwrap_err();
    assert!(refused.contains("released (Soltar)"), "{refused}");
    let unknown = call(
        "oxy_simulate",
        json!({"seconds": 0.1, "inputs": [{"type": "press", "at": 0.0, "action": "voar"}]}),
    )
    .unwrap_err();
    assert!(unknown.contains("\"voar\" não existe"), "{unknown}");
    call(
        "oxy_simulate",
        json!({"seconds": 0.1, "inputs": [{"type": "press", "at": 0.0, "action": "reiniciar"}]}),
    )
    .unwrap();
    let catalog = Tools::default()
        .call("oxy_catalog", &json!({"operations": ["event.input"]}))
        .unwrap();
    let catalog: Json = serde_json::from_str(&catalog.text).unwrap();
    assert_eq!(
        catalog["nodes"][0]["params"][1]["choices"][0]["value"],
        "pressed"
    );
    let all: Json = serde_json::from_str(
        &Tools::default()
            .call("oxy_catalog", &json!({}))
            .unwrap()
            .text,
    )
    .unwrap();
    assert!(
        all["input_keys"]
            .as_array()
            .unwrap()
            .contains(&json!("Space"))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ranges_show_in_the_catalog_and_failures_and_values_reach_the_logs() {
    let dir = std::env::temp_dir().join(format!("oxy-mcp-ranges-{}", oxy_core::document::new_id()));
    let file = dir.join(persistence::PROJECT_FILE);
    let project = editing::blank_project("Faixas", SceneKind::ThreeD).unwrap();
    persistence::save_project(&file, &project).unwrap();
    let project_arg = dir.display().to_string();
    let mut tools = Tools::default();
    let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
        let mut args = json!({"project": project_arg});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        tools
            .call(tool, &args)
            .map(|output| serde_json::from_str(&output.text).unwrap())
    };
    let catalog = call("oxy_catalog", json!({"operations": ["character.teleport"]})).unwrap();
    let search = catalog["nodes"][0]["params"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "search")
        .unwrap()
        .clone();
    assert_eq!(
        (search["min"].clone(), search["max"].clone()),
        (json!(0.), json!(2.))
    );
    let error = call(
        "oxy_apply",
        json!({"commands": [
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Zona"},
            {"op": "add_node", "entity": "$0", "operation": "character.teleport",
             "params": {"search": 3}},
        ]}),
    )
    .unwrap_err();
    assert!(
        error.contains("Teleportar com segurança aceita números de 0 a 2; recebeu 3"),
        "{error}"
    );
    // A ray with no direction fails in the game; nothing reads Consulta válida or Motivo.
    call(
        "oxy_apply",
        json!({"commands": [
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Sonda"},
            {"op": "add_node", "entity": "$0", "operation": "event.scene_start"},
            {"op": "add_node", "entity": "$0", "operation": "query.ray",
             "params": {"direction": {"Vector3": [0.0, 0.0, 0.0]}},
             "links": [["$1", "exec", "exec"]]},
            {"op": "add_node", "entity": "$0", "operation": "value.number",
             "params": {"value": 3}},
            {"op": "add_node", "entity": "$0", "operation": "debug.message",
             "params": {"message": "Valor"},
             "links": [["$2", "exec", "exec"], ["$3", "value", "value"]]},
        ]}),
    )
    .unwrap();
    let report = call("oxy_simulate", json!({"seconds": 0.1, "ui": false})).unwrap();
    let logs: Vec<&str> = report["logs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        logs,
        [
            "Sonda · Consultar raio falhou: Direção da consulta não pode ser zero.",
            "Valor: 3"
        ]
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn logic_is_wired_with_links_in_add_node_and_connect() {
    let dir = std::env::temp_dir().join(format!("oxy-mcp-links-{}", oxy_core::document::new_id()));
    let file = dir.join(persistence::PROJECT_FILE);
    let project = editing::blank_project("Ligações", SceneKind::ThreeD).unwrap();
    persistence::save_project(&file, &project).unwrap();
    let project_arg = dir.display().to_string();
    let mut tools = Tools::default();
    let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
        let mut args = json!({"project": project_arg});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        tools
            .call(tool, &args)
            .map(|output| serde_json::from_str(&output.text).unwrap())
    };
    let applied = call(
        "oxy_apply",
        json!({"commands": [
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Painel"},
            {"op": "add_node", "entity": "$0", "operation": "event.scene_start"},
            {"op": "add_node", "entity": "$0", "operation": "debug.message",
             "params": {"message": "Oi"}, "links": [["$1", "exec", "exec"]]},
            {"op": "add_node", "entity": "$0", "operation": "debug.message",
             "params": {"message": "Tchau"}},
            {"op": "add_node", "entity": "$0", "operation": "debug.message",
             "params": {"message": "Fim"}},
            {"op": "connect", "entity": "$0", "links": [
                ["$2", "exec", "$3", "exec"], ["$3", "exec", "$4", "exec"]]},
        ]}),
    )
    .unwrap();
    let painel = applied["created"]["0"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(applied["created"].get("5").is_none(), "{applied}");
    let brief = call("oxy_entity", json!({"id": painel})).unwrap();
    let mut edges: Vec<&str> = brief["graph"]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e.as_str().unwrap())
        .collect();
    edges.sort();
    assert_eq!(
        edges,
        [
            "debug.message(Oi).exec -> debug.message(Tchau).exec",
            "debug.message(Tchau).exec -> debug.message(Fim).exec",
            "event.scene_start.exec -> debug.message(Oi).exec",
        ]
    );
    let report = call("oxy_simulate", json!({"seconds": 0.1, "ui": false})).unwrap();
    let logs: Vec<&str> = report["logs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["text"].as_str().unwrap())
        .collect();
    assert_eq!(logs, ["Oi", "Tchau", "Fim"]);
    // A refused link leaves the file as it was, saying which link and why.
    let saved = std::fs::read(&file).unwrap();
    let error = call(
        "oxy_apply",
        json!({"commands": [{"op": "connect", "entity": painel, "links": [
            ["$9", "exec", "x", "exec"]]}]}),
    )
    .unwrap_err();
    assert!(
        error.contains("\"$9\" não se refere a um ID criado antes"),
        "{error}"
    );
    let error = call(
        "oxy_apply",
        json!({"commands": [
            {"op": "add_node", "entity": painel, "operation": "debug.message",
             "links": [["nenhum", "exec", "exec"]]}]}),
    )
    .unwrap_err();
    assert!(
        error.contains(
            "Comando 0 (add_node, o 1º do lote): Ligação 0 de links (a 1ª): Painel não tem \
             o nó nenhum na lógica"
        ),
        "{error}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), saved);
    for text in [
        "links?: [[from_node, from_port, to_port], …]",
        "{entity, links: [[from_node, from_port, to_node, to_port], …]}, many links in one \
         command",
        "named \"Ligação N de links (a Kª)\"",
        "pause_at_ends?: seconds standing still at each end",
        "spin?: [x,y,z] degrees turned per period",
    ] {
        assert!(APPLY_DESCRIPTION.contains(text), "{text}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn files_take_game_variables_and_simulations_report_them() {
    let dir = std::env::temp_dir().join(format!(
        "oxy-mcp-variables-{}",
        oxy_core::document::new_id()
    ));
    let file = dir.join(persistence::PROJECT_FILE);
    let project = editing::blank_project("Variáveis", SceneKind::ThreeD).unwrap();
    let start = project.start_scene.clone();
    persistence::save_project(&file, &project).unwrap();
    let project_arg = dir.display().to_string();
    let mut tools = Tools::default();
    let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
        let mut args = json!({"project": project_arg});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        tools
            .call(tool, &args)
            .map(|output| serde_json::from_str(&output.text).unwrap())
    };
    // A counter that adds 1 to Moedas every step; with the tool's scene, which variable
    // commands must not receive.
    let applied = call(
        "oxy_apply",
        json!({"scene": start, "commands": [
            {"op": "create_variable", "name": "Moedas", "value": 0},
            {"op": "create_variable", "name": "Recorde", "value": {"Number": 0},
             "persistent": true},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Contador"},
            {"op": "add_node", "entity": "$2", "operation": "event.step"},
            {"op": "add_node", "entity": "$2", "operation": "variable.get",
             "params": {"variable": "moedas"}},
            {"op": "add_node", "entity": "$2", "operation": "math.binary", "params": {"b": 1}},
            {"op": "add_node", "entity": "$2", "operation": "variable.set",
             "params": {"variable": "Moedas"}},
            {"op": "connect", "entity": "$2", "from_node": "$3", "from_port": "exec",
             "to_node": "$6", "to_port": "exec"},
            {"op": "connect", "entity": "$2", "from_node": "$4", "from_port": "value",
             "to_node": "$5", "to_port": "a"},
            {"op": "connect", "entity": "$2", "from_node": "$5", "from_port": "value",
             "to_node": "$6", "to_port": "value"},
        ]}),
    )
    .unwrap();
    assert_eq!(applied["created"]["0"][0]["name"], "Moedas");
    assert!(applied.get("warnings").is_none(), "{applied}");
    let coins = applied["created"]["0"][0]["id"].clone();
    let counter = applied["created"]["2"][0]["id"].clone();

    let summary = call("oxy_project", json!({})).unwrap();
    assert_eq!(
        summary["variables"][0],
        json!({"id": coins, "name": "Moedas", "type": "Number", "value": {"Number": 0.0},
        "persistent": false, "used_by": [
            {"entity": counter, "name": "Contador", "role": "variable.get"},
            {"entity": counter, "name": "Contador", "role": "variable.set"},
        ]})
    );
    assert_eq!(summary["variables"][1]["persistent"], true);
    let nodes = call(
        "oxy_entity",
        json!({"id": counter, "graph": "full", "fields": ["graph.nodes"]}),
    )
    .unwrap();
    assert_eq!(
        nodes["graph"]["nodes"][1]["params"]["variable"]["Text"],
        coins
    );
    // The summarized graph names the variable, not its ID.
    let brief = call("oxy_entity", json!({"id": counter})).unwrap();
    assert!(
        brief["graph"]["nodes"]
            .as_object()
            .unwrap()
            .contains_key("variable.get(Moedas)"),
        "{brief}"
    );
    assert_eq!(
        call("oxy_validate", json!({})).unwrap(),
        json!({"valid": true})
    );
    let catalog = Tools::default()
        .call("oxy_catalog", &json!({"operations": ["variable.get"]}))
        .unwrap();
    let catalog: Json = serde_json::from_str(&catalog.text).unwrap();
    assert_eq!(catalog["nodes"][0]["params"][0]["ref"], "variable");

    // 30 steps reach 30; setup starts the copy's counter at 10.
    let report = call(
        "oxy_simulate",
        json!({"seconds": 2.0, "ui": false,
               "until": {"variable": {"variable": "Moedas", "op": ">=", "value": 30}}}),
    )
    .unwrap();
    assert_eq!(report["stopped_at"]["reason"], "variable");
    assert_eq!(report["stopped_at"]["time"], 0.5);
    assert_eq!(
        report["variables"],
        json!({"Moedas": {"Number": 30.0}, "Recorde": {"Number": 0.0}})
    );
    let report = call(
        "oxy_simulate",
        json!({"seconds": 0.1, "ui": false, "setup": [
            {"op": "update_variable", "variable": "moedas", "value": 10},
        ]}),
    )
    .unwrap();
    assert_eq!(report["variables"]["Moedas"], json!({"Number": 16.0}));
    // A returning player's progress, saved again by logic setup adds: only Recorde is kept
    // between runs, and the report's save chains into the next run.
    let report = call(
        "oxy_simulate",
        json!({"seconds": 0.1, "ui": false, "save": {"recorde": 7}, "setup": [
            {"op": "add_node", "entity": counter, "operation": "event.scene_start"},
            {"op": "add_node", "entity": counter, "operation": "save.write"},
            {"op": "connect", "entity": counter, "from_node": "$0", "from_port": "exec",
             "to_node": "$1", "to_port": "exec"},
        ]}),
    )
    .unwrap();
    let saves = report["saves"].as_array().unwrap();
    assert_eq!(saves.len(), 1, "{report}");
    assert_eq!(saves[0]["time"], 0.0);
    assert_eq!(saves[0]["kind"], "write");
    assert_eq!(saves[0]["values"], json!({"Recorde": {"Number": 7.0}}));
    assert_eq!(report["save"], json!({"Recorde": {"Number": 7.0}}));
    let chained = call(
        "oxy_simulate",
        json!({"seconds": 0.1, "ui": false, "save": report["save"]}),
    )
    .unwrap();
    assert_eq!(chained["variables"]["Recorde"], json!({"Number": 7.0}));
    assert!(chained.get("saves").is_none(), "{chained}");
    let error = call(
        "oxy_simulate",
        json!({"seconds": 0.1, "save": {"Moedas": 1}}),
    )
    .unwrap_err();
    assert!(
        error.starts_with("save: a variável Moedas não é salva entre partidas"),
        "{error}"
    );
    let error = call("oxy_simulate", json!({"seconds": 0.1, "save": [1]})).unwrap_err();
    assert!(
        error.starts_with("Progresso salvo (save) inválido"),
        "{error}"
    );
    let error = call(
        "oxy_apply",
        json!({"commands": [{"op": "delete_variable", "variable": "Moedas"}]}),
    )
    .unwrap_err();
    assert!(
        error.contains("Contador → nó Ler variável do jogo"),
        "{error}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// The test run's findings on files: a collider left at a shape's old size, input actions
/// by name, plain parameters, shared keys and objects only inside models.
#[test]
fn files_fit_colliders_and_take_actions_by_name_and_plain_parameters() {
    let dir = std::env::temp_dir().join(format!("oxy-mcp-fit-{}", oxy_core::document::new_id()));
    let file = dir.join(persistence::PROJECT_FILE);
    let project = editing::blank_project("Ajustes", SceneKind::ThreeD).unwrap();
    persistence::save_project(&file, &project).unwrap();
    let project_arg = dir.display().to_string();
    let mut tools = Tools::default();
    let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
        let mut args = json!({"project": project_arg});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        tools
            .call(tool, &args)
            .map(|output| serde_json::from_str(&output.text).unwrap())
    };
    let applied = call(
        "oxy_apply",
        json!({"commands": [
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
             "name": "Pouso do checkpoint", "position": [0.0, 0.7, -93.5]},
            {"op": "add_component", "entity": "$0", "component": "collider3d"},
            {"op": "update_entity", "entity": "$0", "patch": {"dimensions": [9, 0.4, 7]}},
            {"op": "create_input_action", "name": "Voltar ao checkpoint", "key": "R"},
            {"op": "create_input_action", "name": "Reiniciar fase", "key": "r"},
            {"op": "add_node", "entity": "$0", "operation": "event.input",
             "params": {"action": "Reiniciar fase", "mode": "held"}},
        ]}),
    )
    .unwrap();
    let pad = applied["created"]["0"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let restart = applied["created"]["4"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let warnings: Vec<&str> = applied["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap())
        .collect();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(
        warnings[0].starts_with("A tecla R é de 2 ações"),
        "{warnings:?}"
    );
    assert!(
        warnings[1].starts_with("Comando 2 (update_entity, o 3º do lote)")
            && warnings[1].contains("fit_collider"),
        "{warnings:?}"
    );
    let node = call(
        "oxy_entity",
        json!({"id": pad, "graph": "full", "fields": ["graph.nodes"]}),
    )
    .unwrap();
    assert_eq!(
        node["graph"]["nodes"][0]["params"],
        json!({"action": {"Text": restart}, "mode": {"Text": "held"}}),
        "{node}"
    );

    call(
        "oxy_apply",
        json!({"commands": [{"op": "fit_collider", "entity": pad}]}),
    )
    .unwrap();
    let tree = call("oxy_scene", json!({"fields": ["bounds"]})).unwrap();
    let listed = &tree["objects"][0];
    assert_eq!(
        listed["collider_bounds"]["min"],
        listed["visual_bounds"]["min"]
    );
    assert_eq!(listed["collider_bounds"]["max"], json!([4.5, 0.9, -90.0]));

    // The other action on the key, in the summary.
    let summary = call("oxy_project", json!({})).unwrap();
    let action = summary["input_actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == restart.as_str())
        .unwrap()
        .clone();
    assert_eq!(action["shares_key_with"][0]["name"], "Voltar ao checkpoint");
    // A refused command is named by its 0-based index, in Portuguese.
    let error = call(
        "oxy_apply",
        json!({"commands": [
            {"op": "rename_entity", "entity": pad, "name": "Pouso"},
            {"op": "set_node_params", "entity": pad, "node": "nao-existe", "params": {}},
        ]}),
    )
    .unwrap_err();
    assert!(
        error.starts_with("Comando 1 (set_node_params, o 2º do lote): Nó nao-existe"),
        "{error}"
    );
    let error = call(
        "oxy_apply",
        json!({"commands": [{"op": "set_attribute", "entity": pad, "name": "vida",
                             "value": 3}]}),
    )
    .unwrap_err();
    assert!(error.contains("como {\"Number\":3}"), "{error}");
    // A parameter of any type keeps a plain text as text, though its default is a number.
    call(
        "oxy_apply",
        json!({"commands": [{"op": "add_node", "entity": pad, "operation": "attribute.set",
                             "params": {"attribute": "Checkpoint", "value": "Outro"}}]}),
    )
    .unwrap();
    let nodes = call(
        "oxy_entity",
        json!({"id": pad, "graph": "full", "fields": ["graph.nodes"]}),
    )
    .unwrap();
    assert_eq!(
        nodes["graph"]["nodes"][1]["params"]["value"],
        json!({"Text": "Outro"}),
        "{nodes}"
    );
    for text in [
        "fit_collider",
        "plain when oxy_catalog gives",
        "of type any (attribute.set",
        "two actions on one key",
    ] {
        assert!(APPLY_DESCRIPTION.contains(text), "{text}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Authoring helpers on files: logic laid out, colliders shaped like the piece and copies
/// reached by their originals in the batch that made them.
#[test]
fn files_lay_out_logic_fit_shaped_colliders_and_reach_copies() {
    let dir =
        std::env::temp_dir().join(format!("oxy-mcp-helpers-{}", oxy_core::document::new_id()));
    let file = dir.join(persistence::PROJECT_FILE);
    let project = editing::blank_project("Ajudas", SceneKind::ThreeD).unwrap();
    persistence::save_project(&file, &project).unwrap();
    let project_arg = dir.display().to_string();
    let mut tools = Tools::default();
    let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
        let mut args = json!({"project": project_arg});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        tools
            .call(tool, &args)
            .map(|output| serde_json::from_str(&output.text).unwrap())
    };
    let applied = call(
        "oxy_apply",
        json!({"commands": [
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Moeda"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Sphere"},
             "name": "Corpo", "parent": "$0"},
            {"op": "add_component", "entity": "$1", "component": "sensor3d"},
            {"op": "fit_collider", "entity": "$1", "shape": "auto"},
            {"op": "add_node", "entity": "$0", "operation": "event.scene_start"},
            {"op": "add_node", "entity": "$0", "operation": "debug.message",
             "params": {"message": "Moeda"}},
            {"op": "connect", "entity": "$0", "from_node": "$4", "from_port": "exec",
             "to_node": "$5", "to_port": "exec"},
            {"op": "duplicate_entities", "ids": ["$0"], "offset": [2, 0, 0], "count": 2},
            {"op": "set_node_params", "entity": "$7.1", "node": "$7.1@$5",
             "params": {"message": "Segunda moeda"}},
        ]}),
    )
    .unwrap();
    let second = applied["created"]["7"][1]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let graph = call(
        "oxy_entity",
        json!({"id": second, "graph": "full", "fields": ["graph.nodes"]}),
    )
    .unwrap();
    let nodes = graph["graph"]["nodes"].as_array().unwrap();
    assert_eq!(nodes[0]["position"], json!([0.0, 0.0]), "{graph}");
    assert_eq!(nodes[1]["position"], json!([260.0, 0.0]), "{graph}");
    assert_eq!(
        nodes[1]["params"]["message"],
        json!({"Text": "Segunda moeda"})
    );
    let body = applied["created"]["1"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let collider = call("oxy_entity", json!({"id": body, "fields": ["physics3d"]})).unwrap();
    assert_eq!(
        collider["physics3d"]["shape"],
        json!({"Sphere": {"radius": 0.5}}),
        "{collider}"
    );
    assert_eq!(collider["physics3d"]["sensor"], json!(true));
    let moeda = applied["created"]["0"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        "oxy_apply",
        json!({"commands": [{"op": "arrange_logic", "entity": moeda}]}),
    )
    .unwrap();
    let error = call(
        "oxy_apply",
        json!({"commands": [
            {"op": "duplicate_entities", "ids": [moeda]},
            {"op": "rename_entity", "entity": "$0@fantasma", "name": "X"},
        ]}),
    )
    .unwrap_err();
    assert!(
        error.starts_with("Comando 1 (rename_entity, o 2º do lote): \"$0@fantasma\"")
            && error.contains("não está entre o que o comando 0"),
        "{error}"
    );
    for text in [
        "\"$N@<id>\"",
        "\"$P@$S@<id>\" when save_model S saved it",
        "arrange_logic {entity, nodes?, split_shared_data?}",
        "laid out when the batch ends",
        "box|sphere|capsule|convex|mesh|auto",
        "a convex or mesh collider left at an object's old shape",
    ] {
        assert!(APPLY_DESCRIPTION.contains(text), "{text}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// The parkour build's frictions on files: scenes and clicks by name, summaries that name
/// what nodes name, who references an object and keyframes in degrees.
#[test]
fn files_take_scenes_and_clicks_by_name_and_read_names_and_references() {
    let dir = std::env::temp_dir().join(format!("oxy-mcp-names-{}", new_id()));
    let file = dir.join(persistence::PROJECT_FILE);
    let project = editing::blank_project("Nomes", SceneKind::ThreeD).unwrap();
    persistence::save_project(&file, &project).unwrap();
    let project_arg = dir.display().to_string();
    let mut tools = Tools::default();
    let mut call = |tool: &str, extra: Json| -> Result<Json, String> {
        let mut args = json!({"project": project_arg});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        tools
            .call(tool, &args)
            .map(|output| serde_json::from_str(&output.text).unwrap())
    };
    // The menu's Jogar opens the track, both named; the tool's scene is a name too.
    let applied = call(
        "oxy_apply",
        json!({"scene": "cena 3d", "commands": [
            {"op": "create_scene", "name": "Menu", "kind": "3d"},
            {"op": "set_start_scene", "scene": "menu"},
            {"op": "create_entity", "kind": {"type": "ui", "element": "Button"},
             "name": "Jogar", "scene": "Menu"},
            {"op": "add_node", "entity": "$2", "scene": "Menu", "operation": "event.click"},
            {"op": "add_node", "entity": "$2", "scene": "Menu", "operation": "action.scene",
             "params": {"scene": "CENA 3D"}},
            {"op": "connect", "entity": "$2", "scene": "Menu", "from_node": "$3",
             "from_port": "exec", "to_node": "$4", "to_port": "exec"},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Resultado"},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Controle"},
            {"op": "add_node", "entity": "$7", "operation": "action.component",
             "params": {"component": "visible", "enabled": false,
                        "target": {"Object": "$6"}}},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
             "name": "Disco"},
            {"op": "set_clip", "entity": "$9", "name": "Giro", "duration": 4.0, "tracks": [
                {"keyframes": [{"time": 0.0}, {"time": 1.0, "rotation": [0.0, 90.0, 0.0]}]}]},
            {"op": "rename_scene", "scene": "Cena 3D", "name": "Pista"},
        ]}),
    )
    .unwrap();
    let id = |command: &str| {
        applied["created"][command][0]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (menu, panel, control) = (id("0"), id("6"), id("7"));
    let saved = persistence::load_project(&file).unwrap();
    let track = saved.scenes[0].id.clone();
    assert_eq!(saved.start_scene, menu);
    let button = saved.scene(&menu).unwrap().entity(&id("2")).unwrap();
    assert_eq!(
        button.graph.nodes[1].text("scene"),
        track,
        "stored as the ID"
    );

    let tree = call("oxy_scene", json!({"scene": "MENU"})).unwrap();
    assert_eq!(tree["objects"][0]["name"], "Jogar");
    let read = call("oxy_entity", json!({"scene": "pista", "id": panel})).unwrap();
    assert_eq!(
        read["referenced_by"],
        json!([{"scene": {"id": track, "name": "Pista"}, "entity": control,
                "name": "Controle", "role": "action.component",
                "node": "action.component(visible → Resultado)", "param": "target"}])
    );
    let logic = call(
        "oxy_entity",
        json!({"scene": "Pista", "id": control, "fields": ["graph.nodes"]}),
    )
    .unwrap();
    assert_eq!(
        logic["graph"]["nodes"]["action.component(visible → Resultado)"]["params"]["target"],
        json!({"Object": panel, "name": "Resultado"})
    );
    let jump = call(
        "oxy_entity",
        json!({"scene": "Menu", "id": id("2"), "fields": ["graph.edges"]}),
    )
    .unwrap();
    assert_eq!(
        jump["graph"]["edges"],
        json!(["event.click.exec -> action.scene(Pista).exec"])
    );
    let clips = call(
        "oxy_entity",
        json!({"scene": "Pista", "id": id("9"), "fields": ["clips"]}),
    )
    .unwrap();
    let keyframes = &clips["clips"][0]["tracks"][0]["keyframes"];
    assert_eq!(keyframes[1]["rotation_degrees"], json!([0.0, 90.0, 0.0]));
    // The stored rotation stays in radians.
    let radians = keyframes[1]["transform"]["rotation"][1].as_f64().unwrap();
    assert!(
        (radians - std::f64::consts::FRAC_PI_2).abs() < 1e-4,
        "{radians}"
    );

    // A click by name, and one on an object of another scene.
    let report = call(
        "oxy_simulate",
        json!({"seconds": 1.0, "ui": false, "inputs": [
            {"type": "click", "at": 0.1, "entity": "resultado"},
            {"type": "click", "at": 0.2, "entity": "Jogar"},
        ], "until": {"scene_change": "pista"}}),
    )
    .unwrap();
    assert_eq!(report["stopped_at"]["reason"], "scene_change", "{report}");
    assert_eq!(report["stopped_at"]["time"], 0.2167);
    assert_eq!(
        report["logs"][0]["text"],
        "Clique ignorado: Resultado não está na cena atual (Menu)."
    );
    let report = call(
        "oxy_simulate",
        json!({"seconds": 0.1, "ui": false, "scene": "Pista"}),
    )
    .unwrap();
    assert_eq!(report["start_scene"], track);
    for (tool, args, expected) in [
        (
            "oxy_simulate",
            json!({"seconds": 1.0, "inputs": [{"type": "click", "at": 0.1,
                                                "entity": "Sair"}]}),
            "click: \"Sair\" não é o ID nem o nome de um objeto do projeto".to_owned(),
        ),
        (
            "oxy_scene",
            json!({"scene": "Fase 9"}),
            format!(
                "scene recebeu \"Fase 9\", que não é o ID nem o nome de uma cena do \
                 projeto. Cenas: [{{\"id\":\"{track}\",\"name\":\"Pista\"}},\
                 {{\"id\":\"{menu}\",\"name\":\"Menu\"}}]"
            ),
        ),
        (
            "oxy_apply",
            json!({"scene": "Menu", "commands": [{"op": "add_node", "entity": id("2"),
                   "operation": "value.scene", "params": {"scene": "Fase 9"}}]}),
            "O parâmetro scene do nó value.scene recebeu \"Fase 9\"".to_owned(),
        ),
    ] {
        let error = call(tool, args).unwrap_err();
        assert!(error.contains(&expected), "{tool}: {error}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn files_split_shared_logic() {
    let dir = std::env::temp_dir().join(format!("oxy-mcp-split-{}", new_id()));
    let project = editing::blank_project("Faixas", SceneKind::ThreeD).unwrap();
    persistence::save_project(&dir.join(persistence::PROJECT_FILE), &project).unwrap();
    let project_arg = dir.display().to_string();
    let mut tools = Tools::default();
    let mut call = |tool: &str, extra: Json| on_files(&mut tools, &project_arg, tool, extra);
    // Shared data gets a copy per lane, and disconnect takes links like connect.
    let logic = call(
        "oxy_apply",
        json!({"commands": [
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Contador"},
            {"op": "add_node", "entity": "$0", "operation": "attribute.get",
             "params": {"attribute": "Etapa"}},
            {"op": "add_node", "entity": "$0", "operation": "event.scene_start"},
            {"op": "add_node", "entity": "$0", "operation": "debug.message",
             "links": [["$2", "exec", "exec"], ["$1", "value", "value"]]},
            {"op": "add_node", "entity": "$0", "operation": "event.click"},
            {"op": "add_node", "entity": "$0", "operation": "debug.message",
             "links": [["$4", "exec", "exec"], ["$1", "value", "value"]]},
            {"op": "arrange_logic", "entity": "$0", "split_shared_data": true},
            {"op": "disconnect", "entity": "$0", "links": [
                ["$2", "exec", "$3", "exec"], ["$4", "exec", "$5", "exec"]]},
        ]}),
    )
    .unwrap();
    assert_eq!(logic["created"]["6"][0]["name"], "attribute.get");
    let counter = logic["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let graph = call(
        "oxy_entity",
        json!({"id": counter, "graph": "full", "fields": ["graph"]}),
    )
    .unwrap();
    assert_eq!(graph["graph"]["nodes"].as_array().unwrap().len(), 6);
    let edges = graph["graph"]["edges"].as_array().unwrap();
    let sources: HashSet<&str> = edges
        .iter()
        .map(|e| e["from_node"].as_str().unwrap())
        .collect();
    assert_eq!((edges.len(), sources.len()), (2, 2), "{graph}");

    for text in [
        "disconnect takes the same two forms",
        "split_shared_data: true",
        "names it and suggests split_shared_data",
        "wires arrange_logic left running across the logic",
    ] {
        assert!(APPLY_DESCRIPTION.contains(text), "{text}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
