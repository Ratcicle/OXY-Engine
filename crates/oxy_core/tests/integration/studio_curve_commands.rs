//! create_curve as agents give it to oxy_apply: the points on the plane of a ready view become
//! the piece the Estúdio's Desenhar curva makes of them (a Placa or a Torno), placed inside or
//! beside a parent where it was drawn, and every out-of-range value is refused naming the field.
use glam::{Mat4, Vec2, Vec3};
use oxy_core::{
    command,
    document::*,
    editing,
    geometry::curve::{self, Curve, Fill, Lathe, Line, Plate, Point, Shape, Side},
    script::ScriptSources,
    texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};

fn apply(project: &mut Project, commands: Json) -> Result<Json, String> {
    let scene = project.scenes[0].id.clone();
    let parsed = command::parse(&commands)?;
    command::apply_and_report_with_scripts(
        project,
        &mut TextureCache::default(),
        &scene,
        &parsed,
        &ScriptSources::default(),
    )
    .map_err(|error| error.to_string())
}

fn blank() -> Project {
    editing::blank_project("Curvas", SceneKind::ThreeD).unwrap()
}

fn entity<'a>(project: &'a Project, id: &str) -> &'a Entity {
    project.scenes[0].entity(id).unwrap()
}

/// The right half of a guitar body, top to bottom, its ends on the middle line.
const HALF: [[f32; 2]; 7] = [
    [0., 0.25],
    [0.08, 0.22],
    [0.15, 0.12],
    [0.10, 0.0],
    [0.19, -0.12],
    [0.14, -0.22],
    [0., -0.26],
];

fn points(points: &[[f32; 2]]) -> Vec<Point> {
    points
        .iter()
        .map(|at| Point {
            at: Vec2::from(*at),
            corner: false,
        })
        .collect()
}

/// The world positions of the vertices of `id`.
fn world_vertices(project: &Project, id: &str) -> Vec<Vec3> {
    let scene = &project.scenes[0];
    let world = scene.world_matrix(id).unwrap();
    entity(project, id)
        .mesh
        .as_ref()
        .unwrap()
        .data()
        .vertices
        .iter()
        .map(|v| world.transform_point3(Vec3::from(v.position)))
        .collect()
}

/// `a` and `b` are the same mesh; a difference is told by its first component, not whole.
fn same_mesh(a: &oxy_core::geometry::MeshData, b: &oxy_core::geometry::MeshData) {
    assert_eq!(a.vertices.len(), b.vertices.len(), "vertices");
    for (x, y) in a.vertices.iter().zip(&b.vertices) {
        assert_eq!(x, y);
    }
    assert_eq!(a.faces.len(), b.faces.len(), "faces");
    for (x, y) in a.faces.iter().zip(&b.faces) {
        assert_eq!(x, y);
    }
    assert_eq!(a.edges, b.edges);
    assert_eq!((a.next_id, a.shading), (b.next_id, b.shading));
}

/// A side in millimetres is told in thousandths, and never as zero.
#[test]
fn the_note_of_a_small_piece_tells_its_millimetres() {
    for (width, height, thickness, size) in [
        (0.022, 0.007, 0.003, "0,022 × 0,007 × 0,003 m"),
        (0.4, 0.2, 0.003, "0,40 × 0,20 × 0,003 m"),
        (0.4, 0.2, 0.0002, "0,40 × 0,20 × menos de 0,001 m"),
        (0.4, 0.2, 0.05, "0,40 × 0,20 × 0,05 m"),
    ] {
        let corner = |x: f64, y: f64| json!({"at": [x, y], "corner": true});
        let report = apply(
            &mut blank(),
            json!([{"op": "create_curve", "plane": {"view": "front"}, "closed": true,
                    "points": [corner(0., 0.), corner(width, 0.), corner(width, height),
                               corner(0., height)],
                    "shape": {"type": "plate", "thickness": thickness}}]),
        )
        .unwrap();
        let note = report["notes"]["0"][0].as_str().unwrap();
        assert!(
            note.starts_with(&format!("Placa com 6 faces, {size}")),
            "{note}"
        );
    }
}

#[test]
fn a_mirrored_plate_is_the_core_build_of_the_whole_outline_with_its_pivot_on_the_middle_line() {
    let mut project = blank();
    let report = apply(
        &mut project,
        json!([{"op": "create_curve", "plane": {"view": "front"}, "points": HALF,
                "mirror": "vertical", "shape": {"type": "plate"}}]),
    )
    .unwrap();
    let id = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let piece = entity(&project, &id);
    assert_eq!(piece.name, "Placa");
    assert_eq!(piece.parent, None);
    assert!(piece.primitive.is_none() && piece.dimensions == [1.; 3]);
    // The core, by hand: the half mirrored, a fifth of the narrower side thick (0,38 × 0,51 m:
    // 0,076 m), pivot on the middle line halfway up the outline.
    let built_curve = Curve {
        points: points(&HALF),
        closed: false,
        segments: 3,
        mirror: Some(Line::Vertical),
    };
    let shape = Shape::Plate(Plate {
        thickness: 0.076,
        side: Side::Center,
        smooth_walls: true,
        fill: Fill::Single,
    });
    let outline = curve::build(&built_curve, &shape, Mat4::IDENTITY)
        .unwrap()
        .outline;
    let (min, max) = outline
        .iter()
        .fold((outline[0], outline[0]), |(a, b), p| (a.min(*p), b.max(*p)));
    let anchor = Vec2::new(0., (min.y + max.y) * 0.5);
    let expected = curve::build(
        &built_curve,
        &shape,
        Mat4::from_translation(-anchor.extend(0.)),
    )
    .unwrap();
    assert_eq!(piece.transform.position, anchor.extend(0.).to_array());
    assert_eq!(
        piece.mesh.as_ref().unwrap().data(),
        expected.mesh.data(),
        "the very mesh the core builds"
    );
    // The answer says what was made.
    let notes = report["notes"]["0"][0].as_str().unwrap();
    assert!(
        notes.starts_with("Placa com 38 faces, 0,38 × 0,51 × 0,08 m"),
        "{notes}"
    );
}

#[test]
fn a_lathe_on_any_view_and_axis_is_what_the_core_turns_with_its_caps_by_where_the_ends_are() {
    // A cup's profile drawn top to bottom on the top view, around a horizontal axis 0,5 m up
    // the plane, its plane through (1, 2, 3): the lower end (the left one) capped.
    let profile = json!([[0.9, 0.8], {"at": [0.4, 0.9], "corner": true}, [0.1, 0.7]]);
    let mut project = blank();
    let report = apply(
        &mut project,
        json!([{"op": "create_curve", "name": "Copo", "plane": {"view": "top", "origin": [1, 2, 3]},
                "points": profile, "segments": 4,
                "shape": {"type": "lathe", "axis": "horizontal", "axis_offset": 0.5,
                          "sides": 12, "cap_low": true, "smooth": false}}]),
    )
    .unwrap();
    let id = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let piece = entity(&project, &id);
    assert_eq!(piece.name, "Copo");
    let core_curve = Curve {
        points: vec![
            Point {
                at: Vec2::new(0.9, 0.8) - Vec2::new(0., 0.5),
                corner: false,
            },
            Point {
                at: Vec2::new(0.4, 0.9) - Vec2::new(0., 0.5),
                corner: true,
            },
            Point {
                at: Vec2::new(0.1, 0.7) - Vec2::new(0., 0.5),
                corner: false,
            },
        ],
        closed: false,
        segments: 4,
        mirror: None,
    };
    // Along a horizontal axis "low" is the left end: the last point here.
    let shape = Shape::Lathe(Lathe {
        axis: Line::Horizontal,
        sides: 12,
        cap_first: false,
        cap_last: true,
        smooth: false,
    });
    // By hand: the top view's plane runs along x and toward −z, facing +y; the axis is 0,5 m
    // up it, and the pivot is on the axis at the left end of the turned samples.
    let samples = curve::lathe_samples(&core_curve, Line::Horizontal).unwrap();
    let left = samples.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
    let world = Mat4::from_cols(
        Vec3::X.extend(0.),
        Vec3::NEG_Z.extend(0.),
        Vec3::Y.extend(0.),
        Vec3::new(1., 2., 3.).extend(1.),
    ) * Mat4::from_translation(Vec3::new(0., 0.5, 0.));
    let position = world.transform_point3(Vec3::new(left, 0., 0.));
    assert!(
        position.distance(Vec3::new(1. + left, 2., 2.5)) < 1e-6,
        "{position}"
    );
    let expected = curve::build(
        &core_curve,
        &shape,
        Mat4::from_translation(-position) * world,
    )
    .unwrap();
    assert_eq!(piece.transform.position, position.to_array());
    same_mesh(piece.mesh.as_ref().unwrap().data(), expected.mesh.data());
    // The cap asked for the lower end is on the last point's end, not the first's.
    let mut uncapped = shape;
    if let Shape::Lathe(lathe) = &mut uncapped {
        lathe.cap_last = false;
    }
    let open = curve::build(&core_curve, &uncapped, Mat4::IDENTITY).unwrap();
    assert_eq!(
        expected.mesh.data().faces.len(),
        open.mesh.data().faces.len() + 1
    );
}

#[test]
fn inside_or_beside_a_turned_parent_the_piece_lies_where_it_was_drawn() {
    let mut project = blank();
    let report = apply(
        &mut project,
        json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Mesa",
             "position": [1, 2, 3]},
            {"op": "set_transform", "entity": "$0", "scale": [2, 2, 2]},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Violão", "parent": "$0",
             "position": [0.5, 0, 0]},
            {"op": "set_transform", "entity": "$2", "rotation": [0, 0.3, 0]},
        ]),
    )
    .unwrap();
    let group = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let open = report["created"]["2"][0]["id"].as_str().unwrap().to_owned();
    for model in ["modelo-mesa", "modelo-violao"] {
        project.assets.push(Asset {
            id: model.into(),
            name: model.into(),
            path: format!("{model}.oxymodel"),
            kind: AssetKind::Model,
            model: Some(Vec::new()),
        });
    }
    project.scenes[0].entity_mut(&group).unwrap().model_source = Some("modelo-mesa".into());
    let curve = |loose: bool| {
        json!({"op": "create_curve", "parent": "Violão", "loose": loose,
               "plane": {"view": "front", "origin": [0.2, 0.1, 0]}, "points": HALF,
               "mirror": "vertical", "shape": {"type": "plate", "thickness": 0.05}})
    };
    let mut root = project.clone();
    let at_root = apply(
        &mut root,
        json!([{"op": "create_curve", "plane": {"view": "front", "origin": [0.2, 0.1, 0]},
                "points": HALF, "mirror": "vertical",
                "shape": {"type": "plate", "thickness": 0.05}}]),
    )
    .unwrap();
    let reference = world_vertices(&root, at_root["created"]["0"][0]["id"].as_str().unwrap());
    for loose in [false, true] {
        let mut drawn = project.clone();
        let report = apply(&mut drawn, json!([curve(loose)])).unwrap();
        let id = report["created"]["0"][0]["id"].as_str().unwrap();
        let piece = entity(&drawn, id);
        let expected = if loose { &group } else { &open };
        assert_eq!(piece.parent.as_ref(), Some(expected), "loose {loose}");
        // Inside the group, beside the open piece or in it: of the group's model either way
        // (the open piece takes none of its own here).
        let source = entity(&drawn, expected).model_source.clone();
        assert_eq!(piece.model_source, source, "loose {loose}");
        let world = world_vertices(&drawn, id);
        assert_eq!(world.len(), reference.len());
        for (a, b) in world.iter().zip(&reference) {
            assert!(
                a.distance(*b) < 1e-4,
                "{a} drawn, {b} at the root, loose {loose}"
            );
        }
    }
    // A piece of a model inside it belongs to that model.
    let mut modeled = project.clone();
    modeled.scenes[0].entity_mut(&open).unwrap().model_source = Some("modelo-violao".into());
    let report = apply(&mut modeled, json!([curve(false)])).unwrap();
    let id = report["created"]["0"][0]["id"].as_str().unwrap();
    assert_eq!(
        entity(&modeled, id).model_source.as_deref(),
        Some("modelo-violao")
    );
}

#[test]
fn under_a_turned_parent_the_plane_may_be_the_parents_and_the_worlds_is_told() {
    // The pistol's frame: a plate drawn on front inside a group turned 19,4° about y. On the
    // world's plane it lay tilted in the group, with no rotation of its own to take away, and a
    // select by the normal [0, 0, 1] took no face; on the group's plane it lies along its axes.
    let mut project = blank();
    let report = apply(
        &mut project,
        json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Pistola",
             "position": [-1.2, 1, 1.5]},
            {"op": "set_transform", "entity": "$0", "rotation": [0, 19.4, 0]},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Reto", "parent": "$0"},
            {"op": "set_transform", "entity": "$2", "rotation": [0, -19.4, 0],
             "scale": [2, 2, 2]},
        ]),
    )
    .unwrap();
    let group = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let outline = [
        [-0.004, 0.098],
        [0.188, 0.098],
        [0.188, 0.083],
        [0.053, 0.008],
        [0.003, 0.008],
    ]
    .map(|at| json!({"at": at, "corner": true}));
    let curve = |parent: &str, space: Option<&str>| {
        let mut plane = json!({"view": "front", "origin": [0.01, 0.02, 0.003]});
        if let Some(space) = space {
            plane["space"] = json!(space);
        }
        json!({"op": "create_curve", "parent": parent, "name": "Armação", "plane": plane,
               "points": outline, "closed": true,
               "shape": {"type": "plate", "thickness": 0.028, "side": "center"}})
    };
    let cap_faces = |project: &Project, id: &str| {
        let piece = entity(project, id);
        let mesh = oxy_core::studio::mesh::source(piece).unwrap();
        let world = project.scenes[0].world_matrix(id).unwrap();
        oxy_core::studio::select::Spec::parse(
            &json!({"mode": "face", "where": {"normal": [0, 0, 1], "within": 1}}),
        )
        .unwrap()
        .resolve(
            &mesh,
            &oxy_core::studio::select::Context::new(&piece.name, world),
        )
        .map(|selection| selection.ids.len())
    };
    // The world's plane: tilted inside the group, and told so.
    let mut world = project.clone();
    let report = apply(&mut world, json!([curve("Pistola", None)])).unwrap();
    let tilted = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let told = report["notes"]["0"][1].as_str().unwrap();
    assert!(
        told.starts_with("Pistola está girado, e o plano foi o da cena")
            && told.contains("plane.space: \"parent\""),
        "{told}"
    );
    assert!(cap_faces(&world, &tilted).is_err());
    // The group's plane: the caps face the group's z, the piece has no rotation of its own, and
    // the world sees the plate drawn at the root carried by the group.
    let mut parent = project.clone();
    let report = apply(&mut parent, json!([curve("Pistola", Some("parent"))])).unwrap();
    assert_eq!(
        report["notes"]["0"].as_array().unwrap().len(),
        1,
        "{report}"
    );
    let along = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(entity(&parent, &along).transform.rotation, [0.; 3]);
    assert_eq!(cap_faces(&parent, &along), Ok(1));
    for v in &entity(&parent, &along)
        .mesh
        .as_ref()
        .unwrap()
        .data()
        .vertices
    {
        assert!(
            (v.position[2].abs() - 0.014).abs() < 1e-5,
            "{:?}",
            v.position
        );
    }
    let mut root = project.clone();
    let mut command = curve("Pistola", None);
    command.as_object_mut().unwrap().remove("parent");
    let report = apply(&mut root, json!([command])).unwrap();
    let reference = world_vertices(&root, report["created"]["0"][0]["id"].as_str().unwrap());
    let carry = project.scenes[0].world_matrix(&group).unwrap();
    for (a, b) in world_vertices(&parent, &along).iter().zip(&reference) {
        let b = carry.transform_point3(*b);
        assert!(a.distance(b) < 1e-5, "{a} drawn, {b} carried");
    }
    // A parent turned back in the world, though scaled, needs no word; its plane takes the
    // scale: twice the metres.
    let mut straight = project.clone();
    let report = apply(&mut straight, json!([curve("Reto", None)])).unwrap();
    assert_eq!(
        report["notes"]["0"].as_array().unwrap().len(),
        1,
        "{report}"
    );
    let mut scaled = project.clone();
    let report = apply(&mut scaled, json!([curve("Reto", Some("parent"))])).unwrap();
    let id = report["created"]["0"][0]["id"].as_str().unwrap();
    let xs: Vec<f32> = world_vertices(&scaled, id).iter().map(|v| v.x).collect();
    let width =
        xs.iter().copied().fold(f32::MIN, f32::max) - xs.iter().copied().fold(f32::MAX, f32::min);
    assert!((width - 2. * 0.192).abs() < 1e-4, "{width}");
    // At the root the parent's plane is the world's.
    let mut alone = project.clone();
    let mut command = curve("Pistola", Some("parent"));
    command.as_object_mut().unwrap().remove("parent");
    let report = apply(&mut alone, json!([command])).unwrap();
    let id = report["created"]["0"][0]["id"].as_str().unwrap();
    for (a, b) in world_vertices(&alone, id).iter().zip(&reference) {
        assert!(a.distance(*b) < 1e-6);
    }
    // A parent only mirrored, on whichever axes, is not turned: glam reads a mirror on y or z
    // as a half turn, and one on x as none. Mirrored and turned, it is.
    for (scale, rotation, turned) in [
        ([-1., 1., 1.], [0., 0., 0.], false),
        ([1., -1., 1.], [0., 0., 0.], false),
        ([1., 1., -2.], [0., 0., 0.], false),
        ([-1., -1., -1.], [0., 0., 0.], false),
        ([1., -1., 1.], [0., 30., 0.], true),
        ([1., 1., 1.], [0., 0., 180.], true),
    ] {
        let mut mirrored = blank();
        let report = apply(
            &mut mirrored,
            json!([
                {"op": "create_entity", "kind": {"type": "group"}, "name": "Espelho"},
                {"op": "set_transform", "entity": "$0", "rotation": rotation, "scale": scale},
            ]),
        )
        .unwrap();
        assert!(report["created"]["0"][0]["id"].is_string());
        let report = apply(&mut mirrored, json!([curve("Espelho", None)])).unwrap();
        let notes = report["notes"]["0"].as_array().unwrap();
        assert_eq!(
            notes.len() == 2,
            turned,
            "scale {scale:?}, rotation {rotation:?}: {report}"
        );
        if turned {
            assert!(
                notes[1]
                    .as_str()
                    .unwrap()
                    .starts_with("Espelho está girado")
            );
        }
    }
}

#[test]
fn corners_and_rings_reach_the_plate_and_a_later_command_edits_the_new_piece() {
    let square = json!([
        {"at": [0, 0], "corner": true},
        {"at": [1, 0], "corner": true},
        {"at": [1, 1], "corner": true},
        {"at": [0, 1], "corner": true},
    ]);
    let mut project = blank();
    let report = apply(
        &mut project,
        json!([
            {"op": "create_curve", "plane": {"view": "right"}, "points": square, "closed": true,
             "shape": {"type": "plate", "thickness": 0.2, "side": "back", "rings": 2,
                       "smooth_walls": false}},
            {"op": "mesh_edit", "entity": "$0", "edit": {"type": "set_shading", "shading": "flat"}},
            {"op": "rename_entity", "entity": "$0", "name": "Tampa"},
        ]),
    )
    .unwrap();
    let id = report["created"]["0"][0]["id"].as_str().unwrap();
    let piece = entity(&project, id);
    assert_eq!(piece.name, "Tampa");
    let core_curve = Curve {
        points: [[0., 0.], [1., 0.], [1., 1.], [0., 1.]]
            .map(|at| Point {
                at: Vec2::from(at),
                corner: true,
            })
            .to_vec(),
        closed: true,
        segments: 3,
        mirror: None,
    };
    let shape = Shape::Plate(Plate {
        thickness: 0.2,
        side: Side::Back,
        smooth_walls: false,
        fill: Fill::Rings { count: 2 },
    });
    let built = curve::build(&core_curve, &shape, Mat4::IDENTITY).unwrap();
    // Four corners: four straight spans, one sample each.
    assert_eq!(built.outline.len(), 4);
    assert_eq!(
        piece.mesh.as_ref().unwrap().data().faces.len(),
        built.mesh.data().faces.len()
    );
    // The right view's plane runs along −z and up: the pivot is the square's middle there.
    assert_eq!(piece.transform.position, [0., 0.5, -0.5]);
}

#[test]
fn every_value_out_of_range_is_refused_naming_the_field_and_nothing_changes() {
    let mut project = blank();
    let report = apply(
        &mut project,
        json!([{"op": "create_entity", "kind": {"type": "group"}, "name": "Plano"}]),
    )
    .unwrap();
    let flat = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    project.scenes[0].entity_mut(&flat).unwrap().transform.scale = [0.001; 3];
    let before = project.clone();
    let many: Vec<[f32; 2]> = (0..257).map(|i| [i as f32, (i % 2) as f32]).collect();
    let triangle = json!([[0, 0], [1, 0], [0, 1]]);
    let plate = json!({"type": "plate"});
    let cases = [
        (json!({"points": triangle, "shape": plate}), "closed: true"),
        (
            json!({"points": triangle, "closed": true, "segments": 0, "shape": plate}),
            "segments vai de 1 a 16",
        ),
        (
            json!({"points": triangle, "closed": true,
                   "shape": {"type": "plate", "thickness": 101}}),
            "thickness vai de 0 a 100 m",
        ),
        (
            json!({"points": triangle, "closed": true, "shape": {"type": "plate", "rings": 9}}),
            "rings vai de 1 a 8",
        ),
        (
            json!({"points": triangle, "mirror": "vertical", "shape": {"type": "lathe"}}),
            "mirror vale só para a placa",
        ),
        (
            json!({"points": [[0.1, 0], [0.2, 1]], "shape": {"type": "lathe", "sides": 2}}),
            "sides vai de 3 a 64",
        ),
        (
            json!({"points": [[0.1, 0], [0.2, 1]],
                   "shape": {"type": "lathe", "axis_offset": 2000}}),
            "axis_offset vai de -1000 a 1000 m",
        ),
        (
            json!({"points": triangle, "closed": true, "loose": true, "shape": plate}),
            "diga o parent",
        ),
        (
            json!({"points": triangle, "closed": true, "parent": "Plano", "shape": plate}),
            "Plano tem escala zero; use loose: true",
        ),
        (
            json!({"points": [[0, 0], [1, 0], [1, 0], [0, 1]], "closed": true, "shape": plate}),
            "Dois pontos seguidos estão no mesmo lugar",
        ),
        (
            json!({"points": [[0.05, 0.2], [0.1, 0.1], [0.1, -0.1], [0, -0.2]],
                   "mirror": "vertical", "shape": plate}),
            "Na metade espelhada",
        ),
        (
            json!({"points": [[-1, 0], [1, 0], [1, 1], [-1, 1]], "closed": true,
                   "shape": {"type": "lathe"}}),
            "mande só o perfil de um lado",
        ),
        (
            json!({"points": many, "closed": true, "shape": plate}),
            "o máximo é 256",
        ),
        (json!({"points": [[0, 0, 0]], "shape": plate}), "[x, y]"),
        (
            json!({"points": triangle, "closed": true,
                   "plane": {"view": "diagonal"}, "shape": plate}),
            "diagonal",
        ),
    ];
    for (fields, expected) in cases {
        let mut command = json!({"op": "create_curve", "plane": {"view": "front"}});
        for (key, value) in fields.as_object().unwrap() {
            command[key] = value.clone();
        }
        let error = apply(
            &mut project,
            json!([{"op": "create_entity", "kind": {"type": "group"}}, command]),
        )
        .unwrap_err();
        assert!(error.contains(expected), "{expected}: {error}");
        assert_eq!(project, before, "{expected}");
    }
    // Only in 3D scenes, as the Estúdio draws.
    let mut flat_project = editing::blank_project("Plano", SceneKind::TwoD).unwrap();
    let error = apply(
        &mut flat_project,
        json!([{"op": "create_curve", "plane": {"view": "front"}, "points": triangle,
                "closed": true, "shape": plate}]),
    )
    .unwrap_err();
    assert!(error.contains("só nas cenas 3D"), "{error}");
}

#[test]
fn a_flat_destination_is_refused_pointing_only_to_a_destination_that_works() {
    // Mesa flattens everything under it: Violão, at scale 1, is flat in the world too, so
    // neither inside nor beside it can measure the new piece.
    let mut project = blank();
    let report = apply(
        &mut project,
        json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Mesa"},
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Violão", "parent": "$0"},
        ]),
    )
    .unwrap();
    let group = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    let open = report["created"]["1"][0]["id"].as_str().unwrap().to_owned();
    project.scenes[0]
        .entity_mut(&group)
        .unwrap()
        .transform
        .scale = [0.; 3];
    let curve = |loose: bool| {
        json!([{"op": "create_curve", "parent": "Violão", "loose": loose,
                "plane": {"view": "front"}, "points": [[0, 0], [1, 0], [0, 1]],
                "closed": true, "shape": {"type": "plate"}}])
    };
    let before = project.clone();
    for loose in [false, true] {
        let error = apply(&mut project, curve(loose)).unwrap_err();
        assert!(
            error.contains("Violão e o objeto em que ele está têm escala zero"),
            "loose {loose}: {error}"
        );
        assert!(
            error.contains("outro parent ou sem parent"),
            "loose {loose}: {error}"
        );
        // Neither mode is offered: it fails the same way.
        assert!(
            !error.contains("loose: true") && !error.contains("sem loose"),
            "loose {loose}: {error}"
        );
        assert_eq!(project, before, "loose {loose}");
    }
    // A tiny group holding a huge piece: Violão has an inverse, its parent has none. Asked
    // loose, the refusal points inside it; asked inside, it would just work.
    project.scenes[0]
        .entity_mut(&group)
        .unwrap()
        .transform
        .scale = [0.001; 3];
    project.scenes[0].entity_mut(&open).unwrap().transform.scale = [1000.; 3];
    let before = project.clone();
    let error = apply(&mut project, curve(true)).unwrap_err();
    assert!(
        error.contains("O objeto em que Violão está tem escala zero")
            && error.contains("sem loose")
            && error.contains("outro parent"),
        "{error}"
    );
    assert_eq!(project, before);
    apply(&mut project, curve(false)).unwrap();
    // A flat piece at the root of the scene: beside it works, and the refusal says so.
    let mut project = blank();
    let report = apply(
        &mut project,
        json!([{"op": "create_entity", "kind": {"type": "group"}, "name": "Plano"}]),
    )
    .unwrap();
    let flat = report["created"]["0"][0]["id"].as_str().unwrap();
    project.scenes[0].entity_mut(flat).unwrap().transform.scale = [0.; 3];
    let error = apply(
        &mut project,
        json!([{"op": "create_curve", "parent": "Plano", "plane": {"view": "front"},
                "points": [[0, 0], [1, 0], [0, 1]], "closed": true,
                "shape": {"type": "plate"}}]),
    )
    .unwrap_err();
    assert!(
        error.contains("Plano tem escala zero; use loose: true ou outro parent"),
        "{error}"
    );
}

#[test]
fn create_curve_needs_no_pixels_and_round_trips_as_json() {
    let command = json!({"op": "create_curve", "parent": "a", "loose": true, "name": "N",
                         "plane": {"view": "bottom", "origin": [1, 2, 3], "space": "parent"},
                         "points": [[0, 1], {"at": [2, 3], "corner": true}], "closed": true,
                         "segments": 5, "mirror": "horizontal",
                         "shape": {"type": "plate", "thickness": 0.5, "side": "front",
                                   "smooth_walls": false, "rings": 3}});
    let parsed = command::parse(&json!([command])).unwrap();
    assert!(!command::needs_images(&parsed));
    assert_eq!(parsed[0].label(), "Desenhar curva");
    let again = command::parse(&json!([serde_json::to_value(&parsed[0]).unwrap()])).unwrap();
    assert_eq!(again, parsed);
    // Planned without the project's images, as setup in oxy_simulate does.
    let mut project = blank();
    let scene = project.scenes[0].id.clone();
    let commands = command::parse(&json!([
        {"op": "create_curve", "plane": {"view": "front"}, "points": [[0, 0], [1, 0], [0, 1]],
         "closed": true, "shape": {"type": "plate"}}
    ]))
    .unwrap();
    let applied = command::apply(&mut project, &scene, &commands).unwrap();
    assert_eq!(applied[0].created.len(), 1);
}
