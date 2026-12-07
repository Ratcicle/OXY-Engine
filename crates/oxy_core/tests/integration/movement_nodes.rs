//! What is only the nodes', and goes with them: how scripts move things is in
//! `movement_scripts.rs`.
use super::movement_scripts::{clean, fixture, ticks};
use glam::Vec3;
use oxy_core::{document::*, graph::*, runtime::Runtime};

fn node(op: &str, params: &[(&str, Value)]) -> Node {
    let mut n = Node::new(op, [0., 0.]);
    n.params
        .extend(params.iter().map(|(k, v)| ((*k).into(), v.clone())));
    n
}

fn wire(g: &mut Graph, a: &Node, out: &str, b: &Node, input: &str) {
    g.edges.push(Edge {
        from_node: a.id.clone(),
        from_port: out.into(),
        to_node: b.id.clone(),
        to_port: input.into(),
    });
}

fn set(attr: &str) -> Node {
    node("attribute.set", &[("attribute", Value::Text(attr.into()))])
}

#[test]
fn typed_vectors_execute_and_reject_mismatched_ports() {
    let (mut p, id) = fixture();
    let start = node("event.scene_start", &[]);
    let vector = node(
        "vector3.make",
        &[("x", Value::Number(3.)), ("y", Value::Number(4.))],
    );
    let math = node("vector3.math", &[]);
    let write = set("Direção");
    let e = p.scenes[0].entity_mut(&id).unwrap();
    e.attributes
        .insert("Direção".into(), Value::Vector3([0.; 3]));
    e.graph.nodes = vec![start.clone(), vector.clone(), math.clone(), write.clone()];
    wire(&mut e.graph, &start, "exec", &write, "exec");
    wire(&mut e.graph, &vector, "value", &math, "a");
    wire(&mut e.graph, &math, "normalized", &write, "value");
    validate_project(&p).unwrap();
    let r = Runtime::new(&p, &p.start_scene).unwrap();
    let actual = r.scene().entity(&id).unwrap().attributes["Direção"]
        .vector3()
        .unwrap();
    assert!(actual.abs_diff_eq(Vec3::new(0.6, 0.8, 0.), 1e-6));
    clean(&r);
    let object_ids = p.scenes[0].entities.iter().map(|e| e.id.clone()).collect();
    let e = p.scenes[0].entity_mut(&id).unwrap();
    let scalar = node("value.number", &[]);
    e.graph.nodes.push(scalar.clone());
    assert!(
        e.graph
            .connect(
                &Edge {
                    from_node: scalar.id,
                    from_port: "value".into(),
                    to_node: math.id,
                    to_port: "b".into()
                },
                &object_ids
            )
            .is_err()
    );
}

/// A character from the fixture, and a "Zona de queda" whose step logic teleports it into the
/// floor (occupied, no search) through `teleports` nodes; the first `read` of them give Sucesso
/// to a branch, the others are read by no one.
fn failing_teleports(teleports: usize, read: usize) -> (Project, Id, Vec<Node>) {
    let (mut p, id) = fixture();
    let mut zone = Entity::new("Zona de queda", None);
    let step = node("event.step", &[]);
    let mut nodes = vec![step.clone()];
    let mut previous = step.clone();
    let mut created = Vec::new();
    for i in 0..teleports {
        let teleport = node(
            "character.teleport",
            &[
                ("target", Value::Object(Some(id.clone()))),
                ("position", Value::Vector3([0., -0.5, 0.])),
            ],
        );
        wire(&mut zone.graph, &previous, "exec", &teleport, "exec");
        if i < read {
            let branch = node("condition.branch", &[]);
            wire(&mut zone.graph, &teleport, "success", &branch, "condition");
            nodes.push(branch);
        }
        nodes.push(teleport.clone());
        created.push(teleport.clone());
        previous = teleport;
    }
    zone.graph.nodes = nodes;
    p.scenes[0].entities.push(zone);
    validate_project(&p).unwrap();
    (p, id, created)
}

#[test]
fn an_unread_failure_is_logged_once_per_node_by_name() {
    let (p, id, _) = failing_teleports(2, 0);
    let mut r = Runtime::new(&p, &p.start_scene).unwrap();
    ticks(&mut r, 20);
    let line = "Zona de queda · Teleportar com segurança falhou: Destino ocupado; personagem \
                mantido na posição anterior.";
    // Two nodes, one line each, however often they fail.
    assert_eq!(
        r.logs.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
        [line, line]
    );
    assert!(r.character_state(&id).unwrap().position.y > 0.);
    // Read by a branch, a failure is the logic's to handle: nothing is logged.
    let (p, _, _) = failing_teleports(1, 1);
    let mut r = Runtime::new(&p, &p.start_scene).unwrap();
    ticks(&mut r, 5);
    clean(&r);
    // The same run and seed log the same lines in the same steps, and a restarted scene
    // does not tell them again.
    let (p, _, _) = failing_teleports(1, 0);
    let run = |restart: bool| {
        let mut r = Runtime::new(&p, &p.start_scene).unwrap();
        ticks(&mut r, 3);
        if restart {
            r.change_scene(&p.start_scene).unwrap();
        }
        ticks(&mut r, 3);
        let logs: Vec<_> = r.logs.iter().map(|l| l.text.clone()).collect();
        (logs, r.state_hash())
    };
    assert_eq!(run(false), run(false));
    assert_eq!(run(true).0, [line]);
}

#[test]
fn a_diagnostic_message_writes_the_value_it_is_given() {
    let (p, id, teleports) = failing_teleports(1, 0);
    let mut p = p;
    let zone = p.scenes[0]
        .entities
        .iter_mut()
        .find(|e| e.name == "Zona de queda")
        .unwrap();
    let reason = node(
        "debug.message",
        &[("message", Value::Text("Motivo".into()))],
    );
    let place = node("debug.message", &[("message", Value::Text(String::new()))]);
    let who = node("debug.message", &[("message", Value::Text("Quem".into()))]);
    let alone = node("debug.message", &[]);
    let at = node(
        "value.vector3",
        &[("value", Value::Vector3([1.5, -0., 2.]))],
    );
    let character = node(
        "value.object",
        &[("value", Value::Object(Some(id.clone())))],
    );
    let teleport = &teleports[0];
    wire(&mut zone.graph, teleport, "exec", &reason, "exec");
    wire(&mut zone.graph, teleport, "error", &reason, "value");
    wire(&mut zone.graph, &reason, "exec", &place, "exec");
    wire(&mut zone.graph, &at, "value", &place, "value");
    wire(&mut zone.graph, &place, "exec", &who, "exec");
    wire(&mut zone.graph, &character, "value", &who, "value");
    wire(&mut zone.graph, &who, "exec", &alone, "exec");
    zone.graph
        .nodes
        .extend([reason, place, who, alone, at, character]);
    validate_project(&p).unwrap();
    let mut r = Runtime::new(&p, &p.start_scene).unwrap();
    ticks(&mut r, 1);
    let name = &p.scenes[0].entity(&id).unwrap().name;
    let texts: Vec<&str> = r
        .logs
        .iter()
        .map(|line| line.text.split_once("] ").unwrap().1)
        .collect();
    // Wired to Motivo de recusa, the failure is read: no line of its own.
    assert_eq!(
        texts,
        [
            "Motivo: Destino ocupado; personagem mantido na posição anterior.",
            "(1.5; 0; 2)",
            &format!("Quem: {name}"),
            "Ação executada",
        ]
    );
}

#[test]
fn connected_null_object_does_not_fall_back_to_graph_owner() {
    let (mut p, id) = fixture();
    let start = node("event.scene_start", &[]);
    let null = node("value.object", &[]);
    let remove = node("action.remove", &[]);
    let e = p.scenes[0].entity_mut(&id).unwrap();
    e.graph.nodes = vec![start.clone(), null.clone(), remove.clone()];
    wire(&mut e.graph, &start, "exec", &remove, "exec");
    wire(&mut e.graph, &null, "value", &remove, "target");
    let r = Runtime::new(&p, &p.start_scene).unwrap();
    assert!(r.scene().entity(&id).is_some());
    assert_eq!(r.logs.len(), 1);
}

#[test]
fn published_movement_projects_have_camera_roots_and_explicit_targets() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let paths = (6..=12).map(|i| root.join(format!("guia/{i:02}-movimento-3d")));
    for path in paths {
        let p = oxy_core::persistence::load_project(&path).unwrap();
        for scene in &p.scenes {
            for e in &scene.entities {
                if let Some(rig) = &e.camera_rig {
                    assert!(
                        e.camera.is_some() && e.character3d.is_none() && e.parent.is_none(),
                        "{}",
                        path.display()
                    );
                    assert!(
                        rig.target
                            .as_deref()
                            .and_then(|id| scene.entity(id))
                            .is_some_and(|e| e.character3d.is_some())
                    );
                }
            }
        }
    }
}

#[test]
fn the_catalog_says_what_teleports_waits_and_inputs_do() {
    assert!(description("control.wait").contains("Um teleporte não cancela a espera"));
    let teleport = description("character.teleport");
    assert!(
        teleport.contains("Descarta os eventos do trajeto abandonado que ainda não executaram")
            && teleport.contains("A lógica que já começou, esperas incluídas, continua"),
        "{teleport}"
    );
    let input = description("event.input");
    assert!(
        input.contains("em todo objeto que tem o nó")
            && input.contains("num personagem 3D com as ações automáticas desligadas"),
        "{input}"
    );
    let write = Node::new("transform.write", [0.; 2]);
    assert_eq!(
        ["channel", "mode", "space"].map(|name| write.text(name)),
        ["position", "add", "local"]
    );
}
