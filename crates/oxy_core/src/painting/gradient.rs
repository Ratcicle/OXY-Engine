//! A linear gradient between two pixels (see the convention in `pixel_box.rs`), laid over what
//! is there.
//!
//! # A transparent end leaves what is there
//!
//! The two colours mix with premultiplied alpha, so a colour fading to transparent keeps its own
//! hue all the way and only its strength falls: from a red to any transparent colour, every
//! pixel gets red, laid over what is there as strongly as the mixed alpha says, and at the
//! transparent end nothing at all. The mix is laid with `over`, never through the brush's
//! "a transparent colour erases" ([`super::laid`]): a gradient never takes alpha away, and there
//! is no erasing gradient (one could come later as an option of its own, say `erase: true`,
//! without changing what these arguments mean).
//!
//! Each pixel's place along the gradient is where its centre falls between the centres of the
//! two end pixels: the first colour whole up to the first end, the second whole from the second
//! end on, and in between the mix. In `bands`, the mix goes by steps: `n` flat bands, the first
//! and the last the two colours.
use super::{OTHER_CLIP, PaintImage, PixelMask, over};

/// The most bands a gradient takes.
pub const MAX_BANDS: u32 = 256;

/// A linear gradient from the pixel `from` to the pixel `to`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient {
    /// The pixels at the two ends, which may be off the image (dragged past its edge).
    pub from: [i64; 2],
    pub to: [i64; 2],
    /// The colour at `from` and the one at `to`; either may be transparent.
    pub colors: [[u8; 4]; 2],
    /// The strength of the whole gradient, from 0 to 1, on top of the colours' own alpha.
    pub opacity: f32,
    /// Flat bands instead of a smooth mix, from 2 to [`MAX_BANDS`]; none mixes smoothly.
    pub bands: Option<u32>,
}

impl Gradient {
    /// Why the gradient cannot be laid, if it cannot.
    pub fn validate(&self) -> Result<(), String> {
        if self.from == self.to {
            return Err(
                "O gradiente vai de um pixel a outro; escolha dois pixels diferentes.".into(),
            );
        }
        if !(0.0..=1.0).contains(&self.opacity) {
            return Err("A opacidade vai de 0 a 1; escolha um valor nessa faixa.".into());
        }
        if self
            .bands
            .is_some_and(|bands| !(2..=MAX_BANDS).contains(&bands))
        {
            return Err(format!(
                "O gradiente em faixas tem de 2 a {MAX_BANDS} faixas; escolha um número nessa faixa."
            ));
        }
        Ok(())
    }
    /// Where the pixel `x`, `y` falls along the gradient, from 0 at `from` to 1 at `to`.
    fn place(&self, x: u32, y: u32) -> f64 {
        // Centre to centre: the half pixels cancel.
        let (dx, dy) = (
            (self.to[0] - self.from[0]) as f64,
            (self.to[1] - self.from[1]) as f64,
        );
        let (px, py) = (
            (i64::from(x) - self.from[0]) as f64,
            (i64::from(y) - self.from[1]) as f64,
        );
        let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
        match self.bands {
            Some(bands) => {
                let band = ((t * f64::from(bands)).floor() as u32).min(bands - 1);
                f64::from(band) / f64::from(bands - 1)
            }
            None => t,
        }
    }
    /// The mixed colour at `t` and its strength from 0 to 1, the opacity in it.
    fn color(&self, t: f64) -> ([u8; 4], f32) {
        let [a, b] = self.colors.map(|color| color.map(f64::from));
        let (alpha_a, alpha_b) = (a[3] / 255., b[3] / 255.);
        let alpha = alpha_a + (alpha_b - alpha_a) * t;
        if alpha <= 0. {
            return ([0; 4], 0.);
        }
        let mut color = [0; 4];
        for i in 0..3 {
            let premultiplied = a[i] * alpha_a * (1. - t) + b[i] * alpha_b * t;
            color[i] = (premultiplied / alpha).round().clamp(0., 255.) as u8;
        }
        color[3] = 255;
        (color, (alpha * f64::from(self.opacity)) as f32)
    }
}

impl PaintImage {
    /// Lays `gradient` over every pixel of the image, or of `clip` when there is one. True when
    /// a pixel changed.
    pub fn gradient(
        &mut self,
        gradient: &Gradient,
        clip: Option<&PixelMask>,
    ) -> Result<bool, String> {
        gradient.validate()?;
        if clip.is_some_and(|clip| !clip.fits(self)) {
            return Err(OTHER_CLIP.into());
        }
        let lay = |image: &mut Self, x: u32, y: u32| {
            let (color, strength) = gradient.color(gradient.place(x, y));
            if strength <= 0. {
                return false;
            }
            let under = image.pixel(x, y);
            image.set_pixel(x, y, over(color, strength, under))
        };
        let mut changed = false;
        match clip {
            Some(clip) => {
                for [x, y] in clip.pixels() {
                    changed |= lay(self, x, y);
                }
            }
            None => {
                for y in 0..self.height {
                    for x in 0..self.width {
                        changed |= lay(self, x, y);
                    }
                }
            }
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: [u8; 4] = [40, 120, 200, 255];
    const RED: [u8; 4] = [255, 0, 0, 255];

    fn across(colors: [[u8; 4]; 2]) -> Gradient {
        Gradient {
            from: [0, 0],
            to: [7, 0],
            colors,
            opacity: 1.,
            bands: None,
        }
    }

    #[test]
    fn a_gradient_to_transparent_fades_the_colour_and_leaves_its_last_column_as_it_was() {
        let mut image = PaintImage::new(8, 3, BASE).unwrap();
        // The transparent end's own colour does not matter: black or white, the hue stays red.
        for clear in [[0, 0, 0, 0], [255, 255, 255, 0]] {
            let mut painted = image.clone();
            assert_eq!(painted.gradient(&across([RED, clear]), None), Ok(true));
            for y in 0..3 {
                assert_eq!(painted.pixel(0, y), RED);
                assert_eq!(
                    painted.pixel(7, y),
                    BASE,
                    "the last column is what was there"
                );
                for x in 1..7 {
                    let strength = 1. - x as f32 / 7.;
                    assert_eq!(painted.pixel(x, y), over(RED, strength, BASE), "{x}");
                }
            }
        }
        // Over transparent pixels it never erases: they get the red with the faded alpha, and
        // the last column stays transparent.
        image = PaintImage::new(8, 1, [0; 4]).unwrap();
        image.gradient(&across([RED, [0; 4]]), None).unwrap();
        assert_eq!(image.pixel(0, 0), RED);
        assert_eq!(image.pixel(7, 0), [0; 4]);
        let half = image.pixel(3, 0);
        assert_eq!(&half[..3], &RED[..3]);
        assert_eq!(half[3], ((1. - 3. / 7.) * 255f32).round() as u8);
    }

    #[test]
    fn from_transparent_it_is_the_same_gradient_the_other_way() {
        let mut one = PaintImage::new(8, 2, BASE).unwrap();
        one.gradient(&across([[0; 4], RED]), None).unwrap();
        let mut other = PaintImage::new(8, 2, BASE).unwrap();
        let mut back = across([RED, [0; 4]]);
        back.from = [7, 0];
        back.to = [0, 0];
        other.gradient(&back, None).unwrap();
        assert_eq!(one, other);
        assert_eq!(one.pixel(0, 0), BASE);
        assert_eq!(one.pixel(7, 1), RED);
        // Both ends transparent: nothing to lay.
        let mut none = PaintImage::new(8, 2, BASE).unwrap();
        assert_eq!(
            none.gradient(&across([[0; 4], [9, 9, 9, 0]]), None),
            Ok(false)
        );
    }

    #[test]
    fn two_colours_mix_with_premultiplied_alpha_and_bands_go_by_steps() {
        let blue = [0, 0, 255, 255];
        let mut image = PaintImage::new(5, 1, [0; 4]).unwrap();
        let mut gradient = across([RED, blue]);
        gradient.to = [4, 0];
        image.gradient(&gradient, None).unwrap();
        assert_eq!(image.pixel(0, 0), RED);
        assert_eq!(image.pixel(2, 0), [128, 0, 128, 255]);
        assert_eq!(image.pixel(4, 0), blue);
        // A half-transparent blue does not darken the red with the blue's hidden colour.
        let mut faint = PaintImage::new(5, 1, [0; 4]).unwrap();
        gradient.colors = [RED, [0, 0, 255, 0]];
        faint.gradient(&gradient, None).unwrap();
        assert_eq!(&faint.pixel(2, 0)[..3], &RED[..3]);
        // Three bands over five pixels: red, the middle mix, blue.
        let mut banded = PaintImage::new(6, 1, [0; 4]).unwrap();
        let bands = Gradient {
            from: [0, 0],
            to: [5, 0],
            colors: [RED, blue],
            opacity: 1.,
            bands: Some(3),
        };
        banded.gradient(&bands, None).unwrap();
        let row: Vec<_> = (0..6).map(|x| banded.pixel(x, 0)).collect();
        let middle = [128, 0, 128, 255];
        assert_eq!(row, [RED, RED, middle, middle, blue, blue]);
    }

    #[test]
    fn a_gradient_runs_centre_to_centre_past_its_ends_and_across_its_direction() {
        // Diagonal from 1, 1 to 3, 3 on a 5 × 5 image: flat beyond the ends, the same colour
        // along each line across the gradient.
        let mut image = PaintImage::new(5, 5, [0, 0, 0, 255]).unwrap();
        let gradient = Gradient {
            from: [1, 1],
            to: [3, 3],
            colors: [[0, 0, 0, 255], [200, 200, 200, 255]],
            opacity: 1.,
            bands: None,
        };
        image.gradient(&gradient, None).unwrap();
        assert_eq!(image.pixel(0, 0), [0, 0, 0, 255]);
        assert_eq!(image.pixel(4, 4), [200, 200, 200, 255]);
        assert_eq!(image.pixel(3, 3), [200, 200, 200, 255]);
        assert_eq!(image.pixel(2, 2), [100, 100, 100, 255]);
        assert_eq!(image.pixel(1, 3), image.pixel(2, 2));
        assert_eq!(image.pixel(3, 1), image.pixel(2, 2));
        // Ends off the image are fine.
        let mut wide = PaintImage::new(4, 1, BASE).unwrap();
        let mut off = across([RED, RED]);
        off.from = [-10, 0];
        off.to = [40, 0];
        assert_eq!(wide.gradient(&off, None), Ok(true));
        assert_eq!(wide.pixel(3, 0), RED);
    }

    #[test]
    fn a_gradient_keeps_to_its_clip_takes_the_opacity_and_refuses_what_it_cannot_lay() {
        let mut image = PaintImage::new(8, 2, BASE).unwrap();
        let mut clip = PixelMask::new([8, 2]).unwrap();
        clip.insert(0, 0);
        clip.insert(3, 1);
        let mut gradient = across([RED, [0; 4]]);
        gradient.opacity = 0.5;
        assert_eq!(image.gradient(&gradient, Some(&clip)), Ok(true));
        assert_eq!(image.pixel(0, 0), over(RED, 0.5, BASE));
        assert_eq!(image.pixel(3, 1), over(RED, (1. - 3. / 7.) * 0.5, BASE));
        assert_eq!(image.pixel(0, 1), BASE);
        assert_eq!(image.pixel(3, 0), BASE);
        let same = Gradient {
            to: [0, 0],
            ..gradient
        };
        assert_eq!(
            image.gradient(&same, None).unwrap_err(),
            "O gradiente vai de um pixel a outro; escolha dois pixels diferentes."
        );
        let one_band = Gradient {
            bands: Some(1),
            ..gradient
        };
        assert!(
            image
                .gradient(&one_band, None)
                .unwrap_err()
                .contains("de 2 a 256 faixas")
        );
        let strong = Gradient {
            opacity: 2.,
            ..gradient
        };
        assert!(image.gradient(&strong, None).is_err());
        let other = PixelMask::new([4, 4]).unwrap();
        assert_eq!(
            image.gradient(&gradient, Some(&other)).unwrap_err(),
            OTHER_CLIP
        );
    }
}
