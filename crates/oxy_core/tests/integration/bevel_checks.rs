//! What every bevel test checks on a result, and the pieces the bevel cases are built from:
//! plates drawn from an outline, edges picked by where their ends are, and the invariants of
//! mapas/estudio/arredondar/casos.md (closed, no fins, flat faces, no self-intersection).
use glam::{DVec3, Mat4, Vec2, Vec3};
use oxy_core::geometry::{
    Corner, Edge, EditableMesh, Face, MeshData, Vertex,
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
    volume64(mesh) as f32
}
/// [`volume`] in `f64`: a step a few thousandths wide on a piece of volume near 1 takes less away
/// than an `f32` volume tells apart.
pub fn volume64(mesh: &EditableMesh) -> f64 {
    mesh.prepared()
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = mesh.triangle_points(t).map(|p| p.as_dvec3());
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
/// The face pairs of [`fins`] that share their edges only because one region was split in two
/// along a path through vertices on no other edge: the shared edges chain through vertices of
/// valence 2, and the two faces either lie in one plane facing the same way or meet along a
/// straight line. The clip of today leaves the first where it fills the floor at the foot of a
/// rounded edge with two or more segments (one fill a plane, the second fill keeping a vertex
/// that only the first needed), and the second where a closing face meets a cap along an edge
/// it cut in pieces (desvios.md 3.13).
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
            let tips: Vec<Vec3> = ends
                .iter()
                .filter(|&(_, &n)| n == 1)
                .map(|(&v, _)| mesh.position(v).unwrap())
                .collect();
            let path = tips.len() == 2
                && inner.len() == edges.len() - 1
                && inner.iter().all(|v| valence[v] == 2);
            let coplanar = na.dot(nb) > 1. - 1e-6 && na.dot(offset).abs() <= 1e-5 * scale(mesh);
            let straight = || {
                let line = (tips[1] - tips[0]).normalize_or_zero();
                line != Vec3::ZERO
                    && inner.iter().all(|&v| {
                        let r = mesh.position(v).unwrap() - tips[0];
                        (r - line * r.dot(line)).length() <= 1e-4 * scale(mesh)
                    })
            };
            path && (coplanar || straight())
        })
        .count()
}
/// [`clean_but_split`] for a piece that already had folded edges (a corner sharper than about
/// 11°): the result may keep them, but no more.
pub fn clean_but_split_from(
    before: &EditableMesh,
    mesh: &EditableMesh,
    euler_characteristic: isize,
) -> usize {
    clean_folding(mesh, euler_characteristic, fins(before).0)
}
/// The checks of [`clean_but_split`], with at most `had` folded edges.
fn clean_folding(mesh: &EditableMesh, euler_characteristic: isize, had: usize) -> usize {
    assert!(manifold(mesh), "an edge is not on exactly two faces");
    assert!(oriented(mesh), "two faces walk an edge the same way");
    assert_eq!(euler(mesh), euler_characteristic, "V − E + F");
    let (folded, shared) = fins(mesh);
    assert!(folded <= had, "fins: {folded} faces folded, {had} before");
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
/// The farthest any corner of `faces` lies from its face's plane (by Newell's normal). In `f64`
/// and relative to the first corner, as the core's `triangulate` does: in `f32` from absolute
/// positions, a face a few thousandths across about 1 from the origin gets a normal made of
/// rounding, and an exactly flat face measures out of its plane.
pub fn planarity(mesh: &EditableMesh, faces: &[u32]) -> f32 {
    let set: HashSet<_> = faces.iter().collect();
    mesh.data()
        .faces
        .iter()
        .filter(|f| set.contains(&f.id))
        .map(|f| {
            let o = mesh.position(f.corners[0].vertex).unwrap().as_dvec3();
            let p: Vec<DVec3> = f
                .corners
                .iter()
                .map(|c| mesh.position(c.vertex).unwrap().as_dvec3() - o)
                .collect();
            let n = (0..p.len())
                .map(|i| p[i].cross(p[(i + 1) % p.len()]))
                .sum::<DVec3>()
                .normalize_or_zero();
            p.iter().map(|q| n.dot(*q).abs()).fold(0., f64::max)
        })
        .fold(0., f64::max) as f32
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
/// Whether the segment pq crosses the inside of the triangle abc, in `f64` and relative to `a`.
/// The plane tolerance is a distance (1e-7); the inside test is a barycentric weight (1e-6 of
/// the triangle), so that a triangle a few ten-thousandths across can still be pierced.
fn crosses(p: Vec3, q: Vec3, [a, b, c]: [Vec3; 3]) -> bool {
    let o = a.as_dvec3();
    let [p, q, b, c] = [p, q, b, c].map(|x| x.as_dvec3() - o);
    let n = b.cross(c);
    if n.length() < 1e-14 {
        return false;
    }
    let (dp, dq) = (n.dot(p), n.dot(q));
    let eps = 1e-7 * n.length();
    if (dp > eps && dq > eps) || (dp < -eps && dq < -eps) || (dp.abs() <= eps && dq.abs() <= eps) {
        return false;
    }
    let t = dp / (dp - dq);
    if !(1e-4..=1. - 1e-4).contains(&t) {
        return false;
    }
    let x = p + (q - p) * t;
    let inside = |u: DVec3, v: DVec3| n.dot((v - u).cross(x - u)) > 1e-6 * n.length_squared();
    inside(DVec3::ZERO, b) && inside(b, c) && inside(c, DVec3::ZERO)
}
/// The sides of the triangle `of` to test against a triangle with the vertices `other`: all
/// three when they share no vertex. When they share one, they meet along a line from it that
/// leaves one of them through the side opposite it, so only that side is tested (a side through
/// the shared vertex touches the other plane there, where [`crosses`] ignores it). None when
/// they share a side, since they can only meet along it.
fn sides_to_test(of: &[u32; 3], other: &[u32; 3]) -> Vec<usize> {
    let shared: Vec<usize> = (0..3).filter(|&k| other.contains(&of[k])).collect();
    match shared[..] {
        [] => vec![0, 1, 2],
        [k] => vec![(k + 1) % 3],
        _ => Vec::new(),
    }
}
/// Pairs of triangles of different faces where a side of one crosses the other, also around a
/// vertex they share (see [`sides_to_test`]). Coplanar overlaps are not seen here: [`fins`]
/// finds those.
pub fn self_intersections(mesh: &EditableMesh) -> usize {
    let mut triangles: Vec<(_, [u32; 3], [Vec3; 3], Vec3, Vec3)> = mesh
        .prepared()
        .triangles
        .iter()
        .map(|t| {
            let face = mesh.face(t.face).unwrap();
            let points = mesh.triangle_points(t);
            let min = points[0].min(points[1]).min(points[2]);
            let max = points[0].max(points[1]).max(points[2]);
            (
                t.face,
                t.corners.map(|i| face.corners[i].vertex),
                points,
                min,
                max,
            )
        })
        .collect();
    // Sweep along x: only triangles whose boxes overlap can cross.
    triangles.sort_by(|a, b| a.3.x.total_cmp(&b.3.x));
    let margin = 1e-6 * scale(mesh);
    let mut hits = 0;
    for (i, (fi, vi, pi, mini, maxi)) in triangles.iter().enumerate() {
        for (fj, vj, pj, minj, maxj) in &triangles[i + 1..] {
            if minj.x > maxi.x + margin {
                break;
            }
            if fi == fj || (minj.cmpgt(*maxi + margin) | mini.cmpgt(*maxj + margin)).any() {
                continue;
            }
            let pierces = |of: &[u32; 3], p: &[Vec3; 3], other: &[u32; 3], q: &[Vec3; 3]| {
                sides_to_test(of, other)
                    .into_iter()
                    .any(|k| crosses(p[k], p[(k + 1) % 3], *q))
            };
            if pierces(vi, pi, vj, pj) || pierces(vj, pj, vi, pi) {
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
    clean_folding(mesh, euler_characteristic, 0)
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

// The checks above are what every bevel result is held to, so they are tested too: each test
// below is a case an earlier version of them missed.

/// An open mesh of `points` (ids 1..) and `faces` (lists of indices into `points`), with one
/// edge per side.
fn mesh_of(points: &[Vec3], faces: &[&[usize]]) -> EditableMesh {
    let id = |i: usize| i as u32 + 1;
    let mut next = id(points.len());
    let mut edges = Vec::<Edge>::new();
    let mut data_faces = Vec::new();
    for face in faces {
        for (k, &a) in face.iter().enumerate() {
            let b = face[(k + 1) % face.len()];
            let side = [id(a.min(b)), id(a.max(b))];
            if !edges.iter().any(|e| e.vertices == side) {
                edges.push(Edge {
                    id: next,
                    vertices: side,
                });
                next += 1;
            }
        }
        data_faces.push(Face {
            id: next,
            corners: face
                .iter()
                .map(|&i| Corner {
                    vertex: id(i),
                    uv: [0., 0.],
                    normal: None,
                })
                .collect(),
        });
        next += 1;
    }
    EditableMesh::new(MeshData {
        next_id: next,
        vertices: points
            .iter()
            .enumerate()
            .map(|(i, p)| Vertex {
                id: id(i),
                position: p.to_array(),
            })
            .collect(),
        edges,
        faces: data_faces,
        ..Default::default()
    })
    .unwrap()
}
#[test]
fn checks_see_a_tiny_flat_face_far_from_the_origin_as_flat() {
    // The closing face of C8a's P end: a quarter disc of radius w in the plane perpendicular to
    // the edge (1; 1; 0.1)–(0.5; 1 + d; 0.1), around v = (0.5; 1 + d; 0.1). In `f32` from absolute
    // positions, faces like these measured up to 3.4e-5 out of their plane, above the 1.43e-5
    // that `clean` allows on the 1 × 1 × 0.2 plate.
    let d = 0.5 * 0.2_f64.to_radians().tan();
    let v = DVec3::new(0.5, 1. + d, 0.1);
    let along = (DVec3::new(1., 1., 0.1) - v).normalize();
    let down = DVec3::NEG_Z;
    let across = along.cross(down).normalize();
    for (w, s) in [(0.002, 2), (0.003, 2), (0.0035, 2), (0.0035, 3)] {
        let mut points = vec![v.as_vec3()];
        for j in 0..=s {
            let angle = std::f64::consts::FRAC_PI_2 * f64::from(j) / f64::from(s);
            points.push((v + (down * angle.cos() + across * angle.sin()) * w).as_vec3());
        }
        let face: Vec<usize> = (0..points.len()).collect();
        let flat = planarity_all(&mesh_of(&points, &[&face]));
        assert!(flat <= 1e-7, "w = {w}, s = {s}: {flat}");
    }
}
#[test]
fn checks_see_a_segment_through_a_tiny_triangle() {
    // With the inside test asking for an absolute area, a side through a triangle with legs of
    // 0.001 or less was never seen.
    for leg in [0.05, 0.01, 0.002, 0.001, 0.0005, 0.0002] {
        let a = Vec3::new(0.5, 0.5, 0.);
        let triangle = [a, a + Vec3::X * leg, a + Vec3::Y * leg];
        let up = Vec3::Z * leg;
        let centre = a + Vec3::new(leg, leg, 0.) / 3.;
        let past = a + Vec3::new(leg, leg, 0.) * 0.6;
        assert!(crosses(centre - up, centre + up, triangle), "legs of {leg}");
        assert!(!crosses(past - up, past + up, triangle), "legs of {leg}");
    }
}
#[test]
fn checks_see_faces_crossing_around_a_shared_vertex() {
    let floor = [Vec3::ZERO, Vec3::new(2., 0., 0.), Vec3::new(0., 2., 0.)];
    // The far side of the first upright triangle passes through the floor at (0.5; 0.5; 0); the
    // second one stands beside the floor and meets it only at the shared vertex.
    let through = [Vec3::new(0.5, 0.5, -1.), Vec3::new(0.5, 0.5, 1.)];
    let beside = [Vec3::new(-1., 0., 1.), Vec3::new(-1., 0., -1.)];
    for (upright, hits) in [(through, 1), (beside, 0)] {
        let points = [floor[0], floor[1], floor[2], upright[0], upright[1]];
        let mesh = mesh_of(&points, &[&[0, 1, 2], &[0, 3, 4]]);
        assert_eq!(self_intersections(&mesh), hits);
    }
    // Two faces folded at 90° on a shared side only meet along it.
    let points = [floor[0], floor[1], floor[2], Vec3::new(0., 0., 2.)];
    let mesh = mesh_of(&points, &[&[0, 1, 2], &[0, 3, 1]]);
    assert_eq!(self_intersections(&mesh), 0);
}
