//! Boxes of whole pixels, and the convention every painting argument that names pixels follows.
//!
//! # The corner convention
//!
//! The agents' `paint` steps (`line`, `fill`, `pixels`, `rect`, `ellipse`, `gradient`, `copy`,
//! the `source` of a `stroke`, and the command's `within` box), and the editor tools drawn after
//! them, name pixels the same way:
//!
//! - **A pixel is two whole numbers** `[x, y]`: its column and its row, from 0 at the top-left
//!   corner of the image, y down. A fraction is refused with a message that names the field
//!   (`4`, never `4.0` nor `4.5`); the fields are listed in `studio::paint::WHOLE_PIXELS`. Only a
//!   stroke's points (and the UV editor's pixels) take fractions, which fall between pixels.
//! - **A box is two corner pixels, both included**, in any order, put in order before use
//!   ([`PixelBox::new`]): `{min: [x, y], max: [x, y]}` for `within` and the `from` of a `copy`,
//!   and `from` and `to` for a `rect` and an `ellipse` (the two corners of the drag). On a
//!   16 × 16 image:
//!   - `{min: [3, 3], max: [3, 3]}` is the one pixel 3, 3 (a box is never empty);
//!   - `{min: [0, 0], max: [15, 15]}` is the whole image, 16 pixels on a side;
//!   - `{min: [5, 2], max: [1, 7]}` is the box from column 1 to 5 and row 2 to 7, 5 × 6 pixels;
//!   - `{min: [0, 4], max: [15, 4]}` is the whole row 4.
//! - **Instead of corners, the pixel box of a face**: `{face: N}` (`face: N` in a `rect` or an
//!   `ellipse`), with `entity`, is the smallest box holding every pixel face N shows on the image
//!   ([`PixelBox::of_face`], the rule at the top of `mask.rs`, whatever the filter of the
//!   material). A `rect` over it covers the face, and an `ellipse` is inscribed in it.
//! - **A pixel a piece goes to is its top-left corner**: the `to` of a `copy` is where the
//!   top-left pixel of the piece lands, after its flip and turns; the `at` of a `stroke`'s
//!   `source` is the pixel the stroke's first point copies.
//! - **A gradient runs from the centre of one pixel to the centre of another**, both given as
//!   pixels `[x, y]`, or, without them, across the box of the pixels it paints in a `direction`;
//!   so a gradient from `[0, 0]` to `[15, 0]` lays the first colour whole on column 0 and the
//!   second whole on column 15.
//! - **A corner outside the image is refused** by the steps, with the field (a piece pasted past
//!   the edge too); inside the core, a box is cut to the image ([`PixelBox::cut`]).
use super::{PaintImage, PixelMask, mask::face_mask};
use crate::geometry::{ComponentId, EditableMesh};

/// A box of whole pixels: from the column `min[0]` to `max[0]` and the row `min[1]` to `max[1]`,
/// both included (see the convention at the top). Never empty: `min` is at most `max`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PixelBox {
    min: [u32; 2],
    max: [u32; 2],
}
impl PixelBox {
    /// The box with the corner pixels `a` and `b`, in any order.
    pub fn new(a: [u32; 2], b: [u32; 2]) -> Self {
        Self {
            min: [a[0].min(b[0]), a[1].min(b[1])],
            max: [a[0].max(b[0]), a[1].max(b[1])],
        }
    }
    /// The whole of an image of `size`.
    pub fn image(size: [u32; 2]) -> Self {
        Self::new([0, 0], [size[0].max(1) - 1, size[1].max(1) - 1])
    }
    /// The pixel box of the face `face` of `mesh` on an image of `size`: the smallest box
    /// holding every pixel the face shows (the pixels of [`face_mask`]).
    pub fn of_face(mesh: &EditableMesh, face: ComponentId, size: [u32; 2]) -> Result<Self, String> {
        if mesh.face(face).is_none() {
            return Err(format!("A face {face} não existe nesta peça."));
        }
        let [left, top, right, bottom] = face_mask(mesh, &[face], size)?
            .bounds()
            .ok_or_else(|| format!("A face {face} não mostra nenhum pixel da textura."))?;
        Ok(Self::new([left, top], [right, bottom]))
    }
    /// The top-left pixel.
    pub fn min(&self) -> [u32; 2] {
        self.min
    }
    /// The bottom-right pixel.
    pub fn max(&self) -> [u32; 2] {
        self.max
    }
    /// How many pixels across.
    pub fn width(&self) -> u32 {
        (self.max[0] - self.min[0]).saturating_add(1)
    }
    /// How many pixels down.
    pub fn height(&self) -> u32 {
        (self.max[1] - self.min[1]).saturating_add(1)
    }
    /// How many pixels it holds.
    pub fn area(&self) -> u64 {
        u64::from(self.width()) * u64::from(self.height())
    }
    pub fn contains(&self, x: u32, y: u32) -> bool {
        (self.min[0]..=self.max[0]).contains(&x) && (self.min[1]..=self.max[1]).contains(&y)
    }
    /// Whether every pixel of the box is on an image of `size`.
    pub fn inside(&self, size: [u32; 2]) -> bool {
        self.max[0] < size[0] && self.max[1] < size[1]
    }
    /// The part of the box on an image of `size`; none when no pixel of it is there.
    pub fn cut(&self, size: [u32; 2]) -> Option<Self> {
        (self.min[0] < size[0] && self.min[1] < size[1]).then(|| Self {
            min: self.min,
            max: [self.max[0].min(size[0] - 1), self.max[1].min(size[1] - 1)],
        })
    }
    /// The pixels both boxes hold; none when they do not meet.
    pub fn meet(&self, other: &Self) -> Option<Self> {
        let min = [self.min[0].max(other.min[0]), self.min[1].max(other.min[1])];
        let max = [self.max[0].min(other.max[0]), self.max[1].min(other.max[1])];
        (min[0] <= max[0] && min[1] <= max[1]).then_some(Self { min, max })
    }
    /// The smallest box holding both.
    pub fn join(&self, other: &Self) -> Self {
        Self {
            min: [self.min[0].min(other.min[0]), self.min[1].min(other.min[1])],
            max: [self.max[0].max(other.max[0]), self.max[1].max(other.max[1])],
        }
    }
    /// The box `by` pixels smaller on every side; none when nothing is left.
    pub fn shrink(&self, by: u32) -> Option<Self> {
        let min = [
            self.min[0].saturating_add(by),
            self.min[1].saturating_add(by),
        ];
        let max = [self.max[0].checked_sub(by)?, self.max[1].checked_sub(by)?];
        (min[0] <= max[0] && min[1] <= max[1]).then_some(Self { min, max })
    }
    /// The box's pixels on an image of `size`, as a mask: the `within` of a paint, crossed with
    /// any other clip by [`PixelMask::intersect`].
    pub fn mask(&self, size: [u32; 2]) -> Result<PixelMask, String> {
        let mut mask = PixelMask::new(size)?;
        if let Some(cut) = self.cut(size) {
            for y in cut.min[1]..=cut.max[1] {
                mask.insert_row(y, cut.min[0], cut.max[0]);
            }
        }
        Ok(mask)
    }
}

impl PaintImage {
    /// The size as a pair.
    pub fn size(&self) -> [u32; 2] {
        [self.width, self.height]
    }
    /// Whether some pixel of `area` is not wholly transparent.
    pub fn shows_any(&self, area: PixelBox) -> bool {
        area.cut(self.size()).is_some_and(|area| {
            (area.min[1]..=area.max[1])
                .any(|y| (area.min[0]..=area.max[0]).any(|x| self.pixel(x, y)[3] > 0))
        })
    }
    /// Whether the two have the same size and the same pixels, whatever colour is under the
    /// wholly transparent ones.
    pub fn looks_like(&self, other: &Self) -> bool {
        let mut pairs = self
            .pixels
            .chunks_exact(4)
            .zip(other.pixels.chunks_exact(4));
        let alike = |(a, b): (&[u8], &[u8])| a == b || a[3] == 0 && b[3] == 0;
        self == other || self.size() == other.size() && pairs.all(alike)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::Primitive,
        geometry::primitives::{self, Parameters},
    };

    #[test]
    fn two_images_look_alike_whatever_is_under_their_transparent_pixels() {
        let clear = PaintImage::new(2, 1, [0; 4]).unwrap();
        let mut white = clear.clone();
        white.set_pixel(1, 0, [255, 255, 255, 0]);
        assert!(clear != white && clear.looks_like(&white));
        white.set_pixel(0, 0, [0, 0, 0, 1]);
        assert!(!clear.looks_like(&white) && !white.looks_like(&clear));
        assert!(white.looks_like(&white));
        assert!(!clear.looks_like(&PaintImage::new(1, 2, [0; 4]).unwrap()));
    }

    #[test]
    fn a_box_takes_its_corners_in_any_order_and_both_are_included() {
        let one = PixelBox::new([3, 3], [3, 3]);
        assert_eq!((one.width(), one.height(), one.area()), (1, 1, 1));
        let whole = PixelBox::new([0, 0], [15, 15]);
        assert_eq!(whole, PixelBox::image([16, 16]));
        assert_eq!(whole.area(), 256);
        let swapped = PixelBox::new([5, 2], [1, 7]);
        assert_eq!((swapped.min(), swapped.max()), ([1, 2], [5, 7]));
        assert_eq!((swapped.width(), swapped.height()), (5, 6));
        assert!(swapped.contains(1, 7) && swapped.contains(5, 2) && !swapped.contains(0, 2));
        let row = PixelBox::new([15, 4], [0, 4]);
        assert_eq!(row.mask([16, 16]).unwrap().count(), 16);
    }

    #[test]
    fn a_box_is_cut_met_joined_and_shrunk_by_whole_pixels() {
        let size = [16, 8];
        let wide = PixelBox::new([10, 2], [30, 20]);
        assert!(!wide.inside(size));
        assert_eq!(wide.cut(size), Some(PixelBox::new([10, 2], [15, 7])));
        assert_eq!(PixelBox::new([16, 0], [20, 3]).cut(size), None);
        let a = PixelBox::new([0, 0], [4, 4]);
        let b = PixelBox::new([3, 2], [9, 9]);
        assert_eq!(a.meet(&b), Some(PixelBox::new([3, 2], [4, 4])));
        assert_eq!(a.meet(&PixelBox::new([5, 5], [6, 6])), None);
        assert_eq!(a.join(&b), PixelBox::new([0, 0], [9, 9]));
        assert_eq!(a.shrink(2), Some(PixelBox::new([2, 2], [2, 2])));
        assert_eq!(a.shrink(3), None);
        // The mask of a box partly off the image holds the part on it.
        let mask = wide.mask(size).unwrap();
        assert_eq!(mask.count(), 6 * 6);
        assert_eq!(mask.bounds(), Some([10, 2, 15, 7]));
    }

    #[test]
    fn the_box_of_a_face_holds_every_pixel_it_shows_and_no_more() {
        let mesh = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
        let size = [64, 64];
        for face in mesh.data().faces.iter().map(|face| face.id) {
            let shown = face_mask(&mesh, &[face], size).unwrap();
            let area = PixelBox::of_face(&mesh, face, size).unwrap();
            assert!(shown.pixels().all(|[x, y]| area.contains(x, y)));
            let [left, top, right, bottom] = shown.bounds().unwrap();
            assert_eq!((area.min(), area.max()), ([left, top], [right, bottom]));
        }
        let refused = PixelBox::of_face(&mesh, 9999, size).unwrap_err();
        assert_eq!(refused, "A face 9999 não existe nesta peça.");
    }
}
