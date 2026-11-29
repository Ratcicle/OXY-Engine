//! A face whose corners leave its plane bends along a diagonal instead of being refused.
use glam::{Mat4, Vec2, Vec3};
use oxy_core::{
    document::Primitive,
    geometry::{
        ComponentId, Corner, EditableMesh, MeshData, bevel, cuts, edit, inset, operations,
        primitives::{self, Parameters},
        selection::{Mode, Selection},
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
fn area_of(mesh: &EditableMesh, face: ComponentId) -> f32 {
    mesh.prepared()
        .triangles
        .iter()
        .filter(|t| t.face == face)
        .map(|t| {
            let [a, b, c] = mesh.triangle_points(t);
            (b - a).cross(c - a).length() * 0.5
        })
        .sum()
}
fn edge_between(mesh: &EditableMesh, a: ComponentId, b: ComponentId) -> ComponentId {
    mesh.data().edges[mesh.prepared().edge_pairs[&oxy_core::geometry::pair([a, b])]].id
}
/// The sides of a face, in the order of its corners.
fn sides_of(mesh: &EditableMesh, face: ComponentId) -> Vec<ComponentId> {
    let corners = &mesh.face(face).unwrap().corners;
    (0..corners.len())
        .map(|i| {
            edge_between(
                mesh,
                corners[i].vertex,
                corners[(i + 1) % corners.len()].vertex,
            )
        })
        .collect()
}
fn cut_point(edge: ComponentId) -> cuts::Point {
    cuts::Point { edge, factor: 0.5 }
}
/// The fold lines of a face, whatever the order of its corner list.
fn folds_of(mesh: &EditableMesh, face: ComponentId) -> Vec<[ComponentId; 2]> {
    let mut folds = mesh.fold_segments(face);
    folds.sort_unstable();
    folds
}
/// The single face of `mesh` with a point added in the middle of the side after `corner`.
fn with_side_point(mesh: &EditableMesh, corner: usize) -> EditableMesh {
    let mut data = mesh.data().clone();
    let corners = data.faces[0].corners.clone();
    let (first, second) = (&corners[corner], &corners[(corner + 1) % corners.len()]);
    let (a, b) = (
        mesh.position(first.vertex).unwrap(),
        mesh.position(second.vertex).unwrap(),
    );
    let middle = Corner {
        vertex: data.add_vertex(a.lerp(b, 0.5)).unwrap(),
        uv: Vec2::from(first.uv)
            .lerp(Vec2::from(second.uv), 0.5)
            .to_array(),
        normal: None,
    };
    data.faces[0].corners.insert(corner + 1, middle);
    data.edges
        .retain(|e| !(e.vertices.contains(&first.vertex) && e.vertices.contains(&second.vertex)));
    data.complete_edges().unwrap();
    EditableMesh::new(data).unwrap()
}
fn folded_hexagon() -> EditableMesh {
    let hexagon: Vec<[f32; 3]> = (0..6)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::TAU / 6.;
            let height = if i == 2 { 0.4 } else { 0. };
            [angle.cos() * 2., angle.sin() * 2., height]
        })
        .collect();
    EditableMesh::new(polygon(&hexagon)).unwrap()
}
/// An L-shaped outline with the corner of its notch raised: the concave case of ear clipping.
fn folded_concave_ngon() -> EditableMesh {
    EditableMesh::new(polygon(&[
        [0., 0., 0.],
        [2., 0., 0.],
        [2., 1., 0.],
        [1., 1., 0.3],
        [1., 2., 0.],
        [0., 2., 0.],
    ]))
    .unwrap()
}
/// An eight-sided cylinder with one corner of its top cap raised, and that cap.
fn raised_cap() -> (EditableMesh, ComponentId) {
    let mesh = primitives::generate(Primitive::Cylinder, 8, Parameters::default()).unwrap();
    let cap = mesh
        .data()
        .faces
        .iter()
        .find(|f| {
            f.corners.len() == 8
                && f.corners
                    .iter()
                    .all(|c| mesh.position(c.vertex).unwrap().y > 0.)
        })
        .unwrap();
    let raised = edit::transform(
        &mesh,
        &select(Mode::Vertex, vec![cap.corners[3].vertex]),
        translation(0., 0.3, 0.),
    )
    .unwrap();
    assert!(raised.prepared().folded.contains(&cap.id));
    (raised, cap.id)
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
fn a_folded_ngon_says_why_it_has_no_other_diagonal() {
    let mesh = folded_hexagon();
    let error =
        edit::swap_diagonal(&mesh, &select(Mode::Face, vec![mesh.data().faces[0].id])).unwrap_err();
    assert!(error.contains("quatro cantos"), "{error}");
    assert!(!error.contains("plana"), "{error}");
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
fn flipping_a_folded_ngon_keeps_its_fold() {
    let hexagon = folded_hexagon();
    for mesh in [
        with_side_point(&hexagon, 4),
        with_side_point(&hexagon, 0),
        folded_concave_ngon(),
        with_side_point(&folded_concave_ngon(), 1),
    ] {
        let face = mesh.data().faces[0].id;
        let selection = select(Mode::Face, vec![face]);
        let flipped = operations::flip(&mesh, &selection).unwrap().mesh;
        assert_eq!(triangles_of(&mesh, face), triangles_of(&flipped, face));
        assert!((surface(&mesh) - surface(&flipped)).abs() < 1e-5);
        assert!(
            mesh.prepared().face_normals[0].dot(flipped.prepared().face_normals[0]) < 0.,
            "it does face the other way"
        );
        let normal = flipped.prepared().face_normals[0];
        for t in &flipped.prepared().triangles {
            let [a, b, c] = flipped.triangle_points(t);
            assert!(
                (b - a).cross(c - a).dot(normal) > 0.,
                "its triangles turn with it"
            );
        }
    }
}

#[test]
fn moving_or_mirroring_a_folded_ngon_keeps_its_folds() {
    let notched = EditableMesh::new(polygon(&[
        [0., 0., 0.],
        [3., 0., 0.],
        [3., 1., 0.],
        [1., 1., 0.3],
        [1., 3., 0.],
        [0., 3., 0.],
    ]))
    .unwrap();
    let ridge = EditableMesh::new(polygon(&[
        [0., 0., 0.],
        [1., 0., 0.4],
        [2., 0., 0.],
        [2., 1., 0.],
        [1., 1., 0.4],
        [0., 1., 0.],
    ]))
    .unwrap();
    for mesh in [folded_concave_ngon(), notched, ridge] {
        let face = mesh.data().faces[0].id;
        assert!(mesh.prepared().folded.contains(&face));
        let whole = select(Mode::Face, vec![face]);
        for delta in [
            Mat4::from_rotation_z(std::f32::consts::PI),
            Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Mat4::from_scale(Vec3::new(-1., 1., 1.)),
            Mat4::from_scale(Vec3::new(1., -1., 1.)),
            translation(-5., 7., 2.),
        ] {
            let moved = edit::transform(&mesh, &whole, delta).unwrap();
            assert_eq!(folds_of(&mesh, face), folds_of(&moved, face), "{delta:?}");
            assert_eq!(triangles_of(&mesh, face), triangles_of(&moved, face));
        }
    }
}

/// The top of a cube whose four upright edges were rounded, and that cube.
fn cube_with_rounded_top(width: f32, segments: u32) -> (EditableMesh, ComponentId) {
    let mesh = cube();
    let upright: Vec<_> = mesh
        .data()
        .edges
        .iter()
        .filter(|e| {
            let [a, b] = e.vertices.map(|v| mesh.position(v).unwrap());
            (a.x - b.x).abs() < 1e-6 && (a.z - b.z).abs() < 1e-6
        })
        .map(|e| e.id)
        .collect();
    assert_eq!(upright.len(), 4);
    let rounded = bevel::apply(&mesh, &select(Mode::Edge, upright), width, segments)
        .unwrap()
        .mesh;
    let top = rounded
        .data()
        .faces
        .iter()
        .find(|f| {
            f.corners.len() > 4
                && f.corners
                    .iter()
                    .all(|c| rounded.position(c.vertex).unwrap().y > 0.)
        })
        .unwrap()
        .id;
    (rounded, top)
}

#[test]
fn a_face_with_small_rounded_corners_folds_at_any_of_them() {
    for (width, segments, corners) in [(0.01, 8, 36), (0.005, 4, 20), (0.02, 12, 52)] {
        let (rounded, top) = cube_with_rounded_top(width, segments);
        let outline = rounded.face(top).unwrap().corners.clone();
        assert_eq!(outline.len(), corners);
        assert!(!rounded.prepared().folded.contains(&top));
        for corner in &outline {
            let raised = edit::transform(
                &rounded,
                &select(Mode::Vertex, vec![corner.vertex]),
                translation(0., 0.1, 0.),
            )
            .unwrap();
            assert!(raised.prepared().folded.contains(&top));
            assert_eq!(triangles_of(&raised, top).len(), corners - 2);
        }
    }
}

#[test]
fn a_face_with_small_rounded_corners_keeps_its_folds_when_it_turns() {
    let (rounded, top) = cube_with_rounded_top(0.01, 8);
    let vertex = rounded.face(top).unwrap().corners[3].vertex;
    let raised = edit::transform(
        &rounded,
        &select(Mode::Vertex, vec![vertex]),
        translation(0., 0.1, 0.),
    )
    .unwrap();
    let outline: Vec<[f32; 3]> = raised
        .face(top)
        .unwrap()
        .corners
        .iter()
        .map(|c| raised.position(c.vertex).unwrap().to_array())
        .collect();
    let alone = EditableMesh::new(polygon(&outline)).unwrap();
    let face = alone.data().faces[0].id;
    assert!(alone.prepared().folded.contains(&face));
    for delta in [
        Mat4::from_rotation_y(0.7),
        Mat4::from_rotation_x(1.1),
        translation(-5., 7., 2.),
    ] {
        let moved = edit::transform(&alone, &select(Mode::Face, vec![face]), delta).unwrap();
        assert_eq!(triangles_of(&alone, face), triangles_of(&moved, face));
    }
}

#[test]
fn a_regular_face_of_many_sides_folds() {
    for (sides, height) in [(256usize, 4.), (400, 0.5), (512, 0.5)] {
        let outline: Vec<[f32; 3]> = (0..sides)
            .map(|i| {
                let angle = i as f32 * std::f32::consts::TAU / sides as f32;
                [angle.cos(), angle.sin(), if i == 7 { height } else { 0. }]
            })
            .collect();
        let mesh = EditableMesh::new(polygon(&outline)).unwrap();
        assert!(mesh.prepared().folded.contains(&mesh.data().faces[0].id));
        assert_eq!(mesh.prepared().triangles.len(), sides - 2, "{sides} sides");
    }
}

#[test]
fn a_detail_finer_than_the_rounding_of_a_position_still_folds() {
    // Corners rounded 1e-4 wide with 2 segments: sides of 8e-5 on a face 1 across. (With 16
    // segments, sides of 1e-5 leave corners the triangulation takes for straight; the clip used
    // to merge them into its tolerance, the strips keep every segment.)
    let (rounded, top) = cube_with_rounded_top(1e-4, 2);
    let raised = edit::transform(
        &rounded,
        &select(
            Mode::Vertex,
            vec![rounded.face(top).unwrap().corners[0].vertex],
        ),
        translation(0., 0.1, 0.),
    )
    .unwrap();
    assert!(raised.prepared().folded.contains(&top));
}

#[test]
fn extruding_each_face_keeps_the_folds_of_an_ngon_however_its_list_runs() {
    let ridge = EditableMesh::new(polygon(&[
        [0., 0., 0.],
        [1., 0., 0.4],
        [2., 0., 0.],
        [2., 1., 0.],
        [1., 1., 0.4],
        [0., 1., 0.],
    ]))
    .unwrap();
    let face = ridge.data().faces[0].id;
    let selection = select(Mode::Face, vec![face]);
    let inverted = operations::flip(&ridge, &selection).unwrap().mesh;
    let delta = Vec3::new(0., 0., 1.);
    for mesh in [ridge, inverted] {
        assert!(mesh.prepared().folded.contains(&face));
        let extruded = operations::extrude(&mesh, &selection, delta, true)
            .unwrap()
            .mesh;
        // The cap is the same outline, a step away: read it back in the vertices it came from.
        let source = |copy: ComponentId| {
            let position = extruded.position(copy).unwrap() - delta;
            mesh.data()
                .vertices
                .iter()
                .find(|v| Vec3::from(v.position).distance(position) < 1e-5)
                .unwrap()
                .id
        };
        let mut cap: Vec<_> = triangles_of(&extruded, face)
            .into_iter()
            .map(|triangle| {
                let mut triangle = triangle.map(source);
                triangle.sort_unstable();
                triangle
            })
            .collect();
        cap.sort_unstable();
        assert_eq!(cap, triangles_of(&mesh, face));
    }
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

/// A folded quad, and the same quad with a point in the middle of its first side.
fn folded_quad_with_side_point() -> (EditableMesh, EditableMesh) {
    let quad = [[0., 0., 0.], [2., 0., 0.], [2., 2., 1.], [0., 2., 0.]];
    let mesh = EditableMesh::new(polygon(&quad)).unwrap();
    let cut = with_side_point(&mesh, 0);
    (mesh, cut)
}

#[test]
fn a_point_on_the_side_of_a_folded_face_does_not_move_its_diagonal() {
    let (mesh, cut) = folded_quad_with_side_point();
    assert!((surface(&mesh) - surface(&cut)).abs() < 1e-5);
}

#[test]
fn a_point_on_the_side_of_a_folded_ngon_does_not_move_its_folds() {
    for mesh in [folded_hexagon(), folded_concave_ngon()] {
        let face = mesh.data().faces[0].id;
        for corner in 0..mesh.data().faces[0].corners.len() {
            let cut = with_side_point(&mesh, corner);
            assert!(cut.prepared().folded.contains(&face));
            assert!(
                (surface(&mesh) - surface(&cut)).abs() < 1e-5,
                "side after corner {corner}"
            );
            assert_eq!(folds_of(&mesh, face), folds_of(&cut, face));
        }
    }
}

#[test]
fn cutting_beside_a_folded_ngon_leaves_its_folds_where_they_were() {
    let (raised, cap) = raised_cap();
    // The side of the cap opposite the raised corner, and the quad below it.
    let rim = sides_of(&raised, cap)[7];
    let &(side, _) = raised.prepared().incident_faces[raised.prepared().edges[&rim]]
        .iter()
        .find(|&&(f, _)| raised.data().faces[f].id != cap)
        .unwrap();
    let side = raised.data().faces[side].id;
    let opposite = {
        let sides = sides_of(&raised, side);
        let at = sides.iter().position(|&e| e == rim).unwrap();
        sides[(at + 2) % 4]
    };
    let knifed = cuts::knife(
        &raised,
        &[cuts::Segment {
            face: side,
            from: cut_point(rim),
            to: cut_point(opposite),
        }],
    )
    .unwrap()
    .output
    .mesh;
    let looped = cuts::loop_cut(&raised, rim, 1, 0.).unwrap().output.mesh;
    for cut in [knifed, looped] {
        assert!(
            (area_of(&raised, cap) - area_of(&cut, cap)).abs() < 1e-5,
            "the cap kept its surface"
        );
        assert_eq!(folds_of(&raised, cap), folds_of(&cut, cap));
    }
}

#[test]
fn a_folded_quad_has_one_fold_segment_its_diagonal() {
    let (pulled, vertex) = pulled_cube();
    let face = pulled
        .data()
        .faces
        .iter()
        .find(|f| f.corners.iter().any(|c| c.vertex == vertex))
        .unwrap();
    let segments = pulled.fold_segments(face.id);
    assert_eq!(segments.len(), 1, "{segments:?}");
    let ids: Vec<_> = face.corners.iter().map(|c| c.vertex).collect();
    let diagonals = [
        oxy_core::geometry::pair([ids[0], ids[2]]),
        oxy_core::geometry::pair([ids[1], ids[3]]),
    ];
    assert!(diagonals.contains(&segments[0]), "{segments:?}");
}

#[test]
fn a_planar_face_has_no_fold_segment() {
    let (pulled, _) = pulled_cube();
    let planar: Vec<_> = pulled
        .data()
        .faces
        .iter()
        .filter(|f| !pulled.prepared().folded.contains(&f.id))
        .map(|f| f.id)
        .collect();
    assert_eq!(planar.len(), 3);
    for face in planar {
        assert!(pulled.fold_segments(face).is_empty());
    }
    assert!(pulled.fold_segments(u32::MAX).is_empty());
}

#[test]
fn swapping_the_diagonal_gives_the_other_fold_segment() {
    let (pulled, vertex) = pulled_cube();
    let face = pulled
        .data()
        .faces
        .iter()
        .find(|f| f.corners.iter().any(|c| c.vertex == vertex))
        .unwrap();
    let before = pulled.fold_segments(face.id);
    let swapped = edit::swap_diagonal(&pulled, &select(Mode::Face, vec![face.id])).unwrap();
    let after = swapped.fold_segments(face.id);
    assert_eq!((before.len(), after.len()), (1, 1));
    let mut ends: Vec<_> = before[0].iter().chain(&after[0]).copied().collect();
    ends.sort_unstable();
    ends.dedup();
    assert_eq!(ends.len(), 4, "the two diagonals share no corner");
    for end in ends {
        assert!(face.corners.iter().any(|c| c.vertex == end));
    }
}

#[test]
fn a_planar_part_of_a_side_is_not_a_fold_segment() {
    let (mesh, cut) = folded_quad_with_side_point();
    let face = mesh.data().faces[0].id;
    assert_eq!(
        cut.prepared().triangles.len(),
        3,
        "the side with the point has an inner edge of its own"
    );
    let segments = cut.fold_segments(face);
    assert_eq!(segments.len(), 1, "{segments:?}");
    assert_eq!(segments, mesh.fold_segments(face));
}

#[test]
fn a_many_sided_fold_lists_only_the_edges_that_bend() {
    let hexagon: Vec<[f32; 3]> = (0..6)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::TAU / 6.;
            let height = if i == 2 { 0.4 } else { 0. };
            [angle.cos() * 2., angle.sin() * 2., height]
        })
        .collect();
    let mesh = EditableMesh::new(polygon(&hexagon)).unwrap();
    assert_eq!(mesh.prepared().triangles.len(), 4);
    let segments = mesh.fold_segments(mesh.data().faces[0].id);
    assert_eq!(
        segments.len(),
        2,
        "three inner edges, one between two flat triangles: {segments:?}"
    );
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
fn the_knife_refuses_a_chord_outside_a_folded_face() {
    let dented = [[0., 0., 0.], [1., 1., 0.05], [2., 0., 0.], [1., 3., 0.]];
    let mesh = EditableMesh::new(polygon(&dented)).unwrap();
    let face = mesh.data().faces[0].id;
    assert!(mesh.prepared().folded.contains(&face));
    let sides = sides_of(&mesh, face);
    let across_the_notch = cuts::Segment {
        face,
        from: cut_point(sides[0]),
        to: cut_point(sides[1]),
    };
    let Err(error) = cuts::knife(&mesh, &[across_the_notch]) else {
        panic!("the chord runs through the notch, outside the face");
    };
    assert!(error.contains("côncava"), "{error}");
    let inside = cuts::Segment {
        face,
        from: cut_point(sides[2]),
        to: cut_point(sides[3]),
    };
    assert!(cuts::knife(&mesh, &[inside]).is_ok());
}

#[test]
fn a_fold_on_the_path_does_not_switch_off_the_guard_of_the_other_faces() {
    let mut data = MeshData::default();
    let [a, b, c, d, e, f, g, h] = [
        [0., 0., 0.],
        [2., 0., 0.],
        [2., 1., 0.],
        [1., 1., 0.],
        [1., 2., 0.],
        [0., 2., 0.],
        [2., 1., 1.],
        [1., 1.4, 1.],
    ]
    .map(|p| data.add_vertex(Vec3::from(p)).unwrap());
    for ids in [vec![a, b, c, d, e, f], vec![d, c, g, h]] {
        let corners = ids
            .into_iter()
            .map(|vertex| Corner {
                vertex,
                uv: [0., 0.],
                normal: None,
            })
            .collect();
        data.add_face(corners).unwrap();
    }
    data.complete_edges().unwrap();
    let mesh = EditableMesh::new(data).unwrap();
    let [notched, fold] = [mesh.data().faces[0].id, mesh.data().faces[1].id];
    assert!(mesh.prepared().folded.contains(&fold));
    assert!(!mesh.prepared().folded.contains(&notched));
    let shared = cut_point(edge_between(&mesh, c, d));
    let through_the_fold = cuts::Segment {
        face: fold,
        from: cut_point(edge_between(&mesh, g, h)),
        to: shared,
    };
    let path = |end: ComponentId| {
        [
            through_the_fold,
            cuts::Segment {
                face: notched,
                from: shared,
                to: cut_point(end),
            },
        ]
    };
    let Err(error) = cuts::knife(&mesh, &path(edge_between(&mesh, d, e))) else {
        panic!("the second chord runs through the notch of the planar face");
    };
    assert!(error.contains("côncava"), "{error}");
    assert!(cuts::knife(&mesh, &path(edge_between(&mesh, b, c))).is_ok());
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
