use super::*;
use oxy_core::geometry::{
    EditableMesh, primitives,
    selection::{Mode, Selection},
};

fn adapter() -> RenderState {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter =
        block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
    println!("Native component overlay adapter: {:?}", adapter.get_info());
    let (device, queue) =
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let renderer =
        egui_wgpu::Renderer::new(&device, wgpu::TextureFormat::Rgba8Unorm, Default::default());
    RenderState {
        adapter,
        available_adapters: vec![],
        device,
        queue,
        target_format: wgpu::TextureFormat::Rgba8Unorm,
        renderer: Arc::new(egui::epaint::mutex::RwLock::new(renderer)),
    }
}
fn save(pixels: &[u8], name: &str) {
    let path = oxy_core::qa::output_dir("v0.2.1/m5").join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    image::save_buffer(path, pixels, 512, 384, image::ColorType::Rgba8).unwrap();
}
fn maximum_delta(base: &[u8], painted: &[u8]) -> u8 {
    (170..210)
        .flat_map(|y| (235..275).map(move |x| ((y * 512 + x) * 4) as usize))
        .map(|i| painted[i].saturating_sub(base[i]))
        .max()
        .unwrap()
}
#[test]
#[ignore = "Native WGPU component overlay proof, including depth, hidden highlights and cache uploads"]
fn native_gpu_component_overlay_depth_and_cache() {
    let rs = adapter();
    let mut renderer = Renderer::new(&rs);
    renderer.show_grid = false;
    let mut project = Project::new("Componentes");
    project.scenes[0].kind = SceneKind::ThreeD;
    let mesh = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
    let front = mesh
        .data()
        .faces
        .iter()
        .find(|f| {
            f.corners
                .iter()
                .all(|c| mesh.position(c.vertex).unwrap().z > 0.49)
        })
        .unwrap()
        .id;
    let back = mesh
        .data()
        .faces
        .iter()
        .find(|f| {
            f.corners
                .iter()
                .all(|c| mesh.position(c.vertex).unwrap().z < -0.49)
        })
        .unwrap()
        .id;
    let mut entity = Entity::new("Cubo", None);
    entity.mesh = Some(mesh.clone());
    entity.material.color = [0.18, 0.2, 0.22, 1.];
    let id = entity.id.clone();
    project.scenes[0].entities = vec![entity];
    let mut camera = CameraState::for_scene(&project.scenes[0]);
    camera.target = Vec3::ZERO;
    camera.yaw = 0.;
    camera.pitch = 0.;
    camera.distance = 3.;
    let render = |renderer: &mut Renderer, p: &Project, c: &CameraState| {
        renderer.render(
            &rs,
            p,
            &p.scenes[0],
            Path::new(""),
            c,
            [512, 384],
            Some(id.clone()),
            false,
        );
    };
    render(&mut renderer, &project, &camera);
    let base = read_pixels(&renderer, &rs);
    let mut selection = Selection {
        mode: Mode::Face,
        ids: vec![front],
        through: false,
    };
    renderer.draw_mesh_components(&rs, &mesh, Mat4::IDENTITY, &camera, 1., &selection, false);
    let visible = read_pixels(&renderer, &rs);
    save(&visible, "components-visible-3d.png");
    render(&mut renderer, &project, &camera);
    selection.ids = vec![back];
    renderer.draw_mesh_components(&rs, &mesh, Mat4::IDENTITY, &camera, 1., &selection, false);
    let hidden = read_pixels(&renderer, &rs);
    save(&hidden, "components-hidden-3d.png");
    assert!(
        maximum_delta(&base, &visible) > maximum_delta(&base, &hidden) + 20,
        "Hidden selection must remain visibly attenuated"
    );
    assert!(
        maximum_delta(&base, &hidden) > 5,
        "Hidden selected surfaces must not disappear"
    );
    let before = renderer.stats();
    for step in 0..4 {
        camera.orbit([step as f32, 0.5]);
        render(&mut renderer, &project, &camera);
        renderer.draw_mesh_components(&rs, &mesh, Mat4::IDENTITY, &camera, 1., &selection, false);
    }
    let after = renderer.stats();
    assert_eq!(before.mesh_uploads, after.mesh_uploads);
    assert_eq!(before.component_mesh_uploads, after.component_mesh_uploads);
    assert_eq!(
        before.component_selection_uploads,
        after.component_selection_uploads
    );
    selection.mode = Mode::Vertex;
    selection.ids = mesh.data().vertices.iter().map(|v| v.id).collect();
    render(&mut renderer, &project, &camera);
    renderer.draw_mesh_components(&rs, &mesh, Mat4::IDENTITY, &camera, 1.6, &selection, true);
    save(
        &read_pixels(&renderer, &rs),
        "components-vertices-through-3d.png",
    );
    assert_eq!(
        before.component_mesh_uploads,
        renderer.stats().component_mesh_uploads
    );
    let mut occluder = Entity::new("Oclusor", Some(Primitive::Cube));
    occluder.transform.position = [0., 0., 1.];
    occluder.dimensions = [0.65, 0.65, 0.1];
    occluder.material.color = [0.05, 0.5, 0.1, 1.];
    project.scenes[0].entities.push(occluder);
    camera.yaw = 0.;
    camera.pitch = 0.;
    selection.mode = Mode::Face;
    selection.ids = vec![front];
    render(&mut renderer, &project, &camera);
    let covered_base = read_pixels(&renderer, &rs);
    renderer.draw_mesh_components(&rs, &mesh, Mat4::IDENTITY, &camera, 1., &selection, false);
    let covered = read_pixels(&renderer, &rs);
    save(&covered, "components-current-occluder-3d.png");
    assert!(
        maximum_delta(&covered_base, &covered) < maximum_delta(&base, &visible),
        "New current-frame occluder must hide the selected cap"
    );
    assert_eq!(
        before.component_mesh_uploads,
        renderer.stats().component_mesh_uploads
    );

    // In 2D depth comes from a private layer-ordered replay, never from geometric Z.
    project.scenes[0].kind = SceneKind::TwoD;
    let rectangle = primitives::generate(Primitive::Rectangle, 8, Default::default()).unwrap();
    project.scenes[0].entities[0].mesh = Some(rectangle.clone());
    project.scenes[0].entities[0].layer = 0;
    project.scenes[0].entities[1].primitive = Some(Primitive::Rectangle);
    project.scenes[0].entities[1].transform.position = [0., 0., -2.];
    project.scenes[0].entities[1].layer = 1;
    camera = CameraState::for_scene(&project.scenes[0]);
    camera.orthographic_size = 1.;
    selection.ids = vec![rectangle.data().faces[0].id];
    render(&mut renderer, &project, &camera);
    let before_overlay = read_pixels(&renderer, &rs);
    renderer.draw_mesh_components(
        &rs,
        &rectangle,
        Mat4::IDENTITY,
        &camera,
        1.,
        &selection,
        false,
    );
    let layer_hidden = read_pixels(&renderer, &rs);
    save(&layer_hidden, "components-layer-2d.png");
    project.scenes[0].entities[1].layer = -1;
    render(&mut renderer, &project, &camera);
    let before_visible = read_pixels(&renderer, &rs);
    renderer.draw_mesh_components(
        &rs,
        &rectangle,
        Mat4::IDENTITY,
        &camera,
        1.,
        &selection,
        false,
    );
    let layer_visible = read_pixels(&renderer, &rs);
    assert!(
        maximum_delta(&before_visible, &layer_visible)
            > maximum_delta(&before_overlay, &layer_hidden) + 20
    );
    // Flattening 2D depth for layer order must not resurrect geometry outside the camera.
    project.scenes[0].entities[0].transform.position[2] = 10_000.;
    render(&mut renderer, &project, &camera);
    let clipped_base = read_pixels(&renderer, &rs);
    renderer.draw_mesh_components(
        &rs,
        &rectangle,
        Mat4::from_translation(Vec3::Z * 10_000.),
        &camera,
        1.,
        &selection,
        false,
    );
    assert_eq!(clipped_base, read_pixels(&renderer, &rs));
    println!("Component overlay counters: {:?}", renderer.stats());
}

/// The fill of a selected face: this orange at 0.29 over the scene. The hatch of a hidden one is
/// a darker orange at a third of that, on every other stripe.
const FILL: [f32; 3] = [255., 184., 56.];

fn change(base: &[u8], painted: &[u8]) -> f32 {
    (0..3)
        .map(|i| (f32::from(painted[i]) - f32::from(base[i])).abs())
        .sum()
}
/// How much the visible fill changes this pixel of the scene.
fn fill_change(base: &[u8]) -> f32 {
    0.29 * (0..3)
        .map(|i| (FILL[i] - f32::from(base[i])).abs())
        .sum::<f32>()
}
fn distance_to_segment(p: Vec2, (a, b): (Vec2, Vec2)) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0., 1.);
    p.distance(a + ab * t)
}
/// Byte offsets of the pixels inside the convex `corners` and at least `margin` away from every
/// edge of the mesh, whose lines (and the selection box) are drawn over them.
fn interior(corners: &[Vec2], edges: &[(Vec2, Vec2)], margin: f32) -> Vec<usize> {
    let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
    let n = corners.len();
    let area: f32 = (0..n)
        .map(|i| cross(corners[i], corners[(i + 1) % n]))
        .sum();
    let min = corners.iter().fold(Vec2::splat(f32::MAX), |m, c| m.min(*c));
    let max = corners.iter().fold(Vec2::splat(f32::MIN), |m, c| m.max(*c));
    let mut pixels = Vec::new();
    for y in (min.y.floor().max(0.) as usize)..(max.y.ceil().min(384.) as usize) {
        for x in (min.x.floor().max(0.) as usize)..(max.x.ceil().min(512.) as usize) {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let inside = (0..n).all(|i| {
                let (a, b) = (corners[i], corners[(i + 1) % n]);
                cross(b - a, p - a) * area.signum() >= 0.
            });
            if inside && edges.iter().all(|e| distance_to_segment(p, *e) >= margin) {
                pixels.push((y * 512 + x) * 4);
            }
        }
    }
    pixels
}

/// A piece the overlay edits: a mesh of its own, or a shape the Studio has not converted yet,
/// whose edited mesh carries the dimensions the scene draws with its instance.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Own,
    Primitive,
}

/// Puts the selected piece in `project` as `kind` of `shape`, `size` long on each axis at
/// `position`, and gives back the mesh the Studio edits for it and its world matrix.
fn place_piece(
    project: &mut Project,
    id: &str,
    kind: Kind,
    shape: Primitive,
    position: Vec3,
    size: Vec3,
) -> (EditableMesh, Mat4) {
    let scene = &mut project.scenes[0];
    let piece = scene.entity_mut(id).unwrap();
    piece.transform.position = position.to_array();
    match kind {
        Kind::Own => {
            let unit = primitives::generate(shape, piece.segments, Default::default()).unwrap();
            piece.mesh = Some(unit);
            piece.primitive = None;
            piece.dimensions = [1.; 3];
            piece.transform.scale = size.to_array();
        }
        Kind::Primitive => {
            piece.mesh = None;
            piece.primitive = Some(shape);
            piece.dimensions = size.to_array();
            piece.transform.scale = [1.; 3];
        }
    }
    let mut edited = piece.clone();
    primitives::convert(&mut edited).unwrap();
    (edited.mesh.unwrap(), scene.world_matrix(id).unwrap())
}

fn place_box(
    project: &mut Project,
    id: &str,
    kind: Kind,
    position: Vec3,
    size: Vec3,
) -> (EditableMesh, Mat4) {
    place_piece(project, id, kind, Primitive::Cube, position, size)
}

/// The face of a box whose corners all lie on its side `side` (+1 or -1) of z.
fn box_face(mesh: &EditableMesh, side: f32) -> oxy_core::geometry::Face {
    let reach = mesh
        .data()
        .vertices
        .iter()
        .map(|v| v.position[2] * side)
        .fold(f32::MIN, f32::max);
    mesh.data()
        .faces
        .iter()
        .find(|f| {
            f.corners
                .iter()
                .all(|c| mesh.position(c.vertex).unwrap().z * side >= reach * 0.999)
        })
        .unwrap()
        .clone()
}

const SIZE: [u32; 2] = [512, 384];

/// The camera of a view: around `target`, `distance` away, `yaw` from straight on to the +z
/// face (about 1.05 sees it at 60 degrees, 1.31 at 75).
fn view_camera(
    scene: &Scene,
    target: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
    orthographic: bool,
) -> CameraState {
    let mut camera = CameraState::for_scene(scene);
    camera.target = target;
    camera.distance = distance;
    camera.yaw = yaw;
    camera.pitch = pitch;
    camera.orthographic = orthographic;
    camera
}

/// The cosine of the angle the camera sees the plane through `point` with the normal `outward`
/// at: negative from behind it.
fn facing(camera: &CameraState, point: Vec3, outward: Vec3) -> f32 {
    (camera.eye() - point).normalize().dot(outward.normalize())
}

/// Fails, naming the view, unless the camera sees the side of the plane through `point` with
/// the normal `outward` from in front of it, at most about 87 degrees off.
fn assert_in_front(name: &str, camera: &CameraState, point: Vec3, outward: Vec3) {
    let cos = facing(camera, point, outward);
    assert!(
        cos >= 0.05,
        "{name}: the camera sees the face edge-on or from behind ({:.1} degrees off it)",
        cos.clamp(-1., 1.).acos().to_degrees()
    );
}

fn screen_of(camera: &CameraState, world: Mat4) -> impl Fn(Vec3) -> Vec2 + use<> {
    let camera = camera.clone();
    move |p: Vec3| {
        let [x, y] = camera
            .world_to_screen(world.transform_point3(p), SIZE)
            .unwrap();
        Vec2::new(x, y)
    }
}

fn mesh_edges(mesh: &EditableMesh, screen: &impl Fn(Vec3) -> Vec2) -> Vec<(Vec2, Vec2)> {
    mesh.data()
        .edges
        .iter()
        .map(|e| {
            let [a, b] = e.vertices.map(|v| screen(mesh.position(v).unwrap()));
            (a, b)
        })
        .collect()
}

const DISPLAYS: [Display; 3] = [
    Display {
        mode: DisplayMode::Textured,
        edges: false,
    },
    Display {
        mode: DisplayMode::Solid,
        edges: false,
    },
    EDGES_DISPLAY,
];

/// The faces drawn under their edges, with their own depth bias.
const EDGES_DISPLAY: Display = Display {
    mode: DisplayMode::Textured,
    edges: true,
};

/// How many of `pixels` the overlay painted with the full visible fill, and how many it
/// changed at all.
fn filled_and_touched(base: &[u8], painted: &[u8], pixels: &[usize]) -> (usize, usize) {
    let pixel = |i: usize| (&base[i..i + 4], &painted[i..i + 4]);
    let filled = pixels
        .iter()
        .filter(|&&i| {
            let (b, p) = pixel(i);
            change(b, p) >= 0.5 * fill_change(b)
        })
        .count();
    let touched = pixels
        .iter()
        .filter(|&&i| {
            let (b, p) = pixel(i);
            change(b, p) >= 3.
        })
        .count();
    (filled, touched)
}

/// One view of the face test.
#[derive(Clone, Copy, Debug)]
struct FaceView {
    name: &'static str,
    position: Vec3,
    size: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
    orthographic: bool,
    kind: Kind,
}

#[allow(clippy::too_many_arguments)]
const fn face_view(
    name: &'static str,
    position: Vec3,
    size: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
    orthographic: bool,
    kind: Kind,
) -> FaceView {
    FaceView {
        name,
        position,
        size,
        distance,
        yaw,
        pitch,
        orthographic,
        kind,
    }
}

const FAR: Vec3 = Vec3::new(300., 40., -250.);
const CUBE: Vec3 = Vec3::ONE;
const PLATE: Vec3 = Vec3::new(3., 3., 0.02);
const UNCONVERTED: Vec3 = Vec3::new(1.3, 0.8, 2.1);

/// The camera is always on the side of the +z face, and sees it.
const FACE_VIEWS: [FaceView; 14] = [
    face_view("frente", Vec3::ZERO, CUBE, 3., 0.35, 0.3, false, Kind::Own),
    face_view(
        "rasante",
        Vec3::ZERO,
        CUBE,
        3.,
        1.32,
        0.12,
        false,
        Kind::Own,
    ),
    face_view(
        "rasante-longe-da-origem",
        FAR,
        CUBE,
        3.,
        1.32,
        0.12,
        false,
        Kind::Own,
    ),
    face_view(
        "distante",
        Vec3::ZERO,
        Vec3::splat(40.),
        120.,
        1.2,
        0.25,
        false,
        Kind::Own,
    ),
    face_view(
        "distante-rasante",
        Vec3::new(-600., 15., 400.),
        Vec3::splat(25.),
        75.,
        1.25,
        -0.1,
        false,
        Kind::Own,
    ),
    face_view(
        "ortografica-rasante",
        Vec3::ZERO,
        CUBE,
        3.,
        1.32,
        0.12,
        true,
        Kind::Own,
    ),
    face_view(
        "ortografica-longe",
        FAR,
        CUBE,
        3.,
        0.9,
        0.2,
        true,
        Kind::Own,
    ),
    // A box the Studio has not converted: the scene draws the unit cube with its dimensions,
    // the overlay the edited mesh with them in its points.
    face_view(
        "primitiva-rasante",
        Vec3::ZERO,
        UNCONVERTED,
        6.,
        1.25,
        0.2,
        false,
        Kind::Primitive,
    ),
    face_view(
        "primitiva-longe",
        FAR,
        UNCONVERTED,
        6.,
        1.25,
        0.2,
        false,
        Kind::Primitive,
    ),
    // Two centimetres thick: its far side is behind, by much less than a pixel of the slope at
    // these angles.
    face_view(
        "placa-60-6m",
        Vec3::ZERO,
        PLATE,
        6.,
        1.05,
        0.1,
        false,
        Kind::Primitive,
    ),
    face_view(
        "placa-75-12m",
        Vec3::ZERO,
        PLATE,
        12.,
        1.31,
        0.1,
        false,
        Kind::Primitive,
    ),
    face_view(
        "placa-alta-60-6m",
        Vec3::new(0., 60., 0.),
        PLATE,
        6.,
        1.05,
        0.1,
        false,
        Kind::Own,
    ),
    face_view(
        "placa-longe-60-12m",
        Vec3::new(100., 30., -100.),
        Vec3::new(3., 3., 0.05),
        12.,
        1.05,
        0.1,
        false,
        Kind::Primitive,
    ),
    face_view(
        "placa-ortografica-75-12m",
        Vec3::ZERO,
        PLATE,
        12.,
        1.31,
        0.1,
        true,
        Kind::Own,
    ),
];

/// The project of the face test, and the id of its piece.
fn face_project() -> (Project, String) {
    let mut project = Project::new("Rasante");
    project.scenes[0].kind = SceneKind::ThreeD;
    let mut entity = Entity::new("Cubo", None);
    entity.material.color = [0.18, 0.2, 0.22, 1.];
    let id = entity.id.clone();
    project.scenes[0].entities = vec![entity];
    (project, id)
}

/// A view of the face test, set up: the mesh the Studio edits, its world, the camera and, for
/// the +z face and the -z face, the face and its pixels away from every line.
struct FaceSetup {
    mesh: EditableMesh,
    world: Mat4,
    camera: CameraState,
    faces: [(oxy_core::geometry::Face, Vec<usize>); 2],
}

/// Sets up `view` in `project`, failing, before anything is drawn, if the view cannot judge it.
fn face_setup(project: &mut Project, id: &str, view: &FaceView) -> FaceSetup {
    let name = view.name;
    let (mesh, world) = place_box(project, id, view.kind, view.position, view.size);
    let camera = view_camera(
        &project.scenes[0],
        view.position,
        view.distance,
        view.yaw,
        view.pitch,
        view.orthographic,
    );
    assert_in_front(
        name,
        &camera,
        view.position + Vec3::Z * view.size.z * 0.5,
        Vec3::Z,
    );
    let screen = screen_of(&camera, world);
    let edges = mesh_edges(&mesh, &screen);
    let faces = [1., -1.].map(|side| {
        let face = box_face(&mesh, side);
        let corners: Vec<_> = face
            .corners
            .iter()
            .map(|c| screen(mesh.position(c.vertex).unwrap()))
            .collect();
        let pixels = interior(&corners, &edges, 4.);
        assert!(
            pixels.len() >= 40,
            "{name}, {} face: {} pixels inside",
            if side > 0. { "front" } else { "back" },
            pixels.len()
        );
        (face, pixels)
    });
    FaceSetup {
        mesh,
        world,
        camera,
        faces,
    }
}

#[test]
#[ignore = "Native WGPU proof: a selected face on the surface never shows the hatch of what is behind it, and the far side of a box or a thin plate never shows as visible, seen at a grazing angle, far away or far from the origin, in every display with faces"]
fn native_gpu_selected_face_on_the_surface_never_hatches() {
    let rs = adapter();
    let mut renderer = Renderer::new(&rs);
    renderer.show_grid = false;
    let (mut project, id) = face_project();
    // Every view is checked before the first is drawn.
    for view in &FACE_VIEWS {
        face_setup(&mut project, &id, view);
    }
    for view in &FACE_VIEWS {
        let name = view.name;
        let setup = face_setup(&mut project, &id, view);
        let (mesh, world, camera) = (&setup.mesh, setup.world, &setup.camera);
        for display in DISPLAYS {
            for ((face, pixels), behind) in setup.faces.iter().zip([false, true]) {
                renderer.display = display;
                renderer.render(
                    &rs,
                    &project,
                    &project.scenes[0],
                    Path::new(""),
                    camera,
                    SIZE,
                    Some(id.clone()),
                    false,
                );
                let base = read_pixels(&renderer, &rs);
                let selection = Selection {
                    mode: Mode::Face,
                    ids: vec![face.id],
                    through: false,
                };
                renderer.draw_mesh_components(&rs, mesh, world, camera, 1., &selection, false);
                let painted = read_pixels(&renderer, &rs);
                renderer.display = Display::default();
                let (filled, touched) = filled_and_touched(&base, &painted, pixels);
                let shot = format!(
                    "components-{name}-{}{}.png",
                    if behind { "atras" } else { "frente" },
                    if display.edges { "-arestas" } else { "" }
                );
                if behind {
                    // Really behind the piece: hatched, every other stripe left alone.
                    if filled != 0 || touched == 0 || touched == pixels.len() {
                        save(&painted, &shot);
                    }
                    assert_eq!(
                        filled, 0,
                        "{name} {display:?}: the hidden face looks visible"
                    );
                    assert!(
                        touched > 0 && touched < pixels.len(),
                        "{name} {display:?}: {touched} of {} pixels hatched",
                        pixels.len()
                    );
                } else {
                    if filled != pixels.len() {
                        save(&painted, &shot);
                    }
                    assert_eq!(
                        filled,
                        pixels.len(),
                        "{name} {display:?}: {} of {} pixels of the selected face look hidden",
                        pixels.len() - filled,
                        pixels.len()
                    );
                }
            }
        }
    }
}

/// One view of the thin wall test.
#[derive(Clone, Copy, Debug)]
struct WallView {
    name: &'static str,
    position: Vec3,
    /// Between the wall's face and the box's.
    gap: f32,
    distance: f32,
    yaw: f32,
    orthographic: bool,
    kind: Kind,
}

const fn wall_view(
    name: &'static str,
    position: Vec3,
    gap: f32,
    distance: f32,
    yaw: f32,
    orthographic: bool,
    kind: Kind,
) -> WallView {
    WallView {
        name,
        position,
        gap,
        distance,
        yaw,
        orthographic,
        kind,
    }
}

const SIDE: f32 = 3.;
const WALL: f32 = 0.01;

/// The camera is always in front of the wall, and sees its face.
const WALL_VIEWS: [WallView; 6] = [
    wall_view(
        "origem-60-6m",
        Vec3::ZERO,
        0.02,
        6.,
        1.05,
        false,
        Kind::Primitive,
    ),
    wall_view(
        "origem-75-12m",
        Vec3::ZERO,
        0.02,
        12.,
        1.31,
        false,
        Kind::Own,
    ),
    wall_view(
        "alta-60-6m",
        Vec3::new(0., 60., 0.),
        0.02,
        6.,
        1.05,
        false,
        Kind::Primitive,
    ),
    wall_view(
        "alta-75-12m-ortografica",
        Vec3::new(0., 60., 0.),
        0.02,
        12.,
        1.31,
        true,
        Kind::Own,
    ),
    wall_view(
        "longe-60-12m",
        Vec3::new(100., 30., -100.),
        0.05,
        12.,
        1.05,
        false,
        Kind::Primitive,
    ),
    wall_view(
        "longe-75-9m",
        Vec3::new(100., 30., -100.),
        0.05,
        9.,
        1.31,
        false,
        Kind::Own,
    ),
];

/// The project of the thin wall test, and the id of its box.
fn wall_project() -> (Project, String) {
    let mut project = Project::new("Parede");
    project.scenes[0].kind = SceneKind::ThreeD;
    let mut entity = Entity::new("Caixa", None);
    entity.material.color = [0.18, 0.2, 0.22, 1.];
    let id = entity.id.clone();
    let mut wall = Entity::new("Parede", Some(Primitive::Cube));
    wall.material.color = [0.05, 0.5, 0.1, 1.];
    project.scenes[0].entities = vec![entity, wall];
    (project, id)
}

/// A view of the thin wall test, set up: the box's mesh, its world, the camera, the box's +z
/// face, its pixels away from every line, and the pixels of the wall's face away from its own.
struct WallSetup {
    mesh: EditableMesh,
    world: Mat4,
    camera: CameraState,
    front: oxy_core::geometry::Face,
    behind_face: Vec<usize>,
    behind_wall: Vec<usize>,
}

/// Sets up `view` in `project`, failing, before anything is drawn, if the view cannot judge it.
fn wall_setup(project: &mut Project, id: &str, view: &WallView) -> WallSetup {
    let name = view.name;
    let position = view.position;
    let (mesh, world) = place_box(project, id, view.kind, position, Vec3::splat(SIDE));
    // A wall twice as wide, a centimetre thick, whose face is `gap` in front of the box's.
    let wall = &mut project.scenes[0].entities[1];
    wall.dimensions = [SIDE * 2., SIDE * 2., WALL];
    wall.transform.position =
        (position + Vec3::Z * (SIDE * 0.5 + view.gap - WALL * 0.5)).to_array();
    let wall_world = project.scenes[0]
        .world_matrix(&project.scenes[0].entities[1].id)
        .unwrap();
    let camera = view_camera(
        &project.scenes[0],
        position,
        view.distance,
        view.yaw,
        0.1,
        view.orthographic,
    );
    // In front of the wall's face, not between it and the box.
    assert_in_front(
        name,
        &camera,
        position + Vec3::Z * (SIDE * 0.5 + view.gap),
        Vec3::Z,
    );
    let screen = screen_of(&camera, world);
    let wall_screen = screen_of(&camera, wall_world);
    let wall_mesh = {
        let mut copy = project.scenes[0].entities[1].clone();
        primitives::convert(&mut copy).unwrap();
        copy.mesh.unwrap()
    };
    let wall_edges = mesh_edges(&wall_mesh, &wall_screen);
    let wall_face: Vec<_> = box_face(&wall_mesh, 1.)
        .corners
        .iter()
        .map(|c| wall_screen(wall_mesh.position(c.vertex).unwrap()))
        .collect();
    // Every pixel of the wall's face away from its lines: what the overlay draws there is
    // behind it.
    let behind_wall = interior(&wall_face, &wall_edges, 5.);
    let front = box_face(&mesh, 1.);
    let front_corners: Vec<_> = front
        .corners
        .iter()
        .map(|c| screen(mesh.position(c.vertex).unwrap()))
        .collect();
    let mut lines = mesh_edges(&mesh, &screen);
    lines.extend(&wall_edges);
    let behind_face = interior(&front_corners, &lines, 4.);
    assert!(
        behind_wall.len() >= 400 && behind_face.len() >= 40,
        "{name}: {} and {} pixels inside",
        behind_wall.len(),
        behind_face.len()
    );
    WallSetup {
        mesh,
        world,
        camera,
        front,
        behind_face,
        behind_wall,
    }
}

#[test]
#[ignore = "Native WGPU proof: the faces, edges and vertices of a box a few centimetres behind a wall stay hidden, near the origin and far from it"]
fn native_gpu_components_behind_a_thin_wall_stay_hidden() {
    let rs = adapter();
    let mut renderer = Renderer::new(&rs);
    renderer.show_grid = false;
    let (mut project, id) = wall_project();
    // Every view is checked before the first is drawn.
    for view in &WALL_VIEWS {
        wall_setup(&mut project, &id, view);
    }
    for view in &WALL_VIEWS {
        let name = view.name;
        let setup = wall_setup(&mut project, &id, view);
        let (mesh, world, camera) = (&setup.mesh, setup.world, &setup.camera);
        let selections = [
            (Mode::Face, vec![setup.front.id]),
            (Mode::Edge, Vec::new()),
            (Mode::Vertex, Vec::new()),
        ];
        for display in DISPLAYS {
            for (mode, ids) in &selections {
                // Under their edges the faces are pushed back by two pixels of their slope, and
                // the scene's own lines of the box show through the wall as much. The overlay's
                // unselected lines and points keep to the surface as the scene's lines do, so
                // there they show through as much: only faces are judged in that display.
                if display.edges && *mode != Mode::Face {
                    continue;
                }
                // At 75° from the wall's normal its depth changes by more than the gap within
                // the pixel that holds a vertex, so a point drawn at the vertex's own depth
                // cannot be told from the wall there: vertices are judged at 60°.
                if *mode == Mode::Vertex && view.yaw > 1.2 {
                    continue;
                }
                renderer.display = display;
                renderer.render(
                    &rs,
                    &project,
                    &project.scenes[0],
                    Path::new(""),
                    camera,
                    SIZE,
                    Some(id.clone()),
                    false,
                );
                let base = read_pixels(&renderer, &rs);
                let selection = Selection {
                    mode: *mode,
                    ids: ids.clone(),
                    through: false,
                };
                renderer.draw_mesh_components(&rs, mesh, world, camera, 1., &selection, false);
                let painted = read_pixels(&renderer, &rs);
                renderer.display = Display::default();
                let shot = format!(
                    "components-parede-{name}-{mode:?}{}.png",
                    if display.edges { "-arestas" } else { "" }
                );
                if *mode == Mode::Face {
                    let (filled, touched) = filled_and_touched(&base, &painted, &setup.behind_face);
                    if filled != 0 || touched == 0 {
                        save(&painted, &shot);
                    }
                    assert_eq!(
                        filled, 0,
                        "{name} {display:?}: the face behind the wall looks visible"
                    );
                    assert!(
                        touched > 0,
                        "{name} {display:?}: the face behind the wall vanished"
                    );
                } else {
                    // A vertex is a disc facing the screen at the vertex's own depth. On a wall
                    // seen at a grazing angle the wall's depth changes several centimetres per
                    // pixel, so the rim of a disc a few centimetres behind it passes in front of
                    // the wall wherever the overlay draws it: only its centre is judged.
                    let judged: Vec<usize> = if *mode == Mode::Vertex {
                        let screen = screen_of(camera, world);
                        let points: Vec<Vec2> = mesh
                            .data()
                            .vertices
                            .iter()
                            .map(|v| screen(Vec3::from(v.position)))
                            .collect();
                        let near = |i: usize, reach: f32| {
                            let p = Vec2::new(
                                ((i / 4) % 512) as f32 + 0.5,
                                ((i / 4) / 512) as f32 + 0.5,
                            );
                            points.iter().any(|q| q.distance(p) <= reach)
                        };
                        let judged: Vec<usize> = setup
                            .behind_wall
                            .iter()
                            .copied()
                            .filter(|&i| near(i, 1.) || !near(i, 4.))
                            .collect();
                        assert!(
                            judged.iter().any(|&i| near(i, 1.)),
                            "{name}: no vertex centre behind the wall"
                        );
                        judged
                    } else {
                        setup.behind_wall.clone()
                    };
                    // Unselected and behind: discarded, not one pixel changed.
                    let (_, touched) = filled_and_touched(&base, &painted, &judged);
                    if touched != 0 {
                        save(&painted, &shot);
                    }
                    assert_eq!(
                        touched, 0,
                        "{name} {display:?} {mode:?}: components behind the wall drawn over it"
                    );
                }
            }
        }
    }
}

/// The colour of an edge of the overlay on the surface, opaque: grey, or orange when selected.
const EDGE: [u8; 3] = [156, 156, 156];
const CHOSEN_EDGE: [u8; 3] = [255, 184, 56];

/// One view of the edge test: a box seen from above at an angle, so that its top and side
/// faces are oblique and their edges run every way across the screen.
#[derive(Clone, Copy, Debug)]
struct EdgeView {
    name: &'static str,
    position: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
    kind: Kind,
}

const EDGE_VIEWS: [EdgeView; 6] = [
    EdgeView {
        name: "arestas-padrao",
        position: Vec3::ZERO,
        distance: 3.,
        yaw: 0.6,
        pitch: 0.5,
        kind: Kind::Own,
    },
    EdgeView {
        name: "arestas-de-lado",
        position: Vec3::ZERO,
        distance: 3.,
        yaw: 1.1,
        pitch: 0.25,
        kind: Kind::Primitive,
    },
    EdgeView {
        name: "arestas-de-cima",
        position: Vec3::ZERO,
        distance: 4.,
        yaw: 2.3,
        pitch: 0.95,
        kind: Kind::Own,
    },
    EdgeView {
        name: "arestas-por-baixo",
        position: Vec3::ZERO,
        distance: 3.5,
        yaw: -0.8,
        pitch: -0.45,
        kind: Kind::Primitive,
    },
    EdgeView {
        name: "arestas-longe-da-origem",
        position: FAR,
        distance: 3.,
        yaw: -2.2,
        pitch: 0.6,
        kind: Kind::Own,
    },
    EdgeView {
        name: "arestas-longe-primitiva",
        position: FAR,
        distance: 6.,
        yaw: 0.35,
        pitch: 0.3,
        kind: Kind::Primitive,
    },
];

/// The pixels on the face's side of an edge, within a pixel of its centre line and away from
/// its ends, where the overlay's edge must be drawn as on the surface.
struct EdgeSamples {
    /// The edge the test selects: the far side of the face that faces the eye the least.
    chosen: oxy_core::geometry::ComponentId,
    /// Byte offsets of the pixels of the chosen edge.
    chosen_pixels: Vec<usize>,
    /// Byte offsets of the pixels of the other edges of the faces the eye sees.
    others: Vec<usize>,
}

/// The faces of `mesh` the camera sees, by their outward normals in world space.
fn seen_faces<'a>(
    mesh: &'a EditableMesh,
    world: Mat4,
    camera: &CameraState,
) -> Vec<(&'a oxy_core::geometry::Face, f32)> {
    let centre = world.transform_point3(Vec3::ZERO);
    mesh.data()
        .faces
        .iter()
        .filter_map(|face| {
            let corners: Vec<Vec3> = face
                .corners
                .iter()
                .map(|c| world.transform_point3(mesh.position(c.vertex).unwrap()))
                .collect();
            let middle = corners.iter().copied().sum::<Vec3>() / corners.len() as f32;
            // Newell's normal, turned away from the piece's centre.
            let mut normal = Vec3::ZERO;
            for i in 0..corners.len() {
                let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
                normal += Vec3::new(
                    (a.y - b.y) * (a.z + b.z),
                    (a.z - b.z) * (a.x + b.x),
                    (a.x - b.x) * (a.y + b.y),
                );
            }
            let mut normal = normal.normalize();
            if normal.dot(middle - centre) < 0. {
                normal = -normal;
            }
            let cos = normal.dot((camera.eye() - middle).normalize());
            (cos > 0.15).then_some((face, cos))
        })
        .collect()
}

fn edge_setup(
    project: &mut Project,
    id: &str,
    view: &EdgeView,
) -> (EditableMesh, Mat4, CameraState, EdgeSamples) {
    let name = view.name;
    let (mesh, world) = place_box(project, id, view.kind, view.position, CUBE);
    let camera = view_camera(
        &project.scenes[0],
        view.position,
        view.distance,
        view.yaw,
        view.pitch,
        false,
    );
    let screen = screen_of(&camera, world);
    let seen = seen_faces(&mesh, world, &camera);
    assert!(seen.len() >= 2, "{name}: {} faces seen", seen.len());
    let edge_of = |a: oxy_core::geometry::ComponentId, b: oxy_core::geometry::ComponentId| {
        mesh.data()
            .edges
            .iter()
            .find(|e| e.vertices == [a, b] || e.vertices == [b, a])
            .unwrap()
            .id
    };
    // The chosen edge: the side of the most oblique face seen that is farthest from the eye.
    let (oblique, _) = seen
        .iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .copied()
        .unwrap();
    let ring = |face: &oxy_core::geometry::Face| -> Vec<_> {
        let n = face.corners.len();
        (0..n)
            .map(|i| (face.corners[i].vertex, face.corners[(i + 1) % n].vertex))
            .collect()
    };
    let eye = camera.eye();
    let distance_of = |(a, b): (
        oxy_core::geometry::ComponentId,
        oxy_core::geometry::ComponentId,
    )| {
        let middle =
            world.transform_point3((mesh.position(a).unwrap() + mesh.position(b).unwrap()) * 0.5);
        middle.distance(eye)
    };
    let far_side = ring(oblique)
        .into_iter()
        .max_by(|a, b| distance_of(*a).total_cmp(&distance_of(*b)))
        .unwrap();
    let chosen = edge_of(far_side.0, far_side.1);
    let chosen_line = (
        screen(mesh.position(far_side.0).unwrap()),
        screen(mesh.position(far_side.1).unwrap()),
    );
    let mut samples = EdgeSamples {
        chosen,
        chosen_pixels: Vec::new(),
        others: Vec::new(),
    };
    for (face, _) in &seen {
        let corners: Vec<Vec2> = face
            .corners
            .iter()
            .map(|c| screen(mesh.position(c.vertex).unwrap()))
            .collect();
        let middle = corners.iter().copied().sum::<Vec2>() / corners.len() as f32;
        for (a, b) in ring(face) {
            let line = (
                screen(mesh.position(a).unwrap()),
                screen(mesh.position(b).unwrap()),
            );
            let along = line.1 - line.0;
            if along.length() < 24. {
                continue;
            }
            let e = along.normalize();
            let mut inward = Vec2::new(-e.y, e.x);
            if inward.dot(middle - line.0) < 0. {
                inward = -inward;
            }
            let is_chosen = edge_of(a, b) == chosen;
            let (min, max) = (line.0.min(line.1).floor(), line.0.max(line.1).ceil());
            for y in (min.y as i32 - 2).max(0)..(max.y as i32 + 2).min(SIZE[1] as i32) {
                for x in (min.x as i32 - 2).max(0)..(max.x as i32 + 2).min(SIZE[0] as i32) {
                    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let t = (p - line.0).dot(e);
                    let d = (p - line.0).dot(inward);
                    // On the face's side, within 0.9 px of the line (the half width of an
                    // unselected edge at two pixels per point is one), 6 px from its ends.
                    if !(0. ..=0.9).contains(&d) || t < 6. || t > along.length() - 6. {
                        continue;
                    }
                    let offset = (y as usize * SIZE[0] as usize + x as usize) * 4;
                    if is_chosen {
                        samples.chosen_pixels.push(offset);
                    } else if distance_to_segment(p, chosen_line) >= 4. {
                        samples.others.push(offset);
                    }
                }
            }
        }
    }
    samples.chosen_pixels.sort_unstable();
    samples.chosen_pixels.dedup();
    samples.others.sort_unstable();
    samples.others.dedup();
    assert!(
        samples.chosen_pixels.len() >= 20 && samples.others.len() >= 100,
        "{name}: {} pixels of the chosen edge and {} of the others",
        samples.chosen_pixels.len(),
        samples.others.len()
    );
    (mesh, world, camera, samples)
}

#[test]
#[ignore = "Native WGPU proof: with the faces drawn under their edges, the edges of the overlay on an oblique face, selected or not, stay drawn as on the surface along their centre line and on the face's side"]
fn native_gpu_edges_on_an_oblique_face_stay_on_the_surface_under_the_edges() {
    let rs = adapter();
    let mut renderer = Renderer::new(&rs);
    renderer.show_grid = false;
    let (mut project, id) = face_project();
    for view in &EDGE_VIEWS {
        edge_setup(&mut project, &id, view);
    }
    for view in &EDGE_VIEWS {
        let name = view.name;
        let (mesh, world, camera, samples) = edge_setup(&mut project, &id, view);
        renderer.display = EDGES_DISPLAY;
        renderer.render(
            &rs,
            &project,
            &project.scenes[0],
            Path::new(""),
            &camera,
            SIZE,
            Some(id.clone()),
            false,
        );
        let selection = Selection {
            mode: Mode::Edge,
            ids: vec![samples.chosen],
            through: false,
        };
        // Two pixels per point: an unselected edge one pixel either side of its line.
        renderer.draw_mesh_components(&rs, &mesh, world, &camera, 2., &selection, false);
        let painted = read_pixels(&renderer, &rs);
        renderer.display = Display::default();
        let off = |pixels: &[usize], colour: [u8; 3]| {
            pixels
                .iter()
                .filter(|&&i| (0..3).any(|c| painted[i + c].abs_diff(colour[c]) > 3))
                .count()
        };
        let (chosen, others) = (
            off(&samples.chosen_pixels, CHOSEN_EDGE),
            off(&samples.others, EDGE),
        );
        if chosen != 0 || others != 0 {
            save(&painted, &format!("components-{name}.png"));
        }
        assert_eq!(
            chosen,
            0,
            "{name}: {chosen} of {} pixels of the selected edge hatched or missing",
            samples.chosen_pixels.len()
        );
        assert_eq!(
            others,
            0,
            "{name}: {others} of {} pixels of the unselected edges hatched or missing",
            samples.others.len()
        );
    }
}

/// One view of the test of shapes the scene splits another way than the edited mesh.
#[derive(Clone, Copy, Debug)]
struct SplitView {
    name: &'static str,
    shape: Primitive,
    segments: u32,
    position: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
    orthographic: bool,
}

const SPLIT_VIEWS: [SplitView; 5] = [
    SplitView {
        name: "esfera",
        shape: Primitive::Sphere,
        segments: 12,
        position: Vec3::ZERO,
        distance: 3.,
        yaw: 0.4,
        pitch: 0.3,
        orthographic: false,
    },
    SplitView {
        name: "esfera-longe",
        shape: Primitive::Sphere,
        segments: 16,
        position: FAR,
        distance: 3.5,
        yaw: -1.2,
        pitch: 0.5,
        orthographic: false,
    },
    SplitView {
        name: "cilindro",
        shape: Primitive::Cylinder,
        segments: 10,
        position: Vec3::ZERO,
        distance: 3.,
        yaw: 0.7,
        pitch: 0.45,
        orthographic: false,
    },
    SplitView {
        name: "cilindro-rasante",
        shape: Primitive::Cylinder,
        segments: 8,
        position: Vec3::ZERO,
        distance: 3.,
        yaw: 0.2,
        pitch: 0.18,
        orthographic: false,
    },
    SplitView {
        name: "cilindro-longe-ortografico",
        shape: Primitive::Cylinder,
        segments: 12,
        position: FAR,
        distance: 3.,
        yaw: 2.4,
        pitch: 0.35,
        orthographic: true,
    },
];

/// The faces of the shape the camera sees and their pixels away from every line.
fn split_setup(
    project: &mut Project,
    id: &str,
    view: &SplitView,
) -> (
    EditableMesh,
    Mat4,
    CameraState,
    Vec<oxy_core::geometry::ComponentId>,
    Vec<usize>,
) {
    let name = view.name;
    project.scenes[0].entity_mut(id).unwrap().segments = view.segments;
    let (mesh, world) = place_piece(
        project,
        id,
        Kind::Primitive,
        view.shape,
        view.position,
        Vec3::new(1.2, 0.9, 1.6),
    );
    let camera = view_camera(
        &project.scenes[0],
        view.position,
        view.distance,
        view.yaw,
        view.pitch,
        view.orthographic,
    );
    let screen = screen_of(&camera, world);
    let edges = mesh_edges(&mesh, &screen);
    let mut faces = Vec::new();
    let mut pixels = Vec::new();
    for (face, _) in seen_faces(&mesh, world, &camera) {
        let corners: Vec<_> = face
            .corners
            .iter()
            .map(|c| screen(mesh.position(c.vertex).unwrap()))
            .collect();
        faces.push(face.id);
        pixels.extend(interior(&corners, &edges, 4.));
    }
    assert!(
        faces.len() >= 3 && pixels.len() >= 200,
        "{name}: {} faces seen, {} pixels inside them",
        faces.len(),
        pixels.len()
    );
    (mesh, world, camera, faces, pixels)
}

#[test]
#[ignore = "Native WGPU proof: the faces of a sphere and a cylinder the Studio has not converted, which the scene splits along other diagonals or in another fan than the edited mesh, stay visible when selected, in every display with faces"]
fn native_gpu_a_face_split_another_way_still_sits_on_the_surface() {
    let rs = adapter();
    let mut renderer = Renderer::new(&rs);
    renderer.show_grid = false;
    let (mut project, id) = face_project();
    for view in &SPLIT_VIEWS {
        split_setup(&mut project, &id, view);
    }
    for view in &SPLIT_VIEWS {
        let name = view.name;
        let (mesh, world, camera, faces, pixels) = split_setup(&mut project, &id, view);
        for display in DISPLAYS {
            renderer.display = display;
            renderer.render(
                &rs,
                &project,
                &project.scenes[0],
                Path::new(""),
                &camera,
                SIZE,
                Some(id.clone()),
                false,
            );
            let base = read_pixels(&renderer, &rs);
            let selection = Selection {
                mode: Mode::Face,
                ids: faces.clone(),
                through: false,
            };
            renderer.draw_mesh_components(&rs, &mesh, world, &camera, 1., &selection, false);
            let painted = read_pixels(&renderer, &rs);
            renderer.display = Display::default();
            let (filled, _) = filled_and_touched(&base, &painted, &pixels);
            if filled != pixels.len() {
                save(
                    &painted,
                    &format!(
                        "components-{name}{}.png",
                        if display.edges { "-arestas" } else { "" }
                    ),
                );
            }
            assert_eq!(
                filled,
                pixels.len(),
                "{name} {display:?}: {} of {} pixels of the selected faces look hidden",
                pixels.len() - filled,
                pixels.len()
            );
        }
    }
}

/// The views of the GPU proofs above, checked on the CPU in every run: each sees what it
/// judges, so that a proof run on a GPU tests the overlay and not its own setup.
#[test]
fn the_views_of_the_gpu_proofs_see_what_they_judge() {
    let (mut project, id) = face_project();
    for view in &FACE_VIEWS {
        face_setup(&mut project, &id, view);
    }
    for view in &EDGE_VIEWS {
        edge_setup(&mut project, &id, view);
    }
    for view in &SPLIT_VIEWS {
        split_setup(&mut project, &id, view);
    }
    let (mut project, id) = wall_project();
    for view in &WALL_VIEWS {
        wall_setup(&mut project, &id, view);
    }
    // Views a first version of the proofs had, which this check turns away: the +z face seen
    // edge-on (no pixel inside it), and an eye between the box and the wall.
    let scene = &project.scenes[0];
    let edge_on = [
        (Vec3::new(-600., 15., 400.), 12.5, 75., 1.38, -0.1),
        (Vec3::ZERO, 1.05, 3.5, 1.25, 0.2),
        (FAR, 1.05, 4., 1.25, 0.2),
    ];
    for (target, face, distance, yaw, pitch) in edge_on {
        let camera = view_camera(scene, target, distance, yaw, pitch, false);
        let cos = facing(&camera, target + Vec3::Z * face, Vec3::Z);
        assert!(cos < 0.05, "{target} {distance} {yaw}: {cos}");
    }
    let target = Vec3::new(100., 30., -100.);
    let between = view_camera(scene, target, 6., 1.31, 0.1, false);
    let wall_face = target + Vec3::Z * (SIDE * 0.5 + 0.05);
    assert!(facing(&between, wall_face, Vec3::Z) < 0.);
}
