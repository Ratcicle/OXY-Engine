use super::{ComponentId, EditableMesh};
use glam::Vec2;
use std::collections::HashSet;
/// The faces joined to `face` on the texture: across an edge whose two sides use the same UVs, a
/// line on the surface is also a line on the image.
pub fn island(mesh: &EditableMesh, face: ComponentId) -> HashSet<ComponentId> {
    let mut found = HashSet::new();
    let Some(&start) = mesh.prepared().faces.get(&face) else {
        return found;
    };
    let same = |a: [f32; 2], b: [f32; 2]| Vec2::from(a).distance_squared(Vec2::from(b)) < 1e-10;
    found.insert(face);
    let mut pending = vec![start];
    while let Some(index) = pending.pop() {
        let corners = &mesh.data().faces[index].corners;
        for (c, corner) in corners.iter().enumerate() {
            let next = &corners[(c + 1) % corners.len()];
            let edge = mesh.prepared().edge_pairs[&super::pair([corner.vertex, next.vertex])];
            for &(other, oc) in &mesh.prepared().incident_faces[edge] {
                let id = mesh.data().faces[other].id;
                if found.contains(&id) {
                    continue;
                }
                let others = &mesh.data().faces[other].corners;
                let (a, b) = (&others[oc], &others[(oc + 1) % others.len()]);
                let (a, b) = if a.vertex == corner.vertex {
                    (a, b)
                } else {
                    (b, a)
                };
                if same(a.uv, corner.uv) && same(b.uv, next.uv) {
                    found.insert(id);
                    pending.push(other);
                }
            }
        }
    }
    found
}
/// Pick actual triangulated corner UVs. Preserve a selected face when authored islands overlap.
pub fn pick(mesh: &EditableMesh, uv: Vec2, preferred: &[ComponentId]) -> Option<ComponentId> {
    let mut first = None;
    for t in &mesh.prepared().triangles {
        let face = mesh.face(t.face).unwrap();
        let [a, b, c] = t.corners.map(|i| Vec2::from(face.corners[i].uv));
        let determinant = (b - a).perp_dot(c - a);
        if determinant.abs() < 1e-12 {
            continue;
        }
        let u = (uv - a).perp_dot(c - a) / determinant;
        let v = (b - a).perp_dot(uv - a) / determinant;
        if u >= -1e-6 && v >= -1e-6 && u + v <= 1. + 1e-6 {
            if preferred.contains(&t.face) {
                return Some(t.face);
            }
            first.get_or_insert(t.face);
        }
    }
    first
}
