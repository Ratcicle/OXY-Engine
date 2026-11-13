//! Painting that goes along when faces move on the image.
use super::{
    PaintImage, PixelMask,
    mask::{face_mask, face_runs},
};
use crate::geometry::{ComponentId, EditableMesh, Triangle};
use glam::DVec2;
use std::collections::{HashMap, HashSet};

/// How far outside a triangle, as a share of it, the centre of a pixel may be and still count
/// as inside: the rounding of a centre that lies on a side.
const ON_A_SIDE: f64 = 1e-9;

/// The area of a pixel, in pixels, under which a triangle covers none of it.
const NO_PART: f64 = 1e-9;

/// Twice the area on the image, in square pixels, under which a triangle is a line or a point:
/// no point of it can be told from another.
const NO_AREA: f64 = 1e-12;

/// A triangle of a moved face on the image, in pixels: where it is now and where it was.
struct Moved {
    to: [DVec2; 3],
    from: [DVec2; 3],
    /// Twice the area of `to`, signed.
    turn: f64,
}
impl Moved {
    /// How much each corner weighs at `point` of the image now. Inside the triangle no weight
    /// is negative; outside, the least of them says how far.
    fn weights(&self, point: DVec2) -> [f64; 3] {
        let [a, b, c] = self.to;
        let u = (point - a).perp_dot(c - a) / self.turn;
        let v = (b - a).perp_dot(point - a) / self.turn;
        [1. - u - v, u, v]
    }
    /// Where `point` of the image now was before the move, and how far inside the triangle it
    /// is: negative outside.
    fn source(&self, point: DVec2) -> (f64, DVec2) {
        let weights = self.weights(point);
        (
            weights.iter().copied().fold(f64::INFINITY, f64::min),
            self.from[0] * weights[0] + self.from[1] * weights[1] + self.from[2] * weights[2],
        )
    }
}

/// The part of `triangle` inside the pixel whose top-left corner is `corner`: its area and its
/// centre. None when the triangle covers nothing of the pixel.
fn part_in_pixel(triangle: [DVec2; 3], corner: DVec2) -> Option<(f64, DVec2)> {
    // Measured from the corner of the pixel, which is then the square from 0 to 1.
    let mut part: Vec<DVec2> = triangle.iter().map(|point| *point - corner).collect();
    for (axis, bound) in [(0, 0.), (0, 1.), (1, 0.), (1, 1.)] {
        let inside = |point: DVec2| {
            if bound == 0. {
                point[axis] >= 0.
            } else {
                point[axis] <= 1.
            }
        };
        let mut cut = Vec::with_capacity(part.len() + 1);
        for (index, a) in part.iter().enumerate() {
            let b = part[(index + 1) % part.len()];
            let crossing = || *a + (b - *a) * ((bound - a[axis]) / (b[axis] - a[axis]));
            match (inside(*a), inside(b)) {
                (true, true) => cut.push(b),
                (true, false) => cut.push(crossing()),
                (false, true) => cut.extend([crossing(), b]),
                (false, false) => {}
            }
        }
        if cut.len() < 3 {
            return None;
        }
        part = cut;
    }
    let (mut twice, mut centre) = (0., DVec2::ZERO);
    for (index, a) in part.iter().enumerate() {
        let b = part[(index + 1) % part.len()];
        let turn = a.perp_dot(b);
        twice += turn;
        centre += (*a + b) * turn;
    }
    (twice.abs() * 0.5 > NO_PART).then(|| (twice.abs() * 0.5, corner + centre / (3. * twice)))
}

/// The triangles of each face of `mesh`.
fn triangles(mesh: &EditableMesh) -> HashMap<ComponentId, &[Triangle]> {
    // `prepare` lists the triangles face after face.
    mesh.prepared()
        .triangles
        .chunk_by(|a, b| a.face == b.face)
        .map(|face| (face[0].face, face))
        .collect()
}

/// The picture after `faces` moved on the image, from where `before` has them to where `after`
/// has them: the two versions of one piece around an edit of its UVs.
///
/// - Each pixel a moved face shows now ([`face_mask`]) takes the colour of the pixel that the
///   same point of the face showed before, with no blending. The point is the centre of the
///   pixel, taken back through the triangle of the face it is in. A pixel at the rim of the
///   face, whose centre is outside it, takes instead the centre of the part of it that the
///   face covers (of the triangle that covers most): it gets the face's own painting, not a
///   neighbour's. So a move by whole pixels, a quarter turn and a mirror on whole pixels carry
///   the painting over pixel for pixel, slanted sides included.
/// - A pixel the moved faces showed and no longer show becomes transparent, unless a face that
///   did not move shows it still.
/// - Every other pixel stays as it is: the painting of the faces that did not move is only
///   drawn over where a moved face now lies on it.
///
/// Where two moved faces land on one pixel, the one that holds its centre draws it; of two
/// such, the first in the order of the piece. Refused when a face is missing from one of the
/// versions or the piece changed shape between them.
pub fn move_pixels(
    image: &PaintImage,
    before: &EditableMesh,
    after: &EditableMesh,
    faces: &[ComponentId],
) -> Result<PaintImage, String> {
    image.validate()?;
    let size = [image.width, image.height];
    let scale = DVec2::new(f64::from(image.width), f64::from(image.height));
    let wanted: HashSet<ComponentId> = faces.iter().copied().collect();
    let (was, is) = (triangles(before), triangles(after));
    for face in &wanted {
        let (Some(old), Some(new)) = (before.face(*face), after.face(*face)) else {
            return Err(
                "Uma das faces escolhidas não existe nas duas versões da peça. Selecione as \
                 faces de novo."
                    .into(),
            );
        };
        let same_corners = old.corners.len() == new.corners.len()
            && old
                .corners
                .iter()
                .zip(&new.corners)
                .all(|(a, b)| a.vertex == b.vertex);
        // The same triangles: a point of the face is found by the same corners in both.
        let same_triangles = was[face].len() == is[face].len()
            && was[face]
                .iter()
                .zip(is[face])
                .all(|(a, b)| a.corners == b.corners);
        if !same_corners || !same_triangles {
            return Err(
                "A forma da peça mudou junto com os UVs: a pintura só acompanha uma mudança \
                 feita na imagem. Mova a pintura logo depois de cada edição dos UVs."
                    .into(),
            );
        }
    }
    let rest: Vec<ComponentId> = after
        .data()
        .faces
        .iter()
        .map(|face| face.id)
        .filter(|face| !wanted.contains(face))
        .collect();
    let kept = face_mask(after, &rest, size)?;
    let mut moved = image.clone();
    for (_, runs) in face_runs(before, size)?
        .into_iter()
        .filter(|(face, _)| wanted.contains(face))
    {
        for run in runs {
            for x in (run.first..=run.last).filter(|x| !kept.contains(*x, run.y)) {
                moved.set_pixel(x, run.y, [0; 4]);
            }
        }
    }
    let colour = |source: DVec2| {
        // Past the border the picture repeats its last row of pixels.
        image.pixel(
            source.x.floor().clamp(0., scale.x - 1.) as u32,
            source.y.floor().clamp(0., scale.y - 1.) as u32,
        )
    };
    let mut drawn = PixelMask::of(image);
    // The pixels at the rim of a face, for when no moved face holds their centre.
    let mut rim: Vec<([u32; 2], [u8; 4])> = Vec::new();
    for (face, runs) in face_runs(after, size)?
        .into_iter()
        .filter(|(face, _)| wanted.contains(face))
    {
        let (old, new) = (
            before.face(face).expect("Checked above"),
            after.face(face).expect("Checked above"),
        );
        let at = |uv: [f32; 2]| DVec2::new(f64::from(uv[0]), f64::from(uv[1])) * scale;
        let parts: Vec<Moved> = is[&face]
            .iter()
            .map(|triangle| {
                let to = triangle.corners.map(|corner| at(new.corners[corner].uv));
                Moved {
                    to,
                    from: triangle.corners.map(|corner| at(old.corners[corner].uv)),
                    turn: (to[1] - to[0]).perp_dot(to[2] - to[0]),
                }
            })
            // A triangle without area on the image has no point to take back.
            .filter(|part| part.turn.abs() > NO_AREA)
            .collect();
        for run in runs {
            for x in run.first..=run.last {
                let corner = DVec2::new(f64::from(x), f64::from(run.y));
                let centre = corner + 0.5;
                let Some((inside, source)) = parts
                    .iter()
                    .map(|part| part.source(centre))
                    .max_by(|a, b| a.0.total_cmp(&b.0))
                else {
                    continue;
                };
                if inside >= -ON_A_SIDE {
                    if drawn.insert(x, run.y) {
                        moved.set_pixel(x, run.y, colour(source));
                    }
                    continue;
                }
                let covered = parts
                    .iter()
                    .filter_map(|part| {
                        let (area, centre) = part_in_pixel(part.to, corner)?;
                        Some((area, part.source(centre).1))
                    })
                    .max_by(|a, b| a.0.total_cmp(&b.0));
                // A face too thin to cover any of the pixel goes by its nearest triangle.
                rim.push((
                    [x, run.y],
                    colour(covered.map_or(source, |(_, source)| source)),
                ));
            }
        }
    }
    for ([x, y], colour) in rim {
        if drawn.insert(x, y) {
            moved.set_pixel(x, y, colour);
        }
    }
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_of_a_triangle_in_a_pixel_has_an_area_and_a_centre() {
        let triangle = [DVec2::new(0., 0.), DVec2::new(8., 0.), DVec2::new(0., 8.)];
        // A pixel wholly inside, one the slanted side cuts in half and one outside.
        let (area, centre) = part_in_pixel(triangle, DVec2::new(2., 3.)).unwrap();
        assert!((area - 1.).abs() < 1e-12);
        assert!(centre.abs_diff_eq(DVec2::new(2.5, 3.5), 1e-12));
        let (area, centre) = part_in_pixel(triangle, DVec2::new(4., 3.)).unwrap();
        assert!((area - 0.5).abs() < 1e-12);
        assert!(centre.abs_diff_eq(DVec2::new(4. + 1. / 3., 3. + 1. / 3.), 1e-12));
        assert_eq!(part_in_pixel(triangle, DVec2::new(6., 6.)), None);
        assert_eq!(part_in_pixel(triangle, DVec2::new(-1., 2.)), None);
        // Wound the other way, the same part.
        let other = [triangle[0], triangle[2], triangle[1]];
        let (area, centre) = part_in_pixel(other, DVec2::new(4., 3.)).unwrap();
        assert!((area - 0.5).abs() < 1e-12);
        assert!(centre.abs_diff_eq(DVec2::new(4. + 1. / 3., 3. + 1. / 3.), 1e-12));
    }
}
