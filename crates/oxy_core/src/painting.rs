//! Real RGBA texture editing. The UV origin is the top-left of the PNG.
use image::{ImageEncoder, ImageFormat};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, io::Cursor, path::Path};

pub mod gradient;
pub mod mask;
pub mod palette;
pub mod piece;
pub mod pixel_box;
pub mod preview;
pub mod resize;
pub mod shapes;
pub mod uv_move;
pub mod uv_sheet;
pub use gradient::Gradient;
pub use mask::PixelMask;
pub use piece::{Flip, PasteMode, PixelPiece};
pub use pixel_box::PixelBox;
pub use preview::GesturePreview;
pub use shapes::{Shape, ShapeKind};

/// Why a PNG could not be read, as the person reads it: the decoder tells it in English.
pub(crate) fn png_error(error: &image::ImageError) -> String {
    use image::ImageError;
    let why = match error {
        ImageError::Limits(_) => {
            "a imagem é grande demais (no máximo 16384 pixels de lado)".to_owned()
        }
        ImageError::Unsupported(_) => "a OXY não lê este tipo de PNG".to_owned(),
        // A file cut short ends before the image does.
        ImageError::IoError(error) if error.kind() != std::io::ErrorKind::UnexpectedEof => {
            format!("não foi possível ler o arquivo: {error}")
        }
        _ => "o arquivo não é um PNG ou está danificado".to_owned(),
    };
    format!("PNG inválido: {why}")
}

/// Why painting refuses a clip made for an image of another size.
const OTHER_CLIP: &str = "A área de pintura foi calculada para uma imagem de outro tamanho. \
    Escolha as faces de novo nesta imagem.";
/// Why painting refuses a stroke that began on an image of another size.
const OTHER_STROKE: &str = "O traço começou numa imagem de outro tamanho. Solte o botão e comece \
    um traço novo.";

/// Pixels along the side of the squares a stroke keeps its coats in.
const TILE: u32 = 32;

/// The coats one square of the image got from a stroke, and each pixel as the stroke found it.
#[derive(Clone, Debug)]
struct Tile {
    coats: [u8; (TILE * TILE) as usize],
    before: [[u8; 4]; (TILE * TILE) as usize],
}

/// What one stroke already painted. However many stamps of the brush touch a pixel, the stroke
/// colours it once, so a translucent colour keeps its strength from one end to the other. Under
/// a soft brush the coat is the strongest the pixel got, laid over the pixel as the stroke found
/// it: never one coat over another.
#[derive(Clone, Debug)]
pub struct StrokeMask {
    width: u32,
    height: u32,
    /// Row after row of squares, each made when the stroke first paints in it.
    tiles: Vec<Option<Box<Tile>>>,
}
impl StrokeMask {
    pub fn new(image: &PaintImage) -> Self {
        let tiles = image.width.div_ceil(TILE) as usize * image.height.div_ceil(TILE) as usize;
        Self {
            width: image.width,
            height: image.height,
            tiles: vec![None; tiles],
        }
    }
    /// A mask only serves the image size it was made for.
    pub fn fits(&self, image: &PaintImage) -> bool {
        self.width == image.width && self.height == image.height
    }
    /// The pixel as the stroke found it, when `coat` is stronger than what the stroke already
    /// laid there; none when the pixel keeps the coat it has. `now` is the pixel on the image.
    fn stronger(&mut self, x: u32, y: u32, coat: u8, now: [u8; 4]) -> Option<[u8; 4]> {
        let across = self.width.div_ceil(TILE);
        let tile = self.tiles[(y / TILE * across + x / TILE) as usize].get_or_insert_with(|| {
            Box::new(Tile {
                coats: [0; (TILE * TILE) as usize],
                before: [[0; 4]; (TILE * TILE) as usize],
            })
        });
        let pixel = (y % TILE * TILE + x % TILE) as usize;
        if coat <= tile.coats[pixel] {
            return None;
        }
        if tile.coats[pixel] == 0 {
            tile.before[pixel] = now;
        }
        tile.coats[pixel] = coat;
        Some(tile.before[pixel])
    }
    /// The pixel as the stroke found it, when the stroke already painted it.
    fn before(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let across = self.width.div_ceil(TILE);
        let tile = self.tiles[(y / TILE * across + x / TILE) as usize].as_ref()?;
        let pixel = (y % TILE * TILE + x % TILE) as usize;
        (tile.coats[pixel] > 0).then_some(tile.before[pixel])
    }
}

/// Where a cloning stroke (the Carimbo) takes its colours: each pixel it paints gets the colour
/// of the pixel `offset` away from it, whole pixels, as the source was when the stroke began.
/// On the painted image itself that is read through the stroke's [`StrokeMask`]: the pixel as
/// the stroke found it where the stroke already painted, the image elsewhere. So a stroke that
/// runs over its own source copies the image of before the stroke and never smears what it just
/// laid, with no copy of the image.
#[derive(Clone, Copy, Debug)]
pub struct StrokeSource<'a> {
    /// From each painted pixel to the pixel whose colour it takes.
    pub offset: [i64; 2],
    /// Another image to read, as it is; none reads the painted image.
    pub image: Option<&'a PaintImage>,
}

/// What a stroke lays.
#[derive(Clone, Copy, Debug)]
enum Ink<'a> {
    /// One colour; the fully transparent one erases.
    Color([u8; 4]),
    /// The colours of a source, each laid over what is there: a transparent pixel of the source
    /// leaves the pixel as it is, and a clone never erases.
    Clone(StrokeSource<'a>),
}

/// The outline of the brush.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrushShape {
    #[default]
    Round,
    /// A square with its sides along the image's, as wide as the round brush.
    Square,
}

/// How the brush and the eraser lay their coat. [`Brush::new`] is the brush of before these
/// options: round, whole to its edge, at the colour's own strength.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brush {
    /// Half the brush's width in pixels, brought into 0.5 to 2048.
    pub radius: f32,
    pub shape: BrushShape,
    /// The strength of the one coat a stroke lays, from 0 to 1, on top of the colour's own alpha.
    pub opacity: f32,
    /// How much of the brush fades, from 0 to 1: 0 keeps the coat whole to the edge, 1 fades it
    /// from the centre, and in between the middle stays whole and the rest fades to the edge.
    pub softness: f32,
}
impl Brush {
    pub fn new(radius: f32) -> Self {
        Self {
            radius,
            shape: BrushShape::Round,
            opacity: 1.,
            softness: 0.,
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if !self.radius.is_finite() {
            return Err(
                "O tamanho do pincel não é um número; escolha um raio de 0,5 a 2048 pixels.".into(),
            );
        }
        if !(0.0..=1.0).contains(&self.opacity) {
            return Err("A opacidade do pincel vai de 0 a 1; escolha um valor nessa faixa.".into());
        }
        if !(0.0..=1.0).contains(&self.softness) {
            return Err("A suavidade do pincel vai de 0 a 1; escolha um valor nessa faixa.".into());
        }
        Ok(())
    }
}

/// One part of a stroke: what lays it and the line it runs along, which a soft coat fades from.
struct Part<'a> {
    brush: &'a Brush,
    radius: f32,
    ink: Ink<'a>,
    from: [f32; 2],
    to: [f32; 2],
    clip: Option<&'a PixelMask>,
}
impl Part<'_> {
    /// The strength, in 255, of the coat the part lays on the pixel whose centre is `point`.
    fn coat(&self, point: [f32; 2]) -> u8 {
        let fade = if self.brush.softness > 0. {
            // From the line and not from each stamp: the fade has no beads along the stroke,
            // and a stroke drawn in parts along a line fades as one drawn at once.
            let away = distance(self.brush.shape, point, self.from, self.to);
            ((1. - away / self.radius) / self.brush.softness).clamp(0., 1.)
        } else {
            1.
        };
        (self.brush.opacity * fade * 255.).round() as u8
    }
}

/// How far `point` is from the line from `a` to `b` as the brush measures its reach: straight
/// for the round one, the larger of the two axes for the square one.
fn distance(shape: BrushShape, point: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (px, py) = (point[0] - a[0], point[1] - a[1]);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let at = |t: f32| {
        let (x, y) = (px - dx * t, py - dy * t);
        match shape {
            BrushShape::Round => (x * x + y * y).sqrt(),
            BrushShape::Square => x.abs().max(y.abs()),
        }
    };
    match shape {
        BrushShape::Round => {
            let length = dx * dx + dy * dy;
            at(if length > 0. {
                ((px * dx + py * dy) / length).clamp(0., 1.)
            } else {
                0.
            })
        }
        BrushShape::Square => {
            // The larger of two axes along the line is least at an end, where one of them is
            // zero or where the two are equal.
            let mut least = at(0.).min(at(1.));
            for (top, bottom) in [(px, dx), (py, dy), (px - py, dx - dy), (px + py, dx + dy)] {
                let t = top / bottom;
                if bottom != 0. && t > 0. && t < 1. {
                    least = least.min(at(t));
                }
            }
            least
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaintImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// How many times a stroke part from `from` to `to` stamps a brush of `radius`: one stamp every
/// 0.3 radius along it, both ends included. Each stamp walks the box around the brush.
pub fn stroke_stamps(from: [f32; 2], to: [f32; 2], radius: f32) -> usize {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    ((dx * dx + dy * dy).sqrt() / (radius.max(0.5) * 0.3))
        .ceil()
        .clamp(1., 32768.) as usize
        + 1
}

/// How many pixels one stamp of a brush of `radius` walks on an image of `size`: the box around
/// it, at most the image.
pub fn stamp_pixels(radius: f32, size: [u32; 2]) -> u64 {
    let side = (2. * radius.max(0.)).ceil() as u64 + 2;
    side.min(u64::from(size[0])) * side.min(u64::from(size[1]))
}

impl PaintImage {
    pub fn new(width: u32, height: u32, color: [u8; 4]) -> Result<Self, String> {
        if width == 0
            || height == 0
            || width > 16384
            || height > 16384
            || u64::from(width) * u64::from(height) > 67_108_864
        {
            return Err("Textura deve ter dimensões positivas e até 64 milhões de pixels".into());
        }
        let mut pixels = vec![0; (width as usize) * (height as usize) * 4];
        for p in pixels.chunks_exact_mut(4) {
            p.copy_from_slice(&color)
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.width == 0
            || self.height == 0
            || self.width > 16384
            || self.height > 16384
            || u64::from(self.width) * u64::from(self.height) > 67_108_864
            || self.pixels.len() as u64 != u64::from(self.width) * u64::from(self.height) * 4
        {
            Err("Buffer de textura RGBA inválido".into())
        } else {
            Ok(())
        }
    }
    pub fn from_png(bytes: &[u8]) -> Result<Self, String> {
        let mut reader = image::ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16384);
        limits.max_image_height = Some(16384);
        limits.max_alloc = Some(300_000_000);
        reader.limits(limits);
        let rgba = reader.decode().map_err(|e| png_error(&e))?.to_rgba8();
        let result = Self {
            width: rgba.width(),
            height: rgba.height(),
            pixels: rgba.into_raw(),
        };
        result.validate()?;
        Ok(result)
    }
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("Não foi possível ler {}: {e}", path.display()))?;
        Self::from_png(&bytes)
    }
    pub fn to_png(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(
                &self.pixels,
                self.width,
                self.height,
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|e| e.to_string())?;
        Ok(bytes)
    }
    pub fn save(&self, path: &Path) -> Result<(), String> {
        Ok(crate::persistence::safe_write(path, &self.to_png()?)?)
    }
    pub fn rgba(&self) -> &[u8] {
        &self.pixels
    }
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0; 4];
        }
        let i = ((y * self.width + x) * 4) as usize;
        self.pixels[i..i + 4].try_into().unwrap_or([0; 4])
    }
    pub fn set_pixel(&mut self, x: u32, y: u32, color: [u8; 4]) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let i = ((y * self.width + x) * 4) as usize;
        if self.pixels[i..i + 4] == color {
            return false;
        }
        self.pixels[i..i + 4].copy_from_slice(&color);
        true
    }
    pub fn sample_uv(&self, uv: [f32; 2]) -> [u8; 4] {
        let [x, y] = self.uv_pixel(uv);
        self.pixel(x, y)
    }
    pub fn uv_pixel(&self, uv: [f32; 2]) -> [u32; 2] {
        [
            ((uv[0].clamp(0., 1.) * self.width as f32).floor() as u32)
                .min(self.width.saturating_sub(1)),
            ((uv[1].clamp(0., 1.) * self.height as f32).floor() as u32)
                .min(self.height.saturating_sub(1)),
        ]
    }
    pub fn paint_uv(&mut self, uv: [f32; 2], radius: f32, color: [u8; 4]) -> bool {
        self.brush(
            [uv[0] * self.width as f32, uv[1] * self.height as f32],
            radius,
            color,
        )
    }
    /// One stamp of the brush. A fully transparent colour erases.
    pub fn brush(&mut self, center: [f32; 2], radius: f32, color: [u8; 4]) -> bool {
        self.brush_with(center, &Brush::new(radius), color, None)
            .unwrap_or(false)
    }
    /// One stamp of `brush`, only on the pixels of `clip` when there is one. A fully transparent
    /// colour erases, as strongly as the brush would paint.
    pub fn brush_with(
        &mut self,
        center: [f32; 2],
        brush: &Brush,
        color: [u8; 4],
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        let part = self.part(center, center, brush, Ink::Color(color), clip)?;
        Ok(self.stamp(center, &part, None))
    }
    /// What lays a part of a stroke from `from` to `to`, or why it cannot be laid.
    fn part<'a>(
        &self,
        from: [f32; 2],
        to: [f32; 2],
        brush: &'a Brush,
        ink: Ink<'a>,
        clip: Option<&'a PixelMask>,
    ) -> Result<Part<'a>, String> {
        brush.validate()?;
        if !from.iter().chain(&to).all(|v| v.is_finite()) {
            return Err(
                "O ponto a pintar não é uma posição da imagem; aponte para dentro dela.".into(),
            );
        }
        if clip.is_some_and(|clip| !clip.fits(self)) {
            return Err(OTHER_CLIP.into());
        }
        Ok(Part {
            brush,
            radius: brush.radius.clamp(0.5, 2048.),
            ink,
            from,
            to,
            clip,
        })
    }
    /// One stamp of the brush of `part`. The stroke's `coats`, when it is part of one, keep
    /// each pixel at one coat.
    fn stamp(
        &mut self,
        center: [f32; 2],
        part: &Part<'_>,
        mut coats: Option<&mut StrokeMask>,
    ) -> bool {
        // Two ends far enough apart give steps that are not numbers.
        if !center.iter().all(|v| v.is_finite()) {
            return false;
        }
        let radius = part.radius;
        let square = part.brush.shape == BrushShape::Square;
        let min_x = (center[0] - radius).floor().max(0.) as u32;
        let max_x = (center[0] + radius).ceil().max(0.).min(self.width as f32) as u32;
        let min_y = (center[1] - radius).floor().max(0.) as u32;
        let max_y = (center[1] + radius).ceil().max(0.).min(self.height as f32) as u32;
        let mut changed = false;
        for y in min_y..max_y {
            for x in min_x..max_x {
                let point = [x as f32 + 0.5, y as f32 + 0.5];
                let dx = point[0] - center[0];
                let dy = point[1] - center[1];
                let inside = if square {
                    dx.abs() <= radius && dy.abs() <= radius
                } else {
                    dx * dx + dy * dy <= radius * radius
                };
                if !inside || part.clip.is_some_and(|clip| !clip.contains(x, y)) {
                    continue;
                }
                let coat = part.coat(point);
                if coat == 0 {
                    continue;
                }
                let color = match part.ink {
                    Ink::Color(color) => color,
                    Ink::Clone(source) => {
                        match self.source_pixel(&source, coats.as_deref(), x, y) {
                            // Nothing to copy: the source is off its image, or transparent there.
                            Some(color) if color[3] > 0 => color,
                            _ => continue,
                        }
                    }
                };
                let now = self.pixel(x, y);
                let under = match coats.as_mut() {
                    Some(coats) => match coats.stronger(x, y, coat, now) {
                        Some(before) => before,
                        None => continue,
                    },
                    None => now,
                };
                let pixel = match part.ink {
                    Ink::Color(color) => laid(color, coat, under),
                    Ink::Clone(_) => over(
                        color,
                        f32::from(color[3]) / 255. * f32::from(coat) / 255.,
                        under,
                    ),
                };
                changed |= self.set_pixel(x, y, pixel);
            }
        }
        changed
    }
    /// The colour a cloning stroke takes for the pixel `x`, `y`; none when its source pixel is
    /// off the source image.
    fn source_pixel(
        &self,
        source: &StrokeSource<'_>,
        coats: Option<&StrokeMask>,
        x: u32,
        y: u32,
    ) -> Option<[u8; 4]> {
        let image = source.image.unwrap_or(self);
        let at = |v: u32, by: i64, side: u32| {
            u32::try_from(i64::from(v) + by).ok().filter(|v| *v < side)
        };
        let sx = at(x, source.offset[0], image.width)?;
        let sy = at(y, source.offset[1], image.height)?;
        if source.image.is_none()
            && let Some(before) = coats.and_then(|coats| coats.before(sx, sy))
        {
            return Some(before);
        }
        Some(image.pixel(sx, sy))
    }
    /// One whole stroke from `from` to `to`.
    pub fn stroke(&mut self, from: [f32; 2], to: [f32; 2], radius: f32, color: [u8; 4]) -> bool {
        self.stroke_with(from, to, &Brush::new(radius), color, None)
            .unwrap_or(false)
    }
    /// One whole stroke of `brush` from `from` to `to`, one coat however the brush overlaps
    /// itself, only on the pixels of `clip` when there is one.
    pub fn stroke_with(
        &mut self,
        from: [f32; 2],
        to: [f32; 2],
        brush: &Brush,
        color: [u8; 4],
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        let mut coats = StrokeMask::new(self);
        self.stroke_part_with(&mut coats, from, to, brush, color, clip)
    }
    /// A straight line of `brush` from the pixel `from` to the pixel `to`, centre to centre, as
    /// Shift+click draws it from the last painted pixel: the stroke a drag between the two lays.
    pub fn line(
        &mut self,
        from: [u32; 2],
        to: [u32; 2],
        brush: &Brush,
        color: [u8; 4],
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        if [from, to]
            .iter()
            .any(|[x, y]| *x >= self.width || *y >= self.height)
        {
            return Err("A linha começa e termina em pixels da imagem; clique dentro dela.".into());
        }
        let center = |[x, y]: [u32; 2]| [x as f32 + 0.5, y as f32 + 0.5];
        self.stroke_with(center(from), center(to), brush, color, clip)
    }
    /// One part of a stroke drawn over many frames; `mask` lasts the whole stroke.
    pub fn stroke_part(
        &mut self,
        mask: &mut StrokeMask,
        from: [f32; 2],
        to: [f32; 2],
        radius: f32,
        color: [u8; 4],
    ) -> bool {
        self.stroke_part_with(mask, from, to, &Brush::new(radius), color, None)
            .unwrap_or(false)
    }
    /// One part of a stroke of `brush` drawn over many frames ([`stroke_stamps`] stamps of it);
    /// `coats` lasts the whole stroke
    /// and keeps it at one coat, the strongest each pixel got.
    pub fn stroke_part_with(
        &mut self,
        coats: &mut StrokeMask,
        from: [f32; 2],
        to: [f32; 2],
        brush: &Brush,
        color: [u8; 4],
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        self.lay_stroke_part(coats, from, to, brush, Ink::Color(color), clip)
    }
    /// One whole cloning stroke of `brush` from `from` to `to`: the colours of `source` (see
    /// [`StrokeSource`]) in one coat, only on the pixels of `clip` when there is one.
    pub fn stroke_from(
        &mut self,
        from: [f32; 2],
        to: [f32; 2],
        brush: &Brush,
        source: StrokeSource<'_>,
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        let mut coats = StrokeMask::new(self);
        self.stroke_part_from(&mut coats, from, to, brush, source, clip)
    }
    /// One part of a cloning stroke drawn over many frames; `coats` lasts the whole stroke and
    /// is what keeps its source as it was when the stroke began.
    pub fn stroke_part_from(
        &mut self,
        coats: &mut StrokeMask,
        from: [f32; 2],
        to: [f32; 2],
        brush: &Brush,
        source: StrokeSource<'_>,
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        self.lay_stroke_part(coats, from, to, brush, Ink::Clone(source), clip)
    }
    fn lay_stroke_part(
        &mut self,
        coats: &mut StrokeMask,
        from: [f32; 2],
        to: [f32; 2],
        brush: &Brush,
        ink: Ink<'_>,
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        let part = self.part(from, to, brush, ink, clip)?;
        if !coats.fits(self) {
            return Err(OTHER_STROKE.into());
        }
        let dx = to[0] - from[0];
        let dy = to[1] - from[1];
        let steps = stroke_stamps(from, to, brush.radius) - 1;
        let mut changed = false;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            changed |= self.stamp(
                [from[0] + dx * t, from[1] + dy * t],
                &part,
                Some(&mut *coats),
            );
        }
        Ok(changed)
    }
    /// Copies `source` whole with its corner at `at`, every pixel times `tint`, and repeats its
    /// border one pixel out where there is room: a face that samples the very edge of the
    /// image it had reads the same colour here, not the neighbour's.
    pub fn place(
        &mut self,
        source: &PaintImage,
        at: [u32; 2],
        tint: [f32; 4],
    ) -> Result<(), String> {
        let fits =
            |from: u32, side: u32, room: u32| from.checked_add(side).is_some_and(|end| end <= room);
        if !fits(at[0], source.width, self.width) || !fits(at[1], source.height, self.height) {
            return Err("A imagem não cabe onde seria copiada.".into());
        }
        let plain = tint == [1.; 4];
        for y in -1..=i64::from(source.height) {
            for x in -1..=i64::from(source.width) {
                let (to_x, to_y) = (i64::from(at[0]) + x, i64::from(at[1]) + y);
                if to_x < 0 || to_y < 0 {
                    continue;
                }
                let pixel = source.pixel(
                    x.clamp(0, i64::from(source.width) - 1) as u32,
                    y.clamp(0, i64::from(source.height) - 1) as u32,
                );
                let pixel = if plain { pixel } else { tinted(pixel, tint) };
                // Past the far edges of the image this writes nothing.
                self.set_pixel(to_x as u32, to_y as u32, pixel);
            }
        }
        Ok(())
    }
    pub fn fill(&mut self, color: [u8; 4]) -> bool {
        let mut changed = false;
        for pixel in self.pixels.chunks_exact_mut(4) {
            if pixel != color {
                pixel.copy_from_slice(&color);
                changed = true
            }
        }
        changed
    }
    pub fn flood_fill(&mut self, x: u32, y: u32, color: [u8; 4]) -> bool {
        self.fill_connected([x, y], color, 0, None).unwrap_or(false)
    }
    /// Gives `color` to the pixels joined to the clicked one, side by side, whose colour is the
    /// clicked pixel's, each channel within `tolerance` of it (0: the very same colour). With
    /// `clip` the fill stays on its pixels, and a click outside them fills nothing. A fill puts
    /// the colour in place of what was there; the transparent one erases.
    pub fn fill_connected(
        &mut self,
        at: [u32; 2],
        color: [u8; 4],
        tolerance: u8,
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        let clicked = self.clicked(at, clip)?;
        let open = |x: u32, y: u32| clip.is_none_or(|clip| clip.contains(x, y));
        if !open(at[0], at[1]) || (tolerance == 0 && clicked == color) {
            return Ok(false);
        }
        // The fill changes the pixels it compares, so it remembers where it has been.
        let mut seen = PixelMask::of(self);
        seen.insert(at[0], at[1]);
        let mut queue = VecDeque::from([at]);
        let mut changed = self.set_pixel(at[0], at[1], color);
        while let Some([x, y]) = queue.pop_front() {
            for (nx, ny) in [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ] {
                if nx < self.width
                    && ny < self.height
                    && !seen.contains(nx, ny)
                    && open(nx, ny)
                    && alike(self.pixel(nx, ny), clicked, tolerance)
                {
                    seen.insert(nx, ny);
                    changed |= self.set_pixel(nx, ny, color);
                    queue.push_back([nx, ny]);
                }
            }
        }
        Ok(changed)
    }
    /// Gives `color` to every pixel of the image whose colour is the clicked pixel's, each
    /// channel within `tolerance` of it, joined to it or not; with `clip`, only on its pixels.
    pub fn fill_color(
        &mut self,
        at: [u32; 2],
        color: [u8; 4],
        tolerance: u8,
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        let clicked = self.clicked(at, clip)?;
        let width = self.width as usize;
        let mut changed = false;
        for (index, pixel) in self.pixels.chunks_exact_mut(4).enumerate() {
            let (x, y) = ((index % width) as u32, (index / width) as u32);
            if alike([pixel[0], pixel[1], pixel[2], pixel[3]], clicked, tolerance)
                && clip.is_none_or(|clip| clip.contains(x, y))
                && pixel != color
            {
                pixel.copy_from_slice(&color);
                changed = true;
            }
        }
        Ok(changed)
    }
    /// Gives `color` to every pixel of `mask`: the faces it was made from, or the whole piece.
    pub fn fill_mask(&mut self, mask: &PixelMask, color: [u8; 4]) -> Result<bool, String> {
        if !mask.fits(self) {
            return Err(OTHER_CLIP.into());
        }
        let mut changed = false;
        for [x, y] in mask.pixels() {
            changed |= self.set_pixel(x, y, color);
        }
        Ok(changed)
    }
    /// The colour of the pixel a fill was clicked on, or why the fill cannot start there.
    fn clicked(&self, at: [u32; 2], clip: Option<&PixelMask>) -> Result<[u8; 4], String> {
        if at[0] >= self.width || at[1] >= self.height {
            return Err("O ponto clicado fica fora da imagem; clique dentro dela.".into());
        }
        if clip.is_some_and(|clip| !clip.fits(self)) {
            return Err(OTHER_CLIP.into());
        }
        Ok(self.pixel(at[0], at[1]))
    }
}
/// Whether every channel of `pixel` is within `tolerance` of the same channel of `other`.
fn alike(pixel: [u8; 4], other: [u8; 4], tolerance: u8) -> bool {
    pixel
        .iter()
        .zip(other)
        .all(|(a, b)| a.abs_diff(b) <= tolerance)
}
/// `color` laid over `under` in one coat of strength `coat` in 255. A fully transparent colour
/// erases instead: it takes that much of what is there.
fn laid(color: [u8; 4], coat: u8, under: [u8; 4]) -> [u8; 4] {
    let strength = f32::from(coat) / 255.;
    if color[3] == 0 {
        let alpha = (f32::from(under[3]) * (1. - strength)).round() as u8;
        return if alpha == 0 {
            [0; 4]
        } else {
            [under[0], under[1], under[2], alpha]
        };
    }
    over(color, f32::from(color[3]) / 255. * strength, under)
}
/// A pixel times a colour from 0 to 1, as the renderer multiplies a texture by the colour of
/// its material: painted in, the piece looks the same under a white material.
pub fn tinted(pixel: [u8; 4], tint: [f32; 4]) -> [u8; 4] {
    let mut out = [0; 4];
    for i in 0..4 {
        out[i] = (f32::from(pixel[i]) * tint[i]).round().clamp(0., 255.) as u8;
    }
    out
}
/// `source` over `destination`, with `sa` from 0 to 1 as the alpha of the source.
fn over(source: [u8; 4], sa: f32, destination: [u8; 4]) -> [u8; 4] {
    let da = f32::from(destination[3]) / 255.;
    let alpha = sa + da * (1. - sa);
    if alpha <= 0. {
        return [0; 4];
    }
    let mut out = [0; 4];
    for i in 0..3 {
        out[i] = ((f32::from(source[i]) * sa + f32::from(destination[i]) * da * (1. - sa)) / alpha)
            .round()
            .clamp(0., 255.) as u8
    }
    out[3] = (alpha * 255.).round() as u8;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_png_roundtrip() {
        let mut p = PaintImage::new(256, 256, [0; 4]).unwrap();
        p.brush([128., 128.], 8., [240, 20, 50, 255]);
        let decoded = PaintImage::from_png(&p.to_png().unwrap()).unwrap();
        assert_eq!(p, decoded);
        assert_eq!(decoded.pixel(128, 128), [240, 20, 50, 255]);
        assert_eq!(decoded.pixel(0, 0), [0; 4]);
    }
    #[test]
    fn a_transparent_colour_erases_with_the_brush_and_the_fill() {
        let mut brushed = PaintImage::new(16, 16, [200, 10, 10, 255]).unwrap();
        assert!(brushed.brush([8.5, 8.5], 2., [0; 4]));
        assert_eq!(brushed.pixel(8, 8), [0; 4]);
        assert_eq!(brushed.pixel(0, 0), [200, 10, 10, 255]);
        let mut stroked = PaintImage::new(16, 16, [200, 10, 10, 255]).unwrap();
        assert!(stroked.stroke([2.5, 8.5], [13.5, 8.5], 1., [0; 4]));
        assert_eq!(stroked.pixel(8, 8), [0; 4]);
        let mut filled = PaintImage::new(16, 16, [200, 10, 10, 255]).unwrap();
        assert!(filled.flood_fill(8, 8, [0; 4]));
        assert_eq!(filled.pixel(8, 8), [0; 4]);
    }
    #[test]
    fn a_translucent_colour_keeps_its_strength_along_the_stroke() {
        let red = [255, 0, 0, 128];
        let mut stamp = PaintImage::new(64, 64, [255; 4]).unwrap();
        stamp.brush([32.5, 32.5], 7., red);
        let once = stamp.pixel(32, 32);
        assert_eq!(once, [255, 127, 127, 255]);

        let mut whole = PaintImage::new(64, 64, [255; 4]).unwrap();
        whole.stroke([10.5, 32.5], [54.5, 32.5], 7., red);
        assert_eq!(whole.pixel(32, 32), once);

        // Over many frames, as the editor draws it, and back over its own path.
        let mut frames = PaintImage::new(64, 64, [255; 4]).unwrap();
        let mut mask = StrokeMask::new(&frames);
        frames.stroke_part(&mut mask, [10.5, 32.5], [32.5, 32.5], 7., red);
        frames.stroke_part(&mut mask, [32.5, 32.5], [54.5, 32.5], 7., red);
        frames.stroke_part(&mut mask, [54.5, 32.5], [20.5, 32.5], 7., red);
        assert_eq!(frames.pixel(32, 32), once);
        assert!(
            frames
                .pixels
                .chunks_exact(4)
                .all(|p| p == once || p == [255; 4]),
            "no pixel got more than one coat"
        );

        // A new stroke over the old one does darken it.
        let mut second = StrokeMask::new(&frames);
        frames.stroke_part(&mut second, [30.5, 32.5], [34.5, 32.5], 7., red);
        assert_ne!(frames.pixel(32, 32), once);
    }
    #[test]
    fn an_opaque_stroke_paints_what_it_always_did() {
        let mut p = PaintImage::new(64, 64, [0; 4]).unwrap();
        p.stroke([10.5, 10.5], [50.5, 40.5], 3., [12, 34, 56, 255]);
        let mut stamps = PaintImage::new(64, 64, [0; 4]).unwrap();
        let steps = ((40f32 * 40. + 30. * 30.).sqrt() / (3. * 0.3)).ceil() as usize;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            stamps.brush([10.5 + 40. * t, 10.5 + 30. * t], 3., [12, 34, 56, 255]);
        }
        assert_eq!(p, stamps);
    }
    /// A 40 × 9 image whose every column has its own colour.
    fn columns() -> PaintImage {
        let mut image = PaintImage::new(40, 9, [0; 4]).unwrap();
        for y in 0..9 {
            for x in 0..40 {
                image.set_pixel(x, y, [x as u8 * 6, 255 - x as u8 * 6, y as u8 * 20, 255]);
            }
        }
        image
    }
    #[test]
    fn a_cloned_stroke_over_its_own_source_copies_the_image_as_the_stroke_found_it() {
        let start = columns();
        let brush = Brush {
            shape: BrushShape::Square,
            ..Brush::new(1.5)
        };
        // Left to right, each pixel taking the one four columns to its left: the stroke runs
        // over its source four columns after painting it.
        let source = StrokeSource {
            offset: [-4, 0],
            image: None,
        };
        let mut image = start.clone();
        let mut coats = StrokeMask::new(&image);
        image
            .stroke_part_from(&mut coats, [6.5, 4.5], [20.5, 4.5], &brush, source, None)
            .unwrap();
        // And back over it in another frame of the same stroke.
        image
            .stroke_part_from(&mut coats, [20.5, 4.5], [10.5, 4.5], &brush, source, None)
            .unwrap();
        for y in 0..9 {
            for x in 0..40 {
                let painted = (5..=21).contains(&x) && (3..=5).contains(&y);
                let expected = if painted {
                    start.pixel(x - 4, y)
                } else {
                    start.pixel(x, y)
                };
                assert_eq!(image.pixel(x, y), expected, "{x}, {y}");
            }
        }
        // Read without the stroke's mask (each stamp a stroke of its own), the copy repeats its
        // first four columns along it.
        let mut smeared = start.clone();
        for x in 6..=20 {
            let center = [x as f32 + 0.5, 4.5];
            smeared
                .stroke_from(center, center, &brush, source, None)
                .unwrap();
        }
        assert_eq!(smeared.pixel(13, 4), start.pixel(1, 4));
        assert_eq!(smeared.pixel(9, 4), start.pixel(1, 4));
        assert_ne!(image.pixel(13, 4), smeared.pixel(13, 4));
    }
    #[test]
    fn a_clone_reads_another_image_lays_by_the_brush_and_skips_what_it_cannot_copy() {
        let other = columns();
        let base = [10, 10, 10, 255];
        let mut image = PaintImage::new(40, 9, base).unwrap();
        let source = StrokeSource {
            offset: [30, 0],
            image: Some(&other),
        };
        let brush = Brush {
            shape: BrushShape::Square,
            opacity: 0.5,
            ..Brush::new(0.5)
        };
        image
            .stroke_from([2.5, 1.5], [12.5, 1.5], &brush, source, None)
            .unwrap();
        // Half a coat of the other image's column x + 30; past its edge (x + 30 ≥ 40) nothing.
        assert_eq!(
            image.pixel(2, 1),
            over(other.pixel(32, 1), 128. / 255., base)
        );
        assert_eq!(
            image.pixel(9, 1),
            over(other.pixel(39, 1), 128. / 255., base)
        );
        assert_eq!(image.pixel(10, 1), base);
        assert_eq!(image.pixel(2, 2), base);
        // A transparent source leaves the pixel as it is: a clone never erases.
        let clear = PaintImage::new(40, 9, [0; 4]).unwrap();
        let mut kept = PaintImage::new(40, 9, base).unwrap();
        let from_clear = StrokeSource {
            offset: [0, 0],
            image: Some(&clear),
        };
        assert_eq!(
            kept.stroke_from([5.5, 5.5], [30.5, 5.5], &Brush::new(3.), from_clear, None),
            Ok(false)
        );
        // The clip holds it, as it holds the brush.
        let mut clip = PixelMask::new([40, 9]).unwrap();
        clip.insert(4, 1);
        let mut held = PaintImage::new(40, 9, base).unwrap();
        held.stroke_from([2.5, 1.5], [12.5, 1.5], &brush, source, Some(&clip))
            .unwrap();
        assert_eq!(held.pixel(4, 1), image.pixel(4, 1));
        assert_eq!(held.pixel(3, 1), base);
    }
    #[test]
    fn flood_fill_is_bounded_by_pixels() {
        let mut p = PaintImage::new(8, 8, [0, 0, 0, 255]).unwrap();
        for y in 0..8 {
            p.set_pixel(4, y, [255; 4]);
        }
        p.flood_fill(0, 0, [255, 0, 0, 255]);
        assert_eq!(p.pixel(3, 7), [255, 0, 0, 255]);
        assert_eq!(p.pixel(5, 7), [0, 0, 0, 255]);
    }
    #[test]
    fn what_is_wrong_with_a_png_is_told_in_portuguese() {
        let damaged = "PNG inválido: o arquivo não é um PNG ou está danificado";
        assert_eq!(PaintImage::from_png(b"texto").unwrap_err(), damaged);
        let whole = PaintImage::new(8, 8, [1, 2, 3, 255]).unwrap();
        let png = whole.to_png().unwrap();
        for end in [20, png.len() / 2] {
            assert_eq!(PaintImage::from_png(&png[..end]).unwrap_err(), damaged);
        }
        // A width past the limit, with the header's checksum right.
        let wide = image::RgbaImage::new(20_000, 1);
        let mut bytes = Cursor::new(Vec::new());
        wide.write_to(&mut bytes, ImageFormat::Png).unwrap();
        let error = PaintImage::from_png(bytes.get_ref()).unwrap_err();
        assert!(error.contains("grande demais"), "{error}");
    }
}
