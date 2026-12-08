//! The pixels painting may touch: any set of them, and those the faces of a piece show.
//!
//! A face shows a pixel when one of its triangles, on the image, lies over more than a sliver of
//! the pixel's square: the pixels a nearest sampler reads somewhere on the face, and no other.
//! So painting inside the mask of a face reaches every pixel the face shows, with no seam along
//! its edges, and a face whose edge runs along a pixel boundary does not take the row beyond
//! it, which is the neighbour's. A pixel two faces share an edge across belongs to both.
use super::PaintImage;
use crate::geometry::{ComponentId, EditableMesh, Triangle};
use std::collections::HashSet;

/// How far into a pixel a triangle must reach, in pixels, to show it: what a GPU resolves of a
/// texel, and far more than the rounding of a UV meant to sit on a pixel boundary.
const SLIVER: f64 = 1. / 256.;

/// A set of pixels of an image of one size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelMask {
    width: u32,
    height: u32,
    words: Vec<u64>,
}
impl PixelMask {
    /// No pixel of an image of `size`, which has the limits of an image.
    pub fn new(size: [u32; 2]) -> Result<Self, String> {
        check(size)?;
        Ok(Self::sized(size[0], size[1]))
    }
    /// No pixel of `image`.
    pub fn of(image: &PaintImage) -> Self {
        Self::sized(image.width, image.height)
    }
    fn sized(width: u32, height: u32) -> Self {
        let pixels = u64::from(width) * u64::from(height);
        Self {
            width,
            height,
            words: vec![0; pixels.div_ceil(64) as usize],
        }
    }
    pub fn size(&self) -> [u32; 2] {
        [self.width, self.height]
    }
    /// A mask only serves the image size it was made for.
    pub fn fits(&self, image: &PaintImage) -> bool {
        self.width == image.width && self.height == image.height
    }
    fn place(&self, x: u32, y: u32) -> Option<(usize, u64)> {
        (x < self.width && y < self.height).then(|| {
            let pixel = u64::from(y) * u64::from(self.width) + u64::from(x);
            ((pixel / 64) as usize, 1u64 << (pixel % 64))
        })
    }
    pub fn contains(&self, x: u32, y: u32) -> bool {
        self.place(x, y)
            .is_some_and(|(word, bit)| self.words[word] & bit != 0)
    }
    /// Adds a pixel; one outside the image is left out. True when the mask changed.
    pub fn insert(&mut self, x: u32, y: u32) -> bool {
        let Some((word, bit)) = self.place(x, y) else {
            return false;
        };
        let new = self.words[word] & bit == 0;
        self.words[word] |= bit;
        new
    }
    /// Takes a pixel out. True when the mask changed.
    pub fn remove(&mut self, x: u32, y: u32) -> bool {
        let Some((word, bit)) = self.place(x, y) else {
            return false;
        };
        let had = self.words[word] & bit != 0;
        self.words[word] &= !bit;
        had
    }
    /// Keeps only the pixels that `other`, a mask of an image of the same size, also has: a fill
    /// by face held inside the faces painting is locked to.
    pub fn intersect(&mut self, other: &PixelMask) -> Result<(), String> {
        if self.size() != other.size() {
            return Err(
                "As duas áreas de pintura foram calculadas para imagens de tamanhos diferentes. \
                 Escolha as faces de novo nesta imagem."
                    .into(),
            );
        }
        for (word, keep) in self.words.iter_mut().zip(&other.words) {
            *word &= keep;
        }
        Ok(())
    }
    pub fn count(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|w| *w == 0)
    }
    /// Its pixels, row after row from the top.
    pub fn pixels(&self) -> impl Iterator<Item = [u32; 2]> + '_ {
        let width = u64::from(self.width);
        self.words
            .iter()
            .enumerate()
            .flat_map(move |(index, word)| {
                let mut rest = *word;
                std::iter::from_fn(move || {
                    (rest != 0).then(|| {
                        let pixel = index as u64 * 64 + u64::from(rest.trailing_zeros());
                        rest &= rest - 1;
                        [(pixel % width) as u32, (pixel / width) as u32]
                    })
                })
            })
    }
    /// The first and the last column and row with a pixel: `[left, top, right, bottom]`.
    pub fn bounds(&self) -> Option<[u32; 4]> {
        self.pixels().fold(None, |bounds, [x, y]| {
            Some(
                bounds.map_or([x, y, x, y], |[left, top, right, bottom]: [u32; 4]| {
                    [left.min(x), top.min(y), right.max(x), bottom.max(y)]
                }),
            )
        })
    }
    /// The pixels of a row from `first` to `last`, both of the image.
    pub(super) fn insert_row(&mut self, y: u32, first: u32, last: u32) {
        let (Some((start, low)), Some((end, high))) = (self.place(first, y), self.place(last, y))
        else {
            return;
        };
        // From the bit of the first pixel up, and from the bit of the last one down.
        let (from, to) = (!(low - 1), high | (high - 1));
        if start == end {
            self.words[start] |= from & to;
        } else if start < end {
            self.words[start] |= from;
            self.words[start + 1..end].fill(u64::MAX);
            self.words[end] |= to;
        }
    }
    /// Adds what the faces of `mesh` that `wanted` picks show.
    fn cover_faces(&mut self, mesh: &EditableMesh, wanted: impl Fn(ComponentId) -> bool) {
        face_rows(mesh, self.size(), wanted, |_, run| {
            self.insert_row(run.y, run.first, run.last)
        });
    }
}

/// Pixels side by side on one row of an image: from the column `first` to `last`, both included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Run {
    pub y: u32,
    pub first: u32,
    pub last: u32,
}

/// Refuses a size no image has, with the limits of an image.
fn check(size: [u32; 2]) -> Result<(), String> {
    let [width, height] = size;
    if width == 0
        || height == 0
        || width > 16384
        || height > 16384
        || u64::from(width) * u64::from(height) > 67_108_864
    {
        return Err("Textura deve ter dimensões positivas e até 64 milhões de pixels".into());
    }
    Ok(())
}

/// The pixels a triangle with `corners`, in pixels of an image of `size`, shows of each row:
/// those it reaches more than `sliver` into. The rows and columns at the border stand for
/// everything beyond them, as the sampler clamps a UV outside the image. Each row goes to
/// `take`. True when the triangle shows any.
fn rows(size: [u32; 2], corners: [[f64; 2]; 3], sliver: f64, mut take: impl FnMut(Run)) -> bool {
    let (columns, rows) = (i64::from(size[0]), i64::from(size[1]));
    let ys = corners.map(|c| c[1]);
    let Some((first, last)) = span(
        ys.iter().copied().fold(f64::INFINITY, f64::min),
        ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        sliver,
    ) else {
        return false;
    };
    let mut shown = false;
    for row in first.clamp(0, rows - 1)..=last.clamp(0, rows - 1) {
        let low = if row == 0 {
            f64::NEG_INFINITY
        } else {
            row as f64 + sliver
        };
        let high = if row == rows - 1 {
            f64::INFINITY
        } else {
            (row + 1) as f64 - sliver
        };
        let Some((left, right)) = extent(corners, low, high) else {
            continue;
        };
        let Some((first, last)) = span(left, right, sliver) else {
            continue;
        };
        take(Run {
            y: row as u32,
            first: first.clamp(0, columns - 1) as u32,
            last: last.clamp(0, columns - 1) as u32,
        });
        shown = true;
    }
    shown
}

/// Gives `take` the rows of pixels that each face of `mesh` picked by `wanted` shows on an image
/// of `size`, face after face in the order of the piece. The rows of one face may cross.
fn face_rows(
    mesh: &EditableMesh,
    size: [u32; 2],
    wanted: impl Fn(ComponentId) -> bool,
    mut take: impl FnMut(ComponentId, Run),
) {
    let scale = [f64::from(size[0]), f64::from(size[1])];
    // The triangles come face after face.
    for face in mesh
        .prepared()
        .triangles
        .chunk_by(|a, b| a.face == b.face)
        .filter(|triangles| wanted(triangles[0].face))
    {
        let id = face[0].face;
        let corners = |triangle: &Triangle| {
            let face = mesh.face(triangle.face).expect("Validated face");
            triangle.corners.map(|corner| {
                let uv = face.corners[corner].uv;
                [f64::from(uv[0]) * scale[0], f64::from(uv[1]) * scale[1]]
            })
        };
        let mut shown = false;
        for triangle in face {
            shown |= rows(size, corners(triangle), SLIVER, |run| take(id, run));
        }
        // A face thinner than a sliver, or folded onto a line or a point of the image, still
        // shows the pixels it touches.
        if !shown {
            for triangle in face {
                rows(size, corners(triangle), 0., |run| take(id, run));
            }
        }
    }
}

/// The pixels each face of `mesh` shows on an image of `size` (see the rule at the top), face
/// after face in the order of the piece: its rows from the top, each pixel once. What
/// [`face_mask`] gives for one face, without an image-sized mask for each.
pub fn face_runs(
    mesh: &EditableMesh,
    size: [u32; 2],
) -> Result<Vec<(ComponentId, Vec<Run>)>, String> {
    check(size)?;
    let mut faces: Vec<(ComponentId, Vec<Run>)> = Vec::with_capacity(mesh.data().faces.len());
    face_rows(
        mesh,
        size,
        |_| true,
        |face, run| match faces.last_mut() {
            Some((last, runs)) if *last == face => runs.push(run),
            _ => faces.push((face, vec![run])),
        },
    );
    for (_, runs) in &mut faces {
        runs.sort_unstable();
        let mut joined: Vec<Run> = Vec::with_capacity(runs.len());
        for run in runs.iter() {
            match joined.last_mut() {
                // Rows of two triangles of the face that cross or touch are one row.
                Some(last) if last.y == run.y && run.first <= last.last.saturating_add(1) => {
                    last.last = last.last.max(run.last);
                }
                _ => joined.push(*run),
            }
        }
        *runs = joined;
    }
    Ok(faces)
}

/// The whole pixels from `min` to `max` that the range reaches more than `sliver` into, before
/// the image's border cuts them; with no sliver, the pixels it touches, at least one.
fn span(min: f64, max: f64, sliver: f64) -> Option<(i64, i64)> {
    let first = (min + sliver).floor();
    let mut last = (max - sliver).ceil() - 1.;
    if sliver == 0. {
        last = last.max(first);
    }
    // The casts keep a number too large at the end of the range.
    (first <= last).then_some((first as i64, last as i64))
}

/// From where to where, across, a triangle goes between the heights `low` and `high`.
fn extent(corners: [[f64; 2]; 3], low: f64, high: f64) -> Option<(f64, f64)> {
    let mut range: Option<(f64, f64)> = None;
    let mut take = |x: f64| {
        range = Some(range.map_or((x, x), |(left, right)| (left.min(x), right.max(x))));
    };
    for (index, a) in corners.iter().enumerate() {
        let b = corners[(index + 1) % 3];
        if a[1] >= low && a[1] <= high {
            take(a[0]);
        }
        for edge in [low, high] {
            if edge.is_finite() && (a[1] - edge) * (b[1] - edge) < 0. {
                take(a[0] + (edge - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
            }
        }
    }
    range
}

/// The pixels of an image of `size` that `faces` of `mesh` show (see the rule at the top). No
/// face gives an empty mask.
pub fn face_mask(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    size: [u32; 2],
) -> Result<PixelMask, String> {
    let mut mask = PixelMask::new(size)?;
    let wanted: HashSet<ComponentId> = faces.iter().copied().collect();
    if wanted.iter().any(|face| mesh.face(*face).is_none()) {
        return Err(
            "Uma das faces escolhidas não existe mais nesta peça. Selecione as faces de novo."
                .into(),
        );
    }
    mask.cover_faces(mesh, |face| wanted.contains(&face));
    Ok(mask)
}

/// The pixels of an image of `size` that the whole piece shows: the mask of all its faces.
pub fn piece_mask(mesh: &EditableMesh, size: [u32; 2]) -> Result<PixelMask, String> {
    let mut mask = PixelMask::new(size)?;
    mask.cover_faces(mesh, |_| true);
    Ok(mask)
}

/// [`face_mask`] and the pixels around it, corners too, that no other face of the piece shows:
/// what a smooth (linear) sampler blends into the edges of the faces, without the neighbours'.
pub fn padded_face_mask(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    size: [u32; 2],
) -> Result<PixelMask, String> {
    let shown = face_mask(mesh, faces, size)?;
    let wanted: HashSet<ComponentId> = faces.iter().copied().collect();
    let mut others = PixelMask::sized(size[0], size[1]);
    others.cover_faces(mesh, |face| !wanted.contains(&face));
    let mut padded = shown.clone();
    for [x, y] in shown.pixels() {
        for (nx, ny) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
            // Past the image the sum wraps and names no pixel.
            let (nx, ny) = (x.wrapping_add_signed(nx), y.wrapping_add_signed(ny));
            if !others.contains(nx, ny) {
                padded.insert(nx, ny);
            }
        }
    }
    Ok(padded)
}

impl PaintImage {
    /// Gives `color` to everything `faces` of `mesh` show of the image.
    pub fn fill_faces(
        &mut self,
        mesh: &EditableMesh,
        faces: &[ComponentId],
        color: [u8; 4],
    ) -> Result<bool, String> {
        let mask = face_mask(mesh, faces, [self.width, self.height])?;
        self.fill_mask(&mask, color)
    }
    /// Gives `color` to everything the piece shows of the image.
    pub fn fill_piece(&mut self, mesh: &EditableMesh, color: [u8; 4]) -> Result<bool, String> {
        let mask = piece_mask(mesh, [self.width, self.height])?;
        self.fill_mask(&mask, color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_its_pixels_one_by_one() {
        // Rows that start and end anywhere in a word, inside one and across several.
        let size = [203, 3];
        for y in 0..size[1] {
            for first in 0..size[0] {
                let mut before = PixelMask::new(size).unwrap();
                before.insert(5, 1);
                let mut expected = before.clone();
                for last in first..size[0] {
                    expected.insert(last, y);
                    let mut row = before.clone();
                    row.insert_row(y, first, last);
                    assert!(row == expected, "{y}: {first} to {last}");
                }
            }
        }
    }
}
