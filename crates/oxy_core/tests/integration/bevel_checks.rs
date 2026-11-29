//! What every bevel test checks on a result, and the pieces the bevel cases are built from:
//! plates drawn from an outline, edges picked by where their ends are, and the invariants of
//! mapas/estudio/arredondar/casos.md (closed, no fins, flat faces, no self-intersection).
use glam::{Mat4, Vec2, Vec3};
use oxy_core::geometry::{
    EditableMesh,
    curve::{self, Curve, Fill, Plate, Point, Shape, Side},
    selection::{Mode, Selection},
};
use std::collections::{BTreeMap, HashSet};

pub fn selection(mode: Mode, ids: Vec<u32>) -> Selection {
    Selection {
        mode,
        ids,
        through: false,
    }
}
/// A plate of `points` (x, y, corner), `thickness` thick and centred on z = 0: the front cap at
/// z = thickness / 2, the back one at -thickness / 2.
pub fn plate(points: &[(f32, f32, bool)], segments: u32, thickness: f32) -> EditableMesh {
    plate_and_outline(points, segments, thickness).0
}
/// [`plate`] and the outline its walls were drawn from.
pub fn plate_and_outline(
    points: &[(f32, f32, bool)],
    segments: u32,
    thickness: f32,
) -> (EditableMesh, Vec<Vec2>) {
    let curve = Curve {
        points: points
            .iter()
            .map(|&(x, y, corner)| Point {
                at: Vec2::new(x, y),
                corner,
            })
            .collect(),
        closed: true,
        segments,
        mirror: None,
    };
    let shape = Shape::Plate(Plate {
        thickness,
        side: Side::Center,
        smooth_walls: true,
        fill: Fill::Single,
    });
    let built = curve::build(&curve, &shape, Mat4::IDENTITY).unwrap();
    (built.mesh, built.outline)
}
/// The turn of the outline at each of its points, in degrees: positive where it turns convex.
pub fn turns(outline: &[Vec2]) -> Vec<(Vec2, f32)> {
    let area = curve::signed_area(outline);
    let k = outline.len();
    (0..k)
        .map(|i| {
            let a = outline[(i + k - 1) % k];
            let b = outline[i];
            let c = outline[(i + 1) % k];
            let (d1, d2) = ((b - a).normalize(), (c - b).normalize());
            (
                b,
                d1.perp_dot(d2).atan2(d1.dot(d2)).to_degrees() * area.signum(),
            )
        })
        .collect()
}
/// The edges whose two ends `rule` accepts, in the order of the mesh.
pub fn edges_where(mesh: &EditableMesh, rule: impl Fn(Vec3, Vec3) -> bool) -> Vec<u32> {
    mesh.data()
        .edges
        .iter()
        .filter(|e| {
            let [a, b] = e.vertices.map(|v| mesh.position(v).unwrap());
            rule(a, b)
        })
        .map(|e| e.id)
        .collect()
}
/// The edge between the vertices at `a` and `b`.
pub fn edge_at(mesh: &EditableMesh, a: Vec3, b: Vec3) -> u32 {
    let near = |p: Vec3, q: Vec3| p.distance(q) < 1e-4;
    let found = edges_where(mesh, |p, q| {
        (near(p, a) && near(q, b)) || (near(p, b) && near(q, a))
    });
    assert_eq!(found.len(), 1, "one edge between {a} and {b}");
    found[0]
}
/// The vertex at `p`.
pub fn vertex_at(mesh: &EditableMesh, p: Vec3) -> u32 {
    let found: Vec<u32> = mesh
        .data()
        .vertices
        .iter()
        .filter(|v| Vec3::from(v.position).distance(p) < 1e-4)
        .map(|v| v.id)
        .collect();
    assert_eq!(found.len(), 1, "one vertex at {p}");
    found[0]
}
/// Distance in the drawing from the centre of the mug's handle: the outer arc is beyond 0.24,
/// the inner one inside it.
pub fn r_c(p: Vec3) -> f32 {
    Vec2::new(p.x - 0.37, p.y - 0.51).length()
}
pub fn volume(mesh: &EditableMesh) -> f32 {
    mesh.prepared()
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = mesh.triangle_points(t);
            a.dot(b.cross(c)) / 6.
        })
        .sum()
}
/// Every edge of a face lies on exactly two faces.
pub fn manifold(mesh: &EditableMesh) -> bool {
    mesh.prepared().incident_faces.iter().all(|f| f.len() == 2)
}
/// V − E + F.
pub fn euler(mesh: &EditableMesh) -> isize {
    mesh.data().vertices.len() as isize - mesh.data().edges.len() as isize
        + mesh.data().faces.len() as isize
}
/// The vertices and faces a bevel added: (ΔV, ΔF).
pub fn delta(before: &EditableMesh, after: &EditableMesh) -> (isize, isize) {
    (
        after.data().vertices.len() as isize - before.data().vertices.len() as isize,
        after.data().faces.len() as isize - before.data().faces.len() as isize,
    )
}
/// Edges whose two faces fold back onto each other (normals nearly opposite), and face pairs
/// that share two or more edges: the fins a broken clip leaves, which crossing tests miss.
pub fn fins(mesh: &EditableMesh) -> (usize, usize) {
    let prepared = mesh.prepared();
    let mut folded = 0;
    let mut shared = BTreeMap::<(usize, usize), usize>::new();
    for uses in &prepared.incident_faces {
        if let [(a, _), (b, _)] = uses[..] {
            if prepared.face_normals[a].dot(prepared.face_normals[b]) < -0.98 {
                folded += 1;
            }
            *shared.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    (folded, shared.values().filter(|&&n| n >= 2).count())
}
/// The face pairs of [`fins`] that share their edges only because one flat region was split
/// in two along a path through vertices on no other edge: the two faces lie in one plane, face
/// the same way, and the shared edges chain through vertices of valence 2. The clip of today
/// leaves these where it fills the floor at the foot of a rounded edge with two or more
/// segments (one fill a plane, the second fill keeping a vertex that only the first needed).
pub fn split_faces(mesh: &EditableMesh) -> usize {
    let prepared = mesh.prepared();
    let mut valence = BTreeMap::<u32, usize>::new();
    for edge in &mesh.data().edges {
        for v in edge.vertices {
            *valence.entry(v).or_default() += 1;
        }
    }
    let mut shared = BTreeMap::<(usize, usize), Vec<usize>>::new();
    for (edge, uses) in prepared.incident_faces.iter().enumerate() {
        if let [(a, _), (b, _)] = uses[..] {
            shared.entry((a.min(b), a.max(b))).or_default().push(edge);
        }
    }
    shared
        .iter()
        .filter(|(_, edges)| edges.len() >= 2)
        .filter(|((a, b), edges)| {
            let (na, nb) = (prepared.face_normals[*a], prepared.face_normals[*b]);
            let corner = mesh.data().faces[*a].corners[0].vertex;
            let other = mesh.data().faces[*b].corners[0].vertex;
            let offset = mesh.position(other).unwrap() - mesh.position(corner).unwrap();
            let mut ends = BTreeMap::<u32, usize>::new();
            for &e in edges.iter() {
                for v in mesh.data().edges[e].vertices {
                    *ends.entry(v).or_default() += 1;
                }
            }
            // A path: its inner vertices are on two shared edges and on nothing else.
            let inner: Vec<u32> = ends
                .iter()
                .filter(|&(_, &n)| n == 2)
                .map(|(&v, _)| v)
                .collect();
            na.dot(nb) > 1. - 1e-6
                && na.dot(offset).abs() <= 1e-5 * scale(mesh)
                && ends.values().filter(|&&n| n == 1).count() == 2
                && inner.len() == edges.len() - 1
                && inner.iter().all(|v| valence[v] == 2)
        })
        .count()
}
/// The farthest any corner of `faces` lies from its face's plane (by Newell's normal).
pub fn planarity(mesh: &EditableMesh, faces: &[u32]) -> f32 {
    let set: HashSet<_> = faces.iter().collect();
    mesh.data()
        .faces
        .iter()
        .filter(|f| set.contains(&f.id))
        .map(|f| {
            let p: Vec<Vec3> = f
                .corners
                .iter()
                .map(|c| mesh.position(c.vertex).unwrap())
                .collect();
            let n = (0..p.len())
                .map(|i| p[i].cross(p[(i + 1) % p.len()]))
                .sum::<Vec3>()
                .normalize_or_zero();
            p.iter().map(|q| n.dot(*q - p[0]).abs()).fold(0., f32::max)
        })
        .fold(0., f32::max)
}
/// [`planarity`] of every face.
pub fn planarity_all(mesh: &EditableMesh) -> f32 {
    let all: Vec<u32> = mesh.data().faces.iter().map(|f| f.id).collect();
    planarity(mesh, &all)
}
/// The diagonal of the box around the vertices: what the bevel's tolerance is relative to.
pub fn scale(mesh: &EditableMesh) -> f32 {
    let (min, max) = mesh.data().vertices.iter().fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(a, b), v| (a.min(Vec3::from(v.position)), b.max(Vec3::from(v.position))),
    );
    (max - min).length().max(1e-5)
}
/// Whether the segment pq crosses the inside of the triangle abc.
fn crosses(p: Vec3, q: Vec3, [a, b, c]: [Vec3; 3]) -> bool {
    let n = (b - a).cross(c - a);
    if n.length() < 1e-12 {
        return false;
    }
    let (dp, dq) = (n.dot(p - a), n.dot(q - a));
    let eps = 1e-7 * n.length();
    if (dp > eps && dq > eps) || (dp < -eps && dq < -eps) || (dp.abs() <= eps && dq.abs() <= eps) {
        return false;
    }
    let t = dp / (dp - dq);
    if !(1e-4..=1. - 1e-4).contains(&t) {
        return false;
    }
    let x = p + (q - p) * t;
    let inside = |u: Vec3, v: Vec3| n.dot((v - u).cross(x - u)) > 1e-6 * n.length();
    inside(a, b) && inside(b, c) && inside(c, a)
}
/// Pairs of triangles without a shared vertex where a side of one crosses the other. Coplanar
/// overlaps are not seen here: [`fins`] finds those.
pub fn self_intersections(mesh: &EditableMesh) -> usize {
    let mut triangles: Vec<([u32; 3], [Vec3; 3], Vec3, Vec3)> = mesh
        .prepared()
        .triangles
        .iter()
        .map(|t| {
            let face = mesh.face(t.face).unwrap();
            let points = mesh.triangle_points(t);
            let min = points[0].min(points[1]).min(points[2]);
            let max = points[0].max(points[1]).max(points[2]);
            (t.corners.map(|i| face.corners[i].vertex), points, min, max)
        })
        .collect();
    // Sweep along x: only triangles whose boxes overlap can cross.
    triangles.sort_by(|a, b| a.2.x.total_cmp(&b.2.x));
    let margin = 1e-6 * scale(mesh);
    let mut hits = 0;
    for (i, (vi, pi, mini, maxi)) in triangles.iter().enumerate() {
        for (vj, pj, minj, maxj) in &triangles[i + 1..] {
            if minj.x > maxi.x + margin {
                break;
            }
            if (minj.cmpgt(*maxi + margin) | mini.cmpgt(*maxj + margin)).any()
                || vi.iter().any(|v| vj.contains(v))
            {
                continue;
            }
            if (0..3).any(|k| crosses(pi[k], pi[(k + 1) % 3], *pj))
                || (0..3).any(|k| crosses(pj[k], pj[(k + 1) % 3], *pi))
            {
                hits += 1;
            }
        }
    }
    hits
}
/// Each edge on two faces whose uses start at different vertices (the two faces walk it in
/// opposite directions), as an oriented closed surface has.
pub fn oriented(mesh: &EditableMesh) -> bool {
    mesh.prepared().incident_faces.iter().all(|uses| {
        let [(a, ac), (b, bc)] = uses[..] else {
            return false;
        };
        mesh.data().faces[a].corners[ac].vertex != mesh.data().faces[b].corners[bc].vertex
    })
}
/// I1–I4 of casos.md for a piece of genus 0 (V − E + F = 2).
pub fn clean(mesh: &EditableMesh) {
    clean_with_euler(mesh, 2);
}
/// I1–I4 of casos.md: closed and oriented with V − E + F = `euler`, without fins, every face
/// flat within 1e-5 of the piece's size, and no side of a triangle through another.
pub fn clean_with_euler(mesh: &EditableMesh, euler_characteristic: isize) {
    assert_eq!(
        clean_but_split(mesh, euler_characteristic),
        0,
        "fins: face pairs sharing two or more edges"
    );
}
/// [`clean_with_euler`], except that it lets through the [`split_faces`] the clip of today
/// leaves on the floor at the foot of a rounded edge, and says how many there are: the tests
/// that meet them pin the number (mapas/estudio/arredondar/desvios.md, etapa 0).
pub fn clean_but_split(mesh: &EditableMesh, euler_characteristic: isize) -> usize {
    assert!(manifold(mesh), "an edge is not on exactly two faces");
    assert!(oriented(mesh), "two faces walk an edge the same way");
    assert_eq!(euler(mesh), euler_characteristic, "V − E + F");
    let (folded, shared) = fins(mesh);
    assert_eq!(folded, 0, "fins: faces folded back onto each other");
    let split = split_faces(mesh);
    assert_eq!(shared, split, "fins: face pairs sharing two or more edges");
    let flat = planarity_all(mesh);
    assert!(
        flat <= 1e-5 * scale(mesh),
        "a face leaves its plane by {flat}"
    );
    assert_eq!(self_intersections(mesh), 0, "triangles cross each other");
    split
}
/// Positions of the vertices of `after` that `before` does not have.
pub fn new_vertices(before: &EditableMesh, after: &EditableMesh) -> Vec<Vec3> {
    after
        .data()
        .vertices
        .iter()
        .filter(|v| !before.prepared().vertices.contains_key(&v.id))
        .map(|v| Vec3::from(v.position))
        .collect()
}
/// I6: the new vertices of `after` that lie inside an edge of `before` at `end` (within 1e-5 of
/// it, strictly between its ends), as (that edge, distance from `end`), in the order of
/// `before`'s edges.
pub fn legs(before: &EditableMesh, after: &EditableMesh, end: u32) -> Vec<(u32, f32)> {
    let at = before.position(end).unwrap();
    let added = new_vertices(before, after);
    let mut found = Vec::new();
    for edge in &before.data().edges {
        let Some(&other) = edge.vertices.iter().find(|&&v| v != end) else {
            continue;
        };
        if !edge.vertices.contains(&end) {
            continue;
        }
        let side = before.position(other).unwrap() - at;
        for p in &added {
            let t = (*p - at).dot(side) / side.length_squared();
            if t > 0. && t < 1. && (at + side * t).distance(*p) <= 1e-5 {
                found.push((edge.id, p.distance(at)));
            }
        }
    }
    found
}
/// I7: how far `points` stray from the circle of `radius` around the line through `centre`
/// along `axis`.
pub fn profile_on_circle(
    points: impl IntoIterator<Item = Vec3>,
    centre: Vec3,
    axis: Vec3,
    radius: f32,
) -> f32 {
    let axis = axis.normalize();
    points
        .into_iter()
        .map(|p| {
            let offset = p - centre;
            ((offset - axis * offset.dot(axis)).length() - radius).abs()
        })
        .fold(0., f32::max)
}
