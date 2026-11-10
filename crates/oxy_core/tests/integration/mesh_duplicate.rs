//! Duplicated faces: a separate shell in the same place, sharing the painting.
use glam::{Mat4, Vec3};
use oxy_core::{
    document::Primitive,
    geometry::{
        primitives::Parameters,
        selection::{self, Mode, Selection},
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
fn counts(mesh: &EditableMesh) -> (usize, usize, usize) {
    let data = mesh.data();
    (data.vertices.len(), data.edges.len(), data.faces.len())
}
fn area_of(mesh: &EditableMesh, face: u32) -> f32 {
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
/// The lines a face bends along, as the positions of their ends.
fn folds(mesh: &EditableMesh, face: u32) -> Vec<[[i32; 3]; 2]> {
    let key = |id: u32| {
        (mesh.position(id).unwrap() * 1e4)
            .round()
            .as_ivec3()
            .to_array()
    };
    let mut folds: Vec<_> = mesh
        .fold_segments(face)
        .into_iter()
        .map(|[a, b]| {
            let mut ends = [key(a), key(b)];
            ends.sort_unstable();
            ends
        })
        .collect();
    folds.sort_unstable();
    folds
}

#[test]
fn the_copy_is_a_shell_of_its_own_with_the_same_corners() {
    let mesh = cube();
    let before = serde_json::to_vec(&mesh).unwrap();
    let picked = select(
        Mode::Face,
        vec![mesh.data().faces[1].id, mesh.data().faces[0].id],
    );
    let out = duplicate::apply(&mesh, &picked).unwrap();
    assert_eq!(serde_json::to_vec(&mesh).unwrap(), before);
    // Two faces that share an edge: six vertices and seven edges, not eight and eight.
    assert_eq!(counts(&out.mesh), (8 + 6, 12 + 7, 6 + 2));
    assert!(out.new_faces.is_empty(), "the copy shares the painting");
    assert_eq!(out.selection.mode, Mode::Face);
    assert_eq!(out.selection.ids.len(), 2);
    for (&source, &copy) in picked.ids.iter().zip(&out.selection.ids) {
        assert!(mesh.face(copy).is_none());
        let (old, new) = (mesh.face(source).unwrap(), out.mesh.face(copy).unwrap());
        assert_eq!(old.corners.len(), new.corners.len());
        for (a, b) in old.corners.iter().zip(&new.corners) {
            assert!(mesh.position(b.vertex).is_none(), "a vertex of its own");
            assert_eq!(mesh.position(a.vertex), out.mesh.position(b.vertex));
            assert_eq!((a.uv, a.normal), (b.uv, b.normal));
        }
    }
    for face in &mesh.data().faces {
        assert_eq!(
            out.mesh.face(face.id),
            Some(face),
            "the original is untouched"
        );
    }
    // The copies hold together and to nothing else.
    assert_eq!(
        selection::linked(&out.mesh, Mode::Face, &out.selection.ids[..1]),
        out.selection.ids
    );
    // Moving the copy, as the editor does next, leaves the original where it was.
    let moved = edit::transform(
        &out.mesh,
        &out.selection,
        Mat4::from_translation(Vec3::new(0., 2., 0.)),
    )
    .unwrap();
    for vertex in &mesh.data().vertices {
        assert_eq!(moved.position(vertex.id), mesh.position(vertex.id));
    }
    for &copy in &out.selection.ids {
        for corner in &moved.face(copy).unwrap().corners {
            assert!(moved.position(corner.vertex).unwrap().y >= 1.5);
        }
    }
}

#[test]
fn folded_faces_and_caps_are_copied_as_they_are() {
    let mesh = cube();
    let pulled = edit::transform(
        &mesh,
        &select(Mode::Vertex, vec![mesh.data().vertices[0].id]),
        Mat4::from_translation(Vec3::new(0.2, 0.3, 0.1)),
    )
    .unwrap();
    let mut folded: Vec<u32> = pulled.prepared().folded.iter().copied().collect();
    folded.sort_unstable();
    assert_eq!(folded.len(), 3);
    let out = duplicate::apply(&pulled, &select(Mode::Face, folded.clone())).unwrap();
    for (&source, &copy) in folded.iter().zip(&out.selection.ids) {
        assert!(out.mesh.prepared().folded.contains(&copy));
        assert_eq!(folds(&out.mesh, copy), folds(&pulled, source));
        assert!((area_of(&out.mesh, copy) - area_of(&pulled, source)).abs() < 1e-6);
    }

    let cylinder = primitives::generate(Primitive::Cylinder, 8, Parameters::default()).unwrap();
    let cap = cylinder
        .data()
        .faces
        .iter()
        .find(|f| f.corners.len() == 8)
        .unwrap()
        .id;
    let out = duplicate::apply(&cylinder, &select(Mode::Face, vec![cap])).unwrap();
    assert_eq!(counts(&out.mesh), (16 + 8, 24 + 8, 10 + 1));
    let copy = out.selection.ids[0];
    assert_eq!(out.mesh.face(copy).unwrap().corners.len(), 8);
    // An octagon of radius one half.
    assert!((area_of(&out.mesh, copy) - 0.5 * 2f32.sqrt()).abs() < 1e-6);
}

#[test]
fn only_existing_faces_can_be_duplicated() {
    let mesh = cube();
    let face = mesh.data().faces[0].id;
    for selection in [
        select(Mode::Face, vec![]),
        select(Mode::Face, vec![9999]),
        select(Mode::Face, vec![face, face]),
        select(Mode::Edge, vec![mesh.data().edges[0].id]),
        select(Mode::Vertex, vec![mesh.data().vertices[0].id]),
        select(Mode::Object, vec![]),
    ] {
        let error = duplicate::apply(&mesh, &selection).err().unwrap();
        assert!(error.contains("faces a duplicar"), "{error}");
    }
}
