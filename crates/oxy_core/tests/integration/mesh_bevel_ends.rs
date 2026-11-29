//! How the ends of a bevel finish: the cases of mapas/estudio/arredondar/casos.md, one test a
//! group. The ones the clip of today already rounds clean are regressions and run now; the
//! others are what the new ends (mapas/estudio/arredondar/desenho.md) must do, ignored until
//! the stage that builds them.
use crate::bevel_checks::*;
use glam::{Vec2, Vec3};
use oxy_core::{
    document::Primitive,
    geometry::{
        bevel::Refusal,
        cuts::{Point, Segment},
        operations::Output,
        primitives::Parameters,
        selection::{Mode, Selection},
        *,
    },
};
use std::time::{Duration, Instant};

const REACH: &str = "O arredondamento alcançaria outro vértice. Reduza a largura.";
const CONCAVE: &str =
    "Uma aresta selecionada é côncava: arredondar aceita quinas que apontam para fora da peça.";
const NO_WIDTH: &str = "O arredondamento não fecha nesta ponta com esta largura nem com uma menor. Selecione também a aresta vizinha nessa ponta, para as duas se juntarem na quina.";
const SMALL: &str = "A largura é pequena demais para esta peça: o arredondamento não fecha nesta ponta. Use uma largura maior.";
const MIXED: &str = "Esta seleção junta três ou mais arestas num canto e também passa por uma quina côncava ou por uma borda que continua quase reta. Arredonde primeiro as arestas do contorno, sem as que se cruzam nos cantos, e depois as outras, em outra operação.";

/// The handle of the mug as it was drawn (07-asa.json): a C of smooth arcs, 0.1 thick.
pub(crate) const SMOOTH_C: [(f32, f32, bool); 12] = [
    (0.37, 0.82, true),
    (0.55, 0.80, false),
    (0.65, 0.62, false),
    (0.65, 0.40, false),
    (0.55, 0.22, false),
    (0.37, 0.20, true),
    (0.37, 0.32, true),
    (0.50, 0.34, false),
    (0.54, 0.45, false),
    (0.54, 0.57, false),
    (0.50, 0.68, false),
    (0.37, 0.70, true),
];
/// The same handle drawn with 18 corners (64-asa4.json).
const POLY_C: [(f32, f32); 18] = [
    (0.37, 0.82),
    (0.48, 0.82),
    (0.565, 0.778),
    (0.627, 0.665),
    (0.65, 0.51),
    (0.627, 0.355),
    (0.565, 0.242),
    (0.48, 0.2),
    (0.37, 0.2),
    (0.37, 0.32),
    (0.46, 0.32),
    (0.5, 0.3455),
    (0.529, 0.415),
    (0.54, 0.51),
    (0.529, 0.605),
    (0.5, 0.6745),
    (0.46, 0.7),
    (0.37, 0.7),
];
/// An L, its concave corner at (0.2; 0.2) (31-test.json).
const L_PLATE: [(f32, f32, bool); 6] = [
    (0., 0., true),
    (0.6, 0., true),
    (0.6, 0.2, true),
    (0.2, 0.2, true),
    (0.2, 0.6, true),
    (0., 0.6, true),
];
/// A rectangle with a short corner edge at 45° (1; 0.9)–(0.9; 1), 0.1414 long.
const CHAMFERED: [(f32, f32, bool); 5] = [
    (0., 0., true),
    (1., 0., true),
    (1., 0.9, true),
    (0.9, 1., true),
    (0., 1., true),
];

fn at(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}
/// Both ends on the front cap of a plate `thickness` thick.
fn front(thickness: f32) -> impl Fn(Vec3, Vec3) -> bool + Copy {
    move |a, b| (a.z - thickness / 2.).abs() < 1e-5 && (b.z - thickness / 2.).abs() < 1e-5
}
fn cube() -> EditableMesh {
    primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap()
}
pub(crate) fn polygon_handle() -> EditableMesh {
    let points: Vec<(f32, f32, bool)> = POLY_C.iter().map(|&(x, y)| (x, y, true)).collect();
    plate(&points, 3, 0.1)
}
/// The unit square, 0.2 thick, with its top edge split at (0.5; 1 + d), where the outline
/// turns 0.4°: convex (d > 0) or concave (d < 0).
fn nearly_flat(convex: bool) -> (EditableMesh, f32) {
    let sign = if convex { 1. } else { -1. };
    let d = sign * 0.5 * 0.2f32.to_radians().tan();
    let points = [
        (0., 0., true),
        (1., 0., true),
        (1., 1., true),
        (0.5, 1. + d, true),
        (0., 1., true),
    ];
    (plate(&points, 1, 0.2), d)
}
/// A unit cube with a block half as wide risen 0.25 from the middle of its top.
fn risen_block() -> EditableMesh {
    let mesh = cube();
    let top = mesh
        .data()
        .faces
        .iter()
        .find(|f| {
            f.corners
                .iter()
                .all(|c| mesh.position(c.vertex).unwrap().y == 0.5)
        })
        .unwrap()
        .id;
    inset::apply(
        &mesh,
        &selection(Mode::Face, vec![top]),
        50.,
        Vec3::new(0., 0.25, 0.),
        false,
    )
    .unwrap()
    .mesh
}
/// A cube whose top was cut twice each way, its middle square extruded 0.25.
fn floor_of_squares() -> EditableMesh {
    let mut mesh = cube();
    for axis in [0, 2] {
        let across = edges_where(&mesh, |a, b| {
            a.y == 0.5 && b.y == 0.5 && (a[axis] - b[axis]).abs() > 0.9
        })[0];
        mesh = cuts::loop_cut(&mesh, across, 2, 0.).unwrap().output.mesh;
    }
    let middle = mesh
        .data()
        .faces
        .iter()
        .find(|f| {
            f.corners.iter().all(|c| {
                let p = mesh.position(c.vertex).unwrap();
                p.y == 0.5 && p.x.abs() < 0.2 && p.z.abs() < 0.2
            })
        })
        .unwrap()
        .id;
    operations::extrude(
        &mesh,
        &selection(Mode::Face, vec![middle]),
        Vec3::new(0., 0.25, 0.),
        false,
    )
    .unwrap()
    .mesh
}
/// Edges of a block on the cube by the heights of their two ends.
fn block_edges(mesh: &EditableMesh, low: f32, high: f32) -> Vec<u32> {
    edges_where(mesh, |a, b| {
        let (l, h) = (a.y.min(b.y), a.y.max(b.y));
        (l - low).abs() < 1e-5 && (h - high).abs() < 1e-5 && a.x.abs() < 0.3 && b.x.abs() < 0.3
    })
}
/// The tube of mesh_integration: cut once around, a face of its outer wall extruded, and the
/// edge of the extrusion's cap that is on top.
fn extruded_tube() -> (EditableMesh, u32) {
    let tube = primitives::generate(Primitive::Tube, 8, Parameters::default()).unwrap();
    let edge = edges_where(&tube, |a, b| {
        (a.y - b.y).abs() > 0.9 && a.x.hypot(a.z) > 0.49
    })[0];
    let cut = cuts::loop_cut(&tube, edge, 1, 0.).unwrap().output.mesh;
    let (fi, face) = cut
        .data()
        .faces
        .iter()
        .enumerate()
        .find(|(i, f)| {
            cut.prepared().face_normals[*i].z > 0.8
                && f.corners
                    .iter()
                    .all(|c| cut.position(c.vertex).unwrap().y >= -1e-5)
        })
        .unwrap();
    let extruded = operations::extrude(
        &cut,
        &selection(Mode::Face, vec![face.id]),
        cut.prepared().face_normals[fi] * 0.15,
        false,
    )
    .unwrap();
    let mapped = atlas::allocate(&extruded.mesh, &extruded.new_faces, [512; 2], 2)
        .unwrap()
        .mesh;
    let cap = mapped.face(extruded.selection.ids[0]).unwrap();
    let ends = (0..cap.corners.len())
        .map(|i| {
            [
                cap.corners[i].vertex,
                cap.corners[(i + 1) % cap.corners.len()].vertex,
            ]
        })
        .find(|ends| ends.iter().all(|&v| mapped.position(v).unwrap().y > 0.49))
        .unwrap();
    let cap_edge = edge_at(
        &mapped,
        mapped.position(ends[0]).unwrap(),
        mapped.position(ends[1]).unwrap(),
    );
    (mapped, cap_edge)
}
fn rounds(mesh: &EditableMesh, mode: Mode, ids: &[u32], width: f32, segments: u32) -> Output {
    bevel::apply_detailed(mesh, &selection(mode, ids.to_vec()), width, segments, None)
        .unwrap_or_else(|r| panic!("{} ids at {width}/{segments}: {}", ids.len(), r.message))
}
/// Rounds `ids` clean, adding `added` (vertices, faces), and takes volume away.
fn rounds_to(
    mesh: &EditableMesh,
    ids: &[u32],
    width: f32,
    segments: u32,
    added: (isize, isize),
) -> Output {
    let out = rounds(mesh, Mode::Edge, ids, width, segments);
    clean(&out.mesh);
    assert_eq!(
        delta(mesh, &out.mesh),
        added,
        "{} edges at {width}/{segments}",
        ids.len()
    );
    assert!(volume64(&out.mesh) < volume64(mesh));
    out
}
fn refused(mesh: &EditableMesh, mode: Mode, ids: &[u32], width: f32, segments: u32) -> Refusal {
    let before = serde_json::to_vec(mesh).unwrap();
    let refusal =
        bevel::apply_detailed(mesh, &selection(mode, ids.to_vec()), width, segments, None)
            .err()
            .unwrap_or_else(|| panic!("{} ids at {width}/{segments} rounded", ids.len()));
    assert_eq!(serde_json::to_vec(mesh).unwrap(), before);
    refusal
}
/// Within `relative` of `expected`, or 1e-8 of it: what f32 keeps of a volume difference.
fn close(value: f32, expected: f32, relative: f32) -> bool {
    (value - expected).abs() <= relative * expected.abs() + 1e-8
}
/// The width a refusal offers, from `clears` or from "use no máximo …".
fn offered(refusal: &Refusal) -> Option<f32> {
    refusal
        .clears
        .as_deref()
        .or_else(|| {
            refusal
                .message
                .split("use no máximo ")
                .nth(1)
                .and_then(|rest| rest.split(' ').next())
        })
        // The message writes it with the decimal comma, `clears` as `below` does.
        .map(|number| number.replace(',', ".").parse().unwrap())
}
/// [`plate`] with caps of two rings of quads around a small face: flat edges at every corner of
/// the outline.
fn ringed(points: &[(f32, f32, bool)], thickness: f32) -> EditableMesh {
    let outline = curve::Curve {
        points: points
            .iter()
            .map(|&(x, y, corner)| curve::Point {
                at: Vec2::new(x, y),
                corner,
            })
            .collect(),
        closed: true,
        segments: 1,
        mirror: None,
    };
    let shape = curve::Shape::Plate(curve::Plate {
        thickness,
        side: curve::Side::Center,
        smooth_walls: true,
        fill: curve::Fill::Rings { count: 2 },
    });
    curve::build(&outline, &shape, glam::Mat4::IDENTITY)
        .unwrap()
        .mesh
}
/// The polygonal handle with its front cap cut in two from (0.65; 0.51) to (0.529; 0.415), off
/// the bisector of either corner.
fn knife_split_handle() -> EditableMesh {
    let whole = polygon_handle();
    let cap = whole
        .data()
        .faces
        .iter()
        .find(|f| {
            f.corners
                .iter()
                .all(|c| (whole.position(c.vertex).unwrap().z - 0.05).abs() < 1e-5)
        })
        .unwrap()
        .id;
    knife_between(&whole, cap, at(0.65, 0.51, 0.05), at(0.529, 0.415, 0.05))
}
/// A cut of `face` from the vertex at `from` to the one at `to`, each the end of an edge of it.
fn knife_between(mesh: &EditableMesh, face: u32, from: Vec3, to: Vec3) -> EditableMesh {
    let point = |p: Vec3| {
        let v = vertex_at(mesh, p);
        let f = mesh.face(face).unwrap();
        let k = f.corners.iter().position(|c| c.vertex == v).unwrap();
        let next = f.corners[(k + 1) % f.corners.len()].vertex;
        let edge = edge_at(mesh, p, mesh.position(next).unwrap());
        let factor = if mesh.edge(edge).unwrap().vertices[0] == v {
            0.
        } else {
            1.
        };
        Point { edge, factor }
    };
    cuts::knife(
        mesh,
        &[Segment {
            face,
            from: point(from),
            to: point(to),
        }],
    )
    .unwrap()
    .output
    .mesh
}

// Stage 0: regressions the clip of today already passes.

#[test]
fn polygon_handle_outer_arc_stays_as_it_was() {
    // C2a: eight edges, convex turns of 17° to 35°, T at the tips.
    let handle = polygon_handle();
    let outer = edges_where(&handle, |a, b| {
        front(0.1)(a, b) && r_c(a) > 0.24 && r_c(b) > 0.24
    });
    assert_eq!(outer.len(), 8);
    for (width, segments, removed) in [
        (0.02, 2, 1.129e-4),
        (0.01, 1, 4.851e-5),
        (0.002, 1, 1.955e-6),
    ] {
        let out = rounds_to(
            &handle,
            &outer,
            width,
            segments,
            (9 * segments as isize, 8 * segments as isize),
        );
        let lost = volume(&handle) - volume(&out.mesh);
        assert!(close(lost, removed, 2e-3), "{width}/{segments}: {lost}");
    }
}
#[test]
fn the_outer_edge_of_an_l_and_its_concave_upright() {
    let l = plate(&L_PLATE, 1, 0.1);
    // C4r: a straight edge between two convex corners takes A_s · w² · L away.
    let outer = edge_at(&l, at(0., 0., 0.05), at(0.6, 0., 0.05));
    for (width, segments, area) in [(0.02, 1, 0.5), (0.02, 3, 0.25), (0.001, 1, 0.5)] {
        let out = rounds_to(
            &l,
            &[outer],
            width,
            segments,
            (2 * segments as isize, segments as isize),
        );
        let lost = volume(&l) - volume(&out.mesh);
        assert!(
            close(lost, area * width * width * 0.6, 1e-3),
            "{width}/{segments}: {lost}"
        );
    }
    // C4c: the upright in the concave corner points into the piece.
    let upright = edge_at(&l, at(0.2, 0.2, 0.05), at(0.2, 0.2, -0.05));
    let refusal = refused(&l, Mode::Edge, &[upright], 0.02, 2);
    assert_eq!(refusal.message, CONCAVE);
    assert_eq!(refusal.component, None);
}
#[test]
fn cube_edges_and_corners_stay_as_they_were() {
    let cube = cube();
    // C5a: the profile on the circle of radius 0.15 around (0.35, y, 0.35).
    let edge = edges_where(&cube, |a, b| {
        a.x == 0.5 && a.z == 0.5 && b.x == 0.5 && b.z == 0.5
    });
    for (segments, area) in [(1, 0.5), (4, 0.234_633)] {
        let out = rounds_to(
            &cube,
            &edge,
            0.15,
            segments,
            (2 * segments as isize, segments as isize),
        );
        let lost = volume(&cube) - volume(&out.mesh);
        assert!(close(lost, area * 0.15 * 0.15, 1e-3), "{segments}: {lost}");
        let off = profile_on_circle(
            new_vertices(&cube, &out.mesh),
            at(0.35, 0., 0.35),
            Vec3::Y,
            0.15,
        );
        assert!(off < 2e-5, "{segments}: {off}");
    }
    // C5b: the corner (0.5; 0.5; 0.5), cut off flat with one segment.
    let corner = vertex_at(&cube, Vec3::splat(0.5));
    for (segments, added) in [(1, (2, 1)), (4, (23, 16))] {
        let out = rounds(&cube, Mode::Vertex, &[corner], 0.2, segments);
        clean(&out.mesh);
        assert_eq!(delta(&cube, &out.mesh), added, "{segments}");
        if segments == 1 {
            let lost = volume(&cube) - volume(&out.mesh);
            assert!(close(lost, 0.2f32.powi(3) / 6., 1e-3), "{lost}");
        }
    }
    // C5c and C5d: the three edges of that corner, and all twelve.
    let three = edges_where(&cube, |a, b| a == Vec3::splat(0.5) || b == Vec3::splat(0.5));
    let every: Vec<u32> = cube.data().edges.iter().map(|e| e.id).collect();
    for (ids, added, removed) in [(three, (15, 9), 7.204e-3), (every, (48, 36), 2.763e-2)] {
        let out = rounds_to(&cube, &ids, 0.1, 3, added);
        let lost = volume(&cube) - volume(&out.mesh);
        assert!(close(lost, removed, 1e-3), "{} edges: {lost}", ids.len());
    }
}
#[test]
fn risen_block_top_stays_as_it_was() {
    // C7: the four edges around the top of the block, a loop of four convex corners.
    let block = risen_block();
    let top = block_edges(&block, 0.75, 0.75);
    assert_eq!(top.len(), 4);
    let width = 0.05f32;
    let out = rounds_to(&block, &top, width, 1, (4, 4));
    let removed = 2. * width * width * 0.5 - 4. * width.powi(3) / 3.;
    let lost = volume(&block) - volume(&out.mesh);
    assert!((lost - removed).abs() < 1e-5, "{lost} {removed}");
    rounds_to(&block, &top, width, 3, (12, 12));
}
#[test]
fn the_upright_of_a_nearly_flat_turn() {
    // C8e: the wall edge where the outline turns 0.4°. Convex, its radius is 5.7 and almost
    // nothing comes off; concave, it points into the piece.
    let (convex, d) = nearly_flat(true);
    let wall = edge_at(&convex, at(0.5, 1. + d, 0.1), at(0.5, 1. + d, -0.1));
    let out = rounds_to(&convex, &[wall], 0.02, 2, (4, 2));
    let lost = volume(&convex) - volume(&out.mesh);
    assert!(lost > 0. && lost < 1e-6, "{lost}");
    let (concave, d) = nearly_flat(false);
    let wall = edge_at(&concave, at(0.5, 1. + d, 0.1), at(0.5, 1. + d, -0.1));
    assert_eq!(
        refused(&concave, Mode::Edge, &[wall], 0.02, 2).message,
        CONCAVE
    );
}
#[test]
fn tube_and_floor_ends_keep_their_counts() {
    // G5: an outer upright of the tube; its ends meet the end rings, made of quads.
    let tube = primitives::generate(Primitive::Tube, 8, Parameters::default()).unwrap();
    let upright = edges_where(&tube, |a, b| {
        (a.y - b.y).abs() > 0.9 && a.x * a.x + a.z * a.z > 0.24
    })[0];
    let out = rounds(&tube, Mode::Edge, &[upright], 0.02, 4);
    clean_with_euler(&out.mesh, 0);
    assert_eq!(delta(&tube, &out.mesh), (8, 4));
    let lost = volume(&tube) - volume(&out.mesh);
    assert!(close(lost, 5.6088e-5, 1e-3), "{lost}");
    let m = &out.mesh;
    let down = m
        .prepared()
        .acceleration
        .hit(Vec3::new(0., 2., 0.), -Vec3::Y, |i| {
            m.triangle_points(&m.prepared().triangles[i])
        });
    assert!(down.is_none(), "the hole stays open");
    // With four segments the middle of each arc lies on the radial edge between the two quads
    // of the cap, which ends there. With three the arc crosses it: one point more at each end,
    // on the side of the middle strip.
    let out = rounds(&tube, Mode::Edge, &[upright], 0.02, 3);
    clean_with_euler(&out.mesh, 0);
    assert_eq!(delta(&tube, &out.mesh), (8, 3));
    let middle = out.new_faces[1];
    assert_eq!(out.mesh.face(middle).unwrap().corners.len(), 6);
    // G5 on the rim inside the top cap: the cap turns in past it, and each end steps (P), the
    // radial edge between the quads of the cap behind the step. The clip, before the sectors,
    // cut that radial edge in pieces from two segments on (desvios.md 3.13); now nothing splits.
    let r = 0.375 * std::f32::consts::FRAC_1_SQRT_2;
    let rim = edge_at(&tube, at(0., 0.5, 0.375), at(r, 0.5, r));
    for segments in [1u32, 3] {
        let out = rounds(&tube, Mode::Edge, &[rim], 0.02, segments);
        assert_eq!(clean_but_split(&out.mesh, 0), 0, "{segments}");
        let n = segments as isize;
        assert_eq!(delta(&tube, &out.mesh), (2 * n + 2, n + 2), "{segments}");
    }
    // G7: an upright of the risen block ends on the floor around it, which keeps its size. The
    // strips close that floor with one face, (v, E_0, …, E_s), so the end adds s + 1 points and
    // one face. The clip, before the sectors, cut the floor's sides with the planes of the
    // chords and filled it a plane at a time: +7/+4 and +15/+8 with 2 and 4 segments, and a
    // floor split in two (desvios.md, etapa 0 and etapa 4).
    let block = risen_block();
    let upright = block_edges(&block, 0.5, 0.75)[0];
    let width = 0.05f32;
    for (segments, area, added) in [
        (1u32, 0.5f32, (3, 2)),
        (2, 0.292_893, (5, 3)),
        (4, 0.234_633, (9, 5)),
    ] {
        let out = rounds(&block, Mode::Edge, &[upright], width, segments);
        clean(&out.mesh);
        assert_eq!(delta(&block, &out.mesh), added, "{segments}");
        let lost = volume(&block) - volume(&out.mesh);
        let removed = area * width * width * 0.25;
        assert!(
            (lost - removed).abs() < 2e-6,
            "{segments}: {lost} {removed}"
        );
    }
    // G9: the four uprights of a block extruded from a floor of squares, each a floor end whose
    // grid edges lie outside the arc. The clip gave +28/+16 and +60/+32, with one split each.
    let floor = floor_of_squares();
    let uprights = block_edges(&floor, 0.5, 0.75);
    assert_eq!(uprights.len(), 4);
    for (segments, area, added) in [
        (1u32, 0.5f32, (12, 8)),
        (2, 0.292_893, (20, 12)),
        (4, 0.234_633, (36, 20)),
    ] {
        let out = rounds(&floor, Mode::Edge, &uprights, width, segments);
        clean(&out.mesh);
        assert_eq!(delta(&floor, &out.mesh), added, "{segments}");
        let lost = volume(&floor) - volume(&out.mesh);
        let removed = 4. * area * width * width * 0.25;
        assert!(
            (lost - removed).abs() < 4e-6,
            "{segments}: {lost} {removed}"
        );
    }
    // G11: the top edge of a cap extruded from the tube's wall; genus 1 stays genus 1.
    let (extruded, cap_edge) = extruded_tube();
    let out = rounds(&extruded, Mode::Edge, &[cap_edge], 0.02, 2);
    clean_with_euler(&out.mesh, 0);
    assert_eq!(delta(&extruded, &out.mesh), (4, 2));
    let lost = volume(&extruded) - volume(&out.mesh);
    assert!(close(lost, 4.4823e-5, 1e-3), "{lost}");
}

// Stage 3: the strips, for chains whose ends have no flat edge around them.

#[test]
fn smooth_handle_cap_loops_round_at_any_width() {
    for segments_a_span in [3, 2] {
        let handle = plate(&SMOOTH_C, segments_a_span, 0.1);
        // C1a: the front cap's outline, a loop of 32 (or 22) edges.
        let all = edges_where(&handle, front(0.1));
        let n = all.len() as isize;
        assert_eq!(n, if segments_a_span == 3 { 32 } else { 22 });
        for (width, segments) in [(0.01, 1), (0.01, 3), (0.02, 2), (0.002, 1), (0.0005, 1)] {
            let s = segments as isize;
            rounds_to(&handle, &all, width, segments, (n * s, n * s));
        }
        // C1a′: both caps, in one operation and within the preview's time.
        let both = edges_where(&handle, |a, b| {
            (a.z - b.z).abs() < 1e-5 && (a.z.abs() - 0.05).abs() < 1e-5
        });
        assert_eq!(both.len() as isize, 2 * n);
        let start = Instant::now();
        let out = bevel::apply_within(
            &handle,
            &selection(Mode::Edge, both.clone()),
            0.01,
            2,
            Some(bevel::PREVIEW_LIMIT),
        )
        .unwrap();
        assert!(start.elapsed() < bevel::PREVIEW_LIMIT);
        clean(&out.mesh);
        assert_eq!(delta(&handle, &out.mesh), (4 * n, 4 * n));
    }
}
#[test]
fn smooth_handle_arcs_end_on_the_tips() {
    // C1b and C1c: each arc ends on the tips with T, its inner corners weld (two of the
    // outer arc's are concave, −0.463°): ΔV = (n + 1)·s, ΔF = n·s.
    for segments_a_span in [3, 2] {
        let (handle, outline) = plate_and_outline(&SMOOTH_C, segments_a_span, 0.1);
        // With 3 segments a span (as create_curve draws), the outer arc turns in by 0.463°
        // right after each tip.
        let ripples = turns(&outline)
            .into_iter()
            .filter(|&(_, turn)| (turn + 0.463).abs() < 5e-3)
            .count();
        assert_eq!(ripples, if segments_a_span == 3 { 2 } else { 0 });
        let outer = edges_where(&handle, |a, b| {
            front(0.1)(a, b) && r_c(a) > 0.24 && r_c(b) > 0.24
        });
        let inner = edges_where(&handle, |a, b| {
            front(0.1)(a, b) && r_c(a) < 0.24 && r_c(b) < 0.24
        });
        let arcs = if segments_a_span == 3 { 15 } else { 10 };
        assert_eq!((outer.len(), inner.len()), (arcs, arcs));
        for arc in [&outer, &inner] {
            let n = arc.len() as isize;
            for (width, segments) in [(0.01, 1), (0.01, 3), (0.02, 2), (0.002, 1), (0.0005, 1)] {
                let s = segments as isize;
                rounds_to(&handle, arc, width, segments, ((n + 1) * s, n * s));
            }
        }
    }
}
#[test]
fn a_lone_cap_edge_slides_or_steps() {
    let tip = at(0.37, 0.2, 0.05);
    for segments_a_span in [3, 2] {
        let handle = plate(&SMOOTH_C, segments_a_span, 0.1);
        // C1d: from the bottom tip to the next sample of the outer arc. The tip slides (T).
        // With 3 segments a span, the other end turns −0.463° and steps (P); with 2 it turns
        // +11.5° and slides while 5.0·w fits on the neighbour (0.09 long).
        let one = edges_where(&handle, |a, b| {
            front(0.1)(a, b)
                && ((a.distance(tip) < 1e-4 && r_c(b) > 0.24)
                    || (b.distance(tip) < 1e-4 && r_c(a) > 0.24))
        });
        assert_eq!(one.len(), 1);
        for width in [0.02, 0.018, 0.005] {
            let steps = segments_a_span == 3 || width == 0.02;
            let added = if steps { (3, 2) } else { (2, 1) };
            let out = rounds_to(&handle, &one, width, 1, added);
            // The tip's legs slide along its two other edges.
            let legs = legs(&handle, &out.mesh, vertex_at(&handle, tip));
            assert_eq!(legs.len(), 2, "{segments_a_span} at {width}: {legs:?}");
        }
    }
    // C1e: the middle edge of the outer arc, between turns of 9.14°: T T while the slides fit
    // (0.0739 · sen 9.14° = 0.0117), P P past that.
    let handle = plate(&SMOOTH_C, 3, 0.1);
    let middle = edges_where(&handle, |a, b| {
        front(0.1)(a, b)
            && r_c(a) > 0.24
            && r_c(b) > 0.24
            && a.x > 0.645
            && b.x > 0.645
            && (a.y - 0.51) * (b.y - 0.51) <= 0.
    });
    assert_eq!(middle.len(), 1);
    rounds_to(&handle, &middle, 0.02, 2, (6, 4));
    for width in [0.005, 0.001, 0.0002] {
        rounds_to(&handle, &middle, width, 2, (4, 2));
    }
}
#[test]
fn polygon_handle_inner_chains_and_loop_weld() {
    let handle = polygon_handle();
    // C2b: the inner chain, seven concave corners welded, T at the tips (90°).
    let inner = edges_where(&handle, |a, b| {
        front(0.1)(a, b) && r_c(a) < 0.24 && r_c(b) < 0.24
    });
    assert_eq!(inner.len(), 8);
    // C2c: the whole front outline, a loop.
    let all = edges_where(&handle, front(0.1));
    assert_eq!(all.len(), 18);
    for (width, segments) in [(0.02, 2), (0.01, 1), (0.002, 1)] {
        let s = segments as isize;
        rounds_to(&handle, &inner, width, segments, (9 * s, 8 * s));
        rounds_to(&handle, &all, width, segments, (18 * s, 18 * s));
    }
}
#[test]
fn inner_edges_step_on_concave_corners() {
    let handle = polygon_handle();
    // C2d: the first N inner edges from the bottom tip. T at the tip, P on the concave
    // corner: ΔV = (N + 1)·s + 1, ΔF = N·s + 1.
    let mut chain = edges_where(&handle, |a, b| {
        front(0.1)(a, b) && r_c(a) < 0.24 && r_c(b) < 0.24
    });
    let top = |id: &u32| {
        let e = handle.edge(*id).unwrap();
        e.vertices
            .map(|v| handle.position(v).unwrap().y)
            .into_iter()
            .fold(f32::MIN, f32::max)
    };
    chain.sort_by(|a, b| top(a).total_cmp(&top(b)));
    for n in 1..=4isize {
        rounds_to(&handle, &chain[..n as usize], 0.01, 1, (n + 2, n + 1));
    }
    // C2e: one inner edge with two concave ends, P P.
    let both = edge_at(&handle, at(0.529, 0.415, 0.05), at(0.54, 0.51, 0.05));
    rounds_to(&handle, &[both], 0.01, 1, (4, 3));
    rounds_to(&handle, &[both], 0.002, 2, (6, 4));
}
#[test]
fn an_l_plate_rounds_its_inner_arm() {
    // C3: T on (0.6; 0.2), P in the concave corner, whose closing face lies in the plane
    // x = 0.2 of the wall beside it and stays a face of its own.
    let l = plate(&L_PLATE, 1, 0.1);
    let arm = edge_at(&l, at(0.6, 0.2, 0.05), at(0.2, 0.2, 0.05));
    for (width, segments, added, area) in [
        (0.02, 1, (3, 2), 0.5),
        (0.02, 3, (7, 4), 0.25),
        (0.001, 1, (3, 2), 0.5),
    ] {
        let out = rounds_to(&l, &[arm], width, segments, added);
        let lost = volume(&l) - volume(&out.mesh);
        assert!(
            close(lost, area * width * width * 0.4, 1e-3),
            "{width}/{segments}: {lost}"
        );
        let closing = out.new_faces.iter().filter(|&&f| {
            let face = out.mesh.face(f).unwrap();
            face.corners
                .iter()
                .all(|c| (out.mesh.position(c.vertex).unwrap().x - 0.2).abs() < 1e-5)
        });
        assert_eq!(closing.count(), 1, "{width}/{segments}");
        // The corner stays, with the cap's leg w into the cap and the wall's w down the
        // concave upright.
        let corner = vertex_at(&l, at(0.2, 0.2, 0.05));
        assert!(out.mesh.position(corner).is_some());
        vertex_at(&out.mesh, at(0.2, 0.2 - width, 0.05));
        vertex_at(&out.mesh, at(0.2, 0.2, 0.05 - width));
    }
}
#[test]
fn the_two_inner_arms_of_an_l_weld() {
    // C4: the two inner arms meet in the concave corner, welded on the plane x = y.
    let l = plate(&L_PLATE, 1, 0.1);
    let arms = [
        edge_at(&l, at(0.6, 0.2, 0.05), at(0.2, 0.2, 0.05)),
        edge_at(&l, at(0.2, 0.2, 0.05), at(0.2, 0.6, 0.05)),
    ];
    for (width, segments, added) in [(0.02, 1, (3, 2)), (0.02, 3, (9, 6)), (0.001, 1, (3, 2))] {
        let out = rounds_to(&l, &arms, width, segments, added);
        vertex_at(&out.mesh, at(0.2 - width, 0.2 - width, 0.05));
        vertex_at(&out.mesh, at(0.2, 0.2, 0.05 - width));
        for p in new_vertices(&l, &out.mesh) {
            if Vec2::new(p.x - 0.2, p.y - 0.2).length() < 0.1 {
                assert!((p.x - p.y).abs() < 1e-5, "{width}/{segments}: {p}");
            }
        }
        assert!(
            out.mesh
                .position(vertex_at(&l, at(0.2, 0.2, 0.05)))
                .is_none(),
            "the corner goes"
        );
    }
    // C4b: the whole front outline.
    let all = edges_where(&l, front(0.1));
    rounds_to(&l, &all, 0.02, 2, (12, 12));
}
#[test]
fn cylinder_rims_round_whole() {
    // C6a: the rim of a cylinder, a loop of n edges turning 360°/n. In the radial plane of
    // each vertex, with c = cos(π/n): (ρ·c − (0.5·c − w))² + (y − 0.5 + w)² = w².
    for sides in [32u32, 128, 256] {
        let cylinder =
            primitives::generate(Primitive::Cylinder, sides, Parameters::default()).unwrap();
        let rim = edges_where(&cylinder, |a, b| {
            (a.y - 0.5).abs() < 1e-5
                && (b.y - 0.5).abs() < 1e-5
                && Vec2::new(a.x, a.z).length() > 0.499
                && Vec2::new(b.x, b.z).length() > 0.499
        });
        assert_eq!(rim.len(), sides as usize);
        let n = sides as isize;
        let mut cases = vec![(0.05, 1), (0.05, 3)];
        if sides == 32 {
            cases.extend([(0.0393, 1), (0.0393, 3)]);
        }
        let c = (std::f32::consts::PI / sides as f32).cos();
        for (width, segments) in cases {
            let s = segments as isize;
            let out = rounds_to(&cylinder, &rim, width, segments, (n * s, n * s));
            for p in new_vertices(&cylinder, &out.mesh) {
                let rho = Vec2::new(p.x, p.z).length();
                let off = ((rho * c - (0.5 * c - width)).powi(2) + (p.y - 0.5 + width).powi(2))
                    .sqrt()
                    - width;
                assert!(off.abs() < 2e-5, "{sides} at {width}/{segments}: {p} {off}");
            }
        }
    }
}
#[test]
fn one_rim_edge_slides_or_steps() {
    // C6b: one edge of the rim. With 32 sides at 0.002 both ends slide (5.13·w < 0.098); at
    // 0.05, with 128 sides (20.4·w > 0.0245) and with 256 (1.41° < 2°) both step.
    for (sides, width, added) in [
        (32u32, 0.002, (4, 2)),
        (32, 0.05, (6, 4)),
        (128, 0.002, (6, 4)),
        (256, 0.002, (6, 4)),
    ] {
        let cylinder =
            primitives::generate(Primitive::Cylinder, sides, Parameters::default()).unwrap();
        let rim = edges_where(&cylinder, |a, b| {
            (a.y - 0.5).abs() < 1e-5
                && (b.y - 0.5).abs() < 1e-5
                && Vec2::new(a.x, a.z).length() > 0.499
                && Vec2::new(b.x, b.z).length() > 0.499
        });
        rounds_to(&cylinder, &rim[..1], width, 2, added);
    }
}
#[test]
fn a_nearly_flat_neighbour_ends_in_a_step() {
    // C8a and C8c: T on (1; 1), P where the outline turns 0.4°, convex or concave.
    for convex in [true, false] {
        let (square, d) = nearly_flat(convex);
        let edge = edge_at(&square, at(1., 1., 0.1), at(0.5, 1. + d, 0.1));
        for width in [0.02, 0.0035, 0.003] {
            let out = rounds_to(&square, &[edge], width, 2, (5, 3));
            let middle = vertex_at(&square, at(0.5, 1. + d, 0.1));
            assert!(out.mesh.position(middle).is_some(), "{convex} at {width}");
            // Nothing slides along the far half of the top.
            let far = edge_at(&square, at(0.5, 1. + d, 0.1), at(0., 1., 0.1));
            assert!(
                legs(&square, &out.mesh, middle)
                    .iter()
                    .all(|&(e, _)| e != far),
                "{convex} at {width}"
            );
        }
    }
}
#[test]
fn two_halves_of_a_nearly_flat_edge_weld() {
    // C8b and C8d: both halves of the top, welded at the 0.4° turn.
    for convex in [true, false] {
        let (square, d) = nearly_flat(convex);
        let halves = [
            edge_at(&square, at(1., 1., 0.1), at(0.5, 1. + d, 0.1)),
            edge_at(&square, at(0.5, 1. + d, 0.1), at(0., 1., 0.1)),
        ];
        rounds_to(&square, &halves, 0.02, 2, (6, 4));
    }
}
#[test]
fn a_slide_onto_a_short_neighbour() {
    // C9a: the top edge slides w / sen 45° along the short edge, 0.1414 long, while it fits;
    // past that its end on (0.9; 1) steps, with the cap's leg at (0.9; 1 − w).
    let plate = plate(&CHAMFERED, 1, 0.2);
    let top = edge_at(&plate, at(0.9, 1., 0.1), at(0., 1., 0.1));
    let short = edge_at(&plate, at(1., 0.9, 0.1), at(0.9, 1., 0.1));
    let corner = vertex_at(&plate, at(0.9, 1., 0.1));
    for width in [0.05, 0.063, 0.064, 0.07, 0.09, 0.095] {
        let out = rounds_to(&plate, &[top], width, 2, (4, 2));
        let slide = legs(&plate, &out.mesh, corner)
            .into_iter()
            .find(|&(e, _)| e == short)
            .unwrap();
        assert!(
            (slide.1 - width * std::f32::consts::SQRT_2).abs() < 1e-5,
            "{width}"
        );
    }
    for width in [0.101, 0.12] {
        let out = rounds_to(&plate, &[top], width, 2, (5, 3));
        vertex_at(&out.mesh, at(0.9, 1. - width, 0.1));
    }
}
#[test]
fn two_slides_onto_one_short_edge() {
    // C9b: the top and the right edge both slide onto the short edge while the slides fit
    // side by side (2 · 1.414·w < 0.1414); past that both its ends step and it stays whole.
    let plate = plate(&CHAMFERED, 1, 0.2);
    let pair = [
        edge_at(&plate, at(0.9, 1., 0.1), at(0., 1., 0.1)),
        edge_at(&plate, at(1., 0.9, 0.1), at(1., 0., 0.1)),
    ];
    for width in [0.03, 0.04] {
        rounds_to(&plate, &pair, width, 2, (8, 4));
    }
    for width in [0.05, 0.063, 0.07] {
        let out = rounds_to(&plate, &pair, width, 2, (10, 6));
        edge_at(&out.mesh, at(1., 0.9, 0.1), at(0.9, 1., 0.1));
    }
}
#[test]
fn a_knot_with_a_concave_end_says_to_split() {
    // The whole front cap of the polygonal handle and the four uprights of its tips: three
    // edges meet at each tip (the clip's work), and the inner arc's concave corners are the
    // strips'. The clip refuses, and the message says to split the selection.
    let handle = polygon_handle();
    let mut ids = edges_where(&handle, front(0.1));
    for (x, y) in [(0.37, 0.82), (0.37, 0.2), (0.37, 0.32), (0.37, 0.7)] {
        ids.push(edge_at(&handle, at(x, y, 0.05), at(x, y, -0.05)));
    }
    let refusal = refused(&handle, Mode::Edge, &ids, 0.01, 2);
    assert_eq!(refusal.message, MIXED);
    let inner = edges_where(&handle, |a, b| {
        front(0.1)(a, b) && r_c(a) < 0.24 && r_c(b) < 0.24
    });
    assert!(
        refusal.component.is_some_and(|c| inner.contains(&c)),
        "{:?}",
        refusal.component
    );
    assert_eq!((refusal.reached, refusal.clears), (None, None));
}
#[test]
fn an_end_no_width_closes_says_so() {
    // A cap edge ending on the bottom of a sharp V notch (36.9°): the plane of its step fails
    // at every width, so the refusal does not say to reduce it (desvios.md 3.13).
    let notch = |bottom: f32| {
        plate(
            &[
                (-0.5, -0.5, true),
                (0.5, -0.5, true),
                (0.5, 0.5, true),
                (0.1, 0.5, true),
                (0., bottom, true),
                (-0.1, 0.5, true),
                (-0.5, 0.5, true),
            ],
            1,
            0.1,
        )
    };
    let sharp = notch(0.2);
    let into_sharp = edge_at(&sharp, at(0.1, 0.5, 0.05), at(0., 0.2, 0.05));
    for width in [0.1, 0.01, 0.001] {
        let refusal = refused(&sharp, Mode::Edge, &[into_sharp], width, 2);
        assert_eq!(refusal.message, NO_WIDTH, "{width}");
        assert_eq!(refusal.component, Some(into_sharp));
        assert_eq!((refusal.clears, refusal.fits), (None, None));
    }
    // Under the least distance the bevel keeps (1.4e-4 here), a wider notch that rounds at
    // 0.001 says the width is too small.
    let wide = notch(0.4);
    let into_wide = edge_at(&wide, at(0.1, 0.5, 0.05), at(0., 0.4, 0.05));
    rounds(&wide, Mode::Edge, &[into_wide], 0.001, 2);
    for (mesh, edge) in [(&sharp, into_sharp), (&wide, into_wide)] {
        let refusal = refused(mesh, Mode::Edge, &[edge], 0.0001, 2);
        assert_eq!(refusal.message, SMALL);
    }
}
#[test]
fn every_offered_width_passes() {
    // Each refusal for width offers one that rounds, or is refused for something else.
    let handle = plate(&SMOOTH_C, 3, 0.1);
    let polygon = polygon_handle();
    let l = plate(&L_PLATE, 1, 0.1);
    let chamfered = plate(&CHAMFERED, 1, 0.2);
    let cube = cube();
    let cylinder = primitives::generate(Primitive::Cylinder, 32, Parameters::default()).unwrap();
    let rim = edges_where(&cylinder, |a, b| {
        (a.y - 0.5).abs() < 1e-5
            && (b.y - 0.5).abs() < 1e-5
            && Vec2::new(a.x, a.z).length() > 0.499
            && Vec2::new(b.x, b.z).length() > 0.499
    });
    let top_of_cube = |z: f32| edge_at(&cube, at(-0.5, 0.5, z), at(0.5, 0.5, z));
    let cases: Vec<(&EditableMesh, Vec<u32>, f32, u32)> = vec![
        (&handle, edges_where(&handle, front(0.1)), 0.1, 1),
        (
            &handle,
            edges_where(&handle, |a, b| {
                front(0.1)(a, b) && r_c(a) > 0.24 && r_c(b) > 0.24
            }),
            0.08,
            2,
        ),
        (
            &polygon,
            edges_where(&polygon, |a, b| {
                front(0.1)(a, b) && r_c(a) < 0.24 && r_c(b) < 0.24
            }),
            0.08,
            1,
        ),
        (
            &l,
            vec![edge_at(&l, at(0.6, 0.2, 0.05), at(0.2, 0.2, 0.05))],
            0.25,
            1,
        ),
        (
            &chamfered,
            vec![edge_at(&chamfered, at(0.9, 1., 0.1), at(0., 1., 0.1))],
            0.25,
            2,
        ),
        (&cube, vec![top_of_cube(0.5), top_of_cube(-0.5)], 0.5, 2),
        (&cylinder, rim.clone(), 0.3, 1),
        (&cylinder, rim[..1].to_vec(), 0.2, 2),
    ];
    let mut offers = 0;
    for (mesh, ids, width, segments) in cases {
        let Err(refusal) = bevel::apply_detailed(
            mesh,
            &selection(Mode::Edge, ids.clone()),
            width,
            segments,
            None,
        ) else {
            continue;
        };
        let Some(fits) = offered(&refusal) else {
            continue;
        };
        offers += 1;
        assert!(fits < width, "{}: {fits}", refusal.message);
        if let Err(again) = bevel::apply(mesh, &selection(Mode::Edge, ids), fits, segments) {
            assert!(
                !again.starts_with("Largura excessiva") && again != REACH,
                "{} → {fits}: {again}",
                refusal.message
            );
        }
    }
    assert!(offers > 0);
}
#[test]
fn tiny_end_faces_stay_flat() {
    // Ends a few ten-thousandths wide near coordinates of 0.5 to 1: their faces are flat for
    // the piece (desenho.md, V4). The triangulation measures flatness against the face itself:
    // a closing face 0.0005 across in a plane square to the axes keeps exact f32 coordinates
    // and is flat for it too, but one in a turned plane (C8a turns 0.2°) is off its plane by the
    // f32 rounding of its corners, about 6e-8 near 1, more than 1e-5 of its size, and reads as
    // folded. Only that face does (desvios.md, etapa 3).
    let l = plate(&L_PLATE, 1, 0.1);
    let arm = edge_at(&l, at(0.6, 0.2, 0.05), at(0.2, 0.2, 0.05));
    let (square, d) = nearly_flat(true);
    let edge = edge_at(&square, at(1., 1., 0.1), at(0.5, 1. + d, 0.1));
    for (mesh, ids, turned) in [(&l, [arm], false), (&square, [edge], true)] {
        let out = rounds(mesh, Mode::Edge, &ids, 0.0005, 3);
        clean(&out.mesh);
        let folded: Vec<u32> = out
            .new_faces
            .iter()
            .copied()
            .filter(|f| out.mesh.prepared().folded.contains(f))
            .collect();
        let closing = *out.new_faces.last().unwrap();
        assert_eq!(out.mesh.face(closing).unwrap().corners.len(), 5);
        if turned {
            assert!(folded.is_empty() || folded == [closing], "{folded:?}");
        } else {
            assert!(folded.is_empty(), "{folded:?}");
        }
    }
}
#[test]
fn ids_selection_and_through() {
    let cube = cube();
    let edge = edges_where(&cube, |a, b| {
        a.x == 0.5 && a.z == 0.5 && b.x == 0.5 && b.z == 0.5
    })[0];
    let l = plate(&L_PLATE, 1, 0.1);
    let arm = edge_at(&l, at(0.6, 0.2, 0.05), at(0.2, 0.2, 0.05));
    for (mesh, id, width, closing) in [(&cube, edge, 0.05, None), (&l, arm, 0.02, Some(0.2))] {
        let mut through = selection(Mode::Edge, vec![id]);
        through.through = true;
        let out = bevel::apply(mesh, &through, width, 3).unwrap();
        // I10: the new faces come out selected, and `through` stays.
        assert_eq!(
            out.selection,
            Selection {
                mode: Mode::Face,
                ids: out.new_faces.clone(),
                through: true,
            }
        );
        // I4: every old face keeps its id and its place; the new ones have fresh ids.
        let old = mesh.data();
        let new = out.mesh.data();
        for (i, face) in old.faces.iter().enumerate() {
            assert_eq!(new.faces[i].id, face.id);
        }
        // I5: `new_faces` in the order of `data.faces`.
        let added: Vec<u32> = new.faces[old.faces.len()..].iter().map(|f| f.id).collect();
        assert_eq!(added, out.new_faces);
        // Desenho 4.1: the strips first, k = 0..s-1, so `new_faces[1]` is strip 1 (the native
        // painting QA paints it): quads with two sides along the edge, each one beside the
        // next.
        let [a, b] = mesh
            .data()
            .edges
            .iter()
            .find(|e| e.id == id)
            .unwrap()
            .vertices
            .map(|v| mesh.position(v).unwrap());
        let along = (b - a).normalize();
        let corners = |face: u32| -> Vec<u32> {
            out.mesh
                .face(face)
                .unwrap()
                .corners
                .iter()
                .map(|c| c.vertex)
                .collect()
        };
        for (k, &face) in out.new_faces[..3].iter().enumerate() {
            let c = corners(face);
            assert_eq!(c.len(), 4, "strip {k}");
            let parallel = (0..4)
                .filter(|&i| {
                    let side = out.mesh.position(c[(i + 1) % 4]).unwrap()
                        - out.mesh.position(c[i]).unwrap();
                    side.normalize().cross(along).length() < 1e-4
                })
                .count();
            assert_eq!(parallel, 2, "strip {k}");
            if k > 0 {
                let before = corners(out.new_faces[k - 1]);
                assert_eq!(c.iter().filter(|v| before.contains(v)).count(), 2);
            }
        }
        // Then the closing faces: on C3, the P one at the concave corner, in x = 0.2.
        if let Some(x) = closing {
            assert_eq!(out.new_faces.len(), 4);
            let last = corners(out.new_faces[3]);
            assert!(
                last.iter()
                    .all(|&v| (out.mesh.position(v).unwrap().x - x).abs() < 1e-5)
            );
        }
        let highest = old
            .vertices
            .iter()
            .map(|v| v.id)
            .chain(old.edges.iter().map(|e| e.id))
            .chain(old.faces.iter().map(|f| f.id))
            .max()
            .unwrap();
        assert!(added.iter().all(|&f| f > highest));
        assert!(
            new.vertices
                .iter()
                .filter(|v| mesh.position(v.id).is_none())
                .all(|v| v.id > highest)
        );
        // An edge whose two vertices stay, still a side of a face, keeps its id.
        for e in &new.edges {
            if let Some(before) = old
                .edges
                .iter()
                .find(|b| pair(b.vertices) == pair(e.vertices))
            {
                assert_eq!(e.id, before.id);
            }
        }
    }
    // G13: the segments go from 1 to 16.
    for segments in [0, 17] {
        let refusal = refused(&cube, Mode::Edge, &[edge], 0.05, segments);
        assert_eq!(
            refusal.message,
            "Use largura positiva e de 1 a 16 segmentos."
        );
    }
}
#[test]
fn the_same_bevel_twice_is_byte_equal() {
    let handle = polygon_handle();
    let all = edges_where(&handle, front(0.1));
    let cylinder = primitives::generate(Primitive::Cylinder, 32, Parameters::default()).unwrap();
    let rim = edges_where(&cylinder, |a, b| {
        (a.y - 0.5).abs() < 1e-5
            && (b.y - 0.5).abs() < 1e-5
            && Vec2::new(a.x, a.z).length() > 0.499
            && Vec2::new(b.x, b.z).length() > 0.499
    });
    // With sectors: the cap cut by the knife, and the floor of squares.
    let knifed = knife_split_handle();
    let cut = edge_at(&knifed, at(0.65, 0.51, 0.05), at(0.529, 0.415, 0.05));
    let mut outline = edges_where(&knifed, front(0.1));
    outline.retain(|&e| e != cut);
    assert_eq!(outline.len(), 18);
    let floor = floor_of_squares();
    let uprights = block_edges(&floor, 0.5, 0.75);
    for (mesh, ids, width, segments) in [
        (&handle, all, 0.02, 2),
        (&cylinder, rim, 0.05, 3),
        (&knifed, outline, 0.02, 3),
        (&floor, uprights, 0.05, 3),
    ] {
        let first = rounds(mesh, Mode::Edge, &ids, width, segments);
        let second = rounds(mesh, Mode::Edge, &ids, width, segments);
        assert_eq!(
            serde_json::to_vec(&first.mesh).unwrap(),
            serde_json::to_vec(&second.mesh).unwrap()
        );
        assert_eq!(first.new_faces, second.new_faces);
    }
}

#[test]
fn every_bevel_of_the_pieces_is_clean_or_offers_what_passes() {
    // Every edge alone, every pair of edges at one vertex and the front outline of the pieces of
    // casos.md, at four widths and two segment counts, by either path: what rounds is clean, and
    // a width a refusal says was checked rounds. (That the strips never meet the safety net is
    // checked in `bevel::tests`, where the route can be read.)
    let pieces = [
        cube(),
        plate(&L_PLATE, 1, 0.1),
        plate(&CHAMFERED, 1, 0.2),
        polygon_handle(),
        plate(&SMOOTH_C, 2, 0.1),
        nearly_flat(true).0,
        nearly_flat(false).0,
        primitives::generate(Primitive::Cylinder, 16, Parameters::default()).unwrap(),
        // Corners of 5.7° and 4.6°, whose folded edges the piece already has.
        plate(&[(0., 0., true), (1., 0., true), (0., 0.1, true)], 1, 0.1),
        plate(
            &[
                (0., 0., true),
                (1., 0., true),
                (0., 4.6f32.to_radians().tan(), true),
            ],
            1,
            0.1,
        ),
        // Sectors: the caps of a tube, the floor around a risen block and a floor of squares,
        // caps in rings, a cap cut by the knife, a square cut a little off its diagonal and a
        // cube cut by a loop.
        primitives::generate(Primitive::Tube, 8, Parameters::default()).unwrap(),
        risen_block(),
        floor_of_squares(),
        ringed(&CHAMFERED, 0.2),
        knife_split_handle(),
        knife_to_top(
            &plate(
                &[
                    (0., 0., true),
                    (1., 0., true),
                    (1., 1., true),
                    (0., 1., true),
                ],
                1,
                0.2,
            ),
            0.2,
            at(0., 0., 0.1),
            [0., 1.],
            0.998,
        ),
        {
            let cube = cube();
            let edge = edge_at(&cube, at(-0.5, 0.5, 0.5), at(0.5, 0.5, 0.5));
            cuts::loop_cut(&cube, edge, 1, 0.).unwrap().output.mesh
        },
    ];
    let mut rounded = 0;
    let mut failures = Vec::new();
    for mesh in &pieces {
        let edges: Vec<u32> = mesh.data().edges.iter().map(|e| e.id).collect();
        let mut selections: Vec<Vec<u32>> = edges.iter().map(|&e| vec![e]).collect();
        for (i, &a) in edges.iter().enumerate() {
            for &b in &edges[i + 1..] {
                let [ea, eb] = [a, b].map(|e| mesh.edge(e).unwrap().vertices);
                if ea.iter().any(|v| eb.contains(v)) {
                    selections.push(vec![a, b]);
                }
            }
        }
        let thickness = mesh.prepared().bounds.unwrap().1.z;
        selections.push(edges_where(mesh, front(thickness * 2.)));
        for ids in &selections {
            for width in [0.004, 0.02, 0.07, 0.3] {
                for segments in [1, 3] {
                    let s = selection(Mode::Edge, ids.clone());
                    match bevel::apply_detailed(mesh, &s, width, segments, None) {
                        Ok(out) => {
                            rounded += 1;
                            let euler = euler(mesh);
                            let check =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    clean_but_split_from(mesh, &out.mesh, euler)
                                }));
                            if !matches!(check, Ok(0)) {
                                failures.push(format!("{ids:?} at {width}/{segments}: unclean"));
                            }
                        }
                        Err(refusal) => {
                            if let Some(fits) = refusal.fits
                                && bevel::apply(mesh, &s, fits, segments).is_err()
                            {
                                failures.push(format!(
                                    "{ids:?} at {width}/{segments}: {fits} offered, refused"
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(rounded > 1000, "{rounded}");
    assert!(
        failures.is_empty(),
        "{}\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// Stage 4: sectors, for ends whose fan has a flat edge.

#[test]
fn knife_split_caps_round_like_whole_caps() {
    // The polygonal handle with its front cap cut in two from (0.65; 0.51) to (0.529; 0.415),
    // off the bisector of either corner: the counts of C2a, C2b and C2c, plus one vertex
    // where the new border crosses that cut at each of its ends the selection welds. (A cut
    // along the bisector would end on the cap's leg itself, and add nothing.)
    let whole = polygon_handle();
    let handle = knife_split_handle();
    assert_eq!(delta(&whole, &handle), (0, 1));
    // The cut itself is an edge of the cap, not of the outline.
    let cut = edge_at(&handle, at(0.65, 0.51, 0.05), at(0.529, 0.415, 0.05));
    let outline = |rule: &dyn Fn(Vec3, Vec3) -> bool| -> Vec<u32> {
        edges_where(&handle, |a, b| front(0.1)(a, b) && rule(a, b))
            .into_iter()
            .filter(|&e| e != cut)
            .collect()
    };
    let outer = outline(&|a, b| r_c(a) > 0.24 && r_c(b) > 0.24);
    let inner = outline(&|a, b| r_c(a) < 0.24 && r_c(b) < 0.24);
    let all = outline(&|_, _| true);
    assert_eq!((outer.len(), inner.len(), all.len()), (8, 8, 18));
    for (width, segments) in [(0.02, 2), (0.01, 1), (0.002, 1)] {
        let s = segments as isize;
        rounds_to(&handle, &outer, width, segments, (9 * s + 1, 8 * s));
        rounds_to(&handle, &inner, width, segments, (9 * s + 1, 8 * s));
        rounds_to(&handle, &all, width, segments, (18 * s + 2, 18 * s));
    }
    // Caps in rings: at each corner of the outline a flat edge runs in toward the middle,
    // between two quads of the cap. The top edge slides at both ends (T T), and the strip on
    // the cap crosses that flat edge at each: one point more an end.
    let rings = ringed(&CHAMFERED, 0.2);
    let top = edge_at(&rings, at(0.9, 1., 0.1), at(0., 1., 0.1));
    for (width, segments) in [(0.05, 1), (0.05, 3), (0.002, 2)] {
        let s = segments as isize;
        let out = rounds_to(&rings, &[top], width, segments, (2 * s + 2, s));
        // The strip along the cap has the two crossings on its long side.
        let corners: Vec<usize> = out
            .new_faces
            .iter()
            .map(|&f| out.mesh.face(f).unwrap().corners.len())
            .collect();
        assert_eq!(
            corners.iter().filter(|&&c| c == 6).count(),
            1,
            "{corners:?}"
        );
        assert!(corners.iter().all(|&c| c == 4 || c == 6), "{corners:?}");
    }
}

/// The shortest edge of `after` that `before` does not have, by its two vertices.
fn shortest_new_edge(before: &EditableMesh, after: &EditableMesh) -> f32 {
    let key = |e: &Edge| {
        let [a, b] = e.vertices;
        (a.min(b), a.max(b))
    };
    let old: std::collections::HashSet<(u32, u32)> = before.data().edges.iter().map(key).collect();
    after
        .data()
        .edges
        .iter()
        .filter(|e| !old.contains(&key(e)))
        .map(|e| {
            let [a, b] = e.vertices.map(|v| after.position(v).unwrap());
            a.distance(b)
        })
        .fold(f32::INFINITY, f32::min)
}
/// Rounds `ids` clean and with no new edge shorter than the gap the bevel keeps (ten times its
/// tolerance, 1e-5 of the piece's size): the result.
fn rounds_apart(mesh: &EditableMesh, ids: &[u32], width: f32, segments: u32) -> Output {
    let out = rounds(mesh, Mode::Edge, ids, width, segments);
    clean_with_euler(&out.mesh, euler(mesh));
    let shortest = shortest_new_edge(mesh, &out.mesh);
    let gap = 1e-4 * scale(mesh);
    assert!(
        shortest >= gap * 0.999,
        "{} edges at {width}/{segments}: a new edge of {shortest}, under {gap}",
        ids.len()
    );
    out
}
/// The front cap of `mesh` (a plate `thickness` thick) cut from the vertex at `from` to the
/// point at `x` on its edge from `left` to `right`, both at y = 1.
fn knife_to_top(
    mesh: &EditableMesh,
    thickness: f32,
    from: Vec3,
    [left, right]: [f32; 2],
    x: f32,
) -> EditableMesh {
    let z = thickness / 2.;
    let cap = mesh
        .data()
        .faces
        .iter()
        .find(|f| {
            f.corners
                .iter()
                .all(|c| (mesh.position(c.vertex).unwrap().z - z).abs() < 1e-5)
        })
        .unwrap()
        .id;
    let start = {
        let v = vertex_at(mesh, from);
        let f = mesh.face(cap).unwrap();
        let k = f.corners.iter().position(|c| c.vertex == v).unwrap();
        let next = f.corners[(k + 1) % f.corners.len()].vertex;
        let edge = edge_at(mesh, from, mesh.position(next).unwrap());
        let factor = if mesh.edge(edge).unwrap().vertices[0] == v {
            0.
        } else {
            1.
        };
        Point { edge, factor }
    };
    let top = edge_at(mesh, at(left, 1., z), at(right, 1., z));
    let [a, b] = mesh
        .edge(top)
        .unwrap()
        .vertices
        .map(|v| mesh.position(v).unwrap());
    let factor = (x - a.x) / (b.x - a.x);
    cuts::knife(
        mesh,
        &[Segment {
            face: cap,
            from: start,
            to: Point { edge: top, factor },
        }],
    )
    .unwrap()
    .output
    .mesh
}

// Stage 4 review: a passive edge a hair off a point of the section ends on it.

#[test]
fn a_flat_edge_beside_a_point_of_the_section_ends_on_it() {
    // The unit square with its front cap cut from the corner (0; 0) to (1 − ε; 1), about ε/2
    // off the corner's bisector: the cut passes a little beside the middle of the upright's
    // arc and beside the leg of the join of the two front edges. It ends on them, at every
    // width, and the counts are the uncut plate's.
    let square = [
        (0., 0., true),
        (1., 0., true),
        (1., 1., true),
        (0., 1., true),
    ];
    let whole = plate(&square, 1, 0.2);
    let upright = |m: &EditableMesh| edge_at(m, at(0., 0., 0.1), at(0., 0., -0.1));
    let pair = |m: &EditableMesh| {
        vec![
            edge_at(m, at(0., 0., 0.1), at(1., 0., 0.1)),
            edge_at(m, at(0., 0., 0.1), at(0., 1., 0.1)),
        ]
    };
    for eps in [2e-5f32, 2e-4, 2e-3] {
        let cut = knife_to_top(&whole, 0.2, at(0., 0., 0.1), [0., 1.], 1. - eps);
        for segments in [2, 4] {
            let out = rounds_apart(&cut, &[upright(&cut)], 0.05, segments);
            let plain = rounds(&whole, Mode::Edge, &[upright(&whole)], 0.05, segments);
            assert_eq!(
                delta(&cut, &out.mesh),
                delta(&whole, &plain.mesh),
                "{eps}/{segments}"
            );
        }
        for segments in [1, 2] {
            let out = rounds_apart(&cut, &pair(&cut), 0.05, segments);
            let plain = rounds(&whole, Mode::Edge, &pair(&whole), 0.05, segments);
            assert_eq!(
                delta(&cut, &out.mesh),
                delta(&whole, &plain.mesh),
                "{eps}/{segments}"
            );
        }
    }
    // A step: the outline turns in 0.57° at (0; 0), and the cut from there toward (0.001; 1)
    // runs 0.06° off the step's perpendicular leg.
    let notch = [
        (-1., -0.01, true),
        (0., 0., true),
        (1., 0., true),
        (1., 1., true),
        (-1., 1., true),
    ];
    let whole = plate(&notch, 1, 0.2);
    let cut = knife_to_top(&whole, 0.2, at(0., 0., 0.1), [-1., 1.], 0.001);
    for segments in [1, 3] {
        let edge = |m: &EditableMesh| edge_at(m, at(0., 0., 0.1), at(1., 0., 0.1));
        let out = rounds_apart(&cut, &[edge(&cut)], 0.05, segments);
        let plain = rounds(&whole, Mode::Edge, &[edge(&whole)], 0.05, segments);
        assert_eq!(
            delta(&cut, &out.mesh),
            delta(&whole, &plain.mesh),
            "{segments}"
        );
    }
    // G5 with the inner end of the radial edge in each cap moved along the cap: the middle of
    // the arc stays on that edge, which ends there, as without the move.
    let tube = primitives::generate(Primitive::Tube, 8, Parameters::default()).unwrap();
    let upright = edges_where(&tube, |a, b| {
        (a.y - b.y).abs() > 0.9 && a.x.hypot(a.z) > 0.49
    })[0];
    let tops = tube.edge(upright).unwrap().vertices;
    for by in [2e-6f32, 1e-4, 1e-3] {
        let mut data = tube.data().clone();
        for top in tops {
            let outer = tube.position(top).unwrap();
            let inner = tube
                .data()
                .edges
                .iter()
                .filter(|e| e.vertices.contains(&top))
                .map(|e| e.vertices[usize::from(e.vertices[0] == top)])
                .find(|&v| {
                    let p = tube.position(v).unwrap();
                    (p.y - outer.y).abs() < 1e-5 && p.x.hypot(p.z) < 0.49
                })
                .unwrap();
            let vertex = data.vertices.iter_mut().find(|v| v.id == inner).unwrap();
            let p = Vec3::from(vertex.position);
            let along = Vec3::new(-p.z, 0., p.x).normalize();
            vertex.position = (p + along * by).to_array();
        }
        let moved = EditableMesh::new(data).unwrap();
        for width in [0.02, 0.05, 0.2] {
            let out = rounds_apart(&moved, &[upright], width, 4);
            if by <= 1e-4 {
                assert_eq!(delta(&moved, &out.mesh), (8, 4), "{by} at {width}");
            }
        }
    }
}

#[test]
fn an_edge_a_loop_cut_split_rounds_whole() {
    // The top front edge of the cube cut in two by a loop: both halves weld at the cut,
    // square to the edge, and the vertex there goes. The loop's edges end on the points of
    // the section on the two faces, and the result is the uncut edge's, with the loop.
    let cube = cube();
    let edge = edge_at(&cube, at(-0.5, 0.5, 0.5), at(0.5, 0.5, 0.5));
    let cut = cuts::loop_cut(&cube, edge, 1, 0.).unwrap().output.mesh;
    let halves = vec![
        edge_at(&cut, at(-0.5, 0.5, 0.5), at(0., 0.5, 0.5)),
        edge_at(&cut, at(0., 0.5, 0.5), at(0.5, 0.5, 0.5)),
    ];
    for (width, segments) in [(0.1f32, 2u32), (0.05, 1), (0.02, 2), (0.4, 3)] {
        let s = segments as isize;
        let out = rounds_apart(&cut, &halves, width, segments);
        assert_eq!(delta(&cut, &out.mesh), (3 * s, 2 * s), "{width}/{segments}");
        let whole = rounds(&cube, Mode::Edge, &[edge], width, segments);
        let lost = volume64(&cut) - volume64(&out.mesh);
        let expected = volume64(&cube) - volume64(&whole.mesh);
        assert!(
            (lost - expected).abs() < 1e-6,
            "{width}/{segments}: {lost} {expected}"
        );
    }
    // The whole top loop, its front and back edges in two: four joins and two welds in line.
    let rim = |a: f32, b: f32| (a - b).abs() < 1e-5 && (a.abs() - 0.5).abs() < 1e-5;
    let top = edges_where(&cut, |a, b| {
        (a.y - 0.5).abs() < 1e-5 && (b.y - 0.5).abs() < 1e-5 && (rim(a.x, b.x) || rim(a.z, b.z))
    });
    assert_eq!(top.len(), 6);
    for segments in [1u32, 3] {
        let s = segments as isize;
        let out = rounds_apart(&cut, &top, 0.1, segments);
        assert_eq!(delta(&cut, &out.mesh), (6 * s, 6 * s), "{segments}");
    }
    // A width past the room the loop's edges have along the faces is refused with what fits.
    let refusal = refused(&cut, Mode::Edge, &halves, 1.2, 2);
    let fits = offered(&refusal).expect("a width that passes");
    assert!(fits < 1.2, "{}", refusal.message);
    rounds_apart(&cut, &halves, fits, 2);
}

// Stage 5: the plan for the card and the agents.

fn plan(mesh: &EditableMesh, ids: &[u32], width: f32, segments: u32) -> bevel::Plan {
    bevel::plan(
        mesh,
        &selection(Mode::Edge, ids.to_vec()),
        width,
        segments,
        None,
    )
    .unwrap_or_else(|r| panic!("{} ids at {width}/{segments}: {}", ids.len(), r.message))
}
/// Whether `ids` round at `width`.
fn takes(mesh: &EditableMesh, ids: &[u32], width: f32, segments: u32) -> bool {
    bevel::apply_detailed(
        mesh,
        &selection(Mode::Edge, ids.to_vec()),
        width,
        segments,
        None,
    )
    .is_ok()
}

/// C1d with 2 segments a span: `plan()` reports the step at 0.02 (the slide passes the end
/// of the neighbour) and none at 0.018; the `max_width` of C9a and of C6a (32 sides) rounds,
/// and a little above it does not.
#[test]
fn plan_reports_steps_and_the_widest_width() {
    let handle = plate(&SMOOTH_C, 2, 0.1);
    let tip = at(0.37, 0.2, 0.05);
    let one = edges_where(&handle, |a, b| {
        front(0.1)(a, b)
            && ((a.distance(tip) < 1e-4 && r_c(b) > 0.24)
                || (b.distance(tip) < 1e-4 && r_c(a) > 0.24))
    });
    let [a, b] = handle.edge(one[0]).unwrap().vertices;
    let far = if handle.position(a).unwrap().distance(tip) < 1e-4 {
        b
    } else {
        a
    };
    let beyond = handle.position(far).unwrap();
    let neighbour = edges_where(&handle, |a, b| {
        front(0.1)(a, b) && (a.distance(beyond) < 1e-6 || b.distance(beyond) < 1e-6)
    })
    .into_iter()
    .find(|&e| e != one[0])
    .unwrap();
    let stepped = plan(&handle, &one, 0.02, 1);
    assert_eq!(stepped.route, bevel::Route::Strips);
    assert_eq!(
        stepped.steps,
        vec![bevel::Step {
            edge: one[0],
            vertex: far,
            why: bevel::StepWhy::SlideTooLong(neighbour),
        }]
    );
    rounds_to(&handle, &one, 0.02, 1, (3, 2));
    let slid = plan(&handle, &one, 0.018, 1);
    assert!(slid.steps.is_empty(), "{slid:?}");
    rounds_to(&handle, &one, 0.018, 1, (2, 1));
    // The widest width is the same whatever width is asked, past it too.
    assert_eq!(slid.max_width, stepped.max_width);
    assert_eq!(plan(&handle, &one, 0.5, 1).max_width, stepped.max_width);
    // A step for a neighbour that goes on nearly straight (C8a) and for one that turns in (C3).
    let (square, d) = nearly_flat(true);
    let half = edge_at(&square, at(1., 1., 0.1), at(0.5, 1. + d, 0.1));
    assert_eq!(
        plan(&square, &[half], 0.02, 2).steps,
        vec![bevel::Step {
            edge: half,
            vertex: vertex_at(&square, at(0.5, 1. + d, 0.1)),
            why: bevel::StepWhy::NearlyStraight,
        }]
    );
    let l = plate(&L_PLATE, 1, 0.1);
    let arm = edge_at(&l, at(0.6, 0.2, 0.05), at(0.2, 0.2, 0.05));
    assert_eq!(
        plan(&l, &[arm], 0.02, 1).steps,
        vec![bevel::Step {
            edge: arm,
            vertex: vertex_at(&l, at(0.2, 0.2, 0.05)),
            why: bevel::StepWhy::TurnsIn,
        }]
    );
    // The widest width rounds clean, and one more in its last decimal does not: C9a (a step
    // past 0.1, up to the thickness), C6a and C1d (a step past 0.018, up to the thickness).
    let chamfered = plate(&CHAMFERED, 1, 0.2);
    let top = edge_at(&chamfered, at(0.9, 1., 0.1), at(0., 1., 0.1));
    let cylinder = primitives::generate(Primitive::Cylinder, 32, Parameters::default()).unwrap();
    let rim = rim_of(&cylinder);
    for (mesh, ids, segments, expected) in [
        (&chamfered, vec![top], 2, 0.1998),
        (&cylinder, rim.clone(), 1, 0.4967),
        (&cylinder, rim, 3, 0.4967),
        (&handle, one, 1, 0.0999),
    ] {
        let widest = plan(mesh, &ids, 0.05, segments).max_width.unwrap();
        assert_eq!(widest, expected, "{} edges/{segments}", ids.len());
        clean(&rounds(mesh, Mode::Edge, &ids, widest, segments).mesh);
        assert!(!takes(mesh, &ids, widest + 1e-4, segments), "{widest}");
    }
    // By the clip, the estimate of its rule of 45 %, as its refusal shows it.
    let cube = cube();
    let corner = vertex_at(&cube, Vec3::splat(0.5));
    let clipped = bevel::plan(&cube, &selection(Mode::Vertex, vec![corner]), 0.1, 2, None).unwrap();
    assert_eq!(clipped.route, bevel::Route::Cuts);
    assert!(clipped.steps.is_empty());
    assert_eq!(clipped.max_width, Some(0.4499));
    // The plan refuses what no width changes, as the bevel does.
    let refusal =
        bevel::plan(&cube, &selection(Mode::Vertex, vec![corner]), 0., 2, None).unwrap_err();
    assert_eq!(
        refusal.message,
        "Use largura positiva e de 1 a 16 segmentos."
    );
    assert!(!clipped.stopped);
}
/// The plan stops searching for the widest width once it has run for its limit, and still
/// tells the route and the steps; the bevel that notes its steps tells the same ones as the
/// plan, without that search.
#[test]
fn plan_stops_its_search_at_the_limit() {
    let l = plate(&L_PLATE, 1, 0.1);
    let arm = edge_at(&l, at(0.6, 0.2, 0.05), at(0.2, 0.2, 0.05));
    let arm_only = selection(Mode::Edge, vec![arm]);
    let whole = bevel::plan(&l, &arm_only, 0.02, 1, None).unwrap();
    assert!(!whole.stopped);
    assert!(whole.max_width.is_some(), "{whole:?}");
    let cut = bevel::plan(&l, &arm_only, 0.02, 1, Some(Duration::ZERO)).unwrap();
    assert!(cut.stopped);
    assert_eq!(cut.max_width, None);
    assert_eq!((cut.route, &cut.steps), (whole.route, &whole.steps));
    let (output, steps) = bevel::apply_with_steps(&l, &arm_only, 0.02, 1, None).unwrap();
    assert_eq!(steps, whole.steps);
    assert_eq!(
        output.mesh.data(),
        bevel::apply_detailed(&l, &arm_only, 0.02, 1, None)
            .unwrap()
            .mesh
            .data()
    );
}
/// The edges of the top rim of a cylinder.
fn rim_of(cylinder: &EditableMesh) -> Vec<u32> {
    edges_where(cylinder, |a, b| {
        (a.y - 0.5).abs() < 1e-5
            && (b.y - 0.5).abs() < 1e-5
            && Vec2::new(a.x, a.z).length() > 0.499
            && Vec2::new(b.x, b.z).length() > 0.499
    })
}
/// On the smooth handle, `selection::along_curve` from one edge of the outer arc takes the
/// whole arc and stops at the tips; on the L it stops at the 90° corners. The arcs of the
/// smooth handle turn up to 30.4° outside and 36.6° inside at a sample with 3 segments a span,
/// 39.7° and 46.8° with 2, and its tips 86.2° to 91.3°: 30° stops short of the tips, 60° at
/// them.
#[test]
fn along_curve_takes_the_whole_arc() {
    let sorted = |mut ids: Vec<u32>| {
        ids.sort_unstable();
        ids
    };
    let grow = |mesh: &EditableMesh, ids: &[u32], turn: f32| {
        selection::along_curve(mesh, &selection(Mode::Edge, ids.to_vec()), turn)
    };
    for segments_a_span in [3, 2] {
        let handle = plate(&SMOOTH_C, segments_a_span, 0.1);
        let outer = edges_where(&handle, |a, b| {
            front(0.1)(a, b) && r_c(a) > 0.24 && r_c(b) > 0.24
        });
        let inner = edges_where(&handle, |a, b| {
            front(0.1)(a, b) && r_c(a) < 0.24 && r_c(b) < 0.24
        });
        for arc in [&outer, &inner] {
            for seed in [arc[0], arc[arc.len() / 2], arc[arc.len() - 1]] {
                let grown = grow(&handle, &[seed], 60.);
                assert_eq!(grown.mode, Mode::Edge);
                assert_eq!(grown.ids[0], seed);
                assert_eq!(sorted(grown.ids), sorted(arc.clone()), "{seed}");
                assert!(grow(&handle, &[seed], 30.).ids.len() < arc.len(), "{seed}");
            }
            // The whole arc rounds by strips, with no step.
            let n = arc.len() as isize;
            assert!(plan(&handle, arc, 0.02, 2).steps.is_empty());
            rounds_to(&handle, arc, 0.02, 2, ((n + 1) * 2, n * 2));
        }
    }
    // On the L, each edge of the outline is a curve of its own; the rim of a cylinder closes.
    let l = plate(&L_PLATE, 1, 0.1);
    for edge in edges_where(&l, front(0.1)) {
        assert_eq!(grow(&l, &[edge], 60.).ids, vec![edge]);
    }
    let cylinder = primitives::generate(Primitive::Cylinder, 32, Parameters::default()).unwrap();
    let rim = rim_of(&cylinder);
    assert_eq!(
        sorted(grow(&cylinder, &[rim[5]], 30.).ids),
        sorted(rim.clone())
    );
    // Never into a knot: the rim but one edge, with an upright edge at one end of the gap, does
    // not take the edge of the gap.
    let gap = cylinder.edge(rim[0]).unwrap().vertices;
    let upright = edges_where(&cylinder, |a, b| {
        (a.y - b.y).abs() > 0.9 && b.max(a).distance(cylinder.position(gap[0]).unwrap()) < 1e-6
    });
    assert_eq!(upright.len(), 1);
    let mut ids = rim[1..].to_vec();
    ids.extend(&upright);
    assert_eq!(grow(&cylinder, &ids, 30.).ids, ids);
    // Faces are left as they are.
    let faces = selection(Mode::Face, vec![cylinder.data().faces[0].id]);
    assert_eq!(selection::along_curve(&cylinder, &faces, 30.), faces);
}
