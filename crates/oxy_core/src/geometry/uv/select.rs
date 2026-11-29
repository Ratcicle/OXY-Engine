//! What can be selected on the image: corners of faces, by island, by face or by point.
use super::{
    UvRect,
    islands::{island_indices, same_place},
    pixels,
};
use crate::geometry::{ComponentId, EditableMesh};
use glam::{DVec2, Vec2};
use std::collections::{HashMap, HashSet};

/// A corner of a face: the face and the place of the corner in its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UvCorner {
    pub face: ComponentId,
    pub corner: usize,
}

/// A point of the image the editor can grab: the corners that share one vertex of the mesh and
/// one position on the image, within [`super::JOIN_TOLERANCE`] of the first of them. Faces
/// joined on the image meet in one point and move together; across a seam the same vertex has
/// a point on each side.
#[derive(Clone, Debug, PartialEq)]
pub struct UvPoint {
    pub vertex: ComponentId,
    /// Where the first of its corners is.
    pub uv: Vec2,
    /// In the order of the piece.
    pub corners: Vec<UvCorner>,
}

/// The corners an edit moves. Whole islands, whole faces and points all come down to corners;
/// the list is kept sorted, each corner once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UvSelection {
    pub corners: Vec<UvCorner>,
}
impl UvSelection {
    fn sorted(mut corners: Vec<UvCorner>) -> Self {
        corners.sort_unstable();
        corners.dedup();
        Self { corners }
    }
    /// Every corner of `faces`, and only those: moving them takes the faces off the islands
    /// they are in. [`Self::joined`] adds the corners that sit on the same points, to move the
    /// faces without opening a seam around them. A face the piece does not have is left out.
    pub fn from_faces(mesh: &EditableMesh, faces: &[ComponentId]) -> Self {
        Self::sorted(
            faces
                .iter()
                .filter_map(|id| mesh.face(*id))
                .flat_map(|face| {
                    (0..face.corners.len()).map(|corner| UvCorner {
                        face: face.id,
                        corner,
                    })
                })
                .collect(),
        )
    }
    /// Every corner of the islands `faces` are in.
    pub fn from_islands(mesh: &EditableMesh, faces: &[ComponentId]) -> Self {
        let islands = island_indices(mesh);
        let prepared = mesh.prepared();
        let wanted: HashSet<usize> = faces
            .iter()
            .filter_map(|id| prepared.faces.get(id))
            .map(|face| islands[*face])
            .collect();
        let whole: Vec<ComponentId> = mesh
            .data()
            .faces
            .iter()
            .zip(&islands)
            .filter(|(_, island)| wanted.contains(island))
            .map(|(face, _)| face.id)
            .collect();
        Self::from_faces(mesh, &whole)
    }
    /// Every corner of `points`, as [`points`], [`pick_point`] and [`points_in_rect`] give them.
    pub fn from_points(points: &[UvPoint]) -> Self {
        Self::sorted(
            points
                .iter()
                .flat_map(|point| point.corners.iter().copied())
                .collect(),
        )
    }
    /// The selection and every corner that sits on a point of one of its corners: what moves
    /// when joined corners are not to come apart.
    pub fn joined(&self, mesh: &EditableMesh) -> Self {
        let chosen: HashSet<UvCorner> = self.corners.iter().copied().collect();
        let mut corners = self.corners.clone();
        for point in points(mesh) {
            if point.corners.iter().any(|corner| chosen.contains(corner)) {
                corners.extend(point.corners);
            }
        }
        Self::sorted(corners)
    }
    /// The faces with a corner in the selection, in the order of the piece: those an edit of
    /// the selection changes on the image.
    pub fn faces(&self, mesh: &EditableMesh) -> Vec<ComponentId> {
        let touched: HashSet<ComponentId> = self.corners.iter().map(|corner| corner.face).collect();
        mesh.data()
            .faces
            .iter()
            .filter(|face| touched.contains(&face.id))
            .map(|face| face.id)
            .collect()
    }
    pub fn is_empty(&self) -> bool {
        self.corners.is_empty()
    }
    /// The face and the corner of each selected corner as places in the piece, or why the
    /// selection does not serve this piece.
    pub(super) fn places(&self, mesh: &EditableMesh) -> Result<Vec<(usize, usize)>, String> {
        if self.corners.is_empty() {
            return Err("Selecione ilhas, faces ou pontos na imagem.".into());
        }
        let prepared = mesh.prepared();
        let mut seen = HashSet::new();
        self.corners
            .iter()
            .filter(|corner| seen.insert(**corner))
            .map(|corner| {
                prepared
                    .faces
                    .get(&corner.face)
                    .copied()
                    .filter(|face| corner.corner < mesh.data().faces[*face].corners.len())
                    .map(|face| (face, corner.corner))
                    .ok_or_else(|| {
                        "A seleção aponta para uma face que não existe mais nesta peça. \
                         Selecione de novo."
                            .to_string()
                    })
            })
            .collect()
    }
}

/// The point each corner is in, as a place in the list of [`points`], for the faces and the
/// corners in the order of the piece; and the points.
pub(super) fn point_indices(mesh: &EditableMesh) -> (Vec<Vec<usize>>, Vec<UvPoint>) {
    let faces = &mesh.data().faces;
    let mut around: HashMap<ComponentId, Vec<(usize, usize)>> = HashMap::new();
    for (index, face) in faces.iter().enumerate() {
        for (corner, at) in face.corners.iter().enumerate() {
            around.entry(at.vertex).or_default().push((index, corner));
        }
    }
    let mut of: Vec<Vec<usize>> = faces
        .iter()
        .map(|face| vec![usize::MAX; face.corners.len()])
        .collect();
    let mut found = Vec::new();
    for (index, face) in faces.iter().enumerate() {
        for (corner, first) in face.corners.iter().enumerate() {
            if of[index][corner] != usize::MAX {
                continue;
            }
            // The corners of this vertex still without a point, in the order of the piece.
            let mut corners = Vec::new();
            for &(other, at) in &around[&first.vertex] {
                if of[other][at] == usize::MAX && same_place(first, &faces[other].corners[at]) {
                    of[other][at] = found.len();
                    corners.push(UvCorner {
                        face: faces[other].id,
                        corner: at,
                    });
                }
            }
            found.push(UvPoint {
                vertex: first.vertex,
                uv: Vec2::from(first.uv),
                corners,
            });
        }
    }
    (of, found)
}

/// Every point of the piece on the image (see [`UvPoint`]), in the order of the piece by the
/// first corner of each.
pub fn points(mesh: &EditableMesh) -> Vec<UvPoint> {
    point_indices(mesh).1
}

/// The point `corner` is in; none for a corner the piece does not have.
pub fn point_of(mesh: &EditableMesh, corner: UvCorner) -> Option<UvPoint> {
    points(mesh)
        .into_iter()
        .find(|point| point.corners.contains(&corner))
}

/// The point nearest to `uv` and no further than `radius` from it, measured in pixels of an
/// image of `image_size` so the reach is round on an image that is not square. Of two points
/// just as near, the first in the order of the piece.
pub fn pick_point(
    mesh: &EditableMesh,
    uv: Vec2,
    radius: f32,
    image_size: [u32; 2],
) -> Option<UvPoint> {
    let size = pixels(image_size).ok()?;
    let away = |point: &UvPoint| ((point.uv - uv).as_dvec2() * size).length();
    points(mesh)
        .into_iter()
        .map(|point| (away(&point), point))
        .filter(|(away, _)| *away <= f64::from(radius))
        // `min_by` keeps the first of two equal ones.
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, point)| point)
}

/// The points inside `rect` or on its sides, in the order of the piece.
pub fn points_in_rect(mesh: &EditableMesh, rect: UvRect) -> Vec<UvPoint> {
    points(mesh)
        .into_iter()
        .filter(|point| rect.contains(point.uv))
        .collect()
}

/// Whether a triangle and a rectangle have a point in common, their sides included.
fn triangle_meets(triangle: [DVec2; 3], min: DVec2, max: DVec2) -> bool {
    let low = triangle[0].min(triangle[1]).min(triangle[2]);
    let high = triangle[0].max(triangle[1]).max(triangle[2]);
    if low.cmpgt(max).any() || high.cmplt(min).any() {
        return false;
    }
    // Two convex shapes are apart when a side of one of them has the other wholly beyond it.
    let corners = [min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y)];
    (0..3).all(|side| {
        let across = (triangle[(side + 1) % 3] - triangle[side]).perp();
        let range = |points: &[DVec2]| {
            points
                .iter()
                .map(|point| point.dot(across))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), at| {
                    (low.min(at), high.max(at))
                })
        };
        let (ours, theirs) = (range(&triangle), range(&corners));
        ours.0 <= theirs.1 && theirs.0 <= ours.1
    })
}

/// The faces `rect` touches on the image: those with a triangle that has a point inside it or
/// on its sides. What a box drawn over the image selects, in the order of the piece.
pub fn faces_in_rect(mesh: &EditableMesh, rect: UvRect) -> Vec<ComponentId> {
    let (min, max) = (rect.min.as_dvec2(), rect.max.as_dvec2());
    let mut found: Vec<ComponentId> = Vec::new();
    for triangle in &mesh.prepared().triangles {
        if found.last() == Some(&triangle.face) {
            continue;
        }
        let face = mesh.face(triangle.face).expect("Validated face");
        let corners = triangle
            .corners
            .map(|corner| Vec2::from(face.corners[corner].uv).as_dvec2());
        if triangle_meets(corners, min, max) {
            found.push(triangle.face);
        }
    }
    found
}

/// The rectangle of the image around the corners of `selection`; none when it is empty or
/// does not serve this piece.
pub fn bounds(mesh: &EditableMesh, selection: &UvSelection) -> Option<UvRect> {
    let places = selection.places(mesh).ok()?;
    UvRect::around(
        places
            .into_iter()
            .map(|(face, corner)| Vec2::from(mesh.data().faces[face].corners[corner].uv)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_triangle_meets_a_rectangle_it_touches_crosses_or_holds() {
        let triangle = [DVec2::new(0., 0.), DVec2::new(4., 0.), DVec2::new(0., 4.)];
        let meets = |min: [f64; 2], max: [f64; 2]| {
            triangle_meets(triangle, DVec2::from(min), DVec2::from(max))
        };
        // Inside it, around it, across a side and on a corner.
        assert!(meets([1., 1.], [1.5, 1.5]));
        assert!(meets([-1., -1.], [5., 5.]));
        assert!(meets([1.5, 1.5], [3., 3.]));
        assert!(meets([4., 0.], [5., 1.]));
        // Beside it, and in the corner of its box that the slanted side leaves out.
        assert!(!meets([4.5, 0.], [5., 1.]));
        assert!(!meets([2.5, 2.5], [4., 4.]));
        assert!(!meets([-2., -2.], [-1., -1.]));
    }
}
