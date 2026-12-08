//! A piece of an image: the pixels taken from a box (see the convention in `pixel_box.rs`),
//! with the shape of the ones that belong to it, which can be flipped, turned a quarter at a
//! time and pasted elsewhere, over what is there or in its place.
//!
//! The piece holds its own copy of its pixels, taken before anything is written. So a copy whose
//! destination overlaps its source, and a cut pasted over the hole it left, read the image as it
//! was. The agents' `copy` step is take, then maybe clear the origin, then paste; the floating
//! piece of the Selecionar área tool (moved over several gestures and only laid down at the end)
//! and the preview of a paste are the same piece, shown over the image without writing it.
use super::{OTHER_CLIP, PaintImage, PixelMask, over, pixel_box::PixelBox};

/// How a piece goes onto the image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PasteMode {
    /// Laid over what is there, by its own alpha: a transparent pixel of the piece leaves the
    /// pixel below as it is.
    #[default]
    Over,
    /// In place of what is there, alpha too: a transparent pixel of the piece makes the pixel
    /// below transparent.
    Replace,
    /// [`Self::Over`], for a piece lifted off this image and laid down again: where it falls on
    /// the hole it left there is nothing below, and its pixels go back byte for byte, with the
    /// colour a transparent one hides.
    Moved,
}

/// Which way a piece is mirrored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flip {
    /// Left to right.
    Horizontal,
    /// Top to bottom.
    Vertical,
}

/// Pixels taken from an image, and where they came from.
#[derive(Clone, Debug, PartialEq)]
pub struct PixelPiece {
    width: u32,
    height: u32,
    /// Row after row, RGBA; a pixel outside the shape is transparent.
    pixels: Vec<u8>,
    /// The pixels that belong to the piece, in its own box (0, 0 at its top-left).
    shape: PixelMask,
    /// Where it was taken, on an image of `source_size`: the box and the pixels in it, as they
    /// were before any flip or turn (the hole a cut leaves).
    origin: PixelBox,
    origin_shape: PixelMask,
    source_size: [u32; 2],
}

impl PixelPiece {
    /// The pixels of `image` in `area`, the part of it on the image, and only those of `mask`
    /// when there is one (a selection of another shape than its box).
    pub fn take(
        image: &PaintImage,
        area: PixelBox,
        mask: Option<&PixelMask>,
    ) -> Result<Self, String> {
        if mask.is_some_and(|mask| !mask.fits(image)) {
            return Err(OTHER_CLIP.into());
        }
        let area = area
            .cut(image.size())
            .ok_or_else(|| "A caixa a copiar fica fora da imagem.".to_string())?;
        let [left, top] = area.min();
        let (width, height) = (area.width(), area.height());
        let mut pixels = vec![0; width as usize * height as usize * 4];
        let mut shape = PixelMask::new([width, height])?;
        for y in 0..height {
            for x in 0..width {
                let (ix, iy) = (left + x, top + y);
                if mask.is_none_or(|mask| mask.contains(ix, iy)) {
                    shape.insert(x, y);
                    let i = (y as usize * width as usize + x as usize) * 4;
                    pixels[i..i + 4].copy_from_slice(&image.pixel(ix, iy));
                }
            }
        }
        Ok(Self {
            width,
            height,
            pixels,
            origin_shape: shape.clone(),
            shape,
            origin: area,
            source_size: image.size(),
        })
    }
    /// Its size now, `[width, height]`: a quarter turn swaps the two.
    pub fn size(&self) -> [u32; 2] {
        [self.width, self.height]
    }
    /// The box it was taken from.
    pub fn origin(&self) -> PixelBox {
        self.origin
    }
    /// Its pixel at `x`, `y` of its own box, if that pixel belongs to it.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        self.shape.contains(x, y).then(|| {
            let i = (y as usize * self.width as usize + x as usize) * 4;
            [
                self.pixels[i],
                self.pixels[i + 1],
                self.pixels[i + 2],
                self.pixels[i + 3],
            ]
        })
    }
    /// How many pixels belong to it.
    pub fn count(&self) -> usize {
        self.shape.count()
    }
    /// The piece rebuilt at `size`, each new pixel taken from the old one `from` names.
    fn remapped(&self, size: [u32; 2], from: impl Fn(u32, u32) -> (u32, u32)) -> Self {
        let [width, height] = size;
        let mut pixels = vec![0; self.pixels.len()];
        let mut shape = PixelMask::new(size).expect("a piece has the size of a part of an image");
        for y in 0..height {
            for x in 0..width {
                let (ox, oy) = from(x, y);
                if let Some(pixel) = self.pixel(ox, oy) {
                    shape.insert(x, y);
                    let i = (y as usize * width as usize + x as usize) * 4;
                    pixels[i..i + 4].copy_from_slice(&pixel);
                }
            }
        }
        Self {
            width,
            height,
            pixels,
            shape,
            ..self.clone()
        }
    }
    /// Mirrors it left to right or top to bottom.
    pub fn flip(&mut self, flip: Flip) {
        let [w, h] = self.size();
        *self = match flip {
            Flip::Horizontal => self.remapped([w, h], |x, y| (w - 1 - x, y)),
            Flip::Vertical => self.remapped([w, h], |x, y| (x, h - 1 - y)),
        };
    }
    /// Turns it `quarters` quarter turns clockwise, as the image is seen (y down): its top-left
    /// pixel goes to the top-right. A box that is not square swaps its width and height.
    pub fn turn(&mut self, quarters: u32) {
        for _ in 0..quarters % 4 {
            let [w, h] = self.size();
            // The new pixel x, y comes from the old column y, row h - 1 - x.
            *self = self.remapped([h, w], |x, y| (y, h - 1 - x));
        }
    }
    /// The box it covers with its top-left pixel at `at`, the part of it on an image of `size`;
    /// none when no pixel of it is there.
    pub fn placed(&self, at: [i64; 2], size: [u32; 2]) -> Option<PixelBox> {
        let first = |at: i64| at.max(0);
        let last =
            |at: i64, side: u32, room: u32| (at + i64::from(side) - 1).min(i64::from(room) - 1);
        let (x0, y0) = (first(at[0]), first(at[1]));
        let (x1, y1) = (
            last(at[0], self.width, size[0]),
            last(at[1], self.height, size[1]),
        );
        (x0 <= x1 && y0 <= y1)
            .then(|| PixelBox::new([x0 as u32, y0 as u32], [x1 as u32, y1 as u32]))
    }
    /// Makes transparent, on the image it was taken from, the pixels it was taken from (a cut's
    /// hole), only those of `clip` when there is one. Flips and turns do not move the hole.
    pub fn clear_origin(
        &self,
        image: &mut PaintImage,
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        if image.size() != self.source_size {
            return Err(
                "O pedaço foi tirado de uma imagem de outro tamanho; tire-o de novo nesta imagem."
                    .into(),
            );
        }
        if clip.is_some_and(|clip| !clip.fits(image)) {
            return Err(OTHER_CLIP.into());
        }
        let [left, top] = self.origin.min();
        let mut changed = false;
        for [x, y] in self.origin_shape.pixels() {
            let (ix, iy) = (left + x, top + y);
            if clip.is_none_or(|clip| clip.contains(ix, iy)) {
                changed |= image.set_pixel(ix, iy, [0; 4]);
            }
        }
        Ok(changed)
    }
    /// Whether the pixel `x`, `y` of the image it was taken from is one of the hole.
    fn left_hole(&self, x: u32, y: u32) -> bool {
        let [left, top] = self.origin.min();
        self.origin.contains(x, y) && self.origin_shape.contains(x - left, y - top)
    }
    /// Pastes it with its top-left pixel at `at`, in `mode`, only on the pixels of `clip` when
    /// there is one. The part of it past the edges of the image is left out.
    pub fn paste(
        &self,
        image: &mut PaintImage,
        at: [i64; 2],
        mode: PasteMode,
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        if clip.is_some_and(|clip| !clip.fits(image)) {
            return Err(OTHER_CLIP.into());
        }
        let Some(area) = self.placed(at, image.size()) else {
            return Ok(false);
        };
        let mut changed = false;
        let own_hole = mode == PasteMode::Moved && image.size() == self.source_size;
        for y in area.min()[1]..=area.max()[1] {
            for x in area.min()[0]..=area.max()[0] {
                if clip.is_some_and(|clip| !clip.contains(x, y)) {
                    continue;
                }
                let own = ((i64::from(x) - at[0]) as u32, (i64::from(y) - at[1]) as u32);
                let Some(pixel) = self.pixel(own.0, own.1) else {
                    continue;
                };
                let pixel = match mode {
                    PasteMode::Replace => pixel,
                    // What `over` answers for it, without the sums.
                    _ if pixel[3] == 255 => pixel,
                    _ if own_hole && self.left_hole(x, y) => pixel,
                    _ if pixel[3] == 0 => continue,
                    _ => over(pixel, f32::from(pixel[3]) / 255., image.pixel(x, y)),
                };
                changed |= image.set_pixel(x, y, pixel);
            }
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 6 × 4 image whose every pixel has its own colour: red is the column, green the row.
    fn numbered() -> PaintImage {
        let mut image = PaintImage::new(6, 4, [0; 4]).unwrap();
        for y in 0..4 {
            for x in 0..6 {
                image.set_pixel(x, y, [x as u8 * 10, y as u8 * 10, 99, 255]);
            }
        }
        image
    }
    fn cell(x: u32, y: u32) -> [u8; 4] {
        [x as u8 * 10, y as u8 * 10, 99, 255]
    }

    #[test]
    fn a_copy_over_its_own_box_reads_the_image_as_it_was() {
        let mut image = numbered();
        let piece = PixelPiece::take(&image, PixelBox::new([0, 0], [3, 1]), None).unwrap();
        assert_eq!((piece.size(), piece.count()), ([4, 2], 8));
        // One pixel right and one down: the destination overlaps the source.
        assert_eq!(
            piece.paste(&mut image, [1, 1], PasteMode::Replace, None),
            Ok(true)
        );
        for y in 0..4 {
            for x in 0..6 {
                let expected = if (1..=4).contains(&x) && (1..=2).contains(&y) {
                    cell(x - 1, y - 1)
                } else {
                    cell(x, y)
                };
                assert_eq!(image.pixel(x, y), expected, "{x}, {y}");
            }
        }
    }

    #[test]
    fn a_cut_pasted_over_its_own_hole_moves_the_pixels() {
        let mut image = numbered();
        let piece = PixelPiece::take(&image, PixelBox::new([1, 1], [3, 2]), None).unwrap();
        assert_eq!(piece.clear_origin(&mut image, None), Ok(true));
        assert_eq!(image.pixel(2, 2), [0; 4]);
        piece
            .paste(&mut image, [2, 1], PasteMode::Over, None)
            .unwrap();
        for y in 0..4 {
            for x in 0..6 {
                let expected = if (2..=4).contains(&x) && (1..=2).contains(&y) {
                    cell(x - 1, y)
                } else if x == 1 && (1..=2).contains(&y) {
                    [0; 4]
                } else {
                    cell(x, y)
                };
                assert_eq!(image.pixel(x, y), expected, "{x}, {y}");
            }
        }
    }

    #[test]
    fn a_moved_piece_goes_back_to_its_hole_byte_for_byte_and_over_the_rest() {
        let mut start = numbered();
        // Half transparent, and transparent with a colour hidden in it.
        start.set_pixel(1, 1, [200, 100, 50, 77]);
        start.set_pixel(2, 1, [9, 8, 7, 0]);
        start.set_pixel(4, 1, [1, 2, 3, 200]);
        let piece = PixelPiece::take(&start, PixelBox::new([1, 1], [2, 1]), None).unwrap();
        let moved = |at| {
            let mut image = start.clone();
            piece.clear_origin(&mut image, None).unwrap();
            piece.paste(&mut image, at, PasteMode::Moved, None).unwrap();
            image
        };
        assert_eq!(moved([1, 1]), start);
        // One to the right: on the hole as it is, past it over what is there.
        let right = moved([2, 1]);
        assert_eq!(right.pixel(1, 1), [0; 4]);
        assert_eq!(right.pixel(2, 1), [200, 100, 50, 77]);
        assert_eq!(right.pixel(3, 1), cell(3, 1));
        let far = moved([4, 1]);
        let laid = over([200, 100, 50, 77], 77. / 255., [1, 2, 3, 200]);
        assert_eq!((far.pixel(4, 1), far.pixel(2, 1)), (laid, [0; 4]));
        // On another image there is no hole of its own.
        let mut other = PaintImage::new(5, 5, [4, 4, 4, 0]).unwrap();
        piece
            .paste(&mut other, [1, 1], PasteMode::Moved, None)
            .unwrap();
        assert_eq!(other.pixel(2, 1), [4, 4, 4, 0]);
    }

    #[test]
    fn an_opaque_pixel_over_anything_is_itself() {
        for below in [[0; 4], [9, 8, 7, 0], [250, 3, 90, 41], [1, 2, 3, 255]] {
            for colour in [[0, 0, 0, 255], [13, 200, 77, 255], [255; 4]] {
                assert_eq!(over(colour, 1., below), colour);
            }
        }
    }

    #[test]
    fn a_paste_partly_past_the_image_keeps_the_part_on_it() {
        let mut image = numbered();
        let piece = PixelPiece::take(&image, PixelBox::new([0, 0], [2, 2]), None).unwrap();
        assert_eq!(
            piece.placed([4, 2], [6, 4]),
            Some(PixelBox::new([4, 2], [5, 3]))
        );
        piece
            .paste(&mut image, [4, 2], PasteMode::Replace, None)
            .unwrap();
        assert_eq!(image.pixel(4, 2), cell(0, 0));
        assert_eq!(image.pixel(5, 3), cell(1, 1));
        assert_eq!(image.pixel(3, 3), cell(3, 3));
        // Past the top-left, as a floating piece dragged off the edge.
        let mut left = numbered();
        piece
            .paste(&mut left, [-2, -1], PasteMode::Replace, None)
            .unwrap();
        assert_eq!(left.pixel(0, 0), cell(2, 1));
        assert_eq!(left.pixel(0, 1), cell(2, 2));
        assert_eq!(left.pixel(1, 0), cell(1, 0));
        // Wholly off the image: nothing.
        let mut away = numbered();
        assert_eq!(piece.placed([6, 0], [6, 4]), None);
        assert_eq!(
            piece.paste(&mut away, [6, 0], PasteMode::Replace, None),
            Ok(false)
        );
        assert_eq!(
            piece.paste(&mut away, [-3, 0], PasteMode::Replace, None),
            Ok(false)
        );
        assert_eq!(away, numbered());
        // A box partly off the image takes the part on it; one wholly off is refused.
        let cut = PixelPiece::take(&image, PixelBox::new([4, 2], [9, 9]), None).unwrap();
        assert_eq!(cut.size(), [2, 2]);
        assert_eq!(
            PixelPiece::take(&image, PixelBox::new([6, 0], [7, 1]), None).unwrap_err(),
            "A caixa a copiar fica fora da imagem."
        );
    }

    #[test]
    fn a_quarter_turn_of_a_box_that_is_not_square_swaps_its_sides() {
        let image = numbered();
        // Columns 0 to 2, rows 0 to 1: 3 wide, 2 tall.
        let mut piece = PixelPiece::take(&image, PixelBox::new([0, 0], [2, 1]), None).unwrap();
        piece.turn(1);
        assert_eq!(piece.size(), [2, 3]);
        // The top-left goes to the top-right; the bottom-left to the top-left.
        assert_eq!(piece.pixel(1, 0), Some(cell(0, 0)));
        assert_eq!(piece.pixel(0, 0), Some(cell(0, 1)));
        assert_eq!(piece.pixel(1, 2), Some(cell(2, 0)));
        assert_eq!(piece.pixel(0, 2), Some(cell(2, 1)));
        let mut pasted = PaintImage::new(4, 4, [0; 4]).unwrap();
        piece
            .paste(&mut pasted, [1, 1], PasteMode::Replace, None)
            .unwrap();
        let rows: Vec<Vec<[u8; 4]>> = (0..4)
            .map(|y| (0..4).map(|x| pasted.pixel(x, y)).collect())
            .collect();
        let o = [0; 4];
        assert_eq!(rows[0], [o, o, o, o]);
        assert_eq!(rows[1], [o, cell(0, 1), cell(0, 0), o]);
        assert_eq!(rows[2], [o, cell(1, 1), cell(1, 0), o]);
        assert_eq!(rows[3], [o, cell(2, 1), cell(2, 0), o]);
        // Four quarters are the piece again; two are both flips.
        let start = PixelPiece::take(&image, PixelBox::new([0, 0], [2, 1]), None).unwrap();
        let mut whole = start.clone();
        whole.turn(4);
        assert_eq!(whole, start);
        let mut half = start.clone();
        half.turn(2);
        let mut flipped = start.clone();
        flipped.flip(Flip::Horizontal);
        flipped.flip(Flip::Vertical);
        assert_eq!(half, flipped);
        let mut three = start.clone();
        three.turn(3);
        piece.turn(2);
        assert_eq!(three, piece);
    }

    #[test]
    fn flips_mirror_the_pixels_and_the_shape_but_not_the_hole() {
        let mut image = numbered();
        let mut mask = PixelMask::new([6, 4]).unwrap();
        mask.insert(0, 0);
        mask.insert(1, 1);
        let mut piece =
            PixelPiece::take(&image, PixelBox::new([0, 0], [2, 1]), Some(&mask)).unwrap();
        assert_eq!(piece.count(), 2);
        assert_eq!(piece.pixel(2, 0), None);
        piece.flip(Flip::Horizontal);
        assert_eq!(piece.pixel(2, 0), Some(cell(0, 0)));
        assert_eq!(piece.pixel(1, 1), Some(cell(1, 1)));
        assert_eq!(piece.pixel(0, 0), None);
        piece.flip(Flip::Vertical);
        assert_eq!(piece.pixel(2, 1), Some(cell(0, 0)));
        assert_eq!(piece.pixel(1, 0), Some(cell(1, 1)));
        // The hole is where the two pixels were taken, whatever the flips.
        piece.clear_origin(&mut image, None).unwrap();
        assert_eq!(image.pixel(0, 0), [0; 4]);
        assert_eq!(image.pixel(1, 1), [0; 4]);
        assert_eq!(image.pixel(1, 0), cell(1, 0));
        assert_eq!(image.pixel(2, 1), cell(2, 1));
        // Only the pixels of the shape are pasted, the rest of the box is left as it is.
        let mut target = numbered();
        piece
            .paste(&mut target, [3, 2], PasteMode::Replace, None)
            .unwrap();
        assert_eq!(target.pixel(5, 3), cell(0, 0));
        assert_eq!(target.pixel(4, 2), cell(1, 1));
        assert_eq!(target.pixel(3, 2), cell(3, 2));
    }

    #[test]
    fn over_and_replace_differ_on_translucent_pixels_and_the_clip_holds_both() {
        let mut source = PaintImage::new(2, 1, [0; 4]).unwrap();
        source.set_pixel(0, 0, [255, 0, 0, 128]);
        let piece = PixelPiece::take(&source, PixelBox::image([2, 1]), None).unwrap();
        let base = [0, 0, 255, 255];
        let mut laid = PaintImage::new(2, 1, base).unwrap();
        piece
            .paste(&mut laid, [0, 0], PasteMode::Over, None)
            .unwrap();
        assert_eq!(laid.pixel(0, 0), over([255, 0, 0, 128], 128. / 255., base));
        assert_eq!(
            laid.pixel(1, 0),
            base,
            "a transparent pixel over leaves what is there"
        );
        let mut replaced = PaintImage::new(2, 1, base).unwrap();
        piece
            .paste(&mut replaced, [0, 0], PasteMode::Replace, None)
            .unwrap();
        assert_eq!(replaced.pixel(0, 0), [255, 0, 0, 128]);
        assert_eq!(replaced.pixel(1, 0), [0; 4]);
        // The clip holds the paste and the hole.
        let mut clip = PixelMask::new([2, 1]).unwrap();
        clip.insert(1, 0);
        let mut held = PaintImage::new(2, 1, base).unwrap();
        piece
            .paste(&mut held, [0, 0], PasteMode::Replace, Some(&clip))
            .unwrap();
        assert_eq!(held.pixel(0, 0), base);
        assert_eq!(held.pixel(1, 0), [0; 4]);
        let mut holed = source.clone();
        assert_eq!(piece.clear_origin(&mut holed, Some(&clip)), Ok(false));
        assert_eq!(holed, source);
        // A hole on an image of another size, and clips of another size, are refused.
        let mut other = PaintImage::new(3, 3, base).unwrap();
        assert!(piece.clear_origin(&mut other, None).is_err());
        let small = PixelMask::new([1, 1]).unwrap();
        assert_eq!(
            piece
                .paste(&mut laid, [0, 0], PasteMode::Over, Some(&small))
                .unwrap_err(),
            OTHER_CLIP
        );
        // From another image of another size, a piece pastes anywhere.
        assert_eq!(
            piece.paste(&mut other, [1, 2], PasteMode::Replace, None),
            Ok(true)
        );
        assert_eq!(other.pixel(1, 2), [255, 0, 0, 128]);
    }
}
