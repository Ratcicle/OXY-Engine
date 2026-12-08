//! The painting core of the Studio: brush options, face masks, fill modes, lines, texture
//! sizes and the project's palette.
use glam::Vec2;
use oxy_core::{
    command,
    document::{Asset, AssetKind, Entity, Primitive, Project, SceneKind, new_id, validate_project},
    editing,
    geometry::{ComponentId, EditableMesh, atlas, primitives, primitives::Parameters},
    painting::{
        Brush, BrushShape, PaintImage, PixelMask, StrokeMask,
        mask::{face_mask, padded_face_mask, piece_mask},
        palette,
        resize::{self, Anchor},
    },
    persistence, query,
};
use serde_json::json;

/// The brush and the fill as they were before the options, to hold the new ones to the same
/// pixels.
mod old {
    use oxy_core::painting::PaintImage;
    use std::collections::VecDeque;

    pub struct Mask {
        width: u32,
        words: Vec<u64>,
    }
    impl Mask {
        pub fn new(image: &PaintImage) -> Self {
            let pixels = u64::from(image.width) * u64::from(image.height);
            Self {
                width: image.width,
                words: vec![0; pixels.div_ceil(64) as usize],
            }
        }
        fn first_touch(&mut self, x: u32, y: u32) -> bool {
            let pixel = u64::from(y) * u64::from(self.width) + u64::from(x);
            let word = &mut self.words[(pixel / 64) as usize];
            let bit = 1u64 << (pixel % 64);
            let first = *word & bit == 0;
            *word |= bit;
            first
        }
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
            out[i] = ((f32::from(source[i]) * sa + f32::from(destination[i]) * da * (1. - sa))
                / alpha)
                .round()
                .clamp(0., 255.) as u8
        }
        out[3] = (alpha * 255.).round() as u8;
        out
    }
    pub fn stamp(
        image: &mut PaintImage,
        center: [f32; 2],
        radius: f32,
        color: [u8; 4],
        mut mask: Option<&mut Mask>,
    ) -> bool {
        if !center.iter().all(|v| v.is_finite()) || !radius.is_finite() {
            return false;
        }
        let radius = radius.clamp(0.5, 2048.);
        let min_x = (center[0] - radius).floor().max(0.) as u32;
        let max_x = (center[0] + radius).ceil().max(0.).min(image.width as f32) as u32;
        let min_y = (center[1] - radius).floor().max(0.) as u32;
        let max_y = (center[1] + radius).ceil().max(0.).min(image.height as f32) as u32;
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
                        over(color, image.pixel(x, y))
                    };
                    changed |= image.set_pixel(x, y, painted);
                }
            }
        }
        changed
    }
    pub fn stroke_part(
        image: &mut PaintImage,
        mask: &mut Mask,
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
            changed |= stamp(
                image,
                [from[0] + dx * t, from[1] + dy * t],
                radius,
                color,
                Some(&mut *mask),
            );
        }
        changed
    }
    pub fn flood_fill(image: &mut PaintImage, x: u32, y: u32, color: [u8; 4]) -> bool {
        if x >= image.width || y >= image.height {
            return false;
        }
        let original = image.pixel(x, y);
        if original == color {
            return false;
        }
        let mut queue = VecDeque::from([(x, y)]);
        image.set_pixel(x, y, color);
        while let Some((x, y)) = queue.pop_front() {
            for (nx, ny) in [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ] {
                if nx < image.width && ny < image.height && image.pixel(nx, ny) == original {
                    image.set_pixel(nx, ny, color);
                    queue.push_back((nx, ny));
                }
            }
        }
        true
    }
}

const WHITE: [u8; 4] = [255; 4];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const CLEAR: [u8; 4] = [0; 4];

/// Numbers that repeat from run to run.
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    fn below(&mut self, limit: u32) -> u32 {
        self.next() % limit
    }
    fn within(&mut self, limit: f32) -> f32 {
        self.below(10_000) as f32 / 10_000. * limit
    }
}

/// An image whose every pixel differs, some of them translucent or empty.
fn busy(width: u32, height: u32) -> PaintImage {
    let mut image = PaintImage::new(width, height, CLEAR).unwrap();
    for y in 0..height {
        for x in 0..width {
            let alpha = match (x + y) % 5 {
                0 => 0,
                1 => 90,
                _ => 255,
            };
            image.set_pixel(x, y, [(x * 5) as u8, (y * 6) as u8, (x + y) as u8, alpha]);
        }
    }
    image
}

fn count(image: &PaintImage, color: [u8; 4]) -> usize {
    image.pixels.chunks_exact(4).filter(|p| *p == color).count()
}

fn shape(primitive: Primitive) -> EditableMesh {
    primitives::generate(
        primitive,
        primitives::default_segments(primitive),
        Parameters::for_primitive(primitive),
    )
    .unwrap()
}

/// A square face whose UVs go from `min` to `max`.
fn quad(min: [f32; 2], max: [f32; 2]) -> EditableMesh {
    let mut data = shape(Primitive::Plane).data().clone();
    for corner in data.faces.iter_mut().flat_map(|face| &mut face.corners) {
        for axis in 0..2 {
            corner.uv[axis] = min[axis] + corner.uv[axis] * (max[axis] - min[axis]);
        }
    }
    EditableMesh::new(data).unwrap()
}

/// A point of a face: the face, the corners of one of its triangles and their weights.
type FacePoint = (ComponentId, [usize; 3], [f32; 3]);

/// Points spread over every face of `mesh`, each at least a fiftieth of a pixel inside its
/// triangle on an image of `size` and as far from the lines between its pixels, where the
/// rounding of a UV would choose the pixel.
fn face_points(mesh: &EditableMesh, size: [u32; 2]) -> Vec<FacePoint> {
    let scale = Vec2::new(size[0] as f32, size[1] as f32);
    let mut points = Vec::new();
    for triangle in &mesh.prepared().triangles {
        let face = mesh.face(triangle.face).unwrap();
        let [a, b, c] = triangle
            .corners
            .map(|i| Vec2::from(face.corners[i].uv) * scale);
        let area = (b - a).perp_dot(c - a).abs();
        // How far each corner is from the side across it.
        let heights = [b.distance(c), c.distance(a), a.distance(b)].map(|side| area / side);
        for i in 1..12 {
            for j in 1..12 - i {
                let weights = [i as f32 / 12., j as f32 / 12., (12 - i - j) as f32 / 12.];
                let at = a * weights[0] + b * weights[1] + c * weights[2];
                let between = at.to_array().iter().any(|v| (v - v.round()).abs() < 0.02);
                if !between && (0..3).all(|k| weights[k] * heights[k] >= 0.02) {
                    points.push((triangle.face, triangle.corners, weights));
                }
            }
        }
    }
    points
}

fn uv_at(mesh: &EditableMesh, (face, corners, weights): &FacePoint) -> [f32; 2] {
    let face = mesh.face(*face).unwrap();
    (0..3)
        .map(|k| Vec2::from(face.corners[corners[k]].uv) * weights[k])
        .sum::<Vec2>()
        .to_array()
}

fn face_ids(mesh: &EditableMesh) -> Vec<ComponentId> {
    mesh.data().faces.iter().map(|face| face.id).collect()
}

#[test]
fn the_brush_without_options_paints_what_it_always_did() {
    let mut dice = Dice(7);
    for color in [[12, 34, 56, 255], [200, 40, 10, 128], [9, 9, 9, 1], CLEAR] {
        for radius in [0.2, 0.5, 1., 2.3, 7., 30.] {
            let mut expected = busy(48, 40);
            let mut legacy = expected.clone();
            let mut with = expected.clone();
            // Single stamps, on and off the image.
            for _ in 0..4 {
                let at = [dice.within(60.) - 6., dice.within(50.) - 5.];
                let changed = old::stamp(&mut expected, at, radius, color, None);
                assert_eq!(legacy.brush(at, radius, color), changed);
                assert_eq!(
                    with.brush_with(at, &Brush::new(radius), color, None),
                    Ok(changed)
                );
            }
            // One stroke in parts that crosses itself.
            let mut old_mask = old::Mask::new(&expected);
            let mut legacy_mask = StrokeMask::new(&legacy);
            let mut with_mask = StrokeMask::new(&with);
            let mut from = [dice.within(48.), dice.within(40.)];
            for _ in 0..6 {
                let to = [dice.within(56.) - 4., dice.within(48.) - 4.];
                let changed =
                    old::stroke_part(&mut expected, &mut old_mask, from, to, radius, color);
                assert_eq!(
                    legacy.stroke_part(&mut legacy_mask, from, to, radius, color),
                    changed
                );
                assert_eq!(
                    with.stroke_part_with(
                        &mut with_mask,
                        from,
                        to,
                        &Brush::new(radius),
                        color,
                        None
                    ),
                    Ok(changed)
                );
                from = to;
            }
            // A whole stroke with its own coat.
            let (from, to) = ([3.5, 30.5], [44.5, 6.5]);
            let mut mask = old::Mask::new(&expected);
            let changed = old::stroke_part(&mut expected, &mut mask, from, to, radius, color);
            assert_eq!(legacy.stroke(from, to, radius, color), changed);
            assert_eq!(
                with.stroke_with(from, to, &Brush::new(radius), color, None),
                Ok(changed)
            );
            assert_eq!(legacy, expected, "{color:?} {radius}");
            assert_eq!(with, expected, "{color:?} {radius}");
        }
    }
    // What the old calls answered to numbers that are not numbers.
    let mut image = busy(8, 8);
    let before = image.clone();
    assert!(!image.brush([f32::NAN, 1.], 2., RED));
    assert!(!image.brush([1., 1.], f32::INFINITY, RED));
    assert!(!image.stroke([1., 1.], [f32::NAN, 2.], 2., RED));
    assert_eq!(image, before);
}

#[test]
fn the_square_brush_covers_its_corners() {
    let round = Brush::new(2.);
    let square = Brush {
        shape: BrushShape::Square,
        ..round
    };
    let mut rounded = PaintImage::new(8, 8, CLEAR).unwrap();
    let mut squared = rounded.clone();
    assert_eq!(rounded.brush_with([4., 4.], &round, RED, None), Ok(true));
    assert_eq!(squared.brush_with([4., 4.], &square, RED, None), Ok(true));
    for y in 0..8 {
        for x in 0..8 {
            let inside = (2..=5).contains(&x) && (2..=5).contains(&y);
            let corner = [2, 5].contains(&x) && [2, 5].contains(&y);
            let painted = |on: bool| if on { RED } else { CLEAR };
            assert_eq!(squared.pixel(x, y), painted(inside), "{x} {y}");
            assert_eq!(rounded.pixel(x, y), painted(inside && !corner), "{x} {y}");
        }
    }
    // A square stroke is the square swept along the line: here a rectangle.
    let mut swept = PaintImage::new(16, 8, CLEAR).unwrap();
    swept
        .stroke_with([4., 4.], [12., 4.], &square, RED, None)
        .unwrap();
    assert_eq!(count(&swept, RED), 12 * 4);
    assert_eq!(swept.pixel(2, 2), RED);
    assert_eq!(swept.pixel(13, 5), RED);
    assert_eq!(swept.pixel(1, 2), CLEAR);
    assert_eq!(swept.pixel(14, 5), CLEAR);
}

#[test]
fn opacity_weakens_the_one_coat_on_top_of_the_colours_alpha() {
    let half = Brush {
        opacity: 0.5,
        ..Brush::new(3.)
    };
    let mut image = PaintImage::new(16, 16, WHITE).unwrap();
    image.brush_with([8.5, 8.5], &half, RED, None).unwrap();
    assert_eq!(image.pixel(8, 8), [255, 127, 127, 255]);
    // The colour's own alpha counts too: half of a half.
    let mut image = PaintImage::new(16, 16, WHITE).unwrap();
    image
        .brush_with([8.5, 8.5], &half, [255, 0, 0, 128], None)
        .unwrap();
    assert_eq!(image.pixel(8, 8), [255, 191, 191, 255]);
    // On nothing, the coat is all there is.
    let mut image = PaintImage::new(16, 16, CLEAR).unwrap();
    image.brush_with([8.5, 8.5], &half, RED, None).unwrap();
    assert_eq!(image.pixel(8, 8), [255, 0, 0, 128]);
    // No opacity paints nothing, and says so.
    let none = Brush {
        opacity: 0.,
        ..Brush::new(3.)
    };
    let mut image = PaintImage::new(16, 16, WHITE).unwrap();
    assert_eq!(image.brush_with([8.5, 8.5], &none, RED, None), Ok(false));
    assert_eq!(
        image.stroke_with([2.5, 2.5], [12.5, 12.5], &none, RED, None),
        Ok(false)
    );
    assert_eq!(count(&image, WHITE), 256);
}

#[test]
fn softness_fades_the_coat_from_the_centre_to_the_edge() {
    let grey = |level: u8| [level, level, level, 255];
    let row = |image: &PaintImage| -> Vec<u8> { (8..14).map(|x| image.pixel(x, 8)[0]).collect() };
    let soft = Brush {
        softness: 1.,
        ..Brush::new(4.)
    };
    let mut image = PaintImage::new(17, 17, BLACK).unwrap();
    image.brush_with([8.5, 8.5], &soft, WHITE, None).unwrap();
    // One pixel further, a quarter less; the edge itself gets nothing.
    assert_eq!(row(&image), [255, 191, 128, 64, 0, 0]);
    assert_eq!(image.pixel(9, 9), grey(165));
    assert_eq!(image.pixel(8, 4), grey(0));
    // Half soft: whole to the middle of the radius, then fading.
    let mut image = PaintImage::new(17, 17, BLACK).unwrap();
    let half = Brush {
        softness: 0.5,
        ..soft
    };
    image.brush_with([8.5, 8.5], &half, WHITE, None).unwrap();
    assert_eq!(row(&image), [255, 255, 255, 128, 0, 0]);
    // The square brush fades along its own outline.
    let mut image = PaintImage::new(17, 17, BLACK).unwrap();
    let square = Brush {
        shape: BrushShape::Square,
        ..soft
    };
    image.brush_with([8.5, 8.5], &square, WHITE, None).unwrap();
    assert_eq!(row(&image), [255, 191, 128, 64, 0, 0]);
    assert_eq!(image.pixel(9, 9), grey(191));
    assert_eq!(image.pixel(11, 10), grey(64));
    assert_eq!(image.pixel(12, 12), grey(0));
    // Opacity and softness multiply.
    let mut image = PaintImage::new(17, 17, BLACK).unwrap();
    let faint = Brush {
        opacity: 0.5,
        ..soft
    };
    image.brush_with([8.5, 8.5], &faint, WHITE, None).unwrap();
    assert_eq!(row(&image), [128, 96, 64, 32, 0, 0]);
    // Along a stroke the fade runs from the line, without a bead at each stamp.
    let mut image = PaintImage::new(40, 17, BLACK).unwrap();
    image
        .stroke_with([8.5, 8.5], [30.5, 8.5], &soft, WHITE, None)
        .unwrap();
    for x in 8..=30 {
        let column: Vec<u8> = (8..14).map(|y| image.pixel(x, y)[0]).collect();
        assert_eq!(column, [255, 191, 128, 64, 0, 0], "{x}");
    }
}

#[test]
fn a_soft_translucent_stroke_never_builds_up_within_itself() {
    let brush = Brush {
        opacity: 0.6,
        softness: 0.7,
        ..Brush::new(5.)
    };
    let color = [200, 30, 30, 160];
    for brush in [
        brush,
        Brush {
            shape: BrushShape::Square,
            ..brush
        },
    ] {
        let (start, end) = ([10.5, 16.5], [50.5, 16.5]);
        let mut once = PaintImage::new(64, 32, WHITE).unwrap();
        once.stroke_with(start, end, &brush, color, None).unwrap();
        let mut stamp = PaintImage::new(64, 32, WHITE).unwrap();
        stamp.brush_with([30.5, 16.5], &brush, color, None).unwrap();
        assert_ne!(stamp.pixel(30, 16), WHITE);
        assert_eq!(once.pixel(30, 16), stamp.pixel(30, 16));
        assert_eq!(once.pixel(30, 13), stamp.pixel(30, 13));

        // In parts over many frames, back over its own path and along it again.
        let mut again = PaintImage::new(64, 32, WHITE).unwrap();
        let mut coats = StrokeMask::new(&again);
        let middle = [30.5, 16.5];
        assert_eq!(
            again.stroke_part_with(&mut coats, start, middle, &brush, color, None),
            Ok(true)
        );
        assert_eq!(
            again.stroke_part_with(&mut coats, middle, end, &brush, color, None),
            Ok(true)
        );
        for (from, to) in [(end, start), (start, end), (middle, middle)] {
            assert_eq!(
                again.stroke_part_with(&mut coats, from, to, &brush, color, None),
                Ok(false),
                "a pixel got a second coat"
            );
        }
        assert_eq!(again, once);

        // Another stroke over it does add its coat.
        again.stroke_with(start, end, &brush, color, None).unwrap();
        assert_ne!(again.pixel(30, 16), once.pixel(30, 16));
    }
}

#[test]
fn a_soft_stroke_keeps_the_strongest_coat_each_pixel_got() {
    let soft = Brush {
        softness: 1.,
        ..Brush::new(4.)
    };
    let (first, second) = ([4.5, 8.5], [8.5, 8.5]);
    let dab = |image: &mut PaintImage, coats: &mut StrokeMask, at: [f32; 2]| {
        image
            .stroke_part_with(coats, at, at, &soft, WHITE, None)
            .unwrap()
    };
    let mut image = PaintImage::new(17, 17, BLACK).unwrap();
    let mut coats = StrokeMask::new(&image);
    assert!(dab(&mut image, &mut coats, first));
    // The rim of the first dab left little here.
    assert_eq!(image.pixel(7, 8)[0], 64);
    assert!(dab(&mut image, &mut coats, second));
    // Nearer the second one: its coat, laid on the pixel as the stroke found it and not over
    // the first coat (which would give 207).
    assert_eq!(image.pixel(7, 8)[0], 191);
    // Where the first was stronger it stays.
    assert_eq!(image.pixel(4, 8)[0], 255);
    assert_eq!(image.pixel(5, 8)[0], 191);
    assert_eq!(image.pixel(6, 8)[0], 128);

    // The order of the dabs does not matter.
    let mut reversed = PaintImage::new(17, 17, BLACK).unwrap();
    let mut coats = StrokeMask::new(&reversed);
    dab(&mut reversed, &mut coats, second);
    dab(&mut reversed, &mut coats, first);
    assert_eq!(reversed, image);
}

#[test]
fn the_eraser_takes_the_brush_options() {
    let base = [10, 20, 30, 255];
    let half = Brush {
        opacity: 0.5,
        ..Brush::new(3.)
    };
    let mut image = PaintImage::new(16, 16, base).unwrap();
    assert_eq!(image.brush_with([8.5, 8.5], &half, CLEAR, None), Ok(true));
    // Half of what was there goes; the colour stays.
    assert_eq!(image.pixel(8, 8), [10, 20, 30, 127]);
    assert_eq!(image.pixel(0, 0), base);

    let soft = Brush {
        softness: 1.,
        ..Brush::new(4.)
    };
    let mut image = PaintImage::new(17, 17, base).unwrap();
    image.brush_with([8.5, 8.5], &soft, CLEAR, None).unwrap();
    assert_eq!(image.pixel(8, 8), CLEAR);
    let alphas: Vec<u8> = (9..14).map(|x| image.pixel(x, 8)[3]).collect();
    assert_eq!(alphas, [64, 127, 191, 255, 255]);

    let square = Brush {
        shape: BrushShape::Square,
        ..Brush::new(2.)
    };
    let mut image = PaintImage::new(8, 8, base).unwrap();
    image.brush_with([4., 4.], &square, CLEAR, None).unwrap();
    assert_eq!(count(&image, CLEAR), 16);

    // One stroke erases once, however it goes over itself.
    let faint = Brush {
        opacity: 0.4,
        softness: 0.5,
        ..Brush::new(4.)
    };
    let (start, end) = ([6.5, 12.5], [40.5, 12.5]);
    let mut once = PaintImage::new(48, 24, base).unwrap();
    once.stroke_with(start, end, &faint, CLEAR, None).unwrap();
    let mut again = PaintImage::new(48, 24, base).unwrap();
    let mut coats = StrokeMask::new(&again);
    for (from, to) in [(start, end), (end, start), (start, end)] {
        again
            .stroke_part_with(&mut coats, from, to, &faint, CLEAR, None)
            .unwrap();
    }
    assert_eq!(again, once);
    assert_eq!(once.pixel(20, 12), [10, 20, 30, 153]);
}

#[test]
fn painting_refuses_what_it_cannot_do_and_says_why() {
    let image = busy(16, 16);
    let refused = |brush: Brush| {
        let mut copy = image.clone();
        let error = copy.brush_with([8., 8.], &brush, RED, None).unwrap_err();
        assert_eq!(
            copy.stroke_with([1., 1.], [9., 9.], &brush, RED, None),
            Err(error.clone())
        );
        assert_eq!(
            copy.line([1, 1], [9, 9], &brush, RED, None),
            Err(error.clone())
        );
        assert_eq!(copy, image, "a refusal paints nothing");
        error
    };
    for opacity in [-0.1, 1.5, f32::NAN] {
        let error = refused(Brush {
            opacity,
            ..Brush::new(2.)
        });
        assert!(
            error.contains("opacidade do pincel vai de 0 a 1"),
            "{error}"
        );
    }
    for softness in [-1., 2., f32::NAN] {
        let error = refused(Brush {
            softness,
            ..Brush::new(2.)
        });
        assert!(
            error.contains("suavidade do pincel vai de 0 a 1"),
            "{error}"
        );
    }
    for radius in [f32::NAN, f32::INFINITY] {
        let error = refused(Brush::new(radius));
        assert!(error.contains("tamanho do pincel"), "{error}");
    }
    // A size outside the brush's range is brought in, as it always was.
    let mut copy = image.clone();
    assert_eq!(
        copy.brush_with([8.5, 8.5], &Brush::new(-3.), RED, None),
        Ok(true)
    );
    assert_eq!(count(&copy, RED), 1);

    let brush = Brush::new(2.);
    let mut copy = image.clone();
    let error = copy
        .brush_with([f32::NAN, 1.], &brush, RED, None)
        .unwrap_err();
    assert!(error.contains("não é uma posição da imagem"), "{error}");
    let error = copy
        .stroke_with([1., 1.], [f32::INFINITY, 1.], &brush, RED, None)
        .unwrap_err();
    assert!(error.contains("não é uma posição da imagem"), "{error}");
    let error = copy.line([1, 1], [16, 3], &brush, RED, None).unwrap_err();
    assert!(error.contains("pixels da imagem"), "{error}");

    // A clip or a stroke made for an image of another size.
    let other = PixelMask::new([8, 16]).unwrap();
    let error = copy
        .brush_with([8., 8.], &brush, RED, Some(&other))
        .unwrap_err();
    assert!(error.contains("outro tamanho"), "{error}");
    assert_eq!(
        copy.stroke_with([1., 1.], [9., 9.], &brush, RED, Some(&other)),
        Err(error.clone())
    );
    assert_eq!(copy.fill_mask(&other, RED), Err(error.clone()));
    assert_eq!(
        copy.fill_connected([1, 1], RED, 0, Some(&other)),
        Err(error.clone())
    );
    assert_eq!(copy.fill_color([1, 1], RED, 0, Some(&other)), Err(error));
    let mut coats = StrokeMask::new(&PaintImage::new(8, 16, CLEAR).unwrap());
    assert!(!coats.fits(&copy));
    let error = copy
        .stroke_part_with(&mut coats, [1., 1.], [9., 9.], &brush, RED, None)
        .unwrap_err();
    assert!(
        error.contains("traço começou numa imagem de outro tamanho"),
        "{error}"
    );
    assert!(!copy.stroke_part(&mut coats, [1., 1.], [9., 9.], 2., RED));

    for at in [[16, 0], [0, 16]] {
        for error in [
            copy.fill_connected(at, RED, 0, None).unwrap_err(),
            copy.fill_color(at, RED, 0, None).unwrap_err(),
        ] {
            assert!(error.contains("fora da imagem"), "{error}");
        }
    }
    assert_eq!(copy, image);
    assert!(PixelMask::new([0, 4]).is_err());
}

#[test]
fn a_cube_face_owns_its_cell_of_the_atlas_and_nothing_of_the_next() {
    let cube = shape(Primitive::Cube);
    let faces = face_ids(&cube);
    // Cells of 32 pixels: the edges of the faces run along pixel boundaries.
    for (index, face) in faces.iter().enumerate() {
        let mask = face_mask(&cube, &[*face], [96, 64]).unwrap();
        let (left, top) = (index as u32 % 3 * 32, index as u32 / 3 * 32);
        assert_eq!(mask.count(), 32 * 32, "face {index}");
        assert_eq!(
            mask.bounds(),
            Some([left, top, left + 31, top + 31]),
            "face {index}"
        );
    }
    // Painting all over the image through the mask of one face fills that face and no other.
    let mask = face_mask(&cube, &[faces[1]], [96, 64]).unwrap();
    let mut image = PaintImage::new(96, 64, CLEAR).unwrap();
    let wide = Brush::new(200.);
    assert_eq!(
        image.stroke_with([0., 0.], [96., 64.], &wide, RED, Some(&mask)),
        Ok(true)
    );
    assert_eq!(count(&image, RED), 32 * 32);
    for point in face_points(&cube, [96, 64]) {
        let shown = image.sample_uv(uv_at(&cube, &point));
        assert_eq!(shown, if point.0 == faces[1] { RED } else { CLEAR });
    }
    // Several faces, and the same one twice.
    let two = face_mask(&cube, &[faces[0], faces[4], faces[0]], [96, 64]).unwrap();
    assert_eq!(two.count(), 2 * 32 * 32);
    assert!(two.contains(0, 0) && two.contains(63, 63) && !two.contains(32, 0));
    assert!(face_mask(&cube, &[], [96, 64]).unwrap().is_empty());
    assert_eq!(piece_mask(&cube, [96, 64]).unwrap().count(), 96 * 64);

    // 256 pixels do not divide in three: the column an edge crosses is shown by both faces,
    // and neither goes past it.
    let size = [256, 256];
    let first = face_mask(&cube, &[faces[0]], size).unwrap();
    let second = face_mask(&cube, &[faces[1]], size).unwrap();
    assert_eq!(first.bounds(), Some([0, 0, 85, 127]));
    assert_eq!(second.bounds(), Some([85, 0, 170, 127]));
    assert_eq!(
        first
            .pixels()
            .filter(|[x, y]| second.contains(*x, *y))
            .count(),
        128
    );
    assert_eq!(piece_mask(&cube, size).unwrap().count(), 256 * 256);
}

#[test]
fn a_mask_holds_every_pixel_its_faces_show() {
    for primitive in [
        Primitive::Cube,
        Primitive::Cylinder,
        Primitive::Cone,
        Primitive::Sphere,
        Primitive::Torus,
        Primitive::Icosphere,
        Primitive::Tube,
    ] {
        let mesh = shape(primitive);
        for size in [[64, 64], [100, 37], [256, 256]] {
            let image = PaintImage::new(size[0], size[1], CLEAR).unwrap();
            let points = face_points(&mesh, size);
            assert!(points.len() > 100, "{primitive:?}");
            let mut face = 0;
            let mut mask = PixelMask::of(&image);
            for point in &points {
                if point.0 != face {
                    face = point.0;
                    mask = face_mask(&mesh, &[face], size).unwrap();
                }
                let [x, y] = image.uv_pixel(uv_at(&mesh, point));
                assert!(mask.contains(x, y), "{primitive:?} {size:?} face {face}");
            }
        }
    }
}

#[test]
fn new_cells_of_an_atlas_keep_their_gutter_between_masks() {
    let cube = shape(Primitive::Cube);
    let faces = face_ids(&cube);
    let new = [faces[0], faces[1]];
    let atlas = atlas::allocate(&cube, &new, [64, 64], 2).unwrap().mesh;
    let size = [128, 128];
    let first = face_mask(&atlas, &[new[0]], size).unwrap();
    let second = face_mask(&atlas, &[new[1]], size).unwrap();
    // A cell of 16 pixels inset by 2 on every side.
    assert_eq!((first.count(), second.count()), (144, 144));
    let [left, top, right, bottom] = first.bounds().unwrap();
    assert_eq!((right - left, bottom - top), (11, 11));
    let others = face_mask(&atlas, &faces[2..], size).unwrap();
    // Even padded for a smooth sampler, neither reaches the other or the faces already there.
    let padded = padded_face_mask(&atlas, &[new[0]], size).unwrap();
    assert_eq!(padded.count(), 14 * 14);
    assert_eq!(
        padded.bounds(),
        Some([left - 1, top - 1, right + 1, bottom + 1])
    );
    for [x, y] in padded.pixels() {
        assert!(!second.contains(x, y) && !others.contains(x, y));
    }
    // Where the neighbours touch, the padding takes nothing of theirs.
    let tight = padded_face_mask(&cube, &[faces[1]], [96, 64]).unwrap();
    assert_eq!(tight, face_mask(&cube, &[faces[1]], [96, 64]).unwrap());
}

#[test]
fn the_seam_of_a_cylinder_stays_at_the_borders_of_the_image() {
    let cylinder = shape(Primitive::Cylinder);
    let faces = face_ids(&cylinder);
    let size = [64, 64];
    // Eight sides across the top half of the image; the last one ends at the right border.
    let first = face_mask(&cylinder, &[faces[0]], size).unwrap();
    let last = face_mask(&cylinder, &[faces[7]], size).unwrap();
    assert_eq!(first.bounds(), Some([0, 0, 7, 31]));
    assert_eq!(last.bounds(), Some([56, 0, 63, 31]));
    assert_eq!((first.count(), last.count()), (256, 256));

    // A stroke across the seam on the last side does not come out on the first.
    let mut image = PaintImage::new(64, 64, CLEAR).unwrap();
    let brush = Brush::new(3.);
    assert_eq!(
        image.stroke_with([58.5, 16.5], [70.5, 16.5], &brush, RED, Some(&last)),
        Ok(true)
    );
    assert!(image.pixel(63, 16) == RED && image.pixel(56, 16) == RED);
    assert_eq!(image.pixel(55, 16), CLEAR);
    assert_eq!(image.pixel(0, 16), CLEAR);
    // Both sides of the seam painted through their masks: no point of either is left out.
    let both = face_mask(&cylinder, &[faces[0], faces[7]], size).unwrap();
    assert_eq!(image.fill_mask(&both, BLUE), Ok(true));
    for point in face_points(&cylinder, size) {
        let shown = image.sample_uv(uv_at(&cylinder, &point));
        let seam = point.0 == faces[0] || point.0 == faces[7];
        assert_eq!(shown == BLUE, seam);
    }
}

#[test]
fn a_mask_follows_uvs_past_the_border_as_the_sampler_clamps_them() {
    let image = PaintImage::new(16, 16, CLEAR).unwrap();
    // Past the right and the top: what is outside shows the last column and the first row.
    let corner = quad([0.75, -0.25], [1.25, 0.25]);
    let mask = piece_mask(&corner, [16, 16]).unwrap();
    assert_eq!(mask.bounds(), Some([12, 0, 15, 3]));
    assert_eq!(mask.count(), 16);
    // All of it outside: only the border it is clamped to.
    let outside = quad([1.5, 0.25], [2., 0.75]);
    let mask = piece_mask(&outside, [16, 16]).unwrap();
    assert_eq!(mask.bounds(), Some([15, 4, 15, 11]));
    assert_eq!(mask.count(), 8);
    for mesh in [&corner, &outside, &quad([-3., -2.], [-1., 5.])] {
        let mask = piece_mask(mesh, [16, 16]).unwrap();
        for point in face_points(mesh, [16, 16]) {
            let [x, y] = image.uv_pixel(uv_at(mesh, &point));
            assert!(mask.contains(x, y), "{x} {y}");
        }
    }
    // Far away, the mask still costs only the image.
    let far = quad([-1e9, -1e9], [1e9, 1e9]);
    assert_eq!(piece_mask(&far, [16, 16]).unwrap().count(), 256);
}

#[test]
fn a_face_folded_onto_a_point_or_a_line_still_has_pixels() {
    // The whole face on one point of the image, inside a pixel and on a corner of four.
    let inside = piece_mask(&quad([0.52, 0.52], [0.52, 0.52]), [16, 16]).unwrap();
    assert_eq!(inside.pixels().collect::<Vec<_>>(), [[8, 8]]);
    let corner = piece_mask(&quad([0.5, 0.5], [0.5, 0.5]), [16, 16]).unwrap();
    assert!(corner.contains(8, 8) && corner.count() <= 4);
    // On a line along a pixel boundary.
    let line = piece_mask(&quad([0.25, 0.5], [0.75, 0.5]), [16, 16]).unwrap();
    assert!((4..12).all(|x| line.contains(x, 8)));
    assert!(line.pixels().all(|[_, y]| y == 7 || y == 8));
}

#[test]
fn masks_refuse_faces_and_sizes_that_do_not_exist() {
    let cube = shape(Primitive::Cube);
    let faces = face_ids(&cube);
    let missing = faces.iter().max().unwrap() + 100;
    for error in [
        face_mask(&cube, &[faces[0], missing], [64, 64]).unwrap_err(),
        padded_face_mask(&cube, &[missing], [64, 64]).unwrap_err(),
    ] {
        assert!(
            error.contains("não existe mais nesta peça") && error.contains("Selecione as faces"),
            "{error}"
        );
    }
    let mut image = PaintImage::new(64, 64, WHITE).unwrap();
    assert!(image.fill_faces(&cube, &[missing], RED).is_err());
    assert_eq!(count(&image, WHITE), 64 * 64);
    for size in [[0, 64], [64, 0], [20_000, 4]] {
        assert!(face_mask(&cube, &faces, size).is_err());
        assert!(piece_mask(&cube, size).is_err());
    }
    // A mask is a set like any other.
    let mut mask = PixelMask::new([70, 3]).unwrap();
    assert_eq!(mask.size(), [70, 3]);
    assert!(mask.is_empty() && mask.bounds().is_none());
    assert!(mask.insert(69, 2) && !mask.insert(69, 2) && !mask.insert(70, 0));
    assert!(mask.insert(0, 1));
    assert_eq!(mask.pixels().collect::<Vec<_>>(), [[0, 1], [69, 2]]);
    assert_eq!(mask.bounds(), Some([0, 1, 69, 2]));
    assert!(mask.remove(0, 1) && !mask.remove(0, 1));
    assert_eq!(mask.count(), 1);
}

#[test]
fn the_brush_and_the_eraser_touch_nothing_outside_a_mask() {
    let cube = shape(Primitive::Cube);
    let faces = face_ids(&cube);
    let mask = face_mask(&cube, &[faces[4]], [96, 64]).unwrap();
    let base = busy(96, 64);
    for (brush, color) in [
        (Brush::new(9.), RED),
        (Brush::new(9.), CLEAR),
        (
            Brush {
                shape: BrushShape::Square,
                opacity: 0.5,
                softness: 0.5,
                ..Brush::new(12.)
            },
            [20, 200, 20, 200],
        ),
    ] {
        let mut image = base.clone();
        let mut coats = StrokeMask::new(&image);
        let mut changed = false;
        for (from, to) in [([20.5, 20.5], [60.5, 50.5]), ([60.5, 50.5], [10.5, 60.5])] {
            changed |= image
                .stroke_part_with(&mut coats, from, to, &brush, color, Some(&mask))
                .unwrap();
        }
        changed |= image
            .brush_with([33., 33.], &brush, color, Some(&mask))
            .unwrap();
        changed |= image
            .line([0, 40], [95, 40], &brush, color, Some(&mask))
            .unwrap();
        assert!(changed);
        for y in 0..64 {
            for x in 0..96 {
                if !mask.contains(x, y) {
                    assert_eq!(image.pixel(x, y), base.pixel(x, y), "{x} {y}");
                }
            }
        }
        // The same strokes without the mask are the same inside it.
        let mut free = base.clone();
        let mut coats = StrokeMask::new(&free);
        for (from, to) in [([20.5, 20.5], [60.5, 50.5]), ([60.5, 50.5], [10.5, 60.5])] {
            free.stroke_part_with(&mut coats, from, to, &brush, color, None)
                .unwrap();
        }
        free.brush_with([33., 33.], &brush, color, None).unwrap();
        free.line([0, 40], [95, 40], &brush, color, None).unwrap();
        assert!(
            mask.pixels()
                .all(|[x, y]| image.pixel(x, y) == free.pixel(x, y))
        );
    }
    // An empty mask lets nothing through.
    let mut image = base.clone();
    let empty = PixelMask::of(&image);
    assert_eq!(
        image.stroke_with([0., 0.], [96., 64.], &Brush::new(50.), RED, Some(&empty)),
        Ok(false)
    );
    assert_eq!(image, base);
}

#[test]
fn a_fill_takes_the_faces_of_a_mask_or_the_whole_piece() {
    let cube = shape(Primitive::Cube);
    let faces = face_ids(&cube);
    let mut image = PaintImage::new(96, 64, WHITE).unwrap();
    assert_eq!(
        image.fill_faces(&cube, &[faces[0], faces[5]], BLUE),
        Ok(true)
    );
    assert_eq!(count(&image, BLUE), 2 * 32 * 32);
    assert_eq!(image.pixel(31, 31), BLUE);
    assert_eq!(image.pixel(32, 31), WHITE);
    assert_eq!(image.pixel(95, 63), BLUE);
    // Nothing left to change.
    assert_eq!(image.fill_faces(&cube, &[faces[0]], BLUE), Ok(false));
    assert_eq!(image.fill_faces(&cube, &[], RED), Ok(false));
    // The transparent colour empties the face.
    assert_eq!(image.fill_faces(&cube, &[faces[0]], CLEAR), Ok(true));
    assert_eq!(count(&image, CLEAR), 32 * 32);

    // The whole piece: every pixel its faces show and no other.
    let cylinder = shape(Primitive::Cylinder);
    let shown = piece_mask(&cylinder, [64, 64]).unwrap();
    assert!(shown.count() > 32 * 64 && shown.count() < 64 * 64);
    let mut image = busy(64, 64);
    let before = image.clone();
    assert_eq!(image.fill_piece(&cylinder, RED), Ok(true));
    for y in 0..64 {
        for x in 0..64 {
            let expected = if shown.contains(x, y) {
                RED
            } else {
                before.pixel(x, y)
            };
            assert_eq!(image.pixel(x, y), expected);
        }
    }
    assert_eq!(image.fill_piece(&cylinder, RED), Ok(false));
    for point in face_points(&cylinder, [64, 64]) {
        assert_eq!(image.sample_uv(uv_at(&cylinder, &point)), RED);
    }
}

/// Two islands of one colour, a near colour beside the first, on white.
fn islands() -> PaintImage {
    let mut image = PaintImage::new(12, 6, WHITE).unwrap();
    for y in 1..4 {
        for x in 1..4 {
            image.set_pixel(x, y, [100, 100, 100, 255]);
        }
        image.set_pixel(4, y, [103, 98, 100, 255]);
        for x in 8..11 {
            image.set_pixel(x, y, [100, 100, 100, 255]);
        }
    }
    image
}

#[test]
fn a_fill_by_colour_takes_every_pixel_of_the_clicked_colour() {
    let grey = [100, 100, 100, 255];
    let near = [103, 98, 100, 255];
    let mut image = islands();
    assert_eq!(image.fill_color([2, 2], RED, 0, None), Ok(true));
    // Both islands, joined or not, and not the near colour.
    assert_eq!(count(&image, RED), 18);
    assert_eq!(count(&image, near), 3);
    assert_eq!(count(&image, WHITE), 72 - 21);
    assert_eq!(image.fill_color([2, 2], RED, 0, None), Ok(false));

    // The tolerance is per channel: 3 reaches the near colour, 2 does not.
    let mut image = islands();
    assert_eq!(image.fill_color([2, 2], RED, 2, None), Ok(true));
    assert_eq!(count(&image, near), 3);
    let mut image = islands();
    assert_eq!(image.fill_color([2, 2], RED, 3, None), Ok(true));
    assert_eq!((count(&image, RED), count(&image, near)), (21, 0));
    // With all the tolerance there is, every pixel is alike.
    let mut image = islands();
    assert_eq!(image.fill_color([0, 0], RED, 255, None), Ok(true));
    assert_eq!(count(&image, RED), 72);

    // Inside a mask only; the clicked pixel gives the colour even from outside it.
    let mut mask = PixelMask::new([12, 6]).unwrap();
    for y in 0..6 {
        for x in 6..12 {
            mask.insert(x, y);
        }
    }
    let mut image = islands();
    assert_eq!(image.fill_color([2, 2], RED, 0, Some(&mask)), Ok(true));
    assert_eq!(count(&image, RED), 9);
    assert_eq!(image.pixel(2, 2), grey);
    assert_eq!(image.pixel(9, 2), RED);
    // Filling a colour with itself changes nothing.
    assert_eq!(image.fill_color([0, 0], WHITE, 0, None), Ok(false));
}

#[test]
fn a_connected_fill_takes_a_tolerance_and_a_mask() {
    let near = [103, 98, 100, 255];
    let mut image = islands();
    assert_eq!(image.fill_connected([2, 2], RED, 0, None), Ok(true));
    assert_eq!(count(&image, RED), 9);
    assert_eq!(image.pixel(9, 2), [100, 100, 100, 255]);
    let mut image = islands();
    assert_eq!(image.fill_connected([2, 2], RED, 3, None), Ok(true));
    assert_eq!((count(&image, RED), count(&image, near)), (12, 0));
    assert_eq!(image.pixel(9, 2), [100, 100, 100, 255]);
    // A tolerance that takes in the fill colour itself still ends.
    let mut image = islands();
    assert_eq!(
        image.fill_connected([2, 2], [101, 101, 101, 255], 5, None),
        Ok(true)
    );
    assert_eq!(count(&image, [101, 101, 101, 255]), 12);
    // Already of the fill colour, all of it.
    assert_eq!(
        image.fill_connected([2, 2], [101, 101, 101, 255], 5, None),
        Ok(false)
    );

    // A mask cuts the white around the islands in two.
    let mut mask = PixelMask::new([12, 6]).unwrap();
    for y in 0..6 {
        for x in 0..6 {
            mask.insert(x, y);
        }
    }
    let mut image = islands();
    assert_eq!(image.fill_connected([0, 0], BLUE, 0, Some(&mask)), Ok(true));
    assert_eq!(count(&image, BLUE), 36 - 12);
    assert_eq!(image.pixel(6, 0), WHITE);
    // A click outside the mask fills nothing.
    assert_eq!(
        image.fill_connected([11, 5], BLUE, 0, Some(&mask)),
        Ok(false)
    );
    assert_eq!(image.pixel(11, 5), WHITE);
}

#[test]
fn the_fill_without_options_fills_what_it_always_did() {
    let mut dice = Dice(11);
    for round in 0..40 {
        // A few colours in blotches, so that regions join in odd ways.
        let mut expected = PaintImage::new(24, 18, WHITE).unwrap();
        let colors = [WHITE, RED, BLUE, CLEAR, [255, 0, 0, 254]];
        for _ in 0..60 {
            let color = colors[dice.below(5) as usize];
            let (x, y) = (dice.below(24), dice.below(18));
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1), (2, 1)] {
                expected.set_pixel(x + dx, y + dy, color);
            }
        }
        let mut legacy = expected.clone();
        let mut with = expected.clone();
        let (x, y) = (dice.below(26), dice.below(20));
        let color = colors[dice.below(5) as usize];
        let changed = old::flood_fill(&mut expected, x, y, color);
        assert_eq!(legacy.flood_fill(x, y, color), changed, "round {round}");
        assert_eq!(legacy, expected, "round {round}");
        if x < 24 && y < 18 {
            assert_eq!(with.fill_connected([x, y], color, 0, None), Ok(changed));
            assert_eq!(with, expected, "round {round}");
        }
    }
}

#[test]
fn a_line_is_the_stroke_a_drag_between_its_ends_lays() {
    let brushes = [
        Brush::new(3.2),
        Brush {
            shape: BrushShape::Square,
            ..Brush::new(3.2)
        },
        Brush {
            opacity: 0.4,
            softness: 0.6,
            ..Brush::new(5.)
        },
        Brush {
            shape: BrushShape::Square,
            softness: 1.,
            ..Brush::new(4.)
        },
        Brush::new(0.5),
    ];
    for brush in brushes {
        for color in [[20, 90, 200, 180], CLEAR] {
            // Any line is the whole stroke between the centres of its two pixels.
            for (from, to) in [([4, 12], [40, 12]), ([6, 3], [30, 20]), ([9, 9], [9, 9])] {
                let mut line = busy(48, 24);
                let mut stroke = line.clone();
                let changed = line.line(from, to, &brush, color, None).unwrap();
                let center = |[x, y]: [u32; 2]| [x as f32 + 0.5, y as f32 + 0.5];
                assert_eq!(
                    stroke.stroke_with(center(from), center(to), &brush, color, None),
                    Ok(changed)
                );
                assert_eq!(line, stroke);
            }
            // Dragged over the same pixels in the parts of many frames, the same picture.
            for (from, to, stops) in [
                (
                    [4u32, 12u32],
                    [40u32, 12u32],
                    [[11u32, 12u32], [12, 12], [29, 12]],
                ),
                ([20, 2], [20, 21], [[20, 3], [20, 10], [20, 16]]),
            ] {
                let mut line = busy(48, 24);
                let mut dragged = line.clone();
                line.line(from, to, &brush, color, None).unwrap();
                let mut coats = StrokeMask::new(&dragged);
                let mut last = from;
                for stop in stops.into_iter().chain([to]) {
                    let center = |[x, y]: [u32; 2]| [x as f32 + 0.5, y as f32 + 0.5];
                    dragged
                        .stroke_part_with(
                            &mut coats,
                            center(last),
                            center(stop),
                            &brush,
                            color,
                            None,
                        )
                        .unwrap();
                    last = stop;
                }
                assert_eq!(line, dragged, "{brush:?} {color:?}");
            }
        }
    }
}

#[test]
fn scaling_a_texture_takes_the_nearest_pixel() {
    let mut image = PaintImage::new(2, 2, CLEAR).unwrap();
    let colors = [RED, BLUE, WHITE, [1, 2, 3, 4]];
    for (index, color) in colors.iter().enumerate() {
        image.set_pixel(index as u32 % 2, index as u32 / 2, *color);
    }
    let before = image.clone();
    let double = image.scaled([4, 4]).unwrap();
    assert_eq!([double.width, double.height], [4, 4]);
    for y in 0..4 {
        for x in 0..4 {
            assert_eq!(double.pixel(x, y), image.pixel(x / 2, y / 2));
        }
    }
    // Back to half: the same picture.
    assert_eq!(double.scaled([2, 2]).unwrap(), image);
    assert_eq!(image.scaled([2, 2]).unwrap(), image);
    // Any size, a power of two or not, each side on its own.
    let odd = image.scaled([3, 5]).unwrap();
    assert_eq!([odd.width, odd.height], [3, 5]);
    let row = |y: u32| [odd.pixel(0, y), odd.pixel(1, y), odd.pixel(2, y)];
    assert_eq!(row(0), [RED, BLUE, BLUE]);
    assert_eq!(row(1), [RED, BLUE, BLUE]);
    assert_eq!(row(2), [WHITE, colors[3], colors[3]]);
    assert_eq!(row(4), [WHITE, colors[3], colors[3]]);
    // A new pixel centred between two old ones takes the later one.
    let wide = image.scaled([5, 1]).unwrap();
    let across: Vec<_> = (0..5).map(|x| wide.pixel(x, 0)).collect();
    assert_eq!(across, [WHITE, WHITE, colors[3], colors[3], colors[3]]);
    // What a face shows stays where it was: the UVs need no change.
    let cube = shape(Primitive::Cube);
    let pattern = busy(96, 64);
    let large = pattern.scaled([288, 192]).unwrap();
    for point in face_points(&cube, [288, 192]) {
        let uv = uv_at(&cube, &point);
        assert_eq!(large.sample_uv(uv), pattern.sample_uv(uv));
    }
    assert_eq!(image, before);

    for size in [[0, 4], [4, 0], [8193, 4], [4, 8193], [u32::MAX, u32::MAX]] {
        for error in [
            image.scaled(size).unwrap_err(),
            image.with_canvas(size, Anchor::Center).unwrap_err(),
            resize::change_canvas(&image, &[], size, Anchor::Center, true).unwrap_err(),
            resize::canvas_uvs(&cube, [2, 2], size, Anchor::Center).unwrap_err(),
            resize::check_canvas(&cube, [2, 2], size, Anchor::Center).unwrap_err(),
        ] {
            assert!(
                error.contains("de 1 a 8192 pixels")
                    && error.contains(&format!("{}×{}", size[0], size[1])),
                "{error}"
            );
        }
    }
    assert_eq!(resize::MAX_SIDE, 8192);
    let largest = image.scaled([8192, 1]).unwrap();
    assert_eq!([largest.width, largest.height], [8192, 1]);
    assert_eq!(image.scaled([1, 1]).unwrap().pixel(0, 0), colors[3]);
}

#[test]
fn the_canvas_grows_and_shrinks_around_its_anchor() {
    let image = busy(4, 4);
    for (anchor, offset) in [
        (Anchor::TopLeft, [0, 0]),
        (Anchor::Top, [1, 0]),
        (Anchor::TopRight, [3, 0]),
        (Anchor::Left, [0, 2]),
        (Anchor::Center, [1, 2]),
        (Anchor::Right, [3, 2]),
        (Anchor::BottomLeft, [0, 5]),
        (Anchor::Bottom, [1, 5]),
        (Anchor::BottomRight, [3, 5]),
    ] {
        assert_eq!(resize::canvas_offset([4, 4], [7, 9], anchor), offset);
        let grown = image.with_canvas([7, 9], anchor).unwrap();
        assert_eq!([grown.width, grown.height], [7, 9]);
        for y in 0..9i64 {
            for x in 0..7i64 {
                let (from_x, from_y) = (x - offset[0], y - offset[1]);
                let expected = if (0..4).contains(&from_x) && (0..4).contains(&from_y) {
                    image.pixel(from_x as u32, from_y as u32)
                } else {
                    CLEAR
                };
                assert_eq!(grown.pixel(x as u32, y as u32), expected, "{anchor:?}");
            }
        }
        // Cut back around the same anchor: the picture as it was.
        assert_eq!(
            grown.with_canvas([4, 4], anchor).unwrap(),
            image,
            "{anchor:?}"
        );
    }
    assert_eq!(Anchor::default(), Anchor::TopLeft);
    // Cutting keeps the part at the anchor.
    let cut = image.with_canvas([2, 3], Anchor::BottomRight).unwrap();
    assert_eq!(
        resize::canvas_offset([4, 4], [2, 3], Anchor::BottomRight),
        [-2, -1]
    );
    for y in 0..3 {
        for x in 0..2 {
            assert_eq!(cut.pixel(x, y), image.pixel(x + 2, y + 1));
        }
    }
    // One side grows while the other is cut.
    let mixed = image.with_canvas([2, 6], Anchor::Center).unwrap();
    assert_eq!(
        resize::canvas_offset([4, 4], [2, 6], Anchor::Center),
        [-1, 1]
    );
    assert_eq!(mixed.pixel(0, 1), image.pixel(1, 0));
    assert_eq!(mixed.pixel(1, 4), image.pixel(2, 3));
    assert_eq!(mixed.pixel(0, 0), CLEAR);
    assert_eq!(mixed.pixel(1, 5), CLEAR);
    assert_eq!(image.with_canvas([4, 4], Anchor::Center).unwrap(), image);
}

/// What every point of `mesh` shows of `image`.
fn shown(mesh: &EditableMesh, image: &PaintImage, points: &[FacePoint]) -> Vec<[u8; 4]> {
    points
        .iter()
        .map(|point| image.sample_uv(uv_at(mesh, point)))
        .collect()
}

#[test]
fn a_new_canvas_keeps_the_picture_in_place_on_every_face() {
    let cube = shape(Primitive::Cube);
    let cylinder = shape(Primitive::Cylinder);
    let image = busy(96, 64);
    let before = image.clone();
    for (size, anchor) in [
        ([128, 100], Anchor::Center),
        ([97, 64], Anchor::TopRight),
        ([96, 300], Anchor::Bottom),
        ([333, 77], Anchor::Left),
        ([96, 64], Anchor::BottomRight),
    ] {
        let change =
            resize::change_canvas(&image, &[&cube, &cylinder], size, anchor, false).unwrap();
        assert_eq!([change.image.width, change.image.height], size);
        assert_eq!(change.meshes.len(), 2);
        for (old, new) in [&cube, &cylinder].into_iter().zip(&change.meshes) {
            let points = face_points(old, [96, 64]);
            assert!(points.len() > 100);
            assert_eq!(
                shown(new, &change.image, &points),
                shown(old, &image, &points),
                "{size:?} {anchor:?}"
            );
            // Only the UVs change.
            assert_eq!(new.data().vertices, old.data().vertices);
            assert_eq!(face_ids(new), face_ids(old));
            assert_eq!(
                resize::canvas_uvs(old, [96, 64], size, anchor).unwrap(),
                *new
            );
        }
        // The picture is whole on the new canvas, with nothing around it.
        let [across, down] = resize::canvas_offset([96, 64], size, anchor);
        assert_eq!(
            count(&change.image, CLEAR),
            (size[0] * size[1]) as usize - 96 * 64 + count(&image, CLEAR)
        );
        assert_eq!(
            change.image.pixel(across as u32 + 95, down as u32 + 63),
            image.pixel(95, 63)
        );
    }
    assert_eq!(image, before);
    assert_eq!(cube, shape(Primitive::Cube));
}

#[test]
fn cutting_pixels_a_face_shows_needs_a_yes() {
    let cube = shape(Primitive::Cube);
    let image = busy(96, 64);
    // The cube shows the whole image: any cut loses something.
    for (size, anchor) in [
        ([64, 64], Anchor::TopLeft),
        ([96, 63], Anchor::Bottom),
        ([200, 32], Anchor::Center),
    ] {
        let error = resize::change_canvas(&image, &[&cube], size, anchor, false).unwrap_err();
        assert!(
            error.contains("cortaria pixels que a peça mostra")
                && error.contains("outra âncora")
                && error.contains("confirme o corte"),
            "{error}"
        );
        assert_eq!(
            resize::check_canvas(&cube, [96, 64], size, anchor),
            Err(error)
        );
    }
    // With the yes it is cut, and the faces that stay whole show what they showed.
    let change = resize::change_canvas(&image, &[&cube], [64, 64], Anchor::TopLeft, true).unwrap();
    assert_eq!([change.image.width, change.image.height], [64, 64]);
    let faces = face_ids(&cube);
    let kept: Vec<FacePoint> = face_points(&cube, [96, 64])
        .into_iter()
        .filter(|point| [faces[0], faces[1], faces[3], faces[4]].contains(&point.0))
        .collect();
    assert_eq!(
        shown(&change.meshes[0], &change.image, &kept),
        shown(&cube, &image, &kept)
    );

    // A piece that uses only the middle of the image may lose what it does not show.
    let middle = quad([0.25, 0.25], [0.75, 0.75]);
    let image = busy(64, 64);
    let points = face_points(&middle, [64, 64]);
    for (size, anchor) in [([40, 33], Anchor::Center), ([40, 48], Anchor::Top)] {
        let change = resize::change_canvas(&image, &[&middle], size, anchor, false).unwrap();
        assert_eq!(
            shown(&change.meshes[0], &change.image, &points),
            shown(&middle, &image, &points)
        );
    }
    // One row less and the last one it shows would go.
    let error =
        resize::change_canvas(&image, &[&middle], [40, 47], Anchor::Top, false).unwrap_err();
    assert!(error.contains("cortaria pixels"), "{error}");
    // One piece of several is enough to refuse.
    let corner = quad([0., 0.], [0.25, 0.25]);
    resize::change_canvas(&image, &[&corner], [16, 16], Anchor::TopLeft, false).unwrap();
    assert!(
        resize::change_canvas(
            &image,
            &[&corner, &middle],
            [16, 16],
            Anchor::TopLeft,
            false
        )
        .is_err()
    );
    // Growing never loses, and no piece at all has nothing to lose.
    resize::change_canvas(&image, &[&middle, &corner], [65, 64], Anchor::Right, false).unwrap();
    let alone = resize::change_canvas(&image, &[], [8, 8], Anchor::Center, false).unwrap();
    assert!(alone.meshes.is_empty());
    assert_eq!(alone.image.pixel(0, 0), image.pixel(28, 28));
}

#[test]
fn a_canvas_change_minds_the_faces_that_point_past_the_border() {
    // Past the right border, where the image repeats its last column.
    let past = quad([0.5, 0.25], [1.5, 0.75]);
    let image = busy(64, 64);
    let points = face_points(&past, [64, 64]);
    // Room added on the right: the last column would no longer be the picture's.
    let error =
        resize::change_canvas(&image, &[&past], [128, 64], Anchor::TopLeft, false).unwrap_err();
    assert!(
        error.contains("além da borda") && error.contains("âncora que mantenha esse lado"),
        "{error}"
    );
    // Room added on the left only: the border stays the picture's edge.
    let change = resize::change_canvas(&image, &[&past], [128, 80], Anchor::Right, false).unwrap();
    assert_eq!(
        shown(&change.meshes[0], &change.image, &points),
        shown(&past, &image, &points)
    );
    // Allowed, the face shows the new room past the picture.
    let change = resize::change_canvas(&image, &[&past], [128, 64], Anchor::TopLeft, true).unwrap();
    assert_ne!(
        shown(&change.meshes[0], &change.image, &points),
        shown(&past, &image, &points)
    );
    assert!(resize::canvas_uvs(&past, [0, 64], [64, 64], Anchor::Center).is_err());
}

#[test]
fn a_texture_s_canvas_changes_for_every_piece_of_the_project_that_shows_it() {
    let mut project = editing::blank_project("Tela", SceneKind::ThreeD).unwrap();
    let (texture, other) = (new_id(), new_id());
    for (id, name) in [(&texture, "Atlas"), (&other, "Outra")] {
        project.assets.push(Asset {
            id: id.clone(),
            name: name.into(),
            path: format!("{name}.png"),
            kind: AssetKind::Texture,
            model: None,
        });
    }
    let piece = |name: &str, primitive: Primitive, texture: &str| {
        let mut entity = Entity::new(name, Some(primitive));
        entity.material.texture = Some(texture.to_owned());
        entity
    };
    let mut form = piece("Forma", Primitive::Cylinder, &texture);
    form.dimensions = [2., 1., 2.];
    let mut mesh = piece("Malha", Primitive::Cube, &texture);
    primitives::convert(&mut mesh).unwrap();
    let figure = piece("Figura", Primitive::Sprite, &texture);
    let elsewhere = piece("Outra peça", Primitive::Cube, &other);
    project.scenes[0]
        .entities
        .extend([form, mesh, figure, elsewhere]);
    project.assets.push(Asset {
        id: new_id(),
        name: "Modelo".into(),
        path: "Modelo.modelo.json".into(),
        kind: AssetKind::Model,
        model: Some(vec![piece("No modelo", Primitive::Cone, &texture)]),
    });
    let image = busy(96, 64);
    let before = project.clone();
    let entity = |project: &Project, name: &str| {
        project
            .scenes
            .iter()
            .flat_map(|scene| &scene.entities)
            .chain(
                project
                    .assets
                    .iter()
                    .filter_map(|a| a.model.as_ref())
                    .flatten(),
            )
            .find(|entity| entity.name == name)
            .unwrap()
            .clone()
    };
    // What a piece shows, as an editable mesh, on the image it has.
    let as_mesh = |project: &Project, name: &str| {
        let mut piece = entity(project, name);
        primitives::convert(&mut piece).unwrap();
        piece.mesh.unwrap()
    };

    // A cut that a piece would lose pixels to is refused, and nothing changes.
    let error = resize::change_texture_canvas(
        &mut project,
        &texture,
        &image,
        [64, 64],
        Anchor::TopLeft,
        false,
    )
    .unwrap_err();
    assert!(
        error.contains("cortaria pixels que a peça mostra"),
        "{error}"
    );
    assert_eq!(project, before);

    let change = resize::change_texture_canvas(
        &mut project,
        &texture,
        &image,
        [128, 100],
        Anchor::Center,
        false,
    )
    .unwrap();
    assert_eq!([change.image.width, change.image.height], [128, 100]);
    assert_eq!(
        change.image,
        image.with_canvas([128, 100], Anchor::Center).unwrap()
    );
    // The shapes became meshes; the mesh was one already.
    assert_eq!(change.converted, ["Forma", "No modelo"]);
    for name in ["Forma", "Malha", "No modelo"] {
        let (old, new) = (as_mesh(&before, name), entity(&project, name));
        assert!(new.primitive.is_none(), "{name}");
        let new = new.mesh.unwrap();
        let points = face_points(&old, [96, 64]);
        assert!(points.len() > 50, "{name}");
        assert_eq!(
            shown(&new, &change.image, &points),
            shown(&old, &image, &points),
            "{name}"
        );
        assert_eq!(new.data().vertices, old.data().vertices, "{name}");
    }
    // A converted shape keeps its size in its vertices, as its first edit would leave it.
    assert_eq!(entity(&project, "Forma").dimensions, [1.; 3]);
    // A 2D figure shows the whole image, and the piece of another texture is not this one's.
    for name in ["Figura", "Outra peça"] {
        assert_eq!(entity(&project, name), entity(&before, name), "{name}");
    }
    validate_project(&project).unwrap();

    // Allowed to lose, the cut goes through for every piece at once.
    let mut cut = before.clone();
    let change =
        resize::change_texture_canvas(&mut cut, &texture, &image, [64, 64], Anchor::TopLeft, true)
            .unwrap();
    assert_eq!(
        change.image,
        image.with_canvas([64, 64], Anchor::TopLeft).unwrap()
    );
    assert_ne!(cut, before);
    // A texture no piece shows only changes its image.
    let mut alone = before.clone();
    let change =
        resize::change_texture_canvas(&mut alone, "ausente", &image, [8, 8], Anchor::Center, false)
            .unwrap();
    assert!(change.converted.is_empty());
    assert_eq!(alone, before);
}

#[test]
fn two_masks_meet_in_the_pixels_they_share() {
    let cube = shape(Primitive::Cube);
    let faces = face_ids(&cube);
    let whole = piece_mask(&cube, [64, 64]).unwrap();
    let one = face_mask(&cube, &faces[..1], [64, 64]).unwrap();
    let two = face_mask(&cube, &faces[..2], [64, 64]).unwrap();
    let mut kept = whole.clone();
    kept.intersect(&one).unwrap();
    assert_eq!(kept, one);
    let mut kept = two.clone();
    kept.intersect(&one).unwrap();
    assert_eq!(kept, one);
    assert!(one.count() < two.count());
    // Nothing in common leaves nothing.
    let mut left = PixelMask::new([8, 8]).unwrap();
    let mut right = left.clone();
    left.insert(1, 1);
    left.insert(2, 2);
    right.insert(2, 2);
    right.insert(3, 3);
    left.intersect(&right).unwrap();
    assert_eq!(left.pixels().collect::<Vec<_>>(), [[2, 2]]);
    left.intersect(&PixelMask::new([8, 8]).unwrap()).unwrap();
    assert!(left.is_empty());
    // A mask of another image has no pixel to compare.
    let error = kept
        .intersect(&PixelMask::new([32, 64]).unwrap())
        .unwrap_err();
    assert!(error.contains("tamanhos diferentes"), "{error}");
    assert_eq!(kept, one);
}

#[test]
fn a_palette_comes_from_the_most_used_opaque_colours() {
    let mut image = PaintImage::new(8, 8, CLEAR).unwrap();
    let translucent = [9, 9, 9, 200];
    let (a, b, c) = ([0, 200, 0, 255], [0, 10, 0, 255], [7, 7, 7, 255]);
    for x in 0..8 {
        image.set_pixel(x, 0, translucent);
        image.set_pixel(x, 1, translucent);
        image.set_pixel(x, 2, if x < 5 { a } else { c });
        image.set_pixel(x, 3, if x < 5 { b } else { CLEAR });
    }
    // The most used first; used as much, the lower colour first. Neither the translucent one,
    // used the most, nor the empty pixels count.
    assert_eq!(palette::from_image(&image, 16), Ok(vec![b, a, c]));
    assert_eq!(palette::from_image(&image, 2), Ok(vec![b, a]));
    assert_eq!(palette::from_image(&image, 1), Ok(vec![b]));
    palette::validate(&palette::from_image(&busy(64, 64), 256).unwrap()).unwrap();
    assert_eq!(palette::from_image(&busy(64, 64), 256).unwrap().len(), 256);
    for limit in [0, 257] {
        let error = palette::from_image(&image, limit).unwrap_err();
        assert!(error.contains("de 1 a 256 cores"), "{error}");
    }
    let error = palette::from_image(&PaintImage::new(4, 4, translucent).unwrap(), 8).unwrap_err();
    assert!(error.contains("não tem pixels opacos"), "{error}");
}

#[test]
fn palette_colours_are_written_as_text_and_checked() {
    assert_eq!(palette::to_hex([255, 136, 0, 255]), "#FF8800");
    assert_eq!(palette::to_hex([1, 2, 3, 4]), "#01020304");
    for (text, color) in [
        ("#FF8800", [255, 136, 0, 255]),
        ("ff8800", [255, 136, 0, 255]),
        (" #Ff880080 ", [255, 136, 0, 128]),
        ("#01020304", [1, 2, 3, 4]),
    ] {
        assert_eq!(palette::from_hex(text), Ok(color), "{text}");
        assert_eq!(palette::from_hex(&palette::to_hex(color)), Ok(color));
    }
    for text in [
        "", "#", "#FFF", "#GG0000", "#FF88001", "vermelho", "#FF 800", "#ÿÿÿ",
    ] {
        let error = palette::from_hex(text).unwrap_err();
        assert!(
            error.contains(text) && error.contains("#RRGGBB ou #RRGGBBAA"),
            "{error}"
        );
    }
    let many: Vec<[u8; 4]> = (0..=256u32)
        .map(|i| [i as u8, (i >> 8) as u8, 0, 255])
        .collect();
    palette::validate(&many[..256]).unwrap();
    let error = palette::validate(&many).unwrap_err();
    assert!(error.contains("até 256 cores; recebeu 257"), "{error}");
    let error = palette::validate(&[RED, BLUE, RED]).unwrap_err();
    assert!(error.contains("#FF0000 aparece mais de uma vez"), "{error}");
    let error = palette::validate(&[RED, [5, 5, 5, 0]]).unwrap_err();
    assert!(
        error.contains("#05050500") && error.contains("totalmente transparente"),
        "{error}"
    );
    palette::validate(&[RED, [255, 0, 0, 254]]).unwrap();
    palette::validate(&[]).unwrap();
}

#[test]
fn the_palette_is_kept_in_the_project_and_left_out_while_empty() {
    let mut project = editing::blank_project("Pintura", SceneKind::ThreeD).unwrap();
    let plain = serde_json::to_string_pretty(&project).unwrap();
    assert!(!plain.contains("palette"));
    project.palette = vec![RED, [0, 128, 255, 128], BLACK];
    validate_project(&project).unwrap();
    let json = serde_json::to_value(&project).unwrap();
    assert_eq!(json["palette"], json!(["#FF0000", "#0080FF80", "#000000"]));
    let loaded: Project = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(loaded, project);

    // Through the project's file, in its order.
    let dir = std::env::temp_dir().join(format!("oxy-paleta-{}", new_id()));
    let file = dir.join(persistence::PROJECT_FILE);
    persistence::save_project(&file, &project).unwrap();
    let saved = persistence::load_project(&file).unwrap();
    assert_eq!(saved.palette, project.palette);
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("\"palette\"")
    );
    // Emptied, the file no longer names it.
    let mut emptied = saved.clone();
    emptied.palette.clear();
    persistence::save_project(&file, &emptied).unwrap();
    assert!(!std::fs::read_to_string(&file).unwrap().contains("palette"));
    std::fs::remove_dir_all(&dir).unwrap();
    project.palette.clear();
    assert_eq!(serde_json::to_string_pretty(&project).unwrap(), plain);

    // A project saved without a palette reads and writes to the same bytes.
    for path in [
        "tests/fixtures/formato-5/project.oxy.json",
        "../../examples/parkour/project.oxy.json",
    ] {
        let text =
            std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
                .unwrap()
                .replace("\r\n", "\n");
        assert!(!text.contains("\"palette\""), "{path}");
        let example = oxy_core::migration::read(text.as_bytes()).unwrap();
        assert!(example.palette.is_empty());
        let written = serde_json::to_string_pretty(&example).unwrap();
        assert!(!written.contains("\"palette\""), "{path}");
        if path.starts_with("..") {
            assert_eq!(written, text, "{path}");
        }
    }

    // What the document refuses.
    let mut bad = json.clone();
    bad["palette"] = json!(["#FF0000", "azul"]);
    let error = serde_json::from_value::<Project>(bad)
        .unwrap_err()
        .to_string();
    assert!(error.contains("\"azul\" não é uma cor"), "{error}");
    let mut bad = json.clone();
    bad["palette"] = json!([[255, 0, 0, 255]]);
    assert!(serde_json::from_value::<Project>(bad).is_err());
    for (colors, expected) in [
        (vec![RED, RED], "mais de uma vez"),
        (vec![CLEAR], "totalmente transparente"),
        (
            (0..300u32)
                .map(|i| [i as u8, (i >> 8) as u8, 1, 255])
                .collect(),
            "até 256 cores",
        ),
    ] {
        let mut broken = project.clone();
        broken.palette = colors;
        let error = validate_project(&broken).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn the_palette_is_set_by_command_and_listed_in_the_summary() {
    let mut project = editing::blank_project("Pintura", SceneKind::ThreeD).unwrap();
    let scene = project.start_scene.clone();
    assert_eq!(query::project_summary(&project)["palette"], json!([]));
    let plain = serde_json::to_string_pretty(&project).unwrap();
    let commands = command::parse(&json!([
        {"op": "set_palette", "colors": ["#ff0000", "0080FF80", " #000000 "]},
    ]))
    .unwrap();
    assert_eq!(commands[0].label(), "Mudar paleta de cores");
    assert_eq!(commands[0].op(), "set_palette");
    let applied = command::apply(&mut project, &scene, &commands).unwrap();
    assert!(applied[0].created.is_empty());
    assert_eq!(project.palette, [RED, [0, 128, 255, 128], BLACK]);
    assert_eq!(
        query::project_summary(&project)["palette"],
        json!(["#FF0000", "#0080FF80", "#000000"])
    );
    // The summary gives the colours as the command takes them, in the person's order.
    let again = json!([{"op": "set_palette", "colors": ["#000000", "#FF0000"]}]);
    command::apply(&mut project, &scene, &command::parse(&again).unwrap()).unwrap();
    assert_eq!(project.palette, [BLACK, RED]);

    // What is refused leaves the project as it was, the rest of the batch too.
    let many: Vec<String> = (0..257u32)
        .map(|i| palette::to_hex([i as u8, (i >> 8) as u8, 0, 255]))
        .collect();
    for (colors, expected) in [
        (
            json!(["#FF0000", "#ff0000ff"]),
            "#FF0000 aparece mais de uma vez",
        ),
        (json!(["#12345600"]), "totalmente transparente"),
        (json!(["#FF0000", "vermelho"]), "\"vermelho\" não é uma cor"),
        (json!(["#FFF"]), "#RRGGBB ou #RRGGBBAA"),
        (json!(many), "até 256 cores; recebeu 257"),
    ] {
        let before = project.clone();
        let batch = json!([
            {"op": "rename_project", "name": "Outro"},
            {"op": "set_palette", "colors": colors},
        ]);
        let error =
            command::apply(&mut project, &scene, &command::parse(&batch).unwrap()).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
        assert_eq!(error.index, 1);
        assert_eq!(project, before);
    }
    // 256 colours fit.
    let full = json!([{"op": "set_palette", "colors": &many[..256]}]);
    command::apply(&mut project, &scene, &command::parse(&full).unwrap()).unwrap();
    assert_eq!(project.palette.len(), 256);
    validate_project(&project).unwrap();

    // An empty list leaves the project without a palette, and its file as it was.
    let clear = json!([{"op": "set_palette", "colors": []}]);
    command::apply(&mut project, &scene, &command::parse(&clear).unwrap()).unwrap();
    assert!(project.palette.is_empty());
    assert_eq!(serde_json::to_string_pretty(&project).unwrap(), plain);

    // A project command: it takes no scene, and the colours are not optional.
    assert!(command::parse(&json!({"op": "set_palette", "colors": [], "scene": scene})).is_err());
    assert!(command::parse(&json!({"op": "set_palette"})).is_err());
    assert!(command::parse(&json!({"op": "set_palette", "colors": [[255, 0, 0, 255]]})).is_err());
}
