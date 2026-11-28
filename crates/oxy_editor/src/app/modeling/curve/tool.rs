//! The state of Desenhar curva: the points, the settings, the drawing plane, the in-tool undo
//! and the built result, kept apart from the editor so every rule can be tested on its own.
//!
//! Points are kept in plane coordinates: metres along the frame's right and up from its origin,
//! which never moves once the first point is down. The middle line (Metade espelhada) and the
//! axis (Torno) are one line at `axis_offset` along right (vertical) or up (horizontal); the core
//! gets the points relative to that line, so for it the line is always x = 0 or y = 0.
use glam::{Mat4, Vec2, Vec3};
use oxy_core::geometry::curve::{
    self as core, Built, Curve, Fill, Half, Lathe, Line, MAX_POINTS, MAX_RINGS, MAX_SEGMENTS,
    MAX_SIDES, MAX_THICKNESS, MIN_SIDES, Plate, Point, Shape, Side,
};
use oxy_core::geometry::{MAX_FACE_CORNERS, MAX_FACES, MAX_VERTICES};
use oxy_render::CameraView;

pub(crate) const DEFAULT_SEGMENTS: u32 = 3;
pub(crate) const DEFAULT_SIDES: u32 = 8;
pub(crate) const DEFAULT_RINGS: u32 = 2;
/// Snapshots the in-tool undo keeps; the oldest go first.
pub(crate) const UNDO_LIMIT: usize = 256;
/// Where the middle line or the axis can be put, in metres from the plane's origin.
pub(crate) const LINE_REACH: f32 = 1000.;
/// What `build` says of a parent with no inverse; the core uses the same words.
pub(crate) const FLAT_PARENT: &str =
    "A peça aberta e a de cima dela têm escala zero; desenhe fora delas.";
/// The destination chosen on the card has no inverse: the other one may.
pub(crate) const FLAT_DESTINATION: &str =
    "O destino da peça nova tem escala zero; troque o Destino ou desenhe fora dela.";
/// Relative to the curve's size, how close to the line a point is on it, as the core measures.
const ON_LINE: f32 = 1e-6;
/// Relative to the curve's size, how close two points are the same, as the core measures.
pub(crate) const SAME_POINT: f32 = 1e-5;
/// A Torno drawn as a whole silhouette across the axis, with the halves it can keep.
pub(crate) const SILHOUETTE: &str = "O perfil fechado passa dos dois lados do eixo.";
/// The thickness a plate opens with, as a part of the smaller side of its outline.
const THICKNESS_SHARE: f32 = 0.2;

/// What the drawn curve becomes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A closed outline filled, with thickness.
    #[default]
    Plate,
    /// A profile turned around the axis.
    Lathe,
}

/// Where the plane's origin was taken from, for the card's "Plano" line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// The centre of the view's reference picture: the outline lies on it.
    Reference,
    /// The centre of the piece open in the Studio.
    Piece,
    /// What the camera looks at.
    Camera,
}

/// The drawing plane, in the world: taken once from a ready view, so panning, zooming or the
/// curve growing never move what is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    pub view: CameraView,
    pub origin: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    /// Toward the camera.
    pub normal: Vec3,
    pub from: Origin,
}
impl Frame {
    pub(crate) fn new(view: CameraView, origin: Vec3, from: Origin) -> Self {
        let [right, up] = view.screen_axes();
        Self {
            view,
            origin,
            right,
            up,
            normal: right.cross(up),
            from,
        }
    }
    /// Where a world point falls on the plane, in plane coordinates.
    pub(crate) fn plane_point(&self, world: Vec3) -> Vec2 {
        let offset = world - self.origin;
        Vec2::new(offset.dot(self.right), offset.dot(self.up))
    }
    /// The world point of plane coordinates `at`.
    pub(crate) fn world_point(&self, at: Vec2) -> Vec3 {
        self.origin + self.right * at.x + self.up * at.y
    }
    /// Plane coordinates (and the depth toward the camera) to the world.
    pub(crate) fn matrix(&self) -> Mat4 {
        Mat4::from_cols(
            self.right.extend(0.),
            self.up.extend(0.),
            self.normal.extend(0.),
            self.origin.extend(1.),
        )
    }
}

/// The settings of the card, all Copy, as an undo step keeps them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Settings {
    pub kind: Kind,
    pub segments: u32,
    /// Metade espelhada, for a Placa: the points are one half, mirrored on the middle line.
    pub mirror: bool,
    /// The middle line or the axis, and where it is: along right for a vertical one, along up
    /// for a horizontal one.
    pub line: Line,
    pub axis_offset: f32,
    /// None until the person sets it or the outline first closes: then the plate's default.
    pub thickness: Option<f32>,
    pub side: Side,
    pub smooth_walls: bool,
    /// Preenchimento Anéis, and how many; the count stays while Uma face is chosen.
    pub fill_rings: bool,
    pub rings: u32,
    pub sides: u32,
    /// The caps of a Torno by where the ends are: the lower one (or the left one, on a
    /// horizontal axis) and the upper one. Never by the order of the clicks.
    pub cap_low: bool,
    pub cap_high: bool,
    pub smooth: bool,
    /// Encaixar na grade: off while drawing over a picture.
    pub snap_grid: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            kind: Kind::Plate,
            segments: DEFAULT_SEGMENTS,
            mirror: false,
            line: Line::Vertical,
            axis_offset: 0.,
            thickness: None,
            side: Side::Center,
            smooth_walls: true,
            fill_rings: false,
            rings: DEFAULT_RINGS,
            sides: DEFAULT_SIDES,
            cap_low: false,
            cap_high: false,
            smooth: true,
            snap_grid: false,
        }
    }
}

/// Everything an in-tool undo step brings back.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Drawing {
    /// The plane the points are on: none until a ready orthographic view gives one, and fixed
    /// from the first point on. It is part of each step, so an undo that empties the curve and
    /// the redo that brings it back keep the points where they were in the world.
    pub frame: Option<Frame>,
    /// In plane coordinates.
    pub points: Vec<Point>,
    /// The outline is closed: by a click on the first point or, in Metade espelhada, by a point
    /// on the middle line.
    pub closed: bool,
    /// An open curve the person ended: clicks no longer add points at its end.
    pub ended: bool,
    pub settings: Settings,
    /// The point the card's Suave/Canto acts on.
    pub selected: Option<usize>,
}

/// The card fields whose changes one drag or one typing joins into a single undo step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Segments,
    Offset,
    Thickness,
    Rings,
    Sides,
}

/// A point being dragged: it moves with no undo step until it is let go.
#[derive(Clone, Debug)]
pub(crate) struct PointDrag {
    pub index: usize,
    before: Drawing,
}

/// What Ctrl+Z inside the tool did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Undone {
    /// A drag was let go, the point back where it was.
    Drag,
    /// The last step of the curve went back.
    Step,
    /// Nothing was left to undo: the tool is cancelled, as Esc does.
    Empty,
}

/// One end of a Torno profile that a cap can close, named by where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct End {
    /// The lower end (or the left one, on a horizontal axis).
    pub low: bool,
}

/// The built result as it goes into the scene: the mesh in the space of the new piece, and
/// where that piece sits under its parent.
#[derive(Clone, Debug)]
pub(crate) struct Placed {
    pub built: Built,
    pub position: Vec3,
}

/// What one state of the curve gives: the line to draw and the result, or why there is none.
#[derive(Clone, Debug, Default)]
pub(crate) struct Outcome {
    /// The sampled line in curve coordinates (relative to the line), what the overlay draws.
    pub outline: Vec<Vec2>,
    pub outline_closed: bool,
    /// The span of the drawn points each sample of the outline starts, for an insertion.
    pub spans: Vec<usize>,
    /// Pairs of outline segments that cross or touch: painted red.
    pub crossings: Vec<[usize; 2]>,
    /// Samples of a Torno profile past the axis: painted red.
    pub across: Vec<usize>,
    /// Still drawing: what to do next, said as a hint and not as an error.
    pub waiting: Option<String>,
    /// Why the result cannot be made.
    pub error: Option<String>,
    pub placed: Option<Placed>,
    /// Torno with a closed silhouette: which halves "Usar a metade" can keep, Positive first.
    pub halves: [bool; 2],
    /// A Placa thinner than the tolerance: one face only.
    pub thin: bool,
    /// Only the line is of this state: while a point, the line or a field is held after a slow
    /// build, the result is the last one built and waits for the release.
    pub stale: bool,
}

/// A span of the outline as an insertion sees it: after which drawn point the new one goes,
/// and whether it was on the mirrored side, where the point is reflected back into the half.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub after: usize,
    pub mirrored: bool,
}

/// What "Reabrir a última curva" brings back: the drawing, its plane among it.
#[derive(Clone, Debug)]
pub(crate) struct Memory {
    pub drawing: Drawing,
}

/// A build slower than this makes the result wait for the release while something is held.
pub(crate) const SLOW_BUILD: std::time::Duration = std::time::Duration::from_millis(50);

/// The result kept: of which revision and under which parent.
struct Cached {
    revision: u64,
    parent: Mat4,
    outcome: Outcome,
}

pub(crate) struct CurveTool {
    pub drawing: Drawing,
    pub drag: Option<PointDrag>,
    undo: Vec<Drawing>,
    redo: Vec<Drawing>,
    /// The field whose edits join the last undo step, while it is being dragged or typed.
    open_field: Option<Field>,
    /// Bumped by every change the result depends on.
    revision: u64,
    cache: Option<Cached>,
    /// The line held by its tab, and a numeric field of the card being dragged.
    held_line: bool,
    held_field: bool,
    /// The last full build took longer than [`SLOW_BUILD`].
    pub(crate) slow: bool,
}

impl CurveTool {
    pub(crate) fn new(frame: Option<Frame>) -> Self {
        Self {
            drawing: Drawing {
                frame,
                ..Drawing::default()
            },
            drag: None,
            undo: Vec::new(),
            redo: Vec::new(),
            open_field: None,
            revision: 1,
            cache: None,
            held_line: false,
            held_field: false,
            slow: false,
        }
    }
    pub(crate) fn from_memory(memory: &Memory) -> Self {
        let mut tool = Self::new(None);
        tool.drawing = Drawing {
            selected: None,
            ..memory.drawing.clone()
        };
        tool
    }
    /// What "Reabrir a última curva" keeps of this tool: the drawing as it is or, when every
    /// point was undone, the drawing as it was before the undoing began, which the redo still
    /// holds. None when no point was ever put down.
    pub(crate) fn memory(&self) -> Option<Memory> {
        let drawing = if self.drawing.points.is_empty() {
            self.redo.iter().find(|d| !d.points.is_empty())?
        } else {
            &self.drawing
        };
        Some(Memory {
            drawing: Drawing {
                selected: None,
                ..drawing.clone()
            },
        })
    }
    /// The drawing plane, once a ready view gave one.
    pub(crate) fn frame(&self) -> Option<Frame> {
        self.drawing.frame
    }
    /// Bumped by every change of what the curve gives, for the view to draw it again.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }
    pub(crate) fn settings(&self) -> &Settings {
        &self.drawing.settings
    }
    /// Something the result depends on is held: a point or the line by the pointer, or a
    /// numeric field of the card by a drag.
    pub(crate) fn holding(&self) -> bool {
        self.drag.is_some() || self.held_line || self.held_field
    }
    /// The gesture says whether the line is held by its tab.
    pub(crate) fn hold_line(&mut self, held: bool) {
        self.held_line = held;
    }
    /// The card says whether one of its numeric fields is being dragged.
    pub(crate) fn hold_field(&mut self, held: bool) {
        self.held_field = held;
    }
    /// The drawing is done: no click adds a point at its end.
    pub(crate) fn finished(&self) -> bool {
        self.drawing.closed || self.drawing.ended
    }
    /// Metade espelhada counts only for a Placa; a Torno's half is its profile.
    pub(crate) fn mirrored(&self) -> bool {
        let settings = self.settings();
        settings.mirror && settings.kind == Kind::Plate
    }
    /// The overlay shows the middle line or the axis.
    pub(crate) fn line_shown(&self) -> bool {
        self.mirrored() || self.settings().kind == Kind::Lathe
    }
    /// Where the line crosses the plane's origin row or column, in plane coordinates.
    pub(crate) fn line_origin(&self) -> Vec2 {
        line_origin(self.settings())
    }
    /// Plane coordinates to the coordinates the core reads, relative to the line.
    pub(crate) fn curve_point(&self, at: Vec2) -> Vec2 {
        at - self.line_origin()
    }
    /// The world point of curve coordinates `at`, once there is a plane.
    pub(crate) fn curve_world(&self, at: Vec2) -> Option<Vec3> {
        Some(self.frame()?.world_point(at + self.line_origin()))
    }
    /// `at`, in plane coordinates, moved onto the line.
    pub(crate) fn onto_line(&self, at: Vec2) -> Vec2 {
        onto(self.settings(), at)
    }
    /// How far `at` is from the line, signed.
    fn across(&self, at: Vec2) -> f32 {
        across(self.settings(), at)
    }
    fn on_line(&self, at: Vec2) -> bool {
        lies_on(&self.drawing.points, self.settings(), at)
    }
    /// `at` on the world grid when the card's grid snap is on and Alt is not held: the plane's
    /// axes are world axes in a ready view, so a world coordinate rounds along each.
    pub(crate) fn snapped(&self, at: Vec2, alt: bool, grid: f32) -> Vec2 {
        let Some(frame) = self.frame() else {
            return at;
        };
        if !self.settings().snap_grid || alt || grid <= 0. || !grid.is_finite() {
            return at;
        }
        let round = |coordinate: f32, base: f32| ((coordinate + base) / grid).round() * grid - base;
        Vec2::new(
            round(at.x, frame.origin.dot(frame.right)),
            round(at.y, frame.origin.dot(frame.up)),
        )
    }

    /// Takes `frame` as the drawing plane while no point is down: until then the plane follows
    /// the ready view the person picks. An undo that takes every point away and the redo that
    /// brings them back carry the plane they were drawn on with them. Answers whether it
    /// changed.
    pub(crate) fn offer_frame(&mut self, frame: Frame) -> bool {
        if !self.drawing.points.is_empty() || self.drawing.frame == Some(frame) {
            return false;
        }
        self.drawing.frame = Some(frame);
        self.revision += 1;
        true
    }

    /// Runs `change` as one step of the in-tool undo; edits of the same `field` in a row join
    /// the step it opened. Nothing is edited while a point is dragged: the drag is a step of
    /// its own, and Esc puts back exactly what was there before it. Answers whether anything
    /// changed.
    fn edit(&mut self, field: Option<Field>, change: impl FnOnce(&mut Drawing)) -> bool {
        if self.drag.is_some() {
            return false;
        }
        let before = self.drawing.clone();
        change(&mut self.drawing);
        if self.drawing == before {
            return false;
        }
        if field.is_none() || field != self.open_field {
            self.push_undo(before);
        }
        self.open_field = field;
        self.redo.clear();
        self.revision += 1;
        true
    }
    fn push_undo(&mut self, before: Drawing) {
        if self.undo.len() == UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.undo.push(before);
    }
    /// The card calls this each frame with the field being dragged or typed, if any: once it is
    /// let go, its next edit is a step of its own.
    pub(crate) fn keep_field(&mut self, active: Option<Field>) {
        if active != self.open_field {
            self.open_field = None;
        }
    }
    pub(crate) fn undo(&mut self) -> Undone {
        if self.cancel_drag() {
            return Undone::Drag;
        }
        let Some(before) = self.undo.pop() else {
            return Undone::Empty;
        };
        self.redo.push(std::mem::replace(&mut self.drawing, before));
        self.open_field = None;
        self.revision += 1;
        Undone::Step
    }
    /// Answers whether a step came back.
    pub(crate) fn redo(&mut self) -> bool {
        if self.drag.is_some() {
            return false;
        }
        let Some(after) = self.redo.pop() else {
            return false;
        };
        let before = std::mem::replace(&mut self.drawing, after);
        self.push_undo(before);
        self.open_field = None;
        self.revision += 1;
        true
    }

    /// Adds a point at the end of an open curve, in plane coordinates. In Metade espelhada the
    /// first point goes onto the middle line, and a point on the line after one off it ends the
    /// half. Refused past [`MAX_POINTS`] and on a finished curve.
    pub(crate) fn add_point(&mut self, at: Vec2) -> Result<(), String> {
        if self.finished() {
            return Err("A curva já terminou: Shift+clique na linha põe um ponto no meio.".into());
        }
        if self.drawing.points.len() >= MAX_POINTS {
            return Err(core::TOO_MANY_POINTS.into());
        }
        if !at.is_finite() {
            return Err("Um ponto da curva tem posição inválida.".into());
        }
        let mirrored = self.mirrored();
        let first = self.drawing.points.is_empty();
        let at = if mirrored && first {
            self.onto_line(at)
        } else {
            at
        };
        let ends = mirrored
            && !first
            && self.on_line(at)
            && self.drawing.points.iter().any(|p| !self.on_line(p.at));
        let at = if ends { self.onto_line(at) } else { at };
        self.edit(None, |drawing| {
            drawing.points.push(Point { at, corner: false });
            drawing.selected = Some(drawing.points.len() - 1);
            if ends {
                drawing.closed = true;
                freeze_thickness(drawing);
            }
        });
        Ok(())
    }
    /// `at`, in plane coordinates, is where the last point already is, as the core tells two
    /// points apart: a second click there would stack a point on it.
    pub(crate) fn repeats_last(&self, at: Vec2) -> bool {
        let Some(last) = self.drawing.points.last() else {
            return false;
        };
        let mut all: Vec<Vec2> = self.drawing.points.iter().map(|p| p.at).collect();
        all.push(at);
        last.at.distance(at) < SAME_POINT * core::size(&all)
    }
    /// Puts a point after the drawn point `after`, in plane coordinates: Shift+click on a span.
    pub(crate) fn insert_point(&mut self, after: usize, at: Vec2) -> Result<(), String> {
        if self.drawing.points.len() >= MAX_POINTS {
            return Err(core::TOO_MANY_POINTS.into());
        }
        if after >= self.drawing.points.len() || !at.is_finite() {
            return Err("Esse trecho não existe mais.".into());
        }
        self.edit(None, |drawing| {
            drawing
                .points
                .insert(after + 1, Point { at, corner: false });
            drawing.selected = Some(after + 1);
        });
        Ok(())
    }
    /// Closes an open outline: a click on its first point. Answers whether it closed.
    pub(crate) fn close(&mut self) -> bool {
        if self.mirrored() || self.finished() || self.drawing.points.len() < 3 {
            return false;
        }
        self.edit(None, |drawing| {
            drawing.closed = true;
            freeze_thickness(drawing);
        })
    }
    /// Ends an open curve: the double click on its last point. A Placa outline closes, since a
    /// plate needs it closed (a mirrored half ends on the middle line instead); a Torno profile
    /// stays open. Answers whether it ended.
    pub(crate) fn end(&mut self) -> bool {
        if self.finished() || self.drawing.points.len() < 2 {
            return false;
        }
        match self.settings().kind {
            Kind::Plate => !self.mirrored() && self.close(),
            Kind::Lathe => self.edit(None, |drawing| drawing.ended = true),
        }
    }
    /// Takes away the point `index`. A closed outline left with fewer than three points, or a
    /// mirrored half whose end left the line, opens again.
    pub(crate) fn remove_point(&mut self, index: usize) -> bool {
        if index >= self.drawing.points.len() {
            return false;
        }
        let mut points = self.drawing.points.clone();
        points.remove(index);
        let n = points.len();
        // A half stays closed while its last point is still the end on the line.
        let closed = self.drawing.closed
            && n >= 3
            && (!self.mirrored() || points.last().is_some_and(|p| self.on_line(p.at)));
        self.edit(None, |drawing| {
            drawing.points = points;
            drawing.closed = closed;
            if n < 2 {
                drawing.ended = false;
            }
            drawing.selected = match drawing.selected {
                _ if n == 0 => None,
                Some(selected) if selected > index => Some(selected - 1),
                Some(selected) if selected == index => Some(index.saturating_sub(1).min(n - 1)),
                other => other,
            };
        })
    }
    /// Backspace: the selected point, or the last one.
    pub(crate) fn remove_selected_or_last(&mut self) -> bool {
        let n = self.drawing.points.len();
        match self.drawing.selected.filter(|&i| i < n) {
            Some(index) => self.remove_point(index),
            None if n > 0 => self.remove_point(n - 1),
            None => false,
        }
    }
    pub(crate) fn select_point(&mut self, index: Option<usize>) {
        self.drawing.selected = index.filter(|&i| i < self.drawing.points.len());
    }
    /// Suave ↔ Canto on the point `index`.
    pub(crate) fn toggle_corner(&mut self, index: usize) -> bool {
        if index >= self.drawing.points.len() {
            return false;
        }
        self.edit(None, |drawing| {
            let point = &mut drawing.points[index];
            point.corner = !point.corner;
            drawing.selected = Some(index);
        })
    }
    pub(crate) fn toggle_selected_corner(&mut self) -> bool {
        self.drawing
            .selected
            .is_some_and(|index| self.toggle_corner(index))
    }

    /// Starts dragging the point `index`.
    pub(crate) fn begin_drag(&mut self, index: usize) -> bool {
        if index >= self.drawing.points.len() || self.drag.is_some() {
            return false;
        }
        self.drag = Some(PointDrag {
            index,
            before: self.drawing.clone(),
        });
        self.drawing.selected = Some(index);
        true
    }
    /// Moves the dragged point to `at`, in plane coordinates. The ends of a mirrored half stay
    /// on the middle line.
    pub(crate) fn drag_to(&mut self, at: Vec2) {
        let Some(index) = self.drag.as_ref().map(|d| d.index) else {
            return;
        };
        if !at.is_finite() || index >= self.drawing.points.len() {
            return;
        }
        let last = self.drawing.points.len() - 1;
        let end = index == 0 || (index == last && self.drawing.closed);
        let at = if self.mirrored() && end {
            self.onto_line(at)
        } else {
            at
        };
        if self.drawing.points[index].at != at {
            self.drawing.points[index].at = at;
            self.revision += 1;
        }
    }
    /// Lets go of the dragged point: the move is one undo step.
    pub(crate) fn end_drag(&mut self) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        if drag.before.points != self.drawing.points {
            self.push_undo(drag.before);
            self.redo.clear();
            self.open_field = None;
        }
    }
    /// Esc or Ctrl+Z during a drag: the point goes back. Answers whether a drag was held.
    pub(crate) fn cancel_drag(&mut self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        if drag.before != self.drawing {
            self.drawing = drag.before;
            self.revision += 1;
        }
        true
    }

    /// Changes the settings to `settings`; see [`Self::edit`] for `field`.
    pub(crate) fn set_settings(&mut self, settings: Settings, field: Option<Field>) -> bool {
        let settings = Settings {
            segments: settings.segments.clamp(1, MAX_SEGMENTS),
            sides: settings.sides.clamp(MIN_SIDES, MAX_SIDES),
            rings: settings.rings.clamp(1, MAX_RINGS),
            thickness: settings.thickness.map(|t| t.clamp(0., MAX_THICKNESS)),
            axis_offset: settings.axis_offset.clamp(-LINE_REACH, LINE_REACH),
            ..settings
        };
        let old = self.drawing.settings;
        let was_half = old.mirror && old.kind == Kind::Plate;
        let half = settings.mirror && settings.kind == Kind::Plate;
        self.edit(field, |drawing| {
            drawing.settings = settings;
            if half && was_half && settings.line != old.line {
                // Across the other way, the half is checked against its new line.
                settle_half(drawing);
            } else if half && was_half && settings.axis_offset != old.axis_offset {
                // The points stay on the picture they trace; only the ends that were on the
                // line follow it, so the half still closes there.
                let closed = drawing.closed;
                if let Some(first) = drawing.points.first_mut() {
                    first.at = onto(&settings, first.at);
                }
                if closed && let Some(last) = drawing.points.last_mut() {
                    last.at = onto(&settings, last.at);
                }
            } else if half && !was_half {
                // Back to a Placa with the mirror on: a profile with both ends on the line is
                // a whole half again.
                settle_half(drawing);
            } else if was_half && settings.kind == Kind::Lathe && drawing.closed {
                // A finished half is a profile with both ends on the axis, which close by
                // themselves: it is open and done, never a closed silhouette.
                drawing.closed = false;
                drawing.ended = true;
            } else if settings.kind == Kind::Plate && old.kind == Kind::Lathe {
                // A Torno profile that was ended goes on as an outline: a click on its first
                // point closes it.
                drawing.ended = false;
            }
        })
    }
    /// Turns Metade espelhada on or off. On, the points on the other side of the line from the
    /// drawn one are taken away and the first goes onto the line; off, a finished half becomes
    /// the whole outline it stood for. Answers how many points were taken away.
    pub(crate) fn set_mirror(&mut self, on: bool) -> usize {
        if self.settings().mirror == on {
            return 0;
        }
        let mut removed = 0;
        if on {
            let kept = self.drawn_side();
            removed = self.drawing.points.len() - kept.len();
            self.edit(None, |drawing| {
                drawing.settings.mirror = true;
                drawing.points = kept;
                drawing.selected = None;
                settle_half(drawing);
            });
        } else {
            let whole = if self.mirrored() && self.drawing.closed {
                core::full_points(&self.core_curve()).ok()
            } else {
                None
            };
            let origin = self.line_origin();
            self.edit(None, |drawing| {
                drawing.settings.mirror = false;
                match whole {
                    Some((points, closed)) => {
                        drawing.points = points
                            .into_iter()
                            .map(|p| Point {
                                at: p.at + origin,
                                ..p
                            })
                            .collect();
                        drawing.closed = closed;
                    }
                    None => drawing.closed = false,
                }
                drawing.selected = None;
            });
        }
        removed
    }
    /// The points on the side of the line the curve is drawn on (the side of its point farthest
    /// from the line), the ones Metade espelhada keeps.
    fn drawn_side(&self) -> Vec<Point> {
        let side = self
            .drawing
            .points
            .iter()
            .map(|p| self.across(p.at))
            .fold(0f32, |far, r| if r.abs() > far.abs() { r } else { far })
            .signum();
        self.drawing
            .points
            .iter()
            .filter(|p| self.across(p.at) * side >= 0.)
            .copied()
            .collect()
    }
    /// How many points turning Metade espelhada on would take away, for the card to ask first.
    pub(crate) fn mirror_removes(&self) -> usize {
        if self.settings().mirror {
            return 0;
        }
        self.drawing.points.len() - self.drawn_side().len()
    }
    /// Torno with a closed silhouette across the axis: keeps the half on `which` side as the
    /// profile, its ends on the axis.
    pub(crate) fn use_half(&mut self, which: Half) -> Result<(), String> {
        let half = core::half(&self.core_curve(), self.settings().line, which)?;
        let origin = self.line_origin();
        self.edit(None, |drawing| {
            drawing.points = half
                .points
                .into_iter()
                .map(|p| Point {
                    at: p.at + origin,
                    ..p
                })
                .collect();
            drawing.closed = false;
            drawing.ended = true;
            drawing.selected = None;
        });
        Ok(())
    }

    /// The curve as the core reads it.
    pub(crate) fn core_curve(&self) -> Curve {
        let mirrored = self.mirrored();
        Curve {
            points: self
                .drawing
                .points
                .iter()
                .map(|p| Point {
                    at: self.curve_point(p.at),
                    ..*p
                })
                .collect(),
            closed: self.drawing.closed && !mirrored,
            segments: self.settings().segments,
            mirror: mirrored.then_some(self.settings().line),
        }
    }
    /// The thickness the card shows: the person's, or the default of this outline.
    pub(crate) fn thickness(&self) -> f32 {
        self.settings()
            .thickness
            .unwrap_or_else(|| default_thickness(&self.drawing))
    }
    /// The ends of the Torno profile a cap can close, first and last, named by position.
    pub(crate) fn ends(&self) -> [Option<End>; 2] {
        let curve = self.core_curve();
        let axis = self.settings().line;
        let off = core::lathe_ends(&curve.points, curve.closed, axis);
        let (Some(first), Some(last)) = (curve.points.first(), curve.points.last()) else {
            return [None; 2];
        };
        let height = |p: &Point| match axis {
            Line::Vertical => p.at.y,
            Line::Horizontal => p.at.x,
        };
        let first_low = height(first) <= height(last);
        [
            off[0].map(|_| End { low: first_low }),
            off[1].map(|_| End { low: !first_low }),
        ]
    }
    /// Whether each end of the profile lies on the axis, first and last; none when closed.
    pub(crate) fn ends_on_axis(&self) -> [Option<(bool, End)>; 2] {
        let curve = self.core_curve();
        if curve.closed || curve.points.len() < 2 {
            return [None; 2];
        }
        let axis = self.settings().line;
        let off = core::lathe_ends(&curve.points, false, axis);
        let height = |p: &Point| match axis {
            Line::Vertical => p.at.y,
            Line::Horizontal => p.at.x,
        };
        let first_low = height(&curve.points[0]) <= height(curve.points.last().unwrap());
        [
            Some((off[0].is_none(), End { low: first_low })),
            Some((off[1].is_none(), End { low: !first_low })),
        ]
    }
    pub(crate) fn core_shape(&self) -> Shape {
        let settings = self.settings();
        match settings.kind {
            Kind::Plate => Shape::Plate(Plate {
                thickness: self.thickness(),
                side: settings.side,
                smooth_walls: settings.smooth_walls,
                fill: if settings.fill_rings {
                    Fill::Rings {
                        count: settings.rings,
                    }
                } else {
                    Fill::Single
                },
            }),
            Kind::Lathe => {
                let [first, last] = self.ends();
                let capped = |end: Option<End>| {
                    end.is_some_and(|end| {
                        if end.low {
                            settings.cap_low
                        } else {
                            settings.cap_high
                        }
                    })
                };
                Shape::Lathe(Lathe {
                    axis: settings.line,
                    sides: settings.sides,
                    cap_first: capped(first),
                    cap_last: capped(last),
                    smooth: settings.smooth,
                })
            }
        }
    }

    /// The result of this state under a parent at `parent` in the world, built once per change
    /// of the curve or of the parent and kept until the next.
    ///
    /// While something is held after a build slower than [`SLOW_BUILD`], only the line is made
    /// again: the result shown is the last one built, until the release.
    pub(crate) fn refresh(&mut self, parent: Option<Mat4>) -> &Outcome {
        let key = parent.unwrap_or(Mat4::ZERO);
        let light = self.slow && self.holding();
        let fresh = self.cache.as_ref().is_some_and(|cached| {
            cached.revision == self.revision
                && cached.parent == key
                && (light || !cached.outcome.stale)
        });
        if !fresh {
            let outcome = if light {
                let mut outcome = self.sketch();
                if let Some(last) = self.cache.take().map(|cached| cached.outcome) {
                    outcome.placed = last.placed;
                    outcome.error = last.error;
                    outcome.halves = last.halves;
                    outcome.thin = last.thin;
                }
                outcome.stale = true;
                outcome
            } else {
                let started = std::time::Instant::now();
                let outcome = self.compute(parent);
                self.slow = started.elapsed() > SLOW_BUILD;
                outcome
            };
            self.cache = Some(Cached {
                revision: self.revision,
                parent: key,
                outcome,
            });
        }
        &self.cache.as_ref().unwrap().outcome
    }
    /// The last result [`Self::refresh`] made, if it is of this state.
    pub(crate) fn outcome(&self) -> Option<&Outcome> {
        self.cache
            .as_ref()
            .filter(|cached| cached.revision == self.revision)
            .map(|cached| &cached.outcome)
    }
    /// The line of this state and what is wrong with it, without the result: the sampled line
    /// (for a Torno, the samples the lathe turns), where it crosses itself or passes the axis,
    /// and what is still missing.
    fn sketch(&self) -> Outcome {
        let curve = self.core_curve();
        let settings = self.settings();
        let lathe = settings.kind == Kind::Lathe;
        let mut outcome = Outcome::default();
        match core::full_points(&curve) {
            Ok((points, closed)) => {
                outcome.outline_closed = closed;
                let sampled = if lathe {
                    core::lathe_samples(&curve, settings.line)
                } else {
                    core::sample(&points, closed, curve.segments)
                };
                outcome.outline = sampled.unwrap_or_else(|_| points.iter().map(|p| p.at).collect());
                outcome.spans = self.sample_spans(&points, closed);
            }
            Err(_) if curve.mirror.is_some() && curve.points.len() >= 2 => {
                // A half not ended on the line yet: the smooth line it has so far, open; the
                // overlay draws its mirror dashed.
                outcome.outline = core::sample(&curve.points, false, curve.segments)
                    .unwrap_or_else(|_| curve.points.iter().map(|p| p.at).collect());
                outcome.spans = self.sample_spans(&curve.points, false);
            }
            Err(_) => outcome.outline = curve.points.iter().map(|p| p.at).collect(),
        }
        // A plate outline past a face's corners is refused by the build at once; its crossings
        // would cost more than the build.
        let plate_too_long = !lathe && outcome.outline.len() > MAX_FACE_CORNERS;
        if outcome.outline.len() >= 3 && !plate_too_long {
            outcome.crossings = core::crossings(&outcome.outline, outcome.outline_closed);
        }
        if lathe {
            outcome.across = core::across_axis(&outcome.outline, settings.line);
        }
        outcome.waiting = self.waiting();
        outcome
    }
    fn compute(&self, parent: Option<Mat4>) -> Outcome {
        let mut outcome = self.sketch();
        if outcome.waiting.is_some() {
            return outcome;
        }
        let Some(frame) = self.frame() else {
            outcome.waiting = Some("Escolha a vista em que vai desenhar.".into());
            return outcome;
        };
        let curve = self.core_curve();
        let settings = self.settings();
        let lathe = settings.kind == Kind::Lathe;
        let shape = self.core_shape();
        // What the mesh could never hold is refused before it is built.
        if let Some(refusal) = too_big(&shape, outcome.outline.len(), outcome.outline_closed) {
            outcome.error = Some(refusal.into());
            return outcome;
        }
        let anchor = anchor(&outcome.outline, &curve, settings);
        let result = parent
            .ok_or_else(|| FLAT_DESTINATION.to_string())
            .and_then(|parent| placement(&frame, self.line_origin(), anchor, parent))
            .and_then(|(position, local)| {
                core::build(&curve, &shape, local).map(|built| Placed { built, position })
            });
        match result {
            Ok(placed) => {
                outcome.outline.clone_from(&placed.built.outline);
                outcome.thin = !lathe && self.thickness() > 0. && placed.built.size.z == 0.;
                outcome.placed = Some(placed);
            }
            Err(error) => {
                if lathe && curve.closed {
                    let axis = settings.line;
                    outcome.halves = [Half::Positive, Half::Negative]
                        .map(|which| core::half(&curve, axis, which).is_ok());
                }
                // A whole silhouette across the axis, said as the card shows it, with the
                // halves it can keep under it.
                let error = if outcome.halves.iter().any(|&h| h) {
                    // Red marks the side the first half offered leaves out ("Usar a metade da
                    // direita" keeps the positive side), not the side the core takes as drawn,
                    // which a symmetric silhouette leaves to chance.
                    let keep = if outcome.halves[0] { 1. } else { -1. };
                    let tolerance = ON_LINE * core::size(&outcome.outline);
                    outcome.across = (0..outcome.outline.len())
                        .filter(|&i| {
                            let p = outcome.outline[i];
                            let across = match settings.line {
                                Line::Vertical => p.x,
                                Line::Horizontal => p.y,
                            };
                            across * keep < -tolerance
                        })
                        .collect();
                    SILHOUETTE.into()
                } else {
                    error
                };
                outcome.error = Some(error);
            }
        }
        outcome
    }
    /// What is still missing before there can be a result, as the next thing to do.
    fn waiting(&self) -> Option<String> {
        let n = self.drawing.points.len();
        let points = |n: usize| {
            if n == 1 {
                "1 ponto".to_owned()
            } else {
                format!("{n} pontos")
            }
        };
        if n == 0 {
            return Some("Clique na vista para pôr o primeiro ponto.".into());
        }
        match self.settings().kind {
            Kind::Plate if self.mirrored() && !self.drawing.closed => {
                Some(format!("{} · termine na linha do meio", points(n)))
            }
            Kind::Plate if !self.drawing.closed && n < 3 => {
                Some(format!("{} · ponha mais pontos em volta", points(n)))
            }
            Kind::Plate if !self.drawing.closed => Some(format!(
                "{} · clique no primeiro ponto para fechar",
                points(n)
            )),
            Kind::Lathe if n < 2 => Some(format!("{} · ponha o próximo ponto", points(n))),
            _ => None,
        }
    }
    /// For each sample of the outline sampled from `points`, the span of the drawn points it
    /// starts or lies in, in the order of `points`, as the core lays the samples out.
    fn sample_spans(&self, points: &[Point], closed: bool) -> Vec<usize> {
        let n = points.len();
        if n < 2 {
            return Vec::new();
        }
        let segments = self.settings().segments.max(1);
        let spans = if closed { n } else { n - 1 };
        let mut out = Vec::new();
        for i in 0..spans {
            let (a, b) = (points[i], points[(i + 1) % n]);
            let count = if segments == 1 || (a.corner && b.corner) {
                1
            } else {
                segments
            };
            out.extend(std::iter::repeat_n(i, count as usize));
        }
        if !closed {
            out.push(n - 2);
        }
        out
    }
    /// Which drawn span the outline segment `segment` (from sample `segment` to the next) is in.
    pub(crate) fn span_of_segment(&self, segment: usize) -> Option<Span> {
        let outcome = self.outcome()?;
        let span = *outcome.spans.get(segment)?;
        if !self.mirrored() {
            return Some(Span {
                after: span,
                mirrored: false,
            });
        }
        let m = self.drawing.points.len().checked_sub(1)?;
        Some(if span < m {
            Span {
                after: span,
                mirrored: false,
            }
        } else {
            Span {
                after: (2 * m).checked_sub(span + 1)?,
                mirrored: true,
            }
        })
    }
}

/// A Torno whose mesh would pass what a mesh holds, refused before the lathe is turned: the
/// counts are the least the lathe could make of `samples`, so nothing it would accept is
/// refused. The words are the mesh's own.
fn too_big(shape: &Shape, samples: usize, closed: bool) -> Option<&'static str> {
    let Shape::Lathe(lathe) = shape else {
        return None;
    };
    let sides = lathe.sides as usize;
    let (faces, vertices) = if closed {
        (sides * samples, sides * samples)
    } else {
        (
            sides * samples.saturating_sub(1),
            sides * samples.saturating_sub(2) + 2,
        )
    };
    if faces > MAX_FACES {
        Some("Limite de 200.000 faces por malha.")
    } else if vertices > MAX_VERTICES {
        Some("Limite de 250.000 vértices por malha.")
    } else {
        None
    }
}

fn line_origin(settings: &Settings) -> Vec2 {
    match settings.line {
        Line::Vertical => Vec2::new(settings.axis_offset, 0.),
        Line::Horizontal => Vec2::new(0., settings.axis_offset),
    }
}
/// `at`, in plane coordinates, moved onto the line of `settings`.
fn onto(settings: &Settings, at: Vec2) -> Vec2 {
    match settings.line {
        Line::Vertical => Vec2::new(settings.axis_offset, at.y),
        Line::Horizontal => Vec2::new(at.x, settings.axis_offset),
    }
}
/// How far `at` is from the line of `settings`, signed.
fn across(settings: &Settings, at: Vec2) -> f32 {
    match settings.line {
        Line::Vertical => at.x - settings.axis_offset,
        Line::Horizontal => at.y - settings.axis_offset,
    }
}
/// `at` lies on the line of `settings`, as the core measures it: relative to the size of
/// `points` with `at` among them.
fn lies_on(points: &[Point], settings: &Settings, at: Vec2) -> bool {
    let mut all: Vec<Vec2> = points.iter().map(|p| p.at).collect();
    all.push(at);
    across(settings, at).abs() <= ON_LINE * core::size(&all)
}
/// A mirrored half checked again against its line, after the line or the kind changed: the
/// first point goes onto the line, and the half is closed only when its last point lies on the
/// line too and some point is off it. Then clicks go on where they would on a half drawn so.
fn settle_half(drawing: &mut Drawing) {
    let settings = drawing.settings;
    if let Some(first) = drawing.points.first_mut() {
        first.at = onto(&settings, first.at);
    }
    let points = &drawing.points;
    let ends = points.len() >= 2
        && points
            .last()
            .is_some_and(|p| lies_on(points, &settings, p.at))
        && points.iter().any(|p| !lies_on(points, &settings, p.at));
    if ends && let Some(last) = drawing.points.last_mut() {
        last.at = onto(&settings, last.at);
    }
    drawing.closed = ends;
    drawing.ended = false;
    if ends {
        freeze_thickness(drawing);
    }
}

/// Sets the plate's thickness to its default the first time the outline closes, so it stays
/// what it was when the outline later changes.
fn freeze_thickness(drawing: &mut Drawing) {
    if drawing.settings.thickness.is_none() {
        drawing.settings.thickness = Some(default_thickness(drawing));
    }
}

/// A fifth of the smaller side of the outline's bounds, to two significant digits.
fn default_thickness(drawing: &Drawing) -> f32 {
    let mut points: Vec<Vec2> = drawing.points.iter().map(|p| p.at).collect();
    if drawing.settings.mirror {
        // The half stands for twice its width across the line.
        let settings = &drawing.settings;
        let mirrored: Vec<Vec2> = points
            .iter()
            .map(|p| match settings.line {
                Line::Vertical => Vec2::new(2. * settings.axis_offset - p.x, p.y),
                Line::Horizontal => Vec2::new(p.x, 2. * settings.axis_offset - p.y),
            })
            .collect();
        points.extend(mirrored);
    }
    let Some(first) = points.first().copied() else {
        return 0.;
    };
    let (min, max) = points
        .iter()
        .fold((first, first), |(min, max), p| (min.min(*p), max.max(*p)));
    let side = (max - min).min_element();
    let side = if side > 0. {
        side
    } else {
        (max - min).max_element()
    };
    significant(side * THICKNESS_SHARE).min(MAX_THICKNESS)
}

/// `value` rounded to two significant digits.
pub(crate) fn significant(value: f32) -> f32 {
    if !value.is_finite() || value <= 0. {
        return 0.;
    }
    // In f64, so 0,076 comes out as the f32 nearest to it.
    let value = f64::from(value);
    let step = 10f64.powf(value.log10().floor() - 1.);
    ((value / step).round() * step) as f32
}

/// Where the new piece's pivot goes, in curve coordinates: the middle of a plate's outline, on
/// the middle line when it is mirrored, and for a Torno the point of the axis at the lowest end
/// of the profile, so a vase stands on its pivot.
fn anchor(outline: &[Vec2], curve: &Curve, settings: &Settings) -> Vec2 {
    let points: Vec<Vec2> = if outline.is_empty() {
        curve.points.iter().map(|p| p.at).collect()
    } else {
        outline.to_vec()
    };
    let Some(first) = points.first().copied() else {
        return Vec2::ZERO;
    };
    let (min, max) = points
        .iter()
        .fold((first, first), |(min, max), p| (min.min(*p), max.max(*p)));
    match settings.kind {
        Kind::Plate => {
            let middle = (min + max) * 0.5;
            match curve.mirror {
                Some(Line::Vertical) => Vec2::new(0., middle.y),
                Some(Line::Horizontal) => Vec2::new(middle.x, 0.),
                None => middle,
            }
        }
        Kind::Lathe => match settings.line {
            Line::Vertical => Vec2::new(0., min.y),
            Line::Horizontal => Vec2::new(min.x, 0.),
        },
    }
}

/// Where the new piece goes under `parent` (its world matrix) and the frame the core builds
/// with: curve coordinates to the new piece's space, `anchor` at its origin. The piece itself
/// has no rotation or scale of its own.
pub(crate) fn placement(
    frame: &Frame,
    line_origin: Vec2,
    anchor: Vec2,
    parent: Mat4,
) -> Result<(Vec3, Mat4), String> {
    if !parent.is_finite() || parent.determinant().abs() <= 1e-8 {
        return Err(FLAT_DESTINATION.into());
    }
    let world = frame.matrix() * Mat4::from_translation(line_origin.extend(0.));
    let inverse = parent.inverse();
    let position = inverse.transform_point3(world.transform_point3(anchor.extend(0.)));
    Ok((
        position,
        Mat4::from_translation(-position) * inverse * world,
    ))
}

/// The words of an end of a Torno profile, as the card and its caps name it.
pub(crate) fn end_name(end: End, axis: Line, capital: bool) -> &'static str {
    match (axis, end.low, capital) {
        (Line::Vertical, true, false) => "embaixo",
        (Line::Vertical, true, true) => "Embaixo",
        (Line::Vertical, false, false) => "em cima",
        (Line::Vertical, false, true) => "Em cima",
        (Line::Horizontal, true, false) => "à esquerda",
        (Line::Horizontal, true, true) => "À esquerda",
        (Line::Horizontal, false, false) => "à direita",
        (Line::Horizontal, false, true) => "À direita",
    }
}
/// "Tampar embaixo", "Tampar à direita".
pub(crate) fn cap_label(end: End, axis: Line) -> String {
    format!("Tampar {}", end_name(end, axis, false))
}
/// The two buttons that keep one side of a closed silhouette, Positive first.
pub(crate) fn half_labels(axis: Line) -> [&'static str; 2] {
    match axis {
        Line::Vertical => ["Usar a metade da direita", "Usar a da esquerda"],
        Line::Horizontal => ["Usar a metade de cima", "Usar a de baixo"],
    }
}
/// What the card says of the ends of an open Torno: one that touches the axis closes by
/// itself, an open one shows only its outside.
pub(crate) fn ends_hint(
    ends: [Option<(bool, End)>; 2],
    caps: [bool; 2],
    axis: Line,
) -> Option<String> {
    let mut parts = Vec::new();
    let mut last_open = None;
    let mut order: Vec<(bool, End, bool)> = ends
        .iter()
        .zip(caps)
        .filter_map(|(end, cap)| end.map(|(on, end)| (on, end, cap)))
        .collect();
    // Lower end first, as the person reads the piece.
    order.sort_by_key(|(_, end, _)| !end.low);
    for (on_axis, end, capped) in order {
        let place = end_name(end, axis, true);
        if on_axis {
            parts.push(format!("{place} o perfil toca o eixo e fecha sozinho."));
        } else if !capped {
            last_open = Some(parts.len());
            parts.push(format!("{place} fica a boca aberta."));
        }
    }
    // The last open mouth says how to see inside, as the board reads.
    if let Some(i) = last_open {
        let part = parts[i].trim_end_matches('.').to_owned();
        parts[i] = format!("{part}: para ver o lado de dentro, use Dar espessura depois.");
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// "0,48 × 0,36 × 0,07 m".
pub(crate) fn measures(size: Vec3) -> String {
    let metres = |v: f32| format!("{v:.2}").replace('.', ",");
    format!(
        "Medidas: {} × {} × {} m",
        metres(size.x),
        metres(size.y),
        metres(size.z)
    )
}

#[cfg(test)]
mod tests;
