//! Thickness for an open surface: an offset copy facing the other way and walls on the border.
use glam::{Mat4, Vec3};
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
/// A plane on XZ facing up, from -0.5 to 0.5.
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
fn faces_where(mesh: &EditableMesh, test: impl Fn(Vec3) -> bool) -> Vec<u32> {
    mesh.data()
        .faces
        .iter()
        .enumerate()
        .filter(|(i, _)| test(mesh.prepared().face_normals[*i]))
        .map(|(_, f)| f.id)
        .collect()
}
fn heights(mesh: &EditableMesh) -> Vec<i32> {
    let mut heights: Vec<i32> = mesh
        .data()
        .vertices
        .iter()
        .map(|v| (v.position[1] * 1e4).round() as i32)
        .collect();
    heights.sort_unstable();
    heights.dedup();
    heights
}

#[test]
fn a_sheet_becomes_a_slab_below_itself() {
    let sheet = grid(2, 1);
    let before = serde_json::to_vec(&sheet).unwrap();
    let out = solidify::apply(&sheet, &whole(), 0.25).unwrap();
    assert_eq!(serde_json::to_vec(&sheet).unwrap(), before);
    // Six vertices and two faces twice, and a wall on each of the six border edges.
    assert_eq!(counts(&out.mesh), (12, 20, 10));
    closed(&out.mesh);
    assert!(
        (volume(&out.mesh) - 0.25).abs() < 1e-6,
        "faces outwards, one by one by a quarter"
    );
    assert_eq!(
        heights(&out.mesh),
        vec![-2500, 0],
        "inwards is against the normal"
    );
    assert_eq!(out.selection, whole());
    for face in &sheet.data().faces {
        assert_eq!(
            out.mesh.face(face.id),
            Some(face),
            "the surface itself is untouched"
        );
    }
    // Every other face is new and gets atlas space of its own.
    let mut new: Vec<u32> = out
        .mesh
        .data()
        .faces
        .iter()
        .map(|f| f.id)
        .filter(|id| sheet.face(*id).is_none())
        .collect();
    new.sort_unstable();
    let mut listed = out.new_faces.clone();
    listed.sort_unstable();
    assert_eq!(listed, new);
    assert_eq!(new.len(), 8);
    assert_eq!(faces_where(&out.mesh, |n| n.y < -0.9).len(), 2);
    assert_eq!(faces_where(&out.mesh, |n| n.y.abs() < 0.1).len(), 6);
    let mapped = atlas::allocate(&out.mesh, &out.new_faces, [512, 512], 2).unwrap();
    assert_eq!(mapped.mesh.data().faces.len(), 10);
}

#[test]
fn a_negative_thickness_grows_outwards_and_carries_the_surface_with_it() {
    let sheet = grid(1, 1);
    let face = sheet.data().faces[0].id;
    let out = solidify::apply(&sheet, &select(Mode::Face, vec![face]), -0.25).unwrap();
    assert_eq!(counts(&out.mesh), (8, 12, 6));
    closed(&out.mesh);
    assert!((volume(&out.mesh) - 0.25).abs() < 1e-6);
    assert_eq!(heights(&out.mesh), vec![0, 2500]);
    assert_eq!(out.selection, select(Mode::Face, vec![face]));
    // The painted face is the one on the outside, still facing up, with the UVs it had.
    let top = out.mesh.face(face).unwrap();
    for (old, new) in sheet.data().faces[0].corners.iter().zip(&top.corners) {
        assert_eq!((old.vertex, old.uv), (new.vertex, new.uv));
        assert_eq!(out.mesh.position(new.vertex).unwrap().y, 0.25);
    }
    assert_eq!(faces_where(&out.mesh, |n| n.y > 0.9), vec![face]);
    assert!(!out.new_faces.contains(&face));
    assert_eq!(out.new_faces.len(), 5);
}

#[test]
fn an_open_box_gets_walls_as_thick_as_its_vertex_normals_say() {
    let mesh = cube();
    let lid = faces_where(&mesh, |n| n.y > 0.9);
    let open = edit::delete(&mesh, &select(Mode::Face, lid), true).unwrap();
    let out = solidify::apply(&open, &whole(), 0.1).unwrap();
    // Five faces twice and four walls around the rim.
    assert_eq!(counts(&out.mesh), (16, 28, 14));
    closed(&out.mesh);
    assert_eq!(out.new_faces.len(), 9);
    // The bottom corners move along the diagonal of three faces, the rim along that of two and
    // stays level: the hollow is a square frustum.
    let (low, rim) = (0.1 / 3f32.sqrt(), 0.1 / 2f32.sqrt());
    let (floor, mouth, depth) = (1. - 2. * low, 1. - 2. * rim, 1. - low);
    let hollow = depth / 3. * (floor * floor + floor * mouth + mouth * mouth);
    assert!((volume(&out.mesh) - (1. - hollow)).abs() < 1e-5);
    for vertex in &out.mesh.data().vertices {
        let position = Vec3::from(vertex.position);
        if open.position(vertex.id).is_some() {
            assert_eq!(Some(position), open.position(vertex.id));
        } else if position.y > 0.49 {
            assert!((position.abs() - Vec3::new(0.5 - rim, 0.5, 0.5 - rim)).length() < 1e-6);
        } else {
            assert!((position.abs() - Vec3::splat(0.5 - low)).length() < 1e-6);
        }
    }
}

#[test]
fn a_closed_surface_becomes_hollow() {
    let mesh = cube();
    let out = solidify::apply(&mesh, &whole(), 0.1).unwrap();
    // No border: no walls, only the inner shell.
    assert_eq!(counts(&out.mesh), (16, 24, 12));
    watertight(&out.mesh);
    assert_eq!(out.new_faces.len(), 6);
    let inner = 1. - 2. * 0.1 / 3f32.sqrt();
    assert!((volume(&out.mesh) - (1. - inner * inner * inner)).abs() < 1e-5);
}

#[test]
fn caps_of_eight_corners_and_folded_faces_get_thickness() {
    let disc = primitive(Primitive::Circle, Parameters::default());
    assert_eq!(disc.data().faces[0].corners.len(), 8);
    let out = solidify::apply(&disc, &whole(), 0.5).unwrap();
    assert_eq!(counts(&out.mesh), (16, 24, 10));
    closed(&out.mesh);
    // An octagon of radius one half, half a unit thick.
    assert!((volume(&out.mesh) - 0.25 * 2f32.sqrt()).abs() < 1e-6);

    // A sheet with one corner lifted bends along a diagonal; so must its other side.
    let sheet = grid(1, 1);
    let lifted = edit::transform(
        &sheet,
        &select(Mode::Vertex, vec![sheet.data().vertices[0].id]),
        Mat4::from_translation(Vec3::Y * 0.3),
    )
    .unwrap();
    let face = lifted.data().faces[0].id;
    assert!(lifted.prepared().folded.contains(&face));
    for thickness in [0.05, -0.05] {
        let out = solidify::apply(&lifted, &whole(), thickness).unwrap();
        assert_eq!(counts(&out.mesh), (8, 12, 6));
        closed(&out.mesh);
        let back = out.new_faces[0];
        assert!(out.mesh.prepared().folded.contains(&back));
        let copies: Vec<(u32, u32)> = lifted.data().faces[0]
            .corners
            .iter()
            .map(|c| {
                // The wall that starts at a vertex leads to its copy.
                let copy = out
                    .mesh
                    .data()
                    .edges
                    .iter()
                    .filter(|e| e.vertices.contains(&c.vertex))
                    .flat_map(|e| e.vertices)
                    .find(|v| lifted.position(*v).is_none())
                    .unwrap();
                (c.vertex, copy)
            })
            .collect();
        let copy_of = |id: u32| copies.iter().find(|(v, _)| *v == id).unwrap().1;
        let expected: Vec<[u32; 2]> = out
            .mesh
            .fold_segments(face)
            .into_iter()
            .map(|[a, b]| pair([copy_of(a), copy_of(b)]))
            .collect();
        assert_eq!(expected.len(), 1);
        assert_eq!(out.mesh.fold_segments(back), expected);
        assert!(volume(&out.mesh) > 0.04, "a slab facing outwards");
    }
}

#[test]
fn a_selection_must_end_at_open_borders() {
    let sheet = grid(2, 1);
    let before = serde_json::to_vec(&sheet).unwrap();
    let one = select(Mode::Face, vec![sheet.data().faces[0].id]);
    let error = solidify::apply(&sheet, &one, 0.1).err().unwrap();
    assert!(error.contains("bordas abertas"), "{error}");
    assert_eq!(serde_json::to_vec(&sheet).unwrap(), before);
    // Both faces picked by hand are the whole surface.
    let both = select(
        Mode::Face,
        sheet.data().faces.iter().map(|f| f.id).collect(),
    );
    let out = solidify::apply(&sheet, &both, 0.1).unwrap();
    assert_eq!(counts(&out.mesh), (12, 20, 10));
    closed(&out.mesh);
    // A piece copied apart first can be thickened alone.
    let apart = duplicate::apply(&sheet, &one).unwrap();
    let out = solidify::apply(&apart.mesh, &apart.selection, 0.1).unwrap();
    assert_eq!(counts(&out.mesh), (6 + 8, 7 + 12, 2 + 6));
    assert!((volume(&out.mesh) - 0.05).abs() < 1e-6);
}

#[test]
fn thickness_and_selection_are_checked() {
    let sheet = grid(1, 1);
    for thickness in [0., -0., 1e-9, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let error = solidify::apply(&sheet, &whole(), thickness).err().unwrap();
        assert!(error.contains("espessura diferente de zero"), "{error}");
    }
    for selection in [select(Mode::Face, vec![]), select(Mode::Face, vec![9999])] {
        let error = solidify::apply(&sheet, &selection, 0.1).err().unwrap();
        assert!(error.contains("Selecione as faces"), "{error}");
    }
    for selection in [
        select(Mode::Edge, vec![sheet.data().edges[0].id]),
        select(Mode::Vertex, vec![sheet.data().vertices[0].id]),
    ] {
        let error = solidify::apply(&sheet, &selection, 0.1).err().unwrap();
        assert!(error.contains("requer faces selecionadas"), "{error}");
    }
    let mut data = MeshData::default();
    data.add_vertex(Vec3::ZERO).unwrap();
    let points = EditableMesh::new(data).unwrap();
    let error = solidify::apply(&points, &whole(), 0.1).err().unwrap();
    assert!(error.contains("não tem faces"), "{error}");

    // Two triangles that meet at a point and face opposite ways: at that point their normals
    // cancel out.
    let mut data = MeshData::default();
    let ids = [
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 1., 0.],
        [-1., 0., 0.],
        [-1., 1., 0.],
    ]
    .map(|p| data.add_vertex(Vec3::from(p)).unwrap());
    for face in [[0, 1, 2], [0, 3, 4]] {
        data.add_face(
            face.iter()
                .map(|&i| Corner {
                    vertex: ids[i],
                    uv: [0.5, 0.5],
                    normal: None,
                })
                .collect(),
        )
        .unwrap();
    }
    data.complete_edges().unwrap();
    let bow = EditableMesh::new(data).unwrap();
    let error = solidify::apply(&bow, &whole(), 0.1).err().unwrap();
    assert!(error.contains("dão as costas"), "{error}");
    // Each one alone has a side to grow to.
    let one = select(Mode::Face, vec![bow.data().faces[0].id]);
    let out = solidify::apply(&bow, &one, 0.1).unwrap();
    assert!((volume(&out.mesh) - 0.05).abs() < 1e-6);
}
