//! How an edit of the UVs scales what each face shows of the image.
use super::{face_triangles, pixel, pixels};
use crate::geometry::{ComponentId, EditableMesh};
use glam::{DMat2, DVec2};
use std::collections::HashSet;

/// The height, in pixels, under which a triangle is too thin on the image to tell how it is
/// scaled: the rounding of its UVs would count for more than the edit.
const THIN: f64 = 0.5;

/// How much the picture of each of `faces` is scaled when the UVs of `before` become those of
/// `after`, an edit of them, on an image of `image_size`: the least and the most, in any
/// direction, over the triangles of the face. Both are 1 for a face that only moved, turned or
/// was mirrored. In the order of the piece; a face without a triangle half a pixel tall on the
/// image before is left out.
pub fn stretches(
    before: &EditableMesh,
    after: &EditableMesh,
    faces: &[ComponentId],
    image_size: [u32; 2],
) -> Vec<(ComponentId, [f64; 2])> {
    let Ok(size) = pixels(image_size) else {
        return Vec::new();
    };
    let wanted: HashSet<ComponentId> = faces.iter().copied().collect();
    (before.data().faces.iter())
        .zip(face_triangles(before))
        .filter(|(face, _)| wanted.contains(&face.id))
        .filter_map(|(old, triangles)| {
            let new = after.face(old.id)?;
            let sides = |[a, b, c]: [DVec2; 3]| DMat2::from_cols(b - a, c - a);
            triangles
                .iter()
                .filter_map(|triangle| {
                    let was = sides(triangle.corners.map(|at| pixel(&old.corners[at], size)));
                    let is = sides(triangle.corners.map(|at| pixel(&new.corners[at], size)));
                    let longest = [was.x_axis, was.y_axis, was.y_axis - was.x_axis]
                        .map(DVec2::length)
                        .into_iter()
                        .fold(0., f64::max);
                    (was.determinant().abs() > THIN * longest).then(|| scales(is * was.inverse()))
                })
                .reduce(|[least, most], [low, high]| [least.min(low), most.max(high)])
                .map(|scale| (old.id, scale))
        })
        .collect()
}

/// The least and the most a linear map scales a direction by: its singular values.
fn scales(map: DMat2) -> [f64; 2] {
    let [[a, c], [b, d]] = map.to_cols_array_2d();
    let turned = ((a + d) * 0.5).hypot((c - b) * 0.5);
    let mirrored = ((a - d) * 0.5).hypot((c + b) * 0.5);
    [(turned - mirrored).abs(), turned + mirrored]
}
