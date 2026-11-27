//! The pointer over a curve being drawn: what is under it, and what a click, a drag or a press
//! on the tab of the line does. Everything is decided from the drawing as the view shows it, in
//! screen points, so each rule is tested without a window.
//!
//! While the curve is open a click adds a point at its end, also over the drawn line: a click on
//! the line never puts one in the middle, which needs Shift. A click on a point picks it (on the
//! first point, it closes the outline), a double click on the last one ends the curve, and a
//! press on a point that moves drags it. A second click where the last point was put adds
//! nothing, so a double click never stacks two points. The middle line or the axis moves only by
//! its tab, never by a press on the line, so a point clicked on it does not take it along.
use super::tool::{CurveTool, Field, LINE_REACH};
use egui::{Pos2, Rect};
use glam::Vec2;
use oxy_core::geometry::curve::Line;
use oxy_render::collider_debug::segment_distance;

/// How near a clicked point the pointer takes it, in screen points.
pub(crate) const POINT_REACH: f32 = 8.;
/// How near the middle line or the axis a new or dragged point lands on it.
pub(crate) const LINE_SNAP: f32 = 8.;
/// How near the drawn line Shift+click puts a point in it.
pub(crate) const INSERT_REACH: f32 = 8.;
/// How far a press goes before it is a drag and not a click: the selection's threshold.
pub(crate) const DRAG_THRESHOLD: f32 = 4.;
/// The tab the line is moved by, at its top end (its left end when it lies across).
pub(crate) const TAB_SIZE: egui::Vec2 = egui::vec2(60., 20.);
/// From the edge of the view to the tab.
const TAB_MARGIN: f32 = 8.;

/// What a double click on the last point says when it cannot end the curve.
pub(crate) const END_ON_LINE: &str =
    "Na metade espelhada, a curva termina num ponto sobre a linha do meio.";
pub(crate) const END_FEW_PLATE: &str = "Ponha ao menos 3 pontos para fechar o contorno.";
pub(crate) const END_FEW: &str = "Ponha ao menos 2 pontos para terminar a curva.";
/// A click away from the points once the curve is done.
pub(crate) const FINISHED: &str =
    "A curva já terminou: arraste os pontos, ou Shift+clique na linha para pôr um no meio.";
pub(crate) const NO_CORNER_POINT: &str =
    "Clique num ponto da curva para trocar entre suave e canto (V).";

/// The drawing as the view shows it this frame, in screen points.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shown {
    /// Each drawn point on the screen; none where the view cannot show it.
    pub points: Vec<Option<Pos2>>,
    /// The sampled line on the screen, one per sample.
    pub outline: Vec<Option<Pos2>>,
    pub outline_closed: bool,
    /// Two points of the middle line or the axis on the screen, while it is shown.
    pub line: Option<[Pos2; 2]>,
    /// The tab the line is moved by, while the camera is in the drawing's view.
    pub tab: Option<Rect>,
}
impl Shown {
    /// The segments of the outline, each from a sample to the next.
    pub(crate) fn segments(&self) -> impl Iterator<Item = (usize, Pos2, Pos2)> + '_ {
        let n = self.outline.len();
        let count = match n {
            0 | 1 => 0,
            _ if self.outline_closed => n,
            _ => n - 1,
        };
        (0..count).filter_map(move |k| Some((k, self.outline[k]?, self.outline[(k + 1) % n]?)))
    }
    /// The pointer is near enough the middle line or the axis to land on it.
    pub(crate) fn near_line(&self, pointer: Pos2) -> bool {
        self.line
            .is_some_and(|[a, b]| line_distance(pointer, a, b) < LINE_SNAP)
    }
}

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Target {
    /// The tab of the middle line or the axis.
    Tab,
    Point(usize),
    /// With Shift, on the drawn line: segment `segment` of the outline, `t` of the way along
    /// it, drawn `at`.
    Insert {
        segment: usize,
        t: f32,
        at: Pos2,
    },
    /// Anywhere else on the plane.
    Plane,
}

/// What is under `pointer`: the tab first, then the nearest point, then with `shift` the
/// nearest segment of the line.
pub(crate) fn target(shown: &Shown, pointer: Pos2, shift: bool) -> Target {
    if shown
        .tab
        .is_some_and(|tab| tab.expand(2.).contains(pointer))
    {
        return Target::Tab;
    }
    let point = shown
        .points
        .iter()
        .enumerate()
        .filter_map(|(i, p)| Some((i, p.as_ref()?.distance(pointer))))
        .filter(|(_, distance)| *distance < POINT_REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((index, _)) = point {
        return Target::Point(index);
    }
    if shift {
        let segment = shown
            .segments()
            .map(|(k, a, b)| (k, a, b, segment_distance(pointer, a, b)))
            .filter(|(.., distance)| *distance < INSERT_REACH)
            .min_by(|a, b| a.3.total_cmp(&b.3));
        if let Some((segment, a, b, _)) = segment {
            let t = along(pointer, a, b);
            return Target::Insert {
                segment,
                t,
                at: a.lerp(b, t),
            };
        }
    }
    Target::Plane
}

/// How far along `a`→`b` the point of it nearest `p` is, from 0 to 1.
fn along(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let length = ab.length_sq();
    if length <= f32::EPSILON {
        return 0.;
    }
    ((p - a).dot(ab) / length).clamp(0., 1.)
}
/// How far `p` is from the whole line through `a` and `b`.
fn line_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let length = ab.length();
    if length <= f32::EPSILON {
        return p.distance(a);
    }
    ((p - a).x * ab.y - (p - a).y * ab.x).abs() / length
}

/// What a click does, decided on its release.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Click {
    /// A point at the end of the open curve, where the click pressed.
    Append,
    /// The outline closes on its first point.
    Close,
    /// The open curve ends on its last point.
    End,
    /// The point becomes the one V and the card's Suave/Canto act on.
    Select(usize),
    /// A point goes into the line there.
    Insert { segment: usize, t: f32 },
    /// The curve is done: nothing is added, and the person is told how to go on.
    Finished,
}

/// A click on the first point closes the outline: an open one of three points or more, not a
/// mirrored half, which closes on the middle line.
pub(crate) fn can_close(tool: &CurveTool) -> bool {
    !tool.finished() && !tool.mirrored() && tool.drawing.points.len() >= 3
}

/// What a click released on `target` does; `double` when it is the second click of a double
/// click on the same point. A click on the tab does nothing.
pub(crate) fn click(tool: &CurveTool, target: Target, double: bool) -> Option<Click> {
    let n = tool.drawing.points.len();
    Some(match target {
        Target::Tab => return None,
        Target::Point(0) if can_close(tool) => Click::Close,
        Target::Point(i) if double && i + 1 == n && !tool.finished() => Click::End,
        Target::Point(i) => Click::Select(i),
        Target::Insert { segment, t, .. } => Click::Insert { segment, t },
        Target::Plane if tool.finished() => Click::Finished,
        Target::Plane => Click::Append,
    })
}

/// Why a double click on the last point did not end the curve.
pub(crate) fn end_refusal(tool: &CurveTool) -> &'static str {
    if tool.mirrored() {
        END_ON_LINE
    } else if tool.settings().kind == super::tool::Kind::Plate {
        END_FEW_PLATE
    } else {
        END_FEW
    }
}

/// Whether two clicks, the last at `last` on a point and this one at `at` on `index`, are the
/// same place twice: egui only times them, wherever each one lands.
pub(crate) fn repeats(last: Option<(Pos2, usize)>, at: Pos2, index: usize) -> bool {
    last.is_some_and(|(place, clicked)| clicked == index && place.distance(at) < DRAG_THRESHOLD)
}

/// Where a point pressed `at` on the plane goes, in plane coordinates: on the grid when the
/// card says so, and on the line when the pointer is near it on the screen. Alt suspends both.
pub(crate) fn place(tool: &CurveTool, at: Vec2, near_line: bool, alt: bool, grid: f32) -> Vec2 {
    let at = tool.snapped(at, alt, grid);
    if near_line && !alt && tool.line_shown() {
        tool.onto_line(at)
    } else {
        at
    }
}

/// The line held by its tab: where it was and where the press began on the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LineDrag {
    pub offset: f32,
    pub start: Vec2,
    /// It moved, so the tool holds a step for it.
    pub moved: bool,
}

/// Where the line goes while it is dragged and the pointer is `now` on the plane: it follows
/// across itself, on the grid when the card says so and Alt is not held, within its reach.
pub(crate) fn line_offset(
    tool: &CurveTool,
    drag: LineDrag,
    now: Vec2,
    alt: bool,
    grid: f32,
) -> f32 {
    let line = tool.settings().line;
    let across = |p: Vec2| match line {
        Line::Vertical => p.x,
        Line::Horizontal => p.y,
    };
    let offset = drag.offset + across(now) - across(drag.start);
    let point = match line {
        Line::Vertical => Vec2::new(offset, 0.),
        Line::Horizontal => Vec2::new(0., offset),
    };
    across(tool.snapped(point, alt, grid)).clamp(-LINE_REACH, LINE_REACH)
}

/// The point Shift+click puts on segment `segment` of the outline, `t` along it: after which
/// drawn point it goes, and where, in plane coordinates. On the mirrored side of a half it is
/// reflected back into the half, next to the drawn points it stands for.
pub(crate) fn insert_at(tool: &CurveTool, segment: usize, t: f32) -> Option<(usize, Vec2)> {
    let outline = &tool.outcome()?.outline;
    let n = outline.len();
    let (a, b) = (*outline.get(segment)?, outline[(segment + 1) % n]);
    let span = tool.span_of_segment(segment)?;
    let at = a.lerp(b, t.clamp(0., 1.));
    let at = if span.mirrored {
        match tool.settings().line {
            Line::Vertical => Vec2::new(-at.x, at.y),
            Line::Horizontal => Vec2::new(at.x, -at.y),
        }
    } else {
        at
    };
    Some((span.after, at + tool.line_origin()))
}

/// The tab of the line through `a` and `b`, at its top end in `rect` (the left end of a line
/// that lies across); none when the line misses the view there.
pub(crate) fn tab(line: [Pos2; 2], rect: Rect, which: Line) -> Option<Rect> {
    let [a, b] = line;
    let d = b - a;
    let center = match which {
        Line::Vertical => {
            let y = rect.top() + TAB_MARGIN + TAB_SIZE.y * 0.5;
            if d.y.abs() <= f32::EPSILON {
                return None;
            }
            Pos2::new(a.x + d.x * (y - a.y) / d.y, y)
        }
        Line::Horizontal => {
            let x = rect.left() + TAB_MARGIN + TAB_SIZE.x * 0.5;
            if d.x.abs() <= f32::EPSILON {
                return None;
            }
            Pos2::new(x, a.y + d.y * (x - a.x) / d.x)
        }
    };
    let tab = Rect::from_center_size(center, TAB_SIZE);
    (rect.contains(center) && center.is_finite()).then_some(tab)
}

/// The part of the whole line through `a` and `b` inside `rect`, to draw across the view.
pub(crate) fn across_rect(line: [Pos2; 2], rect: Rect) -> Option<[Pos2; 2]> {
    let [a, b] = line;
    let d = b - a;
    if d.length_sq() <= f32::EPSILON || !a.is_finite() || !b.is_finite() {
        return None;
    }
    // Liang-Barsky on the whole line.
    let (mut low, mut high) = (f32::NEG_INFINITY, f32::INFINITY);
    for (p, q) in [
        (-d.x, a.x - rect.left()),
        (d.x, rect.right() - a.x),
        (-d.y, a.y - rect.top()),
        (d.y, rect.bottom() - a.y),
    ] {
        if p.abs() <= f32::EPSILON {
            if q < 0. {
                return None;
            }
            continue;
        }
        let r = q / p;
        if p < 0. {
            low = low.max(r);
        } else {
            high = high.min(r);
        }
    }
    (low < high).then(|| [a + d * low, a + d * high])
}

/// What a press on the view holds until it is let go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Press {
    /// Down on a point at `start`: a click, or a drag once it moves.
    Point { index: usize, start: Pos2 },
    /// The point is being dragged: the tool holds the drag.
    Dragging,
    /// The middle line or the axis, by its tab.
    Line(LineDrag),
    /// Down anywhere else: a click when it is let go where it went down.
    Other { start: Pos2, target: Target },
}

/// The pointer's part of the tool, from frame to frame.
#[derive(Clone, Debug, Default)]
pub(crate) struct Pointer {
    pub press: Option<Press>,
    /// Where the last click was and on which point: a double click is the same place twice.
    pub last_click: Option<(Pos2, usize)>,
    /// What is under the pointer, for the marks and the status line.
    pub hover: Option<Target>,
}

/// One frame of the pointer over the view.
pub(crate) struct Input<'a> {
    /// Where the primary button went down on the view this frame.
    pub pressed: Option<Pos2>,
    pub down: bool,
    /// Where the pointer is, also off the view while a press holds it.
    pub latest: Option<Pos2>,
    /// Where the pointer is over the view, for what is under it.
    pub hover: Option<Pos2>,
    pub alt: bool,
    pub shift: bool,
    /// egui counts this release as the second (or third) click of a double click.
    pub double: bool,
    /// The view's grid, for the card's Encaixar na grade.
    pub grid: f32,
    /// Screen to plane coordinates; none off the plane.
    pub plane: &'a dyn Fn(Pos2) -> Option<Vec2>,
}

/// What the person is told after a frame of the pointer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Said {
    /// A refusal, kept in the Avisos.
    Warn(String),
    /// Only how to go on.
    Inform(&'static str),
}

/// One frame of the pointer: a press takes what is under it, a held press drags a point or the
/// line, and a release is a click where the press went down. Answers what to tell the person.
pub(crate) fn step(
    tool: &mut CurveTool,
    pointer: &mut Pointer,
    shown: &Shown,
    input: &Input,
) -> Option<Said> {
    if let Some(at) = input.pressed {
        pointer.press = match target(shown, at, input.shift) {
            Target::Tab => (input.plane)(at).map(|start| {
                // The drag is a step of its own, not the end of a value typed before.
                tool.keep_field(None);
                Press::Line(LineDrag {
                    offset: tool.settings().axis_offset,
                    start,
                    moved: false,
                })
            }),
            Target::Point(index) => Some(Press::Point { index, start: at }),
            target => Some(Press::Other { start: at, target }),
        };
    }
    let Some(press) = pointer.press else {
        pointer.hover = input.hover.map(|p| target(shown, p, input.shift));
        return None;
    };
    pointer.hover = None;
    if input.down {
        match press {
            Press::Point { index, start } => {
                if input
                    .latest
                    .is_some_and(|p| p.distance(start) >= DRAG_THRESHOLD)
                    && tool.begin_drag(index)
                {
                    pointer.press = Some(Press::Dragging);
                    pointer.last_click = None;
                    drag_point(tool, shown, input);
                }
            }
            Press::Dragging => drag_point(tool, shown, input),
            Press::Line(mut line) => {
                tool.hold_line(true);
                if let Some(now) = input.latest.and_then(input.plane) {
                    let mut settings = *tool.settings();
                    settings.axis_offset = line_offset(tool, line, now, input.alt, input.grid);
                    line.moved |= tool.set_settings(settings, Some(Field::Offset));
                    tool.keep_field(Some(Field::Offset));
                    pointer.press = Some(Press::Line(line));
                }
            }
            Press::Other { .. } => {}
        }
        return None;
    }
    pointer.press = None;
    match press {
        Press::Dragging => {
            tool.end_drag();
            None
        }
        Press::Line(_) => {
            tool.hold_line(false);
            tool.keep_field(None);
            None
        }
        Press::Point { index, start } => {
            let double = input.double && repeats(pointer.last_click, start, index);
            answer(
                tool,
                pointer,
                shown,
                input,
                Target::Point(index),
                start,
                double,
            )
        }
        Press::Other { start, target } => {
            if input
                .latest
                .is_some_and(|p| p.distance(start) >= DRAG_THRESHOLD)
            {
                // A drag over the plane is no click.
                return None;
            }
            answer(tool, pointer, shown, input, target, start, false)
        }
    }
}

/// The dragged point follows the pointer, snapped as a new point would be.
fn drag_point(tool: &mut CurveTool, shown: &Shown, input: &Input) {
    let Some(p) = input.latest else {
        return;
    };
    if let Some(at) = (input.plane)(p) {
        let at = place(tool, at, shown.near_line(p), input.alt, input.grid);
        tool.drag_to(at);
    }
}

/// Does what a click released on `target`, pressed `at`, does.
fn answer(
    tool: &mut CurveTool,
    pointer: &mut Pointer,
    shown: &Shown,
    input: &Input,
    target: Target,
    at: Pos2,
    double: bool,
) -> Option<Said> {
    pointer.last_click = None;
    let last_click = pointer.last_click.take();
    match click(tool, target, double)? {
        Click::Append => {
            let plane = (input.plane)(at)?;
            let placed = place(tool, plane, shown.near_line(at), input.alt, input.grid);
            // The second click of a double click where the last point went down (the grid may
            // have put it farther than a point's reach) or a point on the last one: nothing
            // is stacked, and a double click there ends the curve.
            let n = tool.drawing.points.len();
            let again = last_click.is_some_and(|(place, index)| {
                n > 0 && index + 1 == n && place.distance(at) < DRAG_THRESHOLD
            });
            if again || tool.repeats_last(placed) {
                if input.double && !tool.finished() {
                    return (!tool.end()).then(|| Said::Inform(end_refusal(tool)));
                }
                pointer.last_click = last_click;
                return None;
            }
            match tool.add_point(placed) {
                Ok(()) => {
                    pointer.last_click = Some((at, tool.drawing.points.len() - 1));
                    None
                }
                Err(refusal) => Some(Said::Warn(refusal)),
            }
        }
        Click::Close => {
            tool.close();
            pointer.last_click = Some((at, 0));
            None
        }
        Click::End => (!tool.end()).then(|| Said::Inform(end_refusal(tool))),
        Click::Select(index) => {
            tool.select_point(Some(index));
            pointer.last_click = Some((at, index));
            None
        }
        Click::Insert { segment, t } => {
            let (after, at) = insert_at(tool, segment, t)?;
            tool.insert_point(after, at).err().map(Said::Warn)
        }
        Click::Finished => {
            tool.select_point(None);
            Some(Said::Inform(FINISHED))
        }
    }
}

/// Esc, Ctrl+Z or the loss of focus while the pointer holds something: a dragged point or the
/// line goes back where it was, and nothing else happens. Answers whether one was held.
pub(crate) fn cancel_press(tool: &mut CurveTool, pointer: &mut Pointer) -> bool {
    match pointer.press.take() {
        Some(Press::Line(drag)) => {
            tool.hold_line(false);
            if drag.moved {
                tool.undo();
            }
            tool.keep_field(None);
            true
        }
        Some(Press::Dragging) | None => tool.cancel_drag(),
        // A click not yet let go stays one.
        Some(other) => {
            pointer.press = Some(other);
            tool.cancel_drag()
        }
    }
}

#[cfg(test)]
mod tests;
