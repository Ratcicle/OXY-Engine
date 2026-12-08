//! The line of dashes that walks around the area of Selecionar área, over the texture, with
//! every tool of the Pintura tab. Only the part the panel shows is built, so a large area under a
//! large zoom costs what a small one does, and the walk asks for one frame a step.
use super::{RING, RING_SHADOW};
use egui::{Painter, Pos2, Rect, Ui};

/// The length of a dash, and of the gap after it, in points.
const DASH: f32 = 4.;
/// How many points the dashes walk in a second, one at a time.
pub(super) const PACE: f64 = 8.;
/// How far past the edge of the panel a side still shows: the area reaches the edge of an image
/// fitted to the panel, which hides what is outside its pixels.
const FLUSH: f32 = 0.5;

/// The line around an area, as far as the panel shows it.
#[derive(Debug, Default, PartialEq)]
struct Ants {
    /// The dark line under the dashes, whole.
    under: Vec<[Pos2; 2]>,
    dashes: Vec<[Pos2; 2]>,
}

/// The ants around the pixels drawn in `pixels`, as a panel at `panel` shows them, `step` points
/// into their walk.
fn ants(pixels: Rect, panel: Rect, step: f64) -> Ants {
    let mut ants = Ants::default();
    if !pixels.is_finite() || !panel.is_positive() || !panel.intersects(pixels) {
        return ants;
    }
    // Half a point out, the line of one point is just outside the pixels.
    let line = pixels.expand(0.5);
    let half = RING_SHADOW.width * 0.5;
    // A side at the edge of the panel comes in as far as it needs to show whole.
    let keep = panel.shrink(half);
    let shows =
        |at: f32, axis: usize| at >= panel.min[axis] - FLUSH && at <= panel.max[axis] + FLUSH;
    let place = |edge: f32, at: f32, axis: usize| {
        if shows(edge, axis) {
            at.max(keep.min[axis]).min(keep.max[axis])
        } else {
            at
        }
    };
    let drawn = Rect::from_min_max(
        Pos2::new(
            place(pixels.min.x, line.min.x, 0),
            place(pixels.min.y, line.min.y, 1),
        ),
        Pos2::new(
            place(pixels.max.x, line.max.x, 0),
            place(pixels.max.y, line.max.y, 1),
        ),
    );
    let [width, height] = [line.width(), line.height()].map(f64::from);
    // Clockwise from the upper left corner. For each side: the axis it runs along, the end it
    // starts from, the edge of the pixels it is at, where it is drawn, and how far around the
    // line it starts.
    let sides = [
        (0, false, pixels.min.y, drawn.min.y, 0.),
        (1, false, pixels.max.x, drawn.max.x, width),
        (0, true, pixels.max.y, drawn.max.y, width + height),
        (1, true, pixels.min.x, drawn.min.x, 2. * width + height),
    ];
    for (axis, backwards, edge, across, start) in sides {
        if !shows(edge, 1 - axis) {
            continue;
        }
        let point = |along: f32| {
            let mut at = Pos2::ZERO;
            at[axis] = along;
            at[1 - axis] = across;
            at
        };
        let low = drawn.min[axis].max(panel.min[axis]);
        let high = drawn.max[axis].min(panel.max[axis]);
        // The corners are of the sides that lie down, so no part is dark twice.
        let corner = if axis == 0 { half } else { -half };
        if low - corner < high + corner {
            ants.under.push([point(low - corner), point(high + corner)]);
        }
        if low >= high {
            continue;
        }
        // From here on, points along the side from the corner it starts at.
        let from = if backwards {
            line.max[axis]
        } else {
            line.min[axis]
        };
        let to = |along: f64| {
            let along = along as f32;
            point(if backwards {
                from - along
            } else {
                from + along
            })
        };
        let (near, far) = if backwards {
            (from - high, from - low)
        } else {
            (low - from, high - from)
        };
        let [near, far, dash] = [near, far, DASH].map(f64::from);
        let period = 2. * dash;
        let first = (step - start).rem_euclid(period);
        let mut at = first + ((near - first) / period).floor() * period;
        while at < far {
            let (begin, end) = (at.max(near), (at + dash).min(far));
            if begin < end {
                ants.dashes.push([to(begin), to(end)]);
            }
            at += period;
        }
    }
    ants
}

/// Draws the ants around the pixels drawn in `pixels`, in the panel of `painter`. While the
/// window has the focus and some of them show, asks for the frame of their next step.
pub(super) fn draw(ui: &Ui, painter: &Painter, pixels: Rect) {
    let (time, focused, frame) = ui.input(|i| (i.time, i.focused, i.predicted_dt));
    let step = (time * PACE).floor();
    let ants = ants(pixels, painter.clip_rect(), step);
    if ants.under.is_empty() {
        return;
    }
    for line in ants.under {
        painter.line_segment(line, RING_SHADOW);
    }
    for dash in ants.dashes {
        painter.line_segment(dash, RING);
    }
    if focused {
        // A hair after the step: just before it, the same frame would be drawn again.
        let wait = (step + 1.) / PACE - time + 0.001;
        ui.ctx()
            .request_repaint_after(crate::app::notices::until_expiry(wait, frame));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn panel() -> Rect {
        Rect::from_min_size(pos2(100., 50.), vec2(400., 600.))
    }
    /// The length of the dashes.
    fn length(ants: &Ants) -> f32 {
        ants.dashes.iter().map(|[a, b]| a.distance(*b)).sum()
    }

    #[test]
    fn the_dashes_go_around_just_outside_the_pixels() {
        // The area of the board: 81 by 54 points, so a line of 82 by 55.
        let pixels = Rect::from_min_size(pos2(234., 189.), vec2(81., 54.));
        let found = ants(pixels, panel(), 0.);
        assert_eq!(found.dashes[0], [pos2(233.5, 188.5), pos2(237.5, 188.5)]);
        assert_eq!(found.dashes[1], [pos2(241.5, 188.5), pos2(245.5, 188.5)]);
        // Half of the 274 points around.
        assert!((length(&found) - 137.).abs() <= 4., "{}", length(&found));
        let line = pixels.expand(0.5);
        for [a, b] in &found.dashes {
            let on_line = |p: &Pos2| line.distance_to_pos(*p) < 1e-3 && !pixels.contains(*p);
            assert!(on_line(a) && on_line(b), "{a:?} {b:?}");
            assert!(a.distance(*b) <= DASH + 1e-3);
        }
        // The dark line is whole, three points wide, and no part of it is drawn twice.
        let dark = |[a, b]: &[Pos2; 2]| {
            let along = (*b - *a).abs();
            let wide = if along.y == 0. {
                vec2(0., 1.5)
            } else {
                vec2(1.5, 0.)
            };
            Rect::from_two_pos(*a, *b).expand2(wide)
        };
        let dark: Vec<Rect> = found.under.iter().map(dark).collect();
        let whole: f32 = dark.iter().map(Rect::area).sum();
        let frame = line.expand(1.5).area() - line.shrink(1.5).area();
        assert!((whole - frame).abs() < 0.1, "{whole} of {frame}");
    }

    #[test]
    fn a_step_moves_every_dash_one_point_clockwise() {
        let pixels = Rect::from_min_size(pos2(234., 189.), vec2(80., 54.));
        let top = |step: f64| {
            let found = ants(pixels, panel(), step);
            let mut tops = found.dashes.into_iter();
            tops.find(|[a, _]| a.y == 188.5 && a.x > 240.).unwrap()[0].x
        };
        assert_eq!(top(1.) - top(0.), 1.);
        assert_eq!(top(3.) - top(0.), 3.);
        // Eight steps on, and after hours of them, they are where they were.
        let first = ants(pixels, panel(), 0.);
        assert_eq!(ants(pixels, panel(), 8.), first);
        assert_eq!(ants(pixels, panel(), 8. * 1e7), first);
        // Down the right side, and up the left one.
        let side = |x: f32, step: f64| {
            let found = ants(pixels, panel(), step);
            let mut dashes = found.dashes.into_iter();
            dashes
                .find(|[a, b]| a.x == x && b.x == x && a.distance(*b) == DASH)
                .unwrap()
        };
        let [down, up] = [314.5, 233.5].map(|x| side(x, 0.));
        assert!(down[1].y > down[0].y && up[1].y < up[0].y);
    }

    #[test]
    fn an_area_at_the_edge_of_the_panel_still_shows_its_four_sides() {
        // The whole image fitted to the panel: its left, upper and right sides are the panel's.
        let pixels = Rect::from_min_size(panel().min, vec2(400., 300.));
        let found = ants(pixels, panel(), 0.);
        assert_eq!(found.under.len(), 4);
        for [a, b] in found.dashes.iter().chain(&found.under) {
            for p in [a, b] {
                assert!(panel().expand(1e-3).contains(*p), "{p:?}");
            }
        }
        let sides = [101.5, 498.5].map(|x| {
            let mut dashes = found.dashes.iter();
            dashes.any(|[a, b]| a.x == x && b.x == x)
        });
        assert_eq!(sides, [true, true]);
    }

    #[test]
    fn only_what_the_panel_shows_is_built() {
        let most = (2. * (400. + 600.) / (2. * DASH)) as usize + 8;
        // A texture of 2048 at 6400%, with its upper left corner in the panel.
        let corner = Rect::from_min_size(pos2(200., 100.), vec2(27_000., 27_000.));
        let found = ants(corner, panel(), 5.);
        assert_eq!(found.under.len(), 2);
        assert!((90..most).contains(&found.dashes.len()));
        for [a, b] in &found.dashes {
            assert!(panel().contains(*a) && panel().contains(*b), "{a:?} {b:?}");
        }
        // One side across the panel, and none: nothing is drawn, and no frame asked for.
        let side = Rect::from_min_max(pos2(-9_000., -9_000.), pos2(300., 18_000.));
        assert_eq!(ants(side, panel(), 0.).under.len(), 1);
        let around = Rect::from_min_max(pos2(-9_000., -9_000.), pos2(18_000., 18_000.));
        assert_eq!(ants(around, panel(), 0.), Ants::default());
        let away = Rect::from_min_size(pos2(800., 100.), vec2(50., 50.));
        assert_eq!(ants(away, panel(), 0.), Ants::default());
        // A pixel smaller than a point still shows.
        let small = Rect::from_min_size(pos2(200., 100.), vec2(0.2, 0.2));
        assert!(!ants(small, panel(), 0.).under.is_empty());
    }
}
