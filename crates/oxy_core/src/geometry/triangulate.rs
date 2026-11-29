//! Triangulates the outline of a face. A planar outline is ear clipped in a dominant-axis
//! projection. A folded one bends along a diagonal, chosen by its corner order: starting the
//! list one real corner later bends it along the other diagonal, with no extra stored data.
use super::ComponentId;
use glam::{DVec2, DVec3, Vec2, Vec3};

/// How far a corner may leave the plane of its face, relative to the size of the face, and still
/// count as planar. Below it the face keeps the exact triangles it always had.
const PLANAR: f64 = 1e-5;
/// Sine of the turn below which a corner only sits on a side, like a point left by a cut.
const STRAIGHT: f64 = 1e-4;
/// How far a triangle may leave the plane of its neighbour, relative to the size of the face, and
/// still be the same flat part. As wide as STRAIGHT, so a point that only sits on a side is no bend.
const SAME_PLANE: f64 = STRAIGHT;
/// Cosine between the two sides of a fold. Below it the first diagonal folds the face back over
/// itself, and the other one is used when it does better.
const FOLDED_BACK: f64 = -0.5;
/// Cosine at which the two sides of a fold lie on top of each other: a crossed outline.
const OVERLAPPING: f64 = -0.999;
/// What ear clipping takes for zero.
const EPS: f64 = 1e-10;
/// How far from a line a corner of a folded face must be, in its projection, to be off it: as wide
/// as the rounding of a float position. Three corners in line there, as along a ridge, must stay
/// in line when the face is rotated.
const FOLDED_EPS: f64 = 1e-6;
/// The refusal of a face whose outline crosses or touches itself. A drawn curve tells it apart,
/// to say it in its own words.
pub(crate) const CROSSED: &str = "O contorno de uma face cruza ou toca a si mesmo.";

/// What ear clipping takes for a corner in line.
#[derive(Clone, Copy)]
enum Straight {
    /// Up to this much of the cross product, as a planar face always had it.
    Area(f64),
    /// Up to this far from the line. A length, because the cross product of the small corners of
    /// a rounded detail is tiny however much they turn.
    Distance(f64),
}
impl Straight {
    /// The cross product at the limit, for a line through `a` and `b`.
    fn over(self, a: DVec2, b: DVec2) -> f64 {
        match self {
            Self::Area(area) => area,
            Self::Distance(distance) => distance * a.distance(b),
        }
    }
}

pub(super) struct Triangulation {
    pub normal: Vec3,
    pub triangles: Vec<[usize; 3]>,
    pub folded: bool,
}

fn cross(a: DVec2, b: DVec2, c: DVec2) -> f64 {
    (b - a).perp_dot(c - a)
}
/// Relative coordinates avoid cancellation far from the origin.
fn relative(points: &[Vec3]) -> Result<Vec<DVec3>, String> {
    let origin = points[0];
    let scale = points
        .iter()
        .map(|p| p.distance(origin))
        .fold(0f32, f32::max);
    if scale < 1e-8 {
        return Err("Uma face ficaria degenerada.".into());
    }
    Ok(points
        .iter()
        .map(|p| ((*p - origin) / scale).as_dvec3())
        .collect())
}
/// `relative` for an outline already flat in its plane, as a drawn curve is: the coordinates a
/// face of it gets when the plane is not turned. None when it has no size.
pub(crate) fn relative_flat(points: &[Vec2]) -> Option<Vec<DVec2>> {
    let lifted: Vec<Vec3> = points.iter().map(|p| p.extend(0.)).collect();
    Some(
        relative(&lifted)
            .ok()?
            .into_iter()
            .map(|v| DVec2::new(v.x, v.y))
            .collect(),
    )
}
fn outline_normal(p: &[DVec3]) -> DVec3 {
    p.iter()
        .zip(p.iter().cycle().skip(1))
        .take(p.len())
        .fold(DVec3::ZERO, |n, (a, b)| n + a.cross(*b))
}
/// `vertices` names the vertex at each corner of `points`.
pub(super) fn polygon(points: &[Vec3], vertices: &[ComponentId]) -> Result<Triangulation, String> {
    let p = relative(points)?;
    let normal = outline_normal(&p)
        .try_normalize()
        .ok_or("Uma face ficaria sem área ou com o contorno cruzado.")?;
    if p.iter().any(|v| v.dot(normal).abs() > PLANAR) {
        return Ok(Triangulation {
            normal: normal.as_vec3(),
            triangles: folded(&p, vertices, normal)?,
            folded: true,
        });
    }
    let axis = normal.abs().max_position();
    let flat: Vec<_> = p
        .iter()
        .map(|v| match axis {
            0 => DVec2::new(v.y, v.z),
            1 => DVec2::new(v.z, v.x),
            _ => DVec2::new(v.x, v.y),
        })
        .collect();
    Ok(Triangulation {
        normal: normal.as_vec3(),
        triangles: clip(&flat, Straight::Area(EPS))?,
        folded: false,
    })
}
/// Corners where the outline really turns, in outline order.
fn real_corners_of(p: &[DVec3]) -> Vec<usize> {
    let n = p.len();
    (0..n)
        .filter(|&i| {
            let before = p[i] - p[(i + n - 1) % n];
            let after = p[(i + 1) % n] - p[i];
            before.cross(after).length() > STRAIGHT * before.length() * after.length()
        })
        .collect()
}
pub(super) fn real_corners(points: &[Vec3]) -> Result<Vec<usize>, String> {
    Ok(real_corners_of(&relative(points)?))
}
/// The inner sides of `triangles` where the surface leaves one plane, as sorted corner pairs.
pub(super) fn bends(
    points: &[Vec3],
    triangles: impl Iterator<Item = [usize; 3]>,
) -> Result<Vec<[usize; 2]>, String> {
    let p = relative(points)?;
    let mut sides: Vec<_> = triangles
        .flat_map(|[a, b, c]| [([a, b], c), ([b, c], a), ([c, a], b)])
        .map(|([x, y], apex)| ([x.min(y), x.max(y)], apex))
        .collect();
    sides.sort_unstable();
    let bends_at = |[a, b]: [usize; 2], c: usize, d: usize| {
        let along = p[b] - p[a];
        let (first, second) = (along.cross(p[c] - p[a]), along.cross(p[d] - p[a]));
        // The larger triangle gives the steadier plane: a sliver's normal is mostly noise.
        let (plane, apex) = if first.length_squared() >= second.length_squared() {
            (first, d)
        } else {
            (second, c)
        };
        (p[apex] - p[a]).dot(plane).abs() > SAME_PLANE * plane.length()
    };
    Ok(sides
        .windows(2)
        .filter(|pair| pair[0].0 == pair[1].0 && bends_at(pair[0].0, pair[0].1, pair[1].1))
        .map(|pair| pair[0].0)
        .collect())
}
fn folded(p: &[DVec3], vertices: &[ComponentId], normal: DVec3) -> Result<Vec<[usize; 3]>, String> {
    let real = real_corners_of(p);
    // Four real corners bend along a diagonal even when cuts left points on the sides, so
    // cutting a neighbouring face never moves the fold of this one.
    if let &[a, b, c, d] = real.as_slice() {
        let [from, to] = fold_diagonal(p, [a, b, c, d])?;
        let mut triangles = side(p, from, to)?;
        triangles.extend(side(p, to, from)?);
        return Ok(triangles);
    }
    let u = normal.any_orthonormal_vector();
    let v = normal.cross(u);
    let flat = |i: usize| DVec2::new(p[i].dot(u), p[i].dot(v));
    if real.len() < 3 {
        return clip(
            &(0..p.len()).map(flat).collect::<Vec<_>>(),
            Straight::Area(EPS),
        );
    }
    // Ear clipping follows the direction of the list, and inverting a face reverses it. The
    // first corner stays where it is, so the two beside it settle a direction both lists share.
    // Which vertices they are, not where: moving the face must not move its folds.
    let forward = vertices[real[1]] <= vertices[real[real.len() - 1]];
    let order: Vec<usize> = if forward {
        real.clone()
    } else {
        std::iter::once(real[0])
            .chain(real[1..].iter().rev().copied())
            .collect()
    };
    let n = p.len();
    let next_real = |corner: usize| real[real.partition_point(|&r| r <= corner) % real.len()];
    let mut triangles = Vec::with_capacity(n - 2);
    let outline: Vec<_> = order.iter().map(|&i| flat(i)).collect();
    // A detail finer than the rounding of a position can still be cut, as on a planar face.
    for triangle in clip(&outline, Straight::Distance(FOLDED_EPS))
        .or_else(|_| clip(&outline, Straight::Area(EPS)))?
    {
        let [a, b, c] = triangle.map(|i| order[i]);
        let [a, b, c] = if forward { [a, b, c] } else { [c, b, a] };
        // The real corners alone decide the fold; a point on a side only splits its triangle.
        let mut ring = Vec::with_capacity(3);
        for (from, to) in [(a, b), (b, c), (c, a)] {
            ring.push(from);
            if next_real(from) == to {
                ring.extend((from + 1..).map(|i| i % n).take_while(|&i| i != to));
            }
        }
        triangles.extend(planar(p, &ring)?);
    }
    Ok(triangles)
}
fn fold_diagonal(p: &[DVec3], [a, b, c, d]: [usize; 4]) -> Result<[usize; 2], String> {
    let normal = |[x, y, z]: [usize; 3]| {
        let area = (p[y] - p[x]).cross(p[z] - p[x]);
        (area.length_squared() > 1e-18).then(|| area.normalize())
    };
    let bend = |first, second| Some(normal(first)?.dot(normal(second)?));
    let along_first = bend([a, b, c], [a, c, d]);
    let along_second = bend([b, c, d], [b, d, a]);
    let (diagonal, cosine) = match (along_first, along_second) {
        (Some(x), Some(y)) if x >= FOLDED_BACK || x >= y => ([a, c], x),
        (Some(_), Some(y)) | (None, Some(y)) => ([b, d], y),
        (Some(x), None) => ([a, c], x),
        (None, None) => return Err("Uma face ficaria sem área.".into()),
    };
    if cosine < OVERLAPPING {
        return Err(CROSSED.into());
    }
    Ok(diagonal)
}
/// Triangles of the outline from corner `from` to corner `to`, closed by the fold. It is planar:
/// three real corners and the points that sit on their sides.
fn side(p: &[DVec3], from: usize, to: usize) -> Result<Vec<[usize; 3]>, String> {
    let n = p.len();
    let mut ids = vec![from];
    while *ids.last().unwrap() != to {
        ids.push((ids.last().unwrap() + 1) % n);
    }
    planar(p, &ids)
}
/// Triangles of the planar polygon through the corners `ids`, in their order.
fn planar(p: &[DVec3], ids: &[usize]) -> Result<Vec<[usize; 3]>, String> {
    if let &[x, y, z] = ids {
        return Ok(vec![[x, y, z]]);
    }
    let points: Vec<_> = ids.iter().map(|&i| p[i]).collect();
    let normal = outline_normal(&points)
        .try_normalize()
        .ok_or("Uma face ficaria sem área.")?;
    let u = normal.any_orthonormal_vector();
    let v = normal.cross(u);
    let flat: Vec<_> = points
        .iter()
        .map(|q| DVec2::new(q.dot(u), q.dot(v)))
        .collect();
    Ok(clip(&flat, Straight::Area(EPS))?
        .into_iter()
        .map(|triangle| triangle.map(|i| ids[i]))
        .collect())
}
/// Whether the sides `i` and `j` of the closed outline `flat`, which do not follow each other,
/// cross or touch. The one test of a self-crossing outline: `clip` refuses a face with it, and
/// a drawn curve paints the sides it finds before the face exists.
fn sides_touch(flat: &[DVec2], i: usize, j: usize) -> bool {
    let n = flat.len();
    let (a, b, c, d) = (flat[i], flat[(i + 1) % n], flat[j], flat[(j + 1) % n]);
    let overlaps = (a.min(b) - DVec2::splat(EPS)).cmple(c.max(d)).all()
        && (c.min(d) - DVec2::splat(EPS)).cmple(a.max(b)).all();
    overlaps
        && cross(a, b, c) * cross(a, b, d) <= EPS * EPS
        && cross(c, d, a) * cross(c, d, b) <= EPS * EPS
}
/// The pairs of sides of the closed outline `flat` that cross or touch, each pair in order and
/// the pairs in order of their first side. Side `i` runs from corner `i` to the next one.
/// `flat` must be normalised as a face's outline is: relative to its first corner and divided
/// by its largest distance from it.
pub(crate) fn touching_sides(flat: &[DVec2]) -> Vec<[usize; 2]> {
    let n = flat.len();
    let mut pairs = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            if j == (i + 1) % n || i == (j + 1) % n {
                continue;
            }
            if sides_touch(flat, i, j) {
                pairs.push([i, j]);
            }
        }
    }
    pairs
}
/// Whether the side from `b` to `c` goes back along the side from `a` to `b`, which it follows:
/// the two overlap from `b` on. Normalised as for [`touching_sides`], which never pairs them.
pub(crate) fn folds_back(a: DVec2, b: DVec2, c: DVec2) -> bool {
    cross(a, b, c).abs() <= EPS && (b - a).dot(c - b) < 0.
}
/// Ear clipping of a simple outline, already flat. A corner turns, and lies inside an ear, by
/// more than `straight`.
fn clip(flat: &[DVec2], straight: Straight) -> Result<Vec<[usize; 3]>, String> {
    let n = flat.len();
    for i in 0..n {
        if flat[i].distance_squared(flat[(i + 1) % n]) < EPS * EPS {
            return Err("Dois cantos seguidos de uma face coincidem.".into());
        }
        for j in i + 1..n {
            if j == (i + 1) % n || i == (j + 1) % n {
                continue;
            }
            if sides_touch(flat, i, j) {
                return Err(CROSSED.into());
            }
        }
    }
    let area = flat
        .iter()
        .zip(flat.iter().cycle().skip(1))
        .take(n)
        .map(|(a, b)| a.perp_dot(*b))
        .sum::<f64>();
    if area.abs() < EPS {
        return Err("Uma face ficaria sem área.".into());
    }
    let sign = area.signum();
    // Preserve the established primitive diagonals for strictly convex polygons.
    if (0..n).all(|i| {
        let (a, b, c) = (flat[i], flat[(i + 1) % n], flat[(i + 2) % n]);
        cross(a, b, c) * sign > straight.over(a, c)
    }) {
        return Ok((1..n - 1).map(|i| [0, i, i + 1]).collect());
    }
    let mut remaining: Vec<_> = (0..n).collect();
    let mut triangles = Vec::with_capacity(n - 2);
    while remaining.len() > 3 {
        let mut ear = None;
        for i in 0..remaining.len() {
            let ids = [
                remaining[(i + remaining.len() - 1) % remaining.len()],
                remaining[i],
                remaining[(i + 1) % remaining.len()],
            ];
            let [a, b, c] = ids.map(|id| flat[id]);
            if cross(a, b, c) * sign <= straight.over(a, c) {
                continue;
            }
            if remaining.iter().any(|id| {
                !ids.contains(id)
                    && cross(a, b, flat[*id]) * sign >= -straight.over(a, b)
                    && cross(b, c, flat[*id]) * sign >= -straight.over(b, c)
                    && cross(c, a, flat[*id]) * sign >= -straight.over(c, a)
            }) {
                continue;
            }
            ear = Some((i, ids));
            break;
        }
        let Some((i, ids)) = ear else {
            return Err(
                "Não foi possível dividir o contorno de uma face em triângulos sem degenerá-la."
                    .into(),
            );
        };
        triangles.push(ids);
        remaining.remove(i);
    }
    if cross(flat[remaining[0]], flat[remaining[1]], flat[remaining[2]]).abs() < EPS {
        return Err("Uma face ficaria com um triângulo degenerado.".into());
    }
    triangles.push([remaining[0], remaining[1], remaining[2]]);
    Ok(triangles)
}
