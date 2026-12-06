//! The area of Selecionar área: one rectangle of whole pixels every painting tool is held to, on
//! the texture and on the piece. It is the editor's alone: never in the project, the preferences
//! nor the undo, and marking or dropping it changes no pixel.
//!
//! It counts while the selected piece shows the same texture, of the same size, whatever tab is
//! on screen ([`Editor::follow_paint_area`], asked every frame and after every request of an
//! agent). What gives the piece another image drops it by hand ([`Editor::drop_paint_area`]), for
//! that image may have the same id and the same size. Another scene and another project start the
//! Studio over, without it.
//!
//! The clip of a painting tool is made by [`Editor::hold_to_area`] alone: the pixels it would
//! paint (the selected faces, the face of a gradient, or any) that are in the area too. The mask
//! is kept while the area and those pixels are the same, so a frame of a stroke copies nothing:
//! it compares the area and the address of the lock, and the brush looks one bit up for each
//! pixel under it.
use super::LockedPixels;
use crate::app::Editor;
use oxy_core::{document::Id, painting::PixelBox};
use std::sync::Arc;

/// The rectangle, and the image it is of.
#[derive(Clone, Debug, PartialEq)]
struct PaintArea {
    texture: Id,
    /// The size of the image: on another one the rectangle is another place.
    size: [u32; 2],
    pixels: PixelBox,
}

/// A clip made for an area.
struct Held {
    area: PaintArea,
    /// The pixels crossed with it; none when the area alone holds the painting.
    lock: Option<LockedPixels>,
    clip: LockedPixels,
}

/// The area of the Studio, and the last clip made from it.
#[derive(Default)]
pub(crate) struct AreaClip {
    marked: Option<PaintArea>,
    held: Option<Held>,
    /// How many clips were made.
    #[cfg(test)]
    pub(crate) builds: u64,
}

impl AreaClip {
    /// The rectangle, when there is an area.
    pub(crate) fn pixels(&self) -> Option<PixelBox> {
        self.marked.as_ref().map(|area| area.pixels)
    }
    /// The pixels of `lock`, or of the image without one, that are in the area; `lock` as it is
    /// when there is no area.
    fn hold(&mut self, lock: Option<LockedPixels>) -> Result<Option<LockedPixels>, String> {
        let Some(area) = &self.marked else {
            return Ok(lock);
        };
        if let Some(held) = &self.held {
            let same_lock = match (&held.lock, &lock) {
                // The kept one is still held here, so its address is of no other mask.
                (Some(kept), Some(now)) => Arc::ptr_eq(kept, now),
                (None, None) => true,
                _ => false,
            };
            if same_lock && held.area == *area {
                return Ok(Some(held.clip.clone()));
            }
        }
        let mut clip = area.pixels.mask(area.size)?;
        if let Some(lock) = &lock {
            clip.intersect(lock)?;
        }
        #[cfg(test)]
        {
            self.builds += 1;
        }
        let clip = Arc::new(clip);
        self.held = Some(Held {
            area: area.clone(),
            lock,
            clip: clip.clone(),
        });
        Ok(Some(clip))
    }
}

impl Editor {
    /// Marks `pixels` of the texture of the selected piece in place of the area there was; the
    /// part past the image is left out.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the Selecionar área tool is the next commit")
    )]
    pub(crate) fn mark_paint_area(&mut self, pixels: PixelBox) {
        let Some(texture) = self.texture_id() else {
            return;
        };
        let Some(size) = self.state.images.get(&texture).map(|image| image.size()) else {
            return;
        };
        self.studio.area.marked = pixels.cut(size).map(|pixels| PaintArea {
            texture,
            size,
            pixels,
        });
    }
    /// The area goes: the person let go of it, or the selected piece is given another image, or
    /// none, and the area was of the one it had.
    pub(crate) fn drop_paint_area(&mut self) {
        self.studio.area.marked = None;
        self.studio.area.held = None;
    }
    /// The texture `id` is another image from now on.
    pub(crate) fn drop_paint_area_of(&mut self, id: &str) {
        let area = self.studio.area.marked.as_ref();
        if area.is_some_and(|area| area.texture == id) {
            self.drop_paint_area();
        }
    }
    /// Drops the area once the selected piece shows another texture, or none, or the image is of
    /// another size. An image out of the memory for now, as with Lógica on screen, is still the
    /// same one: its size counts when it is read again.
    pub(crate) fn follow_paint_area(&mut self) {
        let Some(area) = &self.studio.area.marked else {
            return;
        };
        let texture = &area.texture;
        let image = self.state.images.get(texture);
        let counts = self.texture_id().as_ref() == Some(texture)
            && self.state.project.asset(texture).is_some()
            && image.is_none_or(|image| image.size() == area.size);
        if !counts {
            self.drop_paint_area();
        }
    }
    /// The pixels of `lock`, or of the whole image without one, that the area lets a tool paint:
    /// `Some(None)` when nothing holds it, and `None` when they could not be found, so nothing
    /// may be painted.
    pub(super) fn hold_to_area(
        &mut self,
        lock: Option<LockedPixels>,
    ) -> Option<Option<LockedPixels>> {
        // Something earlier in this frame may have changed the image.
        self.follow_paint_area();
        match self.studio.area.hold(lock) {
            Ok(clip) => Some(clip),
            Err(why) => {
                self.log_once(why);
                None
            }
        }
    }
}
