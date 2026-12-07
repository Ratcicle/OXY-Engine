//! The Carimbo: a brush that copies the texture onto itself. Ctrl+click, on the panel or on the
//! piece, marks the pixel to copy from; the strokes are the brush's own, with the colours of the
//! core's [`StrokeSource`]. Inside a stroke the source goes along with the brush, always the same
//! whole pixels away.
//!
//! In Fixo every stroke starts at the marked pixel. In Alinhado the first one does, and how far
//! its source was is tied to the mark for the strokes that follow. The tie goes when the origin
//! is marked again, when the mode changes, and when an undo takes back the stroke that made it.
//!
//! The origin is a place on one texture of one size, never in the project, the preferences nor
//! the undo. It stays through the undo, the other tools, another scene and an agent's painting.
//! What moves the pixels, or puts another image there, forgets it ([`Stamp::forget`] and
//! [`Stamp::follow_batch`]): another size, a UV edit that carries the painting, another file for
//! the texture. Another project starts the Studio over, without it.
use super::{RING, RING_SHADOW, panel::outline, zoom};
use crate::app::Editor;
use crate::studio::{PaintTool, Studio};
use egui::{Modifiers, Painter, Pos2, Rect, Ui, Vec2, vec2};
use oxy_core::{
    document::Id,
    painting::{BrushShape, StrokeSource},
};
use oxy_render::PickHit;
use std::f32::consts::TAU;

/// The marker of the origin: the radius of its ring and how long each arm of its cross is, in
/// points of the screen at any zoom.
const MARK_RING: f32 = 10.;
const MARK_ARM: f32 = 6.;
/// A dash and the gap after it, 4 points each, around where the stroke reads.
const PERIOD: f32 = 8.;

/// What the undo has of the stroke that tied the origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TieStep {
    /// Nothing: it changed no pixel so far.
    None,
    /// It is in the step still open.
    Open,
    /// The step with this id; the first one, when a save closed a step halfway.
    Closed(u64),
}

/// Alinhado, after its first stroke: from the brush to the pixel it copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tie {
    offset: [i64; 2],
    step: TieStep,
}

/// The pixel marked to copy from, and the image it is of.
#[derive(Clone, Debug, PartialEq)]
struct Origin {
    texture: Id,
    /// On an image of another size the pixel is another place.
    size: [u32; 2],
    pixel: [u32; 2],
    tie: Option<Tie>,
}

/// The origin of the Carimbo, once there is one.
#[derive(Debug, Default)]
pub(crate) struct Stamp(Option<Origin>);

impl Stamp {
    fn mark(&mut self, texture: Id, size: [u32; 2], pixel: [u32; 2]) {
        self.0 = Some(Origin {
            texture,
            size,
            pixel,
            tie: None,
        });
    }
    /// The marked pixel, when it is of the texture `id`, an image of `size`.
    pub(super) fn on(&self, id: &str, size: [u32; 2]) -> Option<[u32; 2]> {
        let origin = self.0.as_ref()?;
        (origin.texture == id && origin.size == size).then_some(origin.pixel)
    }
    /// The texture `id` is another image from now on, or its pixels are in other places.
    pub(crate) fn forget(&mut self, id: &str) {
        if self.0.as_ref().is_some_and(|origin| origin.texture == id) {
            self.0 = None;
        }
    }
    /// An agent's batch changed these textures. The origin stays, unless its texture is one of
    /// them and the batch `moved` the pixels or left it in another size.
    pub(crate) fn follow_batch(
        &mut self,
        changed: &[Id],
        moved: bool,
        size: impl Fn(&str) -> Option<[u32; 2]>,
    ) {
        if let Some(origin) = &self.0
            && changed.contains(&origin.texture)
            && (moved || size(&origin.texture) != Some(origin.size))
        {
            self.0 = None;
        }
    }
    fn tie(&mut self) -> Option<&mut Tie> {
        self.0.as_mut()?.tie.as_mut()
    }
    /// The next stroke starts at the marked pixel again.
    fn untie(&mut self) {
        if let Some(origin) = &mut self.0 {
            origin.tie = None;
        }
    }
    /// From each pixel of a stroke that starts at the point `first`, in pixels of the image, to
    /// the one it copies, and whether this stroke is the one that ties them.
    fn offset(&mut self, first: [f32; 2], fixed: bool) -> Option<([i64; 2], bool)> {
        let origin = self.0.as_mut()?;
        if !fixed && let Some(tie) = origin.tie {
            return Some((tie.offset, false));
        }
        // Through i32, so that a point far away never overflows.
        let offset = [0, 1].map(|axis: usize| {
            i64::from(origin.pixel[axis]) - i64::from(first[axis].floor() as i32)
        });
        if !fixed {
            origin.tie = Some(Tie {
                offset,
                step: TieStep::None,
            });
        }
        Some((offset, !fixed))
    }
    /// The stroke that tied the origin changed pixels, in the step now open.
    fn painted(&mut self) {
        if let Some(tie) = self.tie()
            && tie.step == TieStep::None
        {
            tie.step = TieStep::Open;
        }
    }
    /// The open step closed, as the step `id` of the undo, or with nothing changed.
    pub(crate) fn step_closed(&mut self, id: Option<u64>) {
        if let Some(tie) = self.tie()
            && tie.step == TieStep::Open
        {
            tie.step = id.map_or(TieStep::None, TieStep::Closed);
        }
    }
    /// The step `id` was undone.
    pub(crate) fn step_undone(&mut self, id: u64) {
        if self
            .tie()
            .is_some_and(|tie| tie.step == TieStep::Closed(id))
        {
            self.untie();
        }
    }
}

impl Studio {
    /// Whether a press with these keys marks the origin of the Carimbo. Alt picks a colour with
    /// any tool, also together with Ctrl. On a keyboard with AltGr, such as ABNT2, winit tells of
    /// that key as no modifier at all: AltGr+click is a plain click, as with the other tools.
    pub(crate) fn marks_origin(&self, modifiers: Modifiers) -> bool {
        self.tool == PaintTool::Stamp && modifiers.ctrl && !modifiers.alt
    }
    /// Whether a click with these keys takes what is under the pointer, a colour or the origin of
    /// the Carimbo, and paints nothing. Ctrl in the middle of a stroke changes nothing.
    pub(super) fn click_picks(&self, modifiers: Modifiers) -> bool {
        modifiers.alt || self.marks_origin(modifiers) && self.gesture.clone.is_none()
    }
    /// Fixo lets the tie of Alinhado go: back in that mode, a stroke starts at the mark again.
    pub(super) fn follow_stamp_mode(&mut self) {
        if self.options.kept.stamp_fixed {
            self.stamp.untie();
        }
    }
    /// What the stroke in progress copies. `first` is where it starts, when this is its first
    /// part. None without an origin.
    pub(super) fn clone_source(&mut self, first: [f32; 2]) -> Option<StrokeSource<'static>> {
        if self.gesture.clone.is_none() {
            let fixed = self.options.kept.stamp_fixed;
            let (offset, ties) = self.stamp.offset(first, fixed)?;
            self.gesture.clone = Some(offset);
            self.gesture.ties = ties;
        }
        self.gesture.clone.map(|offset| StrokeSource {
            offset,
            image: None,
        })
    }
    /// The stroke in progress changed pixels.
    pub(super) fn clone_painted(&mut self) {
        if self.gesture.ties {
            self.stamp.painted();
        }
    }
}

impl Editor {
    /// The Carimbo copies from `pixel` of the texture on screen from now on.
    pub(super) fn mark_stamp_origin(&mut self, pixel: [u32; 2]) {
        let Some(id) = self.texture_id() else { return };
        if let Some(size) = self.state.images.get(&id).map(|image| image.size()) {
            self.studio.stamp.mark(id, size, pixel);
        }
    }
    /// [`Self::mark_stamp_origin`] with the pixel the selected piece shows at `hit`.
    pub(crate) fn mark_stamp_on_piece(&mut self, hit: &PickHit) {
        let image = self.texture_id().and_then(|id| self.state.images.get(&id));
        if let Some(pixel) = image.map(|image| image.uv_pixel(hit.uv)) {
            self.mark_stamp_origin(pixel);
        }
    }
    /// The pixel the Carimbo copies from, when it was marked on the texture on screen.
    pub(super) fn stamp_origin(&self) -> Option<[u32; 2]> {
        let id = self.texture_id()?;
        let size = self.state.images.get(&id)?.size();
        self.studio.stamp.on(&id, size)
    }
    /// With the Carimbo, the marker of the origin over the image of `size` drawn in `rect`, and
    /// during a stroke, on the piece too, the outline of the brush in dashes where it is reading.
    pub(super) fn draw_stamp(&self, ui: &Ui, painter: &Painter, rect: Rect, size: [u32; 2]) {
        let origin = self.stamp_origin();
        let Some(origin) = origin.filter(|_| self.studio.tool == PaintTool::Stamp) else {
            return;
        };
        let on_screen = |pixel: [f32; 2]| {
            let uv = [0, 1].map(|axis: usize| pixel[axis] / size[axis].max(1) as f32);
            zoom::position_of(rect, uv)
        };
        let center = on_screen(origin.map(|at| at as f32 + 0.5));
        for stroke in [RING_SHADOW, RING] {
            painter.circle_stroke(center, MARK_RING, stroke);
            for arm in [vec2(MARK_ARM, 0.), vec2(0., MARK_ARM)] {
                painter.line_segment([center - arm, center + arm], stroke);
            }
        }
        let Some(offset) = self.studio.gesture.clone else {
            return;
        };
        let brush = if self.studio.gesture.on_panel {
            // Past the edges too, where the stroke still follows the pointer.
            let pointer = ui.input(|i| i.pointer.latest_pos());
            pointer.map(|at| zoom::uv_at(rect, at))
        } else {
            self.studio.hover_uv
        };
        let Some(brush) = brush else { return };
        let reads = [0, 1].map(|axis: usize| {
            (brush[axis] * size[axis] as f32).floor() + 0.5 + offset[axis] as f32
        });
        let options = &self.studio.options;
        let radius = (options.radius * rect.width() / size[0].max(1) as f32).max(2.);
        let center = on_screen(reads);
        outline(painter, center, radius, options.shape, RING_SHADOW);
        for dash in dashes(center, radius, options.shape, painter.clip_rect()) {
            painter.add(egui::Shape::line(dash, RING));
        }
    }
}

/// The dashes around a brush of `radius` points at `center`: a whole number of them, so a period
/// is only nearly [`PERIOD`]. Only those that may show in `clip` are built, for a large brush
/// under a large zoom has tens of thousands.
fn dashes(center: Pos2, radius: f32, shape: BrushShape, clip: Rect) -> Vec<Vec<Pos2>> {
    if !center.is_finite() || !radius.is_finite() || !clip.is_positive() {
        return Vec::new();
    }
    // A line just past the edge still shows half of its width.
    let clip = clip.expand(1.);
    match shape {
        BrushShape::Round => round_dashes(center, radius, clip),
        BrushShape::Square => square_dashes(center, radius, clip),
    }
}

fn round_dashes(center: Pos2, radius: f32, clip: Rect) -> Vec<Vec<Pos2>> {
    let corners = [
        clip.left_top(),
        clip.right_top(),
        clip.right_bottom(),
        clip.left_bottom(),
    ];
    let farthest = corners.map(|at| at.distance(center));
    let farthest = farthest.into_iter().fold(0., f32::max);
    // The circle goes around all that shows, or beside it.
    if radius > farthest || radius < clip.distance_to_pos(center) {
        return Vec::new();
    }
    let count = (TAU * radius / PERIOD).round().max(3.);
    let period = TAU / count;
    let (first, last) = if clip.contains(center) {
        (0., count)
    } else {
        // Seen from outside, what shows is within a quarter of a turn of its middle.
        let middle = (clip.center() - center).angle();
        let turns = corners.map(|at| {
            let turn = (at - center).angle() - middle;
            turn - TAU * (turn / TAU).round()
        });
        let least = middle + turns.into_iter().fold(0., f32::min);
        let most = middle + turns.into_iter().fold(0., f32::max);
        ((least / period).floor() - 1., (most / period).ceil() + 1.)
    };
    // In a small circle each dash bends.
    let bends = (period * 0.5 / 0.25).ceil().max(1.) as usize;
    (0..(last - first).min(count) as usize)
        .map(|dash| {
            let start = (first + dash as f32) * period;
            let along = |bend: usize| start + period * 0.5 * bend as f32 / bends as f32;
            (0..=bends)
                .map(|bend| center + radius * Vec2::angled(along(bend)))
                .collect()
        })
        .collect()
}

fn square_dashes(center: Pos2, radius: f32, clip: Rect) -> Vec<Vec<Pos2>> {
    let square = Rect::from_center_size(center, Vec2::splat(2. * radius));
    let count = (2. * radius / PERIOD).round().max(1.);
    let period = 2. * radius / count;
    let mut found = Vec::new();
    // Clockwise, each side from its corner: the axis it runs along, where it is on the other,
    // the corner, and which way it goes.
    for (axis, across, corner, way) in [
        (0, square.min.y, square.min.x, 1.),
        (1, square.max.x, square.min.y, 1.),
        (0, square.max.y, square.max.x, -1.),
        (1, square.min.x, square.max.y, -1.),
    ] {
        if across < clip.min[1 - axis] || across > clip.max[1 - axis] {
            continue;
        }
        let ends = [clip.min, clip.max].map(|end| (end[axis] - corner) * way / period);
        let first = ends[0].min(ends[1]).floor().max(0.);
        let last = ends[0].max(ends[1]).ceil().min(count);
        let point = |along: f32| {
            let mut at = Pos2::ZERO;
            at[axis] = corner + way * along * period;
            at[1 - axis] = across;
            at
        };
        for dash in 0..(last - first).max(0.) as usize {
            let start = first + dash as f32;
            found.push(vec![point(start), point(start + 0.5)]);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn panel() -> Rect {
        Rect::from_min_size(pos2(100., 50.), vec2(400., 600.))
    }
    fn length(dashes: &[Vec<Pos2>]) -> f32 {
        let long = |dash: &Vec<Pos2>| dash.windows(2).map(|p| p[0].distance(p[1])).sum::<f32>();
        dashes.iter().map(long).sum()
    }

    #[test]
    fn the_dashes_are_four_points_long_and_go_around_the_brush() {
        let center = pos2(300., 300.);
        // The brush of the board, and one as large as the panel takes.
        for radius in [13., 26., 190.] {
            for (shape, around) in [
                (BrushShape::Round, TAU * radius),
                (BrushShape::Square, 8. * radius),
            ] {
                let found = dashes(center, radius, shape, panel());
                assert!((length(&found) / around - 0.5).abs() < 0.01, "{radius}");
                for dash in &found {
                    let long = length(std::slice::from_ref(dash));
                    assert!((3.6..=4.5).contains(&long), "{shape:?} {radius}: {long}");
                    for at in dash {
                        let by = (*at - center).abs();
                        let away = match shape {
                            BrushShape::Round => by.length(),
                            BrushShape::Square => by.max_elem(),
                        };
                        assert!((away - radius).abs() < 0.01, "{shape:?} {radius}: {away}");
                    }
                }
            }
        }
        // The smallest outline is still in dashes.
        assert_eq!(dashes(center, 2., BrushShape::Round, panel()).len(), 3);
        assert_eq!(dashes(center, 2., BrushShape::Square, panel()).len(), 4);
    }

    #[test]
    fn a_large_brush_builds_only_the_dashes_that_show() {
        for shape in [BrushShape::Round, BrushShape::Square] {
            for radius in [300., 2_000., 100_000.] {
                // Its right edge crosses the middle of the panel, from outside.
                let center = pos2(300. - radius, 350.);
                let found = dashes(center, radius, shape, panel());
                assert!(found.len() < 500, "{shape:?} {radius}: {}", found.len());
                let shows = |dash: &&Vec<Pos2>| dash.iter().all(|at| panel().contains(*at));
                let shown = found.iter().filter(shows).count();
                assert!(shown >= 70, "{shape:?} {radius}: {shown}");
                // All around the panel, and away from it, there is nothing to draw.
                let around = dashes(pos2(300., 350.), radius + 800., shape, panel());
                assert!(around.is_empty(), "{shape:?} {radius}");
                let away = dashes(pos2(-2. * radius, 350.), radius, shape, panel());
                assert!(away.is_empty(), "{shape:?} {radius}");
            }
        }
        let odd = dashes(pos2(f32::NAN, 0.), 9., BrushShape::Round, panel());
        assert!(odd.is_empty());
    }

    #[test]
    fn the_tie_goes_with_the_step_of_the_stroke_that_made_it() {
        let marked = || {
            let mut stamp = Stamp::default();
            stamp.mark("a".into(), [8, 8], [5, 6]);
            stamp
        };
        let mut stamp = marked();
        assert_eq!(stamp.offset([1.5, 2.9], false), Some(([4, 4], true)));
        stamp.painted();
        stamp.step_closed(Some(7));
        assert_eq!(stamp.offset([3.5, 3.5], false), Some(([4, 4], false)));
        // The steps of later strokes, and the second half of a stroke a save cut, are others.
        stamp.painted();
        stamp.step_closed(Some(8));
        stamp.step_undone(8);
        assert_eq!(stamp.offset([3.5, 3.5], false), Some(([4, 4], false)));
        stamp.step_undone(7);
        assert_eq!(stamp.offset([3.5, 3.5], false), Some(([2, 3], true)));
        // A stroke that changed nothing is in no step, so no undo takes it back.
        stamp.step_closed(Some(9));
        stamp.step_undone(9);
        assert_eq!(stamp.offset([0.5, 0.5], false), Some(([2, 3], false)));
        // So is one whose step closed with nothing changed.
        let mut stamp = marked();
        stamp.offset([1.5, 2.5], false);
        stamp.painted();
        stamp.step_closed(None);
        stamp.step_closed(Some(3));
        stamp.step_undone(3);
        assert_eq!(stamp.offset([0.5, 0.5], false), Some(([4, 4], false)));
        // Past the image the first point is still a whole pixel away.
        assert_eq!(marked().offset([-0.5, 9.5], true), Some(([6, -3], false)));
    }
}
