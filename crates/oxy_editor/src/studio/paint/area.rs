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
//! Selecionar área marks it (see `drag`), and Ctrl+A with that tool marks the whole image. With
//! any tool of the Pintura tab Esc lets go of it and Delete makes its pixels transparent: while
//! there is an area no Delete there reaches the piece, unless the last click was in the
//! Hierarchy or in the Library, whose keys stay theirs. The pixels of the area, lifted off the
//! image, are the floating piece of `floating`: its keys are read here too.
//!
//! The clip of a painting tool is made by [`Editor::hold_to_area`] alone: the pixels it would
//! paint (the selected faces, the face of a gradient, or any) that are in the area too. The mask
//! is kept while the area and those pixels are the same, so a frame of a stroke copies nothing:
//! it compares the area and the address of the lock, and the brush looks one bit up for each
//! pixel under it.
use super::shortcuts::{PieceKey, piece_keys, take_arrows, take_click_repeats, take_enter};
use super::{LockedPixels, PaintDrag};
use crate::app::Editor;
use crate::studio::PaintTool;
use crate::widgets;
use egui::{Event, Key, Modifiers};
use oxy_core::{document::Id, painting::PixelBox};
use std::sync::Arc;

/// The name of the step Delete and Apagar leave in the undo.
pub(super) const ERASE_STEP: &str = "Apagar a área";

/// The rectangle, and the image it is of.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PaintArea {
    pub(super) texture: Id,
    /// The size of the image: on another one the rectangle is another place.
    pub(super) size: [u32; 2],
    pub(super) pixels: PixelBox,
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
    /// The Delete pressed over an area is still down: its repeats delete nothing else.
    delete_held: bool,
    /// How many clips were made.
    #[cfg(test)]
    pub(crate) builds: u64,
}

impl AreaClip {
    /// The rectangle, when there is an area.
    pub(crate) fn pixels(&self) -> Option<PixelBox> {
        self.marked.as_ref().map(|area| area.pixels)
    }
    /// The area, when there is one.
    pub(super) fn marked(&self) -> Option<&PaintArea> {
        self.marked.as_ref()
    }
    /// Takes `area` for the area, or none: around a floating piece, or as it was before it.
    pub(super) fn mark(&mut self, area: Option<PaintArea>) {
        self.marked = area;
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
    /// part past the image is left out. A floating piece lands first.
    pub(crate) fn mark_paint_area(&mut self, pixels: PixelBox) {
        self.land_paint_piece();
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
    /// The rectangle the Pintura tab shows: the one being drawn, or else the area.
    pub(super) fn shown_paint_area(&self) -> Option<PixelBox> {
        let drawn = self.studio.drag.as_ref().and_then(PaintDrag::marking);
        drawn.or_else(|| self.studio.area.pixels())
    }
    /// What the view of the Pintura tab shows of it on the selected piece, with any tool: the
    /// piece is darker past the area. An image of the interface is not drawn there. Under
    /// floating pixels nothing is darker: the person is looking at how they fit.
    pub(crate) fn area_on_piece(&self) -> Option<oxy_render::MarkedArea> {
        if !self.painting_shown() || self.paint_piece_floats() {
            return None;
        }
        Some(oxy_render::MarkedArea {
            piece: self.selected.clone()?,
            pixels: self.shown_paint_area()?,
        })
    }
    /// Makes the pixels of the area transparent, in one step of the undo named `step`: what
    /// Delete and the Apagar button do, and Cortar after it copied them. The whole rectangle,
    /// whatever faces are selected. Nothing while a shared texture waits for the person, nor when
    /// every pixel is transparent already. With floating pixels, they are what goes.
    pub(super) fn erase_paint_area(&mut self, step: &str) {
        // Something earlier in this frame may have changed the image.
        self.follow_paint_area();
        if self.paint_piece_floats() {
            return self.drop_paint_piece(step);
        }
        let Some(area) = self.studio.area.marked.clone() else {
            return;
        };
        let id = area.texture;
        if !self.ensure_texture(&id) || self.shared_texture_waits(&id) {
            return;
        }
        let image = self.state.images.get(&id);
        if !image.is_some_and(|image| image.shows_any(area.pixels)) {
            return;
        }
        let erased = self.own_step(step, |editor| {
            let clip = area.pixels.mask(area.size)?;
            let image = editor.state.images.get_mut(&id).ok_or("Textura ausente.")?;
            image.fill_mask(&clip, [0; 4])
        });
        match erased {
            Ok(_) => self.refresh_texture(&id),
            Err(why) => self.log_once(why),
        }
    }
    /// Ctrl+A, Delete and the keys of the pixels of the area, each in its turn: a slow frame may
    /// hold a Ctrl+A and the Ctrl+C after it. `painting` is whether the keys go to the Pintura
    /// tab.
    ///
    /// Ctrl+A and Delete are taken from this frame's keys before the scene reads them: with
    /// Selecionar área and a texture Ctrl+A marks the whole image, and with an area and any tool
    /// Delete is the area's. With a button held or a dialog open they do nothing, and are taken
    /// all the same.
    pub(crate) fn paint_area_keys(&mut self, ctx: &egui::Context, painting: bool) {
        if self.studio.area.delete_held {
            self.studio.area.delete_held = ctx.input_mut(|i| {
                take_delete(i, true);
                i.key_down(Key::Delete)
            });
        }
        if self.marks_area() {
            // Held, Enter lands a piece and then clicks nothing, and a button pastes once.
            ctx.input_mut(take_click_repeats);
        }
        if !painting || self.hierarchy_ui.pressed {
            return;
        }
        let dialog = ctx.memory(|m| m.top_modal_layer().is_some());
        let free = !self.paint_dragging() && !ctx.input(|i| i.pointer.any_down()) && !dialog;
        let marks = self.studio.tool == PaintTool::Area;
        let piece = marks && !dialog && !egui::Popup::is_any_open(ctx);
        let mut erased = false;
        for key in ctx.input(piece_keys) {
            match key {
                PieceKey::All => {
                    if marks && let Some(id) = self.texture_id() {
                        ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A));
                        let size = self.state.images.get(&id).map(|image| image.size());
                        if let Some(size) = size
                            && free
                            && !self.shared_texture_waits(&id)
                        {
                            self.mark_paint_area(PixelBox::image(size));
                        }
                    }
                }
                PieceKey::Erase => {
                    // The first rectangle being drawn counts too: the key may still be down
                    // after it.
                    if self.studio.area.marked.is_some() || self.paint_dragging() {
                        ctx.input_mut(|i| take_delete(i, false));
                        self.studio.area.delete_held = true;
                        // Its repeats may be in this frame too.
                        if free && !std::mem::replace(&mut erased, true) {
                            self.erase_paint_area(ERASE_STEP);
                        }
                    }
                }
                _ if piece => self.paint_piece_key(ctx, key, free),
                _ => {}
            }
        }
    }
    /// What `key` does to the pixels of the area: the arrows, H, V, R, Enter and the keys of the
    /// clipboard. With a button held, or a drag that ends in this frame (not `free`), only Enter
    /// counts; without a piece Enter is left to the rest of the editor.
    fn paint_piece_key(&mut self, ctx: &egui::Context, key: PieceKey, free: bool) {
        match key {
            PieceKey::Land => {
                if self.paint_piece_floats() {
                    ctx.input_mut(take_enter);
                    self.land_paint_piece();
                }
            }
            _ if !free => {}
            PieceKey::Nudge(by) => {
                if self.nudge_paint_piece(by) {
                    ctx.input_mut(take_arrows);
                    // A control reached with Tab would pass the focus on to the one beside it,
                    // maybe a field, and the next arrow would be the field's.
                    ctx.memory_mut(|m| {
                        if let Some(id) = m.focused() {
                            m.surrender_focus(id);
                        }
                    });
                }
            }
            PieceKey::Turn => {
                self.turn_paint_piece();
            }
            PieceKey::Flip(flip) => {
                self.flip_paint_piece(flip);
            }
            PieceKey::Paste => self.paste_copied_pixels(),
            // With a message of the Console selected egui copies its text, on a cut too.
            PieceKey::Copy | PieceKey::Cut if widgets::text_selected(ctx) => {}
            PieceKey::Copy => {
                self.copy_paint_area();
            }
            PieceKey::Cut => self.cut_paint_area(),
            // The caller's.
            PieceKey::All | PieceKey::Erase => {}
        }
    }
    /// Esc, with no button held, no menu, dialog nor text field open: gives the floating piece
    /// up, or lets go of the area when there is none. The piece goes also with the button still
    /// down on the texture, as after a move the window lost the focus in, or with the image being
    /// panned. True when either went, and that press does nothing else.
    pub(crate) fn paint_area_escape(&mut self, ctx: &egui::Context) -> bool {
        let floats = self.paint_piece_floats();
        let on_panel = self.studio.gesture.on_panel;
        let lets_go = (floats || self.studio.area.marked.is_some())
            && self.painting_shown()
            // Held down it repeats: the press that gave a drag up, or closed a menu, is over.
            && ctx.input(|i| {
                let elsewhere =
                    i.pointer.secondary_down() || i.pointer.primary_down() && !on_panel;
                let held = if floats { elsewhere } else { i.pointer.any_down() };
                widgets::pressed_once(i, Key::Escape) && !held
            })
            // egui takes the focus from a field before this frame.
            && !self.was_typing
            && !self.fitting_box()
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none());
        if lets_go && !self.give_up_paint_piece() {
            self.drop_paint_area();
        }
        lets_go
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
    /// same one: its size counts when it is read again. Floating pixels are followed first: they
    /// land on the texture they were over.
    pub(crate) fn follow_paint_area(&mut self) {
        self.follow_paint_piece();
        if self.paint_piece_floats() {
            // The area is the piece's until it ends.
            return;
        }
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

/// Takes the presses of Delete from this frame's events, or only its `repeats`. True when there
/// was one.
fn take_delete(input: &mut egui::InputState, repeats: bool) -> bool {
    let before = input.events.len();
    input.events.retain(|event| {
        !matches!(
            event,
            Event::Key { key: Key::Delete, pressed: true, repeat, .. } if *repeat || !repeats
        )
    });
    input.events.len() < before
}
