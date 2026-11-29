//! The timeline's window on time: the whole clip fitted to the lanes, or zoomed in and
//! scrolled. Fitted, a time lands where the timeline always put it, so every position the
//! native flows click stays the same.
use egui::Rangef;
use oxy_core::animation::{FRAMES_PER_SECOND, snap};

/// The closest zoom: one frame is about 33 points wide.
pub(super) const MAX_PX_PER_SECOND: f32 = 2000.;
/// How far apart the labels of the ruler stay, in points.
const LABEL_GAP: f32 = 48.;
/// The room a frame needs on the ruler for a tick of its own, in points.
const FRAME_TICK_ROOM: f32 = 6.;
/// How much one press of Aproximar or Afastar zooms.
pub(super) const ZOOM_STEP: f32 = 1.5;

/// The steps of the ruler's labels, in seconds: round seconds that are whole frames, from
/// 0.05 s (3 frames, 100 points apart at the closest zoom) to minutes for long clips seen
/// whole.
const LABEL_STEPS: [f32; 15] = [
    0.05, 0.1, 0.2, 0.5, 1., 2., 5., 10., 30., 60., 120., 300., 600., 1800., 3600.,
];

/// Which part of the clip the lanes show. `px_per_second` None fits the whole clip, which is
/// what a new clip and Ajustar show.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct TimelineView {
    /// The time at the left edge of the lanes, while zoomed.
    pub start: f32,
    pub px_per_second: Option<f32>,
}

/// Times and points along the lanes for one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mapping {
    left: f32,
    width: f32,
    start: f32,
    pps: f32,
    duration: f32,
    fit: bool,
}

impl Mapping {
    /// Where `time` is drawn.
    pub(crate) fn x(&self, time: f32) -> f32 {
        if self.fit {
            self.left + self.width * time / self.duration
        } else {
            self.left + (time - self.start) * self.pps
        }
    }
    /// The time under `x`, off the grid and unbounded.
    pub(crate) fn raw_time(&self, x: f32) -> f32 {
        if self.fit {
            (x - self.left) / self.width.max(1.) * self.duration
        } else {
            self.start + (x - self.left) / self.pps
        }
    }
    /// The time a click at `x` gives: on the frame grid, within the clip.
    pub(crate) fn time(&self, x: f32) -> f32 {
        if self.fit {
            // The timeline's own formula from before the zoom, to the last bit.
            (((x - self.left) / self.width.max(1.) * self.duration * FRAMES_PER_SECOND).round()
                / FRAMES_PER_SECOND)
                .clamp(0.0, self.duration)
        } else {
            snap(self.raw_time(x)).clamp(0., self.duration)
        }
    }
    /// Points per second.
    pub(crate) fn pps(&self) -> f32 {
        self.pps
    }
    /// The first and the last time the lanes show.
    pub(crate) fn visible(&self) -> (f32, f32) {
        (self.start, self.start + self.width / self.pps)
    }
    /// Seconds for a move of `points` along the lanes.
    pub(crate) fn seconds(&self, points: f32) -> f32 {
        points / self.pps
    }
    /// Whether `time` is drawn within the lanes, `margin` points around them included.
    pub(crate) fn shows(&self, time: f32, margin: f32) -> bool {
        let x = self.x(time);
        x >= self.left - margin && x <= self.left + self.width + margin
    }
}

fn fit_pps(width: f32, duration: f32) -> f32 {
    width.max(1.) / duration.max(1e-3)
}

impl TimelineView {
    pub(crate) fn zoomed(&self) -> bool {
        self.px_per_second.is_some()
    }
    /// The mapping of lanes spanning `lane` for a clip of `duration`.
    pub(crate) fn mapping(&self, lane: Rangef, duration: f32) -> Mapping {
        let width = lane.span().max(1.);
        let duration = duration.max(1e-3);
        let fit = fit_pps(width, duration);
        match self.px_per_second.filter(|pps| *pps > fit) {
            Some(pps) => Mapping {
                left: lane.min,
                width,
                // A clip made shorter or lanes made wider since the view was set: it still
                // shows the clip, never only the time past its end.
                start: self.start.clamp(0., (duration - width / pps).max(0.)),
                pps,
                duration,
                fit: false,
            },
            None => Mapping {
                left: lane.min,
                width,
                start: 0.,
                pps: fit,
                duration,
                fit: true,
            },
        }
    }
    /// Zooms by `factor` keeping the time under `x` where it is. Back at the whole clip or
    /// beyond, the view fits again.
    pub(crate) fn zoom_at(&mut self, factor: f32, x: f32, lane: Rangef, duration: f32) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let mapping = self.mapping(lane, duration);
        let under = mapping.raw_time(x.clamp(lane.min, lane.max));
        let fit = fit_pps(lane.span(), duration);
        let pps = (mapping.pps * factor).min(MAX_PX_PER_SECOND);
        if pps <= fit * 1.001 {
            *self = Self::default();
            return;
        }
        self.px_per_second = Some(pps);
        self.start = under - (x.clamp(lane.min, lane.max) - lane.min) / pps;
        self.clamp(lane, duration);
    }
    /// Zooms around the middle of the lanes, as Aproximar and Afastar do.
    pub(crate) fn zoom_middle(&mut self, factor: f32, lane: Rangef, duration: f32) {
        self.zoom_at(factor, lane.center(), lane, duration);
    }
    /// Brings a stored view back onto a clip that changed under it (shorter, or lanes wider):
    /// zoomed no closer than the whole clip, it fits again, otherwise it stays on the clip.
    pub(crate) fn settle(&mut self, lane: Rangef, duration: f32) {
        let Some(pps) = self.px_per_second else {
            return;
        };
        if pps <= fit_pps(lane.span(), duration) {
            *self = Self::default();
        } else {
            self.clamp(lane, duration);
        }
    }
    /// Moves the view `seconds` later (earlier when negative), within the clip.
    pub(crate) fn scroll_by(&mut self, seconds: f32, lane: Rangef, duration: f32) {
        if !self.zoomed() || !seconds.is_finite() {
            return;
        }
        self.start += seconds;
        self.clamp(lane, duration);
    }
    /// Keeps `time` in view while the clip plays zoomed: past either edge, the view jumps so it
    /// is near the left edge again.
    pub(crate) fn follow(&mut self, time: f32, lane: Rangef, duration: f32) {
        if !self.zoomed() {
            return;
        }
        let (first, last) = self.mapping(lane, duration).visible();
        if time < first || time > last {
            let span = last - first;
            self.start = time - span * 0.1;
            self.clamp(lane, duration);
        }
    }
    /// Keeps the view on the clip: no time before 0 and nothing past the end.
    fn clamp(&mut self, lane: Rangef, duration: f32) {
        let Some(pps) = self.px_per_second else {
            self.start = 0.;
            return;
        };
        let shown = lane.span().max(1.) / pps;
        self.start = self.start.clamp(0., (duration - shown).max(0.));
    }
    /// The thumb of the scroll bar under the lanes, as fractions of the bar: where it starts and
    /// how long it is. None while the whole clip shows.
    pub(crate) fn thumb(&self, lane: Rangef, duration: f32) -> Option<(f32, f32)> {
        let pps = self.px_per_second?;
        let shown = (lane.span().max(1.) / pps / duration.max(1e-3)).min(1.);
        Some((
            (self.start / duration.max(1e-3)).clamp(0., 1. - shown),
            shown,
        ))
    }
}

/// The step between two labels of the ruler at `pps` points per second: the first of
/// [`LABEL_STEPS`] that keeps labels [`LABEL_GAP`] apart.
pub(crate) fn label_step(pps: f32) -> f32 {
    LABEL_STEPS
        .into_iter()
        .find(|step| step * pps >= LABEL_GAP)
        .unwrap_or(LABEL_STEPS[LABEL_STEPS.len() - 1])
}

/// Whether each frame gets a tick of its own on the ruler.
pub(crate) fn frame_ticks(pps: f32) -> bool {
    pps / FRAMES_PER_SECOND >= FRAME_TICK_ROOM
}

/// The step of the ruler's ticks between labels `step` apart: halfway, or at the labels alone
/// when halfway falls between two frames (labels 0.05 s apart, where every frame has a tick of
/// its own already).
pub(crate) fn tick_step(step: f32) -> f32 {
    let half = step / 2.;
    if (snap(half) - half).abs() < 1e-5 {
        half
    } else {
        step
    }
}

/// A label of the ruler: two decimals while the labels are under a second apart, one from
/// there on. Every step is a whole number of hundredths, so labels next to each other never
/// read the same.
pub(crate) fn label(time: f32, step: f32) -> String {
    if step >= 1. {
        format!("{time:.1}")
    } else {
        format!("{time:.2}")
    }
}

/// A bound on the marks of one ruler, against a degenerate step only: the callers keep marks
/// at least [`FRAME_TICK_ROOM`] points apart, so this is a ruler over 49 000 points wide.
const MAX_MARKS: usize = 8192;

/// The times of the labels from `first` to `last`, `step` apart, on whole multiples of it.
pub(crate) fn label_times(first: f32, last: f32, step: f32, duration: f32) -> Vec<f32> {
    let start = (first.max(0.) / step).floor() as i64;
    let end = (last.min(duration) / step).ceil() as i64;
    (start..=end)
        .map(|i| i as f32 * step)
        .filter(|t| *t >= first - 1e-4 && *t <= last.min(duration) + 1e-4)
        .take(MAX_MARKS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LANE: Rangef = Rangef {
        min: 200.,
        max: 800.,
    };

    /// The timeline's formula from before the zoom.
    fn old_time(x: f32, left: f32, width: f32, duration: f32) -> f32 {
        (((x - left) / width.max(1.0) * duration * 60.0).round() / 60.0).clamp(0.0, duration)
    }

    #[test]
    fn fitted_the_timeline_maps_time_as_it_always_did() {
        let view = TimelineView::default();
        for duration in [0.1, 1., 2.5, 60.] {
            let mapping = view.mapping(LANE, duration);
            for x in [150., 200., 333.3, 500., 799., 800., 900.] {
                assert_eq!(
                    mapping.time(x),
                    old_time(x, 200., 600., duration),
                    "{duration} {x}"
                );
            }
            for t in [0., duration * 0.25, duration] {
                assert_eq!(mapping.x(t), 200. + 600. * t / duration);
            }
            assert_eq!(mapping.visible(), (0., duration));
        }
    }

    #[test]
    fn zooming_keeps_the_time_under_the_pointer_and_stops_at_the_ends() {
        let mut view = TimelineView::default();
        let duration = 2.;
        let x = 350.;
        let before = view.mapping(LANE, duration).raw_time(x);
        view.zoom_at(4., x, LANE, duration);
        assert!(view.zoomed());
        let mapping = view.mapping(LANE, duration);
        assert!((mapping.raw_time(x) - before).abs() < 1e-4);
        assert!((mapping.pps() - 1200.).abs() < 1e-3);
        // Never past the closest zoom.
        for _ in 0..40 {
            view.zoom_at(2., x, LANE, duration);
        }
        assert_eq!(view.px_per_second, Some(MAX_PX_PER_SECOND));
        // Out to the whole clip and beyond: it fits again.
        for _ in 0..40 {
            view.zoom_at(0.5, x, LANE, duration);
        }
        assert_eq!(view, TimelineView::default());
    }

    #[test]
    fn scrolling_stays_on_the_clip() {
        let mut view = TimelineView::default();
        let duration = 4.;
        view.scroll_by(1., LANE, duration);
        assert_eq!(
            view,
            TimelineView::default(),
            "nothing to scroll while fitted"
        );
        view.zoom_middle(4., LANE, duration);
        // 600 points at 600 pps show one second of the four.
        assert!((view.mapping(LANE, duration).pps() - 600.).abs() < 1e-3);
        view.scroll_by(-10., LANE, duration);
        assert_eq!(view.start, 0.);
        view.scroll_by(10., LANE, duration);
        assert!((view.start - 3.).abs() < 1e-5);
        let (first, last) = view.mapping(LANE, duration).visible();
        assert!((first - 3.).abs() < 1e-5 && (last - 4.).abs() < 1e-4);
        // The thumb is a quarter long, at the end of the bar.
        let (at, long) = view.thumb(LANE, duration).unwrap();
        assert!((long - 0.25).abs() < 1e-5 && (at - 0.75).abs() < 1e-5);
        assert_eq!(TimelineView::default().thumb(LANE, duration), None);
    }

    #[test]
    fn zoomed_clicks_land_on_frames_and_inside_the_clip() {
        let mut view = TimelineView::default();
        view.zoom_middle(10., LANE, 1.);
        let mapping = view.mapping(LANE, 1.);
        for x in [0., 210., 413.7, 799., 1200.] {
            let t = mapping.time(x);
            assert!((0. ..=1.).contains(&t));
            assert!(((t * 60.) - (t * 60.).round()).abs() < 1e-3, "{t}");
        }
        assert!(mapping.shows(mapping.visible().0, 0.));
        assert!(!mapping.shows(mapping.visible().1 + 0.2, 8.));
    }

    #[test]
    fn a_shorter_clip_or_wider_lanes_bring_the_zoomed_view_back_onto_the_clip() {
        // Zoomed on the tail of a 4 s clip: 3 to 4 s.
        let mut view = TimelineView::default();
        view.zoom_middle(4., LANE, 4.);
        view.scroll_by(10., LANE, 4.);
        assert!((view.start - 3.).abs() < 1e-5);
        // Made 1.5 s long, the lanes show its last second, not the time past its end.
        let (first, last) = view.mapping(LANE, 1.5).visible();
        assert!(
            (first - 0.5).abs() < 1e-4 && (last - 1.5).abs() < 1e-4,
            "{first} {last}"
        );
        view.settle(LANE, 1.5);
        assert!((view.start - 0.5).abs() < 1e-4);
        let (at, long) = view.thumb(LANE, 1.5).unwrap();
        assert!(
            (at + long - 1.).abs() < 1e-4,
            "the thumb at the end of the bar"
        );
        // Made shorter than the lanes show at this zoom: it fits again.
        view.settle(LANE, 0.8);
        assert_eq!(view, TimelineView::default());
        // Lanes wide enough to hold the whole clip at the zoom: fitted too.
        let mut view = TimelineView::default();
        view.zoom_middle(2., LANE, 2.);
        view.settle(Rangef::new(0., 4000.), 2.);
        assert_eq!(view, TimelineView::default());
    }

    #[test]
    fn frame_ticks_reach_across_a_wide_ruler() {
        // 4000 points at 400 pps: ten seconds, 601 frames, every one ticked.
        assert!(frame_ticks(400.));
        let ticks = label_times(0., 10., 1. / 60., 10.);
        assert_eq!(ticks.len(), 601);
        assert!((ticks[600] - 10.).abs() < 1e-3);
    }

    #[test]
    fn playback_zoomed_keeps_the_cursor_in_view() {
        let mut view = TimelineView::default();
        view.zoom_middle(4., LANE, 4.);
        view.scroll_by(-10., LANE, 4.);
        view.follow(2.5, LANE, 4.);
        let (first, last) = view.mapping(LANE, 4.).visible();
        assert!(first <= 2.5 && 2.5 <= last, "{first} {last}");
        // Fitted, there is nothing to follow.
        let mut fitted = TimelineView::default();
        fitted.follow(3., LANE, 4.);
        assert_eq!(fitted, TimelineView::default());
    }

    #[test]
    fn ruler_labels_read_round_seconds_and_stay_apart() {
        assert_eq!(label_step(2000.), 0.05);
        assert_eq!(label_step(600.), 0.1);
        assert_eq!(label_step(100.), 0.5);
        assert_eq!(label_step(40.), 2.);
        assert_eq!(label_step(0.01), 3600.);
        for pps in [0.02, 0.5, 3., 48., 61., 288., 1000., 2000.] {
            assert!(label_step(pps) * pps >= LABEL_GAP || label_step(pps) == 3600.);
        }
        assert!(frame_ticks(600.) && !frame_ticks(300.));
        assert_eq!(label(0.05, 0.05), "0.05");
        assert_eq!(label(0.35, 0.05), "0.35");
        assert_eq!(label(0.25, 0.05), "0.25");
        assert_eq!(label(1.5, 0.5), "1.50");
        assert_eq!(label(2., 2.), "2.0");
        // The main board: a zoom on 0.30 to 0.80 s reads 0.30, 0.35 … 0.80.
        let times = label_times(0.3, 0.8, 0.05, 1.);
        assert_eq!(times.len(), 11);
        assert!((times[0] - 0.3).abs() < 1e-5);
        let read: Vec<_> = times.iter().map(|t| label(*t, 0.05)).collect();
        assert_eq!(read[..3], ["0.30", "0.35", "0.40"]);
        assert_eq!(read[10], "0.80");
        assert!(label_times(0., 10., 1., 2.).iter().all(|t| *t <= 2.));
        for step in LABEL_STEPS {
            // Each label stands on a frame, the ticks between them too, and none reads with
            // three decimals or the same as its neighbour.
            let times = label_times(0., step * 40., step, step * 40.);
            assert_eq!(times.len(), 41, "{step}");
            for t in times
                .iter()
                .chain(&label_times(0., step * 4., tick_step(step), step * 4.))
            {
                assert!((snap(*t) - t).abs() < 1e-5, "{t} off the frames at {step}");
            }
            for pair in times.windows(2) {
                let (a, b) = (label(pair[0], step), label(pair[1], step));
                assert_ne!(a, b, "{step}");
                assert!(b.split('.').nth(1).is_some_and(|d| d.len() <= 2), "{b}");
            }
        }
        assert_eq!(tick_step(0.05), 0.05);
        assert_eq!(tick_step(0.5), 0.25);
    }

    #[test]
    fn ruler_labels_never_run_into_each_other() {
        // The widest label each step can print within the longest clip (an hour), measured in
        // the ruler's own font, with room between it and its neighbour.
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut widest = Vec::new();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for step in LABEL_STEPS {
                    let width = [step, 59.95, 599.95, 3599.95, 3600.]
                        .into_iter()
                        .map(|t| {
                            let text = label((t / step).round() * step, step);
                            ui.painter()
                                .layout_no_wrap(
                                    text,
                                    egui::FontId::monospace(10.5),
                                    egui::Color32::WHITE,
                                )
                                .size()
                                .x
                        })
                        .fold(0., f32::max);
                    widest.push((step, width));
                }
            });
        });
        // The closest two labels come is right at a step's lower bound, where they stand
        // LABEL_GAP apart: sample each bound exactly and just above it, besides a sweep.
        let mut samples: Vec<f32> = LABEL_STEPS
            .iter()
            .flat_map(|step| {
                let bound = LABEL_GAP / step;
                [bound, bound.next_up(), bound * 1.0001]
            })
            .filter(|pps| *pps <= MAX_PX_PER_SECOND)
            .collect();
        let mut pps = 0.02;
        while pps <= MAX_PX_PER_SECOND {
            samples.push(pps);
            pps *= 1.07;
        }
        // The widest label (`3600.00`, 44.25 points) leaves 3.75 points at the 48-point gap.
        const ROOM: f32 = 3.5;
        for pps in samples {
            let step = label_step(pps);
            let (_, width) = widest.iter().find(|(s, _)| *s == step).unwrap();
            let gap = step * pps;
            assert!(
                gap >= width + ROOM || step == 3600.,
                "{step} s at {pps} pps: labels {gap} apart, {width} wide"
            );
        }
    }
}
