//! Islands: the faces that hold together on the image.
use super::{JOIN_TOLERANCE, UvRect};
use crate::geometry::{ComponentId, Corner, EditableMesh, Face};
use glam::Vec2;

/// Faces joined on the image, and the rectangle of the image around them.
#[derive(Clone, Debug, PartialEq)]
pub struct Island {
    /// In the order of the piece.
    pub faces: Vec<ComponentId>,
    pub bounds: UvRect,
}

/// Whether two corners of one vertex sit on the same point of the image.
pub(super) fn same_place(a: &Corner, b: &Corner) -> bool {
    (Vec2::from(a.uv) - Vec2::from(b.uv)).abs().max_element() <= JOIN_TOLERANCE
}

/// Whether the edge two faces share is one line on the image: the UVs of both of its ends are
/// the same on the two faces. `uses` are the face and the corner the edge starts from in each,
/// as [`crate::geometry::PreparedMesh::incident_faces`] gives them.
fn joined(faces: &[Face], uses: [(usize, usize); 2]) -> bool {
    let [(first, a), (second, b)] = uses;
    let (one, other) = (&faces[first].corners, &faces[second].corners);
    let (a, a_next) = (&one[a], &one[(a + 1) % one.len()]);
    let (b, b_next) = (&other[b], &other[(b + 1) % other.len()]);
    // Two faces usually run along their edge in opposite directions.
    if a.vertex == b.vertex {
        same_place(a, b) && same_place(a_next, b_next)
    } else {
        same_place(a, b_next) && same_place(a_next, b)
    }
}

/// Whether every corner of `after`, an edit of the UVs of `before`, sits on the point of the
/// image it had, within [`JOIN_TOLERANCE`]: the edit put every face back where it was.
pub fn same_places(before: &EditableMesh, after: &EditableMesh) -> bool {
    let (old, new) = (&before.data().faces, &after.data().faces);
    old.len() == new.len()
        && old.iter().zip(new).all(|(old, new)| {
            old.corners.len() == new.corners.len()
                && old
                    .corners
                    .iter()
                    .zip(&new.corners)
                    .all(|(a, b)| same_place(a, b))
        })
}

/// The island of each face, numbered from zero in the order [`islands`] lists them, for the
/// faces in the order of the piece.
pub(super) fn island_indices(mesh: &EditableMesh) -> Vec<usize> {
    joined_indices(mesh, |_| true)
}

/// [`island_indices`] as if the piece had only the faces at the places `taken`: the others join
/// nothing, and each is numbered by itself.
fn joined_indices(mesh: &EditableMesh, taken: impl Fn(usize) -> bool) -> Vec<usize> {
    let faces = &mesh.data().faces;
    let mut parent: Vec<usize> = (0..faces.len()).collect();
    fn root(parent: &mut [usize], mut face: usize) -> usize {
        while parent[face] != face {
            parent[face] = parent[parent[face]];
            face = parent[face];
        }
        face
    }
    for uses in &mesh.prepared().incident_faces {
        let &[(first, a), (second, b)] = uses.as_slice() else {
            continue;
        };
        if taken(first) && taken(second) && joined(faces, [(first, a), (second, b)]) {
            let (first, second) = (root(&mut parent, first), root(&mut parent, second));
            // The first face of an island in the order of the piece stands for it.
            parent[first.max(second)] = first.min(second);
        }
    }
    let mut number = vec![usize::MAX; faces.len()];
    let mut count = 0;
    (0..faces.len())
        .map(|face| {
            let first = root(&mut parent, face);
            if number[first] == usize::MAX {
                number[first] = count;
                count += 1;
            }
            number[first]
        })
        .collect()
}

/// The islands of a piece. Two faces are in one island when they share an edge of the mesh and
/// the UVs of both of its ends are the same on the two faces, within [`JOIN_TOLERANCE`]: the
/// edge is one line on the image. An edge whose two faces keep different UVs for it is a seam.
/// The islands come in the order of their first face in the piece, and so do their faces.
pub fn islands(mesh: &EditableMesh) -> Vec<Island> {
    let mut found: Vec<Island> = Vec::new();
    for (face, island) in mesh.data().faces.iter().zip(island_indices(mesh)) {
        let bounds = UvRect::around(face.corners.iter().map(|corner| Vec2::from(corner.uv)))
            .expect("A face has corners");
        match found.get_mut(island) {
            Some(island) => {
                island.faces.push(face.id);
                island.bounds = UvRect {
                    min: island.bounds.min.min(bounds.min),
                    max: island.bounds.max.max(bounds.max),
                };
            }
            // A new island is always the next number.
            None => found.push(Island {
                faces: vec![face.id],
                bounds,
            }),
        }
    }
    found
}

/// The islands `faces` form among themselves: those joined on the image, as [`islands`] tells,
/// through edges two of them share, whatever the rest of the piece does. The islands come in the
/// order of their first face in the piece, and so do their faces; an id that is not a face of
/// the piece is left out.
pub fn islands_among(mesh: &EditableMesh, faces: &[ComponentId]) -> Vec<Vec<ComponentId>> {
    let prepared = mesh.prepared();
    let mut taken = vec![false; mesh.data().faces.len()];
    for face in faces {
        if let Some(&place) = prepared.faces.get(face) {
            taken[place] = true;
        }
    }
    let indices = joined_indices(mesh, |face| taken[face]);
    let mut found: Vec<Vec<ComponentId>> = vec![Vec::new(); taken.len()];
    for (place, face) in mesh.data().faces.iter().enumerate() {
        if taken[place] {
            found[indices[place]].push(face.id);
        }
    }
    found.retain(|island| !island.is_empty());
    found
}

/// The seams between `faces`: the edges two of them share whose UVs part there, so the edge is
/// two lines on the image, as [`islands`] tells. In the order of the edges of the piece; an id
/// that is not a face of the piece is left out.
pub fn seams(mesh: &EditableMesh, faces: &[ComponentId]) -> Vec<ComponentId> {
    let prepared = mesh.prepared();
    let data = mesh.data();
    let mut chosen = vec![false; data.faces.len()];
    for face in faces {
        if let Some(&place) = prepared.faces.get(face) {
            chosen[place] = true;
        }
    }
    prepared
        .incident_faces
        .iter()
        .zip(&data.edges)
        .filter_map(|(uses, edge)| {
            let &[(first, a), (second, b)] = uses.as_slice() else {
                return None;
            };
            (chosen[first] && chosen[second] && !joined(&data.faces, [(first, a), (second, b)]))
                .then_some(edge.id)
        })
        .collect()
}

/// The island `face` is in; none for a face the piece does not have.
pub fn island_of(mesh: &EditableMesh, face: ComponentId) -> Option<Island> {
    mesh.face(face)?;
    islands(mesh)
        .into_iter()
        .find(|island| island.faces.contains(&face))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::Primitive,
        geometry::primitives::{Parameters, generate},
    };

    /// Two square faces side by side, joined on the image, with the UVs of the second one
    /// moved by `shift` across.
    fn pair(shift: f32) -> EditableMesh {
        let parameters = Parameters {
            plane_divisions: [2, 1],
            ..Default::default()
        };
        let mut data = generate(Primitive::Plane, 8, parameters)
            .unwrap()
            .data()
            .clone();
        for corner in &mut data.faces[1].corners {
            corner.uv[0] += shift;
        }
        EditableMesh::new(data).unwrap()
    }

    #[test]
    fn an_edge_is_joined_while_its_ends_are_within_the_tolerance() {
        assert_eq!(islands(&pair(0.)).len(), 1);
        // The rounding of a UV does not open a seam; a tenth of a pixel on a large image does.
        assert_eq!(islands(&pair(JOIN_TOLERANCE * 0.5)).len(), 1);
        let apart = islands(&pair(JOIN_TOLERANCE * 4.));
        assert_eq!(apart.len(), 2);
        assert_eq!(apart[0].bounds.min, Vec2::ZERO);
        assert_eq!(apart[0].bounds.max, Vec2::new(0.5, 1.));
        assert_eq!(island_indices(&pair(0.25)), [0, 1]);
        // An edge with one end joined and the other apart is a seam all the same.
        let mut data = pair(0.).data().clone();
        let first: Vec<ComponentId> = data.faces[0].corners.iter().map(|c| c.vertex).collect();
        let corner = data.faces[1]
            .corners
            .iter_mut()
            .find(|corner| first.contains(&corner.vertex))
            .unwrap();
        corner.uv[1] += 0.1;
        let open = EditableMesh::new(data).unwrap();
        assert_eq!(islands(&open).len(), 2);
    }
}
