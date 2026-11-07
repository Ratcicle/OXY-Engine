//! A face whose corners leave its plane bends along a diagonal instead of being refused.
use glam::{Mat4, Vec2, Vec3};
use oxy_core::{
    document::Primitive,
    geometry::{
        ComponentId, Corner, EditableMesh, MeshData, bevel, cuts, edit, inset, operations,
        primitives::{self, Parameters},
        selection::{Mode, Selection},
        uv,
    },
};

fn cube() -> EditableMesh {
    primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap()
}
fn select(mode: Mode, ids: Vec<ComponentId>) -> Selection {
    Selection {
        mode,
        ids,
        through: false,
    }
}
fn translation(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}
/// A cube with one corner pulled out, as the first move of a box modeller.
fn pulled_cube() -> (EditableMesh, ComponentId) {
    let mesh = cube();
    let vertex = mesh.data().vertices[0].id;
    let pulled = edit::transform(
        &mesh,
        &select(Mode::Vertex, vec![vertex]),
        translation(0.2, 0.3, 0.1),
    )
    .unwrap();
    (pulled, vertex)
}
fn polygon(points: &[[f32; 3]]) -> MeshData {
    let mut data = MeshData::default();
    let corners = points
        .iter()
        .map(|&p| Corner {
            vertex: data.add_vertex(Vec3::from(p)).unwrap(),
            uv: Vec2::new(p[0], p[1]).to_array(),
            normal: None,
        })
        .collect();
    data.add_face(corners).unwrap();
    data.complete_edges().unwrap();
    data
}
fn surface(mesh: &EditableMesh) -> f32 {
    mesh.prepared()
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = mesh.triangle_points(t);
            (b - a).cross(c - a).length() * 0.5
        })
        .sum()
}
/// The triangles of a face, as sorted vertex ids, whatever the order of its corner list.
fn triangles_of(mesh: &EditableMesh, face: ComponentId) -> Vec<[ComponentId; 3]> {
    let corners = &mesh.face(face).unwrap().corners;
    let mut found: Vec<_> = mesh
        .prepared()
        .triangles
        .iter()
        .filter(|t| t.face == face)
        .map(|t| {
            let mut vertices = t.corners.map(|i| corners[i].vertex);
            vertices.sort_unstable();
            vertices
        })
        .collect();
    found.sort_unstable();
    found
}

#[test]
fn moving_one_vertex_or_edge_of_a_cube_folds_the_faces_it_touches() {
    let (pulled, vertex) = pulled_cube();
    let touching: Vec<_> = pulled
        .data()
        .faces
        .iter()
        .filter(|f| f.corners.iter().any(|c| c.vertex == vertex))
        .map(|f| f.id)
        .collect();
    assert_eq!(touching.len(), 3);
    for face in &pulled.data().faces {
        assert_eq!(face.corners.len(), 4, "the faces stay four-sided");
        assert_eq!(
            pulled.prepared().folded.contains(&face.id),
            touching.contains(&face.id),
            "only the faces at the vertex fold"
        );
    }
    assert_eq!(pulled.prepared().triangles.len(), 12);

    let mesh = cube();
    let moved = edit::transform(
        &mesh,
        &select(Mode::Edge, vec![mesh.data().edges[0].id]),
        translation(0.2, 0.2, 0.),
    )
    .unwrap();
    assert!(!moved.prepared().folded.is_empty());

    let tiny = edit::transform(
        &mesh,
        &select(Mode::Vertex, vec![mesh.data().vertices[0].id]),
        translation(0.01, 0., 0.),
    )
    .unwrap();
    assert!(!tiny.prepared().folded.is_empty());
}

#[test]
fn planar_faces_keep_the_triangles_they_always_had() {
    let mesh = cube();
    assert!(mesh.prepared().folded.is_empty());
    for t in &mesh.prepared().triangles {
        assert!(
            t.corners == [0, 1, 2] || t.corners == [0, 2, 3],
            "convex faces keep their fan from the first corner: {:?}",
            t.corners
        );
    }
    let moved = edit::transform(
        &mesh,
        &select(Mode::Face, vec![mesh.data().faces[0].id]),
        translation(0., 0., 1.),
    )
    .unwrap();
    assert!(
        moved.prepared().folded.is_empty(),
        "moving a whole face along its normal keeps everything planar"
    );
}

#[test]
fn the_other_diagonal_changes_the_shape_and_nothing_else() {
    let (pulled, vertex) = pulled_cube();
    let face = pulled
        .data()
        .faces
        .iter()
        .find(|f| f.corners.iter().any(|c| c.vertex == vertex))
        .unwrap()
        .clone();
    let selection = select(Mode::Face, vec![face.id]);
    let swapped = edit::swap_diagonal(&pulled, &selection).unwrap();
    assert_ne!(
        triangles_of(&pulled, face.id),
        triangles_of(&swapped, face.id)
    );
    assert_eq!(pulled.data().vertices, swapped.data().vertices);
    assert_eq!(pulled.data().edges, swapped.data().edges);
    let after = swapped.face(face.id).unwrap();
    for corner in &after.corners {
        assert!(
            face.corners.contains(corner),
            "every corner keeps its vertex and its UV"
        );
    }
    let back = edit::swap_diagonal(&swapped, &selection).unwrap();
    assert_eq!(triangles_of(&pulled, face.id), triangles_of(&back, face.id));

    let flat = cube();
    let error =
        edit::swap_diagonal(&flat, &select(Mode::Face, vec![flat.data().faces[0].id])).unwrap_err();
    assert!(error.contains("plana"), "{error}");
}

#[test]
fn a_concave_fold_uses_the_only_diagonal_that_stays_on_the_surface() {
    // The second corner dents the quad inwards; the diagonal through it is the valid one.
    let dented = [[0., 0., 0.], [1., 1., 0.05], [2., 0., 0.], [1., 3., 0.]];
    let mesh = EditableMesh::new(polygon(&dented)).unwrap();
    let face = mesh.data().faces[0].id;
    assert!(mesh.prepared().folded.contains(&face));
    let points = |t: &oxy_core::geometry::Triangle| {
        let [a, b, c] = mesh.triangle_points(t);
        (b - a).cross(c - a)
    };
    let [first, second] = [&mesh.prepared().triangles[0], &mesh.prepared().triangles[1]];
    assert!(points(first).dot(points(second)) > 0., "no side folds back");
    let error = edit::swap_diagonal(&mesh, &select(Mode::Face, vec![face])).unwrap_err();
    assert!(error.contains("diagonal atual"), "{error}");
}

#[test]
fn a_crossed_outline_and_a_face_without_area_are_still_refused() {
    let crossed = polygon(&[[0., 0., 0.], [2., 2., 0.], [0., 2., 0.], [2., 0., 0.]]);
    let error = EditableMesh::new(crossed).unwrap_err();
    assert!(error.contains("contorno"), "{error}");
    assert!(!error.contains("Face "), "no internal ids: {error}");
    let line = polygon(&[[0., 0., 0.], [1., 0., 0.], [2., 0., 0.], [3., 0., 0.]]);
    assert!(EditableMesh::new(line).is_err());
}

#[test]
fn a_many_sided_face_folds_too() {
    let hexagon: Vec<[f32; 3]> = (0..6)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::TAU / 6.;
            let height = if i == 2 { 0.4 } else { 0. };
            [angle.cos() * 2., angle.sin() * 2., height]
        })
        .collect();
    let mesh = EditableMesh::new(polygon(&hexagon)).unwrap();
    assert!(mesh.prepared().folded.contains(&mesh.data().faces[0].id));
    assert_eq!(mesh.prepared().triangles.len(), 4);
    assert!(surface(&mesh) > 0.);
}

#[test]
fn a_folded_face_survives_saving_and_opening() {
    let (pulled, _) = pulled_cube();
    let text = serde_json::to_string(&pulled).unwrap();
    let opened: EditableMesh = serde_json::from_str(&text).unwrap();
    assert_eq!(pulled, opened);
    assert_eq!(pulled.prepared().folded, opened.prepared().folded);
    for face in &pulled.data().faces {
        assert_eq!(
            triangles_of(&pulled, face.id),
            triangles_of(&opened, face.id),
            "it reopens with the same fold"
        );
    }
}

#[test]
fn flipping_a_folded_face_keeps_its_fold() {
    let (pulled, vertex) = pulled_cube();
    let face = pulled
        .data()
        .faces
        .iter()
        .find(|f| f.corners.iter().any(|c| c.vertex == vertex))
        .unwrap()
        .id;
    let selection = select(Mode::Face, vec![face]);
    let flipped = operations::flip(&pulled, &selection).unwrap().mesh;
    assert_eq!(triangles_of(&pulled, face), triangles_of(&flipped, face));
    let index = |m: &EditableMesh| m.prepared().faces[&face];
    assert!(
        pulled.prepared().face_normals[index(&pulled)]
            .dot(flipped.prepared().face_normals[index(&flipped)])
            < 0.,
        "it does face the other way"
    );
}

#[test]
fn triangulating_a_folded_face_keeps_its_shape() {
    let (pulled, _) = pulled_cube();
    let folded: Vec<_> = pulled.prepared().folded.iter().copied().collect();
    let triangles = edit::triangulate(&pulled, &select(Mode::Face, folded)).unwrap();
    assert!(triangles.prepared().folded.is_empty());
    assert!((surface(&pulled) - surface(&triangles)).abs() < 1e-5);
}

#[test]
fn cutting_next_to_a_fold_leaves_the_shape_of_the_folded_face() {
    let (pulled, vertex) = pulled_cube();
    // An edge that does not touch the pulled corner: the strip around it leaves one of the
    // folded faces beside the cut.
    let far = pulled
        .data()
        .edges
        .iter()
        .find(|e| !e.vertices.contains(&vertex))
        .unwrap()
        .id;
    let cut = cuts::loop_cut(&pulled, far, 1, 0.).unwrap().output.mesh;
    assert!(
        cut.data().faces.len() > pulled.data().faces.len(),
        "the strip was cut"
    );
    let area_of = |mesh: &EditableMesh, face: ComponentId| -> f32 {
        mesh.prepared()
            .triangles
            .iter()
            .filter(|t| t.face == face)
            .map(|t| {
                let [a, b, c] = mesh.triangle_points(t);
                (b - a).cross(c - a).length() * 0.5
            })
            .sum()
    };
    let mut folded_beside_the_cut = 0;
    for face in &pulled.data().faces {
        let after = cut.face(face.id).unwrap();
        let whole = face
            .corners
            .iter()
            .all(|c| after.corners.iter().any(|d| d.vertex == c.vertex));
        if whole && pulled.prepared().folded.contains(&face.id) {
            folded_beside_the_cut += 1;
            assert!(cut.prepared().folded.contains(&face.id));
            assert!(
                (area_of(&pulled, face.id) - area_of(&cut, face.id)).abs() < 1e-5,
                "and its surface stayed where it was"
            );
        }
    }
    assert_eq!(folded_beside_the_cut, 1);
}

#[test]
fn a_point_on_the_side_of_a_folded_face_does_not_move_its_diagonal() {
    let quad = [[0., 0., 0.], [2., 0., 0.], [2., 2., 1.], [0., 2., 0.]];
    let mesh = EditableMesh::new(polygon(&quad)).unwrap();
    let mut data = mesh.data().clone();
    let (a, b) = (
        Vec3::from(mesh.data().vertices[0].position),
        Vec3::from(mesh.data().vertices[1].position),
    );
    let middle = data.add_vertex(a.lerp(b, 0.5)).unwrap();
    let corner = Corner {
        vertex: middle,
        uv: [1., 0.],
        normal: None,
    };
    data.faces[0].corners.insert(1, corner);
    let [first, second] = [mesh.data().vertices[0].id, mesh.data().vertices[1].id];
    data.edges
        .retain(|e| !(e.vertices.contains(&first) && e.vertices.contains(&second)));
    data.complete_edges().unwrap();
    let cut = EditableMesh::new(data).unwrap();
    assert!((surface(&mesh) - surface(&cut)).abs() < 1e-5);
}

#[test]
fn the_knife_crosses_a_folded_face() {
    let quad = [[0., 0., 0.], [2., 0., 0.], [2., 2., 1.], [0., 2., 0.]];
    let mesh = EditableMesh::new(polygon(&quad)).unwrap();
    let face = mesh.data().faces[0].id;
    let edges: Vec<_> = {
        let corners = &mesh.face(face).unwrap().corners;
        (0..4)
            .map(|i| {
                let pair =
                    oxy_core::geometry::pair([corners[i].vertex, corners[(i + 1) % 4].vertex]);
                mesh.data().edges[mesh.prepared().edge_pairs[&pair]].id
            })
            .collect()
    };
    let segment = cuts::Segment {
        face,
        from: cuts::Point {
            edge: edges[0],
            factor: 0.5,
        },
        to: cuts::Point {
            edge: edges[2],
            factor: 0.5,
        },
    };
    let cut = cuts::knife(&mesh, &[segment]).unwrap();
    assert_eq!(cut.output.mesh.data().faces.len(), 2);
}

#[test]
fn extruding_works_and_the_tools_that_need_a_plane_say_so() {
    let (pulled, vertex) = pulled_cube();
    let folded = pulled
        .data()
        .faces
        .iter()
        .find(|f| f.corners.iter().any(|c| c.vertex == vertex))
        .unwrap()
        .id;
    let selection = select(Mode::Face, vec![folded]);
    let normal = pulled.prepared().face_normals[pulled.prepared().faces[&folded]];
    let extruded = operations::extrude(&pulled, &selection, normal * 0.5, false).unwrap();
    assert!(extruded.mesh.data().faces.len() > pulled.data().faces.len());

    let Err(error) = inset::apply(&pulled, &selection, 50., Vec3::ZERO, false) else {
        panic!("the inset needs a planar face");
    };
    assert!(error.contains("faces planas"), "{error}");
    assert!(error.contains("Triangule"), "{error}");

    let Err(error) = bevel::apply(&pulled, &select(Mode::Vertex, vec![vertex]), 0.05, 1) else {
        panic!("the bevel needs planar faces around the corner");
    };
    assert!(error.contains("faces planas"), "{error}");
}

#[test]
fn uv_islands_follow_the_edges_that_share_their_uvs() {
    let mesh = primitives::generate(Primitive::Cylinder, 8, Parameters::default()).unwrap();
    let every_face: Vec<_> = mesh.data().faces.iter().map(|f| f.id).collect();
    let mut seen = std::collections::HashSet::new();
    let mut islands = 0;
    for &face in &every_face {
        if seen.contains(&face) {
            continue;
        }
        let island = uv::island(&mesh, face);
        assert!(island.contains(&face));
        for member in &island {
            assert_eq!(
                uv::island(&mesh, *member),
                island,
                "an island is the same from any of its faces"
            );
            assert!(seen.insert(*member), "islands do not overlap");
        }
        islands += 1;
    }
    assert_eq!(seen.len(), every_face.len());
    assert!(islands >= 1);

    let cube = cube();
    let lonely = uv::island(&cube, cube.data().faces[0].id);
    assert!(
        lonely.len() < cube.data().faces.len(),
        "the atlas of a cube keeps its faces apart"
    );
    assert!(uv::island(&cube, u32::MAX).is_empty());
}
