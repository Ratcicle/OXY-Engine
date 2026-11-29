//! Torno: a profile turned around an axis, with poles where its ends touch the axis.
use super::{
    super::{MeshData, primitives::Builder},
    CLOSED_TOO_FEW, Curve, Lathe, Line, MARGIN, MAX_SIDES, MIN_SIDES, ON_AXIS, Piece, Point,
    SAME_POINT, Samples, TABLE, crossings, full_points, signed_area, size, size_of, turn,
};
use glam::{DVec2, Vec2, Vec3};

const SIDES: &str = "Lados vai de 3 a 64.";
const TOO_FEW: &str = "O perfil precisa de ao menos 2 pontos.";
const ALL_ON_AXIS: &str = "O perfil está todo sobre o eixo.";
const CROSSES: &str = "O perfil cruza o eixo; desenhe só de um lado da linha do eixo.";
const ONLY_ENDS: &str = "Só as pontas do perfil podem tocar o eixo.";
const CLOSED_TOUCHES: &str = "Um perfil fechado não pode tocar o eixo.";
const SELF: &str = "O perfil cruza ou toca a si mesmo.";
const NOT_CLOSED: &str = "Só um contorno fechado tem metades; este já é um perfil aberto.";
const NO_CROSSING: &str = "O contorno não cruza o eixo.";
const MANY_CROSSINGS: &str =
    "O contorno cruza o eixo mais de duas vezes; desenhe o perfil de um lado só.";
const EMPTY_SIDE: &str = "Não há pontos desse lado do eixo.";
/// Halvings of a span to find where it meets the axis: far below the rounding of an f32.
const BISECTIONS: usize = 60;

/// A side of an axis: Positive is the right of a vertical axis, or above a horizontal one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    Positive,
    Negative,
}

pub(super) fn check(lathe: &Lathe, points: usize, closed: bool) -> Result<(), String> {
    if !(MIN_SIDES..=MAX_SIDES).contains(&lathe.sides) {
        return Err(SIDES.into());
    }
    if points < 2 {
        return Err(TOO_FEW.into());
    }
    if closed && points < 3 {
        return Err(CLOSED_TOO_FEW.into());
    }
    Ok(())
}
fn closed_crosses(axis: Line) -> String {
    match axis {
        Line::Vertical => {
            "O contorno fechado cruza o eixo; use a metade da direita ou a da esquerda."
        }
        Line::Horizontal => "O contorno fechado cruza o eixo; use a metade de cima ou a de baixo.",
    }
    .into()
}
/// How far from the axis `p` is, signed, and where along it.
fn radial(axis: Line, p: Vec2) -> (f32, f32) {
    match axis {
        Line::Vertical => (p.x, p.y),
        Line::Horizontal => (p.y, p.x),
    }
}
/// The side of the axis a line is drawn on: the side of its point farthest from the axis.
fn drawn_side(points: &[Vec2], axis: Line) -> Option<f32> {
    let far = points
        .iter()
        .map(|p| axis.across(*p))
        .fold(0f32, |far, r| if r.abs() > far.abs() { r } else { far });
    (far != 0.).then(|| far.signum())
}
/// The samples of `polyline` on the other side of the axis from the one it is drawn on, for
/// the overlay to paint: a lathe refuses them.
pub fn across_axis(polyline: &[Vec2], axis: Line) -> Vec<usize> {
    let tolerance = ON_AXIS * size(polyline);
    let Some(sign) = drawn_side(polyline, axis) else {
        return Vec::new();
    };
    (0..polyline.len())
        .filter(|&i| axis.across(polyline[i]) * sign < -tolerance)
        .collect()
}
/// Where the first and the last end of an open profile lie along the axis, or none for an end
/// on the axis, which closes in a point and needs no cap. The editor names the caps by these
/// heights ("Tampar embaixo", "em cima"), never by the order of the clicks. A closed profile
/// has no ends.
pub fn lathe_ends(points: &[Point], closed: bool, axis: Line) -> [Option<f32>; 2] {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return [None; 2];
    };
    if closed || points.len() < 2 {
        return [None; 2];
    }
    let tolerance = ON_AXIS * size_of(points);
    [first, last].map(|p| {
        let (r, h) = radial(axis, p.at);
        (r.abs() > tolerance).then_some(h)
    })
}

/// The lathe of a sampled `profile`, in curve space: `corners` marks the samples where smooth
/// normals break. An open profile with s samples, p ends on the axis and c caps gives
/// N·(s − p) + p vertices and N·(s − 1) + c faces; a closed one, a ring of N·s of each.
pub fn lathe(
    profile: &[Vec2],
    closed: bool,
    corners: &[bool],
    lathe: &Lathe,
) -> Result<MeshData, String> {
    check(lathe, profile.len(), closed)?;
    let n = profile.len();
    let spans = if closed { n } else { n - 1 };
    let samples = Samples {
        points: profile.to_vec(),
        corners: (0..n)
            .map(|i| corners.get(i).copied().unwrap_or(false))
            .collect(),
        spans: (0..n).map(|i| i.min(spans - 1)).collect(),
        clicked: vec![true; n],
    };
    revolve(&samples, closed, lathe)
}

pub(super) fn revolve(samples: &Samples, closed: bool, lathe: &Lathe) -> Result<MeshData, String> {
    check(lathe, samples.points.len(), closed)?;
    let points = &samples.points;
    let n = points.len();
    let axis = lathe.axis;
    let size = size(points);
    let tolerance = ON_AXIS * size;
    let rh: Vec<(f32, f32)> = points.iter().map(|p| radial(axis, *p)).collect();
    let Some(sign) =
        drawn_side(points, axis).filter(|_| rh.iter().any(|(r, _)| r.abs() > tolerance))
    else {
        return Err(ALL_ON_AXIS.into());
    };
    let across = |i: usize| rh[i].0 * sign < -tolerance;
    if (0..n).any(|i| samples.clicked[i] && across(i)) {
        return Err(if closed {
            closed_crosses(axis)
        } else {
            CROSSES.into()
        });
    }
    if let Some(i) = (0..n).find(|&i| across(i)) {
        let clicked = samples.clicked.iter().filter(|c| **c).count();
        let span = samples.spans[i];
        return Err(format!(
            "O trecho entre os pontos {} e {} passa do eixo; afaste-os do eixo.",
            span + 1,
            (span + 1) % clicked + 1
        ));
    }
    let on = |i: usize| rh[i].0.abs() <= tolerance;
    if closed && (0..n).any(on) {
        return Err(CLOSED_TOUCHES.into());
    }
    if (1..n - 1).any(on) {
        return Err(ONLY_ENDS.into());
    }
    if !crossings(points, closed).is_empty()
        || (!closed && points[0].distance(points[n - 1]) < SAME_POINT * size)
    {
        return Err(SELF.into());
    }
    let pole = |i: usize| !closed && (i == 0 || i == n - 1) && on(i);
    // The profile as distance from the axis and height along it.
    let profile: Vec<Vec2> = (0..n)
        .map(|i| Vec2::new(if pole(i) { 0. } else { rh[i].0.abs() }, rh[i].1))
        .collect();
    // Closed to the axis by its feet, the profile encloses what the lathe holds.
    let mut enclosed = profile.clone();
    if !closed {
        enclosed.push(Vec2::new(0., profile[n - 1].y));
        enclosed.push(Vec2::new(0., profile[0].y));
    }
    let area = signed_area(&enclosed);
    let (along, out) = match axis {
        Line::Vertical => (Vec3::Y, Vec3::X * sign),
        Line::Horizontal => (Vec3::X, Vec3::Y * sign),
    };
    // Faces from one sample to the next, then a step around, face to the right of the profile
    // when the drawn side, the axis and the depth turn as x, y and z do.
    let handed = out.cross(along).dot(Vec3::Z) > 0.;
    let forward = (area >= 0.) == handed;
    let sides = lathe.sides;
    let around: Vec<Vec3> = (0..sides)
        .map(|j| {
            let (sin, cos) = turn(j, sides);
            out * cos + Vec3::Z * sin
        })
        .collect();
    let mut b = Builder::default();
    let mut ids = Vec::with_capacity(n);
    let mut positions = Vec::with_capacity(n);
    for (i, p) in profile.iter().enumerate() {
        if pole(i) {
            let at = along * p.y;
            let id = b.vertex(at)?;
            ids.push(vec![id; sides as usize]);
            positions.push(vec![at; sides as usize]);
            continue;
        }
        let ring: Vec<Vec3> = around.iter().map(|d| along * p.y + *d * p.x).collect();
        ids.push(
            ring.iter()
                .map(|at| b.vertex(*at))
                .collect::<Result<_, _>>()?,
        );
        positions.push(ring);
    }
    let edges = if closed { n } else { n - 1 };
    // Each edge's normal in the profile's plane, away from what it encloses.
    let outward = if area >= 0. { 1. } else { -1. };
    let edge_normal: Vec<Vec2> = (0..edges)
        .map(|e| {
            let d = profile[(e + 1) % n] - profile[e];
            (Vec2::new(d.y, -d.x) * outward).normalize()
        })
        .collect();
    let profile_normal = |i: usize, e: usize| {
        let before = if closed {
            Some((i + n - 1) % n)
        } else {
            (i > 0).then(|| i - 1)
        };
        let after = if closed || i < n - 1 { Some(i) } else { None };
        match (before, after) {
            (Some(x), Some(y)) if lathe.smooth && !samples.corners[i] => (edge_normal[x]
                + edge_normal[y])
                .try_normalize()
                .unwrap_or(edge_normal[e]),
            _ => edge_normal[e],
        }
    };
    let uv = UvLayout::new(&profile, closed, lathe, &pole);
    let c = sides as usize;
    for e in 0..edges {
        let (i, k) = (e, (e + 1) % n);
        for j in 0..c {
            let next = (j + 1) % c;
            let mut corners: Vec<(usize, usize)> = vec![(i, j), (k, j), (k, next), (i, next)];
            if pole(i) {
                corners.remove(3);
            } else if pole(k) {
                corners.remove(2);
            }
            if !forward {
                corners.reverse();
            }
            let face_ids: Vec<u32> = corners.iter().map(|&(s, a)| ids[s][a]).collect();
            let at: Vec<Vec3> = corners.iter().map(|&(s, a)| positions[s][a]).collect();
            let uvs: Vec<Vec2> = corners
                .iter()
                .map(|&(s, a)| {
                    let v = uv.v(e, s == k);
                    if pole(s) {
                        Vec2::new((uv.u(j, forward) + uv.u(j + 1, forward)) * 0.5, v)
                    } else {
                        Vec2::new(uv.u(if a == j { j } else { j + 1 }, forward), v)
                    }
                })
                .collect();
            let flat = newell(&at);
            let normals: Vec<Vec3> = if lathe.smooth {
                corners
                    .iter()
                    .map(|&(s, a)| {
                        let normal = profile_normal(s, e);
                        if pole(s) {
                            if samples.corners[s] || normal.y.abs() < 1e-6 {
                                flat
                            } else {
                                along * normal.y.signum()
                            }
                        } else {
                            (around[a] * normal.x + along * normal.y).normalize()
                        }
                    })
                    .collect()
            } else {
                vec![flat]
            };
            b.face(&face_ids, &uvs, &normals)?;
        }
    }
    if !closed {
        for (end, wanted, index) in [(0, lathe.cap_first, 0), (n - 1, lathe.cap_last, 1)] {
            if !wanted || pole(end) {
                continue;
            }
            let mut order: Vec<usize> = (0..c).collect();
            if end != 0 {
                order.reverse();
            }
            if !forward {
                order.reverse();
            }
            let face_ids: Vec<u32> = order.iter().map(|&j| ids[end][j]).collect();
            let at: Vec<Vec3> = order.iter().map(|&j| positions[end][j]).collect();
            let normal = along * newell(&at).dot(along).signum();
            let mut uvs: Vec<Vec2> = order.iter().map(|&j| uv.cap(index, j, sides)).collect();
            let center = uv.cap_center(index);
            if (uvs[1] - uvs[0]).perp_dot(uvs[2] - uvs[0]) > 0. {
                // The image reads on the cap as it is drawn, never mirrored.
                for uv in &mut uvs {
                    uv.x = 2. * center.x - uv.x;
                }
            }
            b.face(&face_ids, &uvs, &[normal])?;
        }
    }
    Ok(b.data)
}
/// The normal of the polygon `points` in their order.
fn newell(points: &[Vec3]) -> Vec3 {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .fold(Vec3::ZERO, |n, (a, b)| n + a.cross(*b))
        .normalize_or(Vec3::Y)
}

/// Where the parts of a lathe go on the image at one density: the wall on top, as wide as the
/// way around at the profile's mean distance from the axis and as tall as the profile is long,
/// and the caps as discs below it.
struct UvLayout {
    density: f32,
    sides: u32,
    /// The wall's width, in metres.
    width: f32,
    /// How far along the profile each sample is, in metres, and the total at the end.
    along: Vec<f32>,
    /// Each cap's radius and centre, first and last end.
    caps: [Option<(f32, Vec2)>; 2],
}
impl UvLayout {
    fn new(profile: &[Vec2], closed: bool, lathe: &Lathe, pole: &impl Fn(usize) -> bool) -> Self {
        let n = profile.len();
        let edges = if closed { n } else { n - 1 };
        let mut along = vec![0.];
        let mut mean = 0.;
        for e in 0..edges {
            let (a, b) = (profile[e], profile[(e + 1) % n]);
            let length = a.distance(b);
            along.push(along[e] + length);
            mean += (a.x + b.x) * 0.5 * length;
        }
        let length = along[edges];
        let width = std::f32::consts::TAU * mean / length;
        let radii = [
            (!closed && lathe.cap_first && !pole(0)).then(|| profile[0].x),
            (!closed && lathe.cap_last && !pole(n - 1)).then(|| profile[n - 1].x),
        ];
        let diameters: Vec<f32> = radii.iter().flatten().map(|r| r * 2.).collect();
        let mut density = (1. - 2. * MARGIN) / width;
        if diameters.is_empty() {
            density = density.min((1. - 2. * MARGIN) / length);
        } else {
            let tallest = diameters.iter().copied().fold(0., f32::max);
            let wide: f32 = diameters.iter().sum();
            density = density
                .min((1. - 3. * MARGIN) / (length + tallest))
                .min((1. - (diameters.len() as f32 + 1.) * MARGIN) / wide);
        }
        let top = 2. * MARGIN + length * density;
        let mut left = MARGIN;
        let caps = radii.map(|radius| {
            radius.map(|r| {
                let center = Vec2::new(left + r * density, top + r * density);
                left += 2. * r * density + MARGIN;
                (r, center)
            })
        });
        Self {
            density,
            sides: lathe.sides,
            width,
            along,
            caps,
        }
    }
    /// Across the wall, at step `j` around; mirrored when the faces run the other way, so the
    /// image is never read backwards.
    fn u(&self, j: usize, forward: bool) -> f32 {
        let step = if forward {
            j as f32
        } else {
            self.sides as f32 - j as f32
        };
        MARGIN + step / self.sides as f32 * self.width * self.density
    }
    /// Down the wall, at the start or the end of edge `e` of the profile.
    fn v(&self, e: usize, end: bool) -> f32 {
        MARGIN + self.along[e + usize::from(end)] * self.density
    }
    fn cap_center(&self, index: usize) -> Vec2 {
        self.caps[index].map_or(Vec2::ZERO, |(_, center)| center)
    }
    fn cap(&self, index: usize, j: usize, sides: u32) -> Vec2 {
        let Some((r, center)) = self.caps[index] else {
            return Vec2::ZERO;
        };
        let (sin, cos) = turn(j as u32, sides);
        center + Vec2::new(cos, sin) * r * self.density
    }
}

/// One side of a closed curve that crosses the axis, as an open profile whose ends lie on the
/// axis: the clicked points on that side, between the two places where the line meets the
/// axis. For a whole silhouette drawn across the axis ("Usar a metade da direita").
pub fn half(curve: &Curve, axis: Line, which: Half) -> Result<Curve, String> {
    let (points, closed) = full_points(curve)?;
    if !closed {
        return Err(NOT_CLOSED.into());
    }
    super::check(&points, true, curve.segments)?;
    let n = points.len();
    let tolerance = f64::from(ON_AXIS * size_of(&points));
    let across = |p: DVec2| match axis {
        Line::Vertical => p.x,
        Line::Horizontal => p.y,
    };
    let class = |r: f64| {
        if r > tolerance {
            1
        } else if r < -tolerance {
            -1
        } else {
            0
        }
    };
    let pieces: Vec<Piece> = (0..n)
        .map(|i| Piece::of(&points, true, curve.segments, i, [None; 2]))
        .collect();
    // The line walked finely: each span from its clicked point, TABLE steps.
    struct Step {
        at: DVec2,
        span: usize,
        u: f64,
        side: i8,
    }
    let steps: Vec<Step> = (0..n)
        .flat_map(|span| (0..TABLE).map(move |k| (span, k)))
        .map(|(span, k)| {
            let u = k as f64 / TABLE as f64;
            let at = if k == 0 {
                points[span].at.as_dvec2()
            } else {
                pieces[span].at(u)
            };
            Step {
                at,
                span,
                u,
                side: class(across(at)),
            }
        })
        .collect();
    let m = steps.len();
    let Some(start) = steps.iter().position(|s| s.side != 0) else {
        return Err(ALL_ON_AXIS.into());
    };
    // Where the side changes: the last step on one side and the first on the other.
    let mut changes = Vec::new();
    let mut last = start;
    for offset in 1..=m {
        let k = (start + offset) % m;
        if steps[k].side == 0 {
            continue;
        }
        if steps[k].side != steps[last].side {
            changes.push([last, k]);
        }
        last = k;
    }
    let (first, second) = match changes.as_slice() {
        [] => return Err(NO_CROSSING.into()),
        &[first, second] => (first, second),
        _ => return Err(MANY_CROSSINGS.into()),
    };
    let wanted = match which {
        Half::Positive => 1,
        Half::Negative => -1,
    };
    let (enter, leave) = if steps[first[1]].side == wanted {
        (first, second)
    } else {
        (second, first)
    };
    let clicked = |k: usize| k.is_multiple_of(TABLE);
    // Where the line meets the axis between two steps on either side of it.
    let meeting = |[from, to]: [usize; 2]| -> Point {
        let between: Vec<usize> = (1..(to + m - from) % m).map(|d| (from + d) % m).collect();
        if !between.is_empty() {
            // On the axis for a while: at a clicked point there if there is one.
            let k = between
                .iter()
                .copied()
                .find(|&k| clicked(k))
                .unwrap_or(between[between.len() / 2]);
            return Point {
                at: axis.onto(steps[k].at.as_vec2()),
                corner: clicked(k) && points[k / TABLE].corner,
            };
        }
        let piece = &pieces[steps[from].span];
        let (mut low, mut high) = (
            steps[from].u,
            if steps[to].span == steps[from].span {
                steps[to].u
            } else {
                1.
            },
        );
        let side = steps[from].side;
        for _ in 0..BISECTIONS {
            let middle = (low + high) * 0.5;
            if (across(piece.at(middle)) > 0.) == (side > 0) {
                low = middle;
            } else {
                high = middle;
            }
        }
        Point {
            at: axis.onto(piece.at((low + high) * 0.5).as_vec2()),
            corner: false,
        }
    };
    let inside: Vec<Point> = (0..(leave[0] + m - enter[1]) % m + 1)
        .map(|d| (enter[1] + d) % m)
        .filter(|&k| clicked(k))
        .map(|k| points[k / TABLE])
        .collect();
    if inside.is_empty() {
        return Err(EMPTY_SIDE.into());
    }
    let mut profile = vec![meeting(enter)];
    profile.extend(inside);
    profile.push(meeting(leave));
    Ok(Curve {
        points: profile,
        closed: false,
        segments: curve.segments,
        mirror: None,
    })
}
