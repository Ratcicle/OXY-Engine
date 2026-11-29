//! What a bevel is checked against. Before the strips are written: the slice each strip takes
//! away keeps clear of the vertices of the piece, and every face they make or redo stays a
//! simple polygon facing its own way. After either path wrote its result: the safety net, no
//! fin and every changed face flat for the piece.
use super::{
    super::{ComponentId as Id, EditableMesh},
    ends::{Analysis, End, Limit, LimitKind, Plan},
    fan,
    strips::{At, Built, Spot},
};
use glam::{DVec2, DVec3};
use std::collections::{BTreeMap, HashSet};

/// The vertices of the surface sorted along x, for the slices to find the ones in their box.
pub(super) struct Lattice {
    by_x: Vec<(f64, Id, DVec3)>,
}

impl Lattice {
    pub(super) fn new(mesh: &EditableMesh, surface: &HashSet<Id>) -> Self {
        let mut by_x: Vec<(f64, Id, DVec3)> = mesh
            .data()
            .vertices
            .iter()
            .filter(|v| surface.contains(&v.id))
            .map(|v| {
                let p = glam::Vec3::from(v.position).as_dvec3();
                (p.x, v.id, p)
            })
            .collect();
        by_x.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        Self { by_x }
    }
    /// The vertices within the box from `min` to `max`.
    fn within(&self, min: DVec3, max: DVec3) -> impl Iterator<Item = (Id, DVec3)> + '_ {
        let from = self.by_x.partition_point(|v| v.0 < min.x);
        self.by_x[from..]
            .iter()
            .take_while(move |v| v.0 <= max.x)
            .filter(move |v| v.2.cmpge(min).all() && v.2.cmple(max).all())
            .map(|v| (v.1, v.2))
    }
}

/// The vertices of the piece inside what a strip takes away: above one of its chords, inside
/// both of its faces and between the planes of its two ends. One limit for each strip that has
/// one, with the width that keeps clear of it (the chords move with the width, the rest does
/// not).
pub(super) fn slices(
    analysis: &Analysis,
    plan: &Plan,
    lattice: &Lattice,
    tolerance: f64,
) -> Vec<Limit> {
    let width = plan.width;
    let ends: BTreeMap<Id, &End> = plan.ends.iter().map(|e| (e.vertex, e)).collect();
    let mut limits = Vec::new();
    for (i, frame) in analysis.frames.iter().enumerate() {
        let [a, b] = frame.points;
        let outward = frame.normals[0] + frame.normals[1];
        // Each chord at unit width: its normal out of the piece and where it lies along it.
        let chords: Vec<(DVec3, f64)> = frame
            .profile
            .windows(2)
            .filter_map(|pair| {
                let normal = (pair[1] - pair[0]).cross(frame.direction).try_normalize()?;
                let normal = if normal.dot(outward) < 0. {
                    -normal
                } else {
                    normal
                };
                Some((normal, normal.dot(pair[0])))
            })
            .collect();
        let mut planes = Vec::with_capacity(2);
        let (mut min, mut max) = (a.min(b), a.max(b));
        for (j, vertex) in frame.ends.iter().enumerate() {
            let end = ends[vertex];
            let k = end.frames.iter().position(|&f| f == i).expect("its frame");
            for &c in &end.sections[k] {
                let p = end.position + c * width;
                (min, max) = (min.min(p), max.max(p));
            }
            let origin = frame.points[j];
            let toward = frame.points[1 - j] - origin;
            let sign = end.normal.dot(toward).signum();
            planes.push((origin, end.normal * sign));
        }
        let pad = DVec3::splat(tolerance);
        let inside = |p: DVec3| {
            let r = p - a;
            frame.normals.iter().all(|n| n.dot(r) < -tolerance)
                && planes.iter().all(|(o, m)| m.dot(p - *o) > tolerance)
                && chords.iter().any(|(n, c)| n.dot(r) - width * c > tolerance)
        };
        let found = lattice
            .within(min - pad, max + pad)
            .find(|&(id, p)| !frame.ends.contains(&id) && inside(p));
        if let Some((id, p)) = found {
            let r = p - a;
            let fits = chords
                .iter()
                .filter(|(_, c)| *c < 0.)
                .map(|(n, c)| (n.dot(r) + tolerance) / c)
                .fold(f64::INFINITY, f64::min);
            limits.push(Limit {
                kind: LimitKind::Reach,
                component: frame.id,
                reached: Some(id),
                others: Vec::new(),
                fits: (fits.is_finite() && fits > 0. && fits < width).then_some(fits),
            });
        }
    }
    limits
}

/// The first face the strips make or redo that is not a simple polygon in its plane facing its
/// own way: two sides that cross or touch (within a thousandth of the tolerance: an arc a few
/// tolerances wide comes that close to the side it is tangent to, two sides apart), a new side
/// shorter than `gap`, or a face turned over. Only new sides are tried against the others, and
/// the sides of one end's arc neither against each other nor for their length.
pub(super) fn simple(mesh: &EditableMesh, built: &Built, gap: f64) -> Option<Limit> {
    let redone = built
        .redone
        .iter()
        .map(|(face, spots)| (spots.as_slice(), fan::face_normal(mesh, *face)));
    let made = built
        .made
        .iter()
        .map(|made| (made.spots.as_slice(), made.facing));
    for (spots, facing) in redone.chain(made) {
        if let Some(limit) = polygon(mesh, built, spots, facing, gap) {
            return Some(limit);
        }
    }
    None
}

fn polygon(
    mesh: &EditableMesh,
    built: &Built,
    spots: &[Spot],
    facing: DVec3,
    gap: f64,
) -> Option<Limit> {
    let count = spots.len();
    let origin = built.position(mesh, spots[0].at);
    let points: Vec<DVec3> = spots
        .iter()
        .map(|s| built.position(mesh, s.at) - origin)
        .collect();
    let normal = (0..count)
        .map(|i| points[i].cross(points[(i + 1) % count]))
        .sum::<DVec3>();
    let ats: Vec<At> = spots.iter().map(|s| s.at).collect();
    let all = |sides: &[usize]| -> Vec<At> {
        sides
            .iter()
            .flat_map(|&i| [ats[i], ats[(i + 1) % count]])
            .collect()
    };
    let Some(normal) = normal.try_normalize().filter(|n| n.dot(facing) > 0.) else {
        let everything: Vec<usize> = (0..count).collect();
        return Some(blame(mesh, built, &all(&everything), &[]));
    };
    let first = normal.any_orthonormal_vector();
    let axes = [first, normal.cross(first)];
    let flat: Vec<DVec2> = points
        .iter()
        .map(|p| DVec2::new(p.dot(axes[0]), p.dot(axes[1])))
        .collect();
    let new: Vec<bool> = (0..count)
        .map(|i| matches!(ats[i], At::New(_)) || matches!(ats[(i + 1) % count], At::New(_)))
        .collect();
    // The end a side lies on, when both its corners are points of one end's section: an arc,
    // as short as the width and the segments make it, convex, and never across itself. A
    // crossing is no point of the section: a side to it is measured.
    let end = |at: At| match at {
        At::New(i) if i < built.sections => Some(built.points[i].2),
        _ => None,
    };
    let arc: Vec<Option<usize>> = (0..count)
        .map(|i| {
            let (a, b) = (end(ats[i]), end(ats[(i + 1) % count]));
            a.filter(|_| a == b)
        })
        .collect();
    for i in 0..count {
        if new[i] && arc[i].is_none() && points[i].distance(points[(i + 1) % count]) < gap {
            return Some(blame(mesh, built, &all(&[i]), &[]));
        }
    }
    for i in 0..count {
        for j in i + 2..count {
            if (i == 0 && j == count - 1)
                || !(new[i] || new[j])
                || (arc[i].is_some() && arc[i] == arc[j])
            {
                continue;
            }
            let near = apart(
                [flat[i], flat[(i + 1) % count]],
                [flat[j], flat[(j + 1) % count]],
            );
            if near <= gap * 1e-4 {
                let (mine, theirs) = if new[i] { (i, j) } else { (j, i) };
                return Some(blame(mesh, built, &all(&[mine]), &all(&[theirs])));
            }
        }
    }
    None
}

/// The limit of a face that fails between the corners `mine` (with a new one) and `theirs`:
/// points of two selected edges overlap; a new point against a vertex of the piece reaches it.
fn blame(mesh: &EditableMesh, built: &Built, mine: &[At], theirs: &[At]) -> Limit {
    let mut owners: Vec<Id> = Vec::new();
    for at in mine.iter().chain(theirs) {
        if let At::New(i) = *at {
            let owner = built.points[i].1;
            if !owners.contains(&owner) {
                owners.push(owner);
            }
        }
    }
    let component = owners.first().copied().unwrap_or_default();
    let old: Vec<Id> = theirs
        .iter()
        .chain(mine)
        .filter_map(|at| match at {
            At::Old(id) => Some(*id),
            At::New(_) => None,
        })
        .collect();
    if owners.len() >= 2 || old.is_empty() {
        return Limit {
            kind: LimitKind::Overlap,
            component,
            reached: None,
            others: owners.get(1..).unwrap_or_default().to_vec(),
            fits: None,
        };
    }
    // The vertex of the piece nearest to the new corners.
    let new: Vec<DVec3> = mine
        .iter()
        .chain(theirs)
        .filter(|at| matches!(at, At::New(_)))
        .map(|&at| built.position(mesh, at))
        .collect();
    let reached = old
        .iter()
        .copied()
        .min_by(|&x, &y| {
            let d = |v: Id| {
                let p = fan::point(mesh, v);
                new.iter()
                    .map(|q| q.distance(p))
                    .fold(f64::INFINITY, f64::min)
            };
            d(x).total_cmp(&d(y))
        })
        .expect("an old corner");
    Limit {
        kind: LimitKind::Reach,
        component,
        reached: Some(reached),
        others: Vec::new(),
        fits: None,
    }
}

/// The distance between two segments in a plane.
fn apart(a: [DVec2; 2], b: [DVec2; 2]) -> f64 {
    let side = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - p);
    let crosses = side(a[0], a[1], b[0]).signum() * side(a[0], a[1], b[1]).signum() < 0.
        && side(b[0], b[1], a[0]).signum() * side(b[0], b[1], a[1]).signum() < 0.;
    if crosses {
        return 0.;
    }
    let to = |p: DVec2, s: [DVec2; 2]| {
        let along = s[1] - s[0];
        let t = ((p - s[0]).dot(along) / along.length_squared().max(1e-300)).clamp(0., 1.);
        p.distance(s[0] + along * t)
    };
    to(a[0], b)
        .min(to(a[1], b))
        .min(to(b[0], a))
        .min(to(b[1], a))
}

/// The safety net, after `result` is written from `source`: among the faces that changed or are
/// new, no fin (two faces folded onto each other, or two faces sharing two or more edges that
/// are not one region split along a path through vertices on no other edge) and no face out of
/// its plane by more than ten times `tolerance`. A fold or a shared pair the piece already had
/// is not one the bevel made: two faces it kept in their planes, which already folded or shared
/// two or more edges in `source` (a blade-like corner beside a face it redid). The face that
/// fails, if one does.
pub(super) fn sound(
    source: &EditableMesh,
    result: &EditableMesh,
    tolerance: f64,
) -> Result<(), Id> {
    let faces = &result.data().faces;
    let changed: Vec<bool> = faces
        .iter()
        .map(|face| {
            source.face(face.id).is_none_or(|old| {
                old.corners.len() != face.corners.len()
                    || old
                        .corners
                        .iter()
                        .zip(&face.corners)
                        .any(|(a, b)| a.vertex != b.vertex)
            })
        })
        .collect();
    let mut normals: BTreeMap<usize, DVec3> = BTreeMap::new();
    let mut normal = |face: usize| {
        *normals
            .entry(face)
            .or_insert_with(|| fan::face_normal(result, face))
    };
    let mut before: Option<Before> = None;
    let mut shared = BTreeMap::<(usize, usize), Vec<usize>>::new();
    for (edge, uses) in result.prepared().incident_faces.iter().enumerate() {
        let [(a, _), (b, _)] = uses[..] else {
            continue;
        };
        if !(changed[a] || changed[b]) {
            continue;
        }
        let (na, nb) = (normal(a), normal(b));
        let folded = na.dot(nb) < -0.98;
        let pair = (a.min(b), a.max(b));
        // The source is read only for what would fail: a fold, or a second shared edge.
        if (folded || shared.contains_key(&pair))
            && before
                .get_or_insert_with(|| Before::new(source))
                .had([faces[a].id, faces[b].id], [na, nb])
        {
            continue;
        }
        if folded {
            return Err(faces[if changed[a] { a } else { b }].id);
        }
        shared.entry(pair).or_default().push(edge);
    }
    let mut valence: Option<BTreeMap<Id, usize>> = None;
    for (&(a, b), edges) in &shared {
        if edges.len() < 2 {
            continue;
        }
        let valence = valence.get_or_insert_with(|| {
            let mut count = BTreeMap::new();
            for edge in &result.data().edges {
                for v in edge.vertices {
                    *count.entry(v).or_default() += 1;
                }
            }
            count
        });
        if !split(result, [a, b], edges, valence, tolerance) {
            return Err(faces[if changed[a] { a } else { b }].id);
        }
    }
    for (index, face) in faces.iter().enumerate() {
        if !changed[index] {
            continue;
        }
        let n = normal(index);
        let origin = fan::point(result, face.corners[0].vertex);
        if face
            .corners
            .iter()
            .any(|c| n.dot(fan::point(result, c.vertex) - origin).abs() > 10. * tolerance)
        {
            return Err(face.id);
        }
    }
    Ok(())
}

/// The pairs of faces of the source that fold onto each other or share two or more edges, by
/// their ids, with their normals.
struct Before {
    pairs: BTreeMap<(Id, Id), [DVec3; 2]>,
}

impl Before {
    fn new(source: &EditableMesh) -> Self {
        let faces = &source.data().faces;
        let mut normals: BTreeMap<usize, DVec3> = BTreeMap::new();
        let mut normal = |face: usize| {
            *normals
                .entry(face)
                .or_insert_with(|| fan::face_normal(source, face))
        };
        let mut count = BTreeMap::<(usize, usize), usize>::new();
        let mut pairs = BTreeMap::new();
        for uses in &source.prepared().incident_faces {
            let [(a, _), (b, _)] = uses[..] else {
                continue;
            };
            let (a, b) = (a.min(b), a.max(b));
            let shared = count.entry((a, b)).or_default();
            *shared += 1;
            let (na, nb) = (normal(a), normal(b));
            if *shared >= 2 || na.dot(nb) < -0.98 {
                let (ia, ib) = (faces[a].id, faces[b].id);
                let key = if ia <= ib { (ia, ib) } else { (ib, ia) };
                let normals = if ia <= ib { [na, nb] } else { [nb, na] };
                pairs.insert(key, normals);
            }
        }
        Self { pairs }
    }
    /// Whether the faces `ids`, now facing `normals`, are a pair the source had, still in the
    /// planes they had there.
    fn had(&self, ids: [Id; 2], normals: [DVec3; 2]) -> bool {
        let (key, normals) = if ids[0] <= ids[1] {
            ((ids[0], ids[1]), normals)
        } else {
            ((ids[1], ids[0]), [normals[1], normals[0]])
        };
        self.pairs
            .get(&key)
            .is_some_and(|old| (0..2).all(|i| old[i].dot(normals[i]) > 1. - 1e-6))
    }
}

/// Whether faces `pair`, sharing `edges`, are one region split in two along a path whose inner
/// vertices are on no other edge: in one plane and facing the same way, where the clip fills
/// the floor at the foot of a rounded edge (desvios.md 0.1), or along a straight line, an edge
/// cut into pieces between two planes (desvios.md 3.13). Two faces in one plane facing opposite
/// ways fold, which the caller refuses first.
fn split(
    mesh: &EditableMesh,
    pair: [usize; 2],
    edges: &[usize],
    valence: &BTreeMap<Id, usize>,
    tolerance: f64,
) -> bool {
    let faces = &mesh.data().faces;
    let [a, b] = pair;
    let mut ends = BTreeMap::<Id, usize>::new();
    for &e in edges {
        for v in mesh.data().edges[e].vertices {
            *ends.entry(v).or_default() += 1;
        }
    }
    let inner: Vec<Id> = ends
        .iter()
        .filter(|&(_, &n)| n == 2)
        .map(|(&v, _)| v)
        .collect();
    let tips: Vec<DVec3> = ends
        .iter()
        .filter(|&(_, &n)| n == 1)
        .map(|(&v, _)| fan::point(mesh, v))
        .collect();
    if !(tips.len() == 2
        && inner.len() == edges.len() - 1
        && inner.iter().all(|v| valence.get(v) == Some(&2)))
    {
        return false;
    }
    let (na, nb) = (fan::face_normal(mesh, a), fan::face_normal(mesh, b));
    let offset =
        fan::point(mesh, faces[b].corners[0].vertex) - fan::point(mesh, faces[a].corners[0].vertex);
    if na.dot(nb) > 1. - 1e-6 && na.dot(offset).abs() <= tolerance {
        return true;
    }
    let Some(line) = (tips[1] - tips[0]).try_normalize() else {
        return false;
    };
    inner.iter().all(|&v| {
        let r = fan::point(mesh, v) - tips[0];
        r.reject_from_normalized(line).length() <= 10. * tolerance
    })
}
