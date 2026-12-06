//! The Library shown as icons: the sizes the slider gives, the cells of the grid and where each
//! part of a cell goes, and the bounded store of image thumbnails the grid and the Properties
//! draw. Nothing here needs the editor, so the measures are tested as they are drawn.
use egui::{Pos2, Rect, Vec2, pos2, vec2};
use oxy_core::painting::PaintImage;
use std::collections::HashMap;

/// How the Library lists what the open place holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum View {
    #[default]
    List,
    Icons,
}

/// The side of a cell's square, in points: the slider goes from `MIN` to `MAX` in steps of
/// `STEP`, and starts at `DEFAULT`, the side of the Properties' texture thumbnail.
pub(crate) const MIN: u8 = 48;
pub(crate) const MAX: u8 = 112;
pub(crate) const STEP: u8 = 8;
pub(crate) const DEFAULT: u8 = 72;
/// Between two cells, across and down.
pub(crate) const GAP: f32 = 4.;
/// A cell is this much wider and taller than its square: 14 points on each side, 6 above the
/// square, 4 between the square and the name, the name's 16, and 6 under it.
const EXTRA: Vec2 = vec2(28., 32.);
const ABOVE: f32 = 6.;
const NAME_GAP: f32 = 4.;
const NAME_HEIGHT: f32 = 16.;
/// The space between an image and its square.
const IMAGE_MARGIN: f32 = 4.;
/// The slider of the size, and its knob.
pub(crate) const SLIDER: Vec2 = vec2(72., 12.);
pub(crate) const KNOB: f32 = 12.;

/// The nearest size the slider gives to `side`.
pub(crate) fn snap(side: f64) -> u8 {
    let steps = ((side - f64::from(MIN)) / f64::from(STEP)).round();
    let most = f64::from((MAX - MIN) / STEP);
    MIN + (steps.clamp(0., most) as u8) * STEP
}

/// Where the knob of the slider starts, from the slider's left, for `size`.
pub(crate) fn knob_left(size: u8) -> f32 {
    f32::from(size.clamp(MIN, MAX) - MIN) / f32::from(MAX - MIN) * (SLIDER.x - KNOB)
}

/// The size the slider gives with the pointer `x` points from its left: the knob's center
/// follows the pointer.
pub(crate) fn size_at(x: f32) -> u8 {
    let fraction = (x - KNOB / 2.) / (SLIDER.x - KNOB);
    snap(f64::from(MIN) + f64::from(fraction) * f64::from(MAX - MIN))
}

/// A cell of a square `side` points wide.
pub(crate) fn cell_size(side: f32) -> Vec2 {
    Vec2::splat(side) + EXTRA
}

/// The side of a kind's icon in a square `side` wide: half of it.
pub(crate) fn icon_side(side: f32) -> f32 {
    (side / 2.).round()
}

/// The side of a folder's icon, which has no square: 60% of the square's.
pub(crate) fn folder_side(side: f32) -> f32 {
    (side * 0.6).round()
}

/// The cells of the grid: from `origin`, as many columns as `width` holds (one at least),
/// filled row by row in the list's order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grid {
    pub(crate) origin: Pos2,
    pub(crate) side: f32,
    pub(crate) columns: usize,
}

impl Grid {
    pub(crate) fn new(origin: Pos2, width: f32, side: f32) -> Self {
        let cell = cell_size(side);
        let columns = ((width + GAP) / (cell.x + GAP)).floor().max(1.) as usize;
        Self {
            origin,
            side,
            columns,
        }
    }

    /// The cell at `index`, in reading order.
    pub(crate) fn cell(&self, index: usize) -> Rect {
        let cell = cell_size(self.side);
        let (row, column) = (index / self.columns, index % self.columns);
        Rect::from_min_size(
            self.origin + vec2(column as f32, row as f32) * (cell + Vec2::splat(GAP)),
            cell,
        )
    }

    /// The rows `count` cells take.
    pub(crate) fn rows(&self, count: usize) -> usize {
        count.div_ceil(self.columns)
    }

    /// How tall `count` cells are, the gaps between their rows included.
    pub(crate) fn height(&self, count: usize) -> f32 {
        let rows = self.rows(count);
        if rows == 0 {
            0.
        } else {
            rows as f32 * cell_size(self.side).y + (rows - 1) as f32 * GAP
        }
    }
}

/// The square of a cell: centered across it, 6 points from its top.
pub(crate) fn square(cell: Rect, side: f32) -> Rect {
    Rect::from_min_size(
        pos2(cell.center().x - side / 2., cell.top() + ABOVE),
        Vec2::splat(side),
    )
}

/// Where a cell's name goes: one line under the square, the cell's width less 6 points on
/// each side.
pub(crate) fn name_rect(cell: Rect, side: f32) -> Rect {
    Rect::from_min_max(
        pos2(cell.left() + 6., cell.top() + ABOVE + side + NAME_GAP),
        pos2(
            cell.right() - 6.,
            cell.top() + ABOVE + side + NAME_GAP + NAME_HEIGHT,
        ),
    )
}

/// Where the field of a name being typed goes: the cell's width less 4 points on each side,
/// 21 tall, around the name's line.
pub(crate) fn field_rect(cell: Rect, side: f32) -> Rect {
    let name = name_rect(cell, side);
    Rect::from_center_size(
        pos2(cell.center().x, name.center().y),
        vec2(cell.width() - 8., 21.),
    )
}

/// An image `size` pixels big, whole and in its proportions, inside `square` with a margin
/// of 4 points.
pub(crate) fn image_rect(square: Rect, size: [usize; 2]) -> Rect {
    let room = square.shrink(IMAGE_MARGIN).size();
    let [width, height] = [size[0].max(1) as f32, size[1].max(1) as f32];
    let scale = (room.x / width).min(room.y / height);
    Rect::from_center_size(square.center(), vec2(width, height) * scale)
}

/// The top right corner of the "novo" badge: 3 points inside the square's.
pub(crate) fn badge_corner(square: Rect) -> Pos2 {
    square.right_top() + vec2(-3., 3.)
}

/// The most pixels on a side of a thumbnail: a bigger image is reduced to it.
const THUMB_SIDE: usize = 256;
/// The most thumbnails kept: the one used longest ago goes first.
const THUMB_LIMIT: usize = 64;
/// The most images a frame decodes for the grid: the others come in the next frames.
pub(crate) const THUMB_LOADS: usize = 4;

/// `image` as a thumbnail: itself when it is small, else reduced to `THUMB_SIDE` on its
/// longest side by taking the nearest pixel, so a pixel-art image stays sharp.
pub(crate) fn thumbnail_pixels(image: &PaintImage) -> egui::ColorImage {
    let (width, height) = (image.width as usize, image.height as usize);
    let longest = width.max(height).max(1);
    if longest <= THUMB_SIDE {
        return egui::ColorImage::from_rgba_unmultiplied([width, height], &image.pixels);
    }
    let reduced = |side: usize| (side * THUMB_SIDE).div_ceil(longest).clamp(1, THUMB_SIDE);
    let (w, h) = (reduced(width), reduced(height));
    let mut pixels = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let source_y = ((y * 2 + 1) * height / (h * 2)).min(height - 1);
        for x in 0..w {
            let source_x = ((x * 2 + 1) * width / (w * 2)).min(width - 1);
            let at = (source_y * width + source_x) * 4;
            pixels.extend_from_slice(&image.pixels[at..at + 4]);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([w, h], &pixels)
}

/// A thumbnail kept: its texture, or none when the image could not be read.
struct Thumb {
    texture: Option<egui::TextureHandle>,
    used: u64,
    /// The editor pass that last used it: one used in this pass or the one before never goes.
    pass: u64,
}

/// The textures of the images' thumbnails, one per image, the Library's grid and the
/// Properties' thumbnail sharing them. A painted image drops its own; about `THUMB_LIMIT` are
/// kept: more only while the grid shows more of them at once (many small icons on a big screen),
/// so what is on screen is never dropped and made again in a loop.
#[derive(Default)]
pub(crate) struct Thumbnails {
    kept: HashMap<String, Thumb>,
    clock: u64,
    pass: u64,
}

impl Thumbnails {
    /// Tells the store which editor pass uses it now (`Context::cumulative_pass_nr`).
    pub(crate) fn begin_pass(&mut self, pass: u64) {
        self.pass = self.pass.max(pass);
    }

    /// The thumbnail of `id`: `None` when it was never made, `Some(None)` when its image could
    /// not be read.
    pub(crate) fn get(&mut self, id: &str) -> Option<Option<&egui::TextureHandle>> {
        self.clock += 1;
        let (clock, pass) = (self.clock, self.pass);
        self.kept.get_mut(id).map(|thumb| {
            thumb.used = clock;
            thumb.pass = pass;
            thumb.texture.as_ref()
        })
    }

    /// Keeps `texture` as the thumbnail of `id` (none when its image could not be read),
    /// letting the ones used longest ago go when there are too many, but never one used in this
    /// pass or the one before (what the grid shows keeps its thumbnail while it is drawn).
    pub(crate) fn keep(&mut self, id: &str, texture: Option<egui::TextureHandle>) {
        self.clock += 1;
        self.kept.insert(
            id.to_owned(),
            Thumb {
                texture,
                used: self.clock,
                pass: self.pass,
            },
        );
        while self.kept.len() > THUMB_LIMIT {
            let pass = self.pass;
            let Some(oldest) = self
                .kept
                .iter()
                .filter(|(_, thumb)| thumb.pass + 1 < pass)
                .min_by_key(|(_, thumb)| thumb.used)
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            self.kept.remove(&oldest);
        }
    }

    /// Drops the thumbnail of `id`: its pixels changed.
    pub(crate) fn forget(&mut self, id: &str) {
        self.kept.remove(id);
    }

    /// Drops the thumbnails of the images that are no longer in the project.
    pub(crate) fn retain(&mut self, mut stays: impl FnMut(&str) -> bool) {
        self.kept.retain(|id, _| stays(id));
    }

    /// Drops every thumbnail: another project, or files that moved.
    pub(crate) fn clear(&mut self) {
        self.kept.clear();
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.kept.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three sizes the prototype draws, and the steps between them: a cell is the square
    /// and 28 points across, 32 down, with 4 points between cells.
    #[test]
    fn each_step_of_the_slider_gives_its_cell() {
        let sizes: Vec<u8> = (MIN..=MAX).step_by(STEP as usize).collect();
        assert_eq!(sizes, [48, 56, 64, 72, 80, 88, 96, 104, 112]);
        for (side, cell, icon, folder) in [
            (48., vec2(76., 80.), 24., 29.),
            (72., vec2(100., 104.), 36., 43.),
            (112., vec2(140., 144.), 56., 67.),
        ] {
            assert_eq!(cell_size(side), cell);
            assert_eq!(icon_side(side), icon);
            assert_eq!(folder_side(side), folder);
        }
        assert_eq!(DEFAULT, 72);
        // What the slider gives snaps to a step and stays within the ends.
        assert_eq!(snap(72.), 72);
        assert_eq!(snap(75.9), 72);
        assert_eq!(snap(76.1), 80);
        assert_eq!(snap(10.), MIN);
        assert_eq!(snap(400.), MAX);
        assert_eq!(snap(f64::NAN), MIN);
    }

    /// The knob goes from the slider's left at 48 to its right at 112, and the pointer over
    /// the knob gives back the size it shows.
    #[test]
    fn the_slider_and_its_knob_agree() {
        assert_eq!(knob_left(MIN), 0.);
        assert_eq!(knob_left(MAX), SLIDER.x - KNOB);
        assert_eq!(knob_left(72), 22.5);
        for size in (MIN..=MAX).step_by(STEP as usize) {
            assert_eq!(size_at(knob_left(size) + KNOB / 2.), size);
        }
        assert_eq!(size_at(-20.), MIN);
        assert_eq!(size_at(0.98 * SLIDER.x), MAX);
        assert_eq!(size_at(0.375 * SLIDER.x), 72);
    }

    /// Columns from the width of the list: at 1440 the list is 698 points wide, in the narrow
    /// window 437, as the survey measured; a list narrower than one cell keeps one column.
    #[test]
    fn the_columns_come_from_the_width() {
        let columns = |width: f32, side: f32| Grid::new(Pos2::ZERO, width, side).columns;
        assert_eq!(columns(698., 48.), 8);
        assert_eq!(columns(698., 72.), 6);
        assert_eq!(columns(698., 112.), 4);
        assert_eq!(columns(437., 48.), 5);
        assert_eq!(columns(437., 72.), 4);
        assert_eq!(columns(437., 112.), 3);
        // Exactly three big cells and their two gaps.
        assert_eq!(columns(3. * 140. + 2. * GAP, 112.), 3);
        assert_eq!(columns(3. * 140. + 2. * GAP - 1., 112.), 2);
        assert_eq!(columns(40., 112.), 1);
        assert_eq!(columns(0., 72.), 1);
    }

    /// Cells go row by row with 4 points between them; the board 19 puts the medium cells of
    /// the 1440 window at x 444, 548, …, 964 and its rows at y 628 and 736.
    #[test]
    fn cells_go_in_reading_order() {
        let grid = Grid::new(pos2(444., 628.), 698., 72.);
        let lefts: Vec<f32> = (0..6).map(|i| grid.cell(i).left()).collect();
        assert_eq!(lefts, [444., 548., 652., 756., 860., 964.]);
        assert_eq!(
            grid.cell(6),
            Rect::from_min_size(pos2(444., 736.), vec2(100., 104.))
        );
        assert_eq!(grid.rows(0), 0);
        assert_eq!(grid.rows(6), 1);
        assert_eq!(grid.rows(8), 2);
        assert_eq!(grid.height(0), 0.);
        assert_eq!(grid.height(6), 104.);
        assert_eq!(grid.height(8), 212.);
    }

    /// Inside a cell: the square 6 points from the top, the name 4 under it on one line, the
    /// field of a new name 8 narrower than the cell, the badge 3 inside the square's corner.
    #[test]
    fn the_parts_of_a_cell_sit_where_the_prototype_puts_them() {
        let cell = Rect::from_min_size(pos2(444., 628.), vec2(100., 104.));
        let square = square(cell, 72.);
        assert_eq!(
            square,
            Rect::from_min_size(pos2(458., 634.), vec2(72., 72.))
        );
        let name = name_rect(cell, 72.);
        assert_eq!(name, Rect::from_min_max(pos2(450., 710.), pos2(538., 726.)));
        assert_eq!(cell.bottom() - name.bottom(), 6.);
        let field = field_rect(cell, 72.);
        assert_eq!((field.width(), field.height()), (92., 21.));
        assert_eq!(field.center().y, name.center().y);
        assert_eq!(badge_corner(square), pos2(527., 637.));
    }

    /// An image is whole inside its square, 4 points from the sides it reaches, in its own
    /// proportions, also when it is far smaller than the square.
    #[test]
    fn an_image_fits_its_square_whole() {
        let square = Rect::from_min_size(pos2(0., 0.), vec2(72., 72.));
        assert_eq!(image_rect(square, [2, 2]), square.shrink(4.));
        let wide = image_rect(square, [128, 64]);
        assert_eq!((wide.width(), wide.height()), (64., 32.));
        assert_eq!(wide.center(), square.center());
        let tall = image_rect(square, [1, 4]);
        assert_eq!((tall.width(), tall.height()), (16., 64.));
        assert_eq!(image_rect(square, [0, 0]), square.shrink(4.));
    }

    /// A small image is its own thumbnail; a big one is reduced to 256 on its longest side,
    /// in its proportions, by the nearest pixels, never blended.
    #[test]
    fn a_big_image_is_reduced_by_its_nearest_pixels() {
        let small = PaintImage::new(3, 2, [10, 20, 30, 255]).unwrap();
        assert_eq!(thumbnail_pixels(&small).size, [3, 2]);
        let mut big = PaintImage::new(1024, 512, [0, 0, 0, 255]).unwrap();
        // Left half white, right half black: the reduction has only those two colours.
        for y in 0..512 {
            for x in 0..512 {
                let at = (y * 1024 + x) * 4;
                big.pixels[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let thumb = thumbnail_pixels(&big);
        assert_eq!(thumb.size, [256, 128]);
        assert!(
            thumb
                .pixels
                .iter()
                .all(|p| { *p == egui::Color32::WHITE || *p == egui::Color32::BLACK })
        );
        assert_eq!(thumb.pixels[0], egui::Color32::WHITE);
        assert_eq!(thumb.pixels[255], egui::Color32::BLACK);
        let line = PaintImage::new(1000, 1, [9, 9, 9, 255]).unwrap();
        assert_eq!(thumbnail_pixels(&line).size, [256, 1]);
    }

    /// The store keeps one thumbnail per image, forgets one whose pixels changed, and never
    /// holds more than its limit: the one used longest ago goes first.
    #[test]
    fn the_thumbnails_are_bounded() {
        let ctx = egui::Context::default();
        let texture = |name: &str| {
            Some(ctx.load_texture(
                name,
                egui::ColorImage::filled([1, 1], egui::Color32::WHITE),
                egui::TextureOptions::NEAREST,
            ))
        };
        let mut thumbs = Thumbnails::default();
        assert!(thumbs.get("a").is_none());
        thumbs.keep("a", texture("a"));
        thumbs.keep("broken", None);
        assert!(thumbs.get("a").is_some_and(|t| t.is_some()));
        assert!(thumbs.get("broken").is_some_and(|t| t.is_none()));
        thumbs.forget("a");
        assert!(thumbs.get("a").is_none());
        thumbs.keep("first", texture("first"));
        for index in 0..THUMB_LIMIT {
            // One image a pass, as the Properties' thumbnail of the selected one.
            thumbs.begin_pass(index as u64 + 1);
            let id = format!("img{index}");
            thumbs.keep(&id, texture(&id));
            // "first" stays the one most used.
            assert!(thumbs.get("first").is_some());
        }
        assert_eq!(thumbs.len(), THUMB_LIMIT);
        assert!(thumbs.get("first").is_some());
        assert!(thumbs.get("broken").is_none(), "used longest ago, it went");
        thumbs.retain(|id| id != "first");
        assert!(thumbs.get("first").is_none());
        thumbs.clear();
        assert_eq!(thumbs.len(), 0);
    }

    /// A grid showing more images than the limit, frame after frame, as `library_grid` does:
    /// each pass touches every visible cell in order and makes at most `THUMB_LOADS` missing
    /// ones. The store settles: after the first passes nothing is missing and nothing is made
    /// again. Leaving the grid lets the store shrink back to its limit.
    #[test]
    fn a_grid_bigger_than_the_limit_settles() {
        let ctx = egui::Context::default();
        let visible: Vec<String> = (0..100).map(|index| format!("img{index}")).collect();
        let mut thumbs = Thumbnails::default();
        let mut misses_per_pass = Vec::new();
        for pass in 1..=40u64 {
            thumbs.begin_pass(pass);
            let (mut loads, mut misses) = (0, 0);
            for id in &visible {
                if thumbs.get(id).is_some() {
                    continue;
                }
                misses += 1;
                if loads < THUMB_LOADS {
                    loads += 1;
                    let texture = ctx.load_texture(
                        id,
                        egui::ColorImage::filled([1, 1], egui::Color32::WHITE),
                        egui::TextureOptions::NEAREST,
                    );
                    thumbs.keep(id, Some(texture));
                }
            }
            misses_per_pass.push(misses);
        }
        // 100 images at 4 a pass: all made by the 25th pass, then never again.
        assert_eq!(misses_per_pass[0], 100);
        assert!(misses_per_pass[25..].iter().all(|&misses| misses == 0));
        assert_eq!(thumbs.len(), visible.len());
        // Another folder, two passes on: its few images push out the ones no pass uses now.
        thumbs.begin_pass(42);
        for index in 0..4 {
            thumbs.keep(&format!("other{index}"), None);
        }
        assert_eq!(thumbs.len(), THUMB_LIMIT);
        assert!(thumbs.get("other0").is_some());
    }
}
