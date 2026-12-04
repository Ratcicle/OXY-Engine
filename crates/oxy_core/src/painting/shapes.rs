//! Rectangles and ellipses in a box of whole pixels (see the convention in `pixel_box.rs`),
//! filled or only their outline, laid in one coat: each pixel of the shape once, however the
//! outline is made.
use super::{OTHER_CLIP, PaintImage, PixelMask, laid, mask::Run, pixel_box::PixelBox};

/// The outline of a shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Rect,
    /// The ellipse inscribed in the box: it touches the four sides, is the same mirrored either
    /// way, and is the pixel ellipse of Aseprite (Zingl's rasterizer): a 1 × 1 box is one pixel,
    /// a 1 × N or N × 1 box the whole line, a 2 × 2 box the four pixels, and a 3 × 3 box a plus.
    Ellipse,
}

/// A rectangle or an ellipse in `area`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub kind: ShapeKind,
    pub area: PixelBox,
    /// Only the outline, this many pixels thick inward. 1 is the shape's edge: its pixels with a
    /// side (left, right, up or down) outside it, a line one pixel thick that always joins at
    /// the corners (a flat or tall ellipse's steps too), as the pixel ellipse of Aseprite. Thicker
    /// is that edge and the shape less the same shape in the box that many pixels smaller on
    /// every side; one thicker than half the box is the whole shape. For a rectangle both are the
    /// box less the smaller box. None fills it.
    pub outline: Option<u32>,
}

/// The strength, in 255, of a coat of `opacity`, from 0 to 1.
pub(super) fn coat_of(opacity: f32) -> Result<u8, String> {
    if !(0.0..=1.0).contains(&opacity) {
        return Err("A opacidade vai de 0 a 1; escolha um valor nessa faixa.".into());
    }
    Ok((opacity * 255.).round() as u8)
}

impl Shape {
    /// Its pixels, row after row from the top, at most two runs a row (an outline's sides),
    /// left before right. Uncut: a box past the image gives rows past it.
    pub fn runs(&self) -> Result<Vec<Run>, String> {
        let outer = spans(self.kind, self.area);
        let Some(thickness) = self.outline else {
            return Ok(outer);
        };
        if thickness == 0 {
            return Err("O contorno tem ao menos 1 pixel de espessura.".into());
        }
        // Each row of the outline is a left part from the row's first pixel and a right part
        // to its last: the edge's, widened to the hole's when the outline is thicker.
        let mut sides = edge(&outer);
        if thickness > 1 {
            let Some(inner_box) = self.area.shrink(thickness) else {
                return Ok(outer);
            };
            // One row of the inner shape for each row of its box, from the top.
            let inner = spans(self.kind, inner_box);
            let inner_top = inner_box.min()[1];
            for (run, side) in outer.iter().zip(&mut sides) {
                let hole = run
                    .y
                    .checked_sub(inner_top)
                    .and_then(|row| inner.get(row as usize));
                match hole {
                    Some(hole) => {
                        if hole.first > run.first {
                            side.0 = side.0.max((hole.first - 1).min(run.last));
                        }
                        if hole.last < run.last {
                            side.1 = side.1.min((hole.last + 1).max(run.first));
                        }
                    }
                    // No hole on this row: all of it.
                    None => *side = (run.last, run.first),
                }
            }
        }
        let mut runs = Vec::with_capacity(outer.len() * 2);
        for (run, (left, right)) in outer.into_iter().zip(sides) {
            if left.saturating_add(1) >= right {
                runs.push(run);
            } else {
                runs.push(Run { last: left, ..run });
                runs.push(Run {
                    first: right,
                    ..run
                });
            }
        }
        Ok(runs)
    }
    /// Its pixels on an image of `size`, as a mask (the part of it on the image).
    pub fn mask(&self, size: [u32; 2]) -> Result<PixelMask, String> {
        let mut mask = PixelMask::new(size)?;
        for run in self.runs()? {
            for x in run.first..=run.last {
                mask.insert(x, run.y);
            }
        }
        Ok(mask)
    }
}

/// The edge of a shape given as one run a row, rows in a row from the top: for each row, the
/// last pixel of its left part and the first of its right part (they meet or cross when the row
/// is all edge). A pixel is on the edge when a side of it is outside the shape: the row's ends,
/// and the pixels past the ends of the row above or below. The top and bottom rows are all edge.
fn edge(rows: &[Run]) -> Vec<(u32, u32)> {
    rows.iter()
        .enumerate()
        .map(|(index, run)| {
            let (Some(above), Some(below)) = (
                index.checked_sub(1).and_then(|above| rows.get(above)),
                rows.get(index + 1),
            ) else {
                return (run.last, run.first);
            };
            // The columns both neighbours cover; past them, a side is outside.
            let (inside_first, inside_last) =
                (above.first.max(below.first), above.last.min(below.last));
            (
                run.first.max(inside_first.saturating_sub(1)).min(run.last),
                run.last.min(inside_last.saturating_add(1)).max(run.first),
            )
        })
        .collect()
}

/// The rows of the whole shape of `kind` in `area`, one run each, from the top.
fn spans(kind: ShapeKind, area: PixelBox) -> Vec<Run> {
    let [left, top] = area.min();
    let [right, _] = area.max();
    match kind {
        ShapeKind::Rect => (0..area.height())
            .map(|row| Run {
                y: top + row,
                first: left,
                last: right,
            })
            .collect(),
        ShapeKind::Ellipse => ellipse_spans(area.width(), area.height())
            .into_iter()
            .enumerate()
            .map(|(row, (first, last))| Run {
                y: top + row as u32,
                first: left + first,
                last: left + last,
            })
            .collect(),
    }
}

/// The columns each row of the ellipse inscribed in a box of `width` × `height` takes, from the
/// first row: Zingl's rasterizer of an ellipse in a rectangle ("A Rasterizing Algorithm for
/// Drawing Curves", 2012), whose error terms are whole numbers, so every size is exact. Each
/// row runs between the outline's two pixels on it.
fn ellipse_spans(width: u32, height: u32) -> Vec<(u32, u32)> {
    let (w, h) = (i64::from(width), i64::from(height));
    let mut rows: Vec<Option<(i64, i64)>> = vec![None; height as usize];
    let mut take = |y: i64, from: i64, to: i64| {
        let (from, to) = (from.max(0), to.min(w - 1));
        if (0..h).contains(&y) && from <= to {
            let row = &mut rows[y as usize];
            *row = Some(row.map_or((from, to), |(a, b)| (a.min(from), b.max(to))));
        }
    };
    // The diameters between the centres of the end pixels.
    let (a, b) = (i128::from(w - 1), i128::from(h - 1));
    let odd = b & 1;
    let mut dx = 4 * (1 - a) * b * b;
    let mut dy = 4 * (odd + 1) * a * a;
    let mut err = dx + dy + odd * a * a;
    let (mut x0, mut x1) = (0i64, w - 1);
    let mut y0 = (h - 1 + 1) / 2;
    let mut y1 = y0 - odd as i64;
    let (step_y, step_x) = (8 * a * a, 8 * b * b);
    loop {
        take(y0, x0, x1);
        take(y1, x0, x1);
        let e2 = 2 * err;
        if e2 <= dy {
            y0 += 1;
            y1 -= 1;
            dy += step_y;
            err += dy;
        }
        if e2 >= dx || 2 * err > dy {
            x0 += 1;
            x1 -= 1;
            dx += step_x;
            err += dx;
        }
        if x0 > x1 {
            break;
        }
    }
    // A flat ellipse stops before its tips.
    while i128::from(y0 - y1) <= b {
        take(y0, x0 - 1, x1 + 1);
        take(y1, x0 - 1, x1 + 1);
        y0 += 1;
        y1 -= 1;
    }
    rows.into_iter()
        .map(|row| {
            let (first, last) = row.expect("every row of the box has a pixel of the ellipse");
            (first as u32, last as u32)
        })
        .collect()
}

impl PaintImage {
    /// Lays `color` on the pixels of `shape`, one coat of `opacity` (0 to 1) each, only on the
    /// pixels of `clip` when there is one; a fully transparent colour erases, as the brush does.
    /// The part of the shape past the image is left out.
    pub fn shape(
        &mut self,
        shape: &Shape,
        color: [u8; 4],
        opacity: f32,
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        let coat = coat_of(opacity)?;
        if clip.is_some_and(|clip| !clip.fits(self)) {
            return Err(OTHER_CLIP.into());
        }
        let runs = shape.runs()?;
        if coat == 0 {
            return Ok(false);
        }
        let mut changed = false;
        for run in runs {
            if run.y >= self.height || run.first >= self.width {
                continue;
            }
            for x in run.first..=run.last.min(self.width - 1) {
                if clip.is_none_or(|clip| clip.contains(x, run.y)) {
                    let under = self.pixel(x, run.y);
                    changed |= self.set_pixel(x, run.y, laid(color, coat, under));
                }
            }
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: [u8; 4] = [235, 231, 218, 255];
    const INK: [u8; 4] = [20, 30, 40, 255];

    /// The shape drawn on a blank image as rows of `#` and `.`.
    fn drawn(
        kind: ShapeKind,
        size: [u32; 2],
        a: [u32; 2],
        b: [u32; 2],
        outline: Option<u32>,
    ) -> Vec<String> {
        let mut image = PaintImage::new(size[0], size[1], BASE).unwrap();
        let shape = Shape {
            kind,
            area: PixelBox::new(a, b),
            outline,
        };
        image.shape(&shape, INK, 1., None).unwrap();
        (0..size[1])
            .map(|y| {
                (0..size[0])
                    .map(|x| if image.pixel(x, y) == INK { '#' } else { '.' })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn small_ellipses_are_the_pixel_ellipses_of_their_boxes() {
        let e = |w: u32, h: u32| drawn(ShapeKind::Ellipse, [w, h], [0, 0], [w - 1, h - 1], None);
        assert_eq!(e(1, 1), ["#"]);
        assert_eq!(e(1, 4), ["#", "#", "#", "#"]);
        assert_eq!(e(5, 1), ["#####"]);
        assert_eq!(e(2, 2), ["##", "##"]);
        assert_eq!(e(3, 3), [".#.", "###", ".#."]);
        assert_eq!(e(4, 4), [".##.", "####", "####", ".##."]);
        assert_eq!(e(5, 5), [".###.", "#####", "#####", "#####", ".###."]);
        assert_eq!(e(2, 5), ["##", "##", "##", "##", "##"]);
        assert_eq!(e(8, 3), ["..####..", "########", "..####.."]);
    }

    #[test]
    fn every_ellipse_touches_its_box_is_mirrored_both_ways_and_has_no_holes() {
        for w in 1..=24u32 {
            for h in 1..=24u32 {
                let rows = ellipse_spans(w, h);
                assert_eq!(rows.len(), h as usize);
                let mirrored = |a: (u32, u32)| (w - 1 - a.1, w - 1 - a.0);
                for (index, row) in rows.iter().enumerate() {
                    assert_eq!(mirrored(*row), *row, "{w}×{h} row {index} across");
                    assert_eq!(
                        rows[h as usize - 1 - index],
                        *row,
                        "{w}×{h} row {index} down"
                    );
                    // From the middle out, each row is at most as wide as the one before.
                    if index > 0 && index <= (h as usize - 1) / 2 {
                        let before = rows[index - 1];
                        assert!(
                            row.0 <= before.0 && row.1 >= before.1,
                            "{w}×{h} row {index}"
                        );
                    }
                }
                assert!(rows.iter().any(|row| row.0 == 0), "{w}×{h} left side");
                assert_eq!(rows[0], mirrored(rows[0]));
                let middle = rows[(h as usize - 1) / 2];
                assert_eq!(middle, (0, w - 1), "{w}×{h} widest row");
            }
        }
    }

    #[test]
    fn an_outline_is_the_shape_less_the_shape_inside_and_whole_when_thick() {
        let rect = |outline| drawn(ShapeKind::Rect, [7, 6], [1, 1], [5, 4], outline);
        assert_eq!(
            rect(Some(1)),
            [
                ".......", ".#####.", ".#...#.", ".#...#.", ".#####.", "......."
            ]
        );
        assert_eq!(
            rect(None),
            [
                ".......", ".#####.", ".#####.", ".#####.", ".#####.", "......."
            ]
        );
        // Thicker than half the box: nothing is left inside, so it is the whole rectangle.
        assert_eq!(rect(Some(2)), rect(None));
        assert_eq!(rect(Some(40)), rect(None));
        let ring = drawn(ShapeKind::Ellipse, [7, 7], [0, 0], [6, 6], Some(1));
        assert_eq!(
            ring,
            [
                "..###..", ".#...#.", "#.....#", "#.....#", "#.....#", ".#...#.", "..###.."
            ]
        );
        let whole = drawn(ShapeKind::Ellipse, [7, 7], [0, 0], [6, 6], None);
        assert_eq!(
            drawn(ShapeKind::Ellipse, [7, 7], [0, 0], [6, 6], Some(4)),
            whole
        );
        let mut image = PaintImage::new(4, 4, BASE).unwrap();
        let zero = Shape {
            kind: ShapeKind::Rect,
            area: PixelBox::new([0, 0], [3, 3]),
            outline: Some(0),
        };
        assert_eq!(
            image.shape(&zero, INK, 1., None).unwrap_err(),
            "O contorno tem ao menos 1 pixel de espessura."
        );
    }

    /// Whether the `#` of `rows` are one piece, pixels touching by a side or a corner.
    fn joined(rows: &[String]) -> bool {
        let lit: Vec<(i64, i64)> = rows
            .iter()
            .enumerate()
            .flat_map(|(y, row)| {
                row.chars()
                    .enumerate()
                    .filter(|(_, c)| *c == '#')
                    .map(move |(x, _)| (x as i64, y as i64))
            })
            .collect();
        let Some(&first) = lit.first() else {
            return true;
        };
        let mut seen = vec![first];
        let mut next = vec![first];
        while let Some((x, y)) = next.pop() {
            for near in &lit {
                if (near.0 - x).abs() <= 1 && (near.1 - y).abs() <= 1 && !seen.contains(near) {
                    seen.push(*near);
                    next.push(*near);
                }
            }
        }
        seen.len() == lit.len()
    }

    #[test]
    fn an_ellipse_outline_joins_at_its_steps_however_flat_or_tall() {
        let ring = |w: u32, h: u32, outline| {
            drawn(
                ShapeKind::Ellipse,
                [w, h],
                [0, 0],
                [w - 1, h - 1],
                Some(outline),
            )
        };
        // The steps of a flat ellipse reach the row above or below them, as Aseprite draws it.
        assert_eq!(
            ring(20, 6, 1),
            [
                ".....##########.....",
                "..###..........###..",
                "##................##",
                "##................##",
                "..###..........###..",
                ".....##########.....",
            ]
        );
        assert_eq!(
            ring(20, 4, 1),
            [
                "....############....",
                "####............####",
                "####............####",
                "....############....",
            ]
        );
        assert_eq!(ring(5, 5, 1), [".###.", "#...#", "#...#", "#...#", ".###."]);
        assert_eq!(
            ring(6, 20, 1)[..6],
            ["..##..", "..##..", ".#..#.", ".#..#.", ".#..#.", "#....#"]
        );
        // Thicker: the edge and the shape less the smaller one, never thinner than the edge.
        assert_eq!(
            ring(20, 6, 2),
            [
                ".....##########.....",
                "..################..",
                "##................##",
                "##................##",
                "..################..",
                ".....##########.....",
            ]
        );
        for w in 1..=32u32 {
            for h in 1..=32u32 {
                let whole = drawn(ShapeKind::Ellipse, [w, h], [0, 0], [w - 1, h - 1], None);
                for outline in 1..=4 {
                    let rows = ring(w, h, outline);
                    assert!(joined(&rows), "{w}×{h} outline {outline}: {rows:#?}");
                    // Each outline holds the one thinner than it and stays in the shape.
                    let thinner = (outline > 1).then(|| ring(w, h, outline - 1));
                    for (y, row) in rows.iter().enumerate() {
                        for (x, c) in row.chars().enumerate() {
                            let inside = whole[y].as_bytes()[x] == b'#';
                            assert!(c == '.' || inside, "{w}×{h} outline {outline}");
                            if let Some(thinner) = &thinner {
                                let before = thinner[y].as_bytes()[x] == b'#';
                                assert!(!before || c == '#', "{w}×{h} outline {outline}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_shape_lays_one_coat_erases_with_transparent_and_keeps_to_the_clip() {
        let area = PixelBox::new([1, 1], [6, 6]);
        let shape = Shape {
            kind: ShapeKind::Rect,
            area,
            outline: None,
        };
        // Half a coat of red over white: each pixel once, as one stamp of the brush lays it.
        let mut half = PaintImage::new(8, 8, [255; 4]).unwrap();
        assert_eq!(half.shape(&shape, [255, 0, 0, 255], 0.5, None), Ok(true));
        assert_eq!(half.pixel(3, 3), laid([255, 0, 0, 255], 128, [255; 4]));
        assert_eq!(half.pixel(0, 0), [255; 4]);
        // Erasing takes the alpha away; a clip keeps the shape inside it.
        let mut erased = PaintImage::new(8, 8, BASE).unwrap();
        let mut clip = PixelMask::new([8, 8]).unwrap();
        clip.insert(2, 2);
        clip.insert(7, 7);
        assert_eq!(erased.shape(&shape, [0; 4], 1., Some(&clip)), Ok(true));
        assert_eq!(erased.pixel(2, 2), [0; 4]);
        assert_eq!(erased.pixel(3, 3), BASE);
        assert_eq!(erased.pixel(7, 7), BASE);
        // Past the image the shape is cut; a clip of another size and a bad opacity are refused.
        let mut cut = PaintImage::new(4, 4, BASE).unwrap();
        let past = Shape {
            area: PixelBox::new([2, 2], [9, 9]),
            ..shape
        };
        assert_eq!(cut.shape(&past, INK, 1., None), Ok(true));
        assert_eq!(cut.pixel(3, 3), INK);
        assert_eq!(cut.pixel(1, 1), BASE);
        let small = PixelMask::new([2, 2]).unwrap();
        assert!(cut.shape(&shape, INK, 1., Some(&small)).is_err());
        assert_eq!(
            cut.shape(&shape, INK, 1.5, None).unwrap_err(),
            "A opacidade vai de 0 a 1; escolha um valor nessa faixa."
        );
        assert_eq!(cut.clone().shape(&shape, INK, 0., None), Ok(false));
    }

    #[test]
    fn the_mask_of_a_shape_holds_the_pixels_it_paints() {
        let shape = Shape {
            kind: ShapeKind::Ellipse,
            area: PixelBox::new([2, 1], [12, 8]),
            outline: Some(2),
        };
        let mut image = PaintImage::new(16, 12, BASE).unwrap();
        image.shape(&shape, INK, 1., None).unwrap();
        let mask = shape.mask([16, 12]).unwrap();
        for y in 0..12 {
            for x in 0..16 {
                assert_eq!(mask.contains(x, y), image.pixel(x, y) == INK, "{x}, {y}");
            }
        }
    }
}
