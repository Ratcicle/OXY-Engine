//! Dissolving edges, vertices and faces: what joins, what keeps its painting and what is refused.
use glam::{Vec2, Vec3};
use oxy_core::{
    document::Primitive,
    geometry::{
        primitives::Parameters,
        selection::{Mode, Selection},
        *,
    },
};

fn primitive(kind: Primitive, parameters: Parameters) -> EditableMesh {
    primitives::generate(kind, 8, parameters).unwrap()
}
fn cube() -> EditableMesh {
    primitive(Primitive::Cube, Parameters::default())
}
fn cylinder() -> EditableMesh {
    primitive(Primitive::Cylinder, Parameters::default())
}
/// A plane on XZ, from -0.5 to 0.5, in `columns` by `rows` quads. Its UVs are one sheet.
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
fn counts(mesh: &EditableMesh) -> (usize, usize, usize) {
    let data = mesh.data();
    (data.vertices.len(), data.edges.len(), data.faces.len())
}
fn closed(mesh: &EditableMesh) {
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
fn vertex_at(mesh: &EditableMesh, at: [f32; 3]) -> u32 {
    mesh.data()
        .vertices
        .iter()
        .find(|v| Vec3::from(v.position).abs_diff_eq(Vec3::from(at), 1e-5))
        .expect("vertex")
        .id
}
fn edge_at(mesh: &EditableMesh, from: [f32; 3], to: [f32; 3]) -> u32 {
    let ends = pair([vertex_at(mesh, from), vertex_at(mesh, to)]);
    mesh.data().edges[mesh.prepared().edge_pairs[&ends]].id
}
/// The face whose corners average to `center`.
fn face_at(mesh: &EditableMesh, center: [f32; 3]) -> u32 {
    mesh.data()
        .faces
        .iter()
        .find(|f| {
            let sum: Vec3 = f
                .corners
                .iter()
                .map(|c| mesh.position(c.vertex).unwrap())
                .sum();
            (sum / f.corners.len() as f32).abs_diff_eq(Vec3::from(center), 1e-5)
        })
        .expect("face")
        .id
}
fn edge_between(mesh: &EditableMesh, a: u32, b: u32) -> u32 {
    let index = |face: u32| mesh.prepared().faces[&face];
    let (a, b) = (index(a), index(b));
    let found = mesh
        .prepared()
        .incident_faces
        .iter()
        .position(|uses| uses.iter().any(|u| u.0 == a) && uses.iter().any(|u| u.0 == b))
        .expect("shared edge");
    mesh.data().edges[found].id
}
fn bytes(mesh: &EditableMesh) -> Vec<u8> {
    serde_json::to_vec(mesh).unwrap()
}
fn polygon(points: &[[f32; 2]]) -> EditableMesh {
    let mut data = MeshData::default();
    let corners = points
        .iter()
        .map(|&[x, y]| Corner {
            vertex: data.add_vertex(Vec3::new(x, y, 0.)).unwrap(),
            uv: [x * 0.25, y * 0.25],
            normal: None,
        })
        .collect();
    data.add_face(corners).unwrap();
    data.complete_edges().unwrap();
    EditableMesh::new(data).unwrap()
}
/// On the plane, every corner maps where it stands: UV is position plus one half.
fn uvs_follow_positions(mesh: &EditableMesh) {
    for corner in mesh.data().faces.iter().flat_map(|f| &f.corners) {
        let p = mesh.position(corner.vertex).unwrap();
        assert!(Vec2::from(corner.uv).abs_diff_eq(Vec2::new(p.x + 0.5, p.z + 0.5), 1e-6));
    }
}

#[test]
fn an_edge_between_two_faces_of_one_sheet_joins_them_and_keeps_the_painting() {
    let mesh = grid(2, 2);
    let before = bytes(&mesh);
    // From the middle to the middle of the far border.
    let edge = edge_at(&mesh, [0., 0., 0.], [0., 0., -0.5]);
    let out = dissolve::apply(&mesh, &select(Mode::Edge, vec![edge])).unwrap();
    assert_eq!(bytes(&mesh), before, "the source is left as it was");
    let joined = &out.mesh;
    // The border point the edge ended at had two edges left, in line: it went too.
    assert_eq!(counts(joined), (8, 10, 3));
    assert!(joined.edge(edge).is_none());
    assert!((area(joined) - 1.).abs() < 1e-6);
    assert!(
        out.new_faces.is_empty(),
        "the faces were neighbours on the atlas: nothing needs new space"
    );
    assert_eq!(out.selection, select(Mode::Edge, vec![]));
    uvs_follow_positions(joined);
    // The middle still has three edges and stays, as a point on the side of the new face.
    let face = joined
        .data()
        .faces
        .iter()
        .find(|f| f.corners.len() == 5)
        .expect("a rectangle with the middle point on one side");
    assert!(
        face.corners
            .iter()
            .any(|c| c.vertex == vertex_at(&mesh, [0., 0., 0.]))
    );
    for id in [
        face_at(&mesh, [-0.25, 0., 0.25]),
        face_at(&mesh, [0.25, 0., 0.25]),
    ] {
        assert_eq!(
            joined.face(id),
            mesh.face(id),
            "the other faces are untouched"
        );
    }
}

#[test]
fn several_edges_join_all_their_faces_into_one() {
    let mesh = grid(2, 2);
    let spokes: Vec<u32> = [[0.5, 0.], [-0.5, 0.], [0., 0.5], [0., -0.5]]
        .iter()
        .map(|&[x, z]| edge_at(&mesh, [0., 0., 0.], [x, 0., z]))
        .collect();
    // Three spokes leave the fourth inside the polygon, where no edge can stay: it goes too.
    for edges in [spokes.clone(), spokes[..3].to_vec()] {
        let out = dissolve::apply(&mesh, &select(Mode::Edge, edges)).unwrap();
        assert_eq!(counts(&out.mesh), (4, 4, 1));
        assert!((area(&out.mesh) - 1.).abs() < 1e-6);
        assert!(out.new_faces.is_empty());
        uvs_follow_positions(&out.mesh);
        assert_eq!(out.mesh.data().faces[0].id, mesh.data().faces[0].id);
        assert!(out.mesh.position(vertex_at(&mesh, [0., 0., 0.])).is_none());
    }
}

#[test]
fn dissolving_the_edges_of_a_loop_cut_gives_the_cube_back() {
    let mesh = cube();
    let start = edge_at(&mesh, [-0.5, -0.5, 0.5], [-0.5, 0.5, 0.5]);
    for (count, slide) in [(1, 0.), (3, 0.4)] {
        let cut = cuts::loop_cut(&mesh, start, count, slide).unwrap();
        assert_eq!(cut.output.mesh.data().faces.len(), 6 + 4 * count as usize);
        let out = dissolve::apply(&cut.output.mesh, &cut.output.selection).unwrap();
        let back = &out.mesh;
        assert_eq!(counts(back), (8, 12, 6));
        closed(back);
        assert!((volume(back) - 1.).abs() < 1e-6);
        assert!(out.new_faces.is_empty());
        for face in &mesh.data().faces {
            let new = &back.face(face.id).expect("each face under its id").corners;
            assert_eq!(new.len(), 4);
            for corner in &face.corners {
                let same = new.iter().find(|c| c.vertex == corner.vertex).unwrap();
                assert_eq!(same.uv, corner.uv);
                assert_eq!(same.normal, corner.normal, "no hard edge was crossed");
            }
        }
    }
    // One of the four cut edges alone: its ends are still where three edges meet, and stay.
    let cut = cuts::loop_cut(&mesh, start, 1, 0.).unwrap();
    let one = select(Mode::Edge, cut.output.selection.ids[..1].to_vec());
    let out = dissolve::apply(&cut.output.mesh, &one).unwrap();
    assert_eq!(counts(&out.mesh), (12, 19, 9));
    closed(&out.mesh);
    assert!((area(&out.mesh) - 6.).abs() < 1e-5);
    assert!(out.new_faces.is_empty());
}

#[test]
fn faces_on_separate_islands_join_into_one_that_needs_atlas_space() {
    let mesh = cube();
    // Between the front and the top, which the primitive paints on cells far apart.
    let edge = edge_at(&mesh, [-0.5, 0.5, 0.5], [0.5, 0.5, 0.5]);
    let out = dissolve::apply(&mesh, &select(Mode::Edge, vec![edge])).unwrap();
    let joined = &out.mesh;
    // The corners at the ends of the edge are no straight line: they stay.
    assert_eq!(counts(joined), (8, 11, 5));
    closed(joined);
    let face = joined
        .data()
        .faces
        .iter()
        .find(|f| f.corners.len() == 6)
        .unwrap();
    assert_eq!(out.new_faces, vec![face.id]);
    assert!(joined.prepared().folded.contains(&face.id));
    // The edge is gone, the bend is not: the face folds where the edge was.
    assert!((volume(joined) - 1.).abs() < 1e-6);
    assert_eq!(
        joined.fold_segments(face.id),
        vec![pair(mesh.edge(edge).unwrap().vertices)]
    );
    assert!(
        face.corners.iter().all(|c| c.normal.is_none()),
        "the two sides had their own normals: the new face is lit by its shape"
    );
    // The outline keeps the corners of both faces, each with the UV it had.
    let old: Vec<[f32; 2]> = mesh
        .data()
        .faces
        .iter()
        .flat_map(|f| f.corners.iter().map(|c| c.uv))
        .collect();
    assert!(face.corners.iter().all(|c| old.contains(&c.uv)));
    // The island it gets is real: allocation gives it a region and moves no other face.
    let mapped = atlas::allocate(joined, &out.new_faces, [512, 512], 1).unwrap();
    for other in joined.data().faces.iter().filter(|f| f.id != face.id) {
        assert_eq!(mapped.mesh.face(other.id), mesh.face(other.id));
    }
}

#[test]
fn cube_faces_side_by_side_on_the_atlas_join_without_new_space() {
    let mesh = cube();
    // The front and the right side are neighbouring cells, with the same UVs along this edge.
    let edge = edge_at(&mesh, [0.5, -0.5, 0.5], [0.5, 0.5, 0.5]);
    let out = dissolve::apply(&mesh, &select(Mode::Edge, vec![edge])).unwrap();
    assert!(out.new_faces.is_empty());
    assert_eq!(counts(&out.mesh), (8, 11, 5));
    closed(&out.mesh);
    assert!((volume(&out.mesh) - 1.).abs() < 1e-6);
    let face = out
        .mesh
        .data()
        .faces
        .iter()
        .find(|f| f.corners.len() == 6)
        .unwrap();
    let us: Vec<f32> = face.corners.iter().map(|c| c.uv[0]).collect();
    let (left, right) = (
        us.iter().copied().fold(1f32, f32::min),
        us.iter().copied().fold(0f32, f32::max),
    );
    assert!(
        left.abs() < 1e-6 && (right - 2. / 3.).abs() < 1e-6,
        "two cells wide"
    );
    for corner in &face.corners {
        assert!(
            mesh.data()
                .faces
                .iter()
                .flat_map(|f| &f.corners)
                .any(|c| c.vertex == corner.vertex && c.uv == corner.uv),
            "every corner keeps a UV it had"
        );
        assert_eq!(corner.normal, None, "a hard edge was crossed");
    }
}

#[test]
fn cylinder_walls_join_along_a_seam_only_where_the_atlas_is_continuous() {
    let mesh = cylinder();
    // Halfway around, the wall is one strip on the atlas.
    let inside = edge_at(&mesh, [0.5, 0.5, 0.], [0.5, -0.5, 0.]);
    let out = dissolve::apply(&mesh, &select(Mode::Edge, vec![inside])).unwrap();
    assert_eq!(counts(&out.mesh), (16, 23, 9));
    closed(&out.mesh);
    assert!((volume(&out.mesh) - volume(&mesh)).abs() < 1e-6);
    assert!(out.new_faces.is_empty());
    let face = out
        .mesh
        .data()
        .faces
        .iter()
        .find(|f| f.corners.len() == 6)
        .unwrap();
    assert!(
        face.corners.iter().all(|c| c.normal.is_some()),
        "a smooth seam keeps the smooth normals"
    );
    let width = |face: &Face| {
        let us = face.corners.iter().map(|c| c.uv[0]);
        us.clone().fold(0f32, f32::max) - us.fold(1f32, f32::min)
    };
    assert!(
        (width(face) - 0.25).abs() < 1e-6,
        "two eighths of the strip"
    );

    // Where the strip starts and ends, the two walls are at opposite sides of the atlas.
    let seam = edge_at(&mesh, [0., 0.5, 0.5], [0., -0.5, 0.5]);
    let out = dissolve::apply(&mesh, &select(Mode::Edge, vec![seam])).unwrap();
    assert_eq!(counts(&out.mesh), (16, 23, 9));
    closed(&out.mesh);
    let face = out
        .mesh
        .data()
        .faces
        .iter()
        .find(|f| f.corners.len() == 6)
        .unwrap();
    assert_eq!(out.new_faces, vec![face.id]);
}

#[test]
fn a_cap_of_eight_corners_joins_a_wall() {
    let mesh = cylinder();
    let top: Vec<u32> = mesh
        .data()
        .edges
        .iter()
        .filter(|e| e.vertices.iter().all(|&v| mesh.position(v).unwrap().y > 0.))
        .map(|e| e.id)
        .collect();
    assert_eq!(top.len(), 8);
    let out = dissolve::apply(&mesh, &select(Mode::Edge, top[..1].to_vec())).unwrap();
    assert_eq!(counts(&out.mesh), (16, 23, 9));
    closed(&out.mesh);
    let face = out
        .mesh
        .data()
        .faces
        .iter()
        .find(|f| f.corners.len() == 10)
        .expect("eight corners of the cap and two more of the wall");
    assert_eq!(out.new_faces, vec![face.id]);
    assert!(out.mesh.prepared().folded.contains(&face.id));
    assert!(
        (volume(&out.mesh) - volume(&mesh)).abs() < 1e-6,
        "it bends along the rim, where the edge was"
    );
    assert_eq!(
        out.mesh.fold_segments(face.id),
        vec![pair(mesh.edge(top[0]).unwrap().vertices)]
    );

    // Two rim edges in a row: the edge between their walls would be inside the face, and goes
    // with the rim vertex it hung from.
    let first = mesh.edge(top[0]).unwrap().vertices;
    let next = top[1..]
        .iter()
        .copied()
        .find(|&id| {
            let ends = mesh.edge(id).unwrap().vertices;
            ends.iter().any(|v| first.contains(v))
        })
        .unwrap();
    let out = dissolve::apply(&mesh, &select(Mode::Edge, vec![top[0], next])).unwrap();
    assert_eq!(counts(&out.mesh), (15, 21, 8));
    closed(&out.mesh);
    assert_eq!(out.new_faces.len(), 1);
    assert_eq!(out.mesh.face(out.new_faces[0]).unwrap().corners.len(), 10);

    // All around the rim, what is left is the bottom rim: the same outline as the bottom cap.
    let before = bytes(&mesh);
    let error = dissolve::apply(&mesh, &select(Mode::Edge, top))
        .err()
        .unwrap();
    assert!(error.contains("face duplicada"), "{error}");
    assert!(error.contains("Escolha outras arestas"), "{error}");
    assert_eq!(bytes(&mesh), before);
}

#[test]
fn selected_faces_join_where_they_share_an_edge() {
    let mesh = grid(2, 2);
    let left = face_at(&mesh, [-0.25, 0., -0.25]);
    let right = face_at(&mesh, [0.25, 0., -0.25]);
    let across = face_at(&mesh, [0.25, 0., 0.25]);
    let out = dissolve::apply(&mesh, &select(Mode::Face, vec![right, left])).unwrap();
    assert_eq!(counts(&out.mesh), (8, 10, 3));
    assert_eq!(out.selection.mode, Mode::Face);
    assert_eq!(out.selection.ids.len(), 1);
    let joined = out.mesh.face(out.selection.ids[0]).unwrap();
    assert_eq!(joined.corners.len(), 5);
    assert_eq!(
        joined.id,
        left.min(right),
        "the first of the faces lends its id"
    );
    assert!(out.new_faces.is_empty());

    let error = dissolve::apply(&mesh, &select(Mode::Face, vec![left, across]))
        .err()
        .unwrap();
    assert!(error.contains("faces vizinhas"), "{error}");
}

#[test]
fn a_vertex_inside_the_surface_leaves_one_face_around_it() {
    let mesh = grid(2, 2);
    let before = bytes(&mesh);
    let middle = vertex_at(&mesh, [0., 0., 0.]);
    let out = dissolve::apply(&mesh, &select(Mode::Vertex, vec![middle])).unwrap();
    assert_eq!(bytes(&mesh), before);
    // Only the vertex asked for goes: the points on the border stay.
    assert_eq!(counts(&out.mesh), (8, 8, 1));
    assert!(out.mesh.position(middle).is_none());
    assert_eq!(out.mesh.data().faces[0].corners.len(), 8);
    assert!((area(&out.mesh) - 1.).abs() < 1e-6);
    assert!(out.new_faces.is_empty());
    assert_eq!(out.selection, select(Mode::Vertex, vec![]));
    uvs_follow_positions(&out.mesh);

    // On the border it has three edges: the one inside goes, then the vertex leaves the border.
    let side = vertex_at(&mesh, [0., 0., -0.5]);
    let out = dissolve::apply(&mesh, &select(Mode::Vertex, vec![side])).unwrap();
    assert_eq!(counts(&out.mesh), (8, 10, 3));
    assert!(out.mesh.position(side).is_none());
    assert!((area(&out.mesh) - 1.).abs() < 1e-6);
    uvs_follow_positions(&out.mesh);
}

#[test]
fn a_corner_of_a_cube_dissolves_into_a_face_of_six_corners() {
    let mesh = cube();
    let corner = vertex_at(&mesh, [0.5, 0.5, 0.5]);
    let out = dissolve::apply(&mesh, &select(Mode::Vertex, vec![corner])).unwrap();
    assert_eq!(counts(&out.mesh), (7, 9, 4));
    closed(&out.mesh);
    let face = out
        .mesh
        .data()
        .faces
        .iter()
        .find(|f| f.corners.len() == 6)
        .unwrap();
    assert_eq!(out.new_faces, vec![face.id]);
    assert!(out.mesh.prepared().folded.contains(&face.id));
    // No start of the outline keeps more than two of the four triangles on the old faces: those
    // from one of the three neighbours of the corner, which leave two thirds of the cube.
    assert!((volume(&out.mesh) - 2. / 3.).abs() < 1e-6);
    for other in out.mesh.data().faces.iter().filter(|f| f.id != face.id) {
        assert_eq!(Some(other), mesh.face(other.id));
    }
}

#[test]
fn a_vertex_on_a_side_comes_out_even_when_the_side_bends_there() {
    // A square with a roof: the tip has two edges.
    let mesh = polygon(&[[0., 0.], [2., 0.], [2., 2.], [1., 3.], [0., 2.]]);
    assert!((area(&mesh) - 5.).abs() < 1e-6);
    let tip = vertex_at(&mesh, [1., 3., 0.]);
    let out = dissolve::apply(&mesh, &select(Mode::Vertex, vec![tip])).unwrap();
    assert_eq!(counts(&out.mesh), (4, 4, 1));
    assert!((area(&out.mesh) - 4.).abs() < 1e-6);
    assert!(out.new_faces.is_empty());
    for corner in &out.mesh.data().faces[0].corners {
        let old = mesh.data().faces[0]
            .corners
            .iter()
            .find(|c| c.vertex == corner.vertex)
            .unwrap();
        assert_eq!(old.uv, corner.uv);
    }
    // Two neighbours at once.
    let out = dissolve::apply(
        &mesh,
        &select(Mode::Vertex, vec![tip, vertex_at(&mesh, [2., 2., 0.])]),
    )
    .unwrap();
    assert_eq!(counts(&out.mesh), (3, 3, 1));
    assert!((area(&out.mesh) - 2.).abs() < 1e-6);

    let triangle = polygon(&[[0., 0.], [1., 0.], [0., 1.]]);
    let error = dissolve::apply(
        &triangle,
        &select(Mode::Vertex, vec![triangle.data().vertices[0].id]),
    )
    .err()
    .unwrap();
    assert!(error.contains("menos de três cantos"), "{error}");
}

#[test]
fn a_point_that_bends_the_painting_stays_on_its_straight_side() {
    // Two quads side by side whose shared corners are painted off the line of their neighbours.
    let mut data = grid(2, 1).data().clone();
    let (near, far) = {
        let mesh = EditableMesh::new(data.clone()).unwrap();
        (
            vertex_at(&mesh, [0., 0., -0.5]),
            vertex_at(&mesh, [0., 0., 0.5]),
        )
    };
    for corner in data.faces.iter_mut().flat_map(|f| &mut f.corners) {
        if corner.vertex == near {
            corner.uv[1] += 0.2;
        }
    }
    let mesh = EditableMesh::new(data).unwrap();
    let edge = edge_at(&mesh, [0., 0., -0.5], [0., 0., 0.5]);
    let out = dissolve::apply(&mesh, &select(Mode::Edge, vec![edge])).unwrap();
    assert!(out.new_faces.is_empty());
    assert!(
        out.mesh.position(near).is_some(),
        "taking it out would move the pixels the face shows"
    );
    assert!(
        out.mesh.position(far).is_none(),
        "this one is straight on the atlas too"
    );
    assert_eq!(counts(&out.mesh), (5, 5, 1));
}

#[test]
fn edges_without_two_faces_and_missing_selections_are_refused() {
    let mesh = grid(2, 2);
    let border = edge_at(&mesh, [-0.5, 0., -0.5], [0., 0., -0.5]);
    let inner = edge_at(&mesh, [0., 0., 0.], [0., 0., -0.5]);
    let error = dissolve::apply(&mesh, &select(Mode::Edge, vec![inner, border]))
        .err()
        .unwrap();
    assert!(error.contains("entre duas faces"), "{error}");

    let box_mesh = cube();
    let corner = box_mesh.data().vertices[0].id;
    let spike = operations::extrude(
        &box_mesh,
        &select(Mode::Vertex, vec![corner]),
        Vec3::new(-1., -1., -1.),
        false,
    )
    .unwrap();
    let loose = spike.mesh.data().edges.last().unwrap().id;
    let error = dissolve::apply(&spike.mesh, &select(Mode::Edge, vec![loose]))
        .err()
        .unwrap();
    assert!(error.contains("entre duas faces"), "{error}");
    // Neither end of a loose edge is a vertex that faces surround.
    for vertex in [spike.selection.ids[0], corner] {
        let error = dissolve::apply(&spike.mesh, &select(Mode::Vertex, vec![vertex]))
            .err()
            .unwrap();
        assert!(error.contains("numa ponta"), "{error}");
    }

    for selection in [
        select(Mode::Edge, vec![]),
        select(Mode::Edge, vec![9999]),
        select(Mode::Edge, vec![inner, inner]),
        select(Mode::Vertex, vec![9999]),
    ] {
        let error = dissolve::apply(&mesh, &selection).err().unwrap();
        assert!(error.contains("existentes"), "{error}");
    }
    let error = dissolve::apply(&mesh, &select(Mode::Object, vec![inner]))
        .err()
        .unwrap();
    assert!(error.contains("modo Aresta"), "{error}");
}

#[test]
fn outlines_that_are_not_one_simple_polygon_are_refused() {
    // Every edge of a closed box: no border would be left to be an outline.
    let mesh = cube();
    let all = select(Mode::Edge, mesh.data().edges.iter().map(|e| e.id).collect());
    let before = bytes(&mesh);
    let error = dissolve::apply(&mesh, &all).err().unwrap();
    assert!(error.contains("peça inteira"), "{error}");
    assert_eq!(bytes(&mesh), before);

    // The eight faces around the middle one of a 3 by 3 sheet.
    let sheet = grid(3, 3);
    let cell = |column: i32, row: i32| {
        face_at(
            &sheet,
            [column as f32 / 3. - 1. / 3., 0., row as f32 / 3. - 1. / 3.],
        )
    };
    let ring = [
        cell(0, 0),
        cell(1, 0),
        cell(2, 0),
        cell(2, 1),
        cell(2, 2),
        cell(1, 2),
        cell(0, 2),
        cell(0, 1),
    ];
    let link = |i: usize| edge_between(&sheet, ring[i], ring[(i + 1) % 8]);
    let error = dissolve::apply(&sheet, &select(Mode::Edge, (0..8).map(link).collect()))
        .err()
        .unwrap();
    assert!(error.contains("buraco"), "{error}");
    // Without the first corner the ring is open, but its two ends still touch at a vertex.
    let error = dissolve::apply(&sheet, &select(Mode::Edge, (1..7).map(link).collect()))
        .err()
        .unwrap();
    assert!(error.contains("se tocariam num vértice"), "{error}");
    // Half the ring is a plain L and joins.
    let out = dissolve::apply(&sheet, &select(Mode::Edge, (0..4).map(link).collect())).unwrap();
    assert_eq!(out.mesh.data().faces.len(), 5);
    assert!((area(&out.mesh) - 1.).abs() < 1e-6);
}

#[test]
fn faces_turned_opposite_ways_do_not_join() {
    let mesh = grid(2, 1);
    let one = mesh.data().faces[0].id;
    let flipped = operations::flip(&mesh, &select(Mode::Face, vec![one]))
        .unwrap()
        .mesh;
    let edge = edge_at(&flipped, [0., 0., -0.5], [0., 0., 0.5]);
    let error = dissolve::apply(&flipped, &select(Mode::Edge, vec![edge]))
        .err()
        .unwrap();
    assert!(error.contains("lados opostos"), "{error}");
}

#[test]
fn a_mirrored_half_does_not_pass_for_a_continuous_sheet() {
    // The copy of a mirror lies over the original on the atlas: the UVs agree along the seam,
    // but one outline cannot surround both.
    let half = grid(1, 1);
    let moved = edit::transform(
        &half,
        &select(
            Mode::Vertex,
            half.data().vertices.iter().map(|v| v.id).collect(),
        ),
        glam::Mat4::from_translation(Vec3::X * 0.5),
    )
    .unwrap();
    let whole = mirror::apply(&moved, mirror::Axis::X, true).unwrap().mesh;
    assert_eq!(counts(&whole), (6, 7, 2));
    let seam = edge_at(&whole, [0., 0., -0.5], [0., 0., 0.5]);
    let out = dissolve::apply(&whole, &select(Mode::Edge, vec![seam])).unwrap();
    assert_eq!(counts(&out.mesh), (4, 4, 1));
    assert_eq!(out.new_faces, vec![out.mesh.data().faces[0].id]);
    assert!((area(&out.mesh) - 2.).abs() < 1e-6);
}
