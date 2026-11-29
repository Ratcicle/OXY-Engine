//! Welding vertices: at a point and by distance.
use glam::{Mat4, Vec2, Vec3};
use oxy_core::{
    document::Primitive,
    geometry::{
        merge::Target,
        primitives::Parameters,
        selection::{Mode, Selection},
        *,
    },
};

fn cube() -> EditableMesh {
    primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap()
}
fn select(mode: Mode, ids: Vec<u32>) -> Selection {
    Selection {
        mode,
        ids,
        through: false,
    }
}
fn whole() -> Selection {
    select(Mode::Object, vec![])
}
fn counts(mesh: &EditableMesh) -> (usize, usize, usize) {
    let data = mesh.data();
    (data.vertices.len(), data.edges.len(), data.faces.len())
}
/// Every edge between two faces that run along it in opposite directions.
fn watertight(mesh: &EditableMesh) {
    for (i, e) in mesh.data().edges.iter().enumerate() {
        let uses = &mesh.prepared().incident_faces[i];
        assert_eq!(uses.len(), 2, "edge {}", e.id);
        assert_ne!(
            mesh.data().faces[uses[0].0].corners[uses[0].1].vertex,
            mesh.data().faces[uses[1].0].corners[uses[1].1].vertex,
            "winding {}",
            e.id
        );
    }
}
fn closed(mesh: &EditableMesh) {
    watertight(mesh);
    let (vertices, edges, faces) = counts(mesh);
    assert_eq!(vertices as isize - edges as isize + faces as isize, 2);
}
fn volume(mesh: &EditableMesh) -> f32 {
    mesh.prepared()
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = mesh.triangle_points(t);
            a.dot(b.cross(c)) / 6.
        })
        .sum()
}
fn area(mesh: &EditableMesh) -> f32 {
    mesh.prepared()
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = mesh.triangle_points(t);
            (b - a).cross(c - a).length() * 0.5
        })
        .sum()
}
fn vertices_where(mesh: &EditableMesh, test: impl Fn(Vec3) -> bool) -> Vec<u32> {
    mesh.data()
        .vertices
        .iter()
        .filter(|v| test(Vec3::from(v.position)))
        .map(|v| v.id)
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
fn bytes(mesh: &EditableMesh) -> Vec<u8> {
    serde_json::to_vec(mesh).unwrap()
}
/// Faces over `points`, each a list of indices into them, with a UV of its own per corner.
fn build(points: &[[f32; 3]], faces: &[&[usize]]) -> (EditableMesh, Vec<u32>) {
    let mut data = MeshData::default();
    let ids: Vec<u32> = points
        .iter()
        .map(|&p| data.add_vertex(Vec3::from(p)).unwrap())
        .collect();
    for (f, face) in faces.iter().enumerate() {
        data.add_face(
            face.iter()
                .enumerate()
                .map(|(c, &i)| Corner {
                    vertex: ids[i],
                    uv: [f as f32 * 0.1, c as f32 * 0.1],
                    normal: None,
                })
                .collect(),
        )
        .unwrap();
    }
    data.complete_edges().unwrap();
    (EditableMesh::new(data).unwrap(), ids)
}
/// Two unit cubes side by side, each a shell of its own: the second starts where the first ends.
fn two_boxes() -> EditableMesh {
    let mesh = cube();
    let all = select(Mode::Face, mesh.data().faces.iter().map(|f| f.id).collect());
    let copy = duplicate::apply(&mesh, &all).unwrap();
    edit::transform(&copy.mesh, &copy.selection, Mat4::from_translation(Vec3::X)).unwrap()
}

#[test]
fn merging_the_top_of_a_cube_at_the_centre_makes_a_pyramid() {
    let mesh = cube();
    let before = bytes(&mesh);
    let top = vertices_where(&mesh, |p| p.y > 0.);
    let out = merge::apply(&mesh, &select(Mode::Vertex, top.clone()), Target::Center).unwrap();
    assert_eq!(bytes(&mesh), before, "the source is left as it was");
    assert_eq!(out.removed, 3);
    let merged = &out.output.mesh;
    assert_eq!(counts(merged), (5, 8, 5));
    closed(merged);
    assert!((volume(merged) - 1. / 3.).abs() < 1e-6);
    assert_eq!(out.output.selection, select(Mode::Vertex, vec![top[0]]));
    assert!(out.output.new_faces.is_empty());
    assert_eq!(merged.position(top[0]).unwrap(), Vec3::new(0., 0.5, 0.));

    let lid = faces_where(&mesh, |n| n.y > 0.9)[0];
    assert!(merged.face(lid).is_none(), "one corner left: no face");
    let floor = faces_where(&mesh, |n| n.y < -0.9)[0];
    assert_eq!(
        merged.face(floor),
        mesh.face(floor),
        "untouched, normals and all"
    );
    for wall in faces_where(&mesh, |n| n.y.abs() < 0.1) {
        let old = &mesh.face(wall).unwrap().corners;
        let new = &merged.face(wall).unwrap().corners;
        assert_eq!(new.len(), 3);
        for corner in new {
            if corner.vertex == top[0] {
                // The corner left at the tip is one of the two that met there.
                assert!(
                    old.iter()
                        .any(|c| top.contains(&c.vertex) && c.uv == corner.uv)
                );
            } else {
                let same = old.iter().find(|c| c.vertex == corner.vertex).unwrap();
                assert_eq!(same.uv, corner.uv, "every corner keeps its own UV");
            }
            assert_eq!(corner.normal, None, "the face changed shape");
        }
    }
}

#[test]
fn the_target_says_where_the_vertex_ends_and_which_one_stays() {
    let mesh = cube();
    let top = vertices_where(&mesh, |p| p.y > 0.);
    let selection = select(Mode::Vertex, vec![top[2], top[0], top[3], top[1]]);
    let first = merge::apply(&mesh, &selection, Target::First).unwrap();
    assert_eq!(first.output.selection.ids, vec![top[2]]);
    assert_eq!(
        first.output.mesh.position(top[2]),
        mesh.position(top[2]),
        "the first one clicked does not move"
    );
    closed(&first.output.mesh);
    assert!((volume(&first.output.mesh) - 1. / 3.).abs() < 1e-6);

    let last = merge::apply(&mesh, &selection, Target::Last).unwrap();
    assert_eq!(last.output.selection.ids, vec![top[1]]);
    assert_eq!(last.output.mesh.position(top[1]), mesh.position(top[1]));
    assert!(last.output.mesh.position(top[2]).is_none());

    let point = Vec3::new(0., 2., 0.);
    let raised = merge::apply(&mesh, &selection, Target::Point(point)).unwrap();
    assert_eq!(raised.output.mesh.position(top[2]), Some(point));
    closed(&raised.output.mesh);
    assert!((volume(&raised.output.mesh) - 2.5 / 3.).abs() < 1e-6);

    for bad in [Vec3::NAN, Vec3::new(0., f32::INFINITY, 0.)] {
        let error = merge::apply(&mesh, &selection, Target::Point(bad))
            .err()
            .unwrap();
        assert!(error.contains("destino"), "{error}");
    }
}

#[test]
fn an_edge_or_a_face_can_be_merged_too() {
    let mesh = cube();
    let edge = &mesh.data().edges[0];
    let middle = edge
        .vertices
        .map(|v| mesh.position(v).unwrap())
        .iter()
        .sum::<Vec3>()
        / 2.;
    let out = merge::apply(&mesh, &select(Mode::Edge, vec![edge.id]), Target::Center).unwrap();
    assert_eq!(out.removed, 1);
    assert_eq!(counts(&out.output.mesh), (7, 11, 6));
    closed(&out.output.mesh);
    assert!(out.output.mesh.edge(edge.id).is_none());
    assert_eq!(out.output.selection.mode, Mode::Vertex);
    assert_eq!(
        out.output.mesh.position(out.output.selection.ids[0]),
        Some(middle)
    );

    let lid = faces_where(&mesh, |n| n.y > 0.9);
    let out = merge::apply(&mesh, &select(Mode::Face, lid), Target::Center).unwrap();
    assert_eq!(out.removed, 3);
    assert_eq!(counts(&out.output.mesh), (5, 8, 5));
    closed(&out.output.mesh);
}

#[test]
fn too_few_vertices_are_refused() {
    let mesh = cube();
    let one = mesh.data().vertices[0].id;
    for selection in [
        select(Mode::Vertex, vec![one]),
        select(Mode::Vertex, vec![one, one]),
        select(Mode::Vertex, vec![one, 9999]),
        select(Mode::Vertex, vec![]),
        select(Mode::Object, vec![one, mesh.data().vertices[1].id]),
    ] {
        let error = merge::apply(&mesh, &selection, Target::Center)
            .err()
            .unwrap();
        assert!(error.contains("pelo menos dois vértices"), "{error}");
    }
}

#[test]
fn a_cylinder_cap_merges_into_the_tip_of_a_cone() {
    let mesh = primitives::generate(Primitive::Cylinder, 8, Parameters::default()).unwrap();
    let rim = vertices_where(&mesh, |p| p.y > 0.);
    assert_eq!(rim.len(), 8);
    let out = merge::apply(&mesh, &select(Mode::Vertex, rim), Target::Center).unwrap();
    assert_eq!(out.removed, 7);
    let cone = &out.output.mesh;
    assert_eq!(counts(cone), (9, 16, 9));
    closed(cone);
    // An octagon of radius 0.5 under a tip one unit above it.
    let base = 2. * 2f32.sqrt() * 0.25;
    assert!((volume(cone) - base / 3.).abs() < 1e-6);
    let floor = faces_where(&mesh, |n| n.y < -0.9)[0];
    assert_eq!(cone.face(floor), mesh.face(floor));
}

#[test]
fn a_folded_face_survives_the_merge_of_one_of_its_sides() {
    let mesh = cube();
    let pulled = mesh.data().vertices[0].id;
    let mesh = edit::transform(
        &mesh,
        &select(Mode::Vertex, vec![pulled]),
        Mat4::from_translation(Vec3::new(0.2, 0.3, 0.1)),
    )
    .unwrap();
    assert_eq!(mesh.prepared().folded.len(), 3);
    let edge = mesh
        .data()
        .edges
        .iter()
        .find(|e| e.vertices.contains(&pulled))
        .unwrap();
    let other = edge
        .vertices
        .iter()
        .copied()
        .find(|&v| v != pulled)
        .unwrap();
    let out = merge::apply(
        &mesh,
        &select(Mode::Vertex, vec![other, pulled]),
        Target::First,
    )
    .unwrap();
    let merged = &out.output.mesh;
    assert_eq!(counts(merged), (7, 11, 6));
    closed(merged);
    assert!(merged.position(pulled).is_none());
    // The two faces along the merged edge are triangles now. The third face of the corner is a
    // quad from the neighbour to the far side of the cube, and bends along one of its diagonals.
    let folded: Vec<u32> = merged.prepared().folded.iter().copied().collect();
    assert_eq!(folded.len(), 1);
    assert_eq!(merged.face(folded[0]).unwrap().corners.len(), 4);
    let fold = merged.fold_segments(folded[0]);
    assert_eq!(fold.len(), 1);
    // Bent from the neighbour, a pyramid over the whole far side is gone; bent the other way,
    // only the corner.
    let missing = if fold[0].contains(&other) {
        1. / 3.
    } else {
        1. / 6.
    };
    assert!((volume(merged) - (1. - missing)).abs() < 1e-6);
}

#[test]
fn a_pinched_outline_splits_and_its_thin_sides_disappear() {
    // Opposite corners of a lone quad: both sides of the pinch are left with two corners.
    let (quad, ids) = build(
        &[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
        &[&[0, 1, 2, 3]],
    );
    let out = merge::apply(
        &quad,
        &select(Mode::Vertex, vec![ids[0], ids[2]]),
        Target::Center,
    )
    .unwrap();
    assert_eq!(out.removed, 1);
    assert_eq!(counts(&out.output.mesh), (3, 2, 0));

    // Opposite corners of a hexagon: each side of the pinch is a triangle.
    let hexagon: Vec<[f32; 3]> = (0..6)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::TAU / 6.;
            [angle.cos(), angle.sin(), 0.]
        })
        .collect();
    let (mesh, ids) = build(&hexagon, &[&[0, 1, 2, 3, 4, 5]]);
    let face = mesh.data().faces[0].clone();
    let out = merge::apply(
        &mesh,
        &select(Mode::Vertex, vec![ids[0], ids[3]]),
        Target::Center,
    )
    .unwrap();
    let merged = &out.output.mesh;
    assert_eq!(counts(merged), (5, 6, 2));
    assert!(merged.face(face.id).is_some(), "one part keeps the face");
    assert!((area(merged) - 3f32.sqrt() / 2.).abs() < 1e-6);
    assert!(out.output.new_faces.is_empty());
    for part in &merged.data().faces {
        assert_eq!(part.corners.len(), 3);
        for corner in &part.corners {
            let source = if corner.vertex == ids[0] {
                // The tip is one of the two corners that met.
                face.corners
                    .iter()
                    .find(|c| [ids[0], ids[3]].contains(&c.vertex) && c.uv == corner.uv)
            } else {
                face.corners.iter().find(|c| c.vertex == corner.vertex)
            };
            assert_eq!(source.map(|c| c.uv), Some(corner.uv));
        }
    }
}

#[test]
fn welding_two_boxes_by_distance_drops_the_wall_between_them() {
    let mesh = two_boxes();
    assert_eq!(counts(&mesh), (16, 24, 12));
    let before = bytes(&mesh);
    let out = merge::by_distance(&mesh, &whole(), 0.001).unwrap();
    assert_eq!(bytes(&mesh), before);
    assert_eq!(out.removed, 4);
    let welded = &out.output.mesh;
    assert_eq!(counts(welded), (12, 20, 10));
    closed(welded);
    assert!((volume(welded) - 2.).abs() < 1e-6);
    assert_eq!(out.output.selection, whole());
    assert!(out.output.new_faces.is_empty());
    for face in &welded.data().faces {
        let old = mesh.face(face.id).unwrap();
        assert!(
            face.corners
                .iter()
                .any(|c| (welded.position(c.vertex).unwrap().x - 0.5).abs() > 1e-3),
            "no face is left on the plane where the boxes met"
        );
        assert_eq!(
            face.corners.iter().map(|c| c.uv).collect::<Vec<_>>(),
            old.corners.iter().map(|c| c.uv).collect::<Vec<_>>(),
            "the faces that stay keep their painting"
        );
    }
}

#[test]
fn a_weld_that_would_crowd_an_edge_is_refused() {
    let mesh = two_boxes();
    // Only the front pair of the four pairs: the edge between them would carry four faces.
    let front = vertices_where(&mesh, |p| (p.x - 0.5).abs() < 1e-3 && p.z > 0.);
    assert_eq!(front.len(), 4);
    let error = merge::by_distance(&mesh, &select(Mode::Vertex, front), 0.001)
        .err()
        .unwrap();
    assert!(error.contains("mais de duas faces"), "{error}");
}

#[test]
fn copies_left_in_place_weld_back_into_the_original() {
    let mesh = cube();
    let all = select(Mode::Face, mesh.data().faces.iter().map(|f| f.id).collect());
    let doubled = duplicate::apply(&mesh, &all).unwrap().mesh;
    assert_eq!(counts(&doubled), (16, 24, 12));
    let out = merge::by_distance(&doubled, &whole(), 1e-4).unwrap();
    assert_eq!(out.removed, 8);
    let welded = &out.output.mesh;
    assert_eq!(counts(welded), (8, 12, 6));
    closed(welded);
    assert!((volume(welded) - 1.).abs() < 1e-6);
    for face in &mesh.data().faces {
        let kept = welded
            .face(face.id)
            .expect("the first of two equal faces stays");
        for (old, new) in face.corners.iter().zip(&kept.corners) {
            assert_eq!((old.vertex, old.uv), (new.vertex, new.uv));
        }
    }
}

#[test]
fn distance_groups_meet_at_their_centre_and_reach_no_further() {
    let mut data = MeshData::default();
    let ids = [0., 0.6, 1.2, 5.].map(|x| data.add_vertex(Vec3::new(x, 0., 0.)).unwrap());
    let mesh = EditableMesh::new(data).unwrap();
    let out = merge::by_distance(&mesh, &whole(), 1.).unwrap();
    // The third is within reach of the second, but not of the first, which is where the group
    // is measured from.
    assert_eq!(out.removed, 1);
    let welded = &out.output.mesh;
    assert_eq!(welded.position(ids[0]), Some(Vec3::new(0.3, 0., 0.)));
    assert!(welded.position(ids[1]).is_none());
    assert_eq!(welded.position(ids[2]), mesh.position(ids[2]));
    assert_eq!(welded.position(ids[3]), mesh.position(ids[3]));

    // Only the selection takes part, and its ids follow the vertices that stay.
    let picked = select(Mode::Vertex, vec![ids[2], ids[1], ids[3]]);
    let out = merge::by_distance(&mesh, &picked, 1.).unwrap();
    assert_eq!(out.removed, 1);
    assert_eq!(out.output.selection.ids, vec![ids[1], ids[3]]);
    assert!(
        out.output
            .mesh
            .position(ids[1])
            .unwrap()
            .abs_diff_eq(Vec3::new(0.9, 0., 0.), 1e-6)
    );
    assert_eq!(out.output.mesh.position(ids[0]), mesh.position(ids[0]));

    let nothing = merge::by_distance(&mesh, &whole(), 0.5).unwrap();
    assert_eq!(nothing.removed, 0);
    assert!(nothing.output.mesh.shares_storage(&mesh));
}

#[test]
fn distance_and_selection_are_checked() {
    let mesh = two_boxes();
    for distance in [0., -1., f32::NAN, f32::INFINITY] {
        let error = merge::by_distance(&mesh, &whole(), distance).err().unwrap();
        assert!(error.contains("distância maior que zero"), "{error}");
    }
    let one = mesh.data().vertices[0].id;
    for selection in [
        select(Mode::Vertex, vec![one]),
        select(Mode::Edge, vec![]),
        select(Mode::Face, vec![9999]),
    ] {
        let error = merge::by_distance(&mesh, &selection, 0.1).err().unwrap();
        assert!(error.contains("pelo menos dois vértices"), "{error}");
    }
}

#[test]
fn a_volume_pressed_flat_is_refused() {
    // A tetrahedron: welding two of its corners leaves two triangles back to back.
    let (mesh, ids) = build(
        &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        &[&[0, 2, 1], &[0, 1, 3], &[1, 2, 3], &[0, 3, 2]],
    );
    closed(&mesh);
    let before = bytes(&mesh);
    let error = merge::apply(
        &mesh,
        &select(Mode::Vertex, vec![ids[2], ids[3]]),
        Target::Center,
    )
    .err()
    .unwrap();
    assert!(error.contains("achataria um volume"), "{error}");
    assert_eq!(bytes(&mesh), before);
}

#[test]
fn two_different_faces_on_the_same_vertices_are_refused() {
    // A square and a quad that goes a, tip, b, d: once the tip lands on c they use the same
    // four vertices in different orders.
    let (mesh, ids) = build(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 1., 0.],
            [0., 1., 0.],
            [0.5, 0.5, 5.],
        ],
        &[&[0, 1, 2, 3], &[0, 4, 1, 3]],
    );
    let error = merge::apply(
        &mesh,
        &select(Mode::Vertex, vec![ids[4], ids[2]]),
        Target::Last,
    )
    .err()
    .unwrap();
    assert!(error.contains("duas faces diferentes"), "{error}");
}

#[test]
fn a_merge_that_leaves_an_edge_without_length_says_what_to_do() {
    let mesh = cube();
    let top = vertices_where(&mesh, |p| p.y > 0.);
    let below = vertices_where(&mesh, |p| p.y < 0.)[0];
    // The welded vertex would sit exactly on a neighbour it still has an edge to.
    let error = merge::apply(
        &mesh,
        &select(Mode::Vertex, top),
        Target::Point(mesh.position(below).unwrap()),
    )
    .err()
    .unwrap();
    assert!(error.contains("outro destino"), "{error}");
}

#[test]
fn uvs_of_a_corner_are_never_averaged() {
    let mesh = cube();
    let edge = &mesh.data().edges[0];
    let out = merge::apply(&mesh, &select(Mode::Edge, vec![edge.id]), Target::Center).unwrap();
    let old: Vec<Vec2> = mesh
        .data()
        .faces
        .iter()
        .flat_map(|f| f.corners.iter().map(|c| Vec2::from(c.uv)))
        .collect();
    for corner in out.output.mesh.data().faces.iter().flat_map(|f| &f.corners) {
        assert!(old.contains(&Vec2::from(corner.uv)));
    }
}
