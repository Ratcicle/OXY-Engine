//! Copiar, Cortar and Colar of Selecionar área. What was copied is in the memory of the editor
//! for the session, whatever object, texture, scene or project comes next, and is never saved.
//!
//! The keys of the clipboard never arrive as presses: egui-winit sends `Event::Copy` (Ctrl+C,
//! Ctrl+Insert), `Event::Cut` (Ctrl+X, Shift+Delete) and, only while the clipboard of the system
//! holds a text, `Event::Paste` (Ctrl+V, Shift+Insert). So a copy puts a short text there for the
//! next Ctrl+V to arrive, and after a picture copied in another program only the Colar button
//! answers. Those events do not tell a press from its repeats: [`ClipboardKeys`] does.
use super::zoom;
use crate::app::Editor;
use egui::{Event, Key, Rect, Vec2};
use oxy_core::painting::PixelPiece;

/// What a copy puts in the clipboard of the system.
pub(crate) const CLIPBOARD_TEXT: &str = "Pixels da OXY Engine";
/// The name of the step Cortar leaves in the undo.
pub(super) const CUT_STEP: &str = "Cortar pixels";
/// How much of a piece pasted where it was copied from has to show in the panel, in points of the
/// screen across and down; of a smaller piece, all of it.
const SEEN: f32 = 12.;

/// The pixels copied, and where their top-left one was.
pub(crate) struct CopiedPixels {
    pub(super) piece: PixelPiece,
    pub(super) at: [i64; 2],
}

/// Which of the copy, the cut and the paste had its key pressed and not yet released.
#[derive(Default)]
pub(crate) struct ClipboardKeys([bool; 3]);

impl ClipboardKeys {
    /// The keys that may ask each of the three.
    const KEYS: [[Key; 3]; 3] = [
        [Key::C, Key::Insert, Key::Copy],
        [Key::X, Key::Delete, Key::Cut],
        [Key::V, Key::Insert, Key::Paste],
    ];
    /// Follows the events of a frame, before anyone reads them. With `once` it drops the repeats
    /// of a key held: those that arrive as another copy, cut or paste, and the presses of the key
    /// alone that follow when Ctrl or Shift goes up first.
    fn follow(&mut self, events: &mut Vec<Event>, once: bool) {
        events.retain(|event| {
            let asked = match event {
                Event::Copy => 0,
                Event::Cut => 1,
                Event::Paste(_) => 2,
                Event::Key { key, pressed, .. } => {
                    let mut repeats = false;
                    for (held, keys) in self.0.iter_mut().zip(Self::KEYS) {
                        if keys.contains(key) {
                            repeats |= *held;
                            *held &= *pressed;
                        }
                    }
                    return !(once && *pressed && repeats);
                }
                // The window does not see the keys go up.
                Event::WindowFocused(false) => {
                    self.0 = [false; 3];
                    return true;
                }
                _ => return true,
            };
            let repeats = std::mem::replace(&mut self.0[asked], true);
            !(once && repeats)
        });
    }
}

/// Where what was copied goes on an image of `size` drawn in `rect`, of which the panel shows
/// what is in `area`: where it was copied from or, when that does not show, the middle of what
/// does.
fn paste_place(copied: &CopiedPixels, size: [u32; 2], rect: Rect, area: Rect) -> [i64; 2] {
    let points = |pixels: [f32; 2]| {
        Vec2::from([0, 1].map(|axis| pixels[axis] / size[axis].max(1) as f32)) * rect.size()
    };
    let sides = copied.piece.size().map(|side| side as f32);
    let corner = rect.min + points(copied.at.map(|at| at as f32));
    let place = Rect::from_min_size(corner, points(sides));
    let seen = rect.intersect(area);
    // A hundredth of a point for the sums.
    let shows = place.intersect(seen).size() + Vec2::splat(0.01);
    if (0..2).all(|axis| shows[axis] >= place.size()[axis].min(SEEN)) {
        return copied.at;
    }
    let middle = zoom::uv_at(rect, seen.center());
    [0, 1].map(|axis| (middle[axis] * size[axis] as f32 - sides[axis] / 2.).round() as i64)
}

impl Editor {
    /// The keys of the clipboard, before the rest of the editor reads the events of a frame. With
    /// Selecionar área a key held copies, cuts or pastes once; a text field repeats.
    pub(crate) fn follow_clipboard_keys(&mut self, events: &mut Vec<Event>) {
        let once = self.marks_area() && !self.was_typing;
        self.clipboard_keys.follow(events, once);
    }
    /// What a copy takes: the floating piece as it is now, or the pixels of the area, the whole
    /// rectangle whatever faces are selected. None without an area, and when every pixel of it is
    /// transparent.
    fn pixels_to_copy(&mut self) -> Result<Option<CopiedPixels>, String> {
        self.follow_paint_area();
        if let Some(floating) = &self.studio.floating {
            return Ok(floating.to_copy());
        }
        let Some(area) = self.studio.area.marked().cloned() else {
            return Ok(None);
        };
        if !self.ensure_texture(&area.texture) {
            return Ok(None);
        }
        let image = self.state.images.get(&area.texture);
        let Some(image) = image.filter(|image| image.shows_any(area.pixels)) else {
            return Ok(None);
        };
        Ok(Some(CopiedPixels {
            piece: PixelPiece::take(image, area.pixels, None)?,
            at: area.pixels.min().map(i64::from),
        }))
    }
    /// Copiar. With nothing to see in the area, what was copied before stays. False when there
    /// were pixels and they could not be taken.
    pub(super) fn copy_paint_area(&mut self) -> bool {
        match self.pixels_to_copy() {
            Ok(Some(copied)) => {
                self.copied_pixels = Some(copied);
                self.egui_context().copy_text(CLIPBOARD_TEXT.to_owned());
                true
            }
            Ok(None) => true,
            Err(why) => {
                self.log_once(why);
                false
            }
        }
    }
    /// Cortar: a copy, and then the pixels go as Apagar takes them, in a step of its own name.
    /// Nothing, not even the copy, while a shared texture waits for the person.
    pub(super) fn cut_paint_area(&mut self) {
        self.follow_paint_area();
        let area = self.studio.area.marked();
        if area.is_some_and(|area| self.shared_texture_waits(&area.texture)) {
            return;
        }
        if self.copy_paint_area() {
            self.erase_paint_area(CUT_STEP);
        }
    }
    /// Colar: what was copied floats over the texture of the selected object, whatever texture it
    /// came from. The piece that floated lands first.
    pub(super) fn paste_copied_pixels(&mut self) {
        let Some(copied) = &self.copied_pixels else {
            return;
        };
        let texture = self.texture_id();
        let image = texture.and_then(|id| self.state.images.get(&id));
        let at = match (image, self.studio.canvas_area) {
            (Some(image), Some(area)) => {
                let (size, mut view) = (image.size(), self.studio.view);
                view.keep_in(area, size);
                paste_place(copied, size, view.image_rect(area, size), area)
            }
            _ => copied.at,
        };
        self.paste_paint_piece(copied.piece.clone(), at);
    }
}
