//! Real RGBA texture editing. The UV origin is the top-left of the PNG.
use image::{ImageEncoder, ImageFormat};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, io::Cursor, path::Path};

/// What one stroke already painted. However many stamps of the brush touch a pixel, the stroke
/// colours it once, so a translucent colour keeps its strength from one end to the other.
#[derive(Clone, Debug)]
pub struct StrokeMask {
    width: u32,
    height: u32,
    words: Vec<u64>,
}
impl StrokeMask {
    pub fn new(image: &PaintImage) -> Self {
        let pixels = u64::from(image.width) * u64::from(image.height);
        Self {
            width: image.width,
            height: image.height,
            words: vec![0; pixels.div_ceil(64) as usize],
        }
    }
    /// A mask only serves the image size it was made for.
    pub fn fits(&self, image: &PaintImage) -> bool {
        self.width == image.width && self.height == image.height
    }
    /// True the first time the stroke reaches this pixel.
    fn first_touch(&mut self, x: u32, y: u32) -> bool {
        let pixel = u64::from(y) * u64::from(self.width) + u64::from(x);
        let word = &mut self.words[(pixel / 64) as usize];
        let bit = 1u64 << (pixel % 64);
        let first = *word & bit == 0;
        *word |= bit;
        first
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaintImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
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
        let rgba = reader
            .decode()
            .map_err(|e| format!("PNG inválido: {e}"))?
            .to_rgba8();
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
        self.stamp(center, radius, color, None)
    }
    fn stamp(
        &mut self,
        center: [f32; 2],
        radius: f32,
        color: [u8; 4],
        mut mask: Option<&mut StrokeMask>,
    ) -> bool {
        if !center.iter().all(|v| v.is_finite()) || !radius.is_finite() {
            return false;
        }
        let radius = radius.clamp(0.5, 2048.);
        let min_x = (center[0] - radius).floor().max(0.) as u32;
        let max_x = (center[0] + radius).ceil().max(0.).min(self.width as f32) as u32;
        let min_y = (center[1] - radius).floor().max(0.) as u32;
        let max_y = (center[1] + radius).ceil().max(0.).min(self.height as f32) as u32;
        let mut changed = false;
        for y in min_y..max_y {
            for x in min_x..max_x {
                let dx = x as f32 + 0.5 - center[0];
                let dy = y as f32 + 0.5 - center[1];
                if dx * dx + dy * dy <= radius * radius
                    && mask.as_mut().is_none_or(|mask| mask.first_touch(x, y))
                {
                    let painted = if color[3] == 0 {
                        [0; 4]
                    } else {
                        over(color, self.pixel(x, y))
                    };
                    changed |= self.set_pixel(x, y, painted);
                }
            }
        }
        changed
    }
    /// One whole stroke from `from` to `to`.
    pub fn stroke(&mut self, from: [f32; 2], to: [f32; 2], radius: f32, color: [u8; 4]) -> bool {
        let mut mask = StrokeMask::new(self);
        self.stroke_part(&mut mask, from, to, radius, color)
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
        if !from.iter().chain(&to).all(|v| v.is_finite()) || !radius.is_finite() {
            return false;
        }
        let dx = to[0] - from[0];
        let dy = to[1] - from[1];
        let steps = ((dx * dx + dy * dy).sqrt() / (radius.max(0.5) * 0.3))
            .ceil()
            .clamp(1., 32768.) as usize;
        let mut changed = false;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            changed |= self.stamp(
                [from[0] + dx * t, from[1] + dy * t],
                radius,
                color,
                Some(&mut *mask),
            );
        }
        changed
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
        if x >= self.width || y >= self.height {
            return false;
        }
        let original = self.pixel(x, y);
        if original == color {
            return false;
        }
        let mut queue = VecDeque::from([(x, y)]);
        self.set_pixel(x, y, color);
        while let Some((x, y)) = queue.pop_front() {
            for (nx, ny) in [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ] {
                if nx < self.width && ny < self.height && self.pixel(nx, ny) == original {
                    self.set_pixel(nx, ny, color);
                    queue.push_back((nx, ny));
                }
            }
        }
        true
    }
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
fn over(source: [u8; 4], destination: [u8; 4]) -> [u8; 4] {
    let sa = f32::from(source[3]) / 255.;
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
}
