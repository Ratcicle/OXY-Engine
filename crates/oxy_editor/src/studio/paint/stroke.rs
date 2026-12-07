//! The stroke of the brush as it runs from frame to frame: where each part of it starts, when
//! a jump on the piece breaks its line, what the keys held at the press ask of it and where a
//! Shift+click draws its line from.
use oxy_core::{
    document::*,
    geometry::selection::Mode,
    painting::{PaintImage, StrokeMask},
};
use oxy_render::PickHit;

/// How far a stroke on a piece may jump on the image, as a fraction of its size, beyond what the
/// motion on the surface explains, and still keep its line. The triangles of a cone are apart on
/// the image and the line between them crosses nothing; a longer jump is another part of the
/// texture, as across a seam, and a line to it would streak over what lies between. Never more
/// than the smaller of the two triangles it joins: the gap beside a triangle of a cone is at most
/// that wide, and the next cell of an atlas is at least the island of either and the gutter away.
const STROKE_JUMP: f32 = 0.1;

/// What the keys held when the button went down ask of the gesture that follows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Gesture {
    /// It began on the image of the texture panel.
    pub(crate) on_panel: bool,
    /// Alt: it picks the colour under the pointer, whatever the tool.
    pub(super) sample: bool,
    /// Shift: its stroke starts as a line from where the last one ended.
    pub(super) line: bool,
    /// Preencher fills once for each press.
    pub(super) filled: bool,
    /// A stroke of the Carimbo: from each pixel it paints to the one it copies, once its first
    /// point says it, and whether it is the stroke that tied them (see `stamp`).
    pub(super) clone: Option<[i64; 2]>,
    pub(super) ties: bool,
}

/// Where the last stroke painted last: a Shift+click draws a line from there.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LineAnchor {
    pub(super) texture: Id,
    /// The size of the image then: on another size the pixel is another place.
    pub(super) size: [u32; 2],
    pub(super) pixel: [f32; 2],
    /// Where that was on the piece, when the stroke ran over the 3D view.
    pub(super) hit: Option<(glam::Vec3, [f32; 2])>,
}

/// What the piece under the pointer says about this frame's part of a stroke, in fractions of
/// the image.
#[derive(Clone, Copy)]
pub(super) struct SurfaceStep {
    /// How far the motion on the surface goes on the image.
    motion: glam::Vec2,
    /// Width and height of the smaller of the triangles the step joins, per axis.
    extent: [f32; 2],
}

impl SurfaceStep {
    /// The step onto `hit` from `last`, the position and the triangle extent the stroke left.
    pub(super) fn onto(hit: &PickHit, last: Option<(glam::Vec3, [f32; 2])>) -> Self {
        let (moved, before) = last.map_or((glam::Vec3::ZERO, hit.uv_extent), |(at, extent)| {
            (hit.position - at, extent)
        });
        Self {
            motion: image_motion(moved, hit.uv_axes),
            extent: [
                hit.uv_extent[0].min(before[0]),
                hit.uv_extent[1].min(before[1]),
            ],
        }
    }
}

/// How far on the image, as a fraction of its size, a motion on a surface whose texture axes are
/// `axes` goes. Solves moved = u * first + v * second in the plane of the two axes.
fn image_motion(moved: glam::Vec3, axes: Option<[glam::Vec3; 2]>) -> glam::Vec2 {
    let Some([first, second]) = axes else {
        return glam::Vec2::ZERO;
    };
    let (aa, ab, bb) = (first.dot(first), first.dot(second), second.dot(second));
    let determinant = aa * bb - ab * ab;
    if determinant <= 1e-6 * aa * bb {
        return glam::Vec2::ZERO;
    }
    let (along_a, along_b) = (moved.dot(first), moved.dot(second));
    glam::Vec2::new(along_a * bb - along_b * ab, along_b * aa - along_a * ab) / determinant
}

/// Whether the jump on the image from `last` to `point`, in pixels of an image of `size`, is one
/// the motion on the surface explains.
fn stroke_continues(last: [f32; 2], point: [f32; 2], step: SurfaceStep, size: [f32; 2]) -> bool {
    (0..2).all(|axis| {
        // One pixel more: both ends of the jump were rounded to pixels.
        let limit = STROKE_JUMP.min(step.extent[axis] + 1. / size[axis]);
        ((point[axis] - last[axis]) / size[axis] - step.motion[axis]).abs() <= limit
    })
}

/// Whether what the last stroke left no longer counts on this frame. The frame of the release
/// still belongs to it, since a click paints there. A new press never does: when a frame runs
/// long, the second of two quick clicks arrives with no idle frame after the first.
pub(super) fn stroke_is_over(input: &egui::InputState) -> bool {
    input.pointer.primary_pressed()
        || !(input.pointer.primary_down() || input.pointer.primary_released())
}

impl crate::studio::Studio {
    /// The stroke is over: what comes next starts a new line over an empty mask.
    pub(crate) fn end_stroke(&mut self) {
        self.last_pixel = None;
        self.last_hit = None;
        self.stroke_mask = None;
        self.gesture = Gesture::default();
    }
    /// What the last stroke painted is no longer on the image, as after an undo or a texture
    /// of another size: the next Shift+click has no line to draw from it.
    pub(crate) fn forget_stroke(&mut self) {
        self.end_stroke();
        self.line_anchor = None;
    }
    /// The button went down over something to paint: the keys held now count for the whole
    /// gesture. Alt picks a colour, and then Shift draws no line.
    pub(crate) fn begin_gesture(&mut self, modifiers: egui::Modifiers, on_panel: bool) {
        self.gesture = Gesture {
            on_panel,
            sample: modifiers.alt,
            line: modifiers.shift && !modifiers.alt,
            ..Default::default()
        };
    }
    /// Shift+click: the first part of this gesture's stroke on the texture `id`, an image of
    /// `size`, starts where the last stroke ended, when that was on the same image. Asked once
    /// for each gesture.
    pub(super) fn arm_line(&mut self, id: &str, size: [u32; 2]) {
        if !std::mem::take(&mut self.gesture.line) || !self.tool.strokes() {
            return;
        }
        if let Some(from) = self.line_from(id, size) {
            self.last_pixel = Some(from);
            self.last_hit = self.line_anchor.as_ref().and_then(|anchor| anchor.hit);
        }
    }
    /// Where a Shift+click on the texture `id`, an image of `size`, would draw its line from.
    pub(crate) fn line_from(&self, id: &str, size: [u32; 2]) -> Option<[f32; 2]> {
        self.line_anchor
            .as_ref()
            .filter(|anchor| anchor.texture == id && anchor.size == size)
            .map(|anchor| anchor.pixel)
    }
    /// X: the colour and the second colour change places.
    pub(crate) fn swap_colors(&mut self) {
        std::mem::swap(&mut self.color, &mut self.second);
    }
    /// Whether Tamanho da textura is open.
    pub(crate) fn resizing(&self) -> bool {
        self.resize.is_some()
    }
    /// Whether painting is held to the selected faces: the lock is on and `selected` has faces.
    pub(super) fn locks_to(&self, selected: &oxy_core::geometry::selection::Selection) -> bool {
        self.options.face_lock && selected.mode == Mode::Face && !selected.ids.is_empty()
    }
    /// Where this frame's part of a stroke on the texture `id` starts, and what the stroke
    /// already painted there. `surface` is what the piece says about the jump, when the stroke
    /// runs over the 3D view.
    pub(super) fn stroke_part_start(
        &mut self,
        id: &str,
        image: &PaintImage,
        point: [f32; 2],
        surface: Option<SurfaceStep>,
    ) -> ([f32; 2], &mut StrokeMask) {
        match &self.stroke_mask {
            Some((owner, mask)) if owner == id && mask.fits(image) => {}
            current => {
                // Another image in the middle of a stroke: the last point was not on this one.
                if current.is_some() {
                    self.last_pixel = None;
                }
                self.stroke_mask = Some((id.to_owned(), StrokeMask::new(image)));
            }
        }
        let size = [image.width as f32, image.height as f32];
        let start = self
            .last_pixel
            .filter(|last| surface.is_none_or(|step| stroke_continues(*last, point, step, size)))
            .unwrap_or(point);
        self.last_pixel = Some(point);
        (start, &mut self.stroke_mask.as_mut().expect("Just made").1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::PaintTool;
    use egui::Pos2;

    const BRUSH: [u8; 4] = [198, 82, 63, 255];
    const SIZE: [f32; 2] = [512., 512.];

    fn piece(primitive: Primitive, segments: u32) -> Scene {
        let mut piece = Entity::new("Peça", Some(primitive));
        piece.segments = segments;
        let mut scene = Scene::new("Pintura", SceneKind::ThreeD);
        scene.entities.push(piece);
        scene
    }
    /// What the piece shows at `point` to a ray going along `direction`.
    fn hit(scene: &Scene, point: glam::Vec3, direction: glam::Vec3) -> PickHit {
        let picker = oxy_render::ScenePicker::new(scene);
        picker.ray(point - direction * 5., direction).unwrap()
    }
    /// Whether a stroke from one hit to the next keeps its line on an image of `size`.
    fn keeps_line_on(from: &PickHit, to: &PickHit, size: [f32; 2]) -> bool {
        let pixel = |hit: &PickHit| [hit.uv[0] * size[0], hit.uv[1] * size[1]];
        let step = SurfaceStep::onto(to, Some((from.position, from.uv_extent)));
        stroke_continues(pixel(from), pixel(to), step, size)
    }
    fn keeps_line(from: &PickHit, to: &PickHit) -> bool {
        keeps_line_on(from, to, SIZE)
    }
    /// Two rays from the front, side by side at `(x ± gap, y)`.
    fn across(scene: &Scene, x: f32, y: f32, gap: f32) -> (PickHit, PickHit) {
        let point = |x: f32| glam::Vec3::new(x, y, 0.);
        (
            hit(scene, point(x - gap), glam::Vec3::NEG_Z),
            hit(scene, point(x + gap), glam::Vec3::NEG_Z),
        )
    }

    #[test]
    fn a_stroke_across_the_seam_of_a_round_piece_breaks() {
        for primitive in [Primitive::Sphere, Primitive::Cylinder, Primitive::Tube] {
            let scene = piece(primitive, 24);
            // The seam is at the front: the first column starts there and the last one ends.
            let (before, after) = across(&scene, 0., 0.1, 0.01);
            assert!(before.uv[0] > 0.9 && after.uv[0] < 0.1, "{primitive:?}");
            assert!(!keeps_line(&before, &after), "{primitive:?}");
            assert!(!keeps_line(&after, &before), "{primitive:?}");
            // Beside the seam the same motion goes straight on, across a column too.
            let (before, after) = across(&scene, 0.13, 0.1, 0.03);
            assert!(keeps_line(&before, &after), "{primitive:?}");
        }
    }

    #[test]
    fn a_stroke_between_the_triangles_of_a_cone_keeps_its_line() {
        let scene = piece(Primitive::Cone, 24);
        let border = (15f32).to_radians().sin();
        for (y, radius) in [(0., 0.25), (0.45, 0.025)] {
            let (before, after) = across(&scene, radius * border, y, 0.001);
            assert!(
                (before.uv[0] - after.uv[0]).abs() > 0.005,
                "they are apart on the image"
            );
            assert!(keeps_line(&before, &after), "at height {y}");
        }
        // And across its seam it breaks, like any other.
        let (before, after) = across(&scene, 0., 0., 0.01);
        assert!(!keeps_line(&before, &after));
    }

    #[test]
    fn a_stroke_between_cells_of_the_cube_atlas_breaks_even_a_short_way_apart() {
        let scene = piece(Primitive::Cube, 8);
        // From the back face onto the left one, at the corner they share.
        let toward_the_corner = glam::Vec3::new(1., 0., 1.).normalize();
        let back = hit(&scene, glam::Vec3::new(-0.49, 0., -0.5), toward_the_corner);
        let left = hit(&scene, glam::Vec3::new(-0.5, 0., -0.49), toward_the_corner);
        assert!(!keeps_line(&back, &left));
        // From the left face onto the top, where the cells are less than 30% apart.
        let down_the_edge = glam::Vec3::new(1., -1., 0.).normalize();
        let left = hit(&scene, glam::Vec3::new(-0.5, 0.49, 0.), down_the_edge);
        let top = hit(&scene, glam::Vec3::new(-0.49, 0.5, 0.), down_the_edge);
        assert!((left.uv[0] - top.uv[0]).abs() < 0.3 && (left.uv[1] - top.uv[1]).abs() < 0.3);
        assert!(!keeps_line(&left, &top));
        // A band of faces that share their edges on the image is continuous.
        let toward_the_edge = glam::Vec3::new(-1., 0., -1.).normalize();
        let front = hit(&scene, glam::Vec3::new(0.49, 0., 0.5), toward_the_edge);
        let right = hit(&scene, glam::Vec3::new(0.5, 0., 0.49), toward_the_edge);
        assert!(keeps_line(&front, &right));
    }

    /// A cube with its top extruded by half a unit, as an expanded copy of a `texture` wide
    /// image leaves it: the walls are in cells of 1/32 or 1/64 of the image, side by side.
    fn cube_with_walls_in_an_atlas(texture: u32) -> Scene {
        use oxy_core::geometry::{
            atlas, operations,
            primitives::{self, Parameters},
            selection::{Mode, Selection},
        };
        let cube = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
        let top = cube
            .data()
            .faces
            .iter()
            .find(|f| {
                f.corners
                    .iter()
                    .all(|c| cube.position(c.vertex).unwrap().y > 0.)
            })
            .unwrap()
            .id;
        let selection = Selection {
            mode: Mode::Face,
            ids: vec![top],
            through: false,
        };
        let extruded = operations::extrude(&cube, &selection, glam::Vec3::Y * 0.5, false).unwrap();
        assert_eq!(extruded.new_faces.len(), 4);
        let allocation =
            atlas::allocate(&extruded.mesh, &extruded.new_faces, [texture, texture], 2).unwrap();
        let mut piece = Entity::new("Peça", None);
        piece.mesh = Some(allocation.mesh);
        let mut scene = Scene::new("Pintura", SceneKind::ThreeD);
        scene.entities.push(piece);
        scene
    }

    #[test]
    fn a_stroke_between_a_small_wall_and_the_big_face_beside_it_breaks() {
        let scene = cube_with_walls_in_an_atlas(512);
        let size = [1024., 1024.];
        let inward = glam::Vec3::Z;
        for x in [-0.45, -0.3, -0.22, 0., 0.3, 0.45] {
            let wall = hit(&scene, glam::Vec3::new(x, 0.51, -0.5), inward);
            let face = hit(&scene, glam::Vec3::new(x, 0.49, -0.5), inward);
            assert!(wall.uv_extent[0] < face.uv_extent[0], "at {x}");
            assert!(!keeps_line_on(&wall, &face, size), "at {x}");
            assert!(!keeps_line_on(&face, &wall, size), "at {x}");
        }
        // The first point of a stroke has no other triangle to go by.
        let face = hit(&scene, glam::Vec3::new(0., 0., -0.5), inward);
        assert_eq!(SurfaceStep::onto(&face, None).extent, face.uv_extent);
    }

    #[test]
    fn a_stroke_between_walls_in_cells_of_an_atlas_breaks() {
        for (texture, pixels) in [(256, 512.), (512, 1024.)] {
            let scene = cube_with_walls_in_an_atlas(texture);
            let size = [pixels, pixels];
            // Around the walls, each pair at the edge they share, both ways.
            let y = 0.75;
            for (first, second) in [
                ((0.49, 0.5), (0.5, 0.49)),
                ((0.5, -0.49), (0.49, -0.5)),
                ((-0.49, -0.5), (-0.5, -0.49)),
                ((-0.5, 0.49), (-0.49, 0.5)),
            ] {
                let toward = |(x, z): (f32, f32)| -glam::Vec3::new(x, 0., z).normalize();
                let at = |(x, z): (f32, f32)| glam::Vec3::new(x, y, z);
                let one = hit(&scene, at(first), toward(first));
                let other = hit(&scene, at(second), toward(second));
                assert!(
                    pixels < 1024. || (one.uv[0] - other.uv[0]).abs() <= STROKE_JUMP,
                    "at 1024 every wall is closer than the absolute limit: {first:?}"
                );
                assert!(!keeps_line_on(&one, &other, size), "{first:?} at {pixels}");
                assert!(!keeps_line_on(&other, &one, size), "{first:?} at {pixels}");
            }
            // Inside one wall the line goes on, across the diagonal of its two triangles.
            let forward = glam::Vec3::NEG_Z;
            let low = hit(&scene, glam::Vec3::new(-0.2, 0.55, 0.5), forward);
            let high = hit(&scene, glam::Vec3::new(0.2, 0.95, 0.5), forward);
            assert!(keeps_line_on(&low, &high, size));
            assert!(keeps_line_on(&high, &low, size));
        }
    }

    #[test]
    fn a_tiny_triangle_keeps_the_line_of_a_stroke_rounded_to_pixels() {
        // Less than a pixel wide: the jump is only the rounding of its two ends.
        let step = SurfaceStep {
            motion: glam::Vec2::ZERO,
            extent: [0.5 / SIZE[0], 0.5 / SIZE[1]],
        };
        assert!(stroke_continues([10.5, 10.5], [11.5, 10.5], step, SIZE));
        assert!(!stroke_continues([10.5, 10.5], [13.5, 10.5], step, SIZE));
    }

    #[test]
    fn a_nearer_part_passing_under_the_pointer_breaks_the_line() {
        // Same chart, but the motion from the far side to the near one does not go that way on
        // the image: the texture coordinates jump against it.
        let u = glam::Vec3::X * 4.;
        let v = glam::Vec3::NEG_Y * 4.;
        let step = SurfaceStep {
            motion: image_motion(glam::Vec3::Z * 3., Some([u, v])),
            extent: [1., 1.],
        };
        assert_eq!(step.motion, glam::Vec2::ZERO);
        assert!(!stroke_continues([0., 0.], [256., 0.], step, SIZE));
    }

    #[test]
    fn the_motion_on_a_surface_reads_along_its_texture_axes() {
        let axes = Some([glam::Vec3::X * 2., glam::Vec3::NEG_Y * 4.]);
        let motion = image_motion(glam::Vec3::new(0.5, -1., 0.), axes);
        assert!(motion.abs_diff_eq(glam::Vec2::new(0.25, 0.25), 1e-6));
        // Sheared axes, as on a triangle whose apex sits between its base corners.
        let axes = Some([glam::Vec3::X, glam::Vec3::new(1., 1., 0.)]);
        let motion = image_motion(glam::Vec3::new(0.5, 0.25, 0.), axes);
        assert!(motion.abs_diff_eq(glam::Vec2::new(0.25, 0.25), 1e-6));
        assert_eq!(image_motion(glam::Vec3::X, None), glam::Vec2::ZERO);
    }

    #[test]
    fn the_mask_belongs_to_one_texture_and_ends_with_the_stroke() {
        let mut image = PaintImage::new(8, 8, [255; 4]).unwrap();
        let mut studio = crate::studio::Studio::default();
        let at = [3.5, 3.5];
        let (start, mask) = studio.stroke_part_start("a", &image, at, None);
        assert_eq!(start, at);
        assert!(image.stroke_part(mask, start, at, 1., BRUSH));
        // The same stroke does not paint the same pixels twice.
        let (start, mask) = studio.stroke_part_start("a", &image, at, None);
        assert_eq!(start, at);
        assert!(!image.stroke_part(mask, start, at, 1., [1, 2, 3, 255]));
        // Another texture of the same size starts over, away from the last point.
        let other = [6.5, 6.5];
        let (start, mask) = studio.stroke_part_start("b", &image, other, None);
        assert_eq!(start, other);
        assert!(image.stroke_part(mask, at, at, 1., [1, 2, 3, 255]));
        // And so does the next stroke, say after undoing the one still under the pointer.
        studio.end_stroke();
        let (start, mask) = studio.stroke_part_start("b", &image, at, None);
        assert_eq!(start, at);
        assert!(image.stroke_part(mask, at, at, 1., BRUSH));
    }

    #[test]
    fn a_new_press_ends_the_last_stroke_even_with_no_idle_frame_after_it() {
        let ctx = egui::Context::default();
        let frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut over = false;
            let _ = ctx.run(input, |ctx| over = ctx.input(stroke_is_over));
            over
        };
        let at = Pos2::new(10., 10.);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(frame(vec![egui::Event::PointerMoved(at)]), "idle");
        assert!(frame(vec![button(true)]), "the first press");
        assert!(!frame(Vec::new()), "the stroke goes on");
        assert!(!frame(vec![button(false)]), "a click paints on the release");
        assert!(frame(vec![button(true)]), "the next press, right after");
        assert!(!frame(vec![button(false)]), "and its release");
        assert!(frame(Vec::new()), "idle again");
        assert!(frame(vec![button(true), button(false)]), "all in one frame");
    }

    #[test]
    fn a_shift_click_starts_its_line_where_the_last_stroke_ended() {
        use egui::Modifiers;
        let size = [8, 8];
        let on_piece = Some((glam::Vec3::X, [0.5, 0.5]));
        let mut studio = crate::studio::Studio::default();
        // Nothing painted yet: the click is the start of a stroke like any other.
        studio.begin_gesture(Modifiers::SHIFT, true);
        studio.arm_line("a", size);
        assert_eq!(studio.last_pixel, None);
        studio.line_anchor = Some(LineAnchor {
            texture: "a".into(),
            size,
            pixel: [2.5, 3.5],
            hit: on_piece,
        });
        assert_eq!(studio.line_from("a", size), Some([2.5, 3.5]));
        // Another texture, or the same one in another size, has no such pixel.
        assert_eq!(studio.line_from("b", size), None);
        assert_eq!(studio.line_from("a", [16, 8]), None);
        // Without Shift the click starts where it lands.
        studio.begin_gesture(Modifiers::NONE, true);
        studio.arm_line("a", size);
        assert_eq!(studio.last_pixel, None);
        studio.begin_gesture(Modifiers::SHIFT, false);
        assert!(!studio.gesture.on_panel);
        studio.arm_line("a", size);
        assert_eq!(studio.last_pixel, Some([2.5, 3.5]));
        assert_eq!(studio.last_hit, on_piece);
        // Once for each gesture: the drag after the click goes on from the pointer.
        studio.last_pixel = None;
        studio.arm_line("a", size);
        assert_eq!(studio.last_pixel, None);
        // With Alt the click picks a colour, and draws no line.
        studio.begin_gesture(Modifiers::SHIFT | Modifiers::ALT, true);
        assert!(studio.gesture.sample && !studio.gesture.line);
        // Preencher draws no line either.
        studio.tool = PaintTool::Fill;
        studio.begin_gesture(Modifiers::SHIFT, true);
        studio.arm_line("a", size);
        assert_eq!(studio.last_pixel, None);
        // The end of a stroke keeps the place for the next line; an undo takes it away.
        studio.end_stroke();
        assert_eq!(studio.gesture, Gesture::default());
        assert!(studio.line_anchor.is_some());
        studio.forget_stroke();
        assert!(studio.line_anchor.is_none());
    }

    #[test]
    fn the_line_of_a_shift_click_is_the_one_the_core_draws() {
        use oxy_core::painting::Brush;
        let brush = Brush::new(1.);
        let (from, to) = ([2.5, 3.5], [12.5, 9.5]);
        let mut image = PaintImage::new(16, 16, [255; 4]).unwrap();
        let mut studio = crate::studio::Studio::default();
        let (start, mask) = studio.stroke_part_start("a", &image, from, None);
        image
            .stroke_part_with(mask, start, from, &brush, BRUSH, None)
            .unwrap();
        studio.line_anchor = Some(LineAnchor {
            texture: "a".into(),
            size: [16, 16],
            pixel: from,
            hit: None,
        });
        studio.end_stroke();
        studio.begin_gesture(egui::Modifiers::SHIFT, true);
        studio.arm_line("a", [16, 16]);
        let (start, mask) = studio.stroke_part_start("a", &image, to, None);
        assert_eq!(start, from);
        image
            .stroke_part_with(mask, start, to, &brush, BRUSH, None)
            .unwrap();
        let mut expected = PaintImage::new(16, 16, [255; 4]).unwrap();
        expected.line([2, 3], [12, 9], &brush, BRUSH, None).unwrap();
        assert_eq!(image, expected);

        // On the piece the line needs a surface that explains the jump: with none, the click
        // starts a stroke of its own.
        let apart = SurfaceStep {
            motion: glam::Vec2::ZERO,
            extent: [0.01, 0.01],
        };
        studio.end_stroke();
        studio.begin_gesture(egui::Modifiers::SHIFT, false);
        studio.arm_line("a", [16, 16]);
        let (start, _) = studio.stroke_part_start("a", &image, to, Some(apart));
        assert_eq!(start, to);
    }

    #[test]
    fn x_swaps_the_two_colours() {
        let mut studio = crate::studio::Studio::default();
        let (color, second) = (studio.color, studio.second);
        assert_ne!(color, second);
        studio.swap_colors();
        assert_eq!((studio.color, studio.second), (second, color));
        studio.swap_colors();
        assert_eq!((studio.color, studio.second), (color, second));
    }

    #[test]
    fn the_lock_holds_painting_only_while_faces_are_selected() {
        use oxy_core::geometry::selection::Selection;
        let faces = |ids: &[u32], mode| Selection {
            mode,
            ids: ids.to_vec(),
            through: false,
        };
        let mut studio = crate::studio::Studio::default();
        assert!(
            !studio.locks_to(&faces(&[1, 2], Mode::Face)),
            "off at first"
        );
        studio.options.face_lock = true;
        assert!(studio.locks_to(&faces(&[1, 2], Mode::Face)));
        // With no face selected it paints as usual; edges and vertices are not faces.
        assert!(!studio.locks_to(&faces(&[], Mode::Face)));
        assert!(!studio.locks_to(&faces(&[1], Mode::Edge)));
        assert!(!studio.locks_to(&faces(&[1], Mode::Object)));
    }
}
