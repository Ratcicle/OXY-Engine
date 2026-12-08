//! The floating piece of Selecionar área: pixels lifted off the area, or pasted, that the person
//! takes somewhere before they are part of the image. It is the editor's alone. While it floats
//! the images of the project, the undo, the mark of something to save and the agents' channel
//! are as if it were not there; only the screen knows it.
//!
//! What the screen shows is a composition, the image without the hole and with the piece over
//! it, kept in the piece and sent to the texture panel and to the renderer by the path painting
//! uses ([`Editor::shown_image`] is what they are given, so whatever sends the texture again
//! sends it). Only the boxes of the piece, where it was and where it goes, are drawn again, when
//! it moves; at rest nothing is drawn nor sent.
//!
//! It ends in one of two ways, whatever is selected by then. [`Editor::land_paint_piece`] makes
//! what the screen shows the image, in one step of the undo, or in none when it looks the same.
//! [`Editor::give_up_paint_piece`] touches nothing and sends the document's image back to the
//! screen. The piece holds the image it floats over: once the document has other pixels there it
//! never lands, for that would lay old pixels over new ones.
//!
//! What ends it: whoever is about to leave the image, to read it as the screen shows it or to
//! give the object another one lands it first (the calls of `land_paint_piece`);
//! [`Editor::follow_paint_piece`], at both ends of a frame, before the tab draws and after each
//! request of an agent, lands it when the tool, the tab, the object or its texture is another;
//! and what changes the pixels without being the piece gives it up
//! ([`Editor::check_paint_piece`]).
//!
//! The area goes with it: the box of the piece, the part of it on the image.
//!
//! The person moves it with the pointer (see `drag`), the arrows, H, V, R and the buttons of the
//! options row; the first of them lifts the area. Enter lands it, Esc and Ctrl+Z give it up, and
//! Ctrl+Y waits for either. Copiar, Cortar and Colar are in `clipboard`.
use super::CopiedPixels;
use super::area::PaintArea;
use crate::app::Editor;
use crate::studio::PaintTool;
use egui::Event;
use oxy_core::{
    document::Id,
    painting::{Flip, PaintImage, PasteMode, PixelBox, PixelPiece},
    texture_cache::TextureCache,
};
use std::sync::Arc;

/// The names of the steps a landing leaves in the undo.
pub(super) const MOVE_STEP: &str = "Mover pixels";
pub(super) const PASTE_STEP: &str = "Colar pixels";

/// How long the status line says that a redo waits for the piece, at most, in seconds.
pub(super) const REDO_NOTICE: f64 = 4.;

/// What the Console says of a piece given up without the person asking.
pub(crate) const AGENT_CHANGED: &str =
    "Um agente mudou esta textura: o pedaço que você movia voltou ao lugar.";
pub(crate) const FILE_CHANGED: &str =
    "A textura mudou fora da OXY: o pedaço que você movia voltou ao lugar.";
pub(super) const TEXTURE_GONE: &str =
    "A textura saiu do projeto: o pedaço que você movia foi descartado.";

pub(crate) struct FloatingPiece {
    texture: Id,
    /// The object selected when it was born.
    entity: Id,
    /// The document's image it floats over, the very one: while it is held here no other image
    /// has its address.
    start: Arc<PaintImage>,
    piece: PixelPiece,
    /// Lifted off the image, with a hole where it was; else pasted.
    lifted: bool,
    /// Where its top-left pixel is: maybe past the image, but never with the whole box out.
    at: [i64; 2],
    /// Where the turns alone would have it. Near an edge a turn may have to stay back to keep a
    /// pixel on the image, and the fourth one still ends where the first began.
    free: [i64; 2],
    /// The area to bring back when it is given up.
    before: Option<PaintArea>,
    /// What the screen shows, and the box of it the piece covers.
    shown: PaintImage,
    covered: PixelBox,
    /// When the person asked for a redo, which waits for the piece; until their next press.
    redo_asked: Option<f64>,
}

/// The place nearest to `at` for a box of `piece` pixels that keeps one of them on an image of
/// `size`.
fn within_reach(at: [i64; 2], piece: [u32; 2], size: [u32; 2]) -> [i64; 2] {
    [0, 1].map(|axis: usize| {
        at[axis].clamp(
            1 - i64::from(piece[axis].max(1)),
            i64::from(size[axis].max(1)) - 1,
        )
    })
}

/// The part of `piece` on an image of `size`; [`within_reach`] keeps some of it there.
fn placed(piece: &PixelPiece, at: [i64; 2], size: [u32; 2]) -> PixelBox {
    piece
        .placed(at, size)
        .unwrap_or_else(|| PixelBox::new([0; 2], [0; 2]))
}

impl FloatingPiece {
    /// The piece over `start`, the image of `texture`: pasted at a pixel, or else lifted off it
    /// and still in its place.
    fn new(
        [texture, entity]: [Id; 2],
        start: Arc<PaintImage>,
        piece: PixelPiece,
        pasted_at: Option<[i64; 2]>,
        before: Option<PaintArea>,
    ) -> Result<Self, String> {
        let mut shown = (*start).clone();
        if pasted_at.is_none() {
            piece.clear_origin(&mut shown, None)?;
        }
        let at = pasted_at.unwrap_or_else(|| piece.origin().min().map(i64::from));
        let at = within_reach(at, piece.size(), start.size());
        let mut floating = Self {
            covered: placed(&piece, at, start.size()),
            texture,
            entity,
            start,
            lifted: pasted_at.is_none(),
            piece,
            at,
            free: at,
            before,
            shown,
            redo_asked: None,
        };
        floating.lay()?;
        Ok(floating)
    }
    /// Lays the piece where it is on the composition, which has none of it.
    fn lay(&mut self) -> Result<(), String> {
        let mode = if self.lifted {
            PasteMode::Moved
        } else {
            PasteMode::Over
        };
        self.covered = placed(&self.piece, self.at, self.start.size());
        self.piece.paste(&mut self.shown, self.at, mode, None)?;
        Ok(())
    }
    /// Draws the composition again: what was under the piece, and the piece where it is now.
    fn compose(&mut self) -> Result<(), String> {
        self.shown.put_back(&self.start, self.covered);
        let hole = self.piece.origin().meet(&self.covered);
        if let Some(hole) = hole.filter(|_| self.lifted) {
            let row = self.shown.width as usize * 4;
            let (first, last) = (hole.min()[0] as usize * 4, (hole.max()[0] as usize + 1) * 4);
            for y in hole.min()[1] as usize..=hole.max()[1] as usize {
                self.shown.pixels[y * row + first..y * row + last].fill(0);
            }
        }
        self.lay()
    }
    /// Takes its top-left pixel to `to`, or as near as the edge lets it; whether it moved.
    fn put(&mut self, to: [i64; 2]) -> Result<bool, String> {
        let to = within_reach(to, self.piece.size(), self.start.size());
        self.free = to;
        if std::mem::replace(&mut self.at, to) == to {
            return Ok(false);
        }
        self.compose()?;
        Ok(true)
    }
    /// Mirrors it inside its box.
    fn flip(&mut self, flip: Flip) -> Result<bool, String> {
        self.piece.flip(flip);
        self.compose()?;
        Ok(true)
    }
    /// Turns it a quarter clockwise about its middle. When the sides differ by an odd number
    /// the middle is between two pixels: the half is cut toward zero, both ways, so the next
    /// turn gives back what this one took.
    fn turn(&mut self) -> Result<bool, String> {
        let [width, height] = self.piece.size().map(i64::from);
        let by = (width - height) / 2;
        self.free = [self.free[0] + by, self.free[1] - by];
        self.piece.turn(1);
        self.at = within_reach(self.free, self.piece.size(), self.start.size());
        self.compose()?;
        Ok(true)
    }
    /// The area while it is there: its box, the part on the image.
    fn area(&self) -> PaintArea {
        PaintArea {
            texture: self.texture.clone(),
            size: self.start.size(),
            pixels: self.covered,
        }
    }
    /// What a copy takes of it: its pixels as they are now, and where they are. None when what
    /// was lifted is all transparent.
    pub(super) fn to_copy(&self) -> Option<CopiedPixels> {
        let blank = self.lifted && !self.start.shows_any(self.piece.origin());
        (!blank).then(|| CopiedPixels {
            piece: self.piece.clone(),
            at: self.at,
        })
    }
    /// What the status line tells of it: its size, whether it was lifted, and whether a redo
    /// waits for it.
    pub(super) fn told(&self) -> ([u32; 2], bool, bool) {
        (self.piece.size(), self.lifted, self.redo_asked.is_some())
    }
    /// [`Editor::shown_image`], for whoever is changing another part of the editor.
    pub(crate) fn shown<'a>(
        floating: Option<&'a Self>,
        images: &'a TextureCache,
        id: &str,
    ) -> Option<&'a PaintImage> {
        let image = images.get(id)?;
        let floating = floating
            .filter(|piece| piece.texture == id && std::ptr::eq(Arc::as_ptr(&piece.start), image));
        Some(floating.map_or(image, |floating| &floating.shown))
    }
    /// Whether the document still has the image it floats over. One read again, or written, with
    /// the pixels it had is the same: the piece goes on over it.
    pub(crate) fn holds(&mut self, images: &TextureCache) -> bool {
        let Some(now) = images.shared(&self.texture) else {
            return false;
        };
        let same = Arc::ptr_eq(&now, &self.start) || now == self.start;
        if same {
            self.start = now;
        }
        same
    }
}

impl Editor {
    /// Whether a piece floats over a texture.
    pub(crate) fn paint_piece_floats(&self) -> bool {
        self.studio.floating.is_some()
    }
    /// The image of the texture `id` as the screen shows it: the document's, or the composition
    /// while a piece floats over that very image.
    pub(crate) fn shown_image(&self, id: &str) -> Option<&PaintImage> {
        FloatingPiece::shown(self.studio.floating.as_ref(), &self.state.images, id)
    }
    /// Where a piece may be born: the texture of the selected object, and that object, with
    /// Selecionar área in the Pintura tab, unless the warning of a shared texture waits for the
    /// person.
    fn piece_place(&mut self) -> Option<[Id; 2]> {
        self.follow_paint_area();
        let texture = self.texture_id()?;
        let free = self.painting_shown()
            && self.studio.tool == PaintTool::Area
            && !self.mesh_operation_active()
            && !self.shared_texture_waits(&texture)
            && self.ensure_texture(&texture);
        free.then_some([texture, self.selected.clone()?])
    }
    /// Lifts the pixels of the area off the image: the whole rectangle, whatever faces are
    /// selected. Where they were is transparent on the screen. True when a piece floats.
    pub(crate) fn lift_paint_piece(&mut self) -> bool {
        if self.studio.floating.is_some() {
            return true;
        }
        let Some(place) = self.piece_place() else {
            return false;
        };
        let Some(area) = self.studio.area.marked().cloned() else {
            return false;
        };
        let Some(start) = self.state.images.shared(&place[0]) else {
            return false;
        };
        let lifted = PixelPiece::take(&start, area.pixels, None)
            .and_then(|piece| FloatingPiece::new(place, start, piece, None, Some(area)));
        self.float(lifted)
    }
    /// Lays `piece` over the texture of the selected object with its top-left pixel at `at`, or
    /// as near as the edge lets it, floating. The one that floated lands first. True when it
    /// floats.
    pub(crate) fn paste_paint_piece(&mut self, piece: PixelPiece, at: [i64; 2]) -> bool {
        let Some(place) = self.piece_place() else {
            return false;
        };
        self.land_paint_piece();
        let before = self.studio.area.marked().cloned();
        let Some(start) = self.state.images.shared(&place[0]) else {
            return false;
        };
        self.float(FloatingPiece::new(place, start, piece, Some(at), before))
    }
    /// A piece just born.
    fn float(&mut self, born: Result<FloatingPiece, String>) -> bool {
        match born {
            Ok(floating) => {
                self.studio.floating = Some(floating);
                self.show_paint_piece();
                true
            }
            Err(why) => {
                self.log_once(why);
                false
            }
        }
    }
    /// Takes the top-left pixel of the piece to the pixel `to` of the image, or as near as the
    /// edge lets it, lifting the area first when nothing floats. This and the next three: true
    /// when a piece floats, and the warning of a shared texture does not hold it.
    pub(crate) fn move_paint_piece(&mut self, to: [i64; 2]) -> bool {
        self.change_paint_piece(|floating| floating.put(to))
    }
    /// The arrows: takes the piece this many pixels across and down.
    pub(super) fn nudge_paint_piece(&mut self, by: [i64; 2]) -> bool {
        self.change_paint_piece(|floating| {
            floating.put([floating.at[0] + by[0], floating.at[1] + by[1]])
        })
    }
    /// Espelhar: mirrors the piece, lifting the area first when nothing floats.
    pub(crate) fn flip_paint_piece(&mut self, flip: Flip) -> bool {
        self.change_paint_piece(|floating| floating.flip(flip))
    }
    /// Girar 90°: turns the piece, lifting the area first when nothing floats.
    pub(crate) fn turn_paint_piece(&mut self) -> bool {
        self.change_paint_piece(FloatingPiece::turn)
    }
    fn change_paint_piece(
        &mut self,
        change: impl FnOnce(&mut FloatingPiece) -> Result<bool, String>,
    ) -> bool {
        if !self.lift_paint_piece() {
            return false;
        }
        // Another object may have begun to use the texture with the piece in the air.
        let waits = |floating: &FloatingPiece| self.shared_texture_waits(&floating.texture);
        if self.studio.floating.as_ref().is_none_or(waits) {
            return false;
        }
        let Some(floating) = &mut self.studio.floating else {
            return false;
        };
        match change(floating) {
            Ok(true) => self.show_paint_piece(),
            Ok(false) => {}
            Err(why) => {
                self.give_up_paint_piece();
                self.log_once(why);
                return false;
            }
        }
        true
    }
    /// The pixel `at` of the image counted from the top-left one of the piece, or of the area
    /// when nothing floats; none outside the area.
    pub(super) fn grab_paint_area(&self, at: [i64; 2]) -> Option<[i64; 2]> {
        let area = self.studio.area.pixels()?;
        if !matches!(at.map(u32::try_from), [Ok(x), Ok(y)] if area.contains(x, y)) {
            return None;
        }
        let floating = self.studio.floating.as_ref();
        let first = floating.map_or(area.min().map(i64::from), |floating| floating.at);
        Some([at[0] - first[0], at[1] - first[1]])
    }
    /// The area goes around the piece, and the screen gets the composition.
    fn show_paint_piece(&mut self) {
        let Some(floating) = &self.studio.floating else {
            return;
        };
        let (area, texture) = (floating.area(), floating.texture.clone());
        self.studio.area.mark(Some(area));
        self.show_texture(&texture);
    }
    /// The piece becomes part of the image where it is, in one step of the undo, and the area
    /// stays around it; what is past the edge is lost. No step when it looks the same. Given up
    /// instead when the document's image is no longer the one it floats over. Nothing without a
    /// piece, and true when one landed.
    pub(crate) fn land_paint_piece(&mut self) -> bool {
        if self.mesh_operation_active() || !self.check_paint_piece(FILE_CHANGED) {
            return false;
        }
        self.cancel_paint_drag();
        let Some(floating) = self.studio.floating.take() else {
            return false;
        };
        let FloatingPiece {
            texture,
            start,
            lifted,
            before,
            shown,
            ..
        } = floating;
        if shown.looks_like(&start) {
            // The colour under transparent pixels may still be another: the screen gets the
            // document's.
            self.refresh_texture(&texture);
            return true;
        }
        let step = if lifted { MOVE_STEP } else { PASTE_STEP };
        let landed = self.own_step_between(step, |editor| {
            *editor.image_to_change(&texture)? = shown;
            Ok(())
        });
        if let Err(why) = &landed {
            self.studio.area.mark(before);
            self.log_once(why.clone());
        }
        self.refresh_texture(&texture);
        landed.is_ok()
    }
    /// The piece goes and the document stays as it is, with the area there was before it. True
    /// when there was one. The next look at the area drops one that is of no image any more.
    pub(crate) fn give_up_paint_piece(&mut self) -> bool {
        if self.studio.floating.is_some() {
            self.cancel_paint_drag();
        }
        let Some(floating) = self.studio.floating.take() else {
            return false;
        };
        self.studio.area.mark(floating.before);
        let texture = floating.texture;
        if !self.state.images.contains_key(&texture) {
            // No pixels to send: the composition must not stay in their place.
            self.renderer.clear_texture_override(&texture);
            self.play.game_ui.clear_texture_override(&texture);
        }
        self.refresh_texture(&texture);
        true
    }
    /// The texture `id` is another image from now on, though maybe of the same pixels: a piece
    /// over it goes.
    pub(crate) fn give_up_paint_piece_of(&mut self, id: &str) {
        let floating = self.studio.floating.as_ref();
        if floating.is_some_and(|floating| floating.texture == id) {
            self.give_up_paint_piece();
            self.log(FILE_CHANGED);
        }
    }
    /// Delete, and Cortar, with a piece: it goes. Lifted, its hole stays in the image, in one
    /// step named `step`; pasted, there is none. The area stays where the piece was. Nothing
    /// while the warning of a shared texture waits.
    pub(super) fn drop_paint_piece(&mut self, step: &str) {
        let waits = |floating: &FloatingPiece| self.shared_texture_waits(&floating.texture);
        if self.studio.floating.as_ref().is_none_or(waits) {
            return;
        }
        self.cancel_paint_drag();
        let Some(floating) = self.studio.floating.take() else {
            return;
        };
        let texture = floating.texture;
        if floating.lifted && floating.start.shows_any(floating.piece.origin()) {
            let cleared = self.own_step_between(step, |editor| {
                let image = editor.image_to_change(&texture)?;
                floating.piece.clear_origin(image, None)
            });
            if let Err(why) = cleared {
                self.studio.area.mark(floating.before);
                self.log_once(why);
            }
        }
        self.refresh_texture(&texture);
    }
    fn image_to_change(&mut self, texture: &str) -> Result<&mut PaintImage, String> {
        let image = self.state.images.get_mut(texture);
        image.ok_or_else(|| "Textura ausente.".into())
    }
    /// Gives the piece up once its texture left the project, or the document has other pixels
    /// for it: the Console then says `changed`. True while it floats on.
    pub(crate) fn check_paint_piece(&mut self, changed: &str) -> bool {
        let Some(floating) = &self.studio.floating else {
            return false;
        };
        let texture = floating.texture.clone();
        let there = self.state.project.asset(&texture).is_some();
        if there {
            // Out of the memory it is read again: only an image as saved ever leaves it.
            self.ensure_texture(&texture);
        }
        let floating = self.studio.floating.as_mut();
        if there && floating.is_some_and(|floating| floating.holds(&self.state.images)) {
            return true;
        }
        self.give_up_paint_piece();
        self.log(if there { changed } else { TEXTURE_GONE });
        false
    }
    /// Lands the piece once the tool, the tab, the selected object or its texture is not the one
    /// it was born with, and gives it up when its image changed under it.
    pub(super) fn follow_paint_piece(&mut self) {
        if !self.check_paint_piece(FILE_CHANGED) {
            return;
        }
        let stays = self.studio.floating.as_ref().is_some_and(|floating| {
            self.painting_shown()
                && self.studio.tool == PaintTool::Area
                && self.selected.as_ref() == Some(&floating.entity)
                && self.texture_id().as_ref() == Some(&floating.texture)
        });
        if !stays {
            self.land_paint_piece();
        }
    }
    /// The person's undo, or redo, with a piece: the first gives it up and the second waits for
    /// it to end, which the status line then says. True when there was one: that press, with its
    /// repeats, does nothing to the document.
    pub(crate) fn undo_paint_piece(&mut self, redo: bool) -> bool {
        if self.studio.floating.is_none() {
            return false;
        }
        self.studio.undo_held = true;
        if !redo {
            self.give_up_paint_piece();
        }
        let now = self.egui_context().input(|i| i.time);
        if let Some(floating) = &mut self.studio.floating {
            floating.redo_asked = Some(now);
        }
        true
    }
    /// Takes the notice of a redo that waits off the status line: at the next press of a key or
    /// of a button, or after [`REDO_NOTICE`].
    pub(super) fn follow_redo_notice(&mut self, ctx: &egui::Context) {
        let Some(floating) = &mut self.studio.floating else {
            return;
        };
        let Some(asked) = floating.redo_asked else {
            return;
        };
        let (now, pressed) = ctx.input(|i| (i.time, i.events.iter().any(is_press)));
        let left = asked + REDO_NOTICE - now;
        if pressed || left <= 0. {
            floating.redo_asked = None;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
    }
}

/// Whether the person pressed a key or a button. The repeats of a key held do not count, and the
/// keys of the clipboard arrive only as what they ask.
fn is_press(event: &Event) -> bool {
    matches!(
        event,
        Event::PointerButton { pressed: true, .. }
            | Event::Key {
                pressed: true,
                repeat: false,
                ..
            }
            | Event::Copy
            | Event::Cut
            | Event::Paste(_)
    )
}

#[cfg(test)]
impl Editor {
    /// Where the piece is, its size, and whether it was lifted.
    pub(crate) fn qa_paint_piece(&self) -> Option<([i64; 2], [u32; 2], bool)> {
        let floating = self.studio.floating.as_ref()?;
        Some((floating.at, floating.piece.size(), floating.lifted))
    }
}
