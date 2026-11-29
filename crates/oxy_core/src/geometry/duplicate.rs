//! Copies of faces on vertices of their own: a separate shell in the same place, to be moved.
use super::{
    EditableMesh,
    operations::Output,
    selection::{Mode, Selection},
};
use std::collections::HashMap;

/// The copies keep the UVs of the faces they copy, and so share their painting: none needs
/// atlas space.
pub fn apply(mesh: &EditableMesh, selection: &Selection) -> Result<Output, String> {
    let mut valid = selection.clone();
    valid.sanitize(mesh);
    if selection.mode != Mode::Face || valid.ids.is_empty() || valid.ids != selection.ids {
        return Err("Selecione as faces a duplicar.".into());
    }
    let mut data = mesh.data().clone();
    // In the order of the ids: which corner has the lower id sets the folds of a face, and the
    // copy must bend like the original.
    let mut vertices = selection.vertices(mesh);
    vertices.sort_unstable();
    let mut copies = HashMap::new();
    for vertex in vertices {
        copies.insert(vertex, data.add_vertex(mesh.position(vertex).unwrap())?);
    }
    let mut next = selection.clone();
    next.ids.clear();
    for &id in &selection.ids {
        let mut corners = mesh.face(id).unwrap().corners.clone();
        for corner in &mut corners {
            corner.vertex = copies[&corner.vertex];
        }
        next.ids.push(data.add_face(corners)?);
    }
    data.complete_edges()?;
    Ok(Output {
        mesh: EditableMesh::new(data)?,
        selection: next,
        new_faces: vec![],
    })
}
