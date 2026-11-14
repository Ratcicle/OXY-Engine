//! The texture panel of the UV tab: the islands over the image, the selection with its box and
//! handles, and what the pointer does there. A press selects; a drag moves, scales, turns or
//! draws a selection box, shown while the button is held and applied when it goes up.
use super::gesture::{self, Change, Handle, TransformBox};
use super::select::{self, Combine, Selected, UvMode};
use super::{MOVE, ROTATE, SCALE, Status, apply, overlap, status};
use crate::app::Editor;
use crate::studio::paint::{self, Canvas};
use crate::{icons, theme};
use egui::{Color32, Pos2, Rect, Stroke, Ui, Vec2};
use oxy_core::{
    document::{Entity, Id},
    geometry::{
        ComponentId, EditableMesh,
        uv::{self, UvCorner, UvRect, UvSelection},
    },
};
use std::sync::Arc;

/// How far from a point, in points of the screen, a press still takes it.
const POINT_REACH: f32 = 7.;
/// The dark edge around what is drawn over the image, so it reads on any painting.
const INK: Color32 = Color32::from_rgb(42, 45, 43);

/// What the button held on the image is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    /// Pressed on the selection: once the pointer goes far enough, the selection moves.
    Move,
    /// Pressed on a handle of the box.
    Handle(Handle),
    /// Pressed on empty image: a selection box.
    Select,
}
impl Drag {
    /// The step of the undo the drag makes.
    fn label(self) -> &'static str {
        match self {
            Self::Handle(Handle::Rotate) => ROTATE,
            Self::Handle(Handle::Scale(_)) => SCALE,
            Self::Move | Self::Select => MOVE,
        }
    }
}

/// What letting the button go without a drag does to the selection.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Click {
    /// The press already selected what it hit, or took a handle.
    Keep,
    /// These faces were under the press, and the selection waits for the release: alone they
    /// become the selection, and with Ctrl they leave it.
    Faces(Vec<ComponentId>),
    /// The same, for the corners of a point.
    Points(Vec<UvCorner>),
    /// Nothing was under the press: alone, it clears the selection.
    Empty,
}

/// What is under a press on the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Under {
    /// A handle of the box around the selection.
    Handle(Handle),
    /// An island, a face or a point, and whether all of it is selected already.
    Item {
        selected: bool,
    },
    Nothing,
}

/// What a press does, before the button goes up or the pointer goes far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Press {
    /// What a drag from here does.
    drag: Drag,
    /// How what is under the press joins the selection at once; none when the selection
    /// waits for the release.
    select: Option<Combine>,
    /// Whether a release without a drag still has the selection to change.
    waits: bool,
}

/// What a press on `under` does with the keys of `how` held, `inside` the box of the selection
/// or not.
///
/// A handle is dragged. Something selected is moved by a drag, and a click decides on it at
/// the release: alone it becomes the selection, with Ctrl it leaves it. Something not yet
/// selected is selected at once, alone or added (Ctrl adds like Shift: it takes out only what
/// is selected), and a drag moves it too; inside the box and with no key held it waits, since
/// a drag there moves what is selected. Empty image inside the box moves as well, and outside
/// it starts a selection box; a click on it clears the selection.
fn press(under: Under, inside: bool, how: Combine) -> Press {
    let (drag, select, waits) = match under {
        Under::Handle(handle) => (Drag::Handle(handle), None, false),
        Under::Item { selected: true } => (Drag::Move, None, true),
        Under::Item { selected: false } if inside && how == Combine::Replace => {
            (Drag::Move, None, true)
        }
        Under::Item { selected: false } if how == Combine::Toggle => {
            (Drag::Move, Some(Combine::Add), false)
        }
        Under::Item { selected: false } => (Drag::Move, Some(how), false),
        Under::Nothing if inside => (Drag::Move, None, true),
        Under::Nothing => (Drag::Select, None, true),
    };
    Press {
        drag,
        select,
        waits,
    }
}

/// The selection after a click whose press waited: on `target`, what was under it, or on
/// empty image. Nothing when the click leaves `current` as it is. Alone, the target becomes
/// the selection, and empty image clears it; Ctrl takes the target out, or adds what was
/// missing of it; Shift already has it.
fn clicked<T: Copy + PartialEq>(
    current: &[T],
    target: Option<&[T]>,
    how: Combine,
) -> Option<Vec<T>> {
    match (target, how) {
        (_, Combine::Add) | (None, Combine::Toggle) => None,
        (None, Combine::Replace) => Some(Vec::new()),
        (Some(target), how) => Some(select::combined(current, target, how)),
    }
}

/// A press on the image of the UV tab, until the button goes up.
pub(crate) struct Gesture {
    /// The piece the button went down on.
    pub(crate) piece: Id,
    drag: Drag,
    click: Click,
    /// What the keys held at the press ask of the selection.
    how: Combine,
    /// Where the button went down, on the image.
    press: glam::Vec2,
    /// The pointer went far enough from the press: this is a drag, not a click.
    dragging: bool,
    /// The edits waited when the button went down: the gesture only selects.
    locked: bool,
    edit: Option<Edit>,
}

/// A move, a scale or a turn in progress.
struct Edit {
    /// The piece when the drag began.
    before: EditableMesh,
    /// The same, as it is in the scene: what a cancelled live edit goes back to.
    original: Entity,
    /// The corners that move, and the rectangle around them when the drag began.
    moved: UvSelection,
    bounds: UvRect,
    /// The UVs reach the piece while the button is held, so the texture is seen sliding over
    /// it. With Mover a pintura junto they wait for the release, to go with the pixels.
    live: bool,
    /// The step of the undo of a live edit was begun.
    begun: bool,
    /// The piece as the drag leaves it; none while it changes nothing or is refused.
    result: Option<EditableMesh>,
    /// Why the core refuses where the pointer is.
    refused: Option<String>,
    /// The box as the drag leaves it, refused or not: its four corners in pixels of the image.
    outline: [Vec2; 4],
    /// The drag is a turn: the box is drawn turned, not around the new bounds.
    turned: bool,
}

/// The four corners of the rectangle between two opposite corners, clockwise from the top-left.
fn corners_of(a: Vec2, b: Vec2) -> [Vec2; 4] {
    let (min, max) = (a.min(b), a.max(b));
    [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)]
}

/// The corners of the rectangle from `min` to `max` turned by `angle` radians, clockwise on the
/// screen, around its middle: the box the round handle draws.
fn turned_corners(min: Vec2, max: Vec2, angle: f32) -> [Vec2; 4] {
    let center = (min + max) * 0.5;
    let (sin, cos) = angle.sin_cos();
    corners_of(min, max).map(|corner| {
        let from = corner - center;
        center + Vec2::new(from.x * cos - from.y * sin, from.x * sin + from.y * cos)
    })
}

impl Editor {
    /// Lets go of what the button held on the image was doing, as Esc and Ctrl+Z ask: a live
    /// edit goes back to the piece as it was, and nothing reaches the undo. True when there
    /// was a gesture.
    pub(crate) fn cancel_uv_gesture(&mut self) -> bool {
        let Some(gesture) = self.studio.uv.gesture.take() else {
            return false;
        };
        if let Some(edit) = gesture.edit {
            self.uv_restore(&gesture.piece, &edit);
        }
        true
    }
    /// Puts the piece of a live edit back as it was when the drag began.
    fn uv_restore(&mut self, piece: &str, edit: &Edit) {
        if edit.live
            && edit.begun
            && let Some(entity) = self.scene_mut().entity_mut(piece)
        {
            *entity = edit.original.clone();
        }
    }
    /// The box around what is selected, on the screen; none when the selection has no box.
    fn uv_box(&self, canvas: &Canvas, selected: &Selected) -> Option<TransformBox> {
        let bounds = selected
            .bounds
            .filter(|_| selected.boxed(self.studio.uv.mode))?;
        let rect = Rect::from_min_max(
            paint::position_of(canvas.rect, bounds.min.to_array()),
            paint::position_of(canvas.rect, bounds.max.to_array()),
        );
        Some(TransformBox::new(rect, canvas.area))
    }
    /// The texture `id` in the panel of the UV tab, with the islands of the selected piece,
    /// the selection and its box. `key` tells when the pixels changed and go to the GPU again.
    pub(super) fn uv_panel(&mut self, ui: &mut Ui, id: &Id, name: &str, key: Option<(Id, usize)>) {
        let overlapping = overlap::island_count(&self.studio.uv.overlaps.groups());
        if overlapping > 0 {
            match overlap::warning(ui, overlapping) {
                Some(overlap::Asked::Show) => self.uv_show_overlaps(),
                Some(overlap::Asked::Separate) => self.uv_separate(),
                None => {}
            }
        }
        let Some(canvas) = self.texture_canvas(ui, id, name, key, false) else {
            return;
        };
        let Ok(mesh) = self.model_source() else {
            return;
        };
        let locked = self.uv_locked().is_some();
        self.uv_pointer(ui, &canvas, &mesh, locked);
        // A live edit changed the piece under the pointer: draw what it is now.
        let Ok(mesh) = self.model_source() else {
            return;
        };
        self.uv_draw(ui, &canvas, &mesh, locked);
    }
    /// What the pointer does on the image this frame.
    fn uv_pointer(&mut self, ui: &Ui, canvas: &Canvas, mesh: &EditableMesh, locked: bool) {
        let (pointer, down, modifiers) = ui.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.primary_down(),
                i.modifiers,
            )
        });
        // A press that closes an open menu is not a press on the image under it.
        if self.studio.uv.gesture.is_none()
            && let Some(at) = paint::primary_press(ui, canvas, false)
            && !egui::Popup::is_any_open(ui.ctx())
        {
            self.uv_press(canvas, mesh, at, modifiers, locked);
        }
        let Some(mut gesture) = self.studio.uv.gesture.take() else {
            self.uv_hover(ui, canvas, mesh, locked);
            return;
        };
        let pressed = paint::position_of(canvas.rect, gesture.press.to_array());
        let at = pointer.unwrap_or(pressed);
        gesture.dragging |= at.distance(pressed) > gesture::CLICK_SLOP;
        if gesture.dragging && gesture.drag != Drag::Select && !gesture.locked {
            self.uv_drag(&mut gesture, canvas, mesh, at, modifiers);
        }
        if down {
            self.studio.uv.gesture = Some(gesture);
        } else {
            self.uv_release(gesture, canvas, mesh, at);
        }
    }
    /// The pointer over a handle or the box shows what a press there would do.
    fn uv_hover(&mut self, ui: &Ui, canvas: &Canvas, mesh: &EditableMesh, locked: bool) {
        let Some(at) = canvas.pointer.filter(|_| !locked) else {
            return;
        };
        let selected = self.uv_selected(mesh);
        let Some(around) = self.uv_box(canvas, &selected) else {
            return;
        };
        if let Some(handle) = around.handle_at(at) {
            ui.ctx().set_cursor_icon(handle.cursor());
        } else if around.rect.contains(at) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
        }
    }
    /// The button went down on the image at `at`.
    fn uv_press(
        &mut self,
        canvas: &Canvas,
        mesh: &EditableMesh,
        at: Pos2,
        modifiers: egui::Modifiers,
        locked: bool,
    ) {
        let Some(piece) = self.selected.clone() else {
            return;
        };
        let mode = self.studio.uv.mode;
        let selected = self.uv_selected(mesh);
        let how = Combine::of(modifiers);
        let at_uv = glam::Vec2::from(paint::uv_at(canvas.rect, at));
        let around = self.uv_box(canvas, &selected).filter(|_| !locked);
        let inside = around.is_some_and(|around| around.rect.contains(at));
        let handle = around.and_then(|around| around.handle_at(at));
        // What is under the press, as faces or as the corners of a point.
        let (faces, corners) = if handle.is_some() {
            (None, None)
        } else if mode == UvMode::Point {
            // The reach of a point is the same on the screen at any zoom.
            let per_pixel = canvas.rect.width() / canvas.size[0].max(1) as f32;
            let reach = POINT_REACH / per_pixel.max(f32::EPSILON);
            let point = uv::pick_point(mesh, at_uv, reach, canvas.size);
            (None, point.map(|point| point.corners))
        } else {
            let on_image =
                at_uv.cmpge(glam::Vec2::ZERO).all() && at_uv.cmple(glam::Vec2::ONE).all();
            let face = on_image
                .then(|| uv::pick(mesh, at_uv, &selected.faces))
                .flatten();
            (
                face.map(|face| select::clicked_faces(mesh, mode, face)),
                None,
            )
        };
        let points = self.studio.uv.points.corners.clone();
        let under = match (handle, &faces, &corners) {
            (Some(handle), ..) => Under::Handle(handle),
            (None, Some(faces), _) => Under::Item {
                selected: select::includes(&selected.faces, faces),
            },
            (None, None, Some(corners)) => Under::Item {
                selected: select::includes(&points, corners),
            },
            (None, None, None) => Under::Nothing,
        };
        let plan = press(under, inside, how);
        if let Some(join) = plan.select {
            if let Some(faces) = &faces {
                self.uv_set_faces(select::combined(&selected.faces, faces, join));
            } else if let Some(corners) = &corners {
                self.studio.uv.points = select::corners(select::combined(&points, corners, join));
            }
        }
        let click = match (plan.waits, faces, corners) {
            (false, ..) => Click::Keep,
            (true, Some(faces), _) => Click::Faces(faces),
            (true, None, Some(corners)) => Click::Points(corners),
            (true, None, None) => Click::Empty,
        };
        self.studio.uv.gesture = Some(Gesture {
            piece,
            drag: plan.drag,
            click,
            how,
            press: at_uv,
            dragging: false,
            locked,
            edit: None,
        });
    }
    /// The pointer went to `at` with the button held on the selection or on a handle: the edit
    /// is worked out again from the piece as the drag found it.
    fn uv_drag(
        &mut self,
        gesture: &mut Gesture,
        canvas: &Canvas,
        mesh: &EditableMesh,
        at: Pos2,
        modifiers: egui::Modifiers,
    ) {
        let size = canvas.size;
        if gesture.edit.is_none() {
            let selected = self.uv_selected(mesh);
            let original = self.scene().entity(&gesture.piece).cloned();
            let (Some(bounds), Some(original)) = (selected.bounds, original) else {
                return;
            };
            gesture.edit = Some(Edit {
                before: mesh.clone(),
                original,
                moved: selected.moved.clone(),
                bounds,
                live: !self.studio.uv.checks.carry,
                begun: false,
                result: None,
                refused: None,
                outline: [Vec2::ZERO; 4],
                turned: false,
            });
        }
        let Some(edit) = gesture.edit.as_mut() else {
            return;
        };
        let scale = Vec2::new(size[0].max(1) as f32, size[1].max(1) as f32);
        let in_pixels = |at: glam::Vec2| Vec2::new(at.x, at.y) * scale;
        let (min, max) = (in_pixels(edit.bounds.min), in_pixels(edit.bounds.max));
        let dragged = glam::Vec2::from(paint::uv_at(canvas.rect, at)) - gesture.press;
        // Ctrl suspends the snap for as long as it is held.
        let snap = self.studio.uv.checks.snap && !(modifiers.ctrl || modifiers.command);
        let change = match gesture.drag {
            Drag::Handle(Handle::Scale(pull)) => {
                let asked =
                    gesture::scale_edit(pull, min, max, in_pixels(dragged), modifiers.shift, snap);
                let [a, b] = asked.applied(min, max);
                edit.outline = corners_of(a, b);
                Change::Scale(asked)
            }
            Drag::Handle(Handle::Rotate) => {
                let center = paint::position_of(canvas.rect, edit.bounds.center().to_array());
                let pressed = paint::position_of(canvas.rect, gesture.press.to_array());
                let angle = gesture::rotation(center, pressed, at, modifiers.shift);
                edit.outline = turned_corners(min, max, angle);
                edit.turned = true;
                Change::Rotate {
                    angle,
                    pivot: (min + max) * 0.5,
                }
            }
            Drag::Move | Drag::Select => {
                let by = gesture::move_delta(&edit.before, &edit.moved, dragged, size, snap);
                let by_pixels = in_pixels(by);
                edit.outline = corners_of(min + by_pixels, max + by_pixels);
                Change::Move(by)
            }
        };
        match gesture::changed(&edit.before, &edit.moved, change, size, snap) {
            Ok(result) => (edit.result, edit.refused) = (result, None),
            Err(why) => (edit.result, edit.refused) = (None, Some(why)),
        }
        if !edit.live {
            return;
        }
        // The texture slides over the piece as the pointer goes.
        match edit.result.clone() {
            Some(result) => {
                if !edit.begun {
                    self.begin_gesture_step(gesture.drag.label());
                    edit.begun = true;
                }
                if let Err(why) = apply::set_mesh(self.scene_mut(), &gesture.piece, result) {
                    (edit.result, edit.refused) = (None, Some(why));
                }
            }
            None => self.uv_restore(&gesture.piece, edit),
        }
    }
    /// The button went up at `at`.
    fn uv_release(&mut self, gesture: Gesture, canvas: &Canvas, mesh: &EditableMesh, at: Pos2) {
        let mode = self.studio.uv.mode;
        if !gesture.dragging {
            self.uv_click(&gesture);
            return;
        }
        if gesture.drag == Drag::Select {
            let rect = UvRect::new(
                gesture.press,
                glam::Vec2::from(paint::uv_at(canvas.rect, at)),
            );
            // A box selects what it touches; with Shift or Ctrl it adds to what there was.
            let how = if gesture.how == Combine::Replace {
                Combine::Replace
            } else {
                Combine::Add
            };
            if mode == UvMode::Point {
                let found = UvSelection::from_points(&uv::points_in_rect(mesh, rect));
                let current = &self.studio.uv.points.corners;
                self.studio.uv.points =
                    select::corners(select::combined(current, &found.corners, how));
            } else {
                let touched = uv::faces_in_rect(mesh, rect);
                let target = if mode == UvMode::Island {
                    select::whole_islands(mesh, &touched)
                } else {
                    touched
                };
                let current = self.uv_selected(mesh);
                self.uv_set_faces(select::combined(&current.faces, &target, how));
            }
            return;
        }
        let Some(edit) = gesture.edit else {
            return;
        };
        match (edit.result.clone(), &edit.refused) {
            // A live edit is already on the piece, and its step ends with the gesture.
            (Some(_), None) if edit.live => {}
            (Some(after), None) => {
                if let Err(why) = self.commit_uv(gesture.drag.label(), &edit.before, after) {
                    self.warn(why);
                }
            }
            _ => self.uv_restore(&gesture.piece, &edit),
        }
    }
    /// The button went up where it went down: a click.
    fn uv_click(&mut self, gesture: &Gesture) {
        let how = gesture.how;
        let faces = self.uv_picked().faces;
        let points = self.studio.uv.points.corners.clone();
        let by_point = self.studio.uv.mode == UvMode::Point;
        let (faces, points) = match &gesture.click {
            Click::Keep => (None, None),
            Click::Faces(target) => (clicked(&faces, Some(target), how), None),
            Click::Points(target) => (None, clicked(&points, Some(target), how)),
            Click::Empty if by_point => (None, clicked(&points, None, how)),
            Click::Empty => (clicked(&faces, None, how), None),
        };
        if let Some(faces) = faces {
            self.uv_set_faces(faces);
        }
        if let Some(points) = points {
            self.studio.uv.points = select::corners(points);
        }
    }
    /// The islands, the selection, its box and what a drag is doing, over the image.
    fn uv_draw(&mut self, ui: &Ui, canvas: &Canvas, mesh: &EditableMesh, locked: bool) {
        let mode = self.studio.uv.mode;
        let picked = self.uv_picked();
        // What a drag leaves, when it changes something; otherwise the piece as it is.
        let (dragging, select_from) = match &self.studio.uv.gesture {
            Some(gesture) if gesture.dragging && gesture.drag == Drag::Select => {
                (false, Some(gesture.press))
            }
            Some(gesture) => (gesture.dragging && gesture.edit.is_some(), None),
            None => (false, None),
        };
        let edit = self
            .studio
            .uv
            .gesture
            .as_ref()
            .and_then(|gesture| gesture.edit.as_ref())
            .filter(|_| dragging);
        let preview = edit.and_then(|edit| edit.result.clone());
        let refused = edit.and_then(|edit| edit.refused.clone());
        let outline = edit
            .filter(|edit| edit.turned || edit.result.is_none())
            .map(|edit| edit.outline);
        let selected = match &preview {
            Some(preview) => Arc::new(Selected::of(preview, mode, &picked)),
            None => self.uv_selected(mesh),
        };
        let shown = preview.as_ref().unwrap_or(mesh);
        let tint = if refused.is_some() {
            theme::ERROR
        } else {
            theme::HIGHLIGHT
        };
        let painter = ui.painter_at(canvas.area);
        let on_screen = |at: glam::Vec2| paint::position_of(canvas.rect, at.to_array());
        let lit: std::collections::HashSet<ComponentId> = selected.faces.iter().copied().collect();
        crate::studio::uv::draw_faces(&painter, canvas.rect, shown, &lit, tint);
        if mode == UvMode::Point {
            let seen = canvas.area.expand(6.);
            for (index, point) in selected.points.iter().enumerate() {
                let at = on_screen(point.uv);
                if !seen.contains(at) {
                    continue;
                }
                if selected.chosen.binary_search(&index).is_ok() {
                    painter.circle(at, 4.5, tint, Stroke::new(1.5, INK));
                } else {
                    painter.circle(at, 3., Color32::WHITE, Stroke::new(1.2, INK));
                }
            }
        }
        let size = canvas.size;
        let scale = glam::Vec2::new(size[0].max(1) as f32, size[1].max(1) as f32);
        if let Some(outline) = outline {
            // Where the drag takes the box: turned, or refused where the pointer is.
            let corners: Vec<Pos2> = outline
                .iter()
                .map(|corner| on_screen(glam::Vec2::new(corner.x, corner.y) / scale))
                .collect();
            painter.add(egui::Shape::closed_line(corners, Stroke::new(1.5, tint)));
        } else if let Some(around) = self.uv_box(canvas, &selected) {
            painter.rect_stroke(
                around.rect,
                0.,
                Stroke::new(1., tint),
                egui::StrokeKind::Middle,
            );
            // The handles wait while the button is held, and while the edits wait.
            if !dragging && !locked {
                draw_handles(ui, &painter, &around);
            }
        }
        if let Some(from) = select_from
            && let Some(to) = ui.input(|i| i.pointer.latest_pos())
        {
            let rect = Rect::from_two_pos(on_screen(from), to);
            painter.rect(
                rect,
                0.,
                theme::ACCENT_FILL,
                Stroke::new(1., theme::ACCENT_BRIGHT),
                egui::StrokeKind::Middle,
            );
        }
        let title = status::title(mode, &selected, size);
        self.studio.uv.status = Some(match &refused {
            Some(why) => Status {
                dot: theme::ERROR,
                title,
                hint: status::first_sentence(why).to_owned().into(),
            },
            None => Status {
                dot: if selected.is_empty() {
                    theme::TEXT_MUTED
                } else {
                    theme::HIGHLIGHT
                },
                title,
                hint: status::hint(mode, &selected, dragging).into(),
            },
        });
    }
}

/// The handles of the box: eight squares on its corners and sides, and the round one hanging
/// from the middle of a side. Each is registered for QA under its name.
fn draw_handles(ui: &Ui, painter: &egui::Painter, around: &TransformBox) {
    let knob = around.position(Handle::Rotate);
    painter.line_segment(
        [around.rotate_anchor(), knob],
        Stroke::new(1.5, theme::HIGHLIGHT),
    );
    for handle in around.handles() {
        let at = around.position(handle);
        let reach = Rect::from_center_size(at, Vec2::splat(gesture::HANDLE_SIZE));
        icons::register_qa(ui, handle.label(), reach);
        match handle {
            Handle::Rotate => {
                painter.circle(
                    at,
                    gesture::ROTATE_RADIUS,
                    theme::BG_PANEL,
                    Stroke::new(2., theme::HIGHLIGHT),
                );
            }
            Handle::Scale(_) => {
                painter.rect(
                    reach,
                    0.,
                    Color32::WHITE,
                    Stroke::new(1., INK),
                    egui::StrokeKind::Middle,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn the_box_of_a_drag_follows_what_the_drag_asks() {
        // In any order, two opposite corners give the same four, clockwise from the top-left.
        let expected = [vec2(2., 3.), vec2(10., 3.), vec2(10., 9.), vec2(2., 9.)];
        assert_eq!(corners_of(vec2(2., 3.), vec2(10., 9.)), expected);
        assert_eq!(corners_of(vec2(10., 3.), vec2(2., 9.)), expected);
        // A quarter turn clockwise: the top-left corner goes to the top-right of the turned box.
        let turned = turned_corners(vec2(0., 0.), vec2(8., 4.), std::f32::consts::FRAC_PI_2);
        for (corner, at) in
            turned
                .iter()
                .zip([vec2(6., -2.), vec2(6., 6.), vec2(2., 6.), vec2(2., -2.)])
        {
            assert!((*corner - at).length() < 1e-4, "{corner:?} against {at:?}");
        }
        assert_eq!(
            turned_corners(vec2(2., 3.), vec2(10., 9.), 0.),
            expected,
            "no turn, the box as it is"
        );
    }

    #[test]
    fn a_press_selects_moves_takes_a_handle_or_starts_a_box() {
        use Combine::{Add, Replace, Toggle};
        let plan = |under, inside, how| {
            let Press {
                drag,
                select,
                waits,
            } = press(under, inside, how);
            (drag, select, waits)
        };
        let (free, held) = (
            Under::Item { selected: false },
            Under::Item { selected: true },
        );
        // A handle is taken whatever keys are held, and its release changes no selection.
        for how in [Replace, Add, Toggle] {
            for handle in [Handle::Rotate, Handle::Scale([1, 1])] {
                assert_eq!(
                    plan(Under::Handle(handle), true, how),
                    (Drag::Handle(handle), None, false)
                );
            }
            // What is selected moves with a drag; a click decides on it at the release.
            for inside in [false, true] {
                assert_eq!(plan(held, inside, how), (Drag::Move, None, true));
            }
            // Empty image: a drag inside the box moves, and outside it draws a selection box.
            assert_eq!(plan(Under::Nothing, true, how), (Drag::Move, None, true));
            assert_eq!(plan(Under::Nothing, false, how), (Drag::Select, None, true));
        }
        // What is not selected is selected at the press, so a drag takes it along: alone, or
        // added with Shift and with Ctrl.
        assert_eq!(
            plan(free, false, Replace),
            (Drag::Move, Some(Replace), false)
        );
        assert_eq!(plan(free, false, Add), (Drag::Move, Some(Add), false));
        assert_eq!(plan(free, false, Toggle), (Drag::Move, Some(Add), false));
        // Inside the box a drag moves what is selected: with no key held, the press waits.
        assert_eq!(plan(free, true, Replace), (Drag::Move, None, true));
        assert_eq!(plan(free, true, Add), (Drag::Move, Some(Add), false));
        assert_eq!(plan(free, true, Toggle), (Drag::Move, Some(Add), false));
    }

    #[test]
    fn a_click_replaces_adds_toggles_or_clears() {
        use Combine::{Add, Replace, Toggle};
        let current = [1, 2, 3];
        // On something: alone it becomes the selection, and Ctrl takes it out.
        assert_eq!(clicked(&current, Some(&[2]), Replace), Some(vec![2]));
        assert_eq!(clicked(&current, Some(&[2]), Toggle), Some(vec![1, 3]));
        assert_eq!(clicked(&current, Some(&[2, 3]), Toggle), Some(vec![1]));
        // Ctrl on what was only partly selected completes it.
        assert_eq!(
            clicked(&current, Some(&[3, 4]), Toggle),
            Some(vec![1, 2, 3, 4])
        );
        // Shift added it at the press, or it was there already.
        assert_eq!(clicked(&current, Some(&[2]), Add), None);
        // On empty image: alone it clears; with Shift or Ctrl the selection stays.
        assert_eq!(clicked(&current, None, Replace), Some(Vec::new()));
        assert_eq!(clicked(&current, None, Add), None);
        assert_eq!(clicked(&current, None, Toggle), None);
        // A plain click on what waited inside the box selects it alone.
        assert_eq!(clicked(&current, Some(&[9]), Replace), Some(vec![9]));
    }

    #[test]
    fn each_drag_names_its_step_of_the_undo() {
        assert_eq!(Drag::Move.label(), "Mover UV");
        assert_eq!(Drag::Handle(Handle::Scale([1, 1])).label(), "Escalar UV");
        assert_eq!(Drag::Handle(Handle::Scale([0, -1])).label(), "Escalar UV");
        assert_eq!(Drag::Handle(Handle::Rotate).label(), "Girar UV");
    }
}
