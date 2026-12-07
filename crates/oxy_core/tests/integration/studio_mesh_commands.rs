//! mesh_edit, separate_piece and join_pieces as agents give them to oxy_apply: each edit leaves
//! the mesh the core call of the Estúdio makes, its new faces placed in the atlas as the Estúdio
//! places them; a batch is all or nothing, `{"from": N}` reads what an earlier command left
//! selected, and one undo step takes the mesh and the pixels back.
use glam::{Mat4, Vec3};
use oxy_core::{
    command,
    document::*,
    edit_history::CommandHistory,
    editing,
    geometry::{
        EditableMesh, Shading, atlas, bevel, cuts, dissolve, duplicate, edit, inset,
        merge::{self, Target},
        mirror::Axis,
        operations::{self, Output},
        proportional::{self, Falloff, Field, Motion, Reach},
        selection::{Mode, Selection},
        solidify,
    },
    painting::PaintImage,
    pieces::{self, Place},
    script::ScriptSources,
    studio::{
        mesh as studio_mesh,
        select::{Context, Spec},
    },
    texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};
use std::collections::HashMap;

fn run(project: &mut Project, images: &mut TextureCache, commands: Json) -> Result<Json, String> {
    let scene = project.scenes[0].id.clone();
    let parsed = command::parse(&commands)?;
    command::apply_and_report_with_scripts(
        project,
        images,
        &scene,
        &parsed,
        &ScriptSources::default(),
    )
    .map_err(|error| error.to_string())
}

fn apply(project: &mut Project, commands: Json) -> Result<Json, String> {
    run(project, &mut TextureCache::default(), commands)
}

fn named<'a>(project: &'a Project, name: &str) -> &'a Entity {
    project.scenes[0]
        .entities
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("{name}"))
}

fn named_mut<'a>(project: &'a mut Project, name: &str) -> &'a mut Entity {
    project.scenes[0]
        .entities
        .iter_mut()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("{name}"))
}

/// A 3D project with one ready-made shape of `kind`, named `name`.
fn with_shape(kind: &str, name: &str) -> Project {
    let mut project = editing::blank_project("Estúdio", SceneKind::ThreeD).unwrap();
    apply(
        &mut project,
        json!([{"op": "create_entity", "kind": {"type": "shape", "shape": kind}, "name": name}]),
    )
    .unwrap();
    project
}

/// The mesh the Estúdio edits `name` from and the selection `select` names on it.
fn source(
    project: &Project,
    name: &str,
    select: Option<&Json>,
) -> (EditableMesh, Option<Selection>) {
    let e = named(project, name);
    let mesh = studio_mesh::source(e).unwrap();
    let world = project.scenes[0].world_matrix(&e.id).unwrap();
    let selection = select.map(|spec| {
        Spec::parse(spec)
            .unwrap()
            .resolve(&mesh, &Context::new(&e.name, world))
            .unwrap()
    });
    (mesh, selection)
}

/// `output` with its new faces placed in the atlas of a piece without a texture.
fn placed(output: &Output) -> EditableMesh {
    atlas::allocate(&output.mesh, &output.new_faces, [512; 2], 1)
        .or_else(|_| atlas::allocate(&output.mesh, &output.new_faces, [512; 2], 2))
        .unwrap()
        .mesh
}

/// A mesh alone, with what is left of `selection` on it.
fn kept(mesh: EditableMesh, selection: Option<&Selection>) -> Output {
    let mut left = selection.cloned().unwrap_or_default();
    left.sanitize(&mesh);
    Output {
        mesh,
        selection: left,
        new_faces: Vec::new(),
    }
}

/// Runs mesh_edit on `name` and checks it leaves the mesh `core` makes from the source mesh
/// (placed in the atlas) and what `core` left selected; answers the report.
fn same_as_core(
    project: &mut Project,
    name: &str,
    select: Option<Json>,
    edit: Json,
    core: impl FnOnce(&EditableMesh, Option<&Selection>) -> Output,
) -> Json {
    let (mesh, selection) = source(project, name, select.as_ref());
    let expected = core(&mesh, selection.as_ref());
    let mut command = json!({"op": "mesh_edit", "entity": name, "edit": edit.clone()});
    if let Some(select) = select {
        command["select"] = select;
    }
    let report = apply(project, json!([command])).unwrap_or_else(|e| panic!("{edit}: {e}"));
    let e = named(project, name);
    assert_eq!(
        e.mesh.as_ref().expect("a mesh").data(),
        placed(&expected).data(),
        "{edit}"
    );
    assert!(e.primitive.is_none() && e.primitive_parameters.is_none());
    assert_eq!(e.dimensions, [1.; 3]);
    let left = &expected.selection;
    if left.mode != Mode::Object && !left.ids.is_empty() {
        assert_eq!(report["selections"]["0"]["ids"], json!(left.ids), "{edit}");
        assert_eq!(report["selections"]["0"]["entity"], json!(e.id), "{edit}");
    } else {
        assert!(report.get("selections").is_none(), "{edit}: {report}");
    }
    report
}

fn top() -> Json {
    json!({"mode": "face", "where": {"normal": [0, 1, 0]}})
}

/// The local normal of face `id` of `mesh`.
fn normal(mesh: &EditableMesh, id: u32) -> Vec3 {
    let prepared = mesh.prepared();
    prepared.face_normals[prepared.faces[&id]]
}

/// The edge of `mesh` joining `a` and `b`.
fn edge_between(mesh: &EditableMesh, a: u32, b: u32) -> u32 {
    mesh.data()
        .edges
        .iter()
        .find(|e| e.vertices == [a, b] || e.vertices == [b, a])
        .map(|e| e.id)
        .unwrap()
}

#[test]
fn extrude_is_the_core_extrusion_in_every_direction_and_space() {
    // Faces along their normal, a ready-made shape converted first.
    let mut project = with_shape("Cube", "Caixa");
    same_as_core(
        &mut project,
        "Caixa",
        Some(top()),
        json!({"type": "extrude", "distance": 0.5}),
        |mesh, s| {
            let s = s.unwrap();
            let delta = normal(mesh, s.ids[0]).normalize() * 0.5;
            inset::apply(mesh, s, 100., delta, false).unwrap()
        },
    );
    // Each face along its own normal, measured in the scene on a stretched piece.
    let mut project = with_shape("Cube", "Caixa");
    apply(
        &mut project,
        json!([{"op": "set_transform", "entity": "Caixa", "scale": [2, 1, 1]}]),
    )
    .unwrap();
    let world = project.scenes[0]
        .world_matrix(&named(&project, "Caixa").id)
        .unwrap();
    let two = json!({"any": [top(), {"mode": "face", "where": {"normal": [1, 0, 0]}}]});
    same_as_core(
        &mut project,
        "Caixa",
        Some(two),
        json!({"type": "extrude", "distance": 0.25, "space": "world", "per_face": true}),
        |mesh, s| {
            let s = s.unwrap();
            let directions: HashMap<u32, Vec3> = s
                .ids
                .iter()
                .map(|&id| {
                    let delta = inset::normal_delta(normal(mesh, id), world, 0.25, true).unwrap();
                    (id, delta)
                })
                .collect();
            inset::apply_directions(mesh, s, 100., &directions, true).unwrap()
        },
    );
    // Edges along an axis or a vector (normalized: distance is the length).
    for direction in [json!("y"), json!([0, 3, 0])] {
        let mut project = with_shape("Plane", "Chão");
        let (mesh, _) = source(&project, "Chão", None);
        let edge = mesh.data().edges[0].id;
        same_as_core(
            &mut project,
            "Chão",
            Some(json!({"mode": "edge", "ids": [edge]})),
            json!({"type": "extrude", "distance": 0.3, "direction": direction}),
            |mesh, s| operations::extrude(mesh, s.unwrap(), Vec3::Y * 0.3, false).unwrap(),
        );
    }
    // Edges have no normal of their own: the agent is told what to give.
    let mut project = with_shape("Cube", "Caixa");
    let error = apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Caixa", "select": {"mode": "edge", "all": true},
                "edit": {"type": "extrude", "distance": 0.3}}]),
    )
    .unwrap_err();
    assert!(error.contains("só as faces têm normal"), "{error}");
}

#[test]
fn inset_bevel_and_cuts_are_the_core_calls() {
    let mut project = with_shape("Cube", "Caixa");
    same_as_core(
        &mut project,
        "Caixa",
        Some(top()),
        json!({"type": "inset", "size": 60, "depth": 0.1}),
        |mesh, s| {
            let s = s.unwrap();
            let delta = normal(mesh, s.ids[0]).normalize() * 0.1;
            inset::apply(mesh, s, 60., delta, false).unwrap()
        },
    );
    let mut project = with_shape("Cube", "Caixa");
    let both = json!({"any": [top(), {"mode": "face", "where": {"normal": [0, -1, 0]}}]});
    same_as_core(
        &mut project,
        "Caixa",
        Some(both),
        json!({"type": "inset", "size": 50, "individual": true}),
        |mesh, s| {
            let s = s.unwrap();
            let directions = s.ids.iter().map(|&id| (id, Vec3::ZERO)).collect();
            inset::apply_directions(mesh, s, 50., &directions, true).unwrap()
        },
    );
    let mut project = with_shape("Cube", "Caixa");
    let (mesh, _) = source(&project, "Caixa", None);
    let edge = mesh.data().edges[0].id;
    let report = same_as_core(
        &mut project,
        "Caixa",
        Some(json!({"mode": "edge", "ids": [edge]})),
        json!({"type": "bevel", "width": 0.1, "segments": 3}),
        |mesh, s| bevel::apply(mesh, s.unwrap(), 0.1, 3).unwrap(),
    );
    // Both ends slide: nothing to tell.
    assert!(report.get("notes").is_none(), "{report}");
    // The inner arm of an L drawn as a plate: it slides on its convex end and steps on the
    // concave one, by strips.
    let mut project = editing::blank_project("Estúdio", SceneKind::ThreeD).unwrap();
    apply(
        &mut project,
        json!([{"op": "create_curve", "name": "L", "plane": {"view": "front"}, "closed": true,
                "points": [{"at": [0, 0], "corner": true}, {"at": [0.6, 0], "corner": true},
                           {"at": [0.6, 0.2], "corner": true}, {"at": [0.2, 0.2], "corner": true},
                           {"at": [0.2, 0.6], "corner": true}, {"at": [0, 0.6], "corner": true}],
                "shape": {"type": "plate", "thickness": 0.1}}]),
    )
    .unwrap();
    let (mesh, _) = source(&project, "L", None);
    let (min, max) = mesh.prepared().bounds.unwrap();
    let at = |x: f32, y: f32| Vec3::new(min.x + x, min.y + y, max.z);
    let near = |id: u32, p: Vec3| mesh.position(id).unwrap().distance(p) < 1e-4;
    let arm = mesh
        .data()
        .edges
        .iter()
        .find(|e| {
            let [a, b] = e.vertices;
            (near(a, at(0.6, 0.2)) && near(b, at(0.2, 0.2)))
                || (near(b, at(0.6, 0.2)) && near(a, at(0.2, 0.2)))
        })
        .expect("the inner arm")
        .id;
    let report = same_as_core(
        &mut project,
        "L",
        Some(json!({"mode": "edge", "ids": [arm]})),
        json!({"type": "bevel", "width": 0.02, "segments": 2}),
        |mesh, s| bevel::apply(mesh, s.unwrap(), 0.02, 2).unwrap(),
    );
    assert_eq!(report["selections"]["0"]["mode"], "face", "{report}");
    // The step on the concave corner is told, by the edge and the vertex as the mesh numbers
    // them, as the plan of the core tells it.
    let corner = mesh
        .data()
        .vertices
        .iter()
        .find(|v| near(v.id, at(0.2, 0.2)))
        .unwrap()
        .id;
    let arm_only = Selection {
        mode: Mode::Edge,
        ids: vec![arm],
        through: false,
    };
    let plan = bevel::plan(&mesh, &arm_only, 0.02, 2, None).unwrap();
    assert_eq!(
        plan.steps,
        vec![bevel::Step {
            edge: arm,
            vertex: corner,
            why: bevel::StepWhy::TurnsIn,
        }]
    );
    assert_eq!(
        report["notes"]["0"],
        json!([format!(
            "A aresta {arm} termina em degrau no vértice {corner}, porque a vizinha volta para \
             dentro; para um arredondamento contínuo, selecione também as arestas seguintes da \
             curva."
        )]),
        "{report}"
    );
    assert_eq!(
        studio_mesh::step_note(&plan.steps[0]),
        report["notes"]["0"][0]
    );
    let mut project = with_shape("Cube", "Caixa");
    let mut notes = Vec::new();
    let report = same_as_core(
        &mut project,
        "Caixa",
        None,
        json!({"type": "loop_cut", "edge": edge, "count": 2, "slide": 0.25}),
        |mesh, _| {
            let cut = cuts::loop_cut(mesh, edge, 2, 0.25).unwrap();
            notes = cut.notes;
            notes.extend(studio_mesh::loop_cut_note(mesh, edge, 2, 0.25));
            cut.output
        },
    );
    assert_eq!(report["notes"]["0"], json!(notes));
    // The knife across the top face, from the middle of one side to the middle of the other.
    let mut project = with_shape("Cube", "Caixa");
    let (mesh, selection) = source(&project, "Caixa", Some(&top()));
    let face = selection.unwrap().ids[0];
    let corners: Vec<u32> = mesh
        .face(face)
        .unwrap()
        .corners
        .iter()
        .map(|c| c.vertex)
        .collect();
    let (a, b) = (
        edge_between(&mesh, corners[0], corners[1]),
        edge_between(&mesh, corners[2], corners[3]),
    );
    same_as_core(
        &mut project,
        "Caixa",
        None,
        json!({"type": "knife", "segments": [{"face": face, "from": {"edge": a, "factor": 0.5},
                                              "to": {"edge": b, "factor": 0.5}}]}),
        |mesh, _| {
            let segment = cuts::Segment {
                face,
                from: cuts::Point {
                    edge: a,
                    factor: 0.5,
                },
                to: cuts::Point {
                    edge: b,
                    factor: 0.5,
                },
            };
            cuts::knife(mesh, &[segment]).unwrap().output
        },
    );
    // A cut names its own components: a select is refused, saying where they go.
    let error = apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Caixa", "select": top(),
                "edit": {"type": "loop_cut", "edge": edge}}]),
    )
    .unwrap_err();
    assert!(error.contains("a aresta vem em edit.edge"), "{error}");
}

#[test]
fn a_loop_cut_falls_where_its_rule_says_and_the_answer_tells_where() {
    // The pistol's slide: slide 0,5 on an edge from -0,0975 to 0,0975 fell at 0,475 of the half
    // edge, by a rule nobody had written: (i + 1 + 0,95 × slide) / (count + 1) of the edge from
    // its first vertex.
    let mut project = with_shape("Cube", "Ferrolho");
    named_mut(&mut project, "Ferrolho").dimensions = [0.195, 0.03, 0.028];
    let (mesh, _) = source(&project, "Ferrolho", None);
    let along_x = |mesh: &EditableMesh, id: u32| {
        let [a, b] = mesh.edge(id).unwrap().vertices;
        let (a, b) = (mesh.position(a).unwrap(), mesh.position(b).unwrap());
        ((b - a).normalize().x.abs() > 0.99).then_some((a, b))
    };
    let edge = mesh
        .data()
        .edges
        .iter()
        .find(|e| along_x(&mesh, e.id).is_some())
        .unwrap()
        .id;
    let (a, b) = along_x(&mesh, edge).unwrap();
    assert!((a.x.abs() - 0.0975).abs() < 1e-6 && (b.x + a.x).abs() < 1e-6);
    let [first, second] = mesh.edge(edge).unwrap().vertices;
    for (slide, part) in [(0.5, 0.7375), (1., 0.975), (-1., 0.025), (0., 0.5)] {
        assert!(
            (cuts::loop_cut_factor(0, 1, slide) - part).abs() < 1e-6,
            "{slide}"
        );
    }
    let report = apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Ferrolho",
                "edit": {"type": "loop_cut", "edge": edge, "count": 1, "slide": 0.5}}]),
    )
    .unwrap();
    assert_eq!(
        report["notes"]["0"],
        json!([format!(
            "O corte cruza a aresta {edge} a 73,75% do caminho do vértice {first} ao vértice \
             {second}"
        )])
    );
    let cut = named(&project, "Ferrolho").mesh.clone().unwrap();
    let old: Vec<u32> = mesh.data().vertices.iter().map(|v| v.id).collect();
    let expected = a.x + 0.7375 * (b.x - a.x);
    let new: Vec<&oxy_core::geometry::Vertex> = cut
        .data()
        .vertices
        .iter()
        .filter(|v| !old.contains(&v.id))
        .collect();
    assert_eq!(new.len(), 4);
    for v in new {
        assert!(
            (v.position[0] - expected).abs() < 1e-6,
            "{:?} {expected}",
            v.position
        );
    }
    // Several cuts are listed; many, by the first, the last and the step.
    assert_eq!(
        studio_mesh::loop_cut_note(&mesh, edge, 3, 0.).unwrap(),
        format!(
            "Os 3 cortes cruzam a aresta {edge} a 25%, 50% e 75% do caminho do vértice {first} ao \
             vértice {second}"
        )
    );
    assert_eq!(
        studio_mesh::loop_cut_note(&mesh, edge, 19, 0.).unwrap(),
        format!(
            "Os 19 cortes cruzam a aresta {edge} de 5% a 95% do caminho do vértice {first} ao \
             vértice {second}, um a cada 5%"
        )
    );
}

#[test]
fn welds_copies_and_face_edits_are_the_core_calls() {
    let mut project = with_shape("Cube", "Caixa");
    let (mesh, _) = source(&project, "Caixa", None);
    let edge = mesh.data().edges[0].id;
    let report = same_as_core(
        &mut project,
        "Caixa",
        Some(json!({"mode": "edge", "ids": [edge]})),
        json!({"type": "merge", "at": "first"}),
        |mesh, s| {
            merge::apply(mesh, s.unwrap(), Target::First)
                .unwrap()
                .output
        },
    );
    assert_eq!(report["notes"]["0"], json!(["2 vértices mesclados em 1"]));
    type Core = fn(&EditableMesh, Option<&Selection>) -> Output;
    let cases: [(Json, Core); 5] = [
        (json!({"type": "duplicate"}), |m, s| {
            duplicate::apply(m, s.unwrap()).unwrap()
        }),
        (json!({"type": "flip"}), |m, s| {
            operations::flip(m, s.unwrap()).unwrap()
        }),
        (json!({"type": "triangulate"}), |m, s| {
            kept(edit::triangulate(m, s.unwrap()).unwrap(), s)
        }),
        (json!({"type": "delete"}), |m, s| Output {
            mesh: edit::delete(m, s.unwrap(), true).unwrap(),
            selection: Selection::default(),
            new_faces: Vec::new(),
        }),
        (json!({"type": "delete", "keep_edges": false}), |m, s| {
            Output {
                mesh: edit::delete(m, s.unwrap(), false).unwrap(),
                selection: Selection::default(),
                new_faces: Vec::new(),
            }
        }),
    ];
    for (edit, core) in cases {
        let mut project = with_shape("Cube", "Caixa");
        same_as_core(&mut project, "Caixa", Some(top()), edit, core);
    }
    // Dissolving the edges a loop cut made gives the cube back.
    let mut project = with_shape("Cube", "Caixa");
    apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Caixa",
                "edit": {"type": "loop_cut", "edge": edge}}]),
    )
    .unwrap();
    let cut = named(&project, "Caixa").mesh.clone().unwrap();
    let old: Vec<u32> = mesh.data().vertices.iter().map(|v| v.id).collect();
    let around: Vec<u32> = cut
        .data()
        .edges
        .iter()
        .filter(|e| e.vertices.iter().all(|v| !old.contains(v)))
        .map(|e| e.id)
        .collect();
    same_as_core(
        &mut project,
        "Caixa",
        Some(json!({"mode": "edge", "ids": around})),
        json!({"type": "dissolve"}),
        |mesh, s| dissolve::apply(mesh, s.unwrap()).unwrap(),
    );
    assert_eq!(
        named(&project, "Caixa")
            .mesh
            .as_ref()
            .unwrap()
            .data()
            .faces
            .len(),
        6
    );
    // A face made again where one was deleted, from its corners in order.
    let mut project = with_shape("Cube", "Caixa");
    let (mesh, selection) = source(&project, "Caixa", Some(&top()));
    let corners: Vec<u32> = mesh
        .face(selection.unwrap().ids[0])
        .unwrap()
        .corners
        .iter()
        .map(|c| c.vertex)
        .collect();
    apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Caixa", "select": top(),
                "edit": {"type": "delete"}}]),
    )
    .unwrap();
    same_as_core(
        &mut project,
        "Caixa",
        Some(json!({"mode": "vertex", "ids": corners})),
        json!({"type": "create"}),
        |mesh, s| operations::create(mesh, s.unwrap()).unwrap(),
    );
    // Copies welded back: by distance over the whole mesh, without a select.
    let mut project = with_shape("Cube", "Caixa");
    apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Caixa", "select": {"mode": "face", "all": true},
                "edit": {"type": "duplicate"}}]),
    )
    .unwrap();
    let report = same_as_core(
        &mut project,
        "Caixa",
        None,
        json!({"type": "merge_by_distance", "distance": 0.001}),
        |mesh, _| {
            let whole = Selection::default();
            merge::by_distance(mesh, &whole, 0.001).unwrap().output
        },
    );
    assert_eq!(report["notes"]["0"], json!(["16 vértices mesclados em 8"]));
}

#[test]
fn a_folded_face_swaps_its_diagonal_after_a_vertex_moves() {
    let mut project = with_shape("Cube", "Caixa");
    let (mesh, selection) = source(&project, "Caixa", Some(&top()));
    let face = selection.unwrap().ids[0];
    let corner = mesh.face(face).unwrap().corners[0].vertex;
    same_as_core(
        &mut project,
        "Caixa",
        Some(json!({"mode": "vertex", "ids": [corner]})),
        json!({"type": "transform", "move": [0, 0.3, 0]}),
        |mesh, s| {
            let moved =
                edit::transform(mesh, s.unwrap(), Mat4::from_translation(Vec3::Y * 0.3)).unwrap();
            kept(moved, s)
        },
    );
    same_as_core(
        &mut project,
        "Caixa",
        Some(json!({"mode": "face", "ids": [face]})),
        json!({"type": "swap_diagonal"}),
        |mesh, s| kept(edit::swap_diagonal(mesh, s.unwrap()).unwrap(), s),
    );
}

#[test]
fn transform_scales_turns_and_moves_as_the_gizmo_does() {
    // Scale then rotate about the pivot, in the scene, as two gestures.
    let mut project = with_shape("Cube", "Caixa");
    apply(
        &mut project,
        json!([{"op": "set_transform", "entity": "Caixa", "position": [1, 2, 3],
                "scale": [2, 1, 1]}]),
    )
    .unwrap();
    named_mut(&mut project, "Caixa").transform.pivot = [0.5, 0., 0.];
    let world = project.scenes[0]
        .world_matrix(&named(&project, "Caixa").id)
        .unwrap();
    same_as_core(
        &mut project,
        "Caixa",
        Some(top()),
        json!({"type": "transform", "scale": [1.5, 1, 1], "rotate": [0, 45, 0],
               "about": "pivot", "space": "world"}),
        |mesh, s| {
            let s = s.unwrap();
            let center = world.transform_point3(Vec3::new(0.5, 0., 0.));
            let mut current = mesh.clone();
            for motion in [
                Motion::Scale {
                    center,
                    factor: Vec3::new(1.5, 1., 1.),
                },
                Motion::Rotate {
                    center,
                    degrees: Vec3::new(0., 45., 0.),
                },
            ] {
                let delta = world.inverse() * motion.at(1.) * world;
                current = edit::transform(&current, s, delta).unwrap();
            }
            kept(current, Some(s))
        },
    );
    // A move with the edição proporcional takes the vertices around along.
    let mut project = with_shape("Plane", "Chão");
    apply(
        &mut project,
        json!([{"op": "set_shape", "entity": "Chão", "parameters": {"plane_divisions": [8, 8]}}]),
    )
    .unwrap();
    let (mesh, _) = source(&project, "Chão", None);
    let middle = mesh
        .data()
        .vertices
        .iter()
        .min_by(|a, b| {
            Vec3::from(a.position)
                .length()
                .total_cmp(&Vec3::from(b.position).length())
        })
        .unwrap()
        .id;
    let mut taken = 0;
    let report = same_as_core(
        &mut project,
        "Chão",
        Some(json!({"mode": "vertex", "ids": [middle]})),
        json!({"type": "transform", "move": [0, 0.2, 0],
               "proportional": {"radius": 0.4, "falloff": "round"}}),
        |mesh, s| {
            let s = s.unwrap();
            let reach = Reach {
                radius: 0.4,
                falloff: Falloff::Round,
                connected: false,
            };
            let field = Field::new(mesh, Mat4::IDENTITY);
            let weights = proportional::weights(mesh, &field, s, reach, None).unwrap();
            taken = weights.affected();
            let moved = proportional::transform(
                mesh,
                &weights,
                Motion::Move(Vec3::Y * 0.2),
                Mat4::IDENTITY,
            )
            .unwrap();
            kept(moved, Some(s))
        },
    );
    assert!(taken > 0);
    assert_eq!(
        report["notes"]["0"],
        json!([format!(
            "A edição proporcional levou junto {taken} vértices além dos selecionados"
        )])
    );
    // Nothing to do is refused, and so is a radius out of range.
    for (edit, said) in [
        (
            json!({"type": "transform"}),
            "transform precisa de move, rotate ou scale",
        ),
        (
            json!({"type": "transform", "move": [0, 1, 0], "proportional": {"radius": 500}}),
            "O raio vai de 0,01 m a 100 m",
        ),
    ] {
        let error = apply(
            &mut project,
            json!([{"op": "mesh_edit", "entity": "Chão",
                    "select": {"mode": "vertex", "ids": [middle]}, "edit": edit}]),
        )
        .unwrap_err();
        assert!(error.contains(said), "{error}");
    }
}

#[test]
fn mirror_solidify_and_shading_work_on_the_whole_mesh() {
    // Across the pivot, as Espelhar geometria. With the piece on one side of the plane the
    // halves are welded without asking, as the card opens there.
    let mut project = with_shape("Cube", "Caixa");
    named_mut(&mut project, "Caixa").transform.pivot = [0.5, 0., 0.];
    let report = same_as_core(
        &mut project,
        "Caixa",
        None,
        json!({"type": "mirror", "axis": "x"}),
        |mesh, _| studio_mesh::mirror_about(mesh, Axis::X, true, 0.5).unwrap(),
    );
    assert!(report.get("notes").is_none(), "{report}");
    // A new shape is centred on its pivot, across the plane: without `weld` the copy comes as a
    // shell of its own, and the answer says so.
    let mut project = with_shape("Cube", "Caixa");
    let report = same_as_core(
        &mut project,
        "Caixa",
        None,
        json!({"type": "mirror", "axis": "x"}),
        |mesh, _| studio_mesh::mirror_about(mesh, Axis::X, false, 0.).unwrap(),
    );
    assert_eq!(
        report["notes"]["0"],
        json!([studio_mesh::MIRROR_NOT_WELDED])
    );
    // Asked for there, the weld is refused with what to do, wherever the plane was put across
    // the piece; with the plane on its border it is the weld of the card.
    for about in [json!("pivot"), json!("origin"), json!(0.2)] {
        let mut project = with_shape("Cube", "Caixa");
        let before = project.clone();
        let error = apply(
            &mut project,
            json!([{"op": "mesh_edit", "entity": "Caixa",
                    "edit": {"type": "mirror", "axis": "x", "weld": true, "about": about}}]),
        )
        .unwrap_err();
        for said in ["de um lado só do plano do espelho", "desligue a solda"] {
            assert!(error.contains(said), "{about}: {error}");
        }
        // Through the pivot, moving it is the way; by the origin or a number, `about` is.
        if about == "pivot" {
            assert!(error.contains("pivô"), "{about}: {error}");
        } else {
            assert!(
                error.contains(studio_mesh::MIRROR_CROSSES_ABOUT),
                "{about}: {error}"
            );
            assert!(
                error.contains("about") && !error.contains("pivô"),
                "{error}"
            );
        }
        assert!(project == before, "{about}");
    }
    let mut project = with_shape("Cube", "Caixa");
    let report = same_as_core(
        &mut project,
        "Caixa",
        None,
        json!({"type": "mirror", "axis": "x", "weld": true, "about": -0.5}),
        |mesh, _| studio_mesh::mirror_about(mesh, Axis::X, true, -0.5).unwrap(),
    );
    assert!(report.get("notes").is_none(), "{report}");
    let mut project = with_shape("Cube", "Caixa");
    same_as_core(
        &mut project,
        "Caixa",
        None,
        json!({"type": "mirror", "axis": "z", "weld": false, "about": -2}),
        |mesh, _| studio_mesh::mirror_about(mesh, Axis::Z, false, -2.).unwrap(),
    );
    let mut project = with_shape("Plane", "Chão");
    same_as_core(
        &mut project,
        "Chão",
        None,
        json!({"type": "solidify", "thickness": 0.05}),
        |mesh, _| solidify::apply(mesh, &Selection::default(), 0.05).unwrap(),
    );
    let mut project = with_shape("Sphere", "Bola");
    same_as_core(
        &mut project,
        "Bola",
        None,
        json!({"type": "set_shading", "shading": "smooth"}),
        |mesh, _| kept(mesh.with_shading(Shading::Smooth).unwrap(), None),
    );
    assert_eq!(
        named(&project, "Bola")
            .mesh
            .as_ref()
            .unwrap()
            .data()
            .shading,
        Shading::Smooth
    );
    // An edit of the whole mesh refuses a selection; one that needs it asks for it.
    for (select, edit, said) in [
        (
            Some(top()),
            json!({"type": "mirror", "axis": "x"}),
            "vale para a malha inteira",
        ),
        (
            None,
            json!({"type": "flip"}),
            "mesh_edit flip precisa de select",
        ),
    ] {
        let mut command = json!({"op": "mesh_edit", "entity": "Bola", "edit": edit});
        if let Some(select) = select {
            command["select"] = select;
        }
        let error = apply(&mut project, json!([command])).unwrap_err();
        assert!(error.contains(said), "{error}");
    }
    // A group has no mesh to edit.
    let error = apply(
        &mut project,
        json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Grupo"},
            {"op": "mesh_edit", "entity": "Grupo", "edit": {"type": "flip"}, "select": top()},
        ]),
    )
    .unwrap_err();
    assert!(error.contains("Grupo não tem forma própria"), "{error}");
}

/// A cube painted on a texture `side` pixels wide, its pixels in `images`.
fn painted(side: u32) -> (Project, TextureCache, Id) {
    let mut project = with_shape("Cube", "Caixa");
    let texture = new_id();
    project.assets.push(Asset {
        id: texture.clone(),
        name: "Pele".into(),
        path: "Pele.png".into(),
        kind: AssetKind::Texture,
        model: None,
    });
    named_mut(&mut project, "Caixa").material.texture = Some(texture.clone());
    // As the editor keeps them: knowing the project's textures.
    let mut images = TextureCache::default();
    images.configure(std::path::Path::new("."), &project);
    let mut image = PaintImage::new(side, side, [40, 90, 200, 255]).unwrap();
    image.set_pixel(1, 2, [250, 10, 10, 255]);
    images.insert(texture.clone(), image);
    // As read from its PNG: nothing to save.
    images.mark_saved();
    (project, images, texture)
}

/// An unwrap carries the paint with the faces and leaves their old places transparent: an
/// extrude that gets its walls there says so, naming them.
#[test]
fn new_faces_on_a_transparent_part_of_the_texture_are_told() {
    let extrude = json!({"op": "mesh_edit", "entity": "Caixa", "select": top(),
                         "edit": {"type": "extrude", "distance": 0.5}});
    for carry in [true, false] {
        let (mut project, mut images, texture) = painted(128);
        let unwrap = json!({"op": "uv_edit", "entity": "Caixa", "carry_paint": carry,
                            "edit": {"type": "unwrap", "angle": 90, "density": 24}});
        let report = run(&mut project, &mut images, json!([unwrap, extrude.clone()])).unwrap();
        if !carry {
            assert!(report["notes"].get("1").is_none(), "{report}");
            continue;
        }
        let note = report["notes"]["1"][0].as_str().expect("the note");
        assert!(
            note.starts_with(
                "4 faces novas de Caixa ficaram numa parte transparente da textura e não aparecem"
            ),
            "{note}"
        );
        // The select the note gives paints them.
        let select = &note[note.find('{').unwrap()..=note.rfind('}').unwrap()];
        let select: Json = serde_json::from_str(select).unwrap();
        assert_eq!(select["ids"].as_array().unwrap().len(), 4);
        let fill = json!({"op": "paint", "entity": "Caixa", "steps": [
            {"type": "fill_faces", "select": select, "color": "#FF0000"}]});
        run(&mut project, &mut images, json!([fill])).unwrap();
        let image = images.get(&texture).unwrap();
        let red = image
            .pixels
            .chunks_exact(4)
            .filter(|p| **p == [255, 0, 0, 255]);
        assert!(red.count() > 100);
    }
}

/// The inset of the top face that needs room for its walls, and a texture side on which that
/// room is only there twice as large.
fn walls() -> (Json, u32) {
    let edit = json!({"type": "inset", "size": 70, "depth": 0.2});
    let project = with_shape("Cube", "Caixa");
    let (mesh, selection) = source(&project, "Caixa", Some(&top()));
    let s = selection.unwrap();
    let output = inset::apply(
        &mesh,
        &s,
        70.,
        normal(&mesh, s.ids[0]).normalize() * 0.2,
        false,
    )
    .unwrap();
    let side = [16, 32, 64, 128, 256, 512]
        .into_iter()
        .find(|&side| {
            atlas::allocate(&output.mesh, &output.new_faces, [side; 2], 1).is_err()
                && atlas::allocate(&output.mesh, &output.new_faces, [side; 2], 2).is_ok()
        })
        .expect("a texture that has to grow");
    (edit, side)
}

#[test]
fn a_texture_grows_only_when_the_agent_allows_it() {
    let (edit, side) = walls();
    let (mut project, mut images, texture) = painted(side);
    let original = images.get(&texture).unwrap().clone();
    let (before, images_before) = (project.clone(), images.clone());
    let command = json!({"op": "mesh_edit", "entity": "Caixa", "select": top(), "edit": edit});
    let error = run(&mut project, &mut images, json!([command.clone()])).unwrap_err();
    assert!(
        error.contains("não cabem na textura Pele")
            && error.contains("grow_texture: true")
            && error.contains(&format!("({}×{})", side * 2, side * 2))
            && error.contains("Pele — atlas ampliado"),
        "{error}"
    );
    assert_eq!(project, before);
    assert!(images == images_before);
    // Allowed: the piece paints on a copy twice as large; the original stays as it was.
    let (mesh, selection) = source(&project, "Caixa", Some(&top()));
    let s = selection.unwrap();
    let output = inset::apply(
        &mesh,
        &s,
        70.,
        normal(&mesh, s.ids[0]).normalize() * 0.2,
        false,
    )
    .unwrap();
    let mut grown = command;
    grown["grow_texture"] = json!(true);
    let report = run(&mut project, &mut images, json!([grown])).unwrap();
    let created = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let caixa = named(&project, "Caixa");
    assert_eq!(caixa.material.texture.as_deref(), Some(created.as_str()));
    assert_eq!(
        caixa.mesh.as_ref().unwrap().data(),
        atlas::allocate(&output.mesh, &output.new_faces, [side; 2], 2)
            .unwrap()
            .mesh
            .data()
    );
    let asset = project.asset(&created).unwrap();
    assert_eq!(asset.name, "Pele — atlas ampliado");
    assert_eq!(asset.kind, AssetKind::Texture);
    assert_eq!(
        images.get(&created).unwrap(),
        &studio_mesh::expand_image(&original).unwrap()
    );
    assert_eq!(images.get(&texture).unwrap(), &original);
    assert!(
        report["notes"]["0"][0]
            .as_str()
            .unwrap()
            .contains("Caixa passou a usar a textura Pele — atlas ampliado"),
        "{report}"
    );
    // An edit that makes no face needs no room: it reads no pixel and grows nothing, even
    // when allowed.
    let (mut project, _, texture) = painted(side);
    let report = apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Caixa", "select": top(),
                "edit": {"type": "flip"}, "grow_texture": true}]),
    )
    .unwrap();
    assert!(report["created"].get("0").is_none(), "{report}");
    assert_eq!(
        named(&project, "Caixa").material.texture.as_deref(),
        Some(texture.as_str())
    );
    // Without its pixels at hand the size cannot be read: the agent is told, by the texture's
    // name and never its ID.
    let (mut project, _, _) = painted(side);
    let error = apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Caixa", "select": top(), "edit": edit}]),
    )
    .unwrap_err();
    assert_eq!(
        error,
        "Comando 0 (mesh_edit, o 1º do lote): Os pixels da textura Pele não estão \
         disponíveis. Nada foi alterado."
    );
}

#[test]
fn pieces_without_their_pixels_name_the_texture_and_never_its_id() {
    let (mut project, _, texture) = painted(64);
    apply(
        &mut project,
        json!([{"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                "name": "Outra"}]),
    )
    .unwrap();
    let error = apply(
        &mut project,
        json!([{"op": "separate_piece", "entity": "Caixa", "select": top()}]),
    )
    .unwrap_err();
    assert_eq!(
        error,
        "Comando 0 (separate_piece, o 1º do lote): Os pixels da textura Pele não estão \
         disponíveis. Nada foi alterado."
    );
    let error = apply(
        &mut project,
        json!([{"op": "join_pieces", "ids": ["Caixa", "Outra"]}]),
    )
    .unwrap_err();
    assert_eq!(
        error,
        "Comando 0 (join_pieces, o 1º do lote): Os pixels da textura Pele, de Caixa, não estão \
         disponíveis. Nada foi alterado."
    );
    // A texture the project lost is not named by its ID either.
    let (edit, side) = walls();
    let (mut project, _, _) = painted(side);
    project.assets.retain(|asset| asset.id != texture);
    let error = apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Caixa", "select": top(), "edit": edit}]),
    )
    .unwrap_err();
    assert!(!error.contains(&texture), "{error}");
}

#[test]
fn separate_and_join_are_refused_on_2d_shapes() {
    let mut flat = editing::blank_project("Plano", SceneKind::TwoD).unwrap();
    apply(
        &mut flat,
        json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Rectangle"}, "name": "A"},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Rectangle"}, "name": "B"},
        ]),
    )
    .unwrap();
    let before = flat.clone();
    let refused = "Separar e unir peças são ferramentas do Estúdio, só nas cenas 3D";
    for command in [
        json!({"op": "join_pieces", "ids": ["A", "B"]}),
        json!({"op": "separate_piece", "entity": "A",
               "select": {"mode": "face", "all": true}}),
    ] {
        let error = apply(&mut flat, json!([command])).unwrap_err();
        assert!(error.contains(refused), "{error}");
        assert_eq!(flat, before);
    }
    // A flat shape in a 3D scene is refused as convert_to_mesh refuses it.
    let mut project = with_shape("Cube", "Caixa");
    apply(
        &mut project,
        json!([{"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                "name": "Placa"}]),
    )
    .unwrap();
    named_mut(&mut project, "Placa").primitive = Some(Primitive::Rectangle);
    let before = project.clone();
    for command in [
        json!({"op": "join_pieces", "ids": ["Caixa", "Placa"]}),
        json!({"op": "separate_piece", "entity": "Placa",
               "select": {"mode": "face", "all": true}}),
    ] {
        let error = apply(&mut project, json!([command])).unwrap_err();
        assert!(
            error.contains("Placa é uma forma 2D")
                && error.contains("só as formas 3D viram malha editável"),
            "{error}"
        );
        assert_eq!(project, before);
    }
}

#[test]
fn a_box_collider_left_behind_by_a_mesh_is_told() {
    let boxed = || {
        let mut project = with_shape("Cube", "Caixa");
        apply(
            &mut project,
            json!([
                {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                 "name": "Outra", "position": [0, 3, 0]},
                {"op": "add_component", "entity": "Caixa", "component": "collider3d"},
                {"op": "fit_collider", "entity": "Caixa"},
            ]),
        )
        .unwrap();
        project
    };
    let warned = |report: &Json| {
        let warnings = report["warnings"].to_string();
        warnings.contains("o colisor de caixa continua com [1, 1, 1]")
    };
    // Extruding the top a metre makes the cube 2 m tall.
    let mut project = boxed();
    let report = apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Caixa", "select": top(),
                "edit": {"type": "extrude", "distance": 1}}]),
    )
    .unwrap();
    let id = named(&project, "Caixa").id.clone();
    assert!(
        report["warnings"]
            .to_string()
            .contains(&format!("Caixa ({id}) agora mede [1, 2, 1]")),
        "{report}"
    );
    assert!(warned(&report), "{report}");
    // An edit that keeps the bounds says nothing.
    let mut project = boxed();
    let report = apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Caixa", "select": top(),
                "edit": {"type": "flip"}}]),
    )
    .unwrap();
    assert!(report.get("warnings").is_none(), "{report}");
    // Joining takes the other cube's geometry into the first.
    let mut project = boxed();
    let report = apply(
        &mut project,
        json!([{"op": "join_pieces", "ids": ["Caixa", "Outra"]}]),
    )
    .unwrap();
    assert!(warned(&report), "{report}");
    // Separating the extruded part of a cube 2 m tall, its box fitted, leaves it 1 m tall.
    let mut project = boxed();
    apply(
        &mut project,
        json!([
            {"op": "mesh_edit", "entity": "Caixa", "select": top(),
             "edit": {"type": "extrude", "distance": 1}},
            {"op": "fit_collider", "entity": "Caixa"},
        ]),
    )
    .unwrap();
    let report = apply(
        &mut project,
        json!([{"op": "separate_piece", "entity": "Caixa",
                "select": {"mode": "face",
                           "where": {"box": {"min": [-1, 0.6, -1], "max": [1, 2, 1]}}}}]),
    )
    .unwrap();
    let warnings = report["warnings"].to_string();
    assert!(
        warnings.contains("agora mede [1, 1, 1], mas o colisor de caixa continua com [1, 2, 1]"),
        "{report}"
    );
}

#[test]
fn a_failing_batch_of_mesh_edits_leaves_the_project_and_images_as_they_were() {
    let (edit, side) = walls();
    let (mut project, mut images, texture) = painted(side);
    let pixels = images.buffer_identity(&texture);
    let (before, images_before) = (project.clone(), images.clone());
    let error = run(
        &mut project,
        &mut images,
        json!([
            {"op": "mesh_edit", "entity": "Caixa", "select": top(), "edit": edit,
             "grow_texture": true},
            {"op": "mesh_edit", "entity": "Caixa", "select": {"mode": "face", "ids": [9999]},
             "edit": {"type": "flip"}},
        ]),
    )
    .unwrap_err();
    assert!(
        error.starts_with("Comando 1 (mesh_edit, o 2º do lote)")
            && error.contains("A face 9999 não existe na malha de Caixa"),
        "{error}"
    );
    assert_eq!(project, before);
    assert!(images == images_before);
    assert_eq!(images.len(), images_before.len());
    assert_eq!(images.buffer_identity(&texture), pixels);
}

#[test]
fn from_reads_what_an_earlier_command_left_on_the_same_object() {
    let mut project = with_shape("Cube", "Caixa");
    apply(
        &mut project,
        json!([{"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                "name": "Outra"}]),
    )
    .unwrap();
    let (mesh, selection) = source(&project, "Caixa", Some(&top()));
    let s = selection.unwrap();
    // Extrude the top, then extrude what that left selected (the new cap) once more.
    let first = inset::apply(
        &mesh,
        &s,
        100.,
        normal(&mesh, s.ids[0]).normalize() * 0.5,
        false,
    )
    .unwrap();
    let mesh1 = placed(&first);
    let cap = first.selection.clone();
    let second = inset::apply(
        &mesh1,
        &cap,
        100.,
        normal(&mesh1, cap.ids[0]).normalize() * 0.25,
        false,
    )
    .unwrap();
    let report = apply(
        &mut project,
        json!([
            {"op": "mesh_edit", "entity": "Caixa", "select": top(),
             "edit": {"type": "extrude", "distance": 0.5}},
            {"op": "mesh_edit", "entity": "Caixa", "select": {"from": 0},
             "edit": {"type": "extrude", "distance": 0.25}},
        ]),
    )
    .unwrap();
    assert_eq!(
        named(&project, "Caixa").mesh.as_ref().unwrap().data(),
        placed(&second).data()
    );
    assert_eq!(report["selections"]["0"]["ids"], json!(cap.ids));
    assert_eq!(
        report["selections"]["1"]["ids"],
        json!(second.selection.ids)
    );
    // Another object's selection, or a command that left none, is refused.
    for (spec, said) in [
        (json!({"from": 0}), "Caixa"),
        (json!({"from": 1}), "não deixou"),
    ] {
        let error = apply(
            &mut project,
            json!([
                {"op": "mesh_edit", "entity": "Caixa", "select": top(),
                 "edit": {"type": "extrude", "distance": 0.1}},
                {"op": "mesh_edit", "entity": "Caixa", "select": top(),
                 "edit": {"type": "delete"}},
                {"op": "mesh_edit", "entity": "Outra", "select": spec,
                 "edit": {"type": "flip"}},
            ]),
        )
        .unwrap_err();
        assert!(
            error.starts_with("Comando 2 (mesh_edit, o 3º do lote)") && error.contains(said),
            "{error}"
        );
    }
}

#[test]
fn one_undo_step_takes_the_mesh_and_the_grown_texture_back() {
    let (edit, side) = walls();
    let (mut project, mut images, _) = painted(side);
    let scene = project.scenes[0].id.clone();
    let (before, images_before) = (project.clone(), images.clone());
    let mut history = CommandHistory::new();
    let commands = command::parse(&json!([
        {"op": "mesh_edit", "entity": "Caixa", "select": top(), "edit": edit,
         "grow_texture": true},
        {"op": "mesh_edit", "entity": "Caixa", "select": {"from": 0},
         "edit": {"type": "flip"}},
    ]))
    .unwrap();
    history.begin("Agente: 2 comandos", &project, &images);
    let applied = command::apply_with_images(
        &mut project,
        &mut images,
        &scene,
        &commands,
        &ScriptSources::default(),
    )
    .unwrap();
    let grown = applied[0].created[0].clone();
    assert!(history.commit(&project, &mut images).unwrap());
    assert_eq!(history.undo_len(), 1);
    assert!(history.last_texture_changes().contains(&grown));
    let (after, images_after) = (project.clone(), images.clone());
    assert!(images.get(&grown).is_some());
    history.undo(&mut project, &mut images).unwrap();
    assert_eq!(project, before);
    assert!(images.get(&grown).is_none());
    let dirty = |c: &TextureCache| {
        let mut k: Vec<(String, bool, bool)> = c
            .keys()
            .map(|id| (id.clone(), c.is_dirty(id), c.is_registered(id)))
            .collect();
        k.sort();
        k
    };
    assert_eq!(dirty(&images), dirty(&images_before));
    assert!(images == images_before);
    history.redo(&mut project, &mut images).unwrap();
    assert_eq!(project, after);
    // The grown copy is back, with its pixels (the cache now also knows its file).
    assert_eq!(images.get(&grown), images_after.get(&grown));
    assert!(images.get(&grown).is_some());
    for (id, image) in &images_after {
        assert_eq!(images.get(id), Some(image));
    }
}

#[test]
fn separate_and_join_are_the_pieces_of_the_estudio() {
    let (mut project, mut images, texture) = painted(64);
    let scene = project.scenes[0].id.clone();
    let caixa = named(&project, "Caixa").id.clone();
    let (_, selection) = source(&project, "Caixa", Some(&top()));
    let faces = selection.unwrap().ids;
    let mut expected = project.clone();
    let mut expected_images = images.clone();
    let made = pieces::separate(
        &mut expected,
        &mut expected_images,
        None,
        &scene,
        &caixa,
        &faces,
        Place::Beside,
    )
    .unwrap();
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "separate_piece", "entity": "Caixa", "select": top()}]),
    )
    .unwrap();
    let created: Vec<Id> = report["created"]["0"]
        .as_array()
        .unwrap()
        .iter()
        .map(|made| made["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(created.len(), 2);
    let piece = project.scenes[0].entity(&created[0]).unwrap();
    let theirs = expected.scenes[0].entity(made.piece.as_str()).unwrap();
    assert_eq!(piece.name, "Caixa (parte)");
    assert_eq!(piece.mesh, theirs.mesh);
    assert_eq!(piece.parent, theirs.parent);
    assert_eq!(
        named(&project, "Caixa").mesh,
        named(&expected, "Caixa").mesh
    );
    // The copy of the image only the cube used, with the same pixels.
    assert_eq!(piece.material.texture.as_deref(), Some(created[1].as_str()));
    assert_eq!(images.get(&created[1]), images.get(&texture));
    assert_eq!(
        report["notes"]["0"][0],
        json!("1 face de Caixa virou a peça Caixa (parte)")
    );
    // Inside, as for the root of a model open on its own; faces only.
    let (mut inside, mut inside_images, _) = painted(64);
    run(
        &mut inside,
        &mut inside_images,
        json!([{"op": "separate_piece", "entity": "Caixa", "select": top(), "place": "inside"}]),
    )
    .unwrap();
    let id = named(&inside, "Caixa").id.clone();
    assert_eq!(
        named(&inside, "Caixa (parte)").parent.as_deref(),
        Some(id.as_str())
    );
    let error = run(
        &mut inside,
        &mut inside_images,
        json!([{"op": "separate_piece", "entity": "Caixa",
                "select": {"mode": "vertex", "all": true}}]),
    )
    .unwrap_err();
    assert!(error.contains("separate_piece separa faces"), "{error}");
    // Joined back, by name: what pieces::join makes.
    let ids = vec![caixa.clone(), created[0].clone()];
    let mut expected = project.clone();
    let mut expected_images = images.clone();
    let joined = pieces::join(&mut expected, &mut expected_images, None, &scene, &ids).unwrap();
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "join_pieces", "ids": ["Caixa", "Caixa (parte)"]}]),
    )
    .unwrap();
    assert_eq!(
        named(&project, "Caixa").mesh,
        named(&expected, "Caixa").mesh
    );
    assert!(project.scenes[0].entity(&created[0]).is_none());
    assert_eq!(
        report["created"].get("0").is_some(),
        joined.texture.is_some(),
        "{report}"
    );
    let notes = report["notes"]["0"].as_array().unwrap();
    assert_eq!(notes[0], json!("2 peças unidas em Caixa"));
    for note in &joined.notes {
        assert!(notes.contains(&json!(note)), "{report}");
    }
    // An object the scene lacks is named.
    let error = apply(
        &mut project,
        json!([{"op": "join_pieces", "ids": ["Caixa", "fantasma"]}]),
    )
    .unwrap_err();
    assert!(error.contains("fantasma"), "{error}");
    let parsed = command::parse(&json!([
        {"op": "mesh_edit", "entity": "e", "select": top(), "edit": {"type": "flip"}},
        {"op": "separate_piece", "entity": "e", "select": top()},
        {"op": "join_pieces", "ids": ["a", "b"]},
    ]))
    .unwrap();
    assert_eq!(
        parsed.iter().map(|c| c.label()).collect::<Vec<_>>(),
        ["Editar malha", "Separar em nova peça", "Unir peças"]
    );
    assert!(command::needs_images(&parsed[..1]));
}

#[test]
fn every_edit_reads_back_as_it_was_written() {
    let parsed = command::parse(&json!([
        {"op": "mesh_edit", "entity": "e", "select": top(), "grow_texture": true,
         "edit": {"type": "extrude", "distance": 1, "direction": [0, 1, 0], "space": "world",
                  "per_face": true}},
        {"op": "mesh_edit", "entity": "e", "edit": {"type": "mirror", "axis": "y",
                                                     "about": 0.5}},
        {"op": "mesh_edit", "entity": "e", "select": top(),
         "edit": {"type": "transform", "move": [1, 0, 0], "about": [0, 1, 0],
                  "proportional": {"radius": 1, "falloff": "sharp", "connected": true}}},
        {"op": "mesh_edit", "entity": "e", "edit": {"type": "set_shading",
                                                     "shading": "flat"}},
    ]))
    .unwrap();
    for command in &parsed {
        let value = serde_json::to_value(command).unwrap();
        let again: command::Command = serde_json::from_value(value).unwrap();
        assert_eq!(&again, command);
    }
    for (edit, said) in [
        (
            json!({"type": "extrude", "distance": 1, "direction": "up"}),
            "direction é",
        ),
        (json!({"type": "transform", "about": "meio"}), "about é"),
        (
            json!({"type": "mirror", "axis": "x", "about": "meio"}),
            "about é",
        ),
        (json!({"type": "spin"}), "extrude"),
    ] {
        let error =
            command::parse(&json!([{"op": "mesh_edit", "entity": "e", "edit": edit}])).unwrap_err();
        assert!(error.contains(said), "{error}");
    }
}
