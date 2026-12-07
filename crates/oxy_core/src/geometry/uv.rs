//! The UVs of a piece on its image: what the UV editor reads and changes.
//!
//! A UV belongs to a corner of a face, with (0,0) at the top-left of the image and v growing
//! downwards, as painting uses it. Every edit here gives back a new mesh in which only the UVs
//! of corners changed, or says in a sentence why it cannot be done; a refused edit changes
//! nothing. Edits are measured in pixels of the image, so a turn on an image that is not square
//! is still a turn, and nothing an edit moves may leave the image: the renderer repeats the last
//! row of pixels past the border, it does not repeat the image.
use super::{ComponentId, Corner, EditableMesh, Face, Triangle};
use glam::{DVec2, Vec2};

mod islands;
mod layout;
mod overlap;
mod project;
mod select;
mod separate;
mod snap;
mod stretch;
mod transform;
mod unfold;

pub use islands::{Island, island_of, islands, islands_among, same_places, seams};
pub use layout::{
    AutoLayout, MAX_UNFOLD_ANGLE, UNFOLD_ANGLE, Unfolded, auto_layout, laid_densities,
    laid_density, texel_densities, texel_density, unfold_layout, unfold_layout_within,
};
pub use overlap::{
    Overlap, face_pixels, overlap_pixels, overlapping_faces, overlaps_within_islands,
};
pub use project::{project_from_view, projection_target};
pub use select::{
    UvCorner, UvPoint, UvSelection, bounds, faces_in_rect, pick_point, point_of, points,
    points_in_rect,
};
pub use separate::{overlap_groups, separate_overlaps};
pub use snap::{Snapped, snap_delta, snap_to_pixels};
pub use stretch::stretches;
pub use transform::{
    Flip, clamp_translation, mirror, rotate, rotate_quarter, scale, transform, translate,
};

/// How far apart, in UV, two corners of one vertex may sit and still be the same point of the
/// image: a twelfth of a pixel on the largest texture, and a hundred times the rounding of a UV.
pub const JOIN_TOLERANCE: f32 = 1e-5;

/// How far past the border of the image, in pixels, a corner an edit moved still counts as on
/// it, and is put on the border: what painting resolves of a pixel, far more than the rounding
/// of a UV.
pub const BORDER_TOLERANCE: f64 = 1. / 256.;

/// The area on the image, in square pixels, under which a face has none: a thousandth of a
/// pixel each way. An edit never takes a face that had area below it.
pub const MIN_FACE_AREA: f64 = 1e-6;

/// A rectangle of the image in UV, with its sides along the image's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvRect {
    pub min: Vec2,
    pub max: Vec2,
}
impl UvRect {
    /// The whole image.
    pub const IMAGE: Self = Self {
        min: Vec2::ZERO,
        max: Vec2::ONE,
    };
    /// The rectangle between two opposite corners, whichever they are.
    pub fn new(a: Vec2, b: Vec2) -> Self {
        Self {
            min: a.min(b),
            max: a.max(b),
        }
    }
    /// The smallest rectangle around `points`; none without points.
    pub fn around(points: impl IntoIterator<Item = Vec2>) -> Option<Self> {
        points.into_iter().fold(None, |rect, point| {
            Some(rect.map_or(
                Self {
                    min: point,
                    max: point,
                },
                |rect: Self| Self {
                    min: rect.min.min(point),
                    max: rect.max.max(point),
                },
            ))
        })
    }
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }
    pub fn center(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }
    /// Whether `point` is inside or on a side.
    pub fn contains(&self, point: Vec2) -> bool {
        point.cmpge(self.min).all() && point.cmple(self.max).all()
    }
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

/// The faces whose UVs differ between two versions of a piece, in the order of `after`: the
/// faces an edit moved on the image, for painting to move along
/// ([`crate::painting::uv_move::move_pixels`]). A face only one of them has is left out.
pub fn changed_faces(before: &EditableMesh, after: &EditableMesh) -> Vec<ComponentId> {
    after
        .data()
        .faces
        .iter()
        .filter(|face| {
            before.face(face.id).is_some_and(|old| {
                old.corners.len() != face.corners.len()
                    || old
                        .corners
                        .iter()
                        .zip(&face.corners)
                        .any(|(a, b)| a.uv != b.uv)
            })
        })
        .map(|face| face.id)
        .collect()
}

/// The size of the image in pixels as the edits measure it, or why it has none.
fn pixels(image_size: [u32; 2]) -> Result<DVec2, String> {
    if image_size.contains(&0) {
        return Err("A textura não tem pixels.".into());
    }
    Ok(DVec2::new(
        f64::from(image_size[0]),
        f64::from(image_size[1]),
    ))
}

/// Where a corner is on an image of `size`, in pixels.
fn pixel(corner: &Corner, size: DVec2) -> DVec2 {
    DVec2::new(f64::from(corner.uv[0]), f64::from(corner.uv[1])) * size
}

/// The triangles of each face, in the order of the faces of the piece.
fn face_triangles(mesh: &EditableMesh) -> Vec<&[Triangle]> {
    // `prepare` lists the triangles face after face, and no face is without one.
    mesh.prepared()
        .triangles
        .chunk_by(|a, b| a.face == b.face)
        .collect()
}

/// The area of a face on the image, in the unit of `corner` squared: the sum of its triangles',
/// so a face folded over itself on the image still has what it covers twice.
fn image_area(triangles: &[Triangle], corner: impl Fn(usize) -> DVec2) -> f64 {
    triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.corners.map(&corner);
            (b - a).perp_dot(c - a).abs() * 0.5
        })
        .sum()
}

/// The UVs of `mesh` with those of `moved` corners replaced, as a new, validated mesh. `moved`
/// gives, for the face and the corner at these places in the piece, the new UV in pixels of an
/// image of `size`. A corner within [`BORDER_TOLERANCE`] of the border lands on it; one further
/// out is refused, and so is a face that had area on the image and would be left with none.
fn replaced(
    mesh: &EditableMesh,
    size: DVec2,
    moved: &[(usize, usize, DVec2)],
) -> Result<EditableMesh, String> {
    let mut data = mesh.data().clone();
    let mut touched = Vec::new();
    for &(face, corner, at) in moved {
        if !at.is_finite() {
            return Err("A mudança levaria um ponto a uma posição que não é um número.".into());
        }
        let low = at.cmplt(DVec2::splat(-BORDER_TOLERANCE)).any();
        if low || at.cmpgt(size + BORDER_TOLERANCE).any() {
            return Err(
                "A seleção sairia da imagem. Mova, gire ou reduza de modo que ela fique inteira \
                 dentro da textura."
                    .into(),
            );
        }
        let uv = (at / size).clamp(DVec2::ZERO, DVec2::ONE);
        data.faces[face].corners[corner].uv = [uv.x as f32, uv.y as f32];
        touched.push(face);
    }
    touched.sort_unstable();
    touched.dedup();
    let triangles = face_triangles(mesh);
    for face in touched {
        let area = |faces: &[Face]| {
            image_area(triangles[face], |corner| {
                pixel(&faces[face].corners[corner], size)
            })
        };
        if area(&mesh.data().faces) >= MIN_FACE_AREA && area(&data.faces) < MIN_FACE_AREA {
            return Err(
                "Uma face ficaria sem área na imagem, e não haveria onde pintá-la. Escolha uma \
                 mudança que não a achate."
                    .into(),
            );
        }
    }
    EditableMesh::new(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_takes_its_corners_in_any_order() {
        let rect = UvRect::new(Vec2::new(0.75, 0.25), Vec2::new(0.25, 0.5));
        assert_eq!(rect.min, Vec2::new(0.25, 0.25));
        assert_eq!(rect.max, Vec2::new(0.75, 0.5));
        assert_eq!(rect.size(), Vec2::new(0.5, 0.25));
        assert_eq!(rect.center(), Vec2::new(0.5, 0.375));
        assert!(rect.contains(Vec2::new(0.25, 0.5)) && !rect.contains(Vec2::new(0.2, 0.3)));
        assert_eq!(UvRect::around([]), None);
        assert_eq!(
            UvRect::around([Vec2::new(0.5, 0.1), Vec2::new(0.2, 0.9)]),
            Some(UvRect::new(Vec2::new(0.2, 0.1), Vec2::new(0.5, 0.9)))
        );
    }
}
