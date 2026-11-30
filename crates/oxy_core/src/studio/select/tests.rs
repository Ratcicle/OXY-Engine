use super::*;
use crate::document::Primitive;
use crate::geometry::primitives::{self, Parameters};
use glam::Quat;

fn cube() -> EditableMesh {
    primitives::generate(
        Primitive::Cube,
        8,
        Parameters::for_primitive(Primitive::Cube),
    )
    .unwrap()
}

/// A plane of 4 × 4 quads: inner vertices with four edges, so loops run through it.
fn grid() -> EditableMesh {
    primitives::generate(
        Primitive::Plane,
        8,
        Parameters {
            plane_divisions: [4, 4],
            ..Parameters::for_primitive(Primitive::Plane)
        },
    )
    .unwrap()
}

fn spec(value: Json) -> Spec {
    Spec::parse(&value).unwrap_or_else(|error| panic!("{value}: {error}"))
}

fn local() -> Context<'static> {
    Context::new("Caneca", Mat4::IDENTITY)
}

fn resolve(mesh: &EditableMesh, value: Json) -> Result<Selection, String> {
    spec(value).resolve(mesh, &local())
}

fn error(value: Json) -> String {
    Spec::parse(&value).expect_err(&value.to_string())
}

fn face_ids(mesh: &EditableMesh) -> Vec<ComponentId> {
    mesh.data().faces.iter().map(|f| f.id).collect()
}

/// The face of the cube whose normal is `normal`.
fn facing(mesh: &EditableMesh, normal: Vec3) -> ComponentId {
    let index = mesh
        .prepared()
        .face_normals
        .iter()
        .position(|n| n.dot(normal) > 0.999)
        .unwrap();
    mesh.data().faces[index].id
}

#[test]
fn ids_keep_their_order_once_each() {
    let mesh = cube();
    let faces = face_ids(&mesh);
    let picked = resolve(
        &mesh,
        json!({"mode": "face", "ids": [faces[3], faces[1], faces[3]]}),
    )
    .unwrap();
    assert_eq!(
        picked,
        Selection {
            mode: Mode::Face,
            ids: vec![faces[3], faces[1]],
            through: false,
        }
    );
    let vertex = mesh.data().vertices[2].id;
    let picked = resolve(
        &mesh,
        json!({"mode": "vertex", "ids": [vertex], "through": true}),
    )
    .unwrap();
    assert_eq!((picked.ids, picked.through), (vec![vertex], true));
}

#[test]
fn a_missing_component_is_named_with_its_mesh() {
    let mesh = cube();
    let error = |value| resolve(&mesh, value).unwrap_err();
    assert_eq!(
        error(json!({"mode": "face", "ids": [999]})),
        "A face 999 não existe na malha de Caneca"
    );
    assert_eq!(
        error(json!({"mode": "edge", "ids": [999]})),
        "A aresta 999 não existe na malha de Caneca"
    );
    assert_eq!(
        error(json!({"mode": "vertex", "linked": [999]})),
        "O vértice 999 não existe na malha de Caneca"
    );
    assert_eq!(
        error(json!({"loop": 999})),
        "A aresta 999 não existe na malha de Caneca"
    );
    assert_eq!(
        error(json!({"mode": "face", "ids": []})),
        "A seleção não pegou nenhuma face da malha de Caneca"
    );
}

#[test]
fn all_takes_every_component_in_document_order() {
    let mesh = cube();
    let all = |mode: &str| resolve(&mesh, json!({"mode": mode, "all": true})).unwrap();
    assert_eq!(all("face").ids, face_ids(&mesh));
    assert_eq!(all("edge").ids.len(), 12);
    assert_eq!(all("vertex").ids.len(), 8);
    assert_eq!(all("vertex").mode, Mode::Vertex);
}

#[test]
fn where_filters_by_normal_and_box_in_either_space() {
    let mesh = cube();
    let top = facing(&mesh, Vec3::Y);
    let up = |within: f32| {
        resolve(
            &mesh,
            json!({"mode": "face", "where": {"normal": [0, 2, 0], "within": within}}),
        )
        .unwrap()
        .ids
    };
    assert_eq!(up(1.), vec![top]);
    // The sides are 90° away; within 90 takes them too, but never the bottom.
    assert_eq!(up(90.).len(), 5);
    assert!(!up(90.).contains(&facing(&mesh, Vec3::NEG_Y)));
    assert_eq!(up(180.).len(), 6);

    // Faces whose middle is above y = 0.25: only the top, at y = 0.5.
    let high = json!({"mode": "face", "where": {"box": {"min": [-1, 0.25, -1], "max": [1, 1, 1]}}});
    assert_eq!(resolve(&mesh, high.clone()).unwrap().ids, vec![top]);
    // A box edge on the middle itself counts.
    let vertices = resolve(
        &mesh,
        json!({"mode": "vertex", "where": {"box": {"min": [0.5, -1, -1], "max": [0.5, 1, 1]}}}),
    )
    .unwrap();
    assert_eq!(vertices.ids.len(), 4);
    let edges = resolve(
        &mesh,
        json!({"mode": "edge", "where": {"box": {"min": [-1, 0.5, -1], "max": [1, 0.5, 1]}}}),
    )
    .unwrap();
    assert_eq!(edges.ids.len(), 4);

    // Turned 90° about X, the local top faces the scene's +Z, and the local back (-Z) its +Y.
    let world = Mat4::from_rotation_translation(
        Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        Vec3::new(0., 10., 0.),
    );
    let turned = Context::new("Caneca", world);
    let seen = |value: Json| spec(value).resolve(&mesh, &turned).unwrap().ids;
    assert_eq!(
        seen(json!({"mode": "face", "where": {"normal": [0, 0, 1], "space": "world"}})),
        vec![top]
    );
    assert_eq!(
        seen(json!({"mode": "face", "where": {"normal": [0, 1, 0], "space": "world"}})),
        vec![facing(&mesh, Vec3::NEG_Z)]
    );
    assert_eq!(
        seen(json!({"mode": "face", "where": {"normal": [0, 1, 0]}})),
        vec![top],
        "local is the default"
    );
    // Lifted 10 up: the local box finds nothing there, the scene's box finds the whole cube.
    let lifted = json!({"mode": "face", "where": {"box": {"min": [-1, 9, -1], "max": [1, 11, 1]}, "space": "world"}});
    assert_eq!(seen(lifted).len(), 6);
    assert_eq!(
        spec(json!({"mode": "face", "where": {"box": {"min": [-1, 9, -1], "max": [1, 11, 1]}}}))
            .resolve(&mesh, &turned)
            .unwrap_err(),
        "A seleção não pegou nenhuma face da malha de Caneca"
    );
    // A stretched piece keeps its normals square to its faces.
    let stretched = Context::new("Caneca", Mat4::from_scale(Vec3::new(1., 5., 1.)));
    assert_eq!(
        spec(json!({"mode": "face", "where": {"normal": [1, 0, 0], "space": "world"}}))
            .resolve(&mesh, &stretched)
            .unwrap()
            .ids,
        vec![facing(&mesh, Vec3::X)]
    );
}

/// The friction of the pistol's log: to move the top of a hood the agent read every vertex id
/// first, since `where` took a normal for faces only.
#[test]
fn where_takes_vertices_and_edges_by_the_faces_they_lie_on() {
    let mesh = cube();
    let top = facing(&mesh, Vec3::Y);
    let corners_of = |face: ComponentId| -> HashSet<ComponentId> {
        mesh.face(face)
            .unwrap()
            .corners
            .iter()
            .map(|c| c.vertex)
            .collect()
    };
    let ids = |value: Json| -> HashSet<ComponentId> {
        resolve(&mesh, value).unwrap().ids.into_iter().collect()
    };
    let up = json!({"normal": [0, 1, 0]});
    assert_eq!(
        ids(json!({"mode": "vertex", "where": up.clone()})),
        corners_of(top)
    );
    let edges = ids(json!({"mode": "edge", "where": up.clone()}));
    assert_eq!(edges.len(), 4);
    for edge in &edges {
        let [a, b] = mesh.edge(*edge).unwrap().vertices;
        assert!(corners_of(top).contains(&a) && corners_of(top).contains(&b));
    }
    // With a box, both hold: the top's corners on the +X side only.
    let right = ids(json!({"mode": "vertex", "where": {"normal": [0, 1, 0],
        "box": {"min": [0.25, -1, -1], "max": [1, 1, 1]}}}));
    assert_eq!(right.len(), 2);
    assert!(right.is_subset(&corners_of(top)));
    for vertex in &right {
        assert_eq!(mesh.position(*vertex).unwrap().x, 0.5);
    }
    // Within 90°, the sides count too, so every vertex lies on one; a vertex is taken once.
    let wide = resolve(
        &mesh,
        json!({"mode": "vertex", "where": {"normal": [0, 1, 0], "within": 90}}),
    )
    .unwrap();
    assert_eq!(wide.ids.len(), 8);
    // The scene's normal, through the object's turn: turned 90° about X, the scene's +Z is the
    // local top.
    let turned = Context::new("Caneca", Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2));
    let seen: HashSet<ComponentId> =
        spec(json!({"mode": "vertex", "where": {"normal": [0, 0, 1], "space": "world"}}))
            .resolve(&mesh, &turned)
            .unwrap()
            .ids
            .into_iter()
            .collect();
    assert_eq!(seen, corners_of(top));
    // A loose vertex lies on no face, so no normal takes it, while a box still does.
    let mut data = mesh.data().clone();
    let loose = data.next_id;
    data.next_id += 1;
    data.vertices.push(crate::geometry::Vertex {
        id: loose,
        position: [0., 0.9, 0.],
    });
    let with_loose = EditableMesh::new(data).unwrap();
    let picked = |value: Json| spec(value).resolve(&with_loose, &local()).unwrap().ids;
    assert!(
        !picked(json!({"mode": "vertex", "where": {"normal": [0, 1, 0], "within": 180}}))
            .contains(&loose)
    );
    assert_eq!(
        picked(
            json!({"mode": "vertex", "where": {"box": {"min": [-0.1, 0.8, -0.1],
            "max": [0.1, 1, 0.1]}}})
        ),
        vec![loose]
    );
}

/// The friction of the pistol's log: the mesh read counted four folded faces without naming
/// them, and the agent checked the flatness of every quad by hand to find them.
#[test]
fn folded_takes_the_faces_out_of_their_plane() {
    let mesh = cube();
    assert!(folded_faces(&mesh).is_empty());
    assert_eq!(
        resolve(&mesh, json!({"folded": true})).unwrap_err(),
        "A malha de Caneca não tem faces dobradas: todas têm os cantos num plano só"
    );
    // One corner of the top raised: the top bends, the sides it touches stay flat (the corner
    // moves within their planes).
    let top = facing(&mesh, Vec3::Y);
    let corner = mesh.face(top).unwrap().corners[0].vertex;
    let mut data = mesh.data().clone();
    let vertex = data.vertices.iter_mut().find(|v| v.id == corner).unwrap();
    vertex.position[1] += 0.1;
    let bent = EditableMesh::new(data).unwrap();
    assert_eq!(folded_faces(&bent), vec![top]);
    let picked = spec(json!({"folded": true}))
        .resolve(&bent, &local())
        .unwrap();
    assert_eq!(
        picked,
        Selection {
            mode: Mode::Face,
            ids: vec![top],
            through: false,
        }
    );
    // It joins other face specs, and reads back as it is written.
    let joined = spec(json!({"mode": "face", "any": [{"folded": true}, {"ids": [top]}]}));
    assert_eq!(joined.resolve(&bent, &local()).unwrap().ids, vec![top]);
    assert_eq!(
        spec(json!({"folded": true})).to_json(),
        json!({"mode": "face", "folded": true})
    );
}

#[test]
fn world_normals_hold_for_tiny_mirrored_and_sheared_pieces() {
    let mesh = cube();
    let top = facing(&mesh, Vec3::Y);
    let world_normal = |world: Mat4, normal: [f32; 3]| {
        spec(json!({"mode": "face", "where": {"normal": normal, "space": "world"}}))
            .resolve(&mesh, &Context::new("Caneca", world))
            .map(|picked| picked.ids)
    };

    // Small enough that the determinant (6.4e-8) is under f32::EPSILON, as a piece at 0.4
    // inside a group at 0.01: it still turns 90° about X like the full-size one.
    let tiny = Mat4::from_scale_rotation_translation(
        Vec3::splat(0.004),
        Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        Vec3::new(0., 10., 0.),
    );
    assert_eq!(world_normal(tiny, [0., 0., 1.]).unwrap(), vec![top]);
    assert_eq!(
        world_normal(tiny, [0., 1., 0.]).unwrap(),
        vec![facing(&mesh, Vec3::NEG_Z)]
    );

    // Mirrored on X: the local +X face sits on the scene's -X side and faces out that way.
    let mirrored = Mat4::from_scale(Vec3::new(-1., 1., 1.));
    assert_eq!(
        world_normal(mirrored, [-1., 0., 0.]).unwrap(),
        vec![facing(&mesh, Vec3::X)]
    );
    assert_eq!(world_normal(mirrored, [0., 1., 0.]).unwrap(), vec![top]);

    // Turned 45° about Z, then stretched 3× along the scene's Y: the faces lean, and their
    // normals turn by the inverse transpose, not with the points. The local +X face's normal
    // ends up 18.43° above the scene's +X (it would be 71.57° turned as a point).
    let sheared = Mat4::from_scale(Vec3::new(1., 3., 1.))
        * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_4);
    let inverse_transpose = Mat3::from_mat4(sheared).inverse().transpose();
    let expected = |asked: Vec3| {
        let asked = asked.normalize();
        let index = mesh
            .prepared()
            .face_normals
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| {
                let along = |n: &Vec3| (inverse_transpose * *n).normalize().dot(asked);
                along(a).total_cmp(&along(b))
            })
            .unwrap()
            .0;
        mesh.data().faces[index].id
    };
    for asked in [[3., 1., 0.], [-3., 1., 0.], [-3., -1., 0.], [0., 0., 1.]] {
        assert_eq!(
            world_normal(sheared, asked).unwrap(),
            vec![expected(Vec3::from(asked))],
            "{asked:?}"
        );
    }
    assert_eq!(expected(Vec3::new(3., 1., 0.)), facing(&mesh, Vec3::X));
    assert_eq!(expected(Vec3::new(-3., 1., 0.)), top);
    // Where +X would point had it turned as a point: no face there.
    assert_eq!(
        world_normal(sheared, [1., 3., 0.]).unwrap_err(),
        "A seleção não pegou nenhuma face da malha de Caneca"
    );
}

#[test]
fn loops_rings_and_linked_are_the_editor_selections() {
    let mesh = grid();
    let data = mesh.data();
    // An inner edge: its loop crosses the grid, four edges from border to border (a border
    // edge's loop is the whole outline, sixteen).
    let inner = data
        .edges
        .iter()
        .map(|e| e.id)
        .find(|&e| selection::edge_loop(&mesh, e).len() == 4)
        .expect("an inner loop across the grid");
    let edge_loop = resolve(&mesh, json!({"loop": inner})).unwrap();
    assert_eq!(edge_loop.mode, Mode::Edge);
    assert_eq!(edge_loop.ids, selection::edge_loop(&mesh, inner));
    let ring = resolve(&mesh, json!({"ring": inner})).unwrap();
    assert_eq!(ring.ids, selection::edge_ring(&mesh, inner));
    assert!(ring.ids.len() > 1);

    let face = data.faces[5].id;
    let side = {
        let corners = &data.faces[5].corners;
        let index = mesh.prepared().edge_pairs[&pair([corners[0].vertex, corners[1].vertex])];
        data.edges[index].id
    };
    let strip = resolve(&mesh, json!({"face_loop": {"face": face, "edge": side}})).unwrap();
    assert_eq!(strip.mode, Mode::Face);
    assert_eq!(strip.ids, selection::face_loop(&mesh, face, side));
    assert_eq!(strip.ids.len(), 4);
    let elsewhere = data
        .edges
        .iter()
        .map(|e| e.id)
        .find(|&e| !is_side(&mesh, face, e))
        .unwrap();
    assert_eq!(
        resolve(
            &mesh,
            json!({"face_loop": {"face": face, "edge": elsewhere}})
        )
        .unwrap_err(),
        format!("A aresta {elsewhere} não é um lado da face {face} na malha de Caneca")
    );

    let linked = resolve(&mesh, json!({"mode": "face", "linked": [face]})).unwrap();
    assert_eq!(linked.ids, selection::linked(&mesh, Mode::Face, &[face]));
    assert_eq!(linked.ids.len(), 16);
    assert_eq!(linked.ids[0], face, "the seed comes first");
}

#[test]
fn vertex_pairs_name_the_edges_between_them() {
    let mesh = cube();
    let edges = &mesh.data().edges;
    let [a, b] = edges[4].vertices;
    let [c, d] = edges[7].vertices;
    let picked = resolve(&mesh, json!({"vertex_pairs": [[b, a], [c, d]]})).unwrap();
    assert_eq!(picked.mode, Mode::Edge);
    assert_eq!(picked.ids, vec![edges[4].id, edges[7].id]);
    // Opposite corners of the cube share no edge.
    let far = |v: ComponentId| {
        let at = mesh.position(v).unwrap();
        mesh.data()
            .vertices
            .iter()
            .find(|o| Vec3::from(o.position) == -at)
            .unwrap()
            .id
    };
    assert_eq!(
        resolve(&mesh, json!({"vertex_pairs": [[a, far(a)]]})).unwrap_err(),
        format!(
            "Os vértices {a} e {} não formam uma aresta na malha de Caneca",
            far(a)
        )
    );
    assert_eq!(
        resolve(&mesh, json!({"vertex_pairs": [[a, 999]]})).unwrap_err(),
        "O vértice 999 não existe na malha de Caneca"
    );
}

#[test]
fn from_reads_what_an_earlier_command_left() {
    let mesh = cube();
    let faces = face_ids(&mesh);
    let left = Selection {
        mode: Mode::Face,
        ids: vec![faces[2], faces[0]],
        through: true,
    };
    let stale = Selection {
        mode: Mode::Face,
        ids: vec![999],
        through: false,
    };
    let edges = Selection {
        mode: Mode::Edge,
        ids: vec![999],
        through: false,
    };
    let on_mug = |selection| {
        Some(Earlier {
            piece: "caneca-1",
            owner: "Caneca",
            selection,
        })
    };
    let earlier = [on_mug(&left), None, on_mug(&stale), on_mug(&edges)];
    let batch = Context::in_batch("Caneca", "caneca-1", Mat4::IDENTITY, &earlier);
    let read = |value: Json| spec(value).resolve(&mesh, &batch);
    assert_eq!(read(json!({"from": 0})).unwrap(), left);
    assert!(!read(json!({"from": 0, "through": false})).unwrap().through);
    assert_eq!(read(json!({"mode": "face", "from": 0})).unwrap(), left);
    assert_eq!(
        read(json!({"mode": "edge", "from": 0})).unwrap_err(),
        "A seleção do comando 0 é de faces, não de arestas"
    );
    assert_eq!(
        read(json!({"from": 1})).unwrap_err(),
        "O comando 1 não deixou uma seleção de componentes"
    );
    assert_eq!(
        read(json!({"from": 4})).unwrap_err(),
        "{\"from\": 4} lê o que um comando anterior deixou selecionado, e o comando 4 não vem \
         antes deste"
    );
    assert_eq!(
        read(json!({"from": 2})).unwrap_err(),
        "A face 999, que o comando 2 deixou selecionada, não existe mais na malha de Caneca"
    );
    assert_eq!(
        read(json!({"from": 3})).unwrap_err(),
        "A aresta 999, que o comando 3 deixou selecionada, não existe mais na malha de Caneca"
    );
    let vertices = Selection {
        mode: Mode::Vertex,
        ids: vec![999],
        through: false,
    };
    let earlier_vertices = [on_mug(&vertices)];
    assert_eq!(
        spec(json!({"from": 0}))
            .resolve(
                &mesh,
                &Context::in_batch("Caneca", "caneca-1", Mat4::IDENTITY, &earlier_vertices)
            )
            .unwrap_err(),
        "O vértice 999, que o comando 0 deixou selecionado, não existe mais na malha de Caneca"
    );
    assert_eq!(
        resolve(&mesh, json!({"from": 0})).unwrap_err(),
        "{\"from\": 0} só vale entre os comandos de um lote do oxy_apply"
    );
    assert_eq!(
        spec(json!({"any": [{"from": 0}, {"from": 2}]})).reads(),
        [0, 2]
    );
}

#[test]
fn from_refuses_a_selection_of_another_mesh() {
    // Component ids are counted per mesh: the plate has faces with the mug's ids.
    let mesh = cube();
    let faces = face_ids(&mesh);
    let on_plate = Selection {
        mode: Mode::Face,
        ids: vec![faces[0]],
        through: false,
    };
    let earlier = [Some(Earlier {
        piece: "prato-1",
        owner: "Prato",
        selection: &on_plate,
    })];
    let batch = Context::in_batch("Caneca", "caneca-1", Mat4::IDENTITY, &earlier);
    assert_eq!(
        spec(json!({"from": 0})).resolve(&mesh, &batch).unwrap_err(),
        "A seleção do comando 0 é da malha de Prato, não de Caneca"
    );
    assert_eq!(
        spec(json!({"any": [{"mode": "face", "ids": [faces[1]]}, {"from": 0}]}))
            .resolve(&mesh, &batch)
            .unwrap_err(),
        "A seleção do comando 0 é da malha de Prato, não de Caneca"
    );
    // The same object reads it, even under another name than it had then.
    let renamed = Context::in_batch("Caneca nova", "prato-1", Mat4::IDENTITY, &earlier);
    assert_eq!(
        spec(json!({"from": 0})).resolve(&mesh, &renamed).unwrap(),
        on_plate
    );
}

#[test]
fn any_joins_specs_of_one_mode() {
    let mesh = cube();
    let top = facing(&mesh, Vec3::Y);
    let front = facing(&mesh, Vec3::Z);
    let joined = resolve(
        &mesh,
        json!({"any": [
            {"mode": "face", "ids": [front]},
            {"mode": "face", "where": {"normal": [0, 1, 0]}, "through": true},
            {"mode": "face", "ids": [top, front]},
        ]}),
    )
    .unwrap();
    assert_eq!(
        joined,
        Selection {
            mode: Mode::Face,
            ids: vec![front, top],
            through: true,
        }
    );
    let quiet = resolve(
        &mesh,
        json!({"any": [{"mode": "face", "ids": [front], "through": true}], "through": false}),
    )
    .unwrap();
    assert!(!quiet.through);
    // A spec of any may take nothing, as long as the union takes something.
    let partly = resolve(
        &mesh,
        json!({"any": [
            {"mode": "face", "where": {"box": {"min": [5, 5, 5], "max": [6, 6, 6]}}},
            {"mode": "face", "ids": [top]},
        ]}),
    )
    .unwrap();
    assert_eq!(partly.ids, vec![top]);
    assert_eq!(
        error(json!({"any": [{"mode": "face", "all": true}, {"loop": 3}]})),
        "As seleções de any misturam faces e arestas; todas precisam do mesmo mode"
    );
    assert_eq!(
        error(json!({"mode": "vertex", "any": [{"loop": 3}]})),
        "As seleções de any misturam vértices e arestas; todas precisam do mesmo mode"
    );
    // Modes a from brings show only once the batch runs.
    let left = Selection {
        mode: Mode::Edge,
        ids: vec![mesh.data().edges[0].id],
        through: false,
    };
    let earlier = [Some(Earlier {
        piece: "caneca-1",
        owner: "Caneca",
        selection: &left,
    })];
    let batch = Context::in_batch("Caneca", "caneca-1", Mat4::IDENTITY, &earlier);
    assert_eq!(
        spec(json!({"any": [{"mode": "face", "ids": [top]}, {"from": 0}]}))
            .resolve(&mesh, &batch)
            .unwrap_err(),
        "As seleções de any misturam faces e arestas; todas precisam do mesmo mode"
    );
}

#[test]
fn the_mode_of_any_covers_its_specs() {
    let mesh = cube();
    let top = facing(&mesh, Vec3::Y);
    let front = facing(&mesh, Vec3::Z);
    let joined = spec(json!({"mode": "face", "any": [
        {"ids": [front]},
        {"where": {"normal": [0, 1, 0]}},
        {"any": [{"all": true}]},
    ]}));
    assert_eq!(
        joined.resolve(&mesh, &local()).unwrap().ids[..2],
        [front, top]
    );
    assert_eq!(joined.resolve(&mesh, &local()).unwrap().ids.len(), 6);
    // Each spec writes the mode it took, and reads back the same.
    assert_eq!(
        joined.to_json()["any"][0],
        json!({"mode": "face", "ids": [front]})
    );
    assert_eq!(Spec::parse(&joined.to_json()).unwrap(), joined);
    let edges = resolve(
        &mesh,
        json!({"mode": "edge", "any": [{"linked": [mesh.data().edges[0].id]}]}),
    )
    .unwrap();
    assert_eq!((edges.mode, edges.ids.len()), (Mode::Edge, 12));
    // The mixed-mode checks stay.
    assert_eq!(
        error(json!({"mode": "face", "any": [{"ids": [1]}, {"mode": "edge", "ids": [2]}]})),
        "As seleções de any misturam faces e arestas; todas precisam do mesmo mode"
    );
    // An edge takes the normal of the faces it lies on: the four sides of the top.
    assert_eq!(
        resolve(
            &mesh,
            json!({"mode": "edge", "any": [{"where": {"normal": [0, 1, 0]}}]})
        )
        .unwrap()
        .ids
        .len(),
        4
    );
    assert_eq!(
        error(json!({"any": [{"ids": [1]}]})),
        "A seleção com ids precisa de mode: \"face\", \"edge\" ou \"vertex\""
    );
}

#[test]
fn any_joins_a_bounded_number_of_specs() {
    let mesh = cube();
    let top = facing(&mesh, Vec3::Y);
    let one = json!({"mode": "face", "ids": [top]});
    let flat = |count: usize| json!({"any": vec![one.clone(); count]});
    assert_eq!(resolve(&mesh, flat(MAX_JOINED)).unwrap().ids, vec![top]);
    assert_eq!(
        error(flat(MAX_JOINED + 1)),
        format!("any junta no máximo {MAX_JOINED} seleções")
    );
    // Counted across the levels: seven anys of eight specs are 7 + 56 specs, under the cap;
    // eight of them are 8 + 64, over it...
    let eights = |count: usize| json!({"any": vec![flat(8); count]});
    assert_eq!(MAX_JOINED, 64);
    assert_eq!(resolve(&mesh, eights(7)).unwrap().ids, vec![top]);
    assert_eq!(
        error(eights(8)),
        format!("any junta no máximo {MAX_JOINED} seleções")
    );
    // ...and nesting cannot hide more of them.
    let mut deep = flat(MAX_JOINED / 2);
    deep = json!({"any": vec![deep; 2]});
    assert_eq!(
        error(deep),
        format!("any junta no máximo {MAX_JOINED} seleções")
    );
}

#[test]
fn malformed_specs_say_what_is_wrong() {
    assert_eq!(
        error(json!([1, 2])),
        "A seleção precisa ser um objeto, como {\"mode\":\"face\",\"ids\":[3,7]}; veio [1,2]"
    );
    assert!(
        error(json!({"mode": "face", "id": [3]})).starts_with(
            "A seleção não conhece o campo \"id\"; os campos são mode, ids, all, where"
        )
    );
    assert!(error(json!({"mode": "face"})).starts_with("A seleção precisa de uma destas formas"));
    assert_eq!(
        error(json!({"mode": "face", "ids": [1], "all": true})),
        "A seleção tem mais de uma forma (ids e all); para juntar seleções, use {\"any\": [...]}"
    );
    assert_eq!(
        error(json!({"ids": [1]})),
        "A seleção com ids precisa de mode: \"face\", \"edge\" ou \"vertex\""
    );
    assert_eq!(
        error(json!({"mode": "object", "ids": [1]})),
        "mode precisa ser \"face\", \"edge\" ou \"vertex\"; veio \"object\""
    );
    assert_eq!(
        error(json!({"mode": "face", "loop": 1})),
        "loop escolhe arestas, e a seleção pede mode \"face\""
    );
    assert_eq!(
        error(json!({"folded": false})),
        "folded só aceita true; veio false"
    );
    assert_eq!(
        error(json!({"mode": "vertex", "folded": true})),
        "folded escolhe faces, e a seleção pede mode \"vertex\""
    );
    assert_eq!(
        error(json!({"mode": "face", "ids": [1.5]})),
        "ids precisa do número de um componente da malha, como 12; veio 1.5"
    );
    assert_eq!(
        error(json!({"mode": "face", "ids": [-1]})),
        "ids precisa do número de um componente da malha, como 12; veio -1"
    );
    assert_eq!(
        error(json!({"mode": "face", "all": false})),
        "all só aceita true; veio false"
    );
    assert_eq!(
        error(json!({"mode": "face", "where": {}})),
        "where precisa de normal, box ou os dois"
    );
    assert_eq!(
        error(json!({"mode": "face", "where": {"normal": [0, 1, 0], "within": 200}})),
        "where.within precisa de um ângulo de 0 a 180 graus; veio 200"
    );
    assert_eq!(
        error(
            json!({"mode": "face", "where": {"box": {"min": [0, 0, 0], "max": [1, 1, 1]}, "within": 5}})
        ),
        "where.within só vale com where.normal"
    );
    assert_eq!(
        error(json!({"mode": "face", "where": {"normal": [0, 0, 0]}})),
        "where.normal precisa de uma direção, não [0, 0, 0]"
    );
    assert_eq!(
        error(json!({"mode": "face", "where": {"box": {"min": [0, 2, 0], "max": [1, 1, 1]}}})),
        "where.box.min passa de where.box.max no eixo y (2 > 1)"
    );
    assert_eq!(
        error(json!({"mode": "face", "where": {"normal": [0, 1], "space": "local"}})),
        "where.normal precisa de três números, como [0, 1, 0]; veio [0,1]"
    );
    assert_eq!(
        error(json!({"mode": "face", "where": {"normal": [0, 1, 0], "space": "scene"}})),
        "where.space precisa ser \"local\" ou \"world\"; veio \"scene\""
    );
    assert_eq!(
        error(json!({"face_loop": {"face": 1}})),
        "face_loop precisa de edge"
    );
    assert_eq!(
        error(json!({"vertex_pairs": [[1, 2, 3]]})),
        "vertex_pairs precisa de pares de vértices, como [[1, 2], [2, 3]]; veio [[1,2,3]]"
    );
    assert_eq!(
        error(json!({"from": -2})),
        "from precisa do número de um comando anterior do lote, como 3; veio -2"
    );
    assert_eq!(
        error(json!({"any": []})),
        "any precisa de ao menos uma seleção"
    );
    assert_eq!(
        error(json!({"mode": "face", "ids": [1], "through": "yes"})),
        "through precisa ser true ou false; veio \"yes\""
    );
    let mut deep = json!({"mode": "face", "ids": [1]});
    for _ in 0..=MAX_DEPTH {
        deep = json!({"any": [deep]});
    }
    assert_eq!(
        error(deep),
        format!("A seleção aninha any em mais de {MAX_DEPTH} níveis")
    );
}

#[test]
fn every_form_reads_back_from_its_json_and_through_serde() {
    let forms = [
        json!({"mode": "face", "ids": [3, 7]}),
        json!({"mode": "edge", "all": true, "through": true}),
        json!({"mode": "face", "where": {"normal": [0.0, 1.0, 0.0], "within": 15.0, "box": {"min": [-1.0, 0.0, -1.0], "max": [1.0, 2.0, 1.0]}, "space": "world"}}),
        json!({"mode": "vertex", "where": {"box": {"min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 1.0]}, "space": "local"}}),
        json!({"mode": "edge", "loop": 12}),
        json!({"mode": "edge", "ring": 12}),
        json!({"mode": "face", "face_loop": {"face": 4, "edge": 9}}),
        json!({"mode": "vertex", "linked": [4]}),
        json!({"mode": "edge", "vertex_pairs": [[1, 2], [2, 3]]}),
        json!({"mode": "face", "folded": true}),
        json!({"mode": "vertex", "where": {"normal": [0.0, 0.0, 1.0], "within": 1.0, "space": "local"}}),
        json!({"from": 3}),
        json!({"mode": "face", "any": [{"mode": "face", "ids": [1]}, {"from": 0}], "through": false}),
    ];
    for form in forms {
        let read = spec(form.clone());
        assert_eq!(read.to_json(), form);
        assert_eq!(Spec::parse(&read.to_json()).unwrap(), read);
        let through_serde: Spec = serde_json::from_value(form.clone()).unwrap();
        assert_eq!(through_serde, read);
        assert_eq!(serde_json::to_value(&read).unwrap(), form);
    }
    // Implied modes are written out; within takes its default.
    assert_eq!(
        spec(json!({"loop": 12})).to_json(),
        json!({"mode": "edge", "loop": 12})
    );
    assert_eq!(
        spec(json!({"mode": "face", "where": {"normal": [0, 3, 0]}})).to_json(),
        json!({"mode": "face", "where": {"normal": [0.0, 1.0, 0.0], "within": 1.0, "space": "local"}})
    );
    // Serde keeps the Portuguese message.
    let error = serde_json::from_value::<Spec>(json!({"ids": [1]})).unwrap_err();
    assert_eq!(
        error.to_string(),
        "A seleção com ids precisa de mode: \"face\", \"edge\" ou \"vertex\""
    );
}
