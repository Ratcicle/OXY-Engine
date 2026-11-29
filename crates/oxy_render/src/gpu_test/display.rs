//! The display modes of an editor view, the edges over the pieces and the reference picture,
//! read back from the GPU.
use super::*;
use crate::offscreen::headless_state;

const SIZE: [u32; 2] = [320, 240];
const STAGE: egui::Color32 = egui::Color32::from_rgb(46, 46, 50);

fn exactly(pixel: &[u8], color: egui::Color32) -> bool {
    pixel[..3] == color.to_array()[..3]
}
fn count(pixels: &[u8], test: impl Fn(&[u8]) -> bool) -> usize {
    pixels.chunks_exact(4).filter(|p| test(p)).count()
}
/// The pixel `camera` shows the world point `at` in.
fn pixel_at<'a>(pixels: &'a [u8], camera: &CameraState, at: Vec3) -> &'a [u8] {
    let [x, y] = camera.world_to_screen(at, SIZE).unwrap();
    let index = (y as usize * SIZE[0] as usize + x as usize) * 4;
    &pixels[index..index + 4]
}

#[test]
#[ignore = "Requires a native WGPU adapter; run explicitly for graphics validation"]
fn native_gpu_display_modes_edges_and_reference() {
    let rs = headless_state().expect("Native WGPU adapter");
    let mut renderer = Renderer::new(&rs);
    renderer.show_grid = false;
    renderer.set_background_override(Some(BackgroundOverride {
        color: Some(STAGE),
        grid: STAGE,
    }));
    let mut project = Project::new("Exibição");
    project.scenes[0].kind = SceneKind::ThreeD;
    let mut piece = Entity::new("Peça", Some(Primitive::Cube));
    piece.material.color = [0.9, 0.1, 0.1, 1.];
    project.scenes[0].entities = vec![piece];
    let mut camera = CameraState::for_scene(&project.scenes[0]);
    camera.target = Vec3::ZERO;
    camera.distance = 3.;
    let output = oxy_core::qa::output_dir("estudio/pacote-2-exibicao");
    std::fs::create_dir_all(&output).unwrap();
    let shot = |renderer: &mut Renderer,
                camera: &CameraState,
                display: Display,
                reference: Option<ReferencePlane>,
                name: &str| {
        renderer.display = display;
        renderer.reference = reference;
        renderer.render(
            &rs,
            &project,
            &project.scenes[0],
            Path::new(""),
            camera,
            SIZE,
            None,
            false,
        );
        renderer.display = Display::default();
        renderer.reference = None;
        let pixels = read_pixels(renderer, &rs);
        image::save_buffer(
            output.join(name),
            &pixels,
            SIZE[0],
            SIZE[1],
            image::ColorType::Rgba8,
        )
        .unwrap();
        pixels
    };
    let mode = |mode, edges| Display { mode, edges };
    // Saturating: a light pixel plus 60 would wrap around a byte and pass for red.
    let red = |p: &[u8]| p[0] > p[1].saturating_add(60) && p[0] > p[2].saturating_add(60);
    let grey = |p: &[u8]| p[0].abs_diff(p[1]) < 8 && p[1].abs_diff(p[2]) < 8 && p[0] > 60;
    let edge = |p: &[u8]| exactly(p, theme::STUDIO_EDGE);
    let wire = |p: &[u8]| exactly(p, theme::STUDIO_WIRE);
    let stage = |p: &[u8]| exactly(p, STAGE);

    // Textura: the material, and no trace of the other modes.
    let textured = shot(
        &mut renderer,
        &camera,
        Display::default(),
        None,
        "gpu-texture.png",
    );
    let filled = count(&textured, red);
    assert!(filled > 2000, "{filled}");
    assert_eq!(count(&textured, grey), 0);
    assert_eq!(count(&textured, stage), textured.len() / 4 - filled);
    let plain = renderer.stats();
    assert_eq!((plain.edge_uploads, plain.draw_calls), (0, 1));

    // Sólido: the same silhouette in shaded grey.
    let solid = shot(
        &mut renderer,
        &camera,
        mode(DisplayMode::Solid, false),
        None,
        "gpu-solid.png",
    );
    assert_eq!(count(&solid, red), 0);
    assert_eq!(count(&solid, grey), filled);
    let mut shades: Vec<u8> = solid
        .chunks_exact(4)
        .filter(|p| grey(p))
        .map(|p| p[0])
        .collect();
    shades.sort_unstable();
    shades.dedup();
    assert!(shades.len() >= 3, "three faces, three shades: {shades:?}");
    assert_eq!(renderer.stats().edge_uploads, 0);

    // Arestas sobre a peça: dark lines on the faces, hidden where the piece hides them.
    let over = shot(
        &mut renderer,
        &camera,
        mode(DisplayMode::Solid, true),
        None,
        "gpu-solid-edges.png",
    );
    let shown = count(&over, edge);
    assert!(shown > 150, "{shown}");
    assert!(count(&over, grey) > filled / 2);
    assert_eq!(count(&over, wire), 0);
    let stats = renderer.stats();
    assert_eq!(stats.edge_uploads, 1);
    assert_eq!(stats.draw_calls, 2, "the faces and their edges");
    let painted = shot(
        &mut renderer,
        &camera,
        mode(DisplayMode::Textured, true),
        None,
        "gpu-texture-edges.png",
    );
    assert_eq!(
        count(&painted, edge),
        shown,
        "the same edges on the painting"
    );
    assert!(count(&painted, red) > filled / 2);
    // The same topology again: its edges come from the cache.
    assert_eq!(renderer.stats().edge_uploads, 1);
    assert_eq!(
        renderer.stats().buffer_allocations,
        stats.buffer_allocations
    );

    // Aramado: the edges alone, the far ones too.
    let wired = shot(
        &mut renderer,
        &camera,
        mode(DisplayMode::Wireframe, false),
        None,
        "gpu-wire.png",
    );
    assert_eq!(
        count(&wired, red) + count(&wired, grey),
        count(&wired, wire)
    );
    assert!(
        count(&wired, wire) > shown,
        "all twelve edges: {} against {shown}",
        count(&wired, wire)
    );
    assert_eq!(
        count(&wired, stage),
        wired.len() / 4 - count(&wired, wire),
        "nothing but the stage between the lines"
    );
    let stats = renderer.stats();
    assert_eq!((stats.edge_uploads, stats.draw_calls), (1, 1));
    assert_eq!(stats.triangles, 0);

    // Straight on, the diagonal of the front face would cross the middle of the view.
    camera.apply_view(CameraView::Front);
    let front = shot(
        &mut renderer,
        &camera,
        mode(DisplayMode::Solid, true),
        None,
        "gpu-front-edges.png",
    );
    assert!(grey(pixel_at(&front, &camera, Vec3::ZERO)));
    assert!(grey(pixel_at(&front, &camera, Vec3::new(0.2, 0.2, 0.))));
    assert!(grey(pixel_at(&front, &camera, Vec3::new(-0.3, 0.3, 0.))));
    assert!(count(&front, edge) > 100);

    // A reference picture: four colours, one in each corner.
    let (green, blue, yellow, white) = (
        [0, 200, 0, 255],
        [0, 0, 255, 255],
        [255, 220, 0, 255],
        [255, 255, 255, 255],
    );
    let picture = [green, blue, yellow, white].concat();
    renderer
        .set_reference_image(&rs, 1, 2, 2, &picture)
        .unwrap();
    assert!(
        renderer
            .set_reference_image(&rs, 2, 2, 2, &picture[..12])
            .is_err()
    );
    // In front of the piece in the world, and still behind it on the screen.
    let plane = |image, opacity| {
        ReferencePlane::facing(
            image,
            [2, 2],
            CameraView::Front,
            Vec3::new(0., 0., 2.),
            2.4,
            opacity,
        )
    };
    let bare = shot(
        &mut renderer,
        &camera,
        Display::default(),
        None,
        "gpu-front.png",
    );
    let with = shot(
        &mut renderer,
        &camera,
        Display::default(),
        Some(plane(1, 1.)),
        "gpu-reference.png",
    );
    assert!(
        red(pixel_at(&with, &camera, Vec3::ZERO)),
        "behind the piece"
    );
    for (corner, color) in [
        (Vec3::new(-1., 1., 0.), green),
        (Vec3::new(1., 1., 0.), blue),
        (Vec3::new(-1., -1., 0.), yellow),
        (Vec3::new(1., -1., 0.), white),
    ] {
        let pixel = pixel_at(&with, &camera, corner);
        assert!(
            pixel.iter().zip(color).all(|(a, b)| a.abs_diff(b) <= 2),
            "{corner}: {pixel:?}"
        );
    }
    assert!(stage(pixel_at(&with, &camera, Vec3::new(1.6, 0., 0.))));
    assert_eq!(renderer.stats().draw_calls, 2, "the picture and the piece");
    // Half as strong: half way to the stage.
    let half = shot(
        &mut renderer,
        &camera,
        Display::default(),
        Some(plane(1, 0.5)),
        "gpu-reference-half.png",
    );
    let pixel = pixel_at(&half, &camera, Vec3::new(1., 1., 0.));
    for (channel, (picture, behind)) in pixel.iter().zip(blue.iter().zip(STAGE.to_array())) {
        let expected = (u16::from(*picture) + u16::from(behind)) / 2;
        assert!(
            u16::from(*channel).abs_diff(expected) <= 2,
            "{pixel:?} against {expected}"
        );
    }
    // Through the wireframe the whole picture shows, the lines over it.
    let traced = shot(
        &mut renderer,
        &camera,
        mode(DisplayMode::Wireframe, false),
        Some(plane(1, 1.)),
        "gpu-reference-wire.png",
    );
    assert!(!red(pixel_at(&traced, &camera, Vec3::new(0.2, 0.2, 0.))));
    assert!(!stage(pixel_at(&traced, &camera, Vec3::new(0.2, 0.2, 0.))));
    assert!(count(&traced, wire) > 100);
    // A picture that was never given, or was dropped, draws nothing.
    let missing = shot(
        &mut renderer,
        &camera,
        Display::default(),
        Some(plane(9, 1.)),
        "gpu-reference-missing.png",
    );
    assert_eq!(missing, bare);
    renderer.forget_reference_image(1);
    let dropped = shot(
        &mut renderer,
        &camera,
        Display::default(),
        Some(plane(1, 1.)),
        "gpu-reference-dropped.png",
    );
    assert_eq!(dropped, bare);

    // A preview beside a view in another mode keeps the scene as the game draws it.
    renderer.display = mode(DisplayMode::Wireframe, true);
    renderer.render_preview(
        &rs,
        &project,
        &project.scenes[0],
        Path::new(""),
        &camera,
        SIZE,
    );
    assert_eq!(renderer.display, mode(DisplayMode::Wireframe, true));
    assert!(renderer.stats().triangles > 0);
    renderer.display = Display::default();
    renderer.close_preview(&rs);
    println!("Display evidence: {}", output.display());
    assert!(renderer.take_errors().is_empty());
}
