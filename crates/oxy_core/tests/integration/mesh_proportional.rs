//! Proportional editing: the selection moves whole and the vertices around it by their share.
//! `proportional_cost_table` prints how long the field, the weights and the transform take on
//! dense pieces. Run it by hand (it asserts nothing about speed), in the editor's profile:
//!
//!     ./scripts/cargo.ps1 test -p oxy_core --test integration mesh_proportional:: '--' --ignored --nocapture
use glam::{EulerRot, Mat4, Quat, Vec3};
use oxy_core::{
    document::Primitive,
    geometry::{
        join::{Part, UvPlace},
        primitives::Parameters,
        proportional::{self, Falloff, Field, Motion, Reach, Weights},
        selection::{Mode, Selection},
        *,
    },
};
use std::time::Instant;

const NOTHING: &str = "Selecione componentes para transformar.";
const RADIUS: &str = "O raio vai de 0,01 m a 100 m.";
const STALE: &str = "A malha mudou depois do cálculo do raio; refaça o gesto.";
const POSITIVE: &str =
    "Com a edição proporcional, a escala precisa ser maior que zero em X, Y e Z.";

fn select(mode: Mode, ids: Vec<ComponentId>) -> Selection {
    Selection {
        mode,
        ids,
        through: false,
    }
}
/// A plane on XZ facing up, from -0.5 to 0.5, cut `divisions` times each way.
fn plane(divisions: u32) -> EditableMesh {
    let parameters = Parameters {
        plane_divisions: [divisions, divisions],
        ..Parameters::default()
    };
    primitives::generate(Primitive::Plane, 8, parameters).unwrap()
}
/// Vertices at `points`, the faces through them (by index) and loose edges.
fn build(points: &[Vec3], faces: &[&[usize]], edges: &[[usize; 2]]) -> EditableMesh {
    let mut data = MeshData::default();
    let ids: Vec<_> = points
        .iter()
        .map(|p| data.add_vertex(*p).unwrap())
        .collect();
    for face in faces {
        let corners = face
            .iter()
            .map(|&i| Corner {
                vertex: ids[i],
                uv: [points[i].x, points[i].y],
                normal: None,
            })
            .collect();
        data.add_face(corners).unwrap();
    }
    for &[a, b] in edges {
        let id = data.allocate_id().unwrap();
        data.edges.push(Edge {
            id,
            vertices: [ids[a], ids[b]],
        });
    }
    data.complete_edges().unwrap();
    EditableMesh::new(data).unwrap()
}
/// The vertex nearest `p`.
fn vertex_at(mesh: &EditableMesh, p: Vec3) -> ComponentId {
    mesh.data()
        .vertices
        .iter()
        .min_by(|a, b| {
            let a = Vec3::from(a.position).distance(p);
            let b = Vec3::from(b.position).distance(p);
            a.total_cmp(&b)
        })
        .unwrap()
        .id
}
fn reach(radius: f32, connected: bool) -> Reach {
    Reach {
        radius,
        falloff: Falloff::Smooth,
        connected,
    }
}
fn weigh(
    mesh: &EditableMesh,
    world: Mat4,
    selection: &Selection,
    reach: Reach,
    view: Option<Vec3>,
) -> Weights {
    proportional::weights(mesh, &Field::new(mesh, world), selection, reach, view).unwrap()
}
fn weight_of(weights: &Weights, id: ComponentId) -> Option<f32> {
    weights.iter().find(|&(v, _)| v == id).map(|(_, w)| w)
}
fn moved(
    mesh: &EditableMesh,
    selection: &Selection,
    reach: Reach,
    view: Option<Vec3>,
    motion: Motion,
) -> EditableMesh {
    let weights = weigh(mesh, Mat4::IDENTITY, selection, reach, view);
    proportional::transform(mesh, &weights, motion, Mat4::IDENTITY).unwrap()
}
fn position(mesh: &EditableMesh, id: ComponentId) -> Vec3 {
    mesh.position(id).unwrap()
}
fn close(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < 1e-5
}
/// The radius at which a vertex `d` away enters with the smooth falloff: its weight reaches the
/// floor only at t ≈ 0.994216.
fn smooth_entry(d: f32) -> f32 {
    d / 0.994_216
}
/// Within a ten-thousandth, relative.
fn assert_near(value: f32, expected: f32) {
    assert!((value / expected - 1.).abs() < 1e-4, "{value} {expected}");
}
fn bits(mesh: &EditableMesh) -> Vec<[u32; 3]> {
    mesh.data()
        .vertices
        .iter()
        .map(|v| v.position.map(f32::to_bits))
        .collect()
}

/// A concave outline facing +Z, shaped like a guitar body: two lobes and a waist where its two
/// sides come 0.2 apart, while along the outline they are 3.4 apart.
const WAIST: [[f32; 2]; 10] = [
    [-0.5, -1.],
    [0.5, -1.],
    [0.5, -0.3],
    [0.1, 0.],
    [0.5, 0.3],
    [0.5, 1.],
    [-0.5, 1.],
    [-0.5, 0.3],
    [-0.1, 0.],
    [-0.5, -0.3],
];
fn waist() -> EditableMesh {
    let points: Vec<_> = WAIST.iter().map(|p| Vec3::new(p[0], p[1], 0.)).collect();
    let face: Vec<usize> = (0..points.len()).collect();
    build(&points, &[&face], &[])
}
/// The waist outline thickened 0.05 backwards: the copy at z = -0.05 and a wall around.
fn thick_waist() -> EditableMesh {
    solidify::apply(&waist(), &select(Mode::Object, vec![]), 0.05)
        .unwrap()
        .mesh
}
/// A vertex at the origin and one 0.5 along X, joined by an edge.
fn pair_of_points() -> (EditableMesh, ComponentId, ComponentId) {
    let mesh = build(&[Vec3::ZERO, Vec3::new(0.5, 0., 0.)], &[], &[[0, 1]]);
    let seed = vertex_at(&mesh, Vec3::ZERO);
    let other = vertex_at(&mesh, Vec3::new(0.5, 0., 0.));
    (mesh, seed, other)
}

#[test]
fn falloff_shapes_are_one_at_the_selection_and_zero_at_the_edge() {
    for (falloff, half) in [
        (Falloff::Smooth, 0.5),
        (Falloff::Round, 0.875),
        (Falloff::Sharp, 0.25),
    ] {
        assert_eq!(falloff.weight(0.), 1., "{falloff:?}");
        assert_eq!(falloff.weight(1.), 0., "{falloff:?}");
        assert!((falloff.weight(0.5) - half).abs() < 1e-6, "{falloff:?}");
        assert_eq!(falloff.weight(-1.), 1., "{falloff:?}");
        assert_eq!(falloff.weight(2.), 0., "{falloff:?}");
        let samples: Vec<_> = (0..=100).map(|i| falloff.weight(i as f32 / 100.)).collect();
        assert!(samples.windows(2).all(|w| w[1] <= w[0]), "{falloff:?}");
    }
    assert_eq!(Falloff::default(), Falloff::Smooth);
    assert_eq!(Falloff::ALL.len(), 3);
    assert_eq!(std::mem::size_of::<Falloff>(), 1);
}

/// The editor's matrix today (app/modeling.rs, the Transform branch of update_mesh_preview), and
/// the same gesture as a proportional motion.
fn editor_gesture(
    tool: u8,
    values: Vec3,
    center: Vec3,
    world: Mat4,
    global: bool,
) -> (Mat4, Motion, Mat4) {
    let center = if global {
        world.transform_point3(center)
    } else {
        center
    };
    let (delta, motion) = match tool {
        0 => (Mat4::from_translation(values), Motion::Move(values)),
        1 => (
            Mat4::from_translation(center)
                * Mat4::from_quat(Quat::from_euler(
                    EulerRot::XYZ,
                    values[0].to_radians(),
                    values[1].to_radians(),
                    values[2].to_radians(),
                ))
                * Mat4::from_translation(-center),
            Motion::Rotate {
                center,
                degrees: values,
            },
        ),
        _ => (
            Mat4::from_translation(center)
                * Mat4::from_scale(values)
                * Mat4::from_translation(-center),
            Motion::Scale {
                center,
                factor: values,
            },
        ),
    };
    let delta = if global {
        world.inverse() * delta * world
    } else {
        delta
    };
    (delta, motion, if global { world } else { Mat4::IDENTITY })
}

#[test]
fn nothing_in_reach_matches_plain_transform_bit_for_bit() {
    let mesh = plane(8);
    let face = mesh
        .data()
        .faces
        .iter()
        .find(|f| {
            f.corners
                .iter()
                .any(|c| position(&mesh, c.vertex) == Vec3::ZERO)
        })
        .unwrap()
        .id;
    let selection = select(Mode::Face, vec![face]);
    let center = selection
        .vertices(&mesh)
        .iter()
        .map(|&v| position(&mesh, v))
        .sum::<Vec3>()
        / 4.;
    let world = Mat4::from_scale_rotation_translation(
        Vec3::new(0.7, 1.3, 2.1),
        Quat::from_euler(EulerRot::XYZ, 0.3, -0.8, 0.5),
        Vec3::new(1.5, -2., 0.25),
    );
    let gestures = [
        (0, Vec3::new(0.3, -0.2, 0.1)),
        (1, Vec3::new(30., -45., 10.)),
        (1, Vec3::new(0., 270., 0.)),
        (2, Vec3::splat(0.1)),
        (2, Vec3::splat(0.3)),
        (2, Vec3::splat(3.7)),
        (2, Vec3::new(0.1, 0.3, 3.7)),
    ];
    for global in [false, true] {
        for (tool, values) in gestures {
            let (delta, motion, space) = editor_gesture(tool, values, center, world, global);
            let plain = edit::transform(&mesh, &selection, delta).unwrap();
            let label = format!("{motion:?} global {global}");
            // Nothing in reach: the whole result is the plain one.
            let none = weigh(&mesh, world, &selection, reach(0.01, true), None);
            assert_eq!(none.affected(), 0, "{label}");
            let out = proportional::transform(&mesh, &none, motion, space).unwrap();
            assert_eq!(bits(&out), bits(&plain), "{label}");
            assert_eq!(out.data(), plain.data(), "{label}");
            // The whole motion is the editor's matrix, bit for bit.
            let whole = if global {
                world.inverse() * motion.at(1.) * world
            } else {
                motion.at(1.)
            };
            assert_eq!(
                whole.to_cols_array().map(f32::to_bits),
                delta.to_cols_array().map(f32::to_bits),
                "{label}"
            );
            // Neighbours in reach: the selection itself still moves bit for bit. A large
            // scale may make the neighbours cross, which is refused; a move never does here.
            let some = weigh(&mesh, world, &selection, reach(0.5, true), None);
            assert!(some.affected() > 0, "{label}");
            let out = match proportional::transform(&mesh, &some, motion, space) {
                Ok(out) => out,
                Err(error) => {
                    assert!(tool != 0, "{label}: {error}");
                    continue;
                }
            };
            for v in selection.vertices(&mesh) {
                assert_eq!(
                    position(&out, v).to_array().map(f32::to_bits),
                    position(&plain, v).to_array().map(f32::to_bits),
                    "{label}"
                );
            }
        }
    }
}

#[test]
fn grid_move_pulls_neighbours_by_their_straight_line_weight() {
    let mesh = plane(8);
    let seed = vertex_at(&mesh, Vec3::ZERO);
    let selection = select(Mode::Vertex, vec![seed]);
    for connected in [true, false] {
        let out = moved(
            &mesh,
            &selection,
            reach(0.5, connected),
            None,
            Motion::Move(Vec3::Y),
        );
        assert_eq!(position(&out, seed), Vec3::Y);
        for v in &mesh.data().vertices {
            if v.id == seed {
                continue;
            }
            let p = Vec3::from(v.position);
            let d = p.length();
            let mut expected = Falloff::Smooth.weight(d / 0.5);
            if d >= 0.5 || expected < proportional::WEIGHT_FLOOR {
                expected = 0.;
            }
            let got = position(&out, v.id);
            assert!((got.y - expected).abs() < 1e-6, "{p} {got}");
            assert_eq!([got.x, got.z], [p.x, p.z]);
        }
        // the diagonal neighbour takes its straight-line weight, not its edge path (0.25)
        let diagonal = vertex_at(&mesh, Vec3::new(0.125, 0., 0.125));
        let straight = Falloff::Smooth.weight(0.125 * 2f32.sqrt() / 0.5);
        assert!((position(&out, diagonal).y - straight).abs() < 1e-6);
        assert!(position(&out, diagonal).y > Falloff::Smooth.weight(0.25 / 0.5) + 0.05);
    }
}

#[test]
fn connected_reach_skips_a_loose_part() {
    let chip = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
    // a 0.2 cube whose bottom is 0.1 above the plate's centre
    let placement =
        Mat4::from_translation(Vec3::new(0., 0.2, 0.)) * Mat4::from_scale(Vec3::splat(0.2));
    let mesh = join::apply(
        &plane(8),
        UvPlace::SAME,
        &[Part {
            mesh: &chip,
            placement,
            uv: UvPlace::SAME,
        }],
    )
    .unwrap();
    let seed = vertex_at(&mesh, Vec3::ZERO);
    let selection = select(Mode::Vertex, vec![seed]);
    let motion = Motion::Move(Vec3::new(0., 0.05, 0.));
    let island = |mesh: &EditableMesh| -> Vec<Vec3> {
        mesh.data()
            .vertices
            .iter()
            .map(|v| Vec3::from(v.position))
            .filter(|p| p.y > 0.09)
            .collect()
    };
    assert_eq!(island(&mesh).len(), 8);
    let kept = moved(&mesh, &selection, reach(0.4, true), None, motion);
    assert_eq!(island(&kept), island(&mesh));
    assert!(position(&kept, seed).y > 0.04);
    let pulled = moved(&mesh, &selection, reach(0.4, false), None, motion);
    let before = island(&mesh);
    let after = island(&pulled);
    assert!(
        before.iter().zip(&after).filter(|(a, b)| a != b).count() >= 4,
        "{after:?}"
    );
}

#[test]
fn connected_reach_keeps_the_far_side_of_the_waist() {
    let mesh = waist();
    let right = vertex_at(&mesh, Vec3::new(0.1, 0., 0.));
    let left = vertex_at(&mesh, Vec3::new(-0.1, 0., 0.));
    let neighbour = vertex_at(&mesh, Vec3::new(0.5, 0.3, 0.));
    let selection = select(Mode::Vertex, vec![right]);
    let motion = Motion::Move(Vec3::new(0.1, 0., 0.));
    let kept = moved(&mesh, &selection, reach(0.6, true), None, motion);
    assert_eq!(position(&kept, left), position(&mesh, left));
    assert!(close(position(&kept, right), Vec3::new(0.2, 0., 0.)));
    let x = position(&kept, neighbour).x - 0.5;
    assert!(x > 0. && x < 0.1, "{x}");
    let pulled = moved(&mesh, &selection, reach(0.6, false), None, motion);
    let x = position(&pulled, left).x + 0.1;
    assert!(x > 0.05 && x < 0.1, "{x}");
}

#[test]
fn view_plane_measuring_moves_front_and_back_together() {
    let mesh = thick_waist();
    let front = vertex_at(&mesh, Vec3::new(0.1, 0., 0.));
    let back = vertex_at(&mesh, Vec3::new(0.1, 0., -0.05));
    assert!(close(position(&mesh, back), Vec3::new(0.1, 0., -0.05)));
    let selection = select(Mode::Vertex, vec![front]);
    let view = Some(Vec3::new(0., 0., -3.));
    let weights = weigh(&mesh, Mat4::IDENTITY, &selection, reach(0.6, true), view);
    assert_eq!(weight_of(&weights, back), Some(1.));
    // every vertex of the front outline shares its weight with its twin behind it
    let mut pairs = 0;
    for p in WAIST {
        let a = vertex_at(&mesh, Vec3::new(p[0], p[1], 0.));
        let b = vertex_at(&mesh, Vec3::new(p[0], p[1], -0.05));
        if a == front {
            continue;
        }
        let (wa, wb) = (weight_of(&weights, a), weight_of(&weights, b));
        assert_eq!(wa.is_some(), wb.is_some(), "{p:?}");
        if let (Some(wa), Some(wb)) = (wa, wb) {
            assert!((wa - wb).abs() < 1e-6, "{p:?} {wa} {wb}");
            pairs += 1;
        }
    }
    assert_eq!(pairs, 2);
    // a move in the view plane keeps every wall flat, so Arredondar and Borda interna still
    // accept the piece
    let motion = Motion::Move(Vec3::new(0.05, 0.02, 0.));
    let out = proportional::transform(&mesh, &weights, motion, Mat4::IDENTITY).unwrap();
    assert_eq!(out.prepared().folded, mesh.prepared().folded);
    assert!(close(position(&out, back), Vec3::new(0.15, 0.02, -0.05)));
    // measured in 3D the twin lags behind and the walls around it fold
    let solid = weigh(&mesh, Mat4::IDENTITY, &selection, reach(0.6, true), None);
    assert!(weight_of(&solid, back).unwrap() < 0.99);
    let out = proportional::transform(&mesh, &solid, motion, Mat4::IDENTITY).unwrap();
    assert!(out.prepared().folded.len() > mesh.prepared().folded.len());
    // a zero direction measures in 3D
    assert_eq!(
        weigh(
            &mesh,
            Mat4::IDENTITY,
            &selection,
            reach(0.6, true),
            Some(Vec3::ZERO)
        ),
        solid
    );
}

/// Review regression: in a view plane the gate must measure edges as the view sees them too.
/// With a radius below half the thickness, the twin behind the selection (projected distance
/// 0) was gated out by the 0.05 wall edge, and the in-plane move folded the walls.
#[test]
fn view_plane_gate_keeps_the_twin_behind_a_thin_radius() {
    let mesh = thick_waist();
    let front = vertex_at(&mesh, Vec3::new(0.1, 0., 0.));
    let back = vertex_at(&mesh, Vec3::new(0.1, 0., -0.05));
    let selection = select(Mode::Vertex, vec![front]);
    let view = Some(Vec3::NEG_Z);
    let weights = weigh(&mesh, Mat4::IDENTITY, &selection, reach(0.02, true), view);
    assert_eq!(weight_of(&weights, back), Some(1.));
    let motion = Motion::Move(Vec3::new(0.01, 0.005, 0.));
    let out = proportional::transform(&mesh, &weights, motion, Mat4::IDENTITY).unwrap();
    assert_eq!(out.prepared().folded, mesh.prepared().folded);
    // With a radius between half the thickness and the thickness, the gate split the band of
    // rim twins whose 3D path passed the wall edge: their front vertices moved alone.
    let slab = solidify::apply(&plane(32), &select(Mode::Object, vec![]), 0.05)
        .unwrap()
        .mesh;
    let rim = vertex_at(&slab, Vec3::new(0.5, 0., 0.));
    let selection = select(Mode::Vertex, vec![rim]);
    let motion = Motion::Move(Vec3::new(0.02, 0., 0.01));
    let view = Some(Vec3::NEG_Y);
    for radius in [0.02, 0.04, 0.06] {
        let weights = weigh(&slab, Mat4::IDENTITY, &selection, reach(radius, true), view);
        let mut pairs = 0;
        for v in &slab.data().vertices {
            let p = Vec3::from(v.position);
            if p.y != 0. {
                continue;
            }
            let twin = vertex_at(&slab, p - Vec3::new(0., 0.05, 0.));
            assert!(close(position(&slab, twin), p - Vec3::new(0., 0.05, 0.)));
            let b = weight_of(&weights, twin);
            let a = if v.id == rim {
                Some(1.)
            } else {
                weight_of(&weights, v.id)
            };
            assert_eq!(a.is_some(), b.is_some(), "{radius} {p}");
            if let (Some(a), Some(b)) = (a, b) {
                assert!((a - b).abs() < 1e-6, "{radius} {p} {a} {b}");
                pairs += 1;
            }
        }
        // the rim pair, then its three neighbours 0.03125 away
        let expected = if radius < 0.03 { 1 } else { 4 };
        assert!(pairs >= expected, "{radius} {pairs}");
        let out = proportional::transform(&slab, &weights, motion, Mat4::IDENTITY).unwrap();
        assert_eq!(out.prepared().folded, slab.prepared().folded, "{radius}");
    }
}

#[test]
fn rotation_follows_the_arc_and_keeps_long_turns() {
    let (mesh, seed, other) = pair_of_points();
    let selection = select(Mode::Vertex, vec![seed]);
    let weights = weigh(&mesh, Mat4::IDENTITY, &selection, reach(1., true), None);
    assert_eq!(weight_of(&weights, other), Some(0.5));
    let start = position(&mesh, other);
    for (turn, expected) in [(90f32, 45f32), (270., 135.), (-90., -45.)] {
        let motion = Motion::Rotate {
            center: Vec3::ZERO,
            degrees: Vec3::new(0., turn, 0.),
        };
        let out = proportional::transform(&mesh, &weights, motion, Mat4::IDENTITY).unwrap();
        let got = position(&out, other);
        let arc = Quat::from_rotation_y(expected.to_radians()) * start;
        assert!(close(got, arc), "{turn}: {got} {arc}");
        assert!((got.length() - 0.5).abs() < 1e-6);
        let short = Quat::from_rotation_y((turn - 360.).to_radians() * 0.5) * start;
        if turn > 180. {
            assert!(!close(got, short), "{turn}");
        }
        assert_eq!(position(&out, seed), Vec3::ZERO);
    }
}

#[test]
fn scale_interpolates_and_refuses_non_positive_factors() {
    let (mesh, seed, other) = pair_of_points();
    let selection = select(Mode::Vertex, vec![seed]);
    let weights = weigh(&mesh, Mat4::IDENTITY, &selection, reach(1., true), None);
    let scale = |factor: Vec3| {
        proportional::transform(
            &mesh,
            &weights,
            Motion::Scale {
                center: Vec3::new(-0.5, 0., 0.),
                factor,
            },
            Mat4::IDENTITY,
        )
    };
    // the seed scales whole about the centre, the other vertex at half: 3 · 0.5 + 0.5 = 2
    let out = scale(Vec3::splat(3.)).unwrap();
    assert!(close(position(&out, seed), Vec3::new(1., 0., 0.)));
    assert!(close(position(&out, other), Vec3::new(1.5, 0., 0.)));
    let out = scale(Vec3::new(0.2, 1., 1.)).unwrap();
    assert!(close(position(&out, other), Vec3::new(0.1, 0., 0.)));
    for factor in [
        Vec3::new(1., 0., 1.),
        Vec3::new(-1., 1., 1.),
        Vec3::new(1., 1., -0.),
    ] {
        assert_eq!(scale(factor).unwrap_err(), POSITIVE, "{factor}");
    }
    // the same mirror is still allowed with the switch off
    let mirror = Mat4::from_scale(Vec3::new(-1., 1., 1.));
    assert!(edit::transform(&mesh, &selection, mirror).is_ok());
}

#[test]
fn reach_is_measured_in_world_metres() {
    let mesh = build(&[Vec3::ZERO, Vec3::new(0.3, 0., 0.)], &[], &[[0, 1]]);
    let seed = vertex_at(&mesh, Vec3::ZERO);
    let other = vertex_at(&mesh, Vec3::new(0.3, 0., 0.));
    let selection = select(Mode::Vertex, vec![seed]);
    for connected in [true, false] {
        let doubled = weigh(
            &mesh,
            Mat4::from_scale(Vec3::splat(2.)),
            &selection,
            reach(0.5, connected),
            None,
        );
        assert_eq!(doubled.affected(), 0);
        assert_near(doubled.nearest_outside().unwrap(), smooth_entry(0.6));
        let plain = weigh(
            &mesh,
            Mat4::IDENTITY,
            &selection,
            reach(0.5, connected),
            None,
        );
        let w = weight_of(&plain, other).unwrap();
        assert!((w - Falloff::Smooth.weight(0.6)).abs() < 1e-6);
    }
}

#[test]
fn face_and_edge_selections_seed_their_vertices() {
    let mesh = plane(8);
    let world = Mat4::IDENTITY;
    let face = &mesh.data().faces[27];
    let corners: Vec<_> = face.corners.iter().map(|c| c.vertex).collect();
    let by_face = weigh(
        &mesh,
        world,
        &select(Mode::Face, vec![face.id]),
        reach(0.3, true),
        None,
    );
    let by_vertex = weigh(
        &mesh,
        world,
        &select(Mode::Vertex, corners.clone()),
        reach(0.3, true),
        None,
    );
    assert_eq!(by_face.selected(), 4);
    assert_eq!(by_face, by_vertex);
    assert!(by_face.iter().all(|(v, _)| !corners.contains(&v)));
    let edge = mesh.prepared().edge_pairs[&pair([corners[0], corners[1]])];
    let edge = mesh.data().edges[edge].id;
    let by_edge = weigh(
        &mesh,
        world,
        &select(Mode::Edge, vec![edge]),
        reach(0.3, true),
        None,
    );
    let ends = weigh(
        &mesh,
        world,
        &select(Mode::Vertex, vec![corners[1], corners[0]]),
        reach(0.3, true),
        None,
    );
    assert_eq!(by_edge.selected(), 2);
    assert_eq!(by_edge, ends);
}

#[test]
fn refusals() {
    let mesh = waist();
    let field = Field::new(&mesh, Mat4::IDENTITY);
    let right = vertex_at(&mesh, Vec3::new(0.1, 0., 0.));
    let selection = select(Mode::Vertex, vec![right]);
    let weigh_with = |selection: &Selection, reach: Reach| {
        proportional::weights(&mesh, &field, selection, reach, None)
    };
    for empty in [
        select(Mode::Vertex, vec![]),
        select(Mode::Object, vec![right]),
        select(Mode::Face, vec![9999]),
    ] {
        assert_eq!(weigh_with(&empty, reach(0.5, true)).unwrap_err(), NOTHING);
    }
    for radius in [0., 0.0099, 100.1, 1000., f32::NAN, f32::INFINITY] {
        assert_eq!(
            weigh_with(&selection, reach(radius, true)).unwrap_err(),
            RADIUS,
            "{radius}"
        );
    }
    for radius in [proportional::MIN_RADIUS, proportional::MAX_RADIUS] {
        assert!(weigh_with(&selection, reach(radius, false)).is_ok());
        assert!(
            Reach {
                radius,
                ..reach(1., true)
            }
            .validate()
            .is_ok()
        );
    }
    // a field or weights of another revision are refused, never applied to the wrong vertices
    let other = edit::transform(&mesh, &selection, Mat4::from_translation(Vec3::X * 0.01)).unwrap();
    assert!(field.matches(&mesh, Mat4::IDENTITY));
    assert!(!field.matches(&other, Mat4::IDENTITY));
    assert!(!field.matches(&mesh, Mat4::from_scale(Vec3::splat(2.))));
    assert_eq!(
        proportional::weights(&other, &field, &selection, reach(0.5, true), None).unwrap_err(),
        STALE
    );
    let weights = weigh_with(&selection, reach(0.6, true)).unwrap();
    assert!(weights.matches(&mesh) && !weights.matches(&other));
    let motion = Motion::Move(Vec3::X * 0.1);
    assert_eq!(
        proportional::transform(&other, &weights, motion, Mat4::IDENTITY).unwrap_err(),
        STALE
    );
    // a result that crosses itself comes back verbatim, and the source is untouched
    let before = mesh.data().clone();
    let crossing = Motion::Move(Vec3::new(-0.3, 0., 0.));
    assert_eq!(
        proportional::transform(&mesh, &weights, crossing, Mat4::IDENTITY).unwrap_err(),
        "O contorno de uma face cruza ou toca a si mesmo."
    );
    assert_eq!(mesh.data(), &before);
    // an identity motion is the same mesh; a singular space is refused as edit::transform does
    let same =
        proportional::transform(&mesh, &weights, Motion::Move(Vec3::ZERO), Mat4::IDENTITY).unwrap();
    assert!(same.shares_storage(&mesh));
    assert_eq!(
        proportional::transform(
            &mesh,
            &weights,
            motion,
            Mat4::from_scale(Vec3::new(1., 0., 1.))
        )
        .unwrap_err(),
        "Transformação não invertível; escolha uma escala diferente de zero."
    );
}

#[test]
fn nearest_outside_reports_the_closest_vertex_left_out() {
    // S at the origin, B 0.3 along its edge, C 0.2 away but loose
    let mesh = build(
        &[Vec3::ZERO, Vec3::new(0.3, 0., 0.), Vec3::new(0., 0.2, 0.)],
        &[],
        &[[0, 1]],
    );
    let seed = vertex_at(&mesh, Vec3::ZERO);
    let loose = vertex_at(&mesh, Vec3::new(0., 0.2, 0.));
    let world = Mat4::IDENTITY;
    let near = |ids: Vec<ComponentId>, radius: f32, connected: bool| {
        let w = weigh(
            &mesh,
            world,
            &select(Mode::Vertex, ids),
            reach(radius, connected),
            None,
        );
        (w.affected(), w.nearest_outside())
    };
    let (affected, nearest) = near(vec![seed], 0.1, true);
    assert_eq!(affected, 0);
    assert_near(nearest.unwrap(), smooth_entry(0.3));
    let (affected, nearest) = near(vec![seed], 0.1, false);
    assert_eq!(affected, 0);
    assert_near(nearest.unwrap(), smooth_entry(0.2));
    // something in reach: no second query
    assert_eq!(near(vec![seed], 0.5, false), (2, None));
    // every vertex selected, or none joined by edges
    let all: Vec<_> = mesh.data().vertices.iter().map(|v| v.id).collect();
    assert_eq!(near(all.clone(), 0.1, true), (0, None));
    assert_eq!(near(all, 0.1, false), (0, None));
    assert_eq!(near(vec![loose], 0.1, true), (0, None));
    assert_near(near(vec![loose], 0.1, false).1.unwrap(), smooth_entry(0.2));
    // with the gate, a vertex close in a straight line but far along edges enters only when
    // the radius is half its path: S - E (2 away) - D (0.25 from S, 2.0156 from E). E would
    // need 2 / 0.9942, so D, at half its path, is the first to enter.
    let mesh = build(
        &[Vec3::ZERO, Vec3::new(2., 0., 0.), Vec3::new(0., 0., 0.25)],
        &[],
        &[[0, 1], [1, 2]],
    );
    let seed = vertex_at(&mesh, Vec3::ZERO);
    let selection = select(Mode::Vertex, vec![seed]);
    let gated = weigh(&mesh, world, &selection, reach(0.1, true), None);
    let path = 2. + Vec3::new(2., 0., 0.).distance(Vec3::new(0., 0., 0.25));
    assert_near(gated.nearest_outside().unwrap(), path / 2.);
    let straight = weigh(&mesh, world, &selection, reach(0.1, false), None);
    assert_near(straight.nearest_outside().unwrap(), smooth_entry(0.25));
    let far = vertex_at(&mesh, Vec3::new(0., 0., 0.25));
    let short = weigh(&mesh, world, &selection, reach(2., true), None);
    assert_eq!(short.affected(), 0);
    let wide = weigh(&mesh, world, &selection, reach(2.01, true), None);
    assert_eq!(wide.affected(), 1);
    assert!(weight_of(&wide, far).is_some());
}

/// Review regression: the reported radius must take the vertex. A weight below the floor is
/// dropped near the edge, so the radius equal to the distance, and even 0.5% past it, took
/// nothing, and the status could name a radius at or below the current one.
#[test]
fn nearest_outside_is_a_radius_that_takes_the_vertex() {
    // S at the origin and B 0.3 along its edge. Then S - E (0.2 away) - D (0.025 from S): with
    // the gate and the smooth or sharp falloff, D at half its path enters first.
    let line = build(&[Vec3::ZERO, Vec3::new(0.3, 0., 0.)], &[], &[[0, 1]]);
    let detour = build(
        &[Vec3::ZERO, Vec3::new(0.2, 0., 0.), Vec3::new(0., 0., 0.025)],
        &[],
        &[[0, 1], [1, 2]],
    );
    let inside = |radius: f32, falloff: Falloff| {
        let reach = Reach {
            radius,
            falloff,
            connected: true,
        };
        let seed = vertex_at(&line, Vec3::ZERO);
        weigh(
            &line,
            Mat4::IDENTITY,
            &select(Mode::Vertex, vec![seed]),
            reach,
            None,
        )
    };
    // B is inside the radius 0.3005, but its weight is below the floor: the status must not
    // name a radius at or below the current one
    let dropped = inside(0.3005, Falloff::Smooth);
    assert_eq!(dropped.affected(), 0);
    assert!(dropped.nearest_outside().unwrap() > 0.3005);
    assert_eq!(inside(0.3005, Falloff::Round).affected(), 1);
    for mesh in [&line, &detour] {
        let seed = vertex_at(mesh, Vec3::ZERO);
        let selection = select(Mode::Vertex, vec![seed]);
        for falloff in Falloff::ALL {
            for connected in [true, false] {
                let at = |radius: f32| {
                    let reach = Reach {
                        radius,
                        falloff,
                        connected,
                    };
                    weigh(mesh, Mat4::IDENTITY, &selection, reach, None)
                };
                let case = format!("{falloff:?} {connected}");
                let nearest = at(0.01).nearest_outside().unwrap();
                assert_eq!(at(nearest).affected(), 1, "{case} {nearest}");
                let short = at(nearest * 0.9998);
                assert_eq!(short.affected(), 0, "{case} {nearest}");
                let again = short.nearest_outside().unwrap();
                assert!(again > nearest * 0.9998, "{case} {nearest} {again}");
            }
        }
    }
}

#[test]
fn uvs_are_kept_and_corner_normals_cleared() {
    let mesh = plane(8);
    assert!(
        mesh.data()
            .faces
            .iter()
            .flat_map(|f| &f.corners)
            .all(|c| c.normal.is_some())
    );
    let seed = vertex_at(&mesh, Vec3::ZERO);
    let out = moved(
        &mesh,
        &select(Mode::Vertex, vec![seed]),
        reach(0.3, true),
        None,
        Motion::Move(Vec3::new(0., 0.1, 0.)),
    );
    for (a, b) in mesh.data().faces.iter().zip(&out.data().faces) {
        assert_eq!(a.id, b.id);
        for (ca, cb) in a.corners.iter().zip(&b.corners) {
            assert_eq!((ca.vertex, ca.uv), (cb.vertex, cb.uv));
            assert_eq!(cb.normal, None);
        }
    }
    assert_eq!(mesh.data().edges, out.data().edges);
}

#[test]
fn weights_do_not_depend_on_selection_order() {
    let mesh = plane(8);
    let ids: Vec<_> = [
        Vec3::new(0.125, 0., 0.),
        Vec3::new(-0.25, 0., 0.125),
        Vec3::new(0., 0., -0.375),
    ]
    .iter()
    .map(|p| vertex_at(&mesh, *p))
    .collect();
    let motion = Motion::Rotate {
        center: Vec3::ZERO,
        degrees: Vec3::new(0., 0., 20.),
    };
    for connected in [true, false] {
        let a = weigh(
            &mesh,
            Mat4::IDENTITY,
            &select(Mode::Vertex, ids.clone()),
            reach(0.4, connected),
            None,
        );
        let reversed: Vec<_> = ids.iter().rev().copied().collect();
        let b = weigh(
            &mesh,
            Mat4::IDENTITY,
            &select(Mode::Vertex, reversed),
            reach(0.4, connected),
            None,
        );
        assert_eq!(a, b);
        let ordered: Vec<_> = a
            .iter()
            .map(|(v, _)| mesh.prepared().vertices[&v])
            .collect();
        assert!(ordered.windows(2).all(|w| w[0] < w[1]));
        let out_a = proportional::transform(&mesh, &a, motion, Mat4::IDENTITY).unwrap();
        let out_b = proportional::transform(&mesh, &b, motion, Mat4::IDENTITY).unwrap();
        assert_eq!(bits(&out_a), bits(&out_b));
    }
}

/// Median milliseconds of `runs` calls of `f`.
fn millis(runs: usize, mut f: impl FnMut()) -> f64 {
    let mut samples: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed().as_secs_f64() * 1000.
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

#[test]
#[ignore = "calibration: prints timings, run by hand"]
fn proportional_cost_table() {
    println!(
        "peça | vértices | seleção | raio | ligada | vista | campo | pesos | afetados | proporcional | simples"
    );
    let sphere = primitives::generate(
        Primitive::Sphere,
        256,
        Parameters {
            latitude: 256,
            ..Parameters::default()
        },
    )
    .unwrap();
    let pieces = [
        ("plano 64x64", plane(64)),
        ("plano 250x250", plane(250)),
        ("esfera 256x256", sphere),
    ];
    for (name, mesh) in &pieces {
        let vertices = mesh.data().vertices.len();
        let field_ms = millis(3, || {
            Field::new(mesh, Mat4::IDENTITY);
        });
        let field = Field::new(mesh, Mat4::IDENTITY);
        let one = vertex_at(mesh, Vec3::ZERO);
        let half: Vec<_> = mesh
            .data()
            .vertices
            .iter()
            .filter(|v| v.position[0] < 0.)
            .map(|v| v.id)
            .collect();
        for (label, ids) in [("1 vértice", vec![one]), ("metade", half)] {
            let selection = select(Mode::Vertex, ids);
            let offset = Vec3::new(0., 0.05, 0.);
            let plain_ms = millis(3, || {
                edit::transform(mesh, &selection, Mat4::from_translation(offset)).unwrap();
            });
            for radius in [0.05, 0.25, 1.] {
                for connected in [true, false] {
                    // seen from the top, as in the Topo view
                    for view in [None, Some(Vec3::NEG_Y)] {
                        let reach = reach(radius, connected);
                        let weights_ms = millis(3, || {
                            proportional::weights(mesh, &field, &selection, reach, view).unwrap();
                        });
                        let weights =
                            proportional::weights(mesh, &field, &selection, reach, view).unwrap();
                        let mut refusal = None;
                        let transform_ms = millis(3, || {
                            let motion = Motion::Move(offset);
                            refusal =
                                proportional::transform(mesh, &weights, motion, Mat4::IDENTITY)
                                    .err();
                        });
                        let transform = match refusal {
                            Some(error) => format!("recusa: {error}"),
                            None => format!("{transform_ms:7.2} ms"),
                        };
                        println!(
                            "{name} | {vertices} | {label} | {radius} | {connected} | {} | {field_ms:7.2} ms | {weights_ms:7.2} ms | {} | {transform} | {plain_ms:7.2} ms",
                            view.is_some(),
                            weights.affected()
                        );
                    }
                }
            }
        }
    }
}
