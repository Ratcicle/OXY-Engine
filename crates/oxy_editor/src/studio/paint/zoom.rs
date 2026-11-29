//! Zoom and pan of the texture panel: where the image is drawn, and which pixel is under a point.
use egui::{Pos2, Rect, Vec2};

/// The smallest and the largest zoom, where 1 is the image fitted to the panel.
pub(crate) const MIN_ZOOM: f32 = 0.5;
pub(crate) const MAX_ZOOM: f32 = 64.;
/// The zooms the − and + buttons stop at.
const STEPS: [f32; 8] = [0.5, 1., 2., 4., 8., 16., 32., 64.];
/// How much of the image stays in the panel however far it is moved, in points.
const KEPT: f32 = 32.;

/// How the texture panel shows the image: enlarged from the size that fits the panel, and moved
/// from the corner it starts at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TextureView {
    zoom: f32,
    /// Where the corner of the image is from the corner of the panel's area, in points.
    offset: Vec2,
}
impl Default for TextureView {
    fn default() -> Self {
        Self {
            zoom: 1.,
            offset: Vec2::ZERO,
        }
    }
}
impl TextureView {
    /// The zoom as the header shows it.
    pub(crate) fn percent(&self) -> u32 {
        (self.zoom * 100.).round() as u32
    }
    /// Whether the image is fitted to the panel, as Ajustar leaves it.
    pub(crate) fn fitted(&self) -> bool {
        *self == Self::default()
    }
    /// Ajustar: the image fitted to the panel again.
    pub(crate) fn fit(&mut self) {
        *self = Self::default();
    }
    /// The size of an image of `size` pixels fitted to `area`, in its proportions.
    fn base(area: Rect, size: [u32; 2]) -> Vec2 {
        let ratio = size[0].max(1) as f32 / size[1].max(1) as f32;
        let height = (area.width() / ratio).min(area.height()).max(1.);
        Vec2::new(height * ratio, height)
    }
    /// Where an image of `size` pixels is drawn in the panel's `area`.
    pub(crate) fn image_rect(&self, area: Rect, size: [u32; 2]) -> Rect {
        Rect::from_min_size(area.min + self.offset, Self::base(area, size) * self.zoom)
    }
    /// Multiplies the zoom by `factor`, keeping the pixel under `pointer` where it is.
    pub(crate) fn zoom_about(&mut self, area: Rect, size: [u32; 2], pointer: Pos2, factor: f32) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let before = self.image_rect(area, size);
        // The point of the image under the pointer, as a fraction of its sides.
        let at = (pointer - before.min) / before.size();
        self.zoom = zoom;
        let after = Self::base(area, size) * zoom;
        self.offset = pointer - at * after - area.min;
        self.keep_in(area, size);
    }
    /// The − and + buttons: the next stop below or above, around the middle of the panel.
    pub(crate) fn step(&mut self, area: Rect, size: [u32; 2], larger: bool) {
        let next = if larger {
            STEPS.iter().copied().find(|stop| *stop > self.zoom * 1.001)
        } else {
            STEPS
                .iter()
                .rev()
                .copied()
                .find(|stop| *stop < self.zoom * 0.999)
        };
        if let Some(next) = next {
            self.zoom_about(area, size, area.center(), next / self.zoom);
        }
    }
    /// Moves the image by `delta` points.
    pub(crate) fn pan(&mut self, area: Rect, size: [u32; 2], delta: Vec2) {
        self.offset += delta;
        self.keep_in(area, size);
    }
    /// Brings the image back until part of it shows in `area`: a panel that changed size, or a
    /// drag too far, never loses it.
    pub(crate) fn keep_in(&mut self, area: Rect, size: [u32; 2]) {
        if self.fitted() {
            return;
        }
        let image = Self::base(area, size) * self.zoom;
        for axis in 0..2 {
            let kept = KEPT.min(image[axis] * 0.5).min(area.size()[axis] * 0.5);
            let (least, most) = (kept - image[axis], area.size()[axis] - kept);
            self.offset[axis] = self.offset[axis].clamp(least.min(most), most.max(least));
        }
    }
}

/// The point of the image at `position`, as fractions of its sides: 0 to 1 inside `rect`, where
/// the image is drawn, and beyond that outside it.
pub(crate) fn uv_at(rect: Rect, position: Pos2) -> [f32; 2] {
    let at = (position - rect.min) / rect.size();
    [at.x, at.y]
}

/// Where the point `uv` of the image is on the screen.
pub(crate) fn position_of(rect: Rect, uv: [f32; 2]) -> Pos2 {
    rect.min + Vec2::from(uv) * rect.size()
}

/// The middle of the pixel under `uv` on an image of `size` pixels, where a stamp of the brush
/// is centred, as fractions of its sides.
pub(crate) fn pixel_center(uv: [f32; 2], size: [u32; 2]) -> [f32; 2] {
    [0, 1].map(|axis| {
        let side = size[axis].max(1) as f32;
        ((uv[axis] * side).floor() + 0.5) / side
    })
}

/// What the header of the texture panel shows of the zoom, by the width it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HeaderFit {
    /// The zoom goes beside the name; otherwise in a row of its own.
    pub(crate) one_row: bool,
    /// The − and + buttons around the percentage.
    pub(crate) steps: bool,
    /// The Ajustar button; without it, a click on the percentage fits the image.
    pub(crate) fit: bool,
}

/// Widths of the parts of the zoom control, in points.
pub(crate) const STEP_WIDTH: f32 = 22.;
pub(crate) const PERCENT_WIDTH: f32 = 46.;
pub(crate) const FIT_WIDTH: f32 = 58.;

/// What of the zoom fits a header `width` points wide, `gap` points between its controls, beside
/// a name that asks for `name` points and the Ilhas UV switch, `islands` points wide.
pub(crate) fn header_fit(width: f32, name: f32, islands: f32, gap: f32) -> HeaderFit {
    let whole = 2. * STEP_WIDTH + PERCENT_WIDTH + gap + FIT_WIDTH;
    if width >= name + gap + islands + gap + whole {
        return HeaderFit {
            one_row: true,
            steps: true,
            fit: true,
        };
    }
    HeaderFit {
        one_row: false,
        steps: width >= 2. * STEP_WIDTH + PERCENT_WIDTH,
        fit: width >= whole,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [u32; 2] = [256, 128];

    fn area() -> Rect {
        Rect::from_min_size(Pos2::new(40., 100.), Vec2::new(400., 600.))
    }
    fn close(a: Pos2, b: Pos2) -> bool {
        a.distance(b) < 1e-3
    }

    #[test]
    fn at_a_hundred_per_cent_the_image_fits_the_panel_from_its_corner() {
        let view = TextureView::default();
        assert_eq!(view.percent(), 100);
        assert!(view.fitted());
        let rect = view.image_rect(area(), SIZE);
        assert_eq!(rect.min, area().min);
        assert_eq!(rect.size(), Vec2::new(400., 200.));
        // A tall image in a low area is held by the height.
        let low = Rect::from_min_size(Pos2::ZERO, Vec2::new(400., 100.));
        assert_eq!(view.image_rect(low, [64, 128]).size(), Vec2::new(50., 100.));
    }

    #[test]
    fn the_wheel_zooms_around_the_pixel_under_the_pointer() {
        let mut view = TextureView::default();
        let pointer = Pos2::new(140., 150.);
        let before = uv_at(view.image_rect(area(), SIZE), pointer);
        assert_eq!(before, [0.25, 0.25]);
        for factor in [2., 1.7, 0.4, 3.] {
            view.zoom_about(area(), SIZE, pointer, factor);
            let rect = view.image_rect(area(), SIZE);
            let after = uv_at(rect, pointer);
            assert!((after[0] - 0.25).abs() < 1e-4 && (after[1] - 0.25).abs() < 1e-4);
            assert!(close(position_of(rect, before), pointer));
        }
        assert_eq!(view.percent(), 408);
        assert!(!view.fitted());
        view.fit();
        assert_eq!(view.image_rect(area(), SIZE).min, area().min);
        assert_eq!(view.percent(), 100);
    }

    #[test]
    fn the_zoom_stays_between_its_limits() {
        let mut view = TextureView::default();
        let pointer = area().center();
        view.zoom_about(area(), SIZE, pointer, 1000.);
        assert_eq!(view.percent(), 6400);
        view.zoom_about(area(), SIZE, pointer, 1e-6);
        assert_eq!(view.percent(), 50);
        // Nonsense from a device changes nothing.
        for factor in [0., -2., f32::NAN, f32::INFINITY] {
            view.zoom_about(area(), SIZE, pointer, factor);
            assert_eq!(view.percent(), 50);
        }
    }

    #[test]
    fn the_buttons_walk_the_stops_around_the_middle_of_the_panel() {
        let mut view = TextureView::default();
        let mut seen = vec![view.percent()];
        for _ in 0..8 {
            view.step(area(), SIZE, true);
            seen.push(view.percent());
        }
        assert_eq!(seen, [100, 200, 400, 800, 1600, 3200, 6400, 6400, 6400]);
        // From a zoom between two stops, each button goes to the nearest one on its side.
        let mut view = TextureView::default();
        view.zoom_about(area(), SIZE, area().center(), 3.);
        view.step(area(), SIZE, false);
        assert_eq!(view.percent(), 200);
        view.step(area(), SIZE, false);
        view.step(area(), SIZE, false);
        view.step(area(), SIZE, false);
        assert_eq!(view.percent(), 50);
        // The middle of the panel keeps its pixel while the buttons zoom.
        let mut view = TextureView::default();
        let middle = uv_at(view.image_rect(area(), SIZE), area().center());
        view.step(area(), SIZE, true);
        let after = uv_at(view.image_rect(area(), SIZE), area().center());
        assert!((after[0] - middle[0]).abs() < 1e-4 && (after[1] - middle[1]).abs() < 1e-4);
    }

    #[test]
    fn a_pan_moves_the_image_and_never_loses_it() {
        let mut view = TextureView::default();
        view.zoom_about(area(), SIZE, area().min, 4.);
        view.pan(area(), SIZE, Vec2::new(-30., 12.));
        assert_eq!(
            view.image_rect(area(), SIZE).min,
            area().min + Vec2::new(-30., 12.)
        );
        for delta in [
            Vec2::splat(1e6),
            Vec2::splat(-1e6),
            Vec2::new(1e6, -1e6),
            Vec2::new(-1e6, 1e6),
        ] {
            view.pan(area(), SIZE, delta);
            let shown = view.image_rect(area(), SIZE).intersect(area());
            assert!(
                shown.width() >= KEPT - 0.01 && shown.height() >= KEPT - 0.01,
                "{shown:?}"
            );
        }
        // A panel made smaller brings the image back too.
        let small = Rect::from_min_size(area().min, Vec2::splat(120.));
        view.pan(area(), SIZE, Vec2::splat(1e6));
        view.keep_in(small, SIZE);
        assert!(view.image_rect(small, SIZE).intersect(small).is_positive());
        // The fitted image stays in its corner.
        let mut fitted = TextureView::default();
        fitted.keep_in(small, SIZE);
        assert!(fitted.fitted());
    }

    #[test]
    fn a_point_of_the_screen_reads_as_a_pixel_at_any_zoom() {
        let mut view = TextureView::default();
        view.zoom_about(area(), SIZE, Pos2::new(300., 180.), 8.);
        view.pan(area(), SIZE, Vec2::new(17., -9.));
        let rect = view.image_rect(area(), SIZE);
        for uv in [[0., 0.], [0.5, 0.25], [0.999, 0.999], [1.2, -0.1]] {
            let back = uv_at(rect, position_of(rect, uv));
            assert!((back[0] - uv[0]).abs() < 1e-4 && (back[1] - uv[1]).abs() < 1e-4);
        }
        // The stamp is centred on the pixel under the pointer.
        assert_eq!(pixel_center([0.5, 0.5], [4, 2]), [0.625, 0.75]);
        assert_eq!(pixel_center([0.01, 0.99], [4, 2]), [0.125, 0.75]);
        assert_eq!(pixel_center([-0.1, 0.], [4, 2]), [-0.125, 0.25]);
    }

    #[test]
    fn the_header_gives_up_the_zoom_in_parts_as_the_panel_narrows() {
        let (name, islands, gap) = (120., 86., 6.);
        let whole = 2. * STEP_WIDTH + PERCENT_WIDTH + gap + FIT_WIDTH;
        let one_row = name + islands + whole + 2. * gap;
        assert_eq!(
            header_fit(one_row, name, islands, gap),
            HeaderFit {
                one_row: true,
                steps: true,
                fit: true
            }
        );
        // Just short of it, the zoom takes a row of its own, whole.
        assert_eq!(
            header_fit(one_row - 1., name, islands, gap),
            HeaderFit {
                one_row: false,
                steps: true,
                fit: true
            }
        );
        // Then Ajustar goes, and then the buttons: the percentage alone still fits the image.
        assert_eq!(
            header_fit(whole - 1., name, islands, gap),
            HeaderFit {
                one_row: false,
                steps: true,
                fit: false
            }
        );
        assert_eq!(
            header_fit(84., name, islands, gap),
            HeaderFit {
                one_row: false,
                steps: false,
                fit: false
            }
        );
    }
}
