//! One mirrored copy across a local axis plane, welded on the plane or as a separate shell.
use glam::{Mat4, Vec3};
use oxy_core::{
    document::Primitive,
    geometry::{
        mirror::Axis,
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
fn select(mode: Mode, ids: Vec<u32>) -> Selection {
    Selection {
        mode,
        ids,
        through: false,
    }
}
/// The same mesh somewhere else, with its corner normals: `edit::transform` would clear them.
fn moved(mesh: &EditableMesh, by: Vec3) -> EditableMesh {
    let mut data = mesh.data().clone();
    for vertex in &mut data.vertices {
        vertex.position = (Vec3::from(vertex.position) + by).to_array();
    }
    EditableMesh::new(data).unwrap()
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
fn flipped(mut point: Vec3, axis: usize) -> Vec3 {
    point[axis] = -point[axis];
    point
}
/// The lines a face bends along, as the positions of their ends, seen in the mirror or not.
fn folds(mesh: &EditableMesh, face: u32, mirrored: Option<usize>) -> Vec<[[i32; 3]; 2]> {
    let key = |id: u32| {
        let position = mesh.position(id).unwrap();
        (mirrored.map_or(position, |axis| flipped(position, axis)) * 1e4)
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
/// The triangles of `faces` as the positions of their corners, seen in the mirror or not.
fn surface(mesh: &EditableMesh, faces: &[u32], mirrored: Option<usize>) -> Vec<[[i32; 3]; 3]> {
    let mut triangles: Vec<_> = mesh
        .prepared()
        .triangles
        .iter()
        .filter(|t| faces.contains(&t.face))
        .map(|t| {
            let mut corners = mesh.triangle_points(t).map(|position| {
                (mirrored.map_or(position, |axis| flipped(position, axis)) * 1e4)
                    .round()
                    .as_ivec3()
                    .to_array()
            });
            corners.sort_unstable();
            corners
        })
        .collect();
    triangles.sort_unstable();
    triangles
}
/// Each face of the copy is the image of its source: positions, UVs and normals corner by corner,
/// and it faces away from the solid like its source does.
fn images(source: &EditableMesh, sources: &[u32], out: &operations::Output, axis: usize) {
    assert_eq!(out.selection.mode, Mode::Face);
    assert_eq!(out.selection.ids.len(), sources.len());
    for (&old, &new) in sources.iter().zip(&out.selection.ids) {
        let (old, new) = (source.face(old).unwrap(), out.mesh.face(new).unwrap());
        assert_eq!(old.corners.len(), new.corners.len());
        let normal = out.mesh.prepared().face_normals[out.mesh.prepared().faces[&new.id]];
        let old_normal = source.prepared().face_normals[source.prepared().faces[&old.id]];
        assert!(normal.abs_diff_eq(flipped(old_normal, axis), 1e-5));
        for corner in &new.corners {
            let position = out.mesh.position(corner.vertex).unwrap();
            let image = old
                .corners
                .iter()
                .find(|c| {
                    flipped(source.position(c.vertex).unwrap(), axis).abs_diff_eq(position, 1e-6)
                })
                .expect("a corner in the mirror");
            assert_eq!(image.uv, corner.uv, "the copy shares the painting");
            assert_eq!(
                image.normal.map(|n| flipped(Vec3::from(n), axis)),
                corner.normal.map(Vec3::from)
            );
        }
    }
}

#[test]
fn half_a_box_welds_into_a_closed_whole() {
    let half = moved(&cube(), Vec3::X * 0.5);
    let before = serde_json::to_vec(&half).unwrap();
    let on_plane = faces_where(&half, |n| n.x < -0.9)[0];
    let sides: Vec<u32> = half
        .data()
        .faces
        .iter()
        .map(|f| f.id)
        .filter(|&id| id != on_plane)
        .collect();
    let out = mirror::apply(&half, Axis::X, true).unwrap();
    assert_eq!(serde_json::to_vec(&half).unwrap(), before);
    assert_eq!(counts(&out.mesh), (12, 20, 10));
    closed(&out.mesh);
    assert!((volume(&out.mesh) - 2.).abs() < 1e-6);
    assert!(out.new_faces.is_empty());
    assert!(
        out.mesh.face(on_plane).is_none(),
        "the face on the plane went"
    );
    for &id in &sides {
        assert_eq!(
            out.mesh.face(id),
            half.face(id),
            "the original half is untouched"
        );
    }
    images(&half, &sides, &out, 0);
    let shared = out
        .mesh
        .data()
        .vertices
        .iter()
        .filter(|v| v.position[0] == 0.)
        .count();
    assert_eq!(
        shared, 4,
        "one vertex for both halves at each point of the plane"
    );

    // A half that was already open ends the same.
    let open = edit::delete(&half, &select(Mode::Face, vec![on_plane]), true).unwrap();
    let out = mirror::apply(&open, Axis::X, true).unwrap();
    assert_eq!(counts(&out.mesh), (12, 20, 10));
    closed(&out.mesh);
    assert!((volume(&out.mesh) - 2.).abs() < 1e-6);
}

#[test]
fn without_the_weld_the_copy_is_a_shell_of_its_own() {
    let half = moved(&cube(), Vec3::X * 0.5);
    let all: Vec<u32> = half.data().faces.iter().map(|f| f.id).collect();
    let out = mirror::apply(&half, Axis::X, false).unwrap();
    assert_eq!(counts(&out.mesh), (16, 24, 12));
    watertight(&out.mesh);
    // A copy turned inside out would take its volume away instead of adding it.
    assert!((volume(&out.mesh) - 2.).abs() < 1e-6);
    assert!(out.new_faces.is_empty());
    images(&half, &all, &out, 0);
    let mut piece = selection::linked(&out.mesh, Mode::Face, &out.selection.ids[..1]);
    piece.sort_unstable();
    assert_eq!(piece, out.selection.ids);
    for face in &half.data().faces {
        assert_eq!(out.mesh.face(face.id), Some(face));
    }
}

#[test]
fn every_axis_mirrors_and_caps_of_eight_corners_weld() {
    let cylinder = primitive(Primitive::Cylinder, Parameters::default());
    let octagon = 0.5 * 2f32.sqrt();
    let standing = moved(&cylinder, Vec3::Y * 0.5);
    let out = mirror::apply(&standing, Axis::Y, true).unwrap();
    // The cap on the plane went: two caps and sixteen walls are left.
    assert_eq!(counts(&out.mesh), (24, 40, 18));
    closed(&out.mesh);
    assert!((volume(&out.mesh) - 2. * octagon).abs() < 1e-5);
    let walls_and_cap: Vec<u32> = standing
        .data()
        .faces
        .iter()
        .enumerate()
        .filter(|(i, _)| standing.prepared().face_normals[*i].y > -0.9)
        .map(|(_, f)| f.id)
        .collect();
    images(&standing, &walls_and_cap, &out, 1);

    let out = mirror::apply(&cylinder, Axis::X, false).unwrap();
    assert_eq!(counts(&out.mesh), (32, 48, 20));
    watertight(&out.mesh);
    assert!((volume(&out.mesh) - 2. * octagon).abs() < 1e-5);

    let out = mirror::apply(&moved(&cube(), Vec3::Z * 0.5), Axis::Z, true).unwrap();
    assert_eq!(counts(&out.mesh), (12, 20, 10));
    closed(&out.mesh);
    assert!((volume(&out.mesh) - 2.).abs() < 1e-6);
    let bounds = out.mesh.prepared().bounds.unwrap();
    assert_eq!(
        bounds,
        (Vec3::new(-0.5, -0.5, -1.), Vec3::new(0.5, 0.5, 1.))
    );
}

#[test]
fn folded_faces_bend_along_the_image_of_their_folds() {
    let half = moved(&cube(), Vec3::X * 0.5);
    // A corner away from the plane, pulled out: three faces bend, two of them reach the plane.
    let far = half
        .data()
        .vertices
        .iter()
        .find(|v| Vec3::from(v.position).abs_diff_eq(Vec3::new(1., -0.5, -0.5), 1e-6))
        .unwrap()
        .id;
    let pulled = edit::transform(
        &half,
        &select(Mode::Vertex, vec![far]),
        Mat4::from_translation(Vec3::new(0.2, 0.3, 0.1)),
    )
    .unwrap();
    assert_eq!(pulled.prepared().folded.len(), 3);
    for weld in [true, false] {
        let out = mirror::apply(&pulled, Axis::X, weld).unwrap();
        let sources: Vec<u32> = pulled
            .data()
            .faces
            .iter()
            .enumerate()
            .filter(|(i, _)| !weld || pulled.prepared().face_normals[*i].x > -0.9)
            .map(|(_, f)| f.id)
            .collect();
        assert_eq!(out.selection.ids.len(), sources.len());
        let mut bent = 0;
        for (&old, &new) in sources.iter().zip(&out.selection.ids) {
            assert_eq!(
                out.mesh.prepared().folded.contains(&new),
                pulled.prepared().folded.contains(&old)
            );
            assert_eq!(folds(&out.mesh, new, None), folds(&pulled, old, Some(0)));
            bent += folds(&out.mesh, new, None).len();
        }
        assert_eq!(bent, 3);
        watertight(&out.mesh);
        // Bent along other lines, the copy would hold another volume.
        assert!((volume(&out.mesh) - 2. * volume(&pulled)).abs() < 1e-6);
        if weld {
            assert_eq!(counts(&out.mesh), (12, 20, 10));
            closed(&out.mesh);
        }
    }
}

#[test]
fn a_folded_face_of_many_corners_keeps_its_folds_across_a_welded_side() {
    // Six corners, one of them raised, and one side on the plane. Its folds follow the ids of
    // its corners, and the copy shares the two on the plane while the rest are new.
    let shapes: [[[f32; 3]; 6]; 4] = [
        // An L whose notch is deep inside it: clipped the other way round, its ears are others.
        [
            [0., 0., 0.],
            [3., 0., 0.],
            [3., 1., 0.],
            [1., 1., 0.3],
            [1., 3., 0.],
            [0., 3., 0.],
        ],
        [
            [0., -1., 0.],
            [1., -2., 0.],
            [2., -1., 0.],
            [2., 1., 0.4],
            [1., 2., 0.],
            [0., 1., 0.],
        ],
        // An L with the corner of its notch raised: where ear clipping starts matters.
        [
            [0., 0., 0.],
            [2., 0., 0.],
            [2., 1., 0.],
            [1., 1., 0.3],
            [1., 2., 0.],
            [0., 2., 0.],
        ],
        [
            [0., 0., 0.],
            [2., 0., 0.4],
            [2., 1., 0.],
            [1., 1., 0.],
            [1., 2., -0.3],
            [0., 2., 0.],
        ],
    ];
    // Every corner takes its turn as the first of the list, and so every order of ids.
    let outlines = shapes.iter().flat_map(|shape| {
        (0..6).map(move |start| {
            let mut outline = *shape;
            outline.rotate_left(start);
            outline
        })
    });
    let mut cut_apart = 0;
    for outline in outlines {
        let mut data = MeshData::default();
        let corners = outline
            .iter()
            .map(|&p| Corner {
                vertex: data.add_vertex(Vec3::from(p)).unwrap(),
                uv: [p[0] * 0.25, p[1] * 0.25 + 0.5],
                normal: None,
            })
            .collect();
        let face = data.add_face(corners).unwrap();
        data.complete_edges().unwrap();
        let mesh = EditableMesh::new(data).unwrap();
        assert!(mesh.prepared().folded.contains(&face));
        assert!(!folds(&mesh, face, None).is_empty());
        for weld in [true, false] {
            let out = mirror::apply(&mesh, Axis::X, weld).unwrap();
            assert_eq!(out.mesh.face(face), mesh.face(face));
            // Whatever it takes, the copy is the same surface seen in the mirror.
            assert_eq!(
                surface(&out.mesh, &out.selection.ids, None),
                surface(&mesh, &[face], Some(0))
            );
            assert_eq!(
                out.mesh.data().vertices.len(),
                if weld { 10 } else { 12 },
                "no vertex is added to bend the copy"
            );
            if let &[copy] = out.selection.ids.as_slice() {
                assert_eq!(counts(&out.mesh).2, 2);
                assert_eq!(folds(&out.mesh, copy, None), folds(&mesh, face, Some(0)));
                images(&mesh, &[face], &out, 0);
            } else {
                // No order of the outline bends like the source when two of its vertices keep
                // their ids and four get new ones: the copy comes as the four triangles.
                assert!(weld, "a copy on vertices of its own always has an order");
                assert_eq!(out.selection.ids.len(), 4);
                cut_apart += 1;
                let old: Vec<[f32; 2]> = mesh
                    .face(face)
                    .unwrap()
                    .corners
                    .iter()
                    .map(|c| c.uv)
                    .collect();
                for &part in &out.selection.ids {
                    let part = out.mesh.face(part).unwrap();
                    assert_eq!(part.corners.len(), 3);
                    assert!(part.corners.iter().all(|c| old.contains(&c.uv)));
                }
            }
        }
    }
    assert!(
        cut_apart > 0,
        "the deep L started at its outer corner needs it"
    );
    assert!(cut_apart < 24, "and most outlines do not");
}

#[test]
fn loose_edges_and_vertices_are_mirrored_too() {
    let half = moved(&cube(), Vec3::X * 0.5);
    let corner = half.data().vertices[1].id;
    let spike = operations::extrude(
        &half,
        &select(Mode::Vertex, vec![corner]),
        Vec3::new(1., 0., 0.),
        false,
    )
    .unwrap();
    let mut data = spike.mesh.data().clone();
    data.add_vertex(Vec3::new(3., 3., 3.)).unwrap();
    // A loose edge lying on the plane is its own image.
    let on_plane = [0.25, 0.75].map(|z| data.add_vertex(Vec3::new(0., 2., z)).unwrap());
    let id = data.allocate_id().unwrap();
    data.edges.push(Edge {
        id,
        vertices: on_plane,
    });
    let mesh = EditableMesh::new(data).unwrap();
    assert_eq!(counts(&mesh), (12, 14, 6));

    let apart = mirror::apply(&mesh, Axis::X, false).unwrap();
    assert_eq!(counts(&apart.mesh), (24, 28, 12));
    let welded = mirror::apply(&mesh, Axis::X, true).unwrap();
    // Shared: the four corners of the box on the plane with the four edges between them, and
    // the loose edge there with its two ends. The face on the plane went from both halves.
    assert_eq!(counts(&welded.mesh), (24 - 6, 28 - 5, 12 - 2));
    assert!(welded.mesh.edge(id).is_some());
}

#[test]
fn the_weld_reaches_only_as_far_as_its_tolerance() {
    // Within a hundred-thousandth of the size of the mesh: on the plane, and put exactly there.
    let near = moved(&cube(), Vec3::X * (0.5 + 4e-6));
    let out = mirror::apply(&near, Axis::X, true).unwrap();
    assert_eq!(counts(&out.mesh), (12, 20, 10));
    closed(&out.mesh);
    let bounds = out.mesh.prepared().bounds.unwrap();
    assert_eq!(bounds.0.x, -bounds.1.x);
    assert_eq!(
        out.mesh
            .data()
            .vertices
            .iter()
            .filter(|v| v.position[0] == 0.)
            .count(),
        4
    );
    // A thousandth away is off the plane: nothing is shared.
    let off = moved(&cube(), Vec3::X * 0.501);
    let out = mirror::apply(&off, Axis::X, true).unwrap();
    assert_eq!(counts(&out.mesh), (16, 24, 12));
    watertight(&out.mesh);
}

#[test]
fn a_mesh_across_the_plane_or_all_on_it_cannot_be_welded() {
    let sheet = primitive(
        Primitive::Plane,
        Parameters {
            plane_divisions: [2, 2],
            ..Default::default()
        },
    );
    let before = serde_json::to_vec(&sheet).unwrap();
    // The sheet has vertices on both sides of the plane where X is zero: the refusal says what
    // to do about it.
    assert!(mirror::crosses(&sheet, Axis::X));
    let error = mirror::apply(&sheet, Axis::X, true).err().unwrap();
    assert_eq!(error, mirror::CROSSES);
    for said in [
        "de um lado só do plano",
        "pivô",
        "corte a peça",
        "desligue a solda",
    ] {
        assert!(error.contains(said), "{said}: {error}");
    }
    // The sheet lies on the plane where Y is zero: on it, not across it.
    assert!(!mirror::crosses(&sheet, Axis::Y));
    let error = mirror::apply(&sheet, Axis::Y, true).err().unwrap();
    assert!(error.contains("inteira está sobre o plano"), "{error}");
    assert_eq!(serde_json::to_vec(&sheet).unwrap(), before);
    // Without the weld both are plain copies.
    assert_eq!(
        counts(&mirror::apply(&sheet, Axis::X, false).unwrap().mesh),
        (18, 24, 8)
    );
    assert_eq!(
        counts(&mirror::apply(&sheet, Axis::Y, false).unwrap().mesh),
        (18, 24, 8)
    );

    let empty = EditableMesh::new(MeshData::default()).unwrap();
    assert!(!mirror::crosses(&empty, Axis::Z));
    let error = mirror::apply(&empty, Axis::Z, false).err().unwrap();
    assert!(error.contains("vazia"), "{error}");
}

#[test]
fn a_piece_across_the_plane_with_no_vertex_on_it_is_refused_with_the_weld() {
    // A new shape is centred on its pivot: no vertex on the plane, four on each side. Welded,
    // the copy would run through the piece.
    let centred = cube();
    let before = serde_json::to_vec(&centred).unwrap();
    for axis in [Axis::X, Axis::Y, Axis::Z] {
        assert!(mirror::crosses(&centred, axis));
        assert_eq!(
            mirror::apply(&centred, axis, true).err().unwrap(),
            mirror::CROSSES
        );
        // Without the weld it is a copy like any other.
        assert_eq!(
            counts(&mirror::apply(&centred, axis, false).unwrap().mesh),
            (16, 24, 12)
        );
    }
    assert_eq!(serde_json::to_vec(&centred).unwrap(), before);
    // Barely across is across: a thousandth of the piece is a hundred times the tolerance.
    let barely = moved(&cube(), Vec3::X * 0.499);
    assert!(mirror::crosses(&barely, Axis::X));
    assert!(mirror::apply(&barely, Axis::X, true).is_err());
    // Within the tolerance of the plane a vertex is on it, whichever side its rounding fell:
    // the half welds as before.
    for by in [0.5 + 4e-6, 0.5 - 4e-6] {
        let near = moved(&cube(), Vec3::X * by);
        assert!(!mirror::crosses(&near, Axis::X), "{by}");
        let out = mirror::apply(&near, Axis::X, true).unwrap();
        assert_eq!(counts(&out.mesh), (12, 20, 10));
        closed(&out.mesh);
    }
    // On one side and away from the plane nothing is shared and nothing is refused, on either
    // side of it.
    for by in [2., -2.] {
        let away = moved(&cube(), Vec3::X * by);
        assert!(!mirror::crosses(&away, Axis::X));
        let out = mirror::apply(&away, Axis::X, true).unwrap();
        assert_eq!(counts(&out.mesh), (16, 24, 12));
    }
}

#[test]
fn a_piece_on_one_side_that_folds_back_to_the_plane_still_cannot_be_welded() {
    // Two sheets that meet in an edge lying on the plane, both on the +X side, like an open
    // book against it: the piece does not cross the plane, but that edge would get four faces.
    let mut data = MeshData::default();
    let mut vertex = |x: f32, y: f32, z: f32| data.add_vertex(Vec3::new(x, y, z)).unwrap();
    let spine = [vertex(0., 0., 0.), vertex(0., 0., 1.)];
    let up = [vertex(1., 1., 1.), vertex(1., 1., 0.)];
    let down = [vertex(1., -1., 0.), vertex(1., -1., 1.)];
    let corner = |vertex| Corner {
        vertex,
        uv: [0., 0.],
        normal: None,
    };
    for page in [
        [spine[0], spine[1], up[0], up[1]],
        [spine[1], spine[0], down[0], down[1]],
    ] {
        data.add_face(page.into_iter().map(corner).collect())
            .unwrap();
    }
    data.complete_edges().unwrap();
    let book = EditableMesh::new(data).unwrap();
    assert!(!mirror::crosses(&book, Axis::X));
    let error = mirror::apply(&book, Axis::X, true).err().unwrap();
    assert!(error.contains("ficaria com quatro"), "{error}");
    assert_ne!(error, mirror::CROSSES);
    assert_eq!(
        counts(&mirror::apply(&book, Axis::X, false).unwrap().mesh),
        (12, 14, 4)
    );
}
