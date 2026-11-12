//! Faces leaving a mesh to become a mesh of their own.
use super::{ComponentId, EditableMesh, Face, MeshData, pair};
use std::collections::HashSet;

/// What [`split`] makes of a mesh: what stays, and the faces taken out as a mesh of their own.
#[derive(Clone, Debug)]
pub struct Split {
    pub rest: EditableMesh,
    pub taken: EditableMesh,
}

fn sides(face: &Face) -> impl Iterator<Item = [ComponentId; 2]> + '_ {
    face.corners
        .iter()
        .zip(face.corners.iter().cycle().skip(1))
        .take(face.corners.len())
        .map(|(a, b)| pair([a.vertex, b.vertex]))
}

/// Takes `faces` out of `mesh`. Both halves keep the ids, the UVs and the corner normals their
/// components had, so each shows what it showed and folds where it folded. An edge between a
/// face that goes and one that stays is in both, with its vertices; loose edges and vertices
/// stay behind.
pub fn split(mesh: &EditableMesh, faces: &[ComponentId]) -> Result<Split, String> {
    let ids: HashSet<_> = faces.iter().copied().collect();
    if ids.is_empty() {
        return Err("Selecione as faces que vão virar uma nova peça.".into());
    }
    if ids.iter().any(|id| mesh.face(*id).is_none()) {
        return Err("A seleção contém uma face ausente.".into());
    }
    let source = mesh.data();
    if ids.len() == source.faces.len() {
        return Err(
            "A seleção é a peça inteira: não sobraria nada nela. Tire algumas faces da seleção, \
             ou use Duplicar na Hierarquia para ter outra peça igual."
                .into(),
        );
    }
    let mut rest = source.clone();
    rest.faces.retain(|face| !ids.contains(&face.id));
    let mut taken = MeshData {
        next_id: source.next_id,
        shading: source.shading,
        ..Default::default()
    };
    taken.faces = source
        .faces
        .iter()
        .filter(|face| ids.contains(&face.id))
        .cloned()
        .collect();
    let taken_vertices: HashSet<_> = taken
        .faces
        .iter()
        .flat_map(|face| face.corners.iter().map(|corner| corner.vertex))
        .collect();
    let taken_sides: HashSet<_> = taken.faces.iter().flat_map(sides).collect();
    let kept_sides: HashSet<_> = rest.faces.iter().flat_map(sides).collect();
    taken.vertices = source
        .vertices
        .iter()
        .filter(|vertex| taken_vertices.contains(&vertex.id))
        .cloned()
        .collect();
    taken.edges = source
        .edges
        .iter()
        .filter(|edge| taken_sides.contains(&pair(edge.vertices)))
        .cloned()
        .collect();
    // What stays loses the sides only the faces taken had, then the vertices nothing holds.
    rest.edges.retain(|edge| {
        !taken_sides.contains(&pair(edge.vertices)) || kept_sides.contains(&pair(edge.vertices))
    });
    let held: HashSet<_> = rest
        .faces
        .iter()
        .flat_map(|face| face.corners.iter().map(|corner| corner.vertex))
        .chain(rest.edges.iter().flat_map(|edge| edge.vertices))
        .collect();
    rest.vertices
        .retain(|vertex| held.contains(&vertex.id) || !taken_vertices.contains(&vertex.id));
    Ok(Split {
        rest: EditableMesh::new(rest)?,
        taken: EditableMesh::new(taken)?,
    })
}
