//! Moving, turning, scaling and mirroring a selection on the image.
use super::{UvSelection, bounds, pixel, pixels, replaced};
use crate::geometry::EditableMesh;
use glam::{DAffine2, DMat2, DVec2, Vec2};

/// How far past half a pixel, in pixels, the sides of a selection may differ and a quarter turn
/// still keeps its corner where it was: more than the rounding of UVs on the largest texture.
const QUARTER_TURN_SLACK: f64 = 1. / 64.;

/// Which sides of the selection change places in a mirror.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flip {
    /// Left and right.
    Horizontal,
    /// Top and bottom.
    Vertical,
}

/// Moves the corners of `selection` by `affine`, which is given in pixels of an image of
/// `image_size` (x across, y down, the origin at the top-left corner): the same turn on an
/// image twice as wide as tall is still a turn, not a shear. Refused when a corner would leave
/// the image, or when a face that has area on the image would be left with none; nothing else
/// of the piece changes.
pub fn transform(
    mesh: &EditableMesh,
    selection: &UvSelection,
    affine: DAffine2,
    image_size: [u32; 2],
) -> Result<EditableMesh, String> {
    let size = pixels(image_size)?;
    let places = selection.places(mesh)?;
    if !affine.is_finite() {
        return Err("A transformação tem um valor que não é um número.".into());
    }
    let moved: Vec<(usize, usize, DVec2)> = places
        .into_iter()
        .map(|(face, corner)| {
            let at = pixel(&mesh.data().faces[face].corners[corner], size);
            (face, corner, affine.transform_point2(at))
        })
        .collect();
    replaced(mesh, size, &moved)
}

/// The pivot of an edit in pixels: the one given, in UV, or the centre of the selection.
fn pivot_of(
    mesh: &EditableMesh,
    selection: &UvSelection,
    pivot: Option<Vec2>,
    size: DVec2,
) -> Result<DVec2, String> {
    selection.places(mesh)?;
    let pivot = match pivot {
        Some(pivot) => pivot,
        None => bounds(mesh, selection)
            .expect("A selection that serves the piece has bounds")
            .center(),
    };
    if !pivot.is_finite() {
        return Err("O centro da transformação não é uma posição da imagem.".into());
    }
    Ok(pivot.as_dvec2() * size)
}

/// `linear` applied around `pivot`, both in pixels.
fn around(pivot: DVec2, linear: DMat2) -> DAffine2 {
    DAffine2::from_mat2_translation(linear, pivot - linear * pivot)
}

/// Moves `selection` by `delta`, in UV. See [`transform`] for what is refused, and
/// [`clamp_translation`] to stop at the border instead.
pub fn translate(
    mesh: &EditableMesh,
    selection: &UvSelection,
    delta: Vec2,
    image_size: [u32; 2],
) -> Result<EditableMesh, String> {
    let size = pixels(image_size)?;
    transform(
        mesh,
        selection,
        DAffine2::from_translation(delta.as_dvec2() * size),
        image_size,
    )
}

/// Turns `selection` by `angle`, in radians and clockwise as seen on the image, around `pivot`
/// in UV, or around the centre of its bounds. The turn is made in pixels.
pub fn rotate(
    mesh: &EditableMesh,
    selection: &UvSelection,
    angle: f32,
    pivot: Option<Vec2>,
    image_size: [u32; 2],
) -> Result<EditableMesh, String> {
    let size = pixels(image_size)?;
    let pivot = pivot_of(mesh, selection, pivot, size)?;
    // With y down, the turn from x towards y is clockwise on the screen.
    let turn = around(pivot, DMat2::from_angle(f64::from(angle)));
    transform(mesh, selection, turn, image_size)
}

/// Stretches `selection` by `factors`, across and down, away from `pivot` in UV, or from the
/// centre of its bounds. A negative factor mirrors; a factor of zero flattens the faces, which
/// is refused.
pub fn scale(
    mesh: &EditableMesh,
    selection: &UvSelection,
    factors: Vec2,
    pivot: Option<Vec2>,
    image_size: [u32; 2],
) -> Result<EditableMesh, String> {
    let size = pixels(image_size)?;
    let pivot = pivot_of(mesh, selection, pivot, size)?;
    let stretch = around(pivot, DMat2::from_diagonal(factors.as_dvec2()));
    transform(mesh, selection, stretch, image_size)
}

/// Mirrors `selection` across the line through `pivot` in UV, or through the centre of its
/// bounds, which keeps the bounds where they are.
pub fn mirror(
    mesh: &EditableMesh,
    selection: &UvSelection,
    flip: Flip,
    pivot: Option<Vec2>,
    image_size: [u32; 2],
) -> Result<EditableMesh, String> {
    let factors = match flip {
        Flip::Horizontal => Vec2::new(-1., 1.),
        Flip::Vertical => Vec2::new(1., -1.),
    };
    scale(mesh, selection, factors, pivot, image_size)
}

/// Turns `selection` by `turns` quarters of a turn, clockwise as seen on the image for a
/// positive number, exactly: no sine or cosine is rounded. The turn is around the centre of its
/// bounds; an odd number of quarters then moves the result by about half a pixel at most, each
/// way, so the corner of the bounds moves by whole pixels: a selection drawn on whole pixels
/// stays on whole pixels, and four turns give back what there was.
pub fn rotate_quarter(
    mesh: &EditableMesh,
    selection: &UvSelection,
    turns: i32,
    image_size: [u32; 2],
) -> Result<EditableMesh, String> {
    let size = pixels(image_size)?;
    selection.places(mesh)?;
    let bounds = bounds(mesh, selection).expect("A selection that serves the piece has bounds");
    let (min, max) = (bounds.min.as_dvec2() * size, bounds.max.as_dvec2() * size);
    let center = (min + max) * 0.5;
    let quarters = turns.rem_euclid(4);
    let linear = match quarters {
        0 => DMat2::IDENTITY,
        1 => DMat2::from_cols(DVec2::Y, DVec2::NEG_X),
        2 => DMat2::from_cols(DVec2::NEG_X, DVec2::NEG_Y),
        _ => DMat2::from_cols(DVec2::NEG_Y, DVec2::X),
    };
    let mut turn = around(center, linear);
    if quarters % 2 == 1 {
        // Around the centre, the corner of the bounds moves by half the difference of the
        // sides: across one way, down the other. Half a pixel of it is given up, towards zero,
        // which is the same half on the way back.
        let half = (max.x - min.x - (max.y - min.y)) * 0.5;
        let whole = whole_step(half);
        turn.translation += DVec2::new(whole - half, half - whole);
    }
    transform(mesh, selection, turn, image_size)
}

/// How far the corner of the bounds of a selection moves, across, in a quarter turn around
/// their centre that keeps to whole pixels, when its sides differ by twice `half`: `half`
/// itself brought to a whole number, towards zero from a middle.
fn whole_step(half: f64) -> f64 {
    half.signum() * (half.abs() - 0.5 - QUARTER_TURN_SLACK).ceil().max(0.)
}

/// The part of `delta`, in UV, that `selection` can move without a corner leaving the image:
/// each axis is cut where the bounds of the selection reach the border, so a drag stops there
/// instead of being refused. A selection that is past a border comes back to it, and one wider
/// or taller than the image does not move along that axis. Nothing for a selection that does
/// not serve the piece.
pub fn clamp_translation(mesh: &EditableMesh, selection: &UvSelection, delta: Vec2) -> Vec2 {
    let Some(bounds) = bounds(mesh, selection) else {
        return Vec2::ZERO;
    };
    let axis = |delta: f32, min: f32, max: f32| {
        let (back, forth) = (-min, 1. - max);
        if !delta.is_finite() || back > forth {
            0.
        } else {
            delta.clamp(back, forth)
        }
    };
    Vec2::new(
        axis(delta.x, bounds.min.x, bounds.max.x),
        axis(delta.y, bounds.min.y, bounds.max.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quarter_turn_moves_the_corner_of_the_bounds_by_whole_pixels() {
        // Sides that differ by an even number of pixels turn around their very centre.
        assert_eq!(whole_step(0.), 0.);
        assert_eq!(whole_step(1.), 1.);
        assert_eq!(whole_step(-32.), -32.);
        // By an odd number, half a pixel is given up, the same half on the way back.
        assert_eq!(whole_step(0.5), 0.);
        assert_eq!(whole_step(-0.5), 0.);
        assert_eq!(whole_step(1.5), 1.);
        assert_eq!(whole_step(-1.5), -1.);
        // The rounding of UVs on a large texture does not tip a middle over.
        assert_eq!(whole_step(0.5 + 1e-3), 0.);
        assert_eq!(whole_step(-2.5 - 1e-3), -2.);
        assert_eq!(whole_step(2. - 1e-3), 2.);
        // Off the pixels, the nearest whole step.
        assert_eq!(whole_step(0.3), 0.);
        assert_eq!(whole_step(0.8), 1.);
        for half in [0., 0.5, 1., 1.5, 7.25, 31.9] {
            assert_eq!(whole_step(half), -whole_step(-half));
            assert!((whole_step(half) - half).abs() <= 0.5 + QUARTER_TURN_SLACK);
        }
    }

    #[test]
    fn a_change_around_a_pivot_leaves_the_pivot_where_it_is() {
        let pivot = DVec2::new(192., 96.);
        for linear in [
            DMat2::from_angle(0.7),
            DMat2::from_diagonal(DVec2::new(-1., 3.)),
            DMat2::from_cols(DVec2::Y, DVec2::NEG_X),
        ] {
            let change = around(pivot, linear);
            assert!(change.transform_point2(pivot).abs_diff_eq(pivot, 1e-9));
            let point = DVec2::new(200., 100.);
            let moved = change.transform_point2(point);
            assert!(moved.abs_diff_eq(pivot + linear * (point - pivot), 1e-9));
        }
        // With y down, a quarter turn takes what is to the right of the pivot to below it.
        let quarter = around(pivot, DMat2::from_cols(DVec2::Y, DVec2::NEG_X));
        assert_eq!(quarter.transform_point2(pivot + DVec2::X), pivot + DVec2::Y);
    }
}
