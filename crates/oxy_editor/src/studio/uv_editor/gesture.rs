//! The box around the selection on the image and what its handles ask: where each handle is,
//! which one a press takes, the factors and the pivot of a scale, the angle of a turn, how far
//! a drag moves, and the piece after each of them.
use egui::{Pos2, Rect, Vec2};
use oxy_core::geometry::{
    EditableMesh,
    uv::{self, UvSelection},
};

/// Side of a square handle, in points.
pub(crate) const HANDLE_SIZE: f32 = 8.;
/// How far from the middle of a handle, across or down, a press still takes it.
const HANDLE_REACH: f32 = 7.;
/// How far from the box the round handle hangs, and its radius.
pub(crate) const ROTATE_DROP: f32 = 26.;
pub(crate) const ROTATE_RADIUS: f32 = 5.;
/// A side of the box shorter than this shows no handle in its middle: the corners take it all.
const SIDE_ROOM: f32 = 24.;
/// Inside a box smaller than this, a press moves the selection: the handles are taken from
/// outside it.
const SMALL_BOX: f32 = 18.;
/// How far the pointer goes from the press before the gesture is a drag, not a click.
pub(crate) const CLICK_SLOP: f32 = 4.;
/// The step of a turn with Shift held.
pub(crate) const ROTATE_STEP: f32 = std::f32::consts::PI / 12.;

/// A handle of the box around the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handle {
    /// A corner or the middle of a side, by the way it pulls across and down: -1, 0 or 1 each,
    /// never both 0.
    Scale([i8; 2]),
    /// The round one.
    Rotate,
}

/// The eight square handles: the corners first, which a press prefers, then the sides.
const SCALES: [[i8; 2]; 8] = [
    [-1, -1],
    [1, -1],
    [1, 1],
    [-1, 1],
    [0, -1],
    [1, 0],
    [0, 1],
    [-1, 0],
];

impl Handle {
    /// The QA name of the handle.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Rotate => "Alça UV: girar",
            Self::Scale([-1, -1]) => "Alça UV: canto de cima à esquerda",
            Self::Scale([1, -1]) => "Alça UV: canto de cima à direita",
            Self::Scale([1, 1]) => "Alça UV: canto de baixo à direita",
            Self::Scale([-1, 1]) => "Alça UV: canto de baixo à esquerda",
            Self::Scale([0, -1]) => "Alça UV: lado de cima",
            Self::Scale([1, 0]) => "Alça UV: lado direito",
            Self::Scale([0, 1]) => "Alça UV: lado de baixo",
            Self::Scale(_) => "Alça UV: lado esquerdo",
        }
    }
    /// The pointer over the handle.
    pub(crate) fn cursor(self) -> egui::CursorIcon {
        match self {
            Self::Rotate => egui::CursorIcon::Grab,
            Self::Scale([_, 0]) => egui::CursorIcon::ResizeHorizontal,
            Self::Scale([0, _]) => egui::CursorIcon::ResizeVertical,
            Self::Scale([across, down]) if across == down => egui::CursorIcon::ResizeNwSe,
            Self::Scale(_) => egui::CursorIcon::ResizeNeSw,
        }
    }
}

/// The box around the selection, as the panel draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TransformBox {
    /// The bounds of the selection on the screen.
    pub(crate) rect: Rect,
    /// The round handle stands over the top side: under the bottom one it would leave the panel.
    pub(crate) rotate_above: bool,
}
impl TransformBox {
    /// The box at `rect` in a panel whose image shows in `area`. The round handle hangs under
    /// the bottom side, unless only the room over the top side holds it.
    pub(crate) fn new(rect: Rect, area: Rect) -> Self {
        let reach = ROTATE_DROP + ROTATE_RADIUS;
        let below = rect.bottom() + reach <= area.bottom();
        let above = rect.top() - reach >= area.top();
        Self {
            rect,
            rotate_above: !below && above,
        }
    }
    /// The handles the box shows: the four corners, the middle of each side long enough to
    /// hold one, and the round handle.
    pub(crate) fn handles(&self) -> Vec<Handle> {
        SCALES
            .into_iter()
            .filter(|[across, down]| {
                (*across != 0 || self.rect.width() >= SIDE_ROOM)
                    && (*down != 0 || self.rect.height() >= SIDE_ROOM)
            })
            .map(Handle::Scale)
            .chain([Handle::Rotate])
            .collect()
    }
    /// The middle of the side the round handle hangs from.
    pub(crate) fn rotate_anchor(&self) -> Pos2 {
        let y = if self.rotate_above {
            self.rect.top()
        } else {
            self.rect.bottom()
        };
        Pos2::new(self.rect.center().x, y)
    }
    /// Where the middle of `handle` is on the screen.
    pub(crate) fn position(&self, handle: Handle) -> Pos2 {
        match handle {
            Handle::Scale([across, down]) => {
                let along = |pull: i8, low: f32, high: f32| match pull {
                    -1 => low,
                    1 => high,
                    _ => (low + high) * 0.5,
                };
                Pos2::new(
                    along(across, self.rect.left(), self.rect.right()),
                    along(down, self.rect.top(), self.rect.bottom()),
                )
            }
            Handle::Rotate => {
                let drop = if self.rotate_above {
                    -ROTATE_DROP
                } else {
                    ROTATE_DROP
                };
                self.rotate_anchor() + Vec2::new(0., drop)
            }
        }
    }
    /// The handle a press at `pointer` takes: the round one, then the nearest corner, then the
    /// nearest side. None inside a box too small to be moved by anything but its inside.
    pub(crate) fn handle_at(&self, pointer: Pos2) -> Option<Handle> {
        if pointer.distance(self.position(Handle::Rotate)) <= ROTATE_RADIUS + 3. {
            return Some(Handle::Rotate);
        }
        if self.rect.contains(pointer) && self.rect.size().min_elem() < SMALL_BOX {
            return None;
        }
        let reach = |handle: Handle| {
            let away = (pointer - self.position(handle)).abs();
            away.x.max(away.y)
        };
        let shown = self.handles();
        let nearest = |corners: bool| {
            shown
                .iter()
                .copied()
                .filter(|handle| match handle {
                    Handle::Scale([across, down]) => (*across != 0 && *down != 0) == corners,
                    Handle::Rotate => false,
                })
                .filter(|handle| reach(*handle) <= HANDLE_REACH)
                .min_by(|a, b| reach(*a).total_cmp(&reach(*b)))
        };
        nearest(true).or_else(|| nearest(false))
    }
}

/// What dragging a square handle asks of the selection, in pixels of the image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScaleEdit {
    /// How much the selection stretches across and down.
    pub(crate) factors: Vec2,
    /// The point that stays where it is.
    pub(crate) pivot: Vec2,
}
impl ScaleEdit {
    /// Where the box from `min` to `max` goes: its two opposite corners, in any order.
    pub(crate) fn applied(&self, min: Vec2, max: Vec2) -> [Vec2; 2] {
        [min, max].map(|corner| self.pivot + (corner - self.pivot) * self.factors)
    }
}

/// The scale a handle that pulls as `pull` asks for, on a selection whose bounds go from `min`
/// to `max`, after the pointer went `drag` from the press; all in pixels of the image.
///
/// A corner scales both ways away from the opposite corner, and a side one way from the
/// opposite side. The side or the corner dragged follows the pointer, to a line between pixels
/// with `snap`. With `proportional` both ways take one factor: that of the side dragged (the
/// other way then grows around the middle of the box), or of whichever way a corner changed
/// the most. A selection without length one way is not scaled that way.
pub(crate) fn scale_edit(
    pull: [i8; 2],
    min: Vec2,
    max: Vec2,
    drag: Vec2,
    proportional: bool,
    snap: bool,
) -> ScaleEdit {
    let mut factors = Vec2::ONE;
    let mut pivot = (min + max) * 0.5;
    for axis in 0..2 {
        let (edge, opposite) = match pull[axis] {
            1 => (max[axis], min[axis]),
            -1 => (min[axis], max[axis]),
            _ => continue,
        };
        pivot[axis] = opposite;
        let span = edge - opposite;
        if span.abs() <= f32::EPSILON {
            continue;
        }
        let mut to = edge + drag[axis];
        if snap {
            to = to.round();
        }
        factors[axis] = (to - opposite) / span;
    }
    if proportional {
        let lead = match pull {
            [_, 0] => 0,
            [0, _] => 1,
            _ if (factors.x - 1.).abs() >= (factors.y - 1.).abs() => 0,
            _ => 1,
        };
        factors = Vec2::splat(factors[lead]);
    }
    ScaleEdit { factors, pivot }
}

/// The turn the round handle asks for, in radians and clockwise on the screen: the angle, seen
/// from `center`, between where the button went down and where the pointer is. `stepped` rounds
/// it to [`ROTATE_STEP`].
pub(crate) fn rotation(center: Pos2, press: Pos2, pointer: Pos2, stepped: bool) -> f32 {
    use std::f32::consts::{PI, TAU};
    // With y down, the angle of a point grows clockwise.
    let angle = |at: Pos2| (at.y - center.y).atan2(at.x - center.x);
    let turn = (angle(pointer) - angle(press) + PI).rem_euclid(TAU) - PI;
    if stepped {
        (turn / ROTATE_STEP).round() * ROTATE_STEP
    } else {
        turn
    }
}

/// How far, in UV, a drag of `drag` moves `selection`: by whole pixels of an image of `size`
/// with `snap`, and never past the border of the image.
pub(crate) fn move_delta(
    mesh: &EditableMesh,
    selection: &UvSelection,
    drag: glam::Vec2,
    size: [u32; 2],
    snap: bool,
) -> glam::Vec2 {
    let wanted = if snap {
        uv::snap_delta(drag, size)
    } else {
        drag
    };
    uv::clamp_translation(mesh, selection, wanted)
}

/// What a gesture asks of the selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Change {
    /// By this much, in UV.
    Move(glam::Vec2),
    Scale(ScaleEdit),
    /// By `angle` radians, clockwise, around `pivot` in pixels of the image.
    Rotate {
        angle: f32,
        pivot: Vec2,
    },
}

/// The piece after `change` to `selection` on an image of `size`, by the core's own edits.
/// With `snap`, a move and a scale then put the points of the selection on the corners of the
/// pixels; a turn never does. Nothing when the piece would be as it was; the core's sentence
/// when it refuses.
pub(crate) fn changed(
    before: &EditableMesh,
    selection: &UvSelection,
    change: Change,
    size: [u32; 2],
    snap: bool,
) -> Result<Option<EditableMesh>, String> {
    let pixels = glam::Vec2::new(size[0].max(1) as f32, size[1].max(1) as f32);
    let in_uv = |at: Vec2| glam::Vec2::new(at.x, at.y) / pixels;
    let (mesh, snaps) = match change {
        Change::Move(delta) if delta == glam::Vec2::ZERO => return Ok(None),
        Change::Move(delta) => (uv::translate(before, selection, delta, size)?, snap),
        Change::Scale(edit) if edit.factors == Vec2::ONE => return Ok(None),
        Change::Scale(edit) => {
            let factors = glam::Vec2::new(edit.factors.x, edit.factors.y);
            let pivot = Some(in_uv(edit.pivot));
            (uv::scale(before, selection, factors, pivot, size)?, snap)
        }
        Change::Rotate { angle, pivot } => {
            if angle == 0. {
                return Ok(None);
            }
            let turned = uv::rotate(before, selection, angle, Some(in_uv(pivot)), size)?;
            (turned, false)
        }
    };
    // Faces thinner than a pixel stay where the edit left them.
    let mesh = match snaps.then(|| uv::snap_to_pixels(&mesh, selection, size)) {
        Some(Ok(snapped)) => snapped.mesh,
        _ => mesh,
    };
    Ok((!uv::changed_faces(before, &mesh).is_empty()).then_some(mesh))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};
    use oxy_core::{
        document::Primitive,
        geometry::{
            ComponentId,
            primitives::{self, Parameters},
        },
    };

    fn rect() -> Rect {
        Rect::from_min_max(pos2(100., 200.), pos2(180., 320.))
    }
    fn area() -> Rect {
        Rect::from_min_max(pos2(0., 0.), pos2(600., 600.))
    }

    #[test]
    fn the_box_has_a_handle_on_each_corner_and_side_and_a_round_one_below() {
        let around = TransformBox::new(rect(), area());
        assert!(!around.rotate_above);
        let handles = around.handles();
        assert_eq!(handles.len(), 9);
        for (handle, at) in [
            (Handle::Scale([-1, -1]), pos2(100., 200.)),
            (Handle::Scale([1, -1]), pos2(180., 200.)),
            (Handle::Scale([1, 1]), pos2(180., 320.)),
            (Handle::Scale([-1, 1]), pos2(100., 320.)),
            (Handle::Scale([0, -1]), pos2(140., 200.)),
            (Handle::Scale([1, 0]), pos2(180., 260.)),
            (Handle::Scale([0, 1]), pos2(140., 320.)),
            (Handle::Scale([-1, 0]), pos2(100., 260.)),
            (Handle::Rotate, pos2(140., 320. + ROTATE_DROP)),
        ] {
            assert!(handles.contains(&handle), "{handle:?}");
            assert_eq!(around.position(handle), at, "{handle:?}");
            // A press on it, or a few points off, takes it.
            assert_eq!(around.handle_at(at), Some(handle));
            assert_eq!(around.handle_at(at + vec2(3., -2.)), Some(handle));
        }
        // Each one has a name of its own for the flows.
        let names: std::collections::HashSet<_> =
            handles.iter().map(|handle| handle.label()).collect();
        assert_eq!(names.len(), 9);
        // Inside the box and away from it, no handle.
        assert_eq!(around.handle_at(pos2(140., 260.)), None);
        assert_eq!(around.handle_at(pos2(120., 230.)), None);
        assert_eq!(around.handle_at(pos2(300., 260.)), None);
        assert_eq!(around.handle_at(pos2(140., 320. + ROTATE_DROP + 14.)), None);
    }

    #[test]
    fn the_round_handle_stands_over_the_box_when_there_is_no_room_under_it() {
        // The selection reaches the bottom of the panel.
        let low = Rect::from_min_max(pos2(100., 480.), pos2(180., 590.));
        let around = TransformBox::new(low, area());
        assert!(around.rotate_above);
        assert_eq!(
            around.position(Handle::Rotate),
            pos2(140., 480. - ROTATE_DROP)
        );
        assert_eq!(around.rotate_anchor(), pos2(140., 480.));
        assert_eq!(
            around.handle_at(pos2(141., 480. - ROTATE_DROP)),
            Some(Handle::Rotate)
        );
        // With no room either way, it stays under the box.
        let tall = Rect::from_min_max(pos2(100., 10.), pos2(180., 590.));
        assert!(!TransformBox::new(tall, area()).rotate_above);
    }

    #[test]
    fn a_small_box_keeps_its_corners_and_is_moved_from_inside() {
        // Too short for a handle in the middle of its upright sides.
        let low = Rect::from_min_max(pos2(100., 200.), pos2(180., 214.));
        let around = TransformBox::new(low, area());
        let handles = around.handles();
        assert_eq!(handles.len(), 7);
        assert!(!handles.contains(&Handle::Scale([1, 0])));
        assert!(!handles.contains(&Handle::Scale([-1, 0])));
        assert!(handles.contains(&Handle::Scale([0, 1])));
        // A corner wins over the side beside it.
        let tiny = Rect::from_min_max(pos2(100., 200.), pos2(110., 210.));
        let around = TransformBox::new(tiny, area());
        assert_eq!(around.handles().len(), 5);
        // Inside it the press moves; just outside a corner, it scales.
        assert_eq!(around.handle_at(pos2(105., 205.)), None);
        assert_eq!(around.handle_at(pos2(101., 201.)), None);
        assert_eq!(
            around.handle_at(pos2(98., 198.)),
            Some(Handle::Scale([-1, -1]))
        );
        assert_eq!(
            around.handle_at(pos2(113., 212.)),
            Some(Handle::Scale([1, 1]))
        );
    }

    #[test]
    fn a_corner_scales_both_ways_from_the_opposite_corner() {
        let (min, max) = (vec2(85., 0.), vec2(170., 128.));
        // The bottom-right corner, pulled out: the top-left one stays.
        let edit = scale_edit([1, 1], min, max, vec2(85., 64.), false, false);
        assert_eq!(edit.pivot, min);
        assert_eq!(edit.factors, vec2(2., 1.5));
        assert_eq!(edit.applied(min, max), [min, vec2(255., 192.)]);
        // The top-left corner, pushed in: the bottom-right one stays.
        let edit = scale_edit([-1, -1], min, max, vec2(42.5, 32.), false, false);
        assert_eq!(edit.pivot, max);
        assert_eq!(edit.factors, vec2(0.5, 0.75));
        assert_eq!(edit.applied(min, max), [vec2(127.5, 32.), max]);
        // Past the opposite corner the selection is mirrored.
        let edit = scale_edit([1, 1], min, max, vec2(-170., 0.), false, false);
        assert_eq!(edit.factors, vec2(-1., 1.));
        // No drag, no change.
        let none = scale_edit([1, -1], min, max, Vec2::ZERO, false, false);
        assert_eq!(none.factors, Vec2::ONE);
        assert_eq!(none.pivot, vec2(85., 128.));
    }

    #[test]
    fn a_side_scales_one_way_from_the_opposite_side() {
        let (min, max) = (vec2(85., 0.), vec2(170., 128.));
        let edit = scale_edit([1, 0], min, max, vec2(17., 300.), false, false);
        assert_eq!(edit.factors, vec2(1.2, 1.));
        assert_eq!(edit.pivot.x, 85.);
        let edit = scale_edit([0, -1], min, max, vec2(40., 64.), false, false);
        assert_eq!(edit.factors, vec2(1., 0.5));
        assert_eq!(edit.pivot.y, 128.);
        assert_eq!(edit.applied(min, max), [vec2(85., 64.), max]);
        // With Shift the other way takes the same factor, around the middle of the box.
        let edit = scale_edit([1, 0], min, max, vec2(85., 0.), true, false);
        assert_eq!(edit.factors, vec2(2., 2.));
        assert_eq!(edit.pivot, vec2(85., 64.));
        assert_eq!(edit.applied(min, max), [vec2(85., -64.), vec2(255., 192.)]);
    }

    #[test]
    fn shift_on_a_corner_keeps_the_proportion() {
        let (min, max) = (vec2(0., 0.), vec2(80., 40.));
        // Across changes the most: it leads.
        let edit = scale_edit([1, 1], min, max, vec2(40., 4.), true, false);
        assert_eq!(edit.factors, vec2(1.5, 1.5));
        // Down changes the most.
        let edit = scale_edit([1, 1], min, max, vec2(8., 40.), true, false);
        assert_eq!(edit.factors, vec2(2., 2.));
        assert_eq!(edit.pivot, min);
        // A selection without height is scaled across alone, with or without Shift.
        let flat = scale_edit([1, 1], min, vec2(80., 0.), vec2(40., 30.), false, false);
        assert_eq!(flat.factors, vec2(1.5, 1.));
        let flat = scale_edit([1, 1], min, vec2(80., 0.), vec2(40., 30.), true, false);
        assert_eq!(flat.factors, vec2(1.5, 1.5));
    }

    #[test]
    fn with_the_snap_the_dragged_side_lands_on_a_line_between_pixels() {
        let (min, max) = (vec2(10.5, 4.), vec2(42.5, 36.));
        // The right side goes to 53.8, and lands on 54.
        let edit = scale_edit([1, 0], min, max, vec2(11.3, 0.), false, true);
        assert_eq!(edit.applied(min, max)[1].x, 54.);
        assert_eq!(edit.pivot.x, 10.5, "the other side stays off the grid");
        // A corner snaps each of its two sides.
        let edit = scale_edit([-1, 1], min, max, vec2(-3.2, 7.6), false, true);
        let [a, b] = edit.applied(min, max);
        assert_eq!((a.x, b.y), (7., 44.));
        assert_eq!((b.x, a.y), (42.5, 4.));
        // Without it the side stays under the pointer.
        let free = scale_edit([1, 0], min, max, vec2(11.3, 0.), false, false);
        assert!((free.applied(min, max)[1].x - 53.8).abs() < 1e-4);
        // A drag of less than half a pixel from a line stays on it.
        let still = scale_edit(
            [1, 0],
            vec2(10., 4.),
            vec2(42., 36.),
            vec2(0.4, 0.),
            false,
            true,
        );
        assert_eq!(still.factors, Vec2::ONE);
    }

    #[test]
    fn the_round_handle_turns_by_the_angle_seen_from_the_centre() {
        use std::f32::consts::{FRAC_PI_2, PI};
        let center = pos2(200., 200.);
        let below = pos2(200., 280.);
        let close = |a: f32, b: f32| (a - b).abs() < 1e-5;
        assert_eq!(rotation(center, below, below, false), 0.);
        // From under the centre to its left is a quarter turn clockwise on the screen.
        assert!(close(
            rotation(center, below, pos2(120., 200.), false),
            FRAC_PI_2
        ));
        assert!(close(
            rotation(center, below, pos2(280., 200.), false),
            -FRAC_PI_2
        ));
        // How far the pointer is from the centre does not count.
        assert!(close(
            rotation(center, below, pos2(-900., 200.), false),
            FRAC_PI_2
        ));
        // Half a turn is the same either way round, and the angle never jumps by a whole turn.
        assert!(close(
            rotation(center, below, pos2(200., 100.), false).abs(),
            PI
        ));
        let nearly = rotation(center, below, pos2(201., 100.), false);
        assert!(nearly < 0. && nearly > -PI, "{nearly}");
        // With Shift, in steps of 15 degrees.
        let pointer = center + vec2((70f32).to_radians().cos(), (70f32).to_radians().sin()) * 50.;
        assert!(close(
            rotation(center, below, pointer, false),
            (-20f32).to_radians()
        ));
        assert!(close(
            rotation(center, below, pointer, true),
            (-15f32).to_radians()
        ));
        let pointer = center + vec2((130f32).to_radians().cos(), (130f32).to_radians().sin()) * 9.;
        assert!(close(
            rotation(center, below, pointer, true),
            (45f32).to_radians()
        ));
        assert_eq!(rotation(center, below, pos2(203., 280.), true), 0.);
        assert_eq!(ROTATE_STEP.to_degrees().round(), 15.);
    }

    /// One square face from (64, 64) to (128, 128) on an image of 256 pixels.
    fn quad() -> (EditableMesh, UvSelection, ComponentId) {
        let plane = primitives::generate(Primitive::Plane, 8, Parameters::default()).unwrap();
        let mut data = plane.data().clone();
        for corner in data.faces.iter_mut().flat_map(|face| &mut face.corners) {
            corner.uv = corner.uv.map(|at| 0.25 + at * 0.25);
        }
        let mesh = EditableMesh::new(data).unwrap();
        let face = mesh.data().faces[0].id;
        let selection = UvSelection::from_faces(&mesh, &[face]);
        (mesh, selection, face)
    }
    const SIZE: [u32; 2] = [256, 256];
    /// The bounds of the face of `mesh`, in pixels: left, top, right, bottom.
    fn bounds(mesh: &EditableMesh, selection: &UvSelection) -> [f32; 4] {
        let rect = uv::bounds(mesh, selection).unwrap();
        [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(|at| at * 256.)
    }

    #[test]
    fn a_drag_moves_by_whole_pixels_and_stops_at_the_border() {
        let (mesh, selection, _) = quad();
        let pixels = |x: f32, y: f32| glam::Vec2::new(x, y) / 256.;
        assert_eq!(
            move_delta(&mesh, &selection, pixels(7.4, -2.6), SIZE, true),
            pixels(7., -3.)
        );
        // Ctrl suspends the snap: the selection follows the pointer.
        assert_eq!(
            move_delta(&mesh, &selection, pixels(7.4, -2.6), SIZE, false),
            pixels(7.4, -2.6)
        );
        // 64 pixels to the left and 128 to the right are all the room there is.
        assert_eq!(
            move_delta(&mesh, &selection, pixels(-500., 300.), SIZE, true),
            pixels(-64., 128.)
        );
        let moved = Change::Move(move_delta(&mesh, &selection, pixels(7.4, -2.6), SIZE, true));
        let after = changed(&mesh, &selection, moved, SIZE, true)
            .unwrap()
            .unwrap();
        assert_eq!(bounds(&after, &selection), [71., 61., 135., 125.]);
        // Nothing to do, nothing made.
        let still = Change::Move(glam::Vec2::ZERO);
        assert_eq!(changed(&mesh, &selection, still, SIZE, true), Ok(None));
    }

    #[test]
    fn a_move_and_a_scale_end_on_the_corners_of_the_pixels_and_a_turn_does_not() {
        let (mesh, selection, _) = quad();
        // Without the snap of the drag, a move ends between pixels; with the snap of the
        // release, its points go to the nearest corners.
        let by = Change::Move(glam::Vec2::new(7.4, -2.6) / 256.);
        let free = changed(&mesh, &selection, by, SIZE, false)
            .unwrap()
            .unwrap();
        let [left, top, ..] = bounds(&free, &selection);
        assert!((left - 71.4).abs() < 1e-3 && (top - 61.4).abs() < 1e-3);
        let snapped = changed(&mesh, &selection, by, SIZE, true).unwrap().unwrap();
        assert_eq!(bounds(&snapped, &selection), [71., 61., 135., 125.]);
        // A scale by a factor that leaves the far side between pixels.
        let scale = Change::Scale(ScaleEdit {
            factors: vec2(1.26, 1.),
            pivot: vec2(64., 64.),
        });
        let free = changed(&mesh, &selection, scale, SIZE, false)
            .unwrap()
            .unwrap();
        assert!((bounds(&free, &selection)[2] - 144.64).abs() < 1e-3);
        let snapped = changed(&mesh, &selection, scale, SIZE, true)
            .unwrap()
            .unwrap();
        assert_eq!(bounds(&snapped, &selection), [64., 64., 145., 128.]);
        // A turn keeps its angle, whatever the snap.
        let turn = Change::Rotate {
            angle: 0.3,
            pivot: vec2(96., 96.),
        };
        let turned = changed(&mesh, &selection, turn, SIZE, true)
            .unwrap()
            .unwrap();
        assert_eq!(
            turned,
            uv::rotate(&mesh, &selection, 0.3, Some(glam::Vec2::splat(0.375)), SIZE).unwrap()
        );
        // A scale that the snap brings back to where it was changes nothing.
        let hair = Change::Scale(ScaleEdit {
            factors: vec2(1.004, 1.),
            pivot: vec2(64., 64.),
        });
        assert_eq!(changed(&mesh, &selection, hair, SIZE, true), Ok(None));
        for none in [
            Change::Scale(ScaleEdit {
                factors: Vec2::ONE,
                pivot: vec2(64., 64.),
            }),
            Change::Rotate {
                angle: 0.,
                pivot: vec2(96., 96.),
            },
        ] {
            assert_eq!(changed(&mesh, &selection, none, SIZE, true), Ok(None));
        }
    }

    #[test]
    fn what_the_core_refuses_is_told_in_its_words() {
        let (mesh, selection, _) = quad();
        // Scaled until it leaves the image.
        let out = Change::Scale(ScaleEdit {
            factors: vec2(4., 1.),
            pivot: vec2(64., 64.),
        });
        let refused = changed(&mesh, &selection, out, SIZE, true).unwrap_err();
        assert!(
            refused.starts_with("A seleção sairia da imagem."),
            "{refused}"
        );
        // Flattened to a line.
        let flat = Change::Scale(ScaleEdit {
            factors: vec2(0., 1.),
            pivot: vec2(64., 64.),
        });
        let refused = changed(&mesh, &selection, flat, SIZE, true).unwrap_err();
        assert!(refused.contains("sem área na imagem"), "{refused}");
        // Turned around a corner far from its middle, out of the image.
        let far = Change::Rotate {
            angle: std::f32::consts::PI,
            pivot: vec2(0., 0.),
        };
        assert!(changed(&mesh, &selection, far, SIZE, false).is_err());
    }
}
