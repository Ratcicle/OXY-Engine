//! The preview of a gesture redrawn every frame (a shape or a gradient dragged from one point to
//! another, a paste followed by the mouse): each frame puts back what the last one drew, from
//! the image as it was when the gesture began, and draws again.
//!
//! The image of the beginning is the texture cache's own (an `Arc` it shares, so holding it costs
//! no copy; the cache's first write in the gesture copies the image once anyway, and keeps the
//! old one as the gesture's seed). The preview holds it itself instead of reading the seed every
//! frame: a save that closes the history under the drag drops the seed, and the next frame would
//! take the preview for the beginning and draw it twice. Before such a save the editor calls
//! [`GesturePreview::hide`], so the step the save closes holds no preview (none, when nothing
//! else changed) and the release makes one step from the beginning.
//!
//! The contract, tested below: however many previews come in a row, the image is bit for bit
//! what the last one alone leaves; giving up leaves the image as it began, so closing the
//! history then makes no step, a save in the middle of the drag included. Each frame says the box
//! it may draw in (the shape's box, the
//! gradient's clip, a paste's destination and hole), and draws nothing outside it: only that box
//! is put back next time, so the cost follows the gesture and not the size of the texture.
//! Anything else that changes the texture under the gesture (an undo, an agent's batch) ends the
//! preview first, as the editor ends a stroke: putting back the old pixels would undo it there.
//! A texture of another size, or gone, is told instead of drawn on.
//!
//! The floating piece of the Selecionar área tool lasts several gestures (a history step closes
//! at every release of the button) and does not use this: it lives outside the document and is
//! laid down once.
use super::{PaintImage, pixel_box::PixelBox};
use crate::{document::Id, texture_cache::TextureCache};
use std::sync::Arc;

const GONE: &str = "A textura do gesto não está mais aberta; comece o gesto de novo.";
const RESIZED: &str = "A textura mudou de tamanho durante o gesto; comece o gesto de novo.";

/// A gesture's preview on one texture of a [`TextureCache`].
#[derive(Clone, Debug)]
pub struct GesturePreview {
    texture: Id,
    start: Arc<PaintImage>,
    /// The box the last frame drew in, on the image.
    shown: Option<PixelBox>,
}

impl GesturePreview {
    /// Begins the preview of a gesture on `texture`, which must be in `images` (loaded).
    pub fn begin(images: &TextureCache, texture: &str) -> Result<Self, String> {
        Ok(Self {
            texture: texture.into(),
            start: images.shared(texture).ok_or(GONE)?,
            shown: None,
        })
    }
    /// The texture it draws on.
    pub fn texture(&self) -> &str {
        &self.texture
    }
    /// The image as it was when the gesture began: what a paste or a clone of it reads.
    pub fn start(&self) -> &PaintImage {
        &self.start
    }
    /// The box the last frame drew in; none when it drew nothing.
    pub fn shown(&self) -> Option<PixelBox> {
        self.shown
    }
    /// One frame: puts back what the last frame drew, then lets `draw` draw this one, which
    /// changes no pixel outside `area` (none: this frame draws nothing). When `draw` fails, the
    /// frame is put back too, and the image is as the gesture began.
    pub fn show(
        &mut self,
        images: &mut TextureCache,
        area: Option<PixelBox>,
        draw: impl FnOnce(&mut PaintImage) -> Result<bool, String>,
    ) -> Result<bool, String> {
        let image = self.image(images)?;
        if let Some(last) = self.shown.take() {
            image.put_back(&self.start, last);
        }
        let Some(area) = area.and_then(|area| area.cut(image.size())) else {
            return Ok(false);
        };
        match draw(image) {
            Ok(changed) => {
                self.shown = Some(area);
                Ok(changed)
            }
            Err(error) => {
                image.put_back(&self.start, area);
                Err(error)
            }
        }
    }
    /// Takes the last frame away, leaving the image as the gesture began, and keeps the gesture:
    /// the next [`show`](Self::show) draws again. The editor calls it before anything that
    /// closes the history in the middle of a gesture (a save), so the step it closes holds no
    /// preview, and the release makes one step from the beginning to the last frame.
    pub fn hide(&mut self, images: &mut TextureCache) -> Result<(), String> {
        if let Some(last) = self.shown {
            self.image(images)?.put_back(&self.start, last);
            self.shown = None;
        }
        Ok(())
    }
    /// Gives the gesture up: the image is again as it began.
    pub fn give_up(mut self, images: &mut TextureCache) -> Result<(), String> {
        self.hide(images)
    }
    /// The image to draw on, if it is still the one of the gesture.
    fn image<'a>(&self, images: &'a mut TextureCache) -> Result<&'a mut PaintImage, String> {
        if images
            .get(&self.texture)
            .is_some_and(|image| image.size() != self.start.size())
        {
            return Err(RESIZED.into());
        }
        images.get_mut(&self.texture).ok_or_else(|| GONE.into())
    }
}

impl PaintImage {
    /// Puts back the pixels of `area` from `from`, an image of the same size.
    pub fn put_back(&mut self, from: &PaintImage, area: PixelBox) {
        let Some(area) = area.cut(self.size()) else {
            return;
        };
        let row = self.width as usize * 4;
        let (first, last) = (area.min()[0] as usize * 4, (area.max()[0] as usize + 1) * 4);
        for y in area.min()[1]..=area.max()[1] {
            let span = y as usize * row + first..y as usize * row + last;
            self.pixels[span.clone()].copy_from_slice(&from.pixels[span]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::{Asset, AssetKind, Project, new_id},
        edit_history::CommandHistory,
        painting::{Gradient, PasteMode, PixelPiece, Shape, ShapeKind},
    };

    const INK: [u8; 4] = [20, 30, 40, 255];

    /// A project with one texture of 32 × 24 with a pattern, loaded and saved.
    fn setup() -> (Project, TextureCache, Id) {
        let mut project = Project::new("prévia");
        let texture = new_id();
        project.assets.push(Asset {
            id: texture.clone(),
            name: "Textura".into(),
            path: "textura.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        let mut image = PaintImage::new(32, 24, [0; 4]).unwrap();
        for y in 0..24 {
            for x in 0..32 {
                image.set_pixel(x, y, [x as u8 * 8, y as u8 * 10, 77, 255]);
            }
        }
        let mut images = TextureCache::default();
        images.insert(texture.clone(), image);
        images.mark_saved();
        (project, images, texture)
    }

    fn rect(a: [u32; 2], b: [u32; 2], kind: ShapeKind) -> Shape {
        Shape {
            kind,
            area: PixelBox::new(a, b),
            outline: None,
        }
    }

    /// The frames of a shape dragged from 2, 2 out to a far corner and back in a little.
    fn drag() -> Vec<Shape> {
        vec![
            rect([2, 2], [10, 6], ShapeKind::Rect),
            rect([2, 2], [30, 22], ShapeKind::Ellipse),
            rect([2, 2], [40, 40], ShapeKind::Rect),
            rect([2, 2], [14, 9], ShapeKind::Ellipse),
        ]
    }

    #[test]
    fn previews_in_a_row_leave_what_the_last_one_alone_leaves() {
        let (_, mut images, texture) = setup();
        let mut preview = GesturePreview::begin(&images, &texture).unwrap();
        for shape in drag() {
            preview
                .show(&mut images, Some(shape.area), |image| {
                    image.shape(&shape, INK, 1., None)
                })
                .unwrap();
        }
        // The last shape alone, on the image as the gesture began.
        let last = drag().pop().unwrap();
        let mut expected = preview.start().clone();
        expected.shape(&last, INK, 1., None).unwrap();
        assert_eq!(images.get(&texture).unwrap(), &expected);
        assert_eq!(preview.shown(), Some(last.area));
        // A frame with nothing to draw leaves the image as it began.
        preview.show(&mut images, None, |_| Ok(false)).unwrap();
        assert_eq!(images.get(&texture).unwrap(), preview.start());
    }

    #[test]
    fn giving_up_leaves_the_image_as_it_began_and_makes_no_step() {
        let (project, mut images, texture) = setup();
        let start = images.get(&texture).unwrap().clone();
        let mut history = CommandHistory::new();
        history.begin("Forma", &project, &images);
        let mut preview = GesturePreview::begin(&images, &texture).unwrap();
        for shape in drag() {
            preview
                .show(&mut images, Some(shape.area), |image| {
                    image.shape(&shape, INK, 1., None)
                })
                .unwrap();
        }
        assert_ne!(images.get(&texture).unwrap(), &start);
        preview.give_up(&mut images).unwrap();
        assert_eq!(images.get(&texture).unwrap(), &start);
        assert_eq!(history.commit(&project, &mut images), Ok(false));
        assert_eq!(history.undo_len(), 0);
        assert!(!images.has_dirty());
    }

    #[test]
    fn the_last_preview_is_one_step_that_undoes_to_the_beginning() {
        let (mut project, mut images, texture) = setup();
        let start = images.get(&texture).unwrap().clone();
        let mut history = CommandHistory::new();
        history.begin("Gradiente", &project, &images);
        let mut preview = GesturePreview::begin(&images, &texture).unwrap();
        let mut last = start.clone();
        for to in [[5, 5], [20, 3], [12, 18]] {
            let gradient = Gradient {
                from: [2, 2],
                to,
                colors: [INK, [0; 4]],
                opacity: 1.,
                bands: None,
            };
            // The whole image, as a gradient with no clip paints it.
            preview
                .show(&mut images, Some(PixelBox::image([32, 24])), |image| {
                    image.gradient(&gradient, None)
                })
                .unwrap();
            last = start.clone();
            last.gradient(&gradient, None).unwrap();
        }
        assert_eq!(images.get(&texture).unwrap(), &last);
        assert_eq!(history.commit(&project, &mut images), Ok(true));
        assert_eq!(history.undo_len(), 1);
        history.undo(&mut project, &mut images).unwrap();
        assert_eq!(images.get(&texture).unwrap(), &start);
    }

    #[test]
    fn a_save_under_the_drag_hides_the_preview_and_the_release_is_one_step() {
        // A save closes the history in the middle of the drag: the seed is dropped, and the
        // next one would hold the preview. The editor hides the preview first, so that step is
        // empty and the next frame still draws from the beginning.
        let (mut project, mut images, texture) = setup();
        let start = images.get(&texture).unwrap().clone();
        let mut history = CommandHistory::new();
        history.begin("Forma", &project, &images);
        let mut preview = GesturePreview::begin(&images, &texture).unwrap();
        let [first, .., last] = drag()[..] else {
            unreachable!()
        };
        let show = |preview: &mut GesturePreview, images: &mut TextureCache, shape: Shape| {
            preview
                .show(images, Some(shape.area), |image| {
                    image.shape(&shape, INK, 1., None)
                })
                .unwrap();
        };
        show(&mut preview, &mut images, first);
        preview.hide(&mut images).unwrap();
        assert_eq!(preview.shown(), None);
        assert_eq!(images.get(&texture).unwrap(), &start);
        assert_eq!(history.commit(&project, &mut images), Ok(false));
        assert_eq!(history.undo_len(), 0);
        history.begin("Forma", &project, &images);
        show(&mut preview, &mut images, first);
        show(&mut preview, &mut images, last);
        let mut expected = start.clone();
        expected.shape(&last, INK, 1., None).unwrap();
        assert_eq!(images.get(&texture).unwrap(), &expected);
        // The release: one step, which undoes to the image before the gesture.
        assert_eq!(history.commit(&project, &mut images), Ok(true));
        assert_eq!(history.undo_len(), 1);
        history.undo(&mut project, &mut images).unwrap();
        assert_eq!(images.get(&texture).unwrap(), &start);

        // Giving up after a save in the middle of the drag makes no step either.
        let (project, mut images, texture) = setup();
        let mut history = CommandHistory::new();
        history.begin("Forma", &project, &images);
        let mut preview = GesturePreview::begin(&images, &texture).unwrap();
        show(&mut preview, &mut images, first);
        preview.hide(&mut images).unwrap();
        assert_eq!(history.commit(&project, &mut images), Ok(false));
        history.begin("Forma", &project, &images);
        show(&mut preview, &mut images, last);
        preview.give_up(&mut images).unwrap();
        assert_eq!(history.commit(&project, &mut images), Ok(false));
        assert_eq!(history.undo_len(), 0);
        assert!(!images.has_dirty());
    }

    #[test]
    fn a_paste_follows_the_mouse_and_a_failed_frame_is_put_back() {
        let (_, mut images, texture) = setup();
        let mut preview = GesturePreview::begin(&images, &texture).unwrap();
        let piece = PixelPiece::take(preview.start(), PixelBox::new([0, 0], [5, 3]), None).unwrap();
        for at in [[3i64, 3], [20, 15], [28, 21]] {
            let area = piece.placed(at, [32, 24]);
            preview
                .show(&mut images, area, |image| {
                    piece.paste(image, at, PasteMode::Replace, None)
                })
                .unwrap();
        }
        let mut expected = preview.start().clone();
        piece
            .paste(&mut expected, [28, 21], PasteMode::Replace, None)
            .unwrap();
        assert_eq!(images.get(&texture).unwrap(), &expected);
        // A frame that fails leaves the image as the gesture began.
        let refused = preview.show(&mut images, Some(PixelBox::new([0, 0], [3, 3])), |image| {
            image.set_pixel(1, 1, INK);
            Err("recusado".into())
        });
        assert_eq!(refused, Err("recusado".into()));
        assert_eq!(images.get(&texture).unwrap(), preview.start());
        assert_eq!(preview.shown(), None);
    }

    #[test]
    fn a_texture_resized_or_gone_under_the_gesture_is_told() {
        let (_, mut images, texture) = setup();
        let mut preview = GesturePreview::begin(&images, &texture).unwrap();
        images.insert(texture.clone(), PaintImage::new(8, 8, [0; 4]).unwrap());
        assert_eq!(
            preview.show(&mut images, None, |_| Ok(false)).unwrap_err(),
            RESIZED
        );
        images.remove(&texture);
        assert_eq!(preview.clone().give_up(&mut images), Ok(()));
        assert_eq!(
            preview.show(&mut images, None, |_| Ok(false)).unwrap_err(),
            GONE
        );
        assert_eq!(GesturePreview::begin(&images, &texture).unwrap_err(), GONE);
    }
}
