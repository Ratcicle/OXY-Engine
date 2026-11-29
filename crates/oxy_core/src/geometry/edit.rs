//! Atomic geometry edits: validate a private candidate before exposing it to editor/runtime.
use super::{
    EditableMesh,
    selection::{Mode, Selection},
};
use glam::{Mat4, Vec3};
use std::collections::HashSet;
pub fn transform(
    mesh: &EditableMesh,
    selection: &Selection,
    delta: Mat4,
) -> Result<EditableMesh, String> {
    if delta == Mat4::IDENTITY {
        return Ok(mesh.clone());
    }
    if !delta.is_finite() || delta.determinant().abs() < 1e-8 {
        return Err("Transformação não invertível; escolha uma escala diferente de zero.".into());
    }
    let ids: HashSet<_> = selection.vertices(mesh).into_iter().collect();
    if ids.is_empty() {
        return Err("Selecione componentes para transformar.".into());
    }
    let mut data = mesh.data().clone();
    for v in &mut data.vertices {
        if ids.contains(&v.id) {
            v.position = delta.transform_point3(Vec3::from(v.position)).to_array();
        }
    }
    for face in &mut data.faces {
        for corner in &mut face.corners {
            corner.normal = None;
        }
    }
    EditableMesh::new(data)
}
pub fn delete(
    mesh: &EditableMesh,
    selection: &Selection,
    keep_edges: bool,
) -> Result<EditableMesh, String> {
    if selection.ids.is_empty() {
        return Err("Selecione componentes para excluir.".into());
    }
    let ids: HashSet<_> = selection.ids.iter().copied().collect();
    let mut data = mesh.data().clone();
    match selection.mode {
        Mode::Object => {
            return Err("Use o modo Face, Aresta ou Vértice para excluir componentes.".into());
        }
        Mode::Face => {
            data.faces.retain(|f| !ids.contains(&f.id));
            if !keep_edges {
                let used: HashSet<_> = data
                    .faces
                    .iter()
                    .flat_map(|f| {
                        f.corners
                            .iter()
                            .zip(f.corners.iter().cycle().skip(1))
                            .take(f.corners.len())
                            .map(|(a, b)| super::pair([a.vertex, b.vertex]))
                    })
                    .collect();
                let removed: HashSet<_> = mesh
                    .data()
                    .faces
                    .iter()
                    .filter(|f| ids.contains(&f.id))
                    .flat_map(|f| {
                        f.corners
                            .iter()
                            .zip(f.corners.iter().cycle().skip(1))
                            .take(f.corners.len())
                            .map(|(a, b)| super::pair([a.vertex, b.vertex]))
                    })
                    .collect();
                data.edges.retain(|e| {
                    !removed.contains(&super::pair(e.vertices))
                        || used.contains(&super::pair(e.vertices))
                });
            }
        }
        Mode::Edge => {
            let faces: HashSet<_> = selection
                .ids
                .iter()
                .filter_map(|id| mesh.prepared().edges.get(id))
                .flat_map(|&i| {
                    mesh.prepared().incident_faces[i]
                        .iter()
                        .map(|&(fi, _)| mesh.data().faces[fi].id)
                })
                .collect();
            data.faces.retain(|f| !faces.contains(&f.id));
            data.edges.retain(|e| !ids.contains(&e.id));
        }
        Mode::Vertex => {
            data.faces
                .retain(|f| !f.corners.iter().any(|c| ids.contains(&c.vertex)));
            data.edges
                .retain(|e| !e.vertices.iter().any(|id| ids.contains(id)));
            data.vertices.retain(|v| !ids.contains(&v.id));
        }
    }
    EditableMesh::new(data)
}
/// Bends the selected folded faces along their other diagonal. Only the order of their corner
/// list changes: positions, UVs, edges and the outline stay as they are.
pub fn swap_diagonal(mesh: &EditableMesh, selection: &Selection) -> Result<EditableMesh, String> {
    if selection.mode != Mode::Face || selection.ids.is_empty() {
        return Err("Selecione as faces dobradas para trocar a diagonal.".into());
    }
    let ids: HashSet<_> = selection.ids.iter().copied().collect();
    let triangles = |mesh: &EditableMesh, face: u32| {
        let corners = &mesh.face(face).unwrap().corners;
        let mut found: Vec<_> = mesh
            .prepared()
            .triangles
            .iter()
            .filter(|t| t.face == face)
            .map(|t| {
                let mut vertices = t.corners.map(|i| corners[i].vertex);
                vertices.sort_unstable();
                vertices
            })
            .collect();
        found.sort_unstable();
        found
    };
    let mut data = mesh.data().clone();
    let mut candidates = Vec::new();
    let mut any_folded = false;
    for face in &mut data.faces {
        if !ids.contains(&face.id) || !mesh.prepared().folded.contains(&face.id) {
            continue;
        }
        any_folded = true;
        let points: Vec<Vec3> = face
            .corners
            .iter()
            .map(|c| mesh.position(c.vertex).unwrap())
            .collect();
        if let &[_, second, _, _] = super::triangulate::real_corners(&points)?.as_slice() {
            face.corners.rotate_left(second);
            candidates.push(face.id);
        }
    }
    if candidates.is_empty() {
        return Err(if any_folded {
            "Só faces de quatro cantos têm outra diagonal. Triangule a face para controlar onde ela dobra."
        } else {
            "Nenhuma face selecionada está dobrada: numa face plana, a diagonal não muda a forma."
        }
        .into());
    }
    let swapped = EditableMesh::new(data)?;
    if candidates
        .iter()
        .all(|&face| triangles(mesh, face) == triangles(&swapped, face))
    {
        return Err("Estas faces só podem dobrar na diagonal atual.".into());
    }
    Ok(swapped)
}
pub fn triangulate(mesh: &EditableMesh, selection: &Selection) -> Result<EditableMesh, String> {
    if selection.mode != Mode::Face || selection.ids.is_empty() {
        return Err("Selecione as faces a triangular.".into());
    }
    if selection.ids.iter().any(|&id| mesh.face(id).is_none()) {
        return Err("A seleção contém uma face ausente.".into());
    }
    let ids: HashSet<_> = selection
        .ids
        .iter()
        .copied()
        .filter(|&id| mesh.face(id).unwrap().corners.len() > 3)
        .collect();
    if ids.is_empty() {
        return Ok(mesh.clone());
    }
    let mut data = mesh.data().clone();
    data.faces.retain(|f| !ids.contains(&f.id));
    for triangle in &mesh.prepared().triangles {
        if ids.contains(&triangle.face) {
            let face = mesh.face(triangle.face).unwrap();
            data.add_face(triangle.corners.map(|i| face.corners[i].clone()).to_vec())?;
        }
    }
    data.complete_edges()?;
    EditableMesh::new(data)
}
