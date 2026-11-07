//! Triangulates the outline of a face. A planar outline is ear clipped in a dominant-axis
//! projection. A folded one bends along a diagonal, chosen by its corner order: starting the
//! list one real corner later bends it along the other diagonal, with no extra stored data.
use glam::{DVec2, DVec3, Vec3};

/// How far a corner may leave the plane of its face, relative to the size of the face, and still
/// count as planar. Below it the face keeps the exact triangles it always had.
const PLANAR: f64 = 1e-5;
/// Sine of the turn below which a corner only sits on a side, like a point left by a cut.
const STRAIGHT: f64 = 1e-4;
/// Cosine between the two sides of a fold. Below it the first diagonal folds the face back over
/// itself, and the other one is used when it does better.
const FOLDED_BACK: f64 = -0.5;
/// Cosine at which the two sides of a fold lie on top of each other: a crossed outline.
const OVERLAPPING: f64 = -0.999;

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
fn outline_normal(p: &[DVec3]) -> DVec3 {
    p.iter()
        .zip(p.iter().cycle().skip(1))
        .take(p.len())
        .fold(DVec3::ZERO, |n, (a, b)| n + a.cross(*b))
}
pub(super) fn polygon(points: &[Vec3]) -> Result<Triangulation, String> {
    let p = relative(points)?;
    let normal = outline_normal(&p)
        .try_normalize()
        .ok_or("Uma face ficaria sem área ou com o contorno cruzado.")?;
    if p.iter().any(|v| v.dot(normal).abs() > PLANAR) {
        return Ok(Triangulation {
            normal: normal.as_vec3(),
            triangles: folded(&p, normal)?,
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
        triangles: clip(&flat)?,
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
fn folded(p: &[DVec3], normal: DVec3) -> Result<Vec<[usize; 3]>, String> {
    // Four real corners bend along a diagonal even when cuts left points on the sides, so
    // cutting a neighbouring face never moves the fold of this one.
    if let &[a, b, c, d] = real_corners_of(p).as_slice() {
        let [from, to] = fold_diagonal(p, [a, b, c, d])?;
        let mut triangles = side(p, from, to)?;
        triangles.extend(side(p, to, from)?);
        return Ok(triangles);
    }
    let u = normal.any_orthonormal_vector();
    let v = normal.cross(u);
    let flat: Vec<_> = p.iter().map(|q| DVec2::new(q.dot(u), q.dot(v))).collect();
    clip(&flat)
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
        return Err("O contorno de uma face cruza ou toca a si mesmo.".into());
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
    if let &[x, y, z] = ids.as_slice() {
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
    Ok(clip(&flat)?
        .into_iter()
        .map(|triangle| triangle.map(|i| ids[i]))
        .collect())
}
/// Ear clipping of a simple outline, already flat.
fn clip(flat: &[DVec2]) -> Result<Vec<[usize; 3]>, String> {
    const EPS: f64 = 1e-10;
    let n = flat.len();
    for i in 0..n {
        if flat[i].distance_squared(flat[(i + 1) % n]) < EPS * EPS {
            return Err("Dois cantos seguidos de uma face coincidem.".into());
        }
        for j in i + 1..n {
            if j == (i + 1) % n || i == (j + 1) % n {
                continue;
            }
            let (a, b, c, d) = (flat[i], flat[(i + 1) % n], flat[j], flat[(j + 1) % n]);
            let overlaps = (a.min(b) - DVec2::splat(EPS)).cmple(c.max(d)).all()
                && (c.min(d) - DVec2::splat(EPS)).cmple(a.max(b)).all();
            if overlaps
                && cross(a, b, c) * cross(a, b, d) <= EPS * EPS
                && cross(c, d, a) * cross(c, d, b) <= EPS * EPS
            {
                return Err("O contorno de uma face cruza ou toca a si mesmo.".into());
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
    if (0..n).all(|i| cross(flat[i], flat[(i + 1) % n], flat[(i + 2) % n]) * sign > EPS) {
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
            if cross(a, b, c) * sign <= EPS {
                continue;
            }
            if remaining.iter().any(|id| {
                !ids.contains(id)
                    && cross(a, b, flat[*id]) * sign >= -EPS
                    && cross(b, c, flat[*id]) * sign >= -EPS
                    && cross(c, a, flat[*id]) * sign >= -EPS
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
