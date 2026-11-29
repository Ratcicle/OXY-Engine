//! One mirrored copy of the mesh across a local axis plane through the origin. The copy keeps
//! the UVs of what it copies, and so shares its painting.
use super::{
    ComponentId as Id, Corner, Edge, EditableMesh, Face,
    operations::Output,
    pair,
    selection::{Mode, Selection},
    triangulate,
};
use glam::Vec3;
use std::collections::{HashMap, HashSet};

/// The axis the copy is turned along: X mirrors across the plane where X is zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

/// With `weld`, the two halves share the vertices on the plane and lose the faces lying on it,
/// so half a model becomes a closed whole. Without it the copy is a separate shell. The copy is
/// what comes back selected: one face for each face copied, or its triangles (see `reversed`).
pub fn apply(mesh: &EditableMesh, axis: Axis, weld: bool) -> Result<Output, String> {
    let source = mesh.data();
    let prepared = mesh.prepared();
    let Some((min, max)) = prepared.bounds else {
        return Err("A malha está vazia: não há o que espelhar.".into());
    };
    let axis = axis as usize;
    let tolerance = ((max - min).max_element() * 1e-5).max(1e-7);
    let mut data = source.clone();
    let mut copies = HashMap::new();
    let mut positions = HashMap::new();
    for (i, vertex) in source.vertices.iter().enumerate() {
        let mut position = Vec3::from(vertex.position);
        let copy = if weld && position[axis].abs() <= tolerance {
            // Exactly on the plane, so both halves are the image of each other.
            position[axis] = 0.;
            data.vertices[i].position = position.to_array();
            vertex.id
        } else {
            position[axis] = -position[axis];
            data.add_vertex(position)?
        };
        copies.insert(vertex.id, copy);
        positions.insert(copy, position);
    }
    let on_plane = |face: &Face| weld && face.corners.iter().all(|c| copies[&c.vertex] == c.vertex);
    if copies.iter().all(|(vertex, copy)| vertex == copy) {
        return Err(
            "A malha inteira está sobre o plano do espelho. Afaste-a do plano ou desligue a solda."
                .into(),
        );
    }
    for (i, edge) in source.edges.iter().enumerate() {
        let sides = prepared.incident_faces[i]
            .iter()
            .filter(|&&(f, _)| !on_plane(&source.faces[f]))
            .count();
        if sides > 1 && edge.vertices.iter().all(|v| copies[v] == *v) {
            return Err("Com a solda ligada, a malha precisa ficar de um lado só do plano: uma aresta sobre ele já tem duas faces e ficaria com quatro. Corte o modelo ao meio ou desligue a solda.".into());
        }
    }
    data.faces.retain(|face| !on_plane(face));
    let mut mirrored = Vec::new();
    for (i, face) in source.faces.iter().enumerate() {
        if on_plane(face) {
            continue;
        }
        for mut corners in reversed(mesh, i, |id| copies[&id], |id| positions[&id]) {
            for corner in &mut corners {
                corner.normal = corner.normal.map(|mut normal| {
                    normal[axis] = -normal[axis];
                    normal
                });
            }
            mirrored.push(data.add_face(corners)?);
        }
    }
    // An edge that only had faces lying on the plane goes with them; a loose one is copied.
    data.edges.retain(|edge| {
        let uses = &prepared.incident_faces[prepared.edges[&edge.id]];
        uses.is_empty() || !uses.iter().all(|&(f, _)| on_plane(&source.faces[f]))
    });
    let mut pairs: HashSet<_> = source.edges.iter().map(|e| pair(e.vertices)).collect();
    for edge in &source.edges {
        let vertices = edge.vertices.map(|v| copies[&v]);
        if pairs.insert(pair(vertices)) {
            let id = data.allocate_id()?;
            data.edges.push(Edge { id, vertices });
        }
    }
    let had_edges: HashSet<Id> = source.edges.iter().flat_map(|e| e.vertices).collect();
    let has_edges: HashSet<Id> = data.edges.iter().flat_map(|e| e.vertices).collect();
    data.vertices
        .retain(|v| has_edges.contains(&v.id) || !had_edges.contains(&v.id));
    data.complete_edges()?;
    let mesh = EditableMesh::new(data)
        .map_err(|e| format!("{e} Afaste a malha do plano do espelho ou desligue a solda."))?;
    Ok(Output {
        mesh,
        selection: Selection {
            mode: Mode::Face,
            ids: mirrored,
            through: false,
        },
        new_faces: vec![],
    })
}

/// A face the other way round, on the vertices `map` gives, at `position`: its image in a
/// mirror, or its back. A folded face bends by the order of its corner list, so the list starts
/// where the copy comes out with the triangles of the source. When no start does (the order of
/// the ids counts too, and a copy may share vertices with its source), the copy comes as those
/// triangles, one face each: more faces, the same surface and the same painting.
pub(super) fn reversed(
    mesh: &EditableMesh,
    face: usize,
    map: impl Fn(Id) -> Id,
    position: impl Fn(Id) -> Vec3,
) -> Vec<Vec<Corner>> {
    let prepared = mesh.prepared();
    let source = &mesh.data().faces[face];
    let copy = |corner: &Corner| Corner {
        vertex: map(corner.vertex),
        ..corner.clone()
    };
    let mut corners: Vec<Corner> = source.corners.iter().rev().map(copy).collect();
    if !prepared.folded.contains(&source.id) {
        return vec![corners];
    }
    let sorted = |mut triangles: Vec<[Id; 3]>| {
        for triangle in &mut triangles {
            triangle.sort_unstable();
        }
        triangles.sort_unstable();
        triangles
    };
    // `prepare` lists the triangles face after face, so one face is a run of them.
    let first = prepared
        .triangles
        .partition_point(|t| prepared.faces[&t.face] < face);
    let triangles: Vec<[usize; 3]> = prepared.triangles[first..]
        .iter()
        .take_while(|t| t.face == source.id)
        .map(|t| t.corners)
        .collect();
    let wanted = sorted(
        triangles
            .iter()
            .map(|t| t.map(|i| map(source.corners[i].vertex)))
            .collect(),
    );
    // As when a face is flipped: the same real corner first usually keeps the fold.
    let points: Vec<Vec3> = source
        .corners
        .iter()
        .map(|c| mesh.position(c.vertex).unwrap())
        .collect();
    let start = triangulate::real_corners(&points)
        .ok()
        .and_then(|real| real.first().copied())
        .unwrap_or(0);
    let count = corners.len();
    corners.rotate_left(count - 1 - start);
    // Each start costs a triangulation: a huge outline tries only its first few.
    for _ in 0..count.min((2_000_000 / (count * count)).max(1)) {
        let points: Vec<Vec3> = corners.iter().map(|c| position(c.vertex)).collect();
        let ids: Vec<Id> = corners.iter().map(|c| c.vertex).collect();
        let same = triangulate::polygon(&points, &ids).is_ok_and(|found| {
            sorted(found.triangles.iter().map(|t| t.map(|i| ids[i])).collect()) == wanted
        });
        if same {
            return vec![corners];
        }
        corners.rotate_left(1);
    }
    triangles
        .iter()
        .map(|t| t.iter().rev().map(|&i| copy(&source.corners[i])).collect())
        .collect()
}
