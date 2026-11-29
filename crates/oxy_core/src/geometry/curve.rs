//! Drawn curves ("Desenhar curva"): points clicked on a drawing plane, a smooth line through
//! them, and a mesh made of it: a filled outline with thickness (Placa) or a profile turned
//! around an axis (Torno).
//!
//! Curve coordinates are metres on the drawing plane: x along its right, y along its up, and
//! the depth z toward the camera. The middle line of a mirrored half and the axis of a lathe
//! are always x = 0 (vertical) or y = 0 (horizontal); the editor puts the frame origin on them.
//!
//! The line passes through every clicked point: a centripetal Catmull-Rom spline, which never
//! makes a cusp or a loop inside a span. Corner points (Canto) split it into runs, and a span
//! between two corners is straight. Samples are spaced by arc length, and clicked points are
//! kept exactly. Everything here is pure: the same input gives the same mesh, ids included.
//!
//! The maths is its own on purpose: animation's Hermite feeds the parkour state hash.
use super::{EditableMesh, MeshData, triangulate};
use glam::{DVec2, Mat3, Mat4, Vec2, Vec3};

mod lathe;
mod plate;

pub use lathe::{Half, across_axis, half, lathe, lathe_ends};
pub use plate::plate;

/// Clicked points in one curve, the mirrored half counted once.
pub const MAX_POINTS: usize = 256;
pub const MAX_SEGMENTS: u32 = 16;
pub const MIN_SIDES: u32 = 3;
pub const MAX_SIDES: u32 = 64;
pub const MAX_RINGS: u32 = 8;
pub const MAX_THICKNESS: f32 = 100.;
/// The size tolerances are measured against while a curve is smaller: a hundredth of the
/// default grid, so a first point already has one.
pub const MIN_SIZE: f32 = 0.0025;
/// How close to the middle line or the axis a point is on it, relative to the size of the
/// curve. The editor snaps points onto the line, so this only absorbs rounding.
const ON_AXIS: f32 = 1e-6;
/// How close two points are the same, relative to the size of the curve, as a face's
/// planarity is measured.
const SAME_POINT: f32 = 1e-5;
/// Sub-samples of a span in the table its samples are spaced by.
const TABLE: usize = 32;
/// The largest coordinate of a point, as a mesh vertex allows it.
const FARTHEST: f32 = 1e6;

pub const TOO_MANY_POINTS: &str = "A curva chegou a 256 pontos.";
const SEGMENTS: &str = "Segmentos por trecho vai de 1 a 16.";
const SAME: &str = "Dois pontos seguidos estão no mesmo lugar; tire um deles.";
const INVALID: &str = "Um ponto da curva tem posição inválida.";
const TOO_FEW: &str = "A curva precisa de ao menos 2 pontos.";
const CLOSED_TOO_FEW: &str = "Uma curva fechada precisa de ao menos 3 pontos.";
const MIRROR_ENDS: &str =
    "Na metade espelhada, o primeiro e o último ponto ficam na linha do meio.";
const MIRROR_SIDES: &str =
    "A metade passa para o outro lado da linha do meio; desenhe só de um lado.";
const MIRROR_EMPTY: &str = "Desenhe ao menos um ponto fora da linha do meio.";
const FRAME: &str = "A peça de cima tem escala zero; desenhe fora dela.";

/// A clicked point. `at` is in curve coordinates; a corner (Canto) breaks the line there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub at: Vec2,
    pub corner: bool,
}
/// The middle line of a mirrored half, or the axis of a lathe: x = 0 or y = 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Vertical,
    Horizontal,
}
impl Line {
    /// How far `p` is from the line, signed: x for the vertical line, y for the horizontal.
    fn across(self, p: Vec2) -> f32 {
        match self {
            Self::Vertical => p.x,
            Self::Horizontal => p.y,
        }
    }
    /// `p` seen from the other side of the line.
    fn reflect(self, p: Vec2) -> Vec2 {
        match self {
            Self::Vertical => Vec2::new(-p.x, p.y),
            Self::Horizontal => Vec2::new(p.x, -p.y),
        }
    }
    /// `p` moved onto the line.
    fn onto(self, p: Vec2) -> Vec2 {
        match self {
            Self::Vertical => Vec2::new(0., p.y),
            Self::Horizontal => Vec2::new(p.x, 0.),
        }
    }
}
/// The clicked points of a curve. With a mirror, `points` is the half: its first and last
/// points lie on the line, and the mirror closes it, so `closed` is not read.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub points: Vec<Point>,
    pub closed: bool,
    /// Segments in each span between two clicked points; a span between two corners has one.
    pub segments: u32,
    pub mirror: Option<Line>,
}
/// Where the thickness of a plate goes from the drawing plane. Back is away from the camera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    Back,
    #[default]
    Center,
    Front,
}
/// How a cap of a plate is filled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fill {
    /// One face: only the rim has points to move.
    #[default]
    Single,
    /// Copies of the outline shrunk toward its centroid, with quads between them and a small
    /// face in the middle: inner points to arch the cap with.
    Rings { count: u32 },
}
/// A closed outline filled, with thickness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plate {
    /// Metres, 0 to 100. Zero, or less than the curve's tolerance, gives one face.
    pub thickness: f32,
    pub side: Side,
    pub smooth_walls: bool,
    pub fill: Fill,
}
/// A profile turned around an axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lathe {
    pub axis: Line,
    pub sides: u32,
    /// Close the first or the last end of the profile with a face, when it is off the axis.
    /// The editor names them by where they are: see [`lathe_ends`].
    pub cap_first: bool,
    pub cap_last: bool,
    pub smooth: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Plate(Plate),
    Lathe(Lathe),
}
/// A built curve: the mesh in the space the frame maps to, the sampled line in curve
/// coordinates for the overlay, and the size of the result along the plane's right, its up
/// and its depth, in metres.
#[derive(Clone, Debug)]
pub struct Built {
    pub mesh: EditableMesh,
    pub outline: Vec<Vec2>,
    pub size: Vec3,
}

/// The length tolerances are relative to: the larger side of the points' bounds, never less
/// than [`MIN_SIZE`].
pub fn size(points: &[Vec2]) -> f32 {
    let Some(first) = points.first() else {
        return MIN_SIZE;
    };
    let (min, max) = points
        .iter()
        .fold((*first, *first), |(min, max), p| (min.min(*p), max.max(*p)));
    (max - min).max_element().max(MIN_SIZE)
}
fn size_of(points: &[Point]) -> f32 {
    size(&points.iter().map(|p| p.at).collect::<Vec<_>>())
}

/// The control points that are actually splined, and whether they close. A mirrored half
/// comes back whole and closed: H0..Hm and then the images of Hm−1..H1, so the line is
/// symmetric by construction and has no seam on the middle line. A mirrored corner stays a
/// corner, and the two ends are put exactly on the line.
pub fn full_points(curve: &Curve) -> Result<(Vec<Point>, bool), String> {
    if curve.points.len() > MAX_POINTS {
        return Err(TOO_MANY_POINTS.into());
    }
    let Some(line) = curve.mirror else {
        return Ok((curve.points.clone(), curve.closed));
    };
    let half = &curve.points;
    // Before the tolerance, which a point out of range would widen.
    if half.iter().any(invalid) {
        return Err(INVALID.into());
    }
    let tolerance = ON_AXIS * size_of(half);
    let on = |p: &Point| line.across(p.at).abs() <= tolerance;
    let (Some(first), Some(last)) = (half.first(), half.last()) else {
        return Err(MIRROR_EMPTY.into());
    };
    if half.len() < 2 {
        return Err(MIRROR_EMPTY.into());
    }
    if !on(first) || !on(last) {
        return Err(MIRROR_ENDS.into());
    }
    let inner = &half[1..half.len() - 1];
    if inner.is_empty() || inner.iter().all(on) {
        return Err(MIRROR_EMPTY.into());
    }
    let positive = inner.iter().any(|p| line.across(p.at) > tolerance);
    let negative = inner.iter().any(|p| line.across(p.at) < -tolerance);
    if (positive && negative) || inner.iter().any(on) {
        return Err(MIRROR_SIDES.into());
    }
    let mut points = Vec::with_capacity(half.len() * 2 - 2);
    points.push(Point {
        at: line.onto(first.at),
        ..*first
    });
    points.extend_from_slice(inner);
    points.push(Point {
        at: line.onto(last.at),
        ..*last
    });
    points.extend(inner.iter().rev().map(|p| Point {
        at: line.reflect(p.at),
        corner: p.corner,
    }));
    Ok((points, true))
}

/// One span of the line, from a clicked point to the next.
enum Piece {
    /// Between two corners, or at one segment a span: straight.
    Straight(DVec2, DVec2),
    /// The centripetal Catmull-Rom span from the second point to the third, with the knots of
    /// all four (each step the square root of the distance).
    Spline { p: [DVec2; 4], t: [f64; 4] },
}
impl Piece {
    /// The span `i` of `points`. A run's end, an open end or a corner, gets a neighbour
    /// reflected across it, so the line leaves it along the span with no overshoot. `ends`
    /// replaces that neighbour at the first and the last end of an open line.
    fn of(
        points: &[Point],
        closed: bool,
        segments: u32,
        i: usize,
        ends: [Option<DVec2>; 2],
    ) -> Self {
        let n = points.len();
        let (a, b) = (points[i], points[(i + 1) % n]);
        let (pa, pb) = (a.at.as_dvec2(), b.at.as_dvec2());
        if segments == 1 || (a.corner && b.corner) {
            return Self::Straight(pa, pb);
        }
        let before = if a.corner {
            pa * 2. - pb
        } else if !closed && i == 0 {
            ends[0].unwrap_or(pa * 2. - pb)
        } else {
            points[(i + n - 1) % n].at.as_dvec2()
        };
        let after = if b.corner {
            pb * 2. - pa
        } else if !closed && i + 2 == n {
            ends[1].unwrap_or(pb * 2. - pa)
        } else {
            points[(i + 2) % n].at.as_dvec2()
        };
        let p = [before, pa, pb, after];
        let mut t = [0.; 4];
        for k in 1..4 {
            t[k] = t[k - 1] + p[k].distance(p[k - 1]).sqrt();
        }
        Self::Spline { p, t }
    }
    /// The point at `u`, from 0 at the span's first clicked point to 1 at its second.
    fn at(&self, u: f64) -> DVec2 {
        match *self {
            Self::Straight(a, b) => a.lerp(b, u),
            Self::Spline { p, t } => {
                // Barry and Goldman's pyramid: three linear steps between the knots.
                let mix = |a: DVec2, b: DVec2, from: f64, to: f64, at: f64| {
                    (a * (to - at) + b * (at - from)) / (to - from)
                };
                let at = t[1] + (t[2] - t[1]) * u;
                let a1 = mix(p[0], p[1], t[0], t[1], at);
                let a2 = mix(p[1], p[2], t[1], t[2], at);
                let a3 = mix(p[2], p[3], t[2], t[3], at);
                let b1 = mix(a1, a2, t[0], t[2], at);
                let b2 = mix(a2, a3, t[1], t[3], at);
                mix(b1, b2, t[1], t[2], at)
            }
        }
    }
    /// Where the inner samples of the span go, as values of `u`: `segments` pieces of equal
    /// length along it, measured on a table of sub-samples.
    fn even(&self, segments: u32) -> Vec<f64> {
        if matches!(self, Self::Straight(..)) {
            return Vec::new();
        }
        let table: Vec<DVec2> = (0..=TABLE)
            .map(|k| self.at(k as f64 / TABLE as f64))
            .collect();
        let mut lengths = vec![0.; TABLE + 1];
        for k in 1..=TABLE {
            lengths[k] = lengths[k - 1] + table[k].distance(table[k - 1]);
        }
        let total = lengths[TABLE];
        (1..segments)
            .map(|s| {
                let target = total * s as f64 / segments as f64;
                let k = (lengths.partition_point(|&l| l <= target) - 1).min(TABLE - 1);
                let step = lengths[k + 1] - lengths[k];
                let within = if step > 0. {
                    (target - lengths[k]) / step
                } else {
                    0.
                };
                (k as f64 + within.clamp(0., 1.)) / TABLE as f64
            })
            .collect()
    }
}

/// A sampled line and where it came from.
#[derive(Debug, Default)]
struct Samples {
    points: Vec<Vec2>,
    /// Whether each sample is a clicked corner.
    corners: Vec<bool>,
    /// The span each sample starts or lies in.
    spans: Vec<usize>,
    /// Whether each sample is a clicked point.
    clicked: Vec<bool>,
}

/// Whether a point is somewhere a mesh vertex cannot be.
fn invalid(point: &Point) -> bool {
    !point.at.is_finite() || point.at.abs().max_element() > FARTHEST
}
fn check(points: &[Point], closed: bool, segments: u32) -> Result<(), String> {
    if !(1..=MAX_SEGMENTS).contains(&segments) {
        return Err(SEGMENTS.into());
    }
    if points.iter().any(invalid) {
        return Err(INVALID.into());
    }
    if points.len() < 2 {
        return Err(TOO_FEW.into());
    }
    if closed && points.len() < 3 {
        return Err(CLOSED_TOO_FEW.into());
    }
    let n = points.len();
    let tolerance = SAME_POINT * size_of(points);
    let spans = if closed { n } else { n - 1 };
    if (0..spans).any(|i| points[i].at.distance(points[(i + 1) % n].at) < tolerance) {
        return Err(SAME.into());
    }
    Ok(())
}
/// `points` sampled. With `poles`, the axis of a lathe, a smooth open end on that axis leaves
/// it square: its neighbour reflected across the axis stands in for the one past the end, so
/// the turned surface closes round at the pole instead of in a point.
fn sampled(
    points: &[Point],
    closed: bool,
    segments: u32,
    poles: Option<Line>,
) -> Result<Samples, String> {
    check(points, closed, segments)?;
    let n = points.len();
    let spans = if closed { n } else { n - 1 };
    let ends = match poles {
        Some(axis) if !closed => {
            let tolerance = ON_AXIS * size_of(points);
            let round = |end: usize, next: usize| {
                let p = points[end];
                (!p.corner && axis.across(p.at).abs() <= tolerance)
                    .then(|| axis.reflect(points[next].at).as_dvec2())
            };
            [round(0, 1), round(n - 1, n - 2)]
        }
        _ => [None; 2],
    };
    let mut out = Samples::default();
    let push = |out: &mut Samples, at: Vec2, corner: bool, span: usize, clicked: bool| {
        out.points.push(at);
        out.corners.push(corner);
        out.spans.push(span);
        out.clicked.push(clicked);
    };
    for i in 0..spans {
        let a = points[i];
        // A clicked point is copied, never evaluated again.
        push(&mut out, a.at, a.corner, i, true);
        let piece = Piece::of(points, closed, segments, i, ends);
        for u in piece.even(segments) {
            push(&mut out, piece.at(u).as_vec2(), false, i, false);
        }
    }
    if !closed {
        let last = points[n - 1];
        push(&mut out, last.at, last.corner, n - 2, true);
    }
    Ok(out)
}
/// The line through `points`: each span between two clicked points in `segments` pieces of
/// equal length, one between two corners. An open line gives the sum of the spans' segments
/// plus one sample, a closed one the sum. The clicked points are among the samples, exact.
pub fn sample(points: &[Point], closed: bool, segments: u32) -> Result<Vec<Vec2>, String> {
    Ok(sampled(points, closed, segments, None)?.points)
}
/// The samples a lathe of `curve` around `axis` is turned from, exactly as [`build`] takes
/// them: a smooth end on the axis is left square, so they can differ from [`sample`] near it.
/// What [`across_axis`] finds in them is what the lathe refuses.
pub fn lathe_samples(curve: &Curve, axis: Line) -> Result<Vec<Vec2>, String> {
    let (points, closed) = full_points(curve)?;
    Ok(sampled(&points, closed, curve.segments, Some(axis))?.points)
}

/// The pairs of segments of `polyline` that cross or touch, each pair in order and the pairs in
/// order of their first segment. It is the test a face of the outline is checked with, on the
/// coordinates the face gets in curve space, so what passes here passes as a face under a frame
/// that does not turn the plane; a frame that does maps it in floats, and a gap below their
/// rounding may then close. Segment `i` runs from sample `i` to the next; an open line has no
/// segment back to its start. Segments that follow each other are a pair only at an open end,
/// when the second goes back along the first: elsewhere a third segment touches them.
pub fn crossings(polyline: &[Vec2], closed: bool) -> Vec<[usize; 2]> {
    let n = polyline.len();
    if n < 3 {
        return Vec::new();
    }
    let Some(flat) = triangulate::relative_flat(polyline) else {
        return Vec::new();
    };
    let pairs = triangulate::touching_sides(&flat);
    if closed {
        return pairs;
    }
    let folds = |k: usize| triangulate::folds_back(flat[k], flat[k + 1], flat[k + 2]);
    let first = folds(0).then_some([0, 1]);
    let last = (n > 3 && folds(n - 3)).then_some([n - 3, n - 2]);
    first
        .into_iter()
        .chain(pairs.into_iter().filter(|pair| pair[1] != n - 1))
        .chain(last)
        .collect()
}
/// The shoelace area of the closed `polyline`: positive when it runs counter-clockwise.
pub fn signed_area(polyline: &[Vec2]) -> f32 {
    let Some(origin) = polyline.first().map(|p| p.as_dvec2()) else {
        return 0.;
    };
    let relative: Vec<DVec2> = polyline.iter().map(|p| p.as_dvec2() - origin).collect();
    let twice: f64 = relative
        .iter()
        .zip(relative.iter().cycle().skip(1))
        .map(|(a, b)| a.perp_dot(*b))
        .sum();
    (twice * 0.5) as f32
}

/// The mesh of `curve` as `shape`, mapped by `frame` from curve space (x right, y up, z toward
/// the camera) into the space of the new piece. A frame that mirrors turns every face around,
/// so the outside stays outside. The refusals say in a sentence what to change.
pub fn build(curve: &Curve, shape: &Shape, frame: Mat4) -> Result<Built, String> {
    if !frame.is_finite() || frame.determinant().abs() <= 1e-8 {
        return Err(FRAME.into());
    }
    let (points, closed) = full_points(curve)?;
    let (data, outline) = match shape {
        Shape::Plate(settings) => {
            plate::check(settings)?;
            if !closed {
                return Err(plate::OPEN.into());
            }
            if points.len() < 3 {
                return Err(plate::TOO_FEW.into());
            }
            let samples = sampled(&points, true, curve.segments, None)?;
            let data = plate(&samples.points, &samples.corners, settings)?;
            (data, samples.points)
        }
        Shape::Lathe(settings) => {
            lathe::check(settings, points.len(), closed)?;
            let samples = sampled(&points, closed, curve.segments, Some(settings.axis))?;
            let data = lathe::revolve(&samples, closed, settings)?;
            (data, samples.points)
        }
    };
    let size = bounds_size(&data);
    let mesh = place(data, frame).map_err(|refusal| {
        // `crossings` passed the outline in curve space; the frame can still close a gap
        // below the rounding of a float, and the person reads it in the plate's words.
        if matches!(shape, Shape::Plate(_)) && refusal == triangulate::CROSSED {
            plate::CROSSED.to_string()
        } else {
            refusal
        }
    })?;
    Ok(Built {
        mesh,
        outline,
        size,
    })
}
fn bounds_size(data: &MeshData) -> Vec3 {
    let mut positions = data.vertices.iter().map(|v| Vec3::from(v.position));
    let Some(first) = positions.next() else {
        return Vec3::ZERO;
    };
    let (min, max) = positions.fold((first, first), |(min, max), p| (min.min(p), max.max(p)));
    max - min
}
/// Curve space to the new piece's: positions by the frame, authored normals by the inverse
/// transpose of its linear part.
fn place(mut data: MeshData, frame: Mat4) -> Result<EditableMesh, String> {
    let normals = Mat3::from_mat4(frame).inverse().transpose();
    let mirrored = frame.determinant() < 0.;
    for vertex in &mut data.vertices {
        vertex.position = frame
            .transform_point3(Vec3::from(vertex.position))
            .to_array();
    }
    for face in &mut data.faces {
        for corner in &mut face.corners {
            if let Some(normal) = corner.normal {
                let turned = (normals * Vec3::from(normal))
                    .try_normalize()
                    .ok_or(FRAME)?;
                corner.normal = Some(turned.to_array());
            }
        }
        if mirrored {
            face.corners.reverse();
        }
    }
    data.complete_edges()?;
    EditableMesh::new(data)
}

/// Sine and cosine of `j` of `n` parts of a turn, exact at each quarter, so the side drawn and
/// the one opposite it land on the drawing plane.
fn turn(j: u32, n: u32) -> (f32, f32) {
    match (4 * j).is_multiple_of(n).then_some(4 * j / n % 4) {
        Some(0) => (0., 1.),
        Some(1) => (1., 0.),
        Some(2) => (0., -1.),
        Some(3) => (-1., 0.),
        _ => (std::f32::consts::TAU * j as f32 / n as f32).sin_cos(),
    }
}
/// Room left free around and between the islands of a generated layout, as a part of the image.
const MARGIN: f32 = 1. / 64.;
