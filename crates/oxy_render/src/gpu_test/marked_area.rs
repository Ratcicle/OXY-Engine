//! The area marked on the texture of a piece, as the piece shows it, read back from the GPU.
use super::*;
use crate::offscreen::headless_state;
use oxy_core::painting::PixelBox;

const SIZE: [u32; 2] = [320, 240];
const SIDE: u32 = 16;
const TEXTURE: &str = "pintada";

/// Every pixel of another colour, all of them far from black.
fn painted() -> Vec<u8> {
    let at = |x: u32, y: u32| [90 + 10 * x as u8, 90 + 10 * y as u8, 200, 255];
    (0..SIDE * SIDE)
        .flat_map(|i| at(i % SIDE, i / SIDE))
        .collect()
}

struct Bench {
    rs: RenderState,
    renderer: Renderer,
    project: Project,
    camera: CameraState,
}

impl Bench {
    /// Two pieces side by side with the same texture. The first is the marked one.
    fn new(kind: SceneKind) -> Self {
        let rs = headless_state().expect("Native WGPU adapter");
        let mut renderer = Renderer::new(&rs);
        renderer.show_grid = false;
        let mut project = Project::new("Área");
        let scene = &mut project.scenes[0];
        scene.kind = kind;
        for (id, x) in [("marcada", -0.75), ("outra", 0.75)] {
            let shape = match kind {
                SceneKind::TwoD => Primitive::Rectangle,
                SceneKind::ThreeD => Primitive::Cube,
            };
            let mut piece = Entity::new(id, Some(shape));
            piece.id = id.into();
            piece.dimensions = [1.; 3];
            piece.transform.position = [x, 0., 0.];
            piece.material.color = [1.; 4];
            piece.material.texture = Some(TEXTURE.into());
            scene.entities.push(piece);
        }
        let mut camera = CameraState::for_scene(scene);
        camera.target = Vec3::ZERO;
        camera.distance = 3.;
        // In 2D, 6 points to each pixel of the image: no point falls between two of them.
        camera.orthographic_size = 1.25;
        let mut bench = Self {
            rs,
            renderer,
            project,
            camera,
        };
        bench.paint(&painted());
        bench
    }
    fn paint(&mut self, pixels: &[u8]) {
        for nearest in [true, false] {
            self.renderer
                .set_texture_pixels(&self.rs, TEXTURE, SIDE, SIDE, pixels, nearest)
                .unwrap();
        }
    }
    fn shot(&mut self, display: Display, area: Option<PixelBox>) -> Vec<u8> {
        self.renderer.display = display;
        self.renderer.marked_area = area.map(|pixels| MarkedArea {
            piece: "marcada".into(),
            pixels,
        });
        self.renderer.render(
            &self.rs,
            &self.project,
            &self.project.scenes[0],
            Path::new(""),
            &self.camera,
            SIZE,
            None,
            false,
        );
        self.renderer.display = Display::default();
        self.renderer.marked_area = None;
        read_pixels(&self.renderer, &self.rs)
    }
    /// `marked` is `plain` but for the marked piece, 35% darker past `area`. Both sides of the
    /// area have to show. `bare` is `plain` without the edges: there the face the ray finds is
    /// the one drawn. Under their edges the faces are drawn a little farther, the more the more
    /// they slope, and at the far rim of a face a hidden one of the same piece may win a pixel;
    /// what is darker there is told by the pixel of the image it shows, read in its colour.
    fn compare(&self, what: &str, [bare, plain, marked]: [&[u8]; 3], area: PixelBox) {
        let (mut inside, mut outside, mut wrong, mut hidden) = (0, 0, 0, 0);
        for y in 0..SIZE[1] {
            for x in 0..SIZE[0] {
                let index = (y * SIZE[0] + x) as usize * 4;
                let (before, now) = (&plain[index..index + 4], &marked[index..index + 4]);
                let at = [x as f32 + 0.5, y as f32 + 0.5];
                let hit = pick(&self.project.scenes[0], &self.camera, SIZE, at);
                let Some(hit) = hit.filter(|hit| hit.entity == "marcada") else {
                    wrong += usize::from(before != now);
                    continue;
                };
                // An edge drawn over the piece keeps its colour.
                if before[..3] == theme::STUDIO_EDGE.to_array()[..3] {
                    assert_eq!(before, now, "{what}");
                    continue;
                }
                let (place, doubt) = if before == &bare[index..index + 4] {
                    // The ray and the triangle may round the line between two pixels apart.
                    (hit.uv.map(|uv| uv.clamp(0., 1.) * SIDE as f32), 0.02)
                } else {
                    hidden += 1;
                    // `painted` backwards, under the light the blue tells. The bytes round it
                    // by less than a third of a pixel: between two pixels it tells neither.
                    let light = f32::from(before[2]) / 200.;
                    let pixel = |c: u8| (f32::from(c) / light - 90.) / 10. + 0.5;
                    ([pixel(before[0]), pixel(before[1])], 0.15)
                };
                if place.iter().any(|v| (v - v.round()).abs() < doubt) {
                    continue;
                }
                let [u, v] = place.map(|v| v as u32);
                let right = if area.contains(u, v) {
                    inside += 1;
                    before == now
                } else {
                    outside += 1;
                    let mut darker = before[..3].iter().zip(now);
                    darker.all(|(before, now)| {
                        (f32::from(*before) * 0.65 - f32::from(*now)).abs() <= 1.
                    })
                };
                wrong += usize::from(!right);
            }
        }
        assert!(inside > 200 && outside > 200, "{what}: {inside}, {outside}");
        assert!(
            hidden * 50 < inside + outside,
            "{what}: {hidden} pixels of hidden faces"
        );
        // The outline of a piece, where the ray and the triangle may disagree.
        assert!(
            wrong * 100 < inside + outside,
            "{what}: {wrong} of {inside} inside and {outside} outside"
        );
    }
}

#[test]
#[ignore = "Requires a native WGPU adapter; run explicitly for graphics validation"]
fn native_gpu_a_piece_is_darker_past_the_marked_area() {
    let output = oxy_core::qa::output_dir("estudio/pacote-3");
    std::fs::create_dir_all(&output).unwrap();
    let edges = Display {
        edges: true,
        ..Default::default()
    };
    for kind in [SceneKind::ThreeD, SceneKind::TwoD] {
        let mut bench = Bench::new(kind);
        let area = PixelBox::new([3, 2], [12, 13]);
        for nearest in [true, false] {
            for piece in &mut bench.project.scenes[0].entities {
                piece.material.nearest = nearest;
            }
            let bare = bench.shot(Display::default(), None);
            for display in [Display::default(), edges] {
                let what = format!("{kind:?}, {display:?}, nearest {nearest}");
                let plain = bench.shot(display, None);
                assert_eq!(bench.renderer.stats().marked_draws, 0);
                let marked = bench.shot(display, Some(area));
                assert_eq!(bench.renderer.stats().marked_draws, 1);
                image::save_buffer(
                    output.join(format!(
                        "gpu-area-{kind:?}-{}-{}.png",
                        if nearest { "pixels" } else { "suave" },
                        if display.edges { "arestas" } else { "textura" },
                    )),
                    &marked,
                    SIZE[0],
                    SIZE[1],
                    image::ColorType::Rgba8,
                )
                .unwrap();
                bench.compare(&what, [&bare, &plain, &marked], area);
                // The area moves with no texture sent again.
                let before = bench.renderer.stats();
                let moved = PixelBox::new([0, 0], [7, 15]);
                let shot = bench.shot(display, Some(moved));
                bench.compare(&what, [&bare, &plain, &shot], moved);
                let after = bench.renderer.stats();
                assert_eq!(after.texture_uploads, before.texture_uploads);
                assert_eq!(after.uniform_uploads, before.uniform_uploads + 1);
                assert_eq!(after.buffer_allocations, before.buffer_allocations);
                // All of the image is nothing to darken, and without an area nothing is left.
                let all = bench.shot(display, Some(PixelBox::image([SIDE; 2])));
                assert!(all == plain, "{what}: the whole image");
                assert!(bench.shot(display, None) == plain, "{what}: no area");
            }
        }
        // No texture shows there.
        for mode in [DisplayMode::Solid, DisplayMode::Wireframe] {
            let display = Display { mode, edges: false };
            let plain = bench.shot(display, None);
            assert!(bench.shot(display, Some(area)) == plain, "{mode:?}");
        }
        // What is transparent stays so: there is nothing of the piece to darken.
        let mut holes = painted();
        for (i, pixel) in holes.chunks_exact_mut(4).enumerate() {
            if !area.contains(i as u32 % SIDE, i as u32 / SIDE) {
                pixel.fill(0);
            }
        }
        bench.paint(&holes);
        for piece in &mut bench.project.scenes[0].entities {
            piece.material.nearest = true;
        }
        let plain = bench.shot(Display::default(), None);
        let marked = bench.shot(Display::default(), Some(area));
        let differ = plain
            .chunks_exact(4)
            .zip(marked.chunks_exact(4))
            .filter(|(a, b)| a != b);
        // The sampler and the shader may round the border of a pixel apart.
        assert!(differ.count() < 20, "{kind:?}");
        assert!(bench.renderer.take_errors().is_empty());
    }
}
