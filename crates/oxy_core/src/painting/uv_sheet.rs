//! A picture of the UVs of a piece on its image, drawn on the CPU for agents to look at: the
//! texture (or a checker, or nothing) under the faces, the edges of every face, each island
//! outlined in a colour of its own, the pixels two islands share hatched in magenta and black
//! (stripes no painting is mistaken for) and the faces asked for filled yellow, striped yellow
//! and black where they share the image with another island. The same mesh, image and options
//! always give the same pixels.
//!
//! The picture is the image grown by a whole number (each texture pixel a square of pixels) up
//! to [`MAX_SIDE`]; an image larger than that is shrunk by a whole number instead, so that the
//! picture fits. Pixel (x, y) of the picture shows the texture pixel (x / scale, y / scale).
use super::PaintImage;
use crate::geometry::{ComponentId, EditableMesh, uv};
use std::collections::HashMap;

/// The longest side a sheet has.
pub const MAX_SIDE: u32 = 2048;
/// The side a small image is grown to, at least, when no scale is asked.
pub const DEFAULT_SIDE: u32 = 512;
/// What a sheet shows under the faces, as agents name it.
pub const SHOWS: [&str; 3] = ["texture", "checker", "blank"];

/// What a sheet shows under the faces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Show {
    /// The texture's pixels over a checker, which shows through where they are transparent; the
    /// checker alone without a texture.
    #[default]
    Texture,
    /// A grey checker, sixteen squares along the longer side of the image.
    Checker,
    /// One dark grey.
    Blank,
}

impl Show {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "texture" => Some(Self::Texture),
            "checker" => Some(Self::Checker),
            "blank" => Some(Self::Blank),
            _ => None,
        }
    }
}

/// How a sheet is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetOptions {
    /// The size of the image the UVs measure against when no texture is given.
    pub size: [u32; 2],
    pub show: Show,
    /// The edges of every face, in black. Island outlines are drawn either way.
    pub wire: bool,
    /// Picture pixels per texture pixel; left out, the image is grown to [`DEFAULT_SIDE`] at
    /// least.
    pub scale: Option<u32>,
    /// Faces filled yellow; where they share the image with another island, their stripes are
    /// yellow and black instead of magenta and black.
    pub highlight: Vec<ComponentId>,
}

impl Default for SheetOptions {
    fn default() -> Self {
        Self {
            size: [512, 512],
            show: Show::Texture,
            wire: true,
            scale: None,
            highlight: Vec::new(),
        }
    }
}

/// A drawn sheet and what it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub image: PaintImage,
    /// Picture pixels per texture pixel: a whole number, or one over a whole number when the
    /// image was shrunk.
    pub scale: f32,
    /// The size of the image the UVs measure against.
    pub texture_size: [u32; 2],
    pub islands: usize,
    /// Pairs of faces of different islands that lie on one another (see
    /// [`uv::overlapping_faces`]) and how many faces they are.
    pub overlaps: usize,
    pub overlapping_faces: usize,
    /// The highlighted faces found in the mesh.
    pub highlighted: usize,
}

const CHECKER_LIGHT: [u8; 4] = [204, 204, 204, 255];
const CHECKER_DARK: [u8; 4] = [153, 153, 153, 255];
const BLANK: [u8; 4] = [48, 48, 48, 255];
const WIRE: [u8; 4] = [0, 0, 0, 255];
/// The two colours of the stripes over the pixels two islands share, and their width in
/// picture pixels, across the picture at 45 degrees.
const OVERLAP: [u8; 4] = [255, 0, 255, 255];
const OVERLAP_DARK: [u8; 4] = [0, 0, 0, 255];
const OVERLAP_STRIPE: u32 = 4;
const HIGHLIGHT: [u8; 4] = [255, 220, 0, 255];
/// The colours of the island outlines, by island in the order of the piece, round and round.
pub const ISLAND_COLORS: [[u8; 4]; 8] = [
    [30, 144, 255, 255],
    [0, 190, 90, 255],
    [220, 0, 220, 255],
    [0, 200, 200, 255],
    [140, 80, 255, 255],
    [150, 220, 0, 255],
    [255, 105, 180, 255],
    [0, 128, 128, 255],
];

/// A side of a face on a picture: its island and its two ends, in eighths of a pixel, the
/// smaller first.
type Side = (usize, (i64, i64), (i64, i64));

/// The mark of picture pixel (x, y) where two islands share the image: a stripe of magenta (of
/// yellow on a highlighted face, which so stays visible there) or of black, whatever lies under
/// it.
fn overlap_mark(x: u32, y: u32, highlighted: bool) -> [u8; 4] {
    if !((x + y) / OVERLAP_STRIPE).is_multiple_of(2) {
        OVERLAP_DARK
    } else if highlighted {
        HIGHLIGHT
    } else {
        OVERLAP
    }
}

/// Half of `over` on `under`.
fn half(under: [u8; 4], over: [u8; 4]) -> [u8; 4] {
    let mix = |a: u8, b: u8| ((u16::from(a) + u16::from(b)) / 2) as u8;
    [
        mix(under[0], over[0]),
        mix(under[1], over[1]),
        mix(under[2], over[2]),
        255,
    ]
}

/// `over` laid on an opaque `under` by its own opacity.
fn over(under: [u8; 4], over: [u8; 4]) -> [u8; 4] {
    let alpha = u32::from(over[3]);
    let mix =
        |a: u8, b: u8| ((u32::from(a) * (255 - alpha) + u32::from(b) * alpha + 127) / 255) as u8;
    [
        mix(under[0], over[0]),
        mix(under[1], over[1]),
        mix(under[2], over[2]),
        255,
    ]
}

/// The size of the picture and its scale, for an image of `size`.
fn picture_size(size: [u32; 2], scale: Option<u32>) -> Result<([u32; 2], f32), String> {
    let long = size[0].max(size[1]);
    if long > MAX_SIDE {
        if scale.is_some_and(|scale| scale != 1) {
            return Err(format!(
                "A textura tem {long} pixels de lado; a folha de UV a reduz para caber em \
                 {MAX_SIDE} e não aceita scale"
            ));
        }
        let divisor = long.div_ceil(MAX_SIDE);
        return Ok((size.map(|side| side.div_ceil(divisor)), 1. / divisor as f32));
    }
    let largest = MAX_SIDE / long;
    let scale = match scale {
        Some(0) => return Err("scale precisa ser um inteiro de 1 em diante".into()),
        Some(scale) if scale > largest => {
            return Err(format!(
                "scale {scale} deixaria a folha com {} pixels de lado; nesta textura de {} × {} \
                 o máximo é {largest} (até {MAX_SIDE} pixels)",
                u64::from(long) * u64::from(scale),
                size[0],
                size[1]
            ));
        }
        Some(scale) => scale,
        None => DEFAULT_SIDE.div_ceil(long).clamp(1, largest),
    };
    Ok((size.map(|side| side * scale), scale as f32))
}

/// The part of the segment from `a` to `b` inside the rectangle from the origin to `size`,
/// edges included (Liang-Barsky), or `None` when none of it is.
fn clip(a: [f32; 2], b: [f32; 2], size: [f32; 2]) -> Option<([f32; 2], [f32; 2])> {
    if !a.iter().chain(&b).all(|v| v.is_finite()) {
        return None;
    }
    let delta = [b[0] - a[0], b[1] - a[1]];
    let (mut enter, mut leave) = (0f32, 1f32);
    for (p, q) in [
        (-delta[0], a[0]),
        (delta[0], size[0] - a[0]),
        (-delta[1], a[1]),
        (delta[1], size[1] - a[1]),
    ] {
        if p == 0. {
            // Parallel to this edge: inside it all along, or never.
            if q < 0. {
                return None;
            }
            continue;
        }
        let r = q / p;
        if p < 0. {
            enter = enter.max(r);
        } else {
            leave = leave.min(r);
        }
        if enter > leave {
            return None;
        }
    }
    let at = |t: f32| [a[0] + t * delta[0], a[1] + t * delta[1]];
    Some((at(enter), at(leave)))
}

/// Draws a line of `color` from `a` to `b`, in picture pixels, one pixel wide: only the part
/// on the picture, which keeps its slope (a UV off the texture leaves its edge where it
/// crosses the border, as the fills of the faces do).
fn line(image: &mut PaintImage, a: [f32; 2], b: [f32; 2], color: [u8; 4]) {
    let Some((a, b)) = clip(a, b, [image.width as f32, image.height as f32]) else {
        return;
    };
    // A point on the far border (a UV of exactly 1) is in the last pixel.
    let pixel = |point: [f32; 2]| {
        [
            (point[0].floor() as i64).clamp(0, i64::from(image.width) - 1),
            (point[1].floor() as i64).clamp(0, i64::from(image.height) - 1),
        ]
    };
    let ([mut x, mut y], [x1, y1]) = (pixel(a), pixel(b));
    let (dx, dy) = ((x1 - x).abs(), -(y1 - y).abs());
    let (sx, sy) = (if x < x1 { 1 } else { -1 }, if y < y1 { 1 } else { -1 });
    let mut error = dx + dy;
    loop {
        image.set_pixel(x as u32, y as u32, color);
        if x == x1 && y == y1 {
            break;
        }
        let twice = 2 * error;
        if twice >= dy {
            error += dy;
            x += sx;
        }
        if twice <= dx {
            error += dx;
            y += sy;
        }
    }
}

/// Draws the UVs of `mesh` on `texture` (or on an image of `options.size` without one).
pub fn draw(
    mesh: &EditableMesh,
    texture: Option<&PaintImage>,
    options: &SheetOptions,
) -> Result<Sheet, String> {
    let size = texture.map_or(options.size, |image| [image.width, image.height]);
    if size.contains(&0) {
        return Err("A textura não tem pixels.".into());
    }
    let (out, scale) = picture_size(size, options.scale)?;
    let mut image = PaintImage::new(out[0], out[1], BLANK)?;
    // The texture pixel under each picture pixel, across and down.
    let column: Vec<u32> = (0..out[0])
        .map(|x| ((u64::from(x) * u64::from(size[0])) / u64::from(out[0])) as u32)
        .collect();
    let row: Vec<u32> = (0..out[1])
        .map(|y| ((u64::from(y) * u64::from(size[1])) / u64::from(out[1])) as u32)
        .collect();
    let cell = (size[0].max(size[1]) / 16).max(1);
    let checker = |tx: u32, ty: u32| {
        if (tx / cell + ty / cell).is_multiple_of(2) {
            CHECKER_LIGHT
        } else {
            CHECKER_DARK
        }
    };
    // Overlaps on the image itself, as painting meets them, unless the picture is smaller.
    let shrunk = out[0] < size[0];
    let overlap_size = if shrunk { out } else { size };
    let shared = uv::overlap_pixels(mesh, overlap_size)?;
    let highlighted = uv::face_pixels(mesh, &options.highlight, out)?;
    for y in 0..out[1] {
        let ty = row[y as usize];
        for x in 0..out[0] {
            let tx = column[x as usize];
            let mut color = match (options.show, texture) {
                (Show::Blank, _) => BLANK,
                (Show::Texture, Some(texture)) => over(checker(tx, ty), texture.pixel(tx, ty)),
                _ => checker(tx, ty),
            };
            let index = (y * out[0] + x) as usize;
            if highlighted[index] {
                color = half(color, HIGHLIGHT);
            }
            let overlapping = if shrunk {
                shared[index]
            } else {
                shared[(ty * size[0] + tx) as usize]
            };
            if overlapping {
                color = overlap_mark(x, y, highlighted[index]);
            }
            image.set_pixel(x, y, color);
        }
    }
    let islands = uv::islands(mesh);
    let island_of: HashMap<ComponentId, usize> = islands
        .iter()
        .enumerate()
        .flat_map(|(index, island)| island.faces.iter().map(move |&face| (face, index)))
        .collect();
    let at = |uv: [f32; 2]| [uv[0] * out[0] as f32, uv[1] * out[1] as f32];
    // A side of a face, by where its ends sit on the picture, in eighths of a pixel: a side two
    // faces of one island share is inside the island, one only a face has is on its outline.
    let key = |uv: [f32; 2]| {
        let [x, y] = at(uv);
        ((x * 8.).round() as i64, (y * 8.).round() as i64)
    };
    let data = mesh.data();
    let mut sides: HashMap<Side, usize> = HashMap::new();
    for face in &data.faces {
        let island = island_of.get(&face.id).copied().unwrap_or(0);
        let corners = &face.corners;
        for (index, corner) in corners.iter().enumerate() {
            let next = &corners[(index + 1) % corners.len()];
            let (a, b) = (key(corner.uv), key(next.uv));
            *sides.entry((island, a.min(b), a.max(b))).or_default() += 1;
        }
    }
    if options.wire {
        for face in &data.faces {
            let corners = &face.corners;
            for (index, corner) in corners.iter().enumerate() {
                let next = &corners[(index + 1) % corners.len()];
                line(&mut image, at(corner.uv), at(next.uv), WIRE);
            }
        }
    }
    for face in &data.faces {
        let island = island_of.get(&face.id).copied().unwrap_or(0);
        let color = ISLAND_COLORS[island % ISLAND_COLORS.len()];
        let corners = &face.corners;
        for (index, corner) in corners.iter().enumerate() {
            let next = &corners[(index + 1) % corners.len()];
            let (a, b) = (key(corner.uv), key(next.uv));
            if sides[&(island, a.min(b), a.max(b))] == 1 {
                line(&mut image, at(corner.uv), at(next.uv), color);
            }
        }
    }
    let overlaps = uv::overlapping_faces(mesh, size)?;
    let mut overlapping: Vec<ComponentId> = overlaps.iter().flat_map(|o| o.faces).collect();
    overlapping.sort_unstable();
    overlapping.dedup();
    let highlighted = options
        .highlight
        .iter()
        .filter(|id| mesh.face(**id).is_some())
        .count();
    Ok(Sheet {
        image,
        scale,
        texture_size: size,
        islands: islands.len(),
        overlaps: overlaps.len(),
        overlapping_faces: overlapping.len(),
        highlighted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_images_grow_by_whole_numbers_and_large_ones_shrink() {
        assert_eq!(picture_size([512, 512], None).unwrap(), ([512, 512], 1.));
        assert_eq!(picture_size([64, 32], None).unwrap(), ([512, 256], 8.));
        assert_eq!(picture_size([16, 16], Some(4)).unwrap(), ([64, 64], 4.));
        assert_eq!(
            picture_size([2048, 1024], None).unwrap(),
            ([2048, 1024], 1.)
        );
        assert_eq!(
            picture_size([4096, 1000], None).unwrap(),
            ([2048, 500], 0.5)
        );
        assert!(
            picture_size([512, 512], Some(5))
                .unwrap_err()
                .contains("máximo é 4")
        );
        assert!(picture_size([512, 512], Some(0)).is_err());
        assert!(picture_size([4096, 4096], Some(2)).is_err());
    }

    #[test]
    fn lines_stay_on_the_picture() {
        let mut image = PaintImage::new(8, 8, [0; 4]).unwrap();
        line(&mut image, [-5., 2.5], [20., 2.5], [255; 4]);
        assert!((0..8).all(|x| image.pixel(x, 2) == [255; 4]));
        line(&mut image, [8., 8.], [8., 8.], [9; 4]);
        assert_eq!(image.pixel(7, 7), [9; 4]);
    }

    /// An edge that leaves the picture is cut where it crosses the border, keeping its slope;
    /// an edge off the picture draws nothing, not a line along the border.
    #[test]
    fn lines_off_the_picture_are_cut_where_they_leave_it() {
        let side = 512;
        let mut image = PaintImage::new(side, side, [0; 4]).unwrap();
        let set = |image: &PaintImage| {
            (0..side)
                .flat_map(|y| (0..side).map(move |x| (x, y)))
                .filter(|&(x, y)| image.pixel(x, y) != [0; 4])
                .collect::<Vec<_>>()
        };
        // UVs (1.5, 0) to (0.5, 1): on the picture only from (512, 256) to (256, 512).
        line(&mut image, [768., 0.], [256., 512.], [255; 4]);
        let drawn = set(&image);
        assert!(!drawn.is_empty());
        for &(x, y) in &drawn {
            assert!(y >= 255, "({x}, {y}) is above where the edge enters");
            let on_line = 768. - y as f32 - 0.5;
            assert!(
                (x as f32 - on_line).abs() <= 1.5,
                "({x}, {y}) is off the edge"
            );
        }
        for y in (256..side).step_by(32) {
            assert!(drawn.iter().any(|&(_, at)| at == y), "row {y} is missing");
        }
        // Clamped, the edge would start at the corner and cross the upper half.
        assert_eq!(image.pixel(511, 0), [0; 4]);
        assert!((440..456).all(|x| image.pixel(x, 128) == [0; 4]));
        // Off the picture altogether: nothing, not even along the border.
        let mut image = PaintImage::new(side, side, [0; 4]).unwrap();
        line(&mut image, [600., 0.], [700., 100.], [255; 4]);
        line(&mut image, [-10., -10.], [-10., 600.], [255; 4]);
        line(&mut image, [-20., 0.], [0., -20.], [255; 4]);
        line(&mut image, [f32::NAN, 0.], [5., 5.], [255; 4]);
        assert!(set(&image).is_empty());
    }
}
