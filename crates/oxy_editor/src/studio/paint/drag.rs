//! The drag of the tools that go from one point of the texture to another: Formas, Gradiente
//! and Selecionar área. The first two draw a preview, redrawn every frame on the image itself, so
//! the panel and the piece show it by the path a stroke takes, and kept as one step of the undo
//! when the button goes up. The core draws ([`GesturePreview`], `PaintImage::shape` and
//! `PaintImage::gradient`); this module follows the pointer and the history.
//!
//! The rule of the history: no step ever holds a drag halfway. What the drag draws on is its
//! [`Place`] (the tool, the scene, the piece and the texture); on any other, or when something
//! else is about to change the document (an undo, an agent's batch, a texture of another size, a
//! test, another project), the drag is given up and its pixels go back first
//! ([`Editor::cancel_paint_drag`]). Only a save lets it go on: closing a step takes the preview
//! away ([`Editor::hide_paint_drag`]) and the next frame draws it again. A save that has to ask
//! for a folder gives it up, for the window of the system takes the button. A button still held
//! after a drag was given up does nothing until it goes up.
//!
//! The rectangle of Selecionar área is no pixel of the image: its drag has no preview and no
//! step, and begins and is given up as the others. The area of before stays until the button
//! goes up; a click, with no drag, outside that area lets go of it.
//!
//! A press inside the area moves its pixels instead, the floating piece of `floating`: the drag
//! only says where, and the piece is lifted once the pointer went far enough for a drag. What
//! ends that drag leaves the piece floating where it is, unless it was the piece that ended. A
//! press outside lands it first.
use super::shortcuts::{enter_pressed, take_enter};
use super::{Canvas, LockedPixels, RING, RING_SHADOW, fill, zoom};
use crate::app::Editor;
use crate::studio::PaintTool;
use crate::widgets;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Ui};
use oxy_core::{
    document::Id,
    painting::{
        GesturePreview, Gradient, PaintImage, PixelBox, PixelMask, Shape, mask::piece_mask,
    },
    texture_cache::TextureCache,
};

/// The radius of the ring where a gradient starts, in points of the screen.
const START_RING: f32 = 4.;

impl PaintTool {
    /// Whether the tool goes from one point of the texture to another, only in its panel.
    pub(super) fn drags(self) -> bool {
        matches!(self, Self::Gradient | Self::Shapes | Self::Area)
    }
    /// The name of the step its drag leaves in the undo.
    fn drag_step(self) -> &'static str {
        if self == Self::Gradient {
            "Pintar gradiente"
        } else {
            "Desenhar forma"
        }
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
    /// `reach` is the box of the pixels it paints.
    Gradient { gradient: Gradient, reach: PixelBox },
    /// The rectangle of Selecionar área, which lays nothing.
    Area(PixelBox),
}

impl Mark {
    /// The box it draws in; none for a gradient that ends where it starts, which paints nothing.
    fn area(&self) -> Option<PixelBox> {
        match self {
            Self::Shape { shape, .. } => Some(shape.area),
            Self::Gradient { gradient, reach } => (gradient.from != gradient.to).then_some(*reach),
            Self::Area(_) => None,
        }
    }
    fn draw(&self, image: &mut PaintImage, clip: Option<&PixelMask>) -> Result<bool, String> {
        match self {
            Self::Shape {
                shape,
                color,
                opacity,
            } => image.shape(shape, *color, *opacity, clip),
            Self::Gradient { gradient, .. } => image.gradient(gradient, clip),
            Self::Area(_) => Ok(false),
        }
    }
}

/// A drag in progress.
pub(crate) struct PaintDrag {
    place: Place,
    /// None for Selecionar área, which changes no pixel.
    preview: Option<GesturePreview>,
    /// The pixels painting is held to, as the press found them, and the box around them: the
    /// whole image when it is not held.
    clip: Option<LockedPixels>,
    reach: PixelBox,
    /// The pixel of the press, on the image, and the one under the pointer, which may be past
    /// it. Pixels and not points of the screen: the zoom and the pan may change under the drag.
    /// Selecionar área may begin past the image too.
    from: [i64; 2],
    to: [i64; 2],
    /// The point of the screen of the press, and whether the pointer went far enough from it
    /// for a drag and not a click.
    pressed: Pos2,
    moved: bool,
    /// With Selecionar área, a press inside the area: the pixel held, counted from the top-left
    /// one of the piece. The drag moves the piece, and draws no rectangle.
    grab: Option<[i64; 2]>,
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
        pressed: Pos2,
        clip: Option<LockedPixels>,
    ) -> Result<Self, String> {
        let bounds = clip.as_deref().and_then(PixelMask::bounds);
        let paints = place.tool != PaintTool::Area;
        Ok(Self {
            preview: paints
                .then(|| GesturePreview::begin(images, &place.texture))
                .transpose()?,
            reach: bounds.map_or(PixelBox::image(place.size), |[left, top, right, bottom]| {
                PixelBox::new([left, top], [right, bottom])
            }),
            place,
            clip,
            from,
            to: from,
            pressed,
            moved: false,
            grab: None,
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
        if let Some(preview) = &mut self.preview {
            preview.show(images, mark.area(), |image| mark.draw(image, clip))?;
        }
        self.mark = Some(mark);
        Ok(self.preview.is_some())
    }
    /// Takes the preview away while a step of the history closes.
    fn hide(&mut self, images: &mut TextureCache) -> Result<(), String> {
        let Some(preview) = &mut self.preview else {
            return Ok(());
        };
        self.mark = None;
        self.hidden = true;
        preview.hide(images)
    }
    /// Whether the image is still the one the drag began on. Only a step that closed under the
    /// drag lets anything else in (a save reads the files changed outside OXY), so the pixels
    /// are compared once after each.
    fn holds(&mut self, images: &TextureCache) -> bool {
        let hidden = std::mem::take(&mut self.hidden);
        self.preview.as_ref().is_none_or(|preview| {
            !hidden || images.get(&self.place.texture) == Some(preview.start())
        })
    }
    /// Whether it moves the pixels of the area.
    pub(super) fn moves(&self) -> bool {
        self.grab.is_some()
    }
    /// The rectangle Selecionar área is drawing, once it is a drag and not a click.
    pub(super) fn marking(&self) -> Option<PixelBox> {
        match self.mark {
            Some(Mark::Area(pixels)) => Some(pixels),
            _ => None,
        }
    }
    /// How many pixels across and down it goes: the box of a shape or of an area, or from the
    /// first pixel of a gradient to the last.
    pub(super) fn extent(&self) -> Option<[u32; 2]> {
        Some(match self.mark? {
            Mark::Shape { shape, .. } => [shape.area.width(), shape.area.height()],
            Mark::Area(pixels) => [pixels.width(), pixels.height()],
            Mark::Gradient { gradient, .. } => [0, 1].map(|axis: usize| {
                let by = gradient.to[axis].abs_diff(gradient.from[axis]);
                u32::try_from(by).unwrap_or(u32::MAX).saturating_add(1)
            }),
        })
    }
    /// The guide line over the image drawn in `rect`: around the box of a shape, or from the
    /// middle of the first pixel of a gradient, in a ring, to the middle of the last.
    pub(super) fn draw_guide(&self, painter: &egui::Painter, rect: Rect) {
        let size = self.place.size;
        match self.mark {
            Some(Mark::Shape { shape, .. }) => {
                let around = box_on_screen(rect, shape.area, size);
                for stroke in [RING_SHADOW, RING] {
                    painter.rect_stroke(around, 0., stroke, egui::StrokeKind::Middle);
                }
            }
            Some(Mark::Gradient { gradient, .. }) => {
                let [from, to] = [gradient.from, gradient.to].map(|pixel| {
                    let uv =
                        [0, 1].map(|axis| (pixel[axis] as f32 + 0.5) / size[axis].max(1) as f32);
                    zoom::position_of(rect, uv)
                });
                for stroke in [RING_SHADOW, RING] {
                    painter.line_segment([from, to], stroke);
                    painter.circle_stroke(from, START_RING, stroke);
                }
            }
            // The ants go around an area.
            Some(Mark::Area(_)) | None => {}
        }
    }
}

/// Where the pixels of `area` are on the screen, for an image of `size` drawn in `rect`.
pub(super) fn box_on_screen(rect: Rect, area: PixelBox, size: [u32; 2]) -> Rect {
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
    // Through i32, so that the distance between two pixels never overflows.
    [0, 1].map(|axis| i64::from((uv[axis] * size[axis] as f32).floor() as i32))
}

/// The pixel of an image of `size` nearest to `pixel`.
fn on_image(pixel: [i64; 2], size: [u32; 2]) -> [i64; 2] {
    [0, 1].map(|axis| pixel[axis].clamp(0, i64::from(size[axis].max(1)) - 1))
}

/// [`pixel_at`], as a press at `at` takes it: the right and bottom edges of the image are still
/// on it.
pub(super) fn pressed_pixel(rect: Rect, size: [u32; 2], at: Pos2) -> [i64; 2] {
    let pixel = pixel_at(rect, size, at);
    if rect.contains(at) {
        on_image(pixel, size)
    } else {
        pixel
    }
}

/// Whether the box from the pixel `from` to `to` has any pixel of an image of `size`.
fn touches(from: [i64; 2], to: [i64; 2], size: [u32; 2]) -> bool {
    [0, 1].into_iter().all(|axis: usize| {
        from[axis].max(to[axis]) >= 0 && from[axis].min(to[axis]) < i64::from(size[axis])
    })
}

/// The box of a shape, or of an area, dragged from the pixel `from` to `to` on an image of
/// `size`: both corners included, kept inside the image. With `square`, as wide as it is tall:
/// it grows from the first corner with the longer side of the drag, as far as the image goes. A
/// drag straight along a row or a column grows right or down, or to the side with more room when
/// it does not fit there.
fn shape_box(from: [i64; 2], to: [i64; 2], size: [u32; 2], square: bool) -> PixelBox {
    let from = on_image(from, size);
    let mut end = on_image(to, size);
    if square {
        let by = [0, 1].map(|axis: usize| to[axis].saturating_sub(from[axis]));
        let last = on_image([i64::MAX; 2], size);
        let longer = by[0].saturating_abs().max(by[1].saturating_abs());
        // Whether the box grows left, or up, and how far it may go that way.
        let back = [0, 1].map(|axis: usize| {
            let ahead = last[axis] - from[axis];
            by[axis] < 0 || by[axis] == 0 && ahead < longer.min(from[axis])
        });
        let room = [0, 1].map(|axis: usize| {
            if back[axis] {
                from[axis]
            } else {
                last[axis] - from[axis]
            }
        });
        let side = longer.min(room[0]).min(room[1]);
        end = [0, 1].map(|axis: usize| from[axis] + if back[axis] { -side } else { side });
    }
    PixelBox::new(from.map(|at| at as u32), end.map(|at| at as u32))
}

/// The end of a gradient from the pixel `from` to `to`, at the nearest angle of 45°: along the
/// row, the column or the exact diagonal of `from`, where `to` falls on it.
fn snapped(from: [i64; 2], to: [i64; 2]) -> [i64; 2] {
    let by = [to[0] - from[0], to[1] - from[1]];
    let [across, down] = by.map(i64::abs);
    // Each angle takes half of 45° at both of its sides.
    let half = std::f64::consts::FRAC_PI_8.tan();
    if (down as f64) < across as f64 * half {
        [to[0], from[1]]
    } else if (across as f64) < down as f64 * half {
        [from[0], to[1]]
    } else {
        let side = (across + down + 1) / 2;
        [0, 1].map(|axis: usize| from[axis] + by[axis].signum() * side)
    }
}

/// Where the primary button first goes up in `events`, and whether Shift was held then. A slow
/// frame may hold what the hand did after it.
fn release(events: &[Event]) -> Option<(Pos2, bool)> {
    events.iter().find_map(|event| match event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers,
        } => Some((*pos, modifiers.shift)),
        _ => None,
    })
}

/// Whether a drag of before this frame has no button any more and nobody saw it go up: the
/// window lost the focus, for the whole frame or only in the middle of it (a window of the
/// system that came and went), or the button goes down again. What comes after its release
/// does not count.
fn button_lost(input: &egui::InputState) -> bool {
    let first = input.events.iter().find_map(|event| match event {
        Event::PointerButton {
            button: PointerButton::Primary,
            pressed,
            ..
        } => Some(*pressed),
        Event::WindowFocused(false) => Some(true),
        _ => None,
    });
    first.unwrap_or(!input.focused || !input.pointer.primary_down())
}

/// Takes Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y from this frame's keys: whether the undo was pressed,
/// and whether the redo was.
fn take_undo_keys(input: &mut egui::InputState) -> [bool; 2] {
    let redo = input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    let undo = input.consume_key(Modifiers::COMMAND, Key::Z);
    [undo, input.consume_key(Modifiers::COMMAND, Key::Y) || redo]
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
    /// Gives up the drag in progress: its pixels go back as they were and nothing
    /// reaches the undo. True when there was one.
    pub(crate) fn cancel_paint_drag(&mut self) -> bool {
        let Some(drag) = self.studio.drag.take() else {
            return false;
        };
        // The button still held does nothing, with this tool or another.
        self.studio.stroke_blocked = true;
        if let Some(preview) = drag.preview {
            // Refused only when the image is gone or of another size: there is nothing to put
            // back.
            let _ = preview.give_up(&mut self.state.images);
            self.refresh_texture(&drag.place.texture);
        }
        true
    }
    /// Whether a shape, a gradient or an area is being dragged.
    pub(crate) fn paint_dragging(&self) -> bool {
        self.studio.drag.is_some()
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
    /// editor: Esc, the undo keys and the window losing the focus give it up. Its empty step
    /// closes too, so an edit made with the button still held does not take its name. The undo
    /// keys are taken with their repeats, so that press undoes nothing else. `escape` is whether
    /// Esc was pressed. True when the drag ended by one of them. A drag that moves a floating
    /// piece has keys of its own ([`Self::moving_piece_keys`]).
    pub(crate) fn paint_drag_keys(&mut self, ctx: &egui::Context, escape: bool) -> bool {
        self.follow_redo_notice(ctx);
        if self.studio.undo_held {
            self.studio.undo_held = ctx.input_mut(drop_undo_repeats);
        }
        self.follow_paint_drag();
        if self.studio.drag.is_none() {
            return false;
        }
        if self.paint_piece_floats() {
            return self.moving_piece_keys(ctx);
        }
        let undo = ctx.input_mut(take_undo_keys).contains(&true);
        self.studio.undo_held |= undo;
        // The panel takes the release.
        let ended = escape || undo || ctx.input(button_lost);
        if ended {
            self.end_paint_drag();
        }
        ended
    }
    /// [`Self::paint_drag_keys`] with the button moving a floating piece: Esc and the undo give
    /// the piece up and Enter lands it where it is; the button still held then does nothing. The
    /// redo only says that it waits, and the move goes on. Losing the focus stops the move, and
    /// the piece floats on.
    fn moving_piece_keys(&mut self, ctx: &egui::Context) -> bool {
        let [undo, redo] = ctx.input_mut(take_undo_keys);
        // An Esc held since before the drag was for something else.
        let escape = ctx.input(|i| widgets::pressed_once(i, Key::Escape));
        if undo {
            self.undo_paint_piece(false);
        } else if escape {
            self.give_up_paint_piece();
        } else if ctx.input(enter_pressed) {
            ctx.input_mut(take_enter);
            self.land_paint_piece();
        } else {
            if redo {
                self.undo_paint_piece(true);
            }
            if !ctx.input(button_lost) {
                return false;
            }
            self.cancel_paint_drag();
        }
        true
    }
    /// A frame of the drag in progress, over its image: it follows the pointer, or ends where
    /// the button went up.
    pub(super) fn move_paint_drag(&mut self, ui: &Ui, canvas: &Canvas) {
        self.follow_paint_drag();
        let end = ui.input(|i| release(&i.events));
        self.draw_paint_drag(ui, canvas, end);
    }
    /// The button went down at `at`, on the panel, with a tool that drags.
    pub(super) fn press_paint_drag(&mut self, ui: &Ui, canvas: &Canvas, at: Pos2) {
        self.begin_paint_drag(canvas, at);
        // A click may end in the same frame. A release of before the press is of another drag.
        let end = ui.input(|i| {
            let press = i.events.iter().position(|event| {
                matches!(event, Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                } if *pos == at)
            });
            release(&i.events[press.unwrap_or(0)..])
        });
        self.draw_paint_drag(ui, canvas, end);
    }
    /// Draws the drag up to the pointer, or up to its `end`: where the button went up, and
    /// whether Shift was held then.
    fn draw_paint_drag(&mut self, ui: &Ui, canvas: &Canvas, end: Option<(Pos2, bool)>) {
        let Some(mut drag) = self.studio.drag.take() else {
            return;
        };
        let (pointer, shift) = match end {
            Some((at, shift)) => (Some(at), shift),
            None => ui.input(|i| (i.pointer.latest_pos(), i.modifiers.shift)),
        };
        if let Some(at) = pointer {
            drag.to = pixel_at(canvas.rect, canvas.size, at);
            // As far as egui lets the pointer go in a click.
            let click = ui.ctx().options(|o| o.input_options.max_click_dist);
            drag.moved |= at.distance(drag.pressed) >= click;
        }
        if drag.place.tool == PaintTool::Area {
            let over = end.is_some();
            if over {
                // The ants of this frame are already drawn.
                ui.ctx().request_repaint();
            }
            return self.move_area_drag(drag, shift, over);
        }
        let mark = self.paint_mark(&drag, shift);
        if drag.mark.is_none() {
            // Nothing of it is on the image: it begins, or goes on after a save closed its
            // step. What it draws is in a step of its own either way.
            self.begin_gesture_step(drag.place.tool.drag_step());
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
        // With the button up what it drew stays, and the step of the gesture closes with it.
        if end.is_none() {
            self.studio.drag = Some(drag);
        }
    }
    /// A frame of the drag of Selecionar área. From inside the area the piece follows the
    /// pointer, and with the button up (`over`) it floats on. From outside the rectangle is then
    /// the area, or the click lets go of the one there is.
    fn move_area_drag(&mut self, mut drag: PaintDrag, shift: bool, over: bool) {
        let (from, to, size) = (drag.from, drag.to, drag.place.size);
        if let Some(grab) = drag.grab {
            let moved = drag.moved;
            if !over {
                self.studio.drag = Some(drag);
            }
            if moved && !self.move_paint_piece([to[0] - grab[0], to[1] - grab[1]]) {
                // There is nothing to move any more.
                self.cancel_paint_drag();
            }
            return;
        }
        drag.mark = (drag.moved && touches(from, to, size))
            .then(|| Mark::Area(shape_box(from, to, size, shift)));
        if !over {
            self.studio.drag = Some(drag);
        } else if let Some(pixels) = drag.marking() {
            self.mark_paint_area(pixels);
        } else if !drag.moved {
            self.drop_paint_area();
        }
    }
    /// The button went down at `at`, on the image, or beside it with Selecionar área: the drag
    /// begins.
    fn begin_paint_drag(&mut self, canvas: &Canvas, at: Pos2) {
        let Some(place) = self.paint_place() else {
            return;
        };
        if self.shared_texture_waits(&place.texture) {
            return;
        }
        // Made once, here: the frames of the drag only read it.
        let clip = if place.tool == PaintTool::Area {
            Some(None)
        } else if place.tool == PaintTool::Gradient {
            match self.gradient_pixels(&place, zoom::uv_at(canvas.rect, at)) {
                // Faces the area does not reach are as no face: it paints nothing there.
                Ok(Some(pixels)) => self
                    .hold_to_area(Some(pixels))
                    .filter(|clip| clip.as_ref().is_some_and(|clip| !clip.is_empty())),
                Ok(None) => return,
                Err(why) => return self.log_once(why),
            }
        } else {
            self.painting_clip(&place.texture)
        };
        let Some(clip) = clip else { return };
        let from = pressed_pixel(canvas.rect, canvas.size, at);
        let mut grab = None;
        if place.tool == PaintTool::Area {
            grab = self.grab_paint_area(from);
            if grab.is_none() {
                self.land_paint_piece();
            }
        }
        match PaintDrag::begin(&self.state.images, place, from, at, clip) {
            Ok(drag) => self.studio.drag = Some(PaintDrag { grab, ..drag }),
            Err(why) => self.log_once(why),
        }
    }
    /// The pixels a gradient that starts at the point `uv` of the image paints: the selected
    /// faces, when painting is locked to them; else the whole piece, or the face under `uv`, the
    /// one Preencher would fill. None beside every face: it paints nothing there, as Preencher.
    /// An image of the interface has no faces and shows every pixel.
    fn gradient_pixels(
        &mut self,
        place: &Place,
        uv: [f32; 2],
    ) -> Result<Option<LockedPixels>, String> {
        let piece = self.scene().entity(&place.piece);
        if piece.is_some_and(|piece| !piece.has_geometry()) {
            let whole = PixelBox::image(place.size).mask(place.size)?;
            return Ok(Some(whole.into()));
        }
        let Some(lock) = self.locked_pixels(&place.texture) else {
            return Ok(None);
        };
        let Ok(mesh) = self.model_source() else {
            return Ok(None);
        };
        let nearest = self.paints_nearest();
        let selected = self.mesh_components().ids.clone();
        let (mut mask, faces): (LockedPixels, _) = if let Some(lock) = lock {
            (lock, selected)
        } else if self.studio.options.kept.whole_piece {
            let mask = piece_mask(&mesh, place.size)?;
            return Ok((!mask.is_empty()).then(|| mask.into()));
        } else {
            let Some(face) = oxy_core::geometry::uv::pick(&mesh, uv.into(), &selected) else {
                return Ok(None);
            };
            let mask = fill::faces_mask(&mesh, &[face], place.size, nearest)?;
            (mask.into(), vec![face])
        };
        // The border a smooth filter adds around the faces may be of another piece.
        if !nearest && self.texture_uses(&place.texture) > 1 {
            fill::spare_other_pieces(
                std::sync::Arc::make_mut(&mut mask),
                &mesh,
                &faces,
                &self.state.project,
                &place.texture,
            )?;
        }
        Ok((!mask.is_empty()).then_some(mask))
    }
    /// What `drag` lays on the image where it is, with Shift held or not.
    fn paint_mark(&self, drag: &PaintDrag, shift: bool) -> Mark {
        let options = &self.studio.options;
        let kept = options.kept;
        if drag.place.tool == PaintTool::Gradient {
            let color = self.studio.color;
            let end = if kept.fade {
                // The same colour down to nothing: the core leaves there what there was.
                [color[0], color[1], color[2], 0]
            } else {
                self.studio.second
            };
            return Mark::Gradient {
                gradient: Gradient {
                    from: drag.from,
                    to: if shift {
                        snapped(drag.from, drag.to)
                    } else {
                        drag.to
                    },
                    colors: [color, end],
                    opacity: options.opacity.clamp(0., 1.),
                    bands: kept.banded.then_some(kept.bands),
                },
                reach: drag.reach,
            };
        }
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
