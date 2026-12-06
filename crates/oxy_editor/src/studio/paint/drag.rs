//! The drag of the tools that draw from one point of the texture to another (Formas): a preview
//! redrawn every frame on the image itself, so the panel and the piece show it by the path a
//! stroke takes, and kept as one step of the undo when the button goes up. The core draws
//! ([`GesturePreview`] and `PaintImage::shape`); this module follows the pointer and the history.
//!
//! The rule of the history: no step ever holds a drag halfway. What the drag draws on is its
//! [`Place`] (the tool, the scene, the piece and the texture); on any other, or when something
//! else is about to change the document (an undo, an agent's batch, a texture of another size, a
//! test, another project), the drag is given up and its pixels go back first
//! ([`Editor::cancel_paint_drag`]). Only a save lets it go on: closing a step takes the preview
//! away ([`Editor::hide_paint_drag`]) and the next frame draws it again. A button still held
//! after a drag was given up does nothing until it goes up.
use super::{Canvas, LockedPixels, RING, RING_SHADOW, zoom};
use crate::app::Editor;
use crate::studio::PaintTool;
use egui::{Key, Modifiers, Pos2, Rect, Ui};
use oxy_core::{
    document::Id,
    painting::{GesturePreview, PaintImage, PixelBox, PixelMask, Shape},
    texture_cache::TextureCache,
};

/// The name of the step a shape leaves in the undo.
const SHAPE_STEP: &str = "Desenhar forma";

impl PaintTool {
    /// Whether the tool draws from one point of the texture to another, only in its panel.
    pub(super) fn drags(self) -> bool {
        self == Self::Shapes
    }
}

/// What a drag draws on. A drag whose place is no longer the one on screen ends.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    tool: PaintTool,
    scene: Id,
    piece: Id,
    texture: Id,
    /// The size of the image, in pixels.
    size: [u32; 2],
}

/// What one frame of a drag lays on the image.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mark {
    Shape {
        shape: Shape,
        color: [u8; 4],
        opacity: f32,
    },
}

impl Mark {
    /// The box it draws in.
    fn area(&self) -> PixelBox {
        match self {
            Self::Shape { shape, .. } => shape.area,
        }
    }
    fn draw(&self, image: &mut PaintImage, clip: Option<&PixelMask>) -> Result<bool, String> {
        match self {
            Self::Shape {
                shape,
                color,
                opacity,
            } => image.shape(shape, *color, *opacity, clip),
        }
    }
}

/// A drag in progress.
pub(crate) struct PaintDrag {
    place: Place,
    preview: GesturePreview,
    /// The pixels painting is held to, as the press found them.
    clip: Option<LockedPixels>,
    /// The pixel of the press, on the image, and the one under the pointer, which may be past
    /// it. Pixels and not points of the screen: the zoom and the pan may change under the drag.
    from: [i64; 2],
    to: [i64; 2],
    /// What the image shows of the drag.
    mark: Option<Mark>,
    /// A step of the history closed under the drag and took its preview away.
    hidden: bool,
}

impl PaintDrag {
    fn begin(
        images: &TextureCache,
        place: Place,
        from: [i64; 2],
        clip: Option<LockedPixels>,
    ) -> Result<Self, String> {
        Ok(Self {
            preview: GesturePreview::begin(images, &place.texture)?,
            place,
            clip,
            from,
            to: from,
            mark: None,
            hidden: false,
        })
    }
    /// Draws `mark` in place of what the last frame drew. Answers whether the image may have
    /// changed: a pointer that rests on its pixel costs nothing.
    fn show(&mut self, images: &mut TextureCache, mark: Mark) -> Result<bool, String> {
        if self.mark == Some(mark) {
            return Ok(false);
        }
        self.mark = None;
        let clip = self.clip.as_deref();
        self.preview
            .show(images, Some(mark.area()), |image| mark.draw(image, clip))?;
        self.mark = Some(mark);
        Ok(true)
    }
    /// Takes the preview away while a step of the history closes.
    fn hide(&mut self, images: &mut TextureCache) -> Result<(), String> {
        self.mark = None;
        self.hidden = true;
        self.preview.hide(images)
    }
    /// Whether the image is still the one the drag began on. Only a step that closed under the
    /// drag lets anything else in (a save reads the files changed outside OXY), so the pixels
    /// are compared once after each.
    fn holds(&mut self, images: &TextureCache) -> bool {
        !std::mem::take(&mut self.hidden)
            || images.get(&self.place.texture) == Some(self.preview.start())
    }
    /// How many pixels across and down what it draws is.
    pub(super) fn extent(&self) -> Option<[u32; 2]> {
        let area = self.mark?.area();
        Some([area.width(), area.height()])
    }
    /// The guide line over the image drawn in `rect`: around the box of a shape.
    pub(super) fn draw_guide(&self, painter: &egui::Painter, rect: Rect) {
        let Some(Mark::Shape { shape, .. }) = self.mark else {
            return;
        };
        let around = box_on_screen(rect, shape.area, self.place.size);
        for stroke in [RING_SHADOW, RING] {
            painter.rect_stroke(around, 0., stroke, egui::StrokeKind::Middle);
        }
    }
}

/// Where the pixels of `area` are on the screen, for an image of `size` drawn in `rect`.
fn box_on_screen(rect: Rect, area: PixelBox, size: [u32; 2]) -> Rect {
    let corner = |pixel: [u32; 2]| {
        zoom::position_of(
            rect,
            [0, 1].map(|axis| pixel[axis] as f32 / size[axis].max(1) as f32),
        )
    };
    let end = area.max().map(|last| last.saturating_add(1));
    Rect::from_min_max(corner(area.min()), corner(end))
}

/// The pixel of an image of `size`, drawn in `rect`, under the point `at` of the screen. Past
/// the image when the point is.
fn pixel_at(rect: Rect, size: [u32; 2], at: Pos2) -> [i64; 2] {
    let uv = zoom::uv_at(rect, at);
    [0, 1].map(|axis| (uv[axis] * size[axis] as f32).floor() as i64)
}

/// The pixel of an image of `size` nearest to `pixel`.
fn on_image(pixel: [i64; 2], size: [u32; 2]) -> [i64; 2] {
    [0, 1].map(|axis| pixel[axis].clamp(0, i64::from(size[axis].max(1)) - 1))
}

/// The box of a shape dragged from the pixel `from` to `to` on an image of `size`: both corners
/// included, cut by the image. With `square`, as wide as it is tall: it grows from the first
/// corner with the longer side of the drag, as far as the image goes.
fn shape_box(from: [i64; 2], to: [i64; 2], size: [u32; 2], square: bool) -> PixelBox {
    let from = on_image(from, size);
    let mut end = on_image(to, size);
    if square {
        let by = [0, 1].map(|axis: usize| to[axis].saturating_sub(from[axis]));
        let last = on_image([i64::MAX; 2], size);
        // How far the box may go along each side, the way the drag goes.
        let room = [0, 1].map(|axis: usize| {
            if by[axis] < 0 {
                from[axis]
            } else {
                last[axis] - from[axis]
            }
        });
        let longer = by[0].saturating_abs().max(by[1].saturating_abs());
        let side = longer.min(room[0]).min(room[1]);
        end = [0, 1].map(|axis: usize| from[axis] + if by[axis] < 0 { -side } else { side });
    }
    PixelBox::new(from.map(|at| at as u32), end.map(|at| at as u32))
}

/// Takes Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y from this frame's keys; true when one was pressed.
fn take_undo_keys(input: &mut egui::InputState) -> bool {
    input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
        | input.consume_key(Modifiers::COMMAND, Key::Z)
        | input.consume_key(Modifiers::COMMAND, Key::Y)
}

/// Drops the repeats of Z and Y, the keys of the undo; false once both are up.
fn drop_undo_repeats(input: &mut egui::InputState) -> bool {
    input.events.retain(|event| {
        !matches!(
            event,
            egui::Event::Key {
                key: Key::Z | Key::Y,
                pressed: true,
                repeat: true,
                ..
            }
        )
    });
    input.key_down(Key::Z) || input.key_down(Key::Y)
}

impl Editor {
    /// Gives up the drag of a shape in progress: its pixels go back as they were and nothing
    /// reaches the undo. True when there was one.
    pub(crate) fn cancel_paint_drag(&mut self) -> bool {
        let Some(drag) = self.studio.drag.take() else {
            return false;
        };
        // Refused only when the image is gone or of another size: there is nothing to put back.
        let _ = drag.preview.give_up(&mut self.state.images);
        // The button still held does nothing, with this tool or another.
        self.studio.stroke_blocked = true;
        self.refresh_texture(&drag.place.texture);
        true
    }
    /// Takes the preview of a drag off the image before a step of the history closes, so the
    /// step (and the file, when it is a save) holds none of it. The drag goes on: its next
    /// frame draws again.
    pub(crate) fn hide_paint_drag(&mut self) {
        if let Some(drag) = &mut self.studio.drag {
            let _ = drag.hide(&mut self.state.images);
        }
    }
    /// What a drag of the tool in use would draw on now; none when the Pintura tab is not on
    /// screen or has no image.
    fn paint_place(&self) -> Option<Place> {
        let texture = self.texture_id().filter(|_| self.painting_shown())?;
        let image = self.state.images.get(&texture)?;
        Some(Place {
            tool: self.studio.tool,
            scene: self.scene_id.clone(),
            piece: self.selected.clone()?,
            size: image.size(),
            texture,
        })
    }
    /// Gives the drag up when the tool, the tab, the scene, the piece or the image under it is
    /// another, or the image changed while a save had the preview off.
    fn follow_paint_drag(&mut self) {
        if self.studio.drag.is_none() {
            return;
        }
        let place = self.paint_place();
        let images = &self.state.images;
        let holds = self
            .studio
            .drag
            .as_mut()
            .is_some_and(|drag| Some(&drag.place) == place.as_ref() && drag.holds(images));
        if !holds {
            self.cancel_paint_drag();
        }
    }
    /// What this frame's keys and focus do to a drag, before any of them reaches the rest of the
    /// editor: Esc, the undo keys and the window losing the focus give it up. The undo keys are
    /// taken with their repeats, so that press undoes nothing else. `escape` is whether Esc was
    /// pressed. True when the drag ended by one of them.
    pub(crate) fn paint_drag_keys(&mut self, ctx: &egui::Context, escape: bool) -> bool {
        if self.studio.undo_held {
            self.studio.undo_held = ctx.input_mut(drop_undo_repeats);
        }
        self.follow_paint_drag();
        if self.studio.drag.is_none() {
            return false;
        }
        let undo = ctx.input_mut(take_undo_keys);
        self.studio.undo_held |= undo;
        // The panel takes the release; a drag it did not see end has no button any more.
        let lost =
            ctx.input(|i| !i.focused || !i.pointer.primary_down() && !i.pointer.primary_released());
        (escape || undo || lost) && self.cancel_paint_drag()
    }
    /// A frame of a tool that drags, over its image: `press` is where the button went down on
    /// it.
    pub(super) fn drag_on_panel(&mut self, ui: &Ui, canvas: &Canvas, press: Option<Pos2>) {
        self.follow_paint_drag();
        if let Some(at) = press {
            // One whose release came in this same frame is done, as it was last drawn.
            self.studio.drag = None;
            self.begin_paint_drag(canvas, at);
        }
        let Some(mut drag) = self.studio.drag.take() else {
            return;
        };
        let (pointer, down, shift) = ui.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.primary_down(),
                i.modifiers.shift,
            )
        });
        if let Some(at) = pointer {
            drag.to = pixel_at(canvas.rect, canvas.size, at);
        }
        let mark = self.paint_mark(&drag, shift);
        if drag.mark.is_none() {
            // Nothing of it is on the image: it begins, or goes on after a save closed its
            // step. What it draws is in a step of its own either way.
            self.begin_gesture_step(SHAPE_STEP);
        }
        match drag.show(&mut self.state.images, mark) {
            Ok(true) => self.refresh_texture(&drag.place.texture),
            Ok(false) => {}
            Err(why) => {
                self.log_once(why);
                self.studio.drag = Some(drag);
                self.cancel_paint_drag();
                return;
            }
        }
        // With the button up the last frame stays, and the step of the gesture closes with it.
        if down {
            self.studio.drag = Some(drag);
        }
    }
    /// The button went down at `at`, on the image: the drag begins.
    fn begin_paint_drag(&mut self, canvas: &Canvas, at: Pos2) {
        let Some(place) = self.paint_place() else {
            return;
        };
        if self.shared_texture_waits(&place.texture) {
            return;
        }
        let Some(clip) = self.locked_pixels(&place.texture) else {
            return;
        };
        // The right and bottom edges of the image are still on it.
        let from = on_image(pixel_at(canvas.rect, canvas.size, at), canvas.size);
        match PaintDrag::begin(&self.state.images, place, from, clip) {
            Ok(drag) => self.studio.drag = Some(drag),
            Err(why) => self.log_once(why),
        }
    }
    /// What `drag` lays on the image where it is, with Shift held or not.
    fn paint_mark(&self, drag: &PaintDrag, shift: bool) -> Mark {
        let options = &self.studio.options;
        let kept = options.kept;
        Mark::Shape {
            shape: Shape {
                kind: kept.shape,
                area: shape_box(drag.from, drag.to, drag.place.size, shift),
                outline: kept.outline.then_some(kept.thickness.max(1)),
            },
            color: self.studio.color,
            opacity: options.opacity.clamp(0., 1.),
        }
    }
}

#[cfg(test)]
mod tests;
