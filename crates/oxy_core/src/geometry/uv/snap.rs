//! Putting UVs on the corners of the pixels.
use super::{
    MIN_FACE_AREA, UvSelection, face_triangles, image_area, pixel, pixels, replaced,
    select::point_indices,
};
use crate::geometry::{ComponentId, EditableMesh};
use glam::{DVec2, Vec2};
use std::collections::{BTreeMap, HashSet};

/// A piece with a selection put on the corners of the pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapped {
    pub mesh: EditableMesh,
    /// The faces that stayed as they were, because on whole pixels they would have no area, in
    /// the order of the piece.
    pub skipped: Vec<ComponentId>,
}

/// `delta`, in UV, as the nearest whole number of pixels of an image of `image_size` each way:
/// a drag that moves pixel by pixel. An image without pixels leaves it as it is.
pub fn snap_delta(delta: Vec2, image_size: [u32; 2]) -> Vec2 {
    match pixels(image_size) {
        Ok(size) if delta.is_finite() => ((delta.as_dvec2() * size).round() / size).as_vec2(),
        _ => delta,
    }
}

/// Moves each point of `selection` to the nearest corner of a pixel of an image of
/// `image_size`; a point past the border goes to the border. Corners that sit on one point go
/// to the same corner of a pixel, so what is joined stays joined.
///
/// A face that has area on the image and would be left with none (one thinner than a pixel,
/// whose two sides round to the same line) is skipped, not flattened: its points stay where
/// they are, also for the neighbours that share them, and it is listed in
/// [`Snapped::skipped`]. Refused only when every face of the selection would be skipped.
pub fn snap_to_pixels(
    mesh: &EditableMesh,
    selection: &UvSelection,
    image_size: [u32; 2],
) -> Result<Snapped, String> {
    let size = pixels(image_size)?;
    let places = selection.places(mesh)?;
    let faces = &mesh.data().faces;
    let (point_of, points) = point_indices(mesh);
    // Each selected corner, the point it is in and the corner of a pixel its point goes to.
    let targets: Vec<(usize, usize, usize, DVec2)> = places
        .into_iter()
        .map(|(face, corner)| {
            let point = point_of[face][corner];
            let target = (points[point].uv.as_dvec2() * size)
                .round()
                .clamp(DVec2::ZERO, size);
            (face, corner, point, target)
        })
        .collect();
    let triangles = face_triangles(mesh);
    let now = |face: usize| -> Vec<DVec2> {
        faces[face]
            .corners
            .iter()
            .map(|corner| pixel(corner, size))
            .collect()
    };
    let mut touched: BTreeMap<usize, Vec<DVec2>> = BTreeMap::new();
    for (face, ..) in &targets {
        touched.entry(*face).or_insert_with(|| now(*face));
    }
    let had_area: HashSet<usize> = touched
        .iter()
        .filter(|(face, at)| image_area(triangles[**face], |corner| at[corner]) >= MIN_FACE_AREA)
        .map(|(face, _)| *face)
        .collect();
    // The points that stay: those of the faces that would be flattened. Holding a point back
    // changes its other faces too, so it is all checked again until nothing more is flattened.
    let mut held: HashSet<usize> = HashSet::new();
    let mut skipped: HashSet<usize> = HashSet::new();
    loop {
        for (face, at) in &mut touched {
            *at = now(*face);
        }
        for (face, corner, point, target) in &targets {
            if !held.contains(point) {
                touched.get_mut(face).expect("Listed above")[*corner] = *target;
            }
        }
        let flattened: Vec<usize> = touched
            .iter()
            .filter(|(face, at)| {
                had_area.contains(*face)
                    && image_area(triangles[**face], |corner| at[corner]) < MIN_FACE_AREA
            })
            .map(|(face, _)| *face)
            .collect();
        if flattened.is_empty() {
            break;
        }
        for (face, _, point, _) in &targets {
            if flattened.contains(face) {
                held.insert(*point);
            }
        }
        skipped.extend(flattened);
    }
    if skipped.len() == touched.len() {
        return Err(
            "As faces escolhidas são mais finas que um pixel: ajustadas aos pixels, ficariam \
             sem área na imagem. Aumente-as na imagem ou use uma textura maior."
                .into(),
        );
    }
    let moved: Vec<(usize, usize, DVec2)> = targets
        .iter()
        .filter(|(_, _, point, _)| !held.contains(point))
        .map(|(face, corner, _, target)| (*face, *corner, *target))
        .collect();
    Ok(Snapped {
        mesh: replaced(mesh, size, &moved)?,
        skipped: touched
            .keys()
            .filter(|face| skipped.contains(*face))
            .map(|face| faces[*face].id)
            .collect(),
    })
}
