//! The four shapes that came with the pieces: Toro, Disco, Icosfera and Cubo chanfrado.
use glam::{Vec2, Vec3};
use oxy_core::{
    document::*,
    geometry::{
        atlas, cuts, duplicate, edit, inset, merge, mirror, operations,
        primitives::{self, Parameters},
        selection::{Mode, Selection},
        solidify, *,
    },
    physics3d::{CollisionShape, PhysicsWorld, QueryOptions, generate_collider},
};
use std::collections::HashSet;

const NEW: [Primitive; 4] = [
    Primitive::Torus,
    Primitive::Disc,
    Primitive::Icosphere,
    Primitive::BeveledCube,
];

fn generate(kind: Primitive, sides: u32, parameters: Parameters) -> EditableMesh {
    primitives::generate(kind, sides, parameters)
        .unwrap_or_else(|error| panic!("{kind:?} {sides} {parameters:?}: {error}"))
}
/// A shape as the editor and the agents create it.
fn created(kind: Primitive) -> Entity {
    let parameters = Parameters::for_primitive(kind);
    let mut entity = Entity::new("Forma", Some(kind));
    entity.segments = primitives::default_segments(kind);
    entity.dimensions = primitives::default_dimensions(kind, parameters);
    entity.primitive_parameters = Some(parameters);
    entity
}
fn converted(mut entity: Entity) -> EditableMesh {
    primitives::convert(&mut entity).unwrap();
    assert!(entity.primitive.is_none() && entity.primitive_parameters.is_none());
    assert_eq!(entity.dimensions, [1.; 3]);
    entity.mesh.unwrap()
}
fn counts(mesh: &EditableMesh) -> (usize, usize, usize) {
    let data = mesh.data();
    (data.vertices.len(), data.edges.len(), data.faces.len())
}
fn closed(mesh: &EditableMesh) -> bool {
    mesh.prepared()
        .incident_faces
        .iter()
        .all(|faces| faces.len() == 2)
}
/// Six times the volume the triangles enclose, positive when they face outwards.
fn volume(mesh: &EditableMesh) -> f32 {
    mesh.prepared()
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = mesh.triangle_points(t);
            a.dot(b.cross(c))
        })
        .sum()
}
fn faces(_mesh: &EditableMesh, ids: &[u32]) -> Selection {
    Selection {
        mode: Mode::Face,
        ids: ids.to_vec(),
        through: false,
    }
}
/// The triangles of the mesh on its image.
fn uv_triangles(mesh: &EditableMesh) -> Vec<(u32, [Vec2; 3])> {
    mesh.prepared()
        .triangles
        .iter()
        .map(|t| {
            let face = mesh.face(t.face).unwrap();
            (t.face, t.corners.map(|i| Vec2::from(face.corners[i].uv)))
        })
        .collect()
}
fn area(polygon: &[Vec2]) -> f32 {
    let mut sum = 0.;
    for (i, a) in polygon.iter().enumerate() {
        sum += a.perp_dot(polygon[(i + 1) % polygon.len()]);
    }
    sum * 0.5
}
/// The area two triangles of the image share: one clipped by each side of the other.
fn overlap(a: &[Vec2; 3], b: &[Vec2; 3]) -> f32 {
    let mut polygon = a.to_vec();
    let turn = area(b).signum();
    for i in 0..3 {
        let (from, to) = (b[i], b[(i + 1) % 3]);
        let inside = |p: Vec2| (to - from).perp_dot(p - from) * turn >= 0.;
        let mut clipped = Vec::new();
        for (j, &current) in polygon.iter().enumerate() {
            let next = polygon[(j + 1) % polygon.len()];
            if inside(current) {
                clipped.push(current);
            }
            if inside(current) != inside(next) {
                let along =
                    (to - from).perp_dot(current - from) / (to - from).perp_dot(current - next);
                clipped.push(current + (next - current) * along);
            }
        }
        polygon = clipped;
        if polygon.len() < 3 {
            return 0.;
        }
    }
    area(&polygon).abs()
}

#[test]
fn each_new_shape_has_the_components_its_parameters_ask_for() {
    // A torus is a grid closed both ways: as many vertices as faces, and one hole.
    for (around, tube) in [(3, 3), (8, 6), (16, 8), (64, 24)] {
        let mesh = generate(
            Primitive::Torus,
            around,
            Parameters {
                tube_segments: tube,
                ..Parameters::for_primitive(Primitive::Torus)
            },
        );
        let n = (around * tube) as usize;
        assert_eq!(counts(&mesh), (n, 2 * n, n));
        assert!(closed(&mesh));
        assert!(mesh.data().faces.iter().all(|f| f.corners.len() == 4));
        assert_eq!(mesh.data().shading, Shading::Smooth);
    }
    // A disc is one face, open all around.
    for sides in [3, 16, 256] {
        let mesh = generate(Primitive::Disc, sides, Parameters::default());
        let n = sides as usize;
        assert_eq!(counts(&mesh), (n, n, 1));
        assert!(
            mesh.prepared()
                .incident_faces
                .iter()
                .all(|faces| faces.len() == 1)
        );
        assert_eq!(mesh.prepared().face_normals[0], Vec3::Y);
    }
    // An icosphere has twenty triangles, and four times more at each step.
    for subdivisions in 1..=primitives::MAX_SUBDIVISIONS {
        let mesh = generate(
            Primitive::Icosphere,
            8,
            Parameters {
                subdivisions,
                ..Default::default()
            },
        );
        let steps = 1usize << (subdivisions - 1);
        let square = steps * steps;
        assert_eq!(counts(&mesh), (10 * square + 2, 30 * square, 20 * square));
        assert!(closed(&mesh));
        assert!(mesh.data().faces.iter().all(|f| f.corners.len() == 3));
        assert_eq!(mesh.data().shading, Shading::Smooth);
    }
    // A beveled cube: six faces, a strip on each edge and a patch on each corner.
    for segments in [1, 2, 3, primitives::MAX_BEVEL_SEGMENTS] {
        let mesh = generate(
            Primitive::BeveledCube,
            8,
            Parameters {
                bevel_segments: segments,
                ..Default::default()
            },
        );
        let s = segments as usize;
        let (vertices, faces) = (4 * (s + 1) * (s + 2), 6 + 12 * s + 8 * s * s);
        assert_eq!(counts(&mesh), (vertices, vertices + faces - 2, faces));
        assert!(closed(&mesh));
        assert_eq!(mesh.data().shading, Shading::Flat);
        assert!(mesh.prepared().folded.is_empty());
    }
    // The one-segment bevel is the chamfer: eight triangles and eighteen quads.
    let chamfer = generate(Primitive::BeveledCube, 8, Parameters::default());
    let corners = |n: usize| {
        chamfer
            .data()
            .faces
            .iter()
            .filter(|f| f.corners.len() == n)
            .count()
    };
    assert_eq!((corners(3), corners(4)), (8, 18));
}

#[test]
fn the_new_shapes_face_outwards_and_enclose_what_they_should() {
    for kind in NEW {
        for (sides, parameters) in [
            (8, Parameters::for_primitive(kind)),
            (
                5,
                Parameters {
                    tube_segments: 7,
                    subdivisions: 3,
                    bevel: [0.05, 0.2, 0.4],
                    bevel_segments: 4,
                    wall_fraction: 0.9,
                    ..Default::default()
                },
            ),
        ] {
            let mesh = generate(kind, sides, parameters);
            for t in &mesh.prepared().triangles {
                let [a, b, c] = mesh.triangle_points(t);
                let normal = (b - a).cross(c - a);
                assert!(normal.length() > 1e-9, "{kind:?}");
                let middle = (a + b + c) / 3.;
                let outwards = match kind {
                    Primitive::Disc => Vec3::Y,
                    // Away from the middle line of the tube, in the box the shape fills.
                    Primitive::Torus => {
                        let ring = Vec3::new(middle.x, 0., middle.z).normalize()
                            * (0.5 - parameters.wall_fraction * 0.25);
                        middle - ring
                    }
                    _ => middle,
                };
                assert!(normal.dot(outwards) > 0., "{kind:?} {sides}");
            }
            // The normals kept for the light point the way of the faces they belong to.
            for (index, face) in mesh.data().faces.iter().enumerate() {
                for corner in &face.corners {
                    let normal = Vec3::from(corner.normal.unwrap());
                    assert!(
                        normal.dot(mesh.prepared().face_normals[index]) > 0.2,
                        "{kind:?}"
                    );
                }
            }
            if kind != Primitive::Disc {
                assert!(volume(&mesh) > 0., "{kind:?}");
            }
        }
    }
    // The finest icosphere is nearly the sphere: its volume is that of radius one half.
    let fine = generate(
        Primitive::Icosphere,
        8,
        Parameters {
            subdivisions: 5,
            ..Default::default()
        },
    );
    let sphere = 4. / 3. * std::f32::consts::PI * 0.125;
    assert!((volume(&fine) / 6. - sphere).abs() < sphere * 0.01);
}

#[test]
fn the_new_shapes_fill_the_box_of_their_dimensions() {
    let bounds = |mesh: &EditableMesh| mesh.prepared().bounds.unwrap();
    // Sides in fours put a vertex at the end of each axis.
    let torus = generate(
        Primitive::Torus,
        16,
        Parameters::for_primitive(Primitive::Torus),
    );
    let (min, max) = bounds(&torus);
    assert!((min + Vec3::splat(0.5)).abs().max_element() < 1e-6, "{min}");
    assert!((max - Vec3::splat(0.5)).abs().max_element() < 1e-6, "{max}");
    // The hole of the ring is open along Y: nothing reaches the axis.
    let across = 0.5 * 0.25;
    for vertex in &torus.data().vertices {
        let p = Vec3::from(vertex.position);
        let from_axis = Vec2::new(p.x, p.z).length();
        assert!(from_axis > 0.5 - 2. * across - 1e-6 && from_axis < 0.5 + 1e-6);
    }
    let disc = generate(Primitive::Disc, 16, Parameters::default());
    let (min, max) = bounds(&disc);
    assert_eq!((min.y, max.y), (0., 0.));
    assert!((min.x + 0.5).abs() < 1e-6 && (max.z - 0.5).abs() < 1e-6);
    for subdivisions in 1..=4 {
        let mesh = generate(
            Primitive::Icosphere,
            8,
            Parameters {
                subdivisions,
                ..Default::default()
            },
        );
        for vertex in &mesh.data().vertices {
            assert!((Vec3::from(vertex.position).length() - 0.5).abs() < 1e-6);
        }
        let (min, max) = bounds(&mesh);
        if subdivisions > 1 {
            // Divided, it has a vertex at the end of each axis.
            assert_eq!((min, max), (Vec3::splat(-0.5), Vec3::splat(0.5)));
        }
        // It mirrors across the three planes: each vertex has its twin on the other side.
        let places: HashSet<[i32; 3]> = mesh
            .data()
            .vertices
            .iter()
            .map(|v| v.position.map(|c| (c * 1e5).round() as i32))
            .collect();
        for place in &places {
            for axis in 0..3 {
                let mut twin = *place;
                twin[axis] = -twin[axis];
                assert!(places.contains(&twin), "{subdivisions}: {place:?}");
            }
        }
    }
    for segments in [1, 4] {
        let mesh = generate(
            Primitive::BeveledCube,
            8,
            Parameters {
                bevel: [0.1, 0.25, 0.4],
                bevel_segments: segments,
                ..Default::default()
            },
        );
        assert_eq!(bounds(&mesh), (Vec3::splat(-0.5), Vec3::splat(0.5)));
        // Each flat face is the side less the bevel at both ends.
        let flat: Vec<_> = mesh
            .data()
            .faces
            .iter()
            .filter(|f| f.corners.len() == 4 && f.corners[0].normal == f.corners[2].normal)
            .filter(|f| {
                let normal = Vec3::from(f.corners[0].normal.unwrap());
                normal.abs().max_element() == 1.
            })
            .collect();
        assert_eq!(flat.len(), 6);
        for face in flat {
            let axis = Vec3::from(face.corners[0].normal.unwrap())
                .abs()
                .to_array()
                .iter()
                .position(|c| *c == 1.)
                .unwrap();
            for corner in &face.corners {
                let p = mesh.position(corner.vertex).unwrap();
                assert_eq!(p[axis].abs(), 0.5);
                for (other, part) in [0.1, 0.25, 0.4].into_iter().enumerate() {
                    if other != axis {
                        assert!((p[other].abs() - (0.5 - part)).abs() < 1e-6);
                    }
                }
            }
        }
    }
}

#[test]
fn the_painting_of_each_new_shape_has_its_own_place_on_the_image() {
    for (kind, sides, parameters) in [
        (
            Primitive::Torus,
            8,
            Parameters::for_primitive(Primitive::Torus),
        ),
        (
            Primitive::Torus,
            5,
            Parameters {
                tube_segments: 3,
                ..Default::default()
            },
        ),
        (Primitive::Disc, 16, Parameters::default()),
        (
            Primitive::Icosphere,
            8,
            Parameters {
                subdivisions: 1,
                ..Default::default()
            },
        ),
        (Primitive::Icosphere, 8, Parameters::default()),
        (Primitive::BeveledCube, 8, Parameters::default()),
        (
            Primitive::BeveledCube,
            8,
            Parameters {
                bevel_segments: 3,
                ..Default::default()
            },
        ),
    ] {
        let mesh = generate(kind, sides, parameters);
        let triangles = uv_triangles(&mesh);
        let mut total = 0.;
        for (_, triangle) in &triangles {
            for uv in triangle {
                assert!(
                    (0.0..=1.0).contains(&uv.x) && (0.0..=1.0).contains(&uv.y),
                    "{kind:?}: {uv}"
                );
            }
            // Every triangle has room to be painted, and reads as drawn, never mirrored: with
            // the image's origin at the top left, that is a negative turn here.
            let turn = area(triangle);
            assert!(turn < -1e-7, "{kind:?}: {triangle:?}");
            total -= turn;
        }
        assert!(total <= 1. + 1e-5, "{kind:?}: {total}");
        for (i, (face, a)) in triangles.iter().enumerate() {
            for (other, b) in &triangles[i + 1..] {
                if face != other {
                    let shared = overlap(a, b);
                    assert!(shared < 1e-6, "{kind:?}: {face} e {other} dividem {shared}");
                }
            }
        }
        // A point of the image finds the face painted there, as the painting tab asks.
        for (face, triangle) in &triangles {
            let middle = (triangle[0] + triangle[1] + triangle[2]) / 3.;
            assert_eq!(uv::pick(&mesh, middle, &[]), Some(*face), "{kind:?}");
        }
        // And the atlas takes the shape as it is, with room left or not, never as a repetition.
        let size = [512, 512];
        let allocation = atlas::allocate(&mesh, &[], size, 1).unwrap();
        assert_eq!(allocation.expansion, 1);
    }
    // The flat faces of the beveled cube sit where the cube has its own, in the upper three
    // quarters of the image.
    let cube = generate(Primitive::Cube, 8, Parameters::default());
    let beveled = generate(Primitive::BeveledCube, 8, Parameters::default());
    for (plain, face) in cube.data().faces.iter().zip(&beveled.data().faces) {
        for (a, b) in plain.corners.iter().zip(&face.corners) {
            assert!((a.uv[0] - b.uv[0]).abs() < 1e-6);
            assert!((a.uv[1] * 0.75 - b.uv[1]).abs() < 1e-6);
            let (p, q) = (
                cube.position(a.vertex).unwrap(),
                beveled.position(b.vertex).unwrap(),
            );
            // The same corner of the same face, drawn back by the bevel.
            assert!((p - q).abs().max_element() <= 0.1 + 1e-6);
        }
    }
}

#[test]
fn a_new_shape_converts_to_the_mesh_it_shows_and_goes_through_the_document() {
    for kind in NEW {
        let mut entity = created(kind);
        entity.dimensions = match kind {
            Primitive::Torus => [3., 0.5, 3.],
            Primitive::Disc => [2., 1., 2.],
            Primitive::Icosphere => [2.; 3],
            _ => [2., 1., 0.5],
        };
        let unit = primitives::for_entity(&entity).unwrap();
        let mesh = converted(entity.clone());
        assert_eq!(counts(&mesh), counts(&unit));
        let dimensions = Vec3::from(entity.dimensions);
        for vertex in &unit.data().vertices {
            let p = mesh.position(vertex.id).unwrap();
            assert!((p - Vec3::from(vertex.position) * dimensions).length() < 1e-6);
        }
        let (min, max) = mesh.prepared().bounds.unwrap();
        if kind == Primitive::Disc {
            assert_eq!((min.y, max.y), (0., 0.));
            assert!((max.x - min.x - 2.).abs() < 1e-5);
        } else {
            assert!(
                (max - min - dimensions).abs().max_element() < 1e-5,
                "{kind:?}"
            );
        }
        // Converted, each corner keeps the light of the shape, turned to the new proportions.
        for (index, face) in mesh.data().faces.iter().enumerate() {
            for corner in &face.corners {
                let normal = Vec3::from(corner.normal.unwrap());
                assert!((normal.length() - 1.).abs() < 1e-3);
                assert!(normal.dot(mesh.prepared().face_normals[index]) > 0.2);
            }
        }
        // The image does not move with the conversion.
        for (before, after) in unit.data().faces.iter().zip(&mesh.data().faces) {
            for (a, b) in before.corners.iter().zip(&after.corners) {
                assert_eq!(a.uv, b.uv);
            }
        }
        // Shape and mesh go to the document and come back the same.
        let mut edited = entity.clone();
        edited.id = new_id();
        primitives::convert(&mut edited).unwrap();
        for piece in [&entity, &edited] {
            let text = serde_json::to_string(piece).unwrap();
            let back: Entity = serde_json::from_str(&text).unwrap();
            assert_eq!(&back, piece, "{kind:?}");
        }
        let mut project = Project::new("Formas");
        project.scenes[0].kind = SceneKind::ThreeD;
        project.scenes[0].entities.extend([entity, edited]);
        validate_project(&project).unwrap();
        let bytes = serde_json::to_vec(&project).unwrap();
        assert_eq!(oxy_core::migration::read(&bytes).unwrap(), project);
    }
}

#[test]
fn the_document_keeps_its_format_and_names_the_new_shapes() {
    assert_eq!(SCHEMA_VERSION, 6);
    // A shape with the parameters of before writes them exactly as before.
    let mut cube = Entity::new("Caixa", Some(Primitive::Cube));
    cube.primitive_parameters = Some(Parameters::default());
    let json = serde_json::to_value(&cube).unwrap();
    let written: Vec<&str> = json["primitive_parameters"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        written,
        [
            "height_divisions",
            "latitude",
            "plane_divisions",
            "wall_fraction"
        ]
    );
    // And a document of 0.7.0, which has only those, reads as it did.
    let old: Parameters = serde_json::from_value(serde_json::json!({
        "latitude": 12, "height_divisions": 3, "plane_divisions": [4, 2], "wall_fraction": 0.4
    }))
    .unwrap();
    assert_eq!(
        old,
        Parameters {
            latitude: 12,
            height_divisions: 3,
            plane_divisions: [4, 2],
            wall_fraction: 0.4,
            ..Default::default()
        }
    );
    assert!(old.validate().is_ok());
    // The new shapes are new names of the same field: a version that does not know them
    // refuses the document at that name, since nothing else tells it apart.
    for (kind, name) in NEW
        .into_iter()
        .zip(["Torus", "Disc", "Icosphere", "BeveledCube"])
    {
        let json = serde_json::to_value(created(kind)).unwrap();
        assert_eq!(json["primitive"], name);
    }
    let mut round = created(Primitive::BeveledCube);
    round.primitive_parameters = Some(Parameters {
        bevel: [0.2, 0.1, 0.05],
        bevel_segments: 4,
        tube_segments: 12,
        subdivisions: 3,
        ..Default::default()
    });
    let json = serde_json::to_value(&round).unwrap();
    let parameters = &json["primitive_parameters"];
    assert_eq!(parameters["bevel_segments"], 4);
    assert_eq!(parameters["tube_segments"], 12);
    assert_eq!(parameters["subdivisions"], 3);
    assert_eq!(parameters["bevel"].as_array().unwrap().len(), 3);
    assert_eq!(serde_json::from_value::<Entity>(json).unwrap(), round);
    // What a shape cannot be is told in the person's words.
    for wrong in [
        Parameters {
            tube_segments: 2,
            ..Default::default()
        },
        Parameters {
            subdivisions: primitives::MAX_SUBDIVISIONS + 1,
            ..Default::default()
        },
        Parameters {
            bevel: [0.1, 0.5, 0.1],
            ..Default::default()
        },
        Parameters {
            bevel_segments: 0,
            ..Default::default()
        },
    ] {
        let error = wrong.validate().unwrap_err();
        assert!(
            error.contains("chanfro") && error.contains("toro"),
            "{error}"
        );
        assert!(primitives::generate(Primitive::BeveledCube, 8, wrong).is_err());
    }
    let mut project = Project::new("Formas");
    project.scenes[0].kind = SceneKind::ThreeD;
    let mut wrong = created(Primitive::Torus);
    wrong.primitive_parameters.as_mut().unwrap().tube_segments = 1;
    project.scenes[0].entities.push(wrong);
    assert!(validate_project(&project).unwrap_err().contains("toro"));
}

#[test]
fn the_studio_operations_work_on_the_converted_shapes() {
    for kind in NEW {
        let mut entity = created(kind);
        if kind == Primitive::BeveledCube {
            entity.dimensions = [2., 1., 1.];
        }
        let mesh = converted(entity);
        let first = mesh.data().faces[0].id;
        let normal = mesh.prepared().face_normals[0];
        // Extrude a face, and give the new walls their place on a 512 image.
        let extruded = operations::extrude(&mesh, &faces(&mesh, &[first]), normal * 0.2, false)
            .unwrap_or_else(|error| panic!("{kind:?}: {error}"));
        assert!(extruded.mesh.data().faces.len() > mesh.data().faces.len());
        assert!(!extruded.new_faces.is_empty());
        let placed = atlas::allocate(&extruded.mesh, &extruded.new_faces, [512, 512], 1)
            .or_else(|_| atlas::allocate(&extruded.mesh, &extruded.new_faces, [512, 512], 2))
            .unwrap_or_else(|error| panic!("{kind:?}: {error}"));
        assert_eq!(counts(&placed.mesh), counts(&extruded.mesh));
        // An inner border on the same face.
        let framed = inset::apply(&mesh, &faces(&mesh, &[first]), 60., Vec3::ZERO, false)
            .unwrap_or_else(|error| panic!("{kind:?}: {error}"));
        assert!(framed.mesh.data().faces.len() > mesh.data().faces.len());
        // Triangulate everything, then delete one face: the mesh stays valid and opens.
        let all: Vec<u32> = mesh.data().faces.iter().map(|f| f.id).collect();
        let triangles = edit::triangulate(&mesh, &faces(&mesh, &all)).unwrap();
        assert_eq!(
            triangles.data().faces.len(),
            mesh.prepared().triangles.len()
        );
        let opened = edit::delete(&mesh, &faces(&mesh, &[first]), false).unwrap();
        assert_eq!(opened.data().faces.len(), mesh.data().faces.len() - 1);
        // A copy in the same place welds back into the shape it copies.
        let doubled = duplicate::apply(&mesh, &faces(&mesh, &all)).unwrap().mesh;
        assert_eq!(doubled.data().faces.len(), all.len() * 2);
        let object = Selection::default();
        let welded = merge::by_distance(&doubled, &object, 1e-4).unwrap();
        assert_eq!(welded.removed, mesh.data().vertices.len());
        // The other half across X, as a shell of its own.
        let mirrored = mirror::apply(&mesh, mirror::Axis::X, false).unwrap().mesh;
        assert_eq!(mirrored.data().faces.len(), all.len() * 2);
    }
    // A cut around the tube of the torus goes all the way and closes.
    let torus = converted(created(Primitive::Torus));
    let quad = &torus.data().faces[0];
    let along = pair([quad.corners[0].vertex, quad.corners[1].vertex]);
    let edge = torus.data().edges[torus.prepared().edge_pairs[&along]].id;
    let cut = cuts::loop_cut(&torus, edge, 1, 0.).unwrap().output.mesh;
    assert_eq!(cut.data().faces.len(), torus.data().faces.len() + 8);
    assert!(closed(&cut));
    // The disc, an open surface, takes thickness and becomes a closed coin.
    let disc = converted(created(Primitive::Disc));
    let coin = solidify::apply(&disc, &Selection::default(), 0.1)
        .unwrap()
        .mesh;
    assert!(closed(&coin));
    assert_eq!(coin.data().faces.len(), 2 + 16);
    assert!(volume(&coin) > 0.);
}

#[test]
fn the_new_shapes_are_created_and_collide_like_the_others() {
    use oxy_core::{command, editing, query};
    use serde_json::{Value as Json, json};
    let mut project = editing::blank_project("Formas", SceneKind::ThreeD).unwrap();
    let scene = project.start_scene.clone();
    let run = |project: &mut Project, value: Json| {
        command::apply_and_report(project, &scene, &command::parse(&value).unwrap())
    };
    let report = run(
        &mut project,
        json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Torus"}},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Disc"}},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Icosphere"}},
            {"op": "create_entity", "kind": {"type": "shape", "shape": "BeveledCube"}},
            {"op": "add_component", "entity": "$0", "component": "collider3d"},
            {"op": "add_component", "entity": "$1", "component": "collider3d"},
            {"op": "add_component", "entity": "$2", "component": "collider3d"},
            {"op": "add_component", "entity": "$3", "component": "collider3d"},
            {"op": "fit_collider", "entity": "$0", "shape": "auto"},
            {"op": "fit_collider", "entity": "$1", "shape": "auto"},
            {"op": "fit_collider", "entity": "$2", "shape": "auto"},
            {"op": "fit_collider", "entity": "$3", "shape": "auto"},
            {"op": "set_transform", "entity": "$1", "position": [3.0, 0.0, 0.0]},
            {"op": "set_transform", "entity": "$2", "position": [6.0, 0.0, 0.0]},
            {"op": "set_transform", "entity": "$3", "position": [9.0, 0.0, 0.0]},
        ]),
    )
    .unwrap();
    assert!(report.get("warnings").is_none(), "{report}");
    let entity = |project: &Project, index: usize| {
        let id = report["created"][index.to_string()][0]["id"]
            .as_str()
            .unwrap();
        project.scene(&scene).unwrap().entity(id).unwrap().clone()
    };
    // Each one comes with its name, its sides and the parameters of its kind.
    let names: Vec<String> = (0..4).map(|i| entity(&project, i).name).collect();
    assert_eq!(names, ["Toro", "Disco", "Icosfera", "Cubo chanfrado"]);
    let torus = entity(&project, 0);
    assert_eq!((torus.segments, torus.dimensions), (16, [1., 0.25, 1.]));
    assert_eq!(
        torus.primitive_parameters,
        Some(Parameters::for_primitive(Primitive::Torus))
    );
    assert_eq!(entity(&project, 1).segments, 16);
    assert_eq!(entity(&project, 3).dimensions, [1.; 3]);
    // auto: the triangles for the ring and the flat disc, the hull for the round ones.
    for (index, convex) in [(0, false), (1, false), (2, true), (3, true)] {
        let e = entity(&project, index);
        let fitted = e.physics3d.clone().unwrap();
        assert_eq!(fitted.shape, generate_collider(&e, convex).unwrap().shape);
        assert_eq!(
            matches!(fitted.shape, CollisionShape::Convex { .. }),
            convex
        );
    }
    validate_project(&project).unwrap();
    // The catalogue offers them to agents with the others.
    let shapes = &query::catalog()["shapes"];
    for name in ["Torus", "Disc", "Icosphere", "BeveledCube"] {
        assert!(shapes["3d"].as_array().unwrap().contains(&json!(name)));
    }
    assert!(
        shapes["parameters"]
            .as_str()
            .unwrap()
            .contains("bevel_segments")
    );
    // A 2D scene refuses them, as it refuses the cube.
    let mut flat = editing::blank_project("Plano", SceneKind::TwoD).unwrap();
    let flat_scene = flat.start_scene.clone();
    let refused = command::apply_and_report(
        &mut flat,
        &flat_scene,
        &command::parse(
            &json!({"op": "create_entity", "kind": {"type": "shape", "shape": "Disc"}}),
        )
        .unwrap(),
    )
    .unwrap_err();
    assert!(
        refused.to_string().contains("não pertence a uma cena 2D"),
        "{refused}"
    );
    // In the world: a ray down the axis goes through the ring, and stops on the others.
    let mut world = PhysicsWorld::new();
    world
        .sync_scene(project.scene(&scene).unwrap(), false)
        .unwrap();
    let down = |x: f32| {
        world
            .ray(
                Vec3::new(x, 4., 0.),
                -Vec3::Y,
                10.,
                &QueryOptions::default(),
            )
            .unwrap()
            .map(|hit| hit.point.y)
    };
    assert_eq!(down(0.), None);
    let on_tube = down(0.375).unwrap();
    assert!((on_tube - 0.125).abs() < 1e-4, "{on_tube}");
    assert!(down(3.).unwrap().abs() < 1e-4);
    assert!((down(6.).unwrap() - 0.5).abs() < 1e-4);
    assert!((down(9.).unwrap() - 0.5).abs() < 1e-4);
    // Past the bevel the cube's top is lower than its flat face.
    let edge = world
        .ray(
            Vec3::new(9.47, 4., 0.),
            -Vec3::Y,
            10.,
            &QueryOptions::default(),
        )
        .unwrap()
        .unwrap();
    assert!(edge.point.y < 0.49, "{}", edge.point.y);
}
