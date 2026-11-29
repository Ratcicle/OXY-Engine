//! Drawn curves: the line through clicked points, the mirrored half, and the plate and lathe
//! made of it. Expected counts come from the formulas, never from a run.
use glam::{Mat4, Vec2, Vec3};
use oxy_core::geometry::{
    EditableMesh, MAX_FACE_CORNERS,
    curve::{self, Built, Curve, Fill, Half, Lathe, Line, Plate, Point, Shape, Side},
    edit,
    selection::{Mode, Selection},
    solidify, uv,
};
use std::collections::{HashMap, HashSet};

fn smooth(x: f32, y: f32) -> Point {
    Point {
        at: Vec2::new(x, y),
        corner: false,
    }
}
fn corner(x: f32, y: f32) -> Point {
    Point {
        at: Vec2::new(x, y),
        corner: true,
    }
}
fn open(points: Vec<Point>, segments: u32) -> Curve {
    Curve {
        points,
        closed: false,
        segments,
        mirror: None,
    }
}
fn closed(points: Vec<Point>, segments: u32) -> Curve {
    Curve {
        closed: true,
        ..open(points, segments)
    }
}
/// The right half of a guitar body, from the neck joint down: two bouts and a waist.
fn guitar_half() -> Vec<Point> {
    vec![
        smooth(0., 0.25),
        smooth(0.07, 0.24),
        smooth(0.12, 0.18),
        smooth(0.11, 0.09),
        smooth(0.09, 0.03),
        smooth(0.13, -0.06),
        smooth(0.16, -0.15),
        smooth(0.11, -0.23),
        smooth(0., -0.25),
    ]
}
/// Seven clicks of the walkthrough: neck joint, shoulder, upper bout, waist, lower bout, its
/// turn and the bottom.
fn guitar_seven() -> Vec<Point> {
    vec![
        smooth(0., 0.25),
        smooth(0.08, 0.23),
        smooth(0.13, 0.13),
        smooth(0.09, 0.02),
        smooth(0.16, -0.12),
        smooth(0.11, -0.22),
        smooth(0., -0.25),
    ]
}
fn mirrored(points: Vec<Point>, segments: u32) -> Curve {
    Curve {
        mirror: Some(Line::Vertical),
        ..open(points, segments)
    }
}
fn plate(thickness: f32) -> Plate {
    Plate {
        thickness,
        side: Side::Center,
        smooth_walls: true,
        fill: Fill::Single,
    }
}
fn lathe(sides: u32) -> Lathe {
    Lathe {
        axis: Line::Vertical,
        sides,
        cap_first: false,
        cap_last: false,
        smooth: true,
    }
}
fn build(curve: &Curve, shape: Shape) -> Built {
    curve::build(curve, &shape, Mat4::IDENTITY).unwrap()
}
fn refusal(curve: &Curve, shape: Shape) -> String {
    curve::build(curve, &shape, Mat4::IDENTITY).unwrap_err()
}

/// Samples of a line from its clicked points: a span between two corners has one segment.
fn expected_samples(points: &[Point], closed: bool, segments: u32) -> usize {
    let n = points.len();
    let spans = if closed { n } else { n - 1 };
    let sum: usize = (0..spans)
        .map(|i| {
            if points[i].corner && points[(i + 1) % n].corner {
                1
            } else {
                segments as usize
            }
        })
        .sum();
    sum + usize::from(!closed)
}
fn counts(mesh: &EditableMesh) -> (usize, usize, usize) {
    let data = mesh.data();
    (data.vertices.len(), data.edges.len(), data.faces.len())
}
fn euler(mesh: &EditableMesh) -> isize {
    let (v, e, f) = counts(mesh);
    v as isize - e as isize + f as isize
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
/// Edges with one face, and the winding of every edge with two consistent.
fn boundary(mesh: &EditableMesh) -> Vec<[u32; 2]> {
    let mut open = Vec::new();
    for (i, e) in mesh.data().edges.iter().enumerate() {
        let uses = &mesh.prepared().incident_faces[i];
        match uses.len() {
            1 => open.push(e.vertices),
            2 => assert_ne!(
                mesh.data().faces[uses[0].0].corners[uses[0].1].vertex,
                mesh.data().faces[uses[1].0].corners[uses[1].1].vertex
            ),
            other => panic!("edge with {other} faces"),
        }
    }
    open
}
/// Whether `edges` form one loop.
fn one_loop(edges: &[[u32; 2]]) -> bool {
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    for [a, b] in edges {
        next.entry(*a).or_default().push(*b);
        next.entry(*b).or_default().push(*a);
    }
    if next.values().any(|n| n.len() != 2) {
        return false;
    }
    let start = edges[0][0];
    let (mut previous, mut at, mut steps) = (start, next[&start][0], 1);
    while at != start {
        let step = next[&at].iter().copied().find(|v| *v != previous).unwrap();
        (previous, at) = (at, step);
        steps += 1;
    }
    steps == edges.len()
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
fn uvs_in_image(mesh: &EditableMesh) {
    for face in &mesh.data().faces {
        for corner in &face.corners {
            let uv = Vec2::from(corner.uv);
            assert!(
                uv.cmpge(Vec2::ZERO).all() && uv.cmple(Vec2::ONE).all(),
                "{uv}"
            );
        }
        // With v growing down the image, a face that reads unmirrored turns the other way on
        // it, as the ready-made shapes do.
        let uvs: Vec<Vec2> = face.corners.iter().map(|c| Vec2::from(c.uv)).collect();
        assert!(curve::signed_area(&uvs) < 0., "face {} mirrored", face.id);
    }
    assert_eq!(uv::overlapping_faces(mesh, [256, 256]).unwrap(), []);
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
fn reflect(p: Vec2) -> Vec2 {
    Vec2::new(-p.x, p.y)
}

#[test]
fn clicked_points_are_samples_bit_for_bit() {
    let points = vec![
        smooth(0.013, 0.7),
        corner(0.31, 0.29),
        smooth(0.77, 0.41),
        smooth(0.5, 0.9),
    ];
    for closed in [false, true] {
        let samples = curve::sample(&points, closed, 5).unwrap();
        assert_eq!(samples.len(), expected_samples(&points, closed, 5));
        for point in &points {
            assert!(samples.iter().any(|s| s.to_array() == point.at.to_array()));
        }
    }
}
#[test]
fn sample_counts_follow_the_spans() {
    let points = vec![
        corner(0., 0.),
        corner(1., 0.),
        smooth(1.5, 0.5),
        corner(1., 1.),
        smooth(0., 1.2),
    ];
    for segments in [1, 2, 3, 16] {
        for closed in [false, true] {
            assert_eq!(
                curve::sample(&points, closed, segments).unwrap().len(),
                expected_samples(&points, closed, segments)
            );
        }
    }
    // One segment a span is the polygon of the clicked points.
    let polygon = curve::sample(&points, true, 1).unwrap();
    assert_eq!(polygon, points.iter().map(|p| p.at).collect::<Vec<_>>());
}
#[test]
fn a_span_between_two_corners_is_one_straight_edge() {
    let points = vec![corner(0., 0.), corner(1., 0.), corner(1., 1.)];
    let samples = curve::sample(&points, false, 6).unwrap();
    assert_eq!(samples, vec![Vec2::ZERO, Vec2::X, Vec2::ONE]);
}
#[test]
fn collinear_smooth_points_stay_on_their_line() {
    let points = vec![smooth(0., 0.), smooth(1., 2.), smooth(3., 6.)];
    for p in curve::sample(&points, false, 7).unwrap() {
        assert!((p.y - 2. * p.x).abs() < 1e-5, "{p}");
        assert!((-1e-5..=3. + 1e-5).contains(&p.x), "{p}");
    }
}
#[test]
fn a_square_of_smooth_points_rounds_inside_its_circle() {
    let points = vec![
        smooth(1., 0.),
        smooth(0., 1.),
        smooth(-1., 0.),
        smooth(0., -1.),
    ];
    let samples = curve::sample(&points, true, 4).unwrap();
    assert_eq!(samples.len(), 16);
    for p in &samples {
        assert!(p.length() <= 1. + 1e-5, "{p}");
        assert!(p.length() > 0.7, "{p}");
    }
    assert!(curve::crossings(&samples, true).is_empty());
    assert!(curve::signed_area(&samples) > 0.);
}
#[test]
fn samples_are_spaced_by_arc_length_within_each_span() {
    // Uneven spans: a long one beside short ones bunches points in uniform parameters.
    let points = vec![
        smooth(0., 0.),
        smooth(2., 0.2),
        smooth(2.2, 0.5),
        smooth(2.0, 1.5),
        smooth(0.3, 1.0),
    ];
    let segments = 6;
    let samples = curve::sample(&points, true, segments).unwrap();
    for span in samples.chunks(segments as usize).enumerate() {
        let (i, run) = span;
        let mut run = run.to_vec();
        run.push(samples[((i + 1) * segments as usize) % samples.len()]);
        let steps: Vec<f32> = run.windows(2).map(|w| w[0].distance(w[1])).collect();
        let mean = steps.iter().sum::<f32>() / steps.len() as f32;
        let (low, high) = steps
            .iter()
            .fold((f32::MAX, 0f32), |(l, h), s| (l.min(*s), h.max(*s)));
        assert!((high - low) / mean < 0.1, "span {i}: {steps:?}");
    }
}
#[test]
fn sampling_refusals() {
    let points = vec![smooth(0., 0.), smooth(1., 0.), smooth(1., 1e-7)];
    assert_eq!(
        curve::sample(&points, false, 3).unwrap_err(),
        "Dois pontos seguidos estão no mesmo lugar; tire um deles."
    );
    let points = vec![smooth(0., 0.), smooth(1., 0.)];
    for segments in [0, 17] {
        assert_eq!(
            curve::sample(&points, false, segments).unwrap_err(),
            "Segmentos por trecho vai de 1 a 16."
        );
    }
    let many: Vec<Point> = (0..=curve::MAX_POINTS)
        .map(|i| smooth(i as f32, (i % 2) as f32))
        .collect();
    assert_eq!(
        curve::full_points(&open(many, 1)).unwrap_err(),
        "A curva chegou a 256 pontos."
    );
}
#[test]
fn a_first_point_already_has_a_tolerance() {
    assert_eq!(curve::size(&[Vec2::new(3., 4.)]), curve::MIN_SIZE);
    assert_eq!(curve::size(&[Vec2::ZERO, Vec2::new(0.5, 2.)]), 2.);
}

#[test]
fn the_mirrored_half_is_symmetric_and_round_on_the_line() {
    let (points, closed) = curve::full_points(&mirrored(guitar_half(), 3)).unwrap();
    assert!(closed);
    assert_eq!(points.len(), 9 + 7);
    let samples = curve::sample(&points, true, 3).unwrap();
    for p in &samples {
        let image = reflect(*p);
        assert!(
            samples.iter().any(|q| q.distance(image) < 1e-5),
            "{p} has no mirror image"
        );
    }
    // At the neck joint and the bottom, both Suave on the line, the neighbouring samples are
    // images of each other: the tangent crosses the line square, with no kink.
    let k = samples.len();
    assert!(samples[1].distance(reflect(samples[k - 1])) < 1e-6);
    let bottom = 8 * 3;
    assert_eq!(samples[bottom], Vec2::new(0., -0.25));
    assert!(samples[bottom - 1].distance(reflect(samples[bottom + 1])) < 1e-6);
}
#[test]
fn mirrored_half_refusals() {
    let mut half = guitar_half();
    half[0].at.x = 0.01;
    assert_eq!(
        curve::full_points(&mirrored(half, 3)).unwrap_err(),
        "Na metade espelhada, o primeiro e o último ponto ficam na linha do meio."
    );
    let mut half = guitar_half();
    half[4].at.x = -0.05;
    assert_eq!(
        curve::full_points(&mirrored(half, 3)).unwrap_err(),
        "A metade passa para o outro lado da linha do meio; desenhe só de um lado."
    );
    let mut half = guitar_half();
    half[4].at.x = 0.;
    assert_eq!(
        curve::full_points(&mirrored(half, 3)).unwrap_err(),
        "A metade passa para o outro lado da linha do meio; desenhe só de um lado."
    );
    // A point out of range is invalid before it can widen the tolerance of the middle line.
    for x in [f32::INFINITY, f32::NAN, 2e6] {
        let half = vec![
            smooth(0., 1.),
            smooth(0.1, 0.5),
            smooth(x, 0.),
            smooth(0., -1.),
        ];
        assert_eq!(
            curve::full_points(&mirrored(half.clone(), 3)).unwrap_err(),
            "Um ponto da curva tem posição inválida."
        );
        assert_eq!(
            refusal(&mirrored(half, 3), Shape::Plate(plate(0.1))),
            "Um ponto da curva tem posição inválida."
        );
    }
    for half in [
        vec![smooth(0., 1.), smooth(0., 0.)],
        vec![smooth(0., 1.), smooth(0., 0.5), smooth(0., 0.)],
    ] {
        assert_eq!(
            curve::full_points(&mirrored(half, 3)).unwrap_err(),
            "Desenhe ao menos um ponto fora da linha do meio."
        );
    }
}
#[test]
fn a_mirrored_corner_stays_a_corner() {
    let mut half = guitar_half();
    half[4].corner = true;
    let (points, _) = curve::full_points(&mirrored(half, 3)).unwrap();
    let corners: Vec<Vec2> = points.iter().filter(|p| p.corner).map(|p| p.at).collect();
    assert_eq!(corners, vec![Vec2::new(0.09, 0.03), Vec2::new(-0.09, 0.03)]);
}

#[test]
fn crossings_find_where_the_line_crosses_or_touches_itself() {
    let eight = vec![
        Vec2::new(0., 0.),
        Vec2::new(1., 1.),
        Vec2::new(1., 0.),
        Vec2::new(0., 1.),
    ];
    assert_eq!(curve::crossings(&eight, true), vec![[0, 2]]);
    assert_eq!(curve::crossings(&eight, false), vec![[0, 2]]);
    // An open line has no segment back to its start.
    let z = vec![
        Vec2::new(0., 0.),
        Vec2::new(1., 0.),
        Vec2::new(0., 1.),
        Vec2::new(1., 1.),
    ];
    assert_eq!(curve::crossings(&z, true), vec![[1, 3]]);
    assert!(curve::crossings(&z, false).is_empty());
    let touching = vec![
        Vec2::new(0., 0.),
        Vec2::new(2., 0.),
        Vec2::new(2., 2.),
        Vec2::new(1., 0.),
        Vec2::new(0., 2.),
    ];
    assert!(!curve::crossings(&touching, true).is_empty());
    let (points, _) = curve::full_points(&mirrored(guitar_half(), 3)).unwrap();
    let guitar = curve::sample(&points, true, 3).unwrap();
    assert!(curve::crossings(&guitar, true).is_empty());
    let crossed = closed(eight.iter().map(|p| corner(p.x, p.y)).collect(), 3);
    assert_eq!(
        refusal(&crossed, Shape::Plate(plate(0.1))),
        "O contorno cruza ou toca a si mesmo; mova ou tire um ponto."
    );
}
#[test]
fn an_open_line_that_folds_back_at_an_end_crosses_itself() {
    // The last span goes back down the one before it, and no third side touches either.
    let last = vec![
        Vec2::new(0., 0.),
        Vec2::new(0.3, 0.),
        Vec2::new(0.3, 1.),
        Vec2::new(0.3, 0.5),
    ];
    assert_eq!(curve::crossings(&last, false), vec![[1, 2]]);
    // The first span comes back past where the line starts.
    let first: Vec<Vec2> = last.iter().rev().copied().collect();
    assert_eq!(curve::crossings(&first, false), vec![[0, 1]]);
    let three = vec![Vec2::new(0.3, 0.), Vec2::new(0.3, 1.), Vec2::new(0.3, -0.5)];
    assert_eq!(curve::crossings(&three, false), vec![[0, 1]]);
    // Going on along the line is no fold.
    let straight = vec![Vec2::new(0.3, 0.), Vec2::new(0.3, 1.), Vec2::new(0.3, 2.)];
    assert!(curve::crossings(&straight, false).is_empty());
    let lip = open(
        vec![
            corner(0., 0.),
            corner(0.3, 0.),
            corner(0.3, 1.),
            corner(0.3, 0.5),
        ],
        3,
    );
    assert_eq!(
        refusal(&lip, Shape::Lathe(lathe(8))),
        "O perfil cruza ou toca a si mesmo."
    );
    let back = open(vec![corner(0.3, 0.), corner(0.3, 1.), corner(0.3, -0.5)], 3);
    let capped = Shape::Lathe(Lathe {
        cap_first: true,
        cap_last: true,
        ..lathe(8)
    });
    assert_eq!(refusal(&back, capped), "O perfil cruza ou toca a si mesmo.");
}
#[test]
fn a_near_touch_that_crossings_accept_is_a_valid_face() {
    // A slit whose tip comes within a millionth of the size of the bottom edge.
    let slit = |gap: f32| {
        closed(
            vec![
                corner(0., 0.),
                corner(1., 0.),
                corner(1., 1.),
                corner(0.5, 1.),
                corner(0.5, gap),
                corner(0.4, 1.),
                corner(0., 1.),
            ],
            3,
        )
    };
    let near = slit(1e-6);
    let outline = curve::sample(&near.points, true, 3).unwrap();
    assert!(curve::crossings(&outline, true).is_empty());
    for thickness in [0., 0.1] {
        let built = build(&near, Shape::Plate(plate(thickness)));
        assert!(built.mesh.prepared().folded.is_empty());
    }
    let touching = slit(0.);
    let outline = curve::sample(&touching.points, true, 3).unwrap();
    assert!(!curve::crossings(&outline, true).is_empty());
    assert_eq!(
        refusal(&touching, Shape::Plate(plate(0.1))),
        "O contorno cruza ou toca a si mesmo; mova ou tire um ponto."
    );
}
#[test]
fn a_near_touch_under_a_turned_frame_is_refused_in_plate_words() {
    // Crossings run in curve space, and the face is checked after the frame, in floats. Below
    // the rounding of a position the two can disagree; the person still reads the plate's
    // sentence, never the one about a face.
    let slit = closed(
        vec![
            corner(0., 0.),
            corner(1., 0.),
            corner(1., 1.),
            corner(0.5, 1.),
            corner(0.5, 1e-7),
            corner(0.4, 1.),
            corner(0., 1.),
        ],
        3,
    );
    let frame = Mat4::from_axis_angle(Vec3::new(0.3, 0.7, 0.2).normalize(), 1.1)
        * Mat4::from_scale(Vec3::new(3., 0.2, 1.));
    for thickness in [0., 0.1] {
        if let Err(refusal) = curve::build(&slit, &Shape::Plate(plate(thickness)), frame) {
            assert_eq!(
                refusal,
                "O contorno cruza ou toca a si mesmo; mova ou tire um ponto."
            );
        }
    }
}
#[test]
fn every_outline_crossings_accept_builds() {
    // Scribbles from a fixed sequence: whatever passes the crossing test is a valid plate.
    let mut state = 0x2545_f491_u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f32 / u32::MAX as f32
    };
    let mut accepted = 0;
    for _ in 0..400 {
        let count = 3 + (next() * 7.) as usize;
        let points: Vec<Point> = (0..count)
            .map(|_| Point {
                at: Vec2::new(next(), next()),
                corner: next() < 0.3,
            })
            .collect();
        let segments = 1 + (next() * 4.) as u32;
        let Ok(outline) = curve::sample(&points, true, segments) else {
            continue;
        };
        if !curve::crossings(&outline, true).is_empty() || curve::signed_area(&outline).abs() < 1e-6
        {
            continue;
        }
        accepted += 1;
        let curve = closed(points, segments);
        for thickness in [0., 0.05] {
            curve::build(&curve, &Shape::Plate(plate(thickness)), Mat4::IDENTITY)
                .unwrap_or_else(|e| panic!("{e}: {curve:?}"));
        }
    }
    assert!(accepted > 40, "{accepted}");
}

/// A closed plate with k samples and one face a cap.
fn check_plate(built: &Built, k: usize, thickness: f32) {
    let mesh = &built.mesh;
    assert_eq!(built.outline.len(), k);
    assert_eq!(counts(mesh), (2 * k, 3 * k, k + 2));
    assert_eq!(euler(mesh), 2);
    watertight(mesh);
    assert!(mesh.prepared().folded.is_empty());
    let expected = curve::signed_area(&built.outline).abs() * thickness;
    let measured = volume(mesh);
    assert!(measured > 0.);
    assert!(
        (measured - expected).abs() < 1e-4 * expected.max(1.),
        "{measured} {expected}"
    );
    uvs_in_image(mesh);
}
#[test]
fn the_guitar_half_makes_a_closed_body() {
    let curve = mirrored(guitar_half(), 3);
    let (points, _) = curve::full_points(&curve).unwrap();
    let k = expected_samples(&points, true, 3);
    assert_eq!(k, 48);
    let built = build(&curve, Shape::Plate(plate(0.09)));
    check_plate(&built, k, 0.09);
    assert_eq!(counts(&built.mesh), (96, 144, 50));
    // Two caps of 48 corners, each one planar face.
    let caps = faces_where(&built.mesh, |n| n.z.abs() > 0.999);
    assert_eq!(caps.len(), 2);
    for id in &caps {
        assert_eq!(built.mesh.face(*id).unwrap().corners.len(), 48);
    }
    assert!(
        (built.size - Vec3::new(0.32, 0.5, 0.09))
            .abs()
            .max_element()
            < 0.02
    );
    // One brush paints alike on a cap and on a wall.
    let walls = faces_where(&built.mesh, |n| n.z.abs() < 0.001);
    let size = [512, 512];
    let cap = uv::texel_density(&built.mesh, &caps, size).unwrap();
    let wall = uv::texel_density(&built.mesh, &walls, size).unwrap();
    assert!(cap / wall < 2. && wall / cap < 2., "{cap} {wall}");
}
#[test]
fn guitar_counts_follow_the_segments() {
    for (half, segments) in [
        (guitar_seven(), 2),
        (guitar_seven(), 3),
        (guitar_seven(), 4),
        (guitar_half(), 2),
        (guitar_half(), 4),
    ] {
        let curve = mirrored(half, segments);
        let (points, _) = curve::full_points(&curve).unwrap();
        let k = expected_samples(&points, true, segments);
        check_plate(&build(&curve, Shape::Plate(plate(0.07))), k, 0.07);
    }
    // The walkthrough's numbers: 36 points (72 vertices, 38 faces) at 3 segments.
    let built = build(&mirrored(guitar_seven(), 3), Shape::Plate(plate(0.09)));
    assert_eq!(built.outline.len(), 36);
    assert_eq!(counts(&built.mesh), (72, 108, 38));
    assert_eq!(built.mesh.prepared().triangles.len(), 2 * 34 + 2 * 36);
}
#[test]
fn walls_stay_dense_on_a_thin_plate() {
    // A long thin wall would get a sliver of the image as one strip; it wraps into rows.
    let built = build(&mirrored(guitar_half(), 4), Shape::Plate(plate(0.004)));
    let caps = faces_where(&built.mesh, |n| n.z.abs() > 0.999);
    let walls = faces_where(&built.mesh, |n| n.z.abs() < 0.001);
    let size = [1024, 1024];
    let cap = uv::texel_density(&built.mesh, &caps, size).unwrap();
    let wall = uv::texel_density(&built.mesh, &walls, size).unwrap();
    assert!(cap / wall < 2. && wall / cap < 2., "{cap} {wall}");
    uvs_in_image(&built.mesh);
}
#[test]
fn thickness_goes_behind_around_or_in_front_of_the_plane() {
    let curve = mirrored(guitar_half(), 3);
    let t = 0.08;
    for (side, low, high) in [
        (Side::Back, -t, 0.),
        (Side::Center, -t / 2., t / 2.),
        (Side::Front, 0., t),
    ] {
        let built = build(&curve, Shape::Plate(Plate { side, ..plate(t) }));
        let (min, max) = built.mesh.prepared().bounds.unwrap();
        assert!((min.z - low).abs() < 1e-6 && (max.z - high).abs() < 1e-6);
        // The front cap faces the camera.
        let front = faces_where(&built.mesh, |n| n.z > 0.999);
        let face = built.mesh.face(front[0]).unwrap();
        let z = built.mesh.position(face.corners[0].vertex).unwrap().z;
        assert!((z - high).abs() < 1e-6);
    }
}
#[test]
fn no_thickness_gives_one_face() {
    let curve = mirrored(guitar_half(), 3);
    for thickness in [0., 1e-9] {
        let built = build(&curve, Shape::Plate(plate(thickness)));
        assert_eq!(counts(&built.mesh), (48, 48, 1));
        assert_eq!(built.size.z, 0.);
        assert!(built.mesh.prepared().face_normals[0].z > 0.999);
        uvs_in_image(&built.mesh);
    }
    for thickness in [-0.1, 100.5, f32::NAN] {
        assert_eq!(
            refusal(&curve, Shape::Plate(plate(thickness))),
            "A espessura vai de 0 a 100 m."
        );
    }
}
#[test]
fn plate_refusals() {
    let open_curve = open(guitar_seven(), 3);
    assert_eq!(
        refusal(&open_curve, Shape::Plate(plate(0.1))),
        "Feche o contorno para fazer uma placa: clique no primeiro ponto."
    );
    // 171 points round a circle at 3 segments give 513 corners.
    let ring: Vec<Point> = (0..171)
        .map(|i| {
            let a = i as f32 / 171. * std::f32::consts::TAU;
            smooth(a.cos(), a.sin())
        })
        .collect();
    assert_eq!(expected_samples(&ring, true, 3), MAX_FACE_CORNERS + 1);
    assert_eq!(
        refusal(&closed(ring, 3), Shape::Plate(plate(0.1))),
        "O contorno teria 513 pontos, mais que os 512 de uma face; use menos segmentos por trecho."
    );
    let flat = closed(vec![corner(0., 0.), corner(1., 0.), corner(2., 1e-12)], 1);
    assert_eq!(
        refusal(&flat, Shape::Plate(plate(0.1))),
        "O contorno não tem área."
    );
}
#[test]
fn a_clockwise_outline_makes_the_same_plate() {
    let points = vec![
        smooth(0., 0.),
        corner(0.4, -0.1),
        smooth(0.5, 0.3),
        smooth(0.1, 0.45),
    ];
    let mut reversed = points.clone();
    reversed.reverse();
    let a = build(&closed(points, 3), Shape::Plate(plate(0.05)));
    let b = build(&closed(reversed, 3), Shape::Plate(plate(0.05)));
    assert_eq!(counts(&a.mesh), counts(&b.mesh));
    for v in &a.mesh.data().vertices {
        let p = Vec3::from(v.position);
        assert!(
            b.mesh
                .data()
                .vertices
                .iter()
                .any(|w| Vec3::from(w.position).distance(p) < 1e-5),
            "{p}"
        );
    }
    for mesh in [&a.mesh, &b.mesh] {
        watertight(mesh);
        assert!(volume(mesh) > 0.);
        assert!(faces_where(mesh, |n| n.z > 0.999).len() == 1);
    }
    assert!((volume(&a.mesh) - volume(&b.mesh)).abs() < 1e-6);
}
#[test]
fn rings_give_the_cap_inner_points() {
    let curve = mirrored(guitar_half(), 3);
    let k = 48;
    for count in [1, 2, 8] {
        let built = build(
            &curve,
            Shape::Plate(Plate {
                fill: Fill::Rings { count },
                ..plate(0.08)
            }),
        );
        let mesh = &built.mesh;
        let c = count as usize;
        assert_eq!(
            counts(mesh),
            (
                2 * k * (c + 1),
                2 * k * (2 * c + 1) + k,
                2 * (k * c + 1) + k
            )
        );
        assert_eq!(euler(mesh), 2);
        watertight(mesh);
        assert!(mesh.prepared().folded.is_empty());
        let expected = curve::signed_area(&built.outline).abs() * 0.08;
        assert!((volume(mesh) - expected).abs() < 1e-4);
        uvs_in_image(mesh);
        // Inner vertices on both caps, inside the outline.
        let rim: HashSet<[u32; 2]> = built
            .outline
            .iter()
            .map(|p| p.to_array().map(f32::to_bits))
            .collect();
        let inner = mesh
            .data()
            .vertices
            .iter()
            .filter(|v| !rim.contains(&[v.position[0].to_bits(), v.position[1].to_bits()]))
            .count();
        assert_eq!(inner, 2 * k * c);
    }
    // Flat, the rings stay one surface.
    let flat = build(
        &curve,
        Shape::Plate(Plate {
            fill: Fill::Rings { count: 3 },
            ..plate(0.)
        }),
    );
    assert_eq!(counts(&flat.mesh).2, k * 3 + 1);
    assert_eq!(boundary(&flat.mesh).len(), k);
}
#[test]
fn rings_refuse_an_outline_whose_centre_does_not_see_it_all() {
    // A C: its centroid lies in the gap.
    let c = closed(
        vec![
            corner(0., 0.),
            corner(3., 0.),
            corner(3., 1.),
            corner(1., 1.),
            corner(1., 2.),
            corner(3., 2.),
            corner(3., 3.),
            corner(0., 3.),
        ],
        3,
    );
    let rings = |count| {
        Shape::Plate(Plate {
            fill: Fill::Rings { count },
            ..plate(0.2)
        })
    };
    assert_eq!(
        refusal(&c, rings(2)),
        "Os anéis se cruzariam neste contorno: do centro dele não se vê toda a borda. Use uma face só, sem anéis."
    );
    build(&c, Shape::Plate(plate(0.2)));
    for count in [0, 9] {
        assert_eq!(refusal(&c, rings(count)), "Anéis vai de 1 a 8.");
    }
}
#[test]
fn faceted_walls_have_flat_normals() {
    let built = build(
        &mirrored(guitar_half(), 3),
        Shape::Plate(Plate {
            smooth_walls: false,
            ..plate(0.05)
        }),
    );
    for (i, face) in built.mesh.data().faces.iter().enumerate() {
        let flat = built.mesh.prepared().face_normals[i];
        for corner in &face.corners {
            assert!(Vec3::from(corner.normal.unwrap()).distance(flat) < 1e-4);
        }
    }
}

/// An open lathe: N·(s − p) + p vertices and N·(s − 1) + c faces.
fn check_open_lathe(built: &Built, sides: usize, poles: usize, caps: usize) {
    let s = built.outline.len();
    let (v, _, f) = counts(&built.mesh);
    assert_eq!(v, sides * (s - poles) + poles);
    assert_eq!(f, sides * (s - 1) + caps);
    uvs_in_image(&built.mesh);
}
#[test]
fn a_straight_profile_with_caps_is_a_cylinder() {
    let (r, h) = (0.3, 1.2);
    for sides in [3, 8, 64] {
        let built = build(
            &open(vec![corner(r, 0.), corner(r, h)], 3),
            Shape::Lathe(Lathe {
                cap_first: true,
                cap_last: true,
                ..lathe(sides)
            }),
        );
        let n = sides as usize;
        check_open_lathe(&built, n, 0, 2);
        assert_eq!(counts(&built.mesh).2, n + 2);
        assert_eq!(euler(&built.mesh), 2);
        watertight(&built.mesh);
        let exact = sides as f32 / 2. * r * r * (std::f32::consts::TAU / sides as f32).sin() * h;
        assert!((volume(&built.mesh) - exact).abs() < 1e-5, "{sides}");
        // The drawn side is one meridian: the profile's points are vertices.
        for p in [Vec3::new(r, 0., 0.), Vec3::new(r, h, 0.)] {
            assert!(
                built
                    .mesh
                    .data()
                    .vertices
                    .iter()
                    .any(|v| v.position == p.to_array())
            );
        }
        let caps = faces_where(&built.mesh, |n| n.y.abs() > 0.999);
        let walls = faces_where(&built.mesh, |n| n.y.abs() < 0.001);
        let size = [512, 512];
        let cap = uv::texel_density(&built.mesh, &caps, size).unwrap();
        let wall = uv::texel_density(&built.mesh, &walls, size).unwrap();
        assert!(cap / wall < 2. && wall / cap < 2., "{cap} {wall}");
    }
}
#[test]
fn the_cylinder_faces_out_on_either_side_and_either_axis() {
    for (points, axis) in [
        (vec![corner(-0.3, 0.), corner(-0.3, 1.)], Line::Vertical),
        (vec![corner(-0.3, 1.), corner(-0.3, 0.)], Line::Vertical),
        (vec![corner(0., 0.3), corner(1., 0.3)], Line::Horizontal),
        (vec![corner(1., -0.3), corner(0., -0.3)], Line::Horizontal),
    ] {
        let built = build(
            &open(points, 3),
            Shape::Lathe(Lathe {
                axis,
                cap_first: true,
                cap_last: true,
                ..lathe(12)
            }),
        );
        watertight(&built.mesh);
        assert!(volume(&built.mesh) > 0.25);
    }
}
#[test]
fn a_bottle_closes_on_the_axis_at_both_ends() {
    let points = vec![
        smooth(0., 0.),
        smooth(0.3, 0.05),
        smooth(0.3, 0.6),
        smooth(0.1, 0.8),
        smooth(0.1, 1.0),
        smooth(0., 1.02),
    ];
    let built = build(&open(points.clone(), 3), Shape::Lathe(lathe(8)));
    assert_eq!(built.outline.len(), expected_samples(&points, false, 3));
    check_open_lathe(&built, 8, 2, 0);
    assert_eq!(euler(&built.mesh), 2);
    watertight(&built.mesh);
    assert!(volume(&built.mesh) > 0.);
    // Triangle fans at the poles.
    let triangles = built
        .mesh
        .data()
        .faces
        .iter()
        .filter(|f| f.corners.len() == 3)
        .count();
    assert_eq!(triangles, 16);
    // Drawn top down it is the same bottle.
    let mut down = points;
    down.reverse();
    let other = build(&open(down, 3), Shape::Lathe(lathe(8)));
    assert!((volume(&other.mesh) - volume(&built.mesh)).abs() < 1e-5);
}
#[test]
fn the_lathe_samples_are_the_ones_it_is_turned_from() {
    // A smooth end on the axis: the line the lathe takes differs from the plain sampling.
    let points = vec![smooth(0., 0.), smooth(0.3, 0.3), smooth(0.3, 1.0)];
    let curve = open(points, 16);
    let samples = curve::lathe_samples(&curve, Line::Vertical).unwrap();
    let built = build(&curve, Shape::Lathe(lathe(8)));
    assert_eq!(samples, built.outline);
    assert_ne!(
        samples,
        curve::sample(&curve.points, false, curve.segments).unwrap()
    );
    // Where the lathe refuses a span past the axis, its samples show it.
    let curve = open(
        vec![smooth(0., 0.), smooth(0.0153, 0.157), smooth(0.308, 0.422)],
        3,
    );
    let refused = refusal(&curve, Shape::Lathe(lathe(8)));
    assert!(refused.contains("passa do eixo"), "{refused}");
    let samples = curve::lathe_samples(&curve, Line::Vertical).unwrap();
    assert!(!curve::across_axis(&samples, Line::Vertical).is_empty());
}
#[test]
fn a_smooth_pole_leaves_the_axis_square_and_a_corner_pole_in_a_point() {
    // The first span of a smooth end on the axis starts across the axis, so the bottom
    // turns round; a corner there keeps its point, and a plate is not touched.
    let first_rise = |first: Point| {
        let points = vec![first, smooth(0.3, 0.3), smooth(0.3, 1.0)];
        let built = build(&open(points, 16), Shape::Lathe(lathe(8)));
        let step = built.outline[1] - built.outline[0];
        step.y / step.x
    };
    assert!(
        first_rise(smooth(0., 0.)) < 0.2,
        "{}",
        first_rise(smooth(0., 0.))
    );
    assert!(
        first_rise(corner(0., 0.)) > 0.6,
        "{}",
        first_rise(corner(0., 0.))
    );
    // Off the axis a smooth end leaves along its span, as before.
    let points = vec![smooth(0.1, 0.), smooth(0.4, 0.3), smooth(0.4, 1.0)];
    let built = build(&open(points, 16), Shape::Lathe(lathe(8)));
    let step = built.outline[1] - built.outline[0];
    assert!((step.y / step.x - 1.).abs() < 0.2, "{}", step.y / step.x);
    // Drawn downward along a horizontal axis it is the same.
    let points = vec![smooth(0., 0.), smooth(0.3, -0.3), smooth(1.0, -0.3)];
    let built = build(
        &open(points, 16),
        Shape::Lathe(Lathe {
            axis: Line::Horizontal,
            ..lathe(8)
        }),
    );
    let step = built.outline[1] - built.outline[0];
    assert!((step.x / step.y).abs() < 0.2, "{}", step.x / step.y);
}
#[test]
fn a_vase_has_one_pole_and_an_open_rim() {
    // The native flow: five clicks from the axis up, the second a corner.
    let points = vec![
        smooth(0., 0.),
        corner(0.25, 0.),
        smooth(0.3, 0.4),
        smooth(0.15, 0.7),
        smooth(0.2, 0.9),
    ];
    let built = build(&open(points.clone(), 3), Shape::Lathe(lathe(8)));
    let s = expected_samples(&points, false, 3);
    assert_eq!(s, 13);
    check_open_lathe(&built, 8, 1, 0);
    assert_eq!(counts(&built.mesh).2, 96);
    assert_eq!(counts(&built.mesh).0, 97);
    let rim = boundary(&built.mesh);
    assert_eq!(rim.len(), 8);
    assert!(one_loop(&rim));
    assert_eq!(
        curve::lathe_ends(&points, false, Line::Vertical),
        [None, Some(0.9)]
    );
    // Capped on top it closes.
    let capped = build(
        &open(points, 3),
        Shape::Lathe(Lathe {
            cap_last: true,
            ..lathe(8)
        }),
    );
    check_open_lathe(&capped, 8, 1, 1);
    watertight(&capped.mesh);
    assert!(volume(&capped.mesh) > 0.);
}
#[test]
fn a_closed_profile_off_the_axis_is_a_ring() {
    let points = vec![
        smooth(0.7, 0.),
        smooth(0.5, 0.2),
        smooth(0.3, 0.),
        smooth(0.5, -0.2),
    ];
    for sides in [6, 16] {
        let built = build(&closed(points.clone(), 3), Shape::Lathe(lathe(sides)));
        let s = expected_samples(&points, true, 3);
        let n = sides as usize;
        assert_eq!(counts(&built.mesh).0, n * s);
        assert_eq!(counts(&built.mesh).2, n * s);
        assert_eq!(euler(&built.mesh), 0);
        watertight(&built.mesh);
        assert!(volume(&built.mesh) > 0.);
        uvs_in_image(&built.mesh);
    }
}
#[test]
fn lathe_refusals_name_the_place() {
    let shape = Shape::Lathe(lathe(8));
    assert_eq!(
        refusal(&open(vec![smooth(0.2, 0.), smooth(-0.2, 1.)], 3), shape),
        "O perfil cruza o eixo; desenhe só de um lado da linha do eixo."
    );
    // Every clicked point on the right, but the line dips past the axis at the neck.
    let neck = open(
        vec![
            smooth(0.3, 0.),
            smooth(0.3, 0.5),
            smooth(0.02, 0.6),
            smooth(0.02, 1.0),
        ],
        3,
    );
    assert_eq!(
        refusal(&neck, shape),
        "O trecho entre os pontos 3 e 4 passa do eixo; afaste-os do eixo."
    );
    let outline = curve::sample(&neck.points, false, 3).unwrap();
    assert_eq!(curve::across_axis(&outline, Line::Vertical), vec![7]);
    assert_eq!(
        refusal(
            &open(vec![smooth(0., 0.), smooth(0., 0.5), smooth(0., 1.)], 3),
            shape
        ),
        "O perfil está todo sobre o eixo."
    );
    assert_eq!(
        refusal(
            &open(vec![corner(0.2, 0.), corner(0., 0.5), corner(0.2, 1.)], 3),
            shape
        ),
        "Só as pontas do perfil podem tocar o eixo."
    );
    assert_eq!(
        refusal(
            &closed(vec![corner(0., 0.), corner(0.3, 0.), corner(0.3, 1.)], 3),
            shape
        ),
        "Um perfil fechado não pode tocar o eixo."
    );
    assert_eq!(
        refusal(&open(vec![smooth(0.2, 0.)], 3), shape),
        "O perfil precisa de ao menos 2 pontos."
    );
    let zigzag = open(
        vec![
            corner(0.1, 0.),
            corner(0.5, 1.),
            corner(0.5, 0.),
            corner(0.1, 1.),
        ],
        3,
    );
    assert_eq!(
        refusal(&zigzag, shape),
        "O perfil cruza ou toca a si mesmo."
    );
    let cylinder = open(vec![corner(0.3, 0.), corner(0.3, 1.)], 3);
    for sides in [2, 65] {
        assert_eq!(
            refusal(&cylinder, Shape::Lathe(lathe(sides))),
            "Lados vai de 3 a 64."
        );
    }
    for sides in [curve::MIN_SIDES, curve::MAX_SIDES] {
        build(&cylinder, Shape::Lathe(lathe(sides)));
    }
}
#[test]
fn half_of_a_closed_silhouette_becomes_a_profile() {
    let silhouette = closed(
        vec![
            smooth(0.3, 0.),
            smooth(0.35, 0.5),
            smooth(0.15, 0.9),
            smooth(-0.15, 0.9),
            smooth(-0.35, 0.5),
            smooth(-0.3, 0.),
        ],
        3,
    );
    assert_eq!(
        refusal(&silhouette, Shape::Lathe(lathe(8))),
        "O contorno fechado cruza o eixo; use a metade da direita ou a da esquerda."
    );
    for (which, sign) in [(Half::Positive, 1.), (Half::Negative, -1.)] {
        let profile = curve::half(&silhouette, Line::Vertical, which).unwrap();
        assert!(!profile.closed);
        assert_eq!(profile.points.len(), 5);
        let (first, last) = (profile.points[0].at, profile.points[4].at);
        assert_eq!((first.x, last.x), (0., 0.));
        for p in &profile.points[1..4] {
            assert!(p.at.x * sign > 0.1);
            assert!(silhouette.points.contains(p));
        }
        let built = build(&profile, Shape::Lathe(lathe(8)));
        check_open_lathe(&built, 8, 2, 0);
        watertight(&built.mesh);
        assert!(volume(&built.mesh) > 0.);
    }
    // Clicked on the axis, the ends are those clicks.
    let clicked = closed(
        vec![
            smooth(0., 0.),
            smooth(0.3, 0.1),
            smooth(0.3, 0.8),
            smooth(0., 1.),
            smooth(-0.3, 0.8),
            smooth(-0.3, 0.1),
        ],
        3,
    );
    let right = curve::half(&clicked, Line::Vertical, Half::Positive).unwrap();
    assert_eq!(right.points, clicked.points[..4].to_vec());
    let left = curve::half(&clicked, Line::Vertical, Half::Negative).unwrap();
    assert_eq!(left.points[0], clicked.points[3]);
    assert_eq!(left.points[3], clicked.points[0]);
    let ring = closed(vec![smooth(0.7, 0.), smooth(0.5, 0.2), smooth(0.3, 0.)], 3);
    assert_eq!(
        curve::half(&ring, Line::Vertical, Half::Positive).unwrap_err(),
        "O contorno não cruza o eixo."
    );
    assert_eq!(
        curve::half(&ring, Line::Vertical, Half::Negative).unwrap_err(),
        "O contorno não cruza o eixo."
    );
}

#[test]
fn the_frame_puts_the_curve_on_the_plane_under_any_parent() {
    // The drawing plane in the world, and the parent the new piece goes under.
    let (right, up) = (Vec3::new(0., 0., -1.), Vec3::Y);
    let plane = Mat4::from_cols(
        right.extend(0.),
        up.extend(0.),
        right.cross(up).extend(0.),
        Vec3::new(0.3, 1., -0.2).extend(1.),
    );
    let curve = mirrored(guitar_half(), 3);
    let shape = Shape::Plate(Plate {
        side: Side::Front,
        ..plate(0.05)
    });
    for parent in [
        Mat4::from_rotation_y(30f32.to_radians()) * Mat4::from_scale(Vec3::new(1., 2., 1.)),
        Mat4::from_translation(Vec3::new(2., 0., 1.)) * Mat4::from_scale(Vec3::new(-1., 1., 1.)),
    ] {
        let frame = parent.inverse() * plane;
        let built = curve::build(&curve, &shape, frame).unwrap();
        let world: Vec<Vec3> = built
            .mesh
            .data()
            .vertices
            .iter()
            .map(|v| parent.transform_point3(Vec3::from(v.position)))
            .collect();
        for p in &built.outline {
            let wanted = plane.transform_point3(p.extend(0.));
            assert!(world.iter().any(|w| w.distance(wanted) < 1e-5), "{p}");
        }
        assert!(volume(&built.mesh) > 0.);
        watertight(&built.mesh);
        for corner in built.mesh.data().faces.iter().flat_map(|f| &f.corners) {
            assert!((Vec3::from(corner.normal.unwrap()).length() - 1.).abs() < 1e-5);
        }
        // Authored normals point the same way as the faces they light.
        for (i, face) in built.mesh.data().faces.iter().enumerate() {
            let flat = built.mesh.prepared().face_normals[i];
            assert!(Vec3::from(face.corners[0].normal.unwrap()).dot(flat) > 0.5);
        }
    }
    for frame in [Mat4::from_scale(Vec3::new(1., 0., 1.)), Mat4::NAN] {
        assert_eq!(
            curve::build(&curve, &shape, frame).unwrap_err(),
            "A peça de cima tem escala zero; desenhe fora dela."
        );
    }
    // A mirrored frame keeps the lathe outward too.
    let vase = open(vec![corner(0.3, 0.), corner(0.3, 1.)], 3);
    let built = curve::build(
        &vase,
        &Shape::Lathe(Lathe {
            cap_first: true,
            cap_last: true,
            ..lathe(8)
        }),
        Mat4::from_scale(Vec3::new(1., 1., -1.)),
    )
    .unwrap();
    assert!(volume(&built.mesh) > 0.);
}
#[test]
fn building_is_deterministic() {
    let shapes = [
        (mirrored(guitar_half(), 3), Shape::Plate(plate(0.09))),
        (
            mirrored(guitar_half(), 2),
            Shape::Plate(Plate {
                fill: Fill::Rings { count: 2 },
                ..plate(0.09)
            }),
        ),
        (
            open(vec![smooth(0., 0.), corner(0.25, 0.), smooth(0.3, 0.6)], 3),
            Shape::Lathe(lathe(8)),
        ),
    ];
    for (curve, shape) in shapes {
        let a = build(&curve, shape);
        let b = build(&curve, shape);
        assert_eq!(a.mesh.data(), b.mesh.data());
        assert_eq!(a.outline, b.outline);
    }
}

#[test]
fn an_open_lathe_can_be_given_thickness() {
    let vase = open(
        vec![
            smooth(0., 0.),
            corner(0.25, 0.),
            smooth(0.3, 0.4),
            smooth(0.2, 0.9),
        ],
        3,
    );
    let built = build(&vase, Shape::Lathe(lathe(8)));
    let whole = Selection {
        mode: Mode::Object,
        ids: vec![],
        through: false,
    };
    let thick = solidify::apply(&built.mesh, &whole, 0.02).unwrap();
    watertight(&thick.mesh);
    // A flat plate too.
    let flat = build(&mirrored(guitar_half(), 3), Shape::Plate(plate(0.)));
    let thick = solidify::apply(&flat.mesh, &whole, 0.02).unwrap();
    watertight(&thick.mesh);
}
#[test]
fn moving_a_rim_vertex_in_the_plane_keeps_the_caps_flat() {
    let built = build(&mirrored(guitar_half(), 3), Shape::Plate(plate(0.09)));
    let caps = faces_where(&built.mesh, |n| n.z.abs() > 0.999);
    let front = built.mesh.face(caps[0]).unwrap();
    let vertex = front.corners[5].vertex;
    let moved = edit::transform(
        &built.mesh,
        &Selection {
            mode: Mode::Vertex,
            ids: vec![vertex],
            through: false,
        },
        Mat4::from_translation(Vec3::new(0.01, -0.005, 0.)),
    )
    .unwrap();
    for cap in caps {
        assert!(!moved.prepared().folded.contains(&cap));
    }
}
#[test]
fn large_curves_build() {
    let circle = |count: usize, radius: f32, offset: f32| -> Vec<Point> {
        (0..count)
            .map(|i| {
                let a = i as f32 / count as f32 * std::f32::consts::TAU;
                smooth(offset + radius * a.cos(), radius * a.sin())
            })
            .collect()
    };
    let disc = build(&closed(circle(250, 1., 0.), 2), Shape::Plate(plate(0.1)));
    assert_eq!(disc.outline.len(), 500);
    watertight(&disc.mesh);
    // 34 clicks of a wavy profile at 3 segments: 100 samples, 64 sides.
    let profile: Vec<Point> = (0..34)
        .map(|i| smooth(0.3 + 0.05 * (i as f32 * 0.7).sin(), i as f32 * 0.05))
        .collect();
    let wavy = build(&open(profile, 3), Shape::Lathe(lathe(64)));
    assert_eq!(wavy.outline.len(), 100);
    assert_eq!(counts(&wavy.mesh).0, 6400);
}
