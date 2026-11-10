//! Linked pieces, edge loops, edge rings and face loops, as a click in the editor asks for them.
use glam::Vec3;
use oxy_core::{
    document::Primitive,
    geometry::{
        primitives::Parameters,
        selection::{self, Mode, Selection},
        *,
    },
};

fn primitive(kind: Primitive, parameters: Parameters) -> EditableMesh {
    primitives::generate(kind, 8, parameters).unwrap()
}
fn cube() -> EditableMesh {
    primitive(Primitive::Cube, Parameters::default())
}
/// A plane on XZ, from -0.5 to 0.5, in `columns` by `rows` quads.
fn grid(columns: u32, rows: u32) -> EditableMesh {
    primitive(
        Primitive::Plane,
        Parameters {
            plane_divisions: [columns, rows],
            ..Default::default()
        },
    )
}
fn select(mode: Mode, ids: Vec<u32>) -> Selection {
    Selection {
        mode,
        ids,
        through: false,
    }
}
fn edge_at(mesh: &EditableMesh, from: [f32; 3], to: [f32; 3]) -> u32 {
    let (from, to) = (Vec3::from(from), Vec3::from(to));
    mesh.data()
        .edges
        .iter()
        .find(|e| {
            let a = mesh.position(e.vertices[0]).unwrap();
            let b = mesh.position(e.vertices[1]).unwrap();
            (a.abs_diff_eq(from, 1e-5) && b.abs_diff_eq(to, 1e-5))
                || (b.abs_diff_eq(from, 1e-5) && a.abs_diff_eq(to, 1e-5))
        })
        .expect("edge")
        .id
}
/// The edges whose two ends satisfy `test`.
fn edges_where(mesh: &EditableMesh, test: impl Fn(Vec3, Vec3) -> bool) -> Vec<u32> {
    mesh.data()
        .edges
        .iter()
        .filter(|e| {
            test(
                mesh.position(e.vertices[0]).unwrap(),
                mesh.position(e.vertices[1]).unwrap(),
            )
        })
        .map(|e| e.id)
        .collect()
}
fn faces_where(mesh: &EditableMesh, test: impl Fn(Vec3) -> bool) -> Vec<u32> {
    mesh.data()
        .faces
        .iter()
        .enumerate()
        .filter(|(i, _)| test(mesh.prepared().face_normals[*i]))
        .map(|(_, f)| f.id)
        .collect()
}
fn sorted(mut ids: Vec<u32>) -> Vec<u32> {
    ids.sort_unstable();
    ids
}
/// Whether each edge touches the next one: a chain given in its order.
fn edges_chained(mesh: &EditableMesh, edges: &[u32]) -> bool {
    edges.windows(2).all(|w| {
        let a = mesh.edge(w[0]).unwrap().vertices;
        let b = mesh.edge(w[1]).unwrap().vertices;
        a.iter().any(|v| b.contains(v))
    })
}
/// Whether each face shares an edge with the next one.
fn faces_chained(mesh: &EditableMesh, faces: &[u32]) -> bool {
    let sides = |face: u32| -> Vec<[u32; 2]> {
        let corners = &mesh.face(face).unwrap().corners;
        (0..corners.len())
            .map(|i| pair([corners[i].vertex, corners[(i + 1) % corners.len()].vertex]))
            .collect()
    };
    faces.windows(2).all(|w| {
        let next = sides(w[1]);
        sides(w[0]).iter().any(|side| next.contains(side))
    })
}

#[test]
fn linked_takes_the_whole_piece_in_every_mode() {
    let cube = cube();
    let cube_faces: Vec<u32> = cube.data().faces.iter().map(|f| f.id).collect();
    let cube_edges: Vec<u32> = cube.data().edges.iter().map(|e| e.id).collect();
    let two = duplicate::apply(&cube, &select(Mode::Face, vec![cube_faces[0]])).unwrap();
    let mesh = &two.mesh;
    let copy = two.selection.ids[0];
    let seed = cube_faces[3];

    let faces = selection::linked(mesh, Mode::Face, &[seed]);
    assert_eq!(faces[0], seed, "the seed stays first");
    assert_eq!(sorted(faces), sorted(cube_faces.clone()));
    assert_eq!(selection::linked(mesh, Mode::Face, &[copy]), vec![copy]);

    let copy_vertices: Vec<u32> = mesh
        .face(copy)
        .unwrap()
        .corners
        .iter()
        .map(|c| c.vertex)
        .collect();
    assert_eq!(
        sorted(selection::linked(mesh, Mode::Vertex, &copy_vertices[2..3])),
        sorted(copy_vertices.clone())
    );
    assert_eq!(
        sorted(selection::linked(mesh, Mode::Edge, &cube_edges[5..6])),
        sorted(cube_edges.clone())
    );

    // Seeds of two pieces keep their order; ids that do not exist and repeats are left out.
    let both = selection::linked(mesh, Mode::Face, &[copy, 9999, seed, copy]);
    assert_eq!(&both[..2], &[copy, seed]);
    assert_eq!(both.len(), 7);
    assert!(selection::linked(mesh, Mode::Object, &[seed]).is_empty());
    assert!(selection::linked(mesh, Mode::Face, &[]).is_empty());

    let mut grown = select(Mode::Edge, vec![cube_edges[5]]);
    grown.select_linked(mesh);
    assert_eq!(grown.ids[0], cube_edges[5]);
    assert_eq!(sorted(grown.ids), sorted(cube_edges));

    let mut data = mesh.data().clone();
    let loose = data.add_vertex(Vec3::splat(3.)).unwrap();
    let with_loose = EditableMesh::new(data).unwrap();
    assert_eq!(
        selection::linked(&with_loose, Mode::Vertex, &[loose]),
        vec![loose]
    );
}

#[test]
fn edge_loop_crosses_regular_vertices_and_stops_at_borders() {
    let mesh = grid(4, 4);
    let expected: Vec<u32> = (0..4)
        .map(|i| {
            let x = -0.5 + i as f32 * 0.25;
            edge_at(&mesh, [x, 0., 0.], [x + 0.25, 0., 0.])
        })
        .collect();
    for &start in &expected {
        let found = selection::edge_loop(&mesh, start);
        assert!(
            found == expected || found.iter().rev().eq(expected.iter()),
            "{found:?} is not the row {expected:?}"
        );
    }
    // The row beside it is another loop, and a loop never turns a corner.
    let other = selection::edge_loop(&mesh, edge_at(&mesh, [0., 0., 0.], [0., 0., 0.25]));
    assert_eq!(other.len(), 4);
    assert!(other.iter().all(|id| !expected.contains(id)));
    assert!(selection::edge_loop(&mesh, 9999).is_empty());
}

#[test]
fn edge_loop_stops_at_poles_and_closes_around_a_tube() {
    // Every corner of a cube has three edges: no edge goes on.
    let cube = cube();
    for edge in &cube.data().edges {
        assert_eq!(selection::edge_loop(&cube, edge.id), vec![edge.id]);
    }
    let cylinder = primitive(
        Primitive::Cylinder,
        Parameters {
            height_divisions: 2,
            ..Default::default()
        },
    );
    let middle = edges_where(&cylinder, |a, b| a.y.abs() < 1e-6 && b.y.abs() < 1e-6);
    assert_eq!(middle.len(), 8);
    let around = selection::edge_loop(&cylinder, middle[3]);
    assert_eq!(sorted(around.clone()), sorted(middle));
    assert!(edges_chained(&cylinder, &around));
    assert!(edges_chained(&cylinder, &[around[7], around[0]]));
    // The rim meets the cap, a face of eight corners: three edges at each vertex.
    let rim = edges_where(&cylinder, |a, b| a.y > 0.4 && b.y > 0.4);
    assert_eq!(selection::edge_loop(&cylinder, rim[0]), vec![rim[0]]);
    // Down the side it crosses the middle ring and stops at both rims.
    let upper = edge_at(&cylinder, [0.5, 0.5, 0.], [0.5, 0., 0.]);
    let lower = edge_at(&cylinder, [0.5, 0., 0.], [0.5, -0.5, 0.]);
    assert_eq!(
        sorted(selection::edge_loop(&cylinder, upper)),
        sorted(vec![upper, lower])
    );

    // On a sphere the vertices next to a pole have four edges but two triangles.
    let sphere = primitive(Primitive::Sphere, Parameters::default());
    let equator = edges_where(&sphere, |a, b| a.y.abs() < 1e-6 && b.y.abs() < 1e-6);
    assert_eq!(selection::edge_loop(&sphere, equator[0]).len(), 8);
    let meridian = sphere
        .data()
        .edges
        .iter()
        .find(|e| {
            let ys = e.vertices.map(|v| sphere.position(v).unwrap().y);
            e.vertices
                .contains(&sphere.edge(equator[0]).unwrap().vertices[0])
                && (ys[0] - ys[1]).abs() > 1e-3
        })
        .unwrap()
        .id;
    let down = selection::edge_loop(&sphere, meridian);
    assert_eq!(down.len(), 6, "seven rings, six edges between them");
    assert!(edges_chained(&sphere, &down));
    let pole = Vec3::Y * 0.5;
    assert!(down.iter().all(|&id| {
        sphere
            .edge(id)
            .unwrap()
            .vertices
            .iter()
            .all(|&v| sphere.position(v).unwrap().abs().distance(pole) > 1e-3)
    }));
    let first_ring = sphere
        .data()
        .edges
        .iter()
        .map(|e| e.vertices.map(|v| sphere.position(v).unwrap().y))
        .fold(0f32, |top, ys| {
            if (ys[0] - ys[1]).abs() < 1e-6 {
                top.max(ys[0])
            } else {
                top
            }
        });
    let near_pole = edges_where(&sphere, |a, b| {
        (a.y - first_ring).abs() < 1e-6 && (b.y - first_ring).abs() < 1e-6
    });
    assert_eq!(near_pole.len(), 8);
    assert_eq!(
        selection::edge_loop(&sphere, near_pole[0]),
        vec![near_pole[0]]
    );
}

#[test]
fn edge_loop_from_a_border_edge_takes_the_opening() {
    let mesh = grid(4, 4);
    let border = selection::edge_loop(&mesh, edge_at(&mesh, [-0.5, 0., -0.5], [-0.25, 0., -0.5]));
    assert_eq!(border.len(), 16);
    assert!(edges_chained(&mesh, &border));
    assert!(
        border
            .iter()
            .all(|id| { mesh.prepared().incident_faces[mesh.prepared().edges[id]].len() == 1 })
    );

    let cube = cube();
    let top = faces_where(&cube, |n| n.y > 0.9);
    let open = edit::delete(&cube, &select(Mode::Face, top), true).unwrap();
    let rim = selection::edge_loop(&open, edge_at(&open, [-0.5, 0.5, 0.5], [0.5, 0.5, 0.5]));
    assert_eq!(
        sorted(rim.clone()),
        sorted(edges_where(&open, |a, b| a.y > 0.4 && b.y > 0.4))
    );
    // What one click selects is what closing the opening needs.
    let capped = operations::create(&open, &select(Mode::Edge, rim)).unwrap();
    assert_eq!(capped.mesh.data().faces.len(), 6);
    assert!(
        capped
            .mesh
            .prepared()
            .incident_faces
            .iter()
            .all(|uses| uses.len() == 2)
    );
    // An edge below the rim is no border: its ends are corners of the box.
    let side = edge_at(&open, [0.5, 0.5, 0.5], [0.5, -0.5, 0.5]);
    assert_eq!(selection::edge_loop(&open, side), vec![side]);
}

#[test]
fn edge_ring_and_face_loop_go_around_a_cube() {
    let cube = cube();
    let upright = edges_where(&cube, |a, b| (a.y - b.y).abs() > 0.9);
    let ring = selection::edge_ring(&cube, upright[1]);
    assert_eq!(ring.len(), 4);
    assert_eq!(sorted(ring), sorted(upright.clone()));

    let front = faces_where(&cube, |n| n.z > 0.9)[0];
    let post = edge_at(&cube, [0.5, -0.5, 0.5], [0.5, 0.5, 0.5]);
    let sides = selection::face_loop(&cube, front, post);
    assert_eq!(sides[0], front, "a closed strip starts at the face given");
    assert_eq!(
        sorted(sides.clone()),
        sorted(faces_where(&cube, |n| n.y.abs() < 0.1))
    );
    assert!(faces_chained(&cube, &sides));
    // The other side of the same face sends the strip over the top instead.
    let lintel = edge_at(&cube, [-0.5, 0.5, 0.5], [0.5, 0.5, 0.5]);
    let over = selection::face_loop(&cube, front, lintel);
    assert_eq!(
        sorted(over),
        sorted(faces_where(&cube, |n| n.x.abs() < 0.1))
    );

    let back_edge = edge_at(&cube, [-0.5, 0.5, -0.5], [0.5, 0.5, -0.5]);
    assert!(
        selection::face_loop(&cube, front, back_edge).is_empty(),
        "the edge has to be a side of the face"
    );
    assert!(selection::face_loop(&cube, 9999, post).is_empty());
    assert!(selection::face_loop(&cube, front, 9999).is_empty());
    assert!(selection::edge_ring(&cube, 9999).is_empty());
}

#[test]
fn rings_and_strips_stop_at_borders_and_at_faces_that_are_not_quads() {
    // Four quads in a row, from x = -0.5 to 0.5.
    let row = grid(4, 1);
    let rungs: Vec<u32> = (0..5)
        .map(|i| {
            let x = -0.5 + i as f32 * 0.25;
            edge_at(&row, [x, 0., -0.5], [x, 0., 0.5])
        })
        .collect();
    for &start in &rungs {
        let ring = selection::edge_ring(&row, start);
        assert!(
            ring == rungs || ring.iter().rev().eq(rungs.iter()),
            "{ring:?} is not {rungs:?} in order"
        );
    }
    let faces: Vec<u32> = row.data().faces.iter().map(|f| f.id).collect();
    for &face in &faces {
        let strip = selection::face_loop(&row, face, rungs[2]);
        if face == faces[1] || face == faces[2] {
            assert_eq!(sorted(strip.clone()), sorted(faces.clone()));
            assert!(faces_chained(&row, &strip));
        } else {
            assert!(
                strip.is_empty(),
                "the middle rung is no side of an end face"
            );
        }
    }
    // Across the row there is one quad and then the border.
    let near = edge_at(&row, [0., 0., -0.5], [0.25, 0., -0.5]);
    let far = edge_at(&row, [0., 0., 0.5], [0.25, 0., 0.5]);
    assert_eq!(
        sorted(selection::edge_ring(&row, near)),
        sorted(vec![near, far])
    );
    assert_eq!(selection::face_loop(&row, faces[2], near), vec![faces[2]]);

    let cylinder = primitive(Primitive::Cylinder, Parameters::default());
    let upright = edges_where(&cylinder, |a, b| (a.y - b.y).abs() > 0.9);
    let ring = selection::edge_ring(&cylinder, upright[0]);
    assert_eq!(sorted(ring), sorted(upright.clone()));
    let wall = faces_where(&cylinder, |n| n.y.abs() < 0.1);
    let strip = selection::face_loop(&cylinder, wall[2], {
        let corners = &cylinder.face(wall[2]).unwrap().corners;
        // The second side of a wall quad runs down it.
        cylinder.data().edges
            [cylinder.prepared().edge_pairs[&pair([corners[1].vertex, corners[2].vertex])]]
            .id
    });
    assert_eq!(strip[0], wall[2]);
    assert_eq!(sorted(strip.clone()), sorted(wall.clone()));
    assert!(faces_chained(&cylinder, &strip));

    // From the rim the ring crosses the wall and ends at the cap, which has eight corners.
    let top = edge_at(
        &cylinder,
        [0.5, 0.5, 0.],
        (Vec3::new(0.5_f32.sqrt(), 0., 0.5_f32.sqrt()) * 0.5 + Vec3::Y * 0.5).to_array(),
    );
    let bottom = edge_at(
        &cylinder,
        [0.5, -0.5, 0.],
        (Vec3::new(0.5_f32.sqrt(), 0., 0.5_f32.sqrt()) * 0.5 - Vec3::Y * 0.5).to_array(),
    );
    assert_eq!(
        sorted(selection::edge_ring(&cylinder, top)),
        sorted(vec![top, bottom])
    );
    let cap = faces_where(&cylinder, |n| n.y > 0.9)[0];
    assert_eq!(selection::face_loop(&cylinder, cap, top), vec![cap]);
    let below = wall
        .iter()
        .copied()
        .find(|&face| selection::face_loop(&cylinder, face, top) == vec![face])
        .expect("the wall quad under the rim edge is a strip of itself");
    assert!(!selection::face_loop(&cylinder, below, bottom).is_empty());
}
