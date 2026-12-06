use super::*;
use glam::{DVec3, EulerRot, Quat, Vec4};
use oxy_core::geometry::primitives;
use std::{collections::HashSet, f32::consts::PI};

#[test]
fn the_hidden_pass_keeps_exactly_what_the_visible_ones_reject() {
    for pushed in [false, true] {
        let [hidden, visible, chosen] =
            [Pass::Hidden, Pass::Visible, Pass::Chosen].map(|pass| component_depth(pass, pushed));
        assert_eq!(hidden.depth_compare, wgpu::CompareFunction::Greater);
        for state in [&visible, &chosen] {
            assert_eq!(state.depth_compare, wgpu::CompareFunction::LessEqual);
        }
        for state in [hidden, visible, chosen] {
            // The same bias in every pass, or a fragment could be both or neither.
            assert_eq!(state.bias, component_bias(pushed));
            assert!(
                !state.depth_write_enabled,
                "the overlay never hides the scene"
            );
            assert_eq!(state.format, wgpu::TextureFormat::Depth32Float);
            assert!(!state.stencil.is_enabled());
        }
    }
}

#[test]
fn components_sit_on_the_surface_by_a_sliver_of_a_pixel() {
    // The scene clears depth to 1 and keeps the nearer fragment: toward the eye is negative.
    let bias = ON_THE_SURFACE;
    assert!((-8..=-1).contains(&bias.constant), "{bias:?}");
    // A sliver of the slope, never pixels of it: a plank seen at a grazing angle or from afar
    // is under a pixel thick on the screen, and its far side must stay behind its near one.
    assert!(
        bias.slope_scale < 0. && bias.slope_scale >= -0.125,
        "{bias:?}"
    );
    // No clamp: that asks the device for a feature the player never needs.
    assert_eq!(bias.clamp, 0.);
    assert_eq!(component_bias(false), ON_THE_SURFACE);
    // Over faces pushed back under their edges the overlay's faces are pushed with them:
    // against them they keep the same sliver, no more.
    let under = component_bias(true);
    let pushed = display::FACES_UNDER_EDGES;
    assert_eq!(under.constant - pushed.constant, bias.constant);
    assert_eq!(under.slope_scale - pushed.slope_scale, bias.slope_scale);
    assert_eq!(under.clamp, 0.);
}

#[test]
fn under_the_edges_only_the_faces_are_pushed() {
    // Faces as they are: one draw of everything on the surface.
    assert_eq!(instance_draws(false, 12, 50), [(false, 0..50)]);
    // Under the edges: the triangles pushed, the edges and vertices after them not.
    assert_eq!(
        instance_draws(true, 12, 50),
        [(true, 0..12), (false, 12..50)]
    );
    // A mesh of faces alone, or of no faces at all.
    assert_eq!(instance_draws(true, 12, 12), [(true, 0..12)]);
    assert_eq!(instance_draws(true, 0, 8), [(false, 0..8)]);
}

/// A small deterministic generator, so that a failure names its case.
struct Lcg(u64);
impl Lcg {
    fn unit(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }
    fn log(&mut self, a: f32, b: f32) -> f32 {
        (a.ln() + (b.ln() - a.ln()) * self.unit()).exp()
    }
    fn vec(&mut self, a: f32, b: f32) -> Vec3 {
        Vec3::new(self.range(a, b), self.range(a, b), self.range(a, b))
    }
    fn dimensions(&mut self) -> Vec3 {
        Vec3::new(
            self.log(0.02, 50.),
            self.log(0.02, 50.),
            self.log(0.02, 50.),
        )
    }
}

fn bits(p: Vec3) -> [u32; 3] {
    p.to_array().map(f32::to_bits)
}

/// The piece as `Renderer::render` records it.
fn drawn(entity: &Entity, world: Mat4) -> DrawnPiece {
    DrawnPiece {
        order: 0,
        world,
        instance: world * Mat4::from_scale(Vec3::from(entity.dimensions)),
        dimensions: Vec3::from(entity.dimensions),
        key: MeshKey::for_entity(entity),
    }
}

/// The mesh the Studio edits for `entity`: its own, or its primitive with the dimensions in it.
fn edited(entity: &Entity) -> EditableMesh {
    let mut copy = entity.clone();
    primitives::convert(&mut copy).unwrap();
    copy.mesh.unwrap()
}

const SHAPES: [Primitive; 13] = [
    Primitive::Cube,
    Primitive::Sphere,
    Primitive::Cylinder,
    Primitive::Plane,
    Primitive::Rectangle,
    Primitive::Circle,
    Primitive::Pyramid,
    Primitive::Cone,
    Primitive::Tube,
    Primitive::Torus,
    Primitive::Disc,
    Primitive::Icosphere,
    Primitive::BeveledCube,
];

#[test]
fn every_point_of_a_piece_lands_on_the_scene_s_own_vertex_bits() {
    let mut random = Lcg(0x5EED_0F0B);
    let mut missed = Vec::new();
    for shape in SHAPES {
        for case in 0..6 {
            let mut entity = Entity::new("Peça", Some(shape));
            entity.segments = [3, 8, 12, 24, 31, 64][case];
            entity.dimensions = random.dimensions().to_array();
            let piece = drawn(&entity, Mat4::IDENTITY);
            let (_, placement) = piece.placement(Mat4::IDENTITY);
            let at = scene_points(placement);
            let key = piece.key.unwrap();
            let scene: HashSet<_> = mesh::cached_primitive(key)
                .vertices
                .iter()
                .map(|v| bits(v.position))
                .collect();
            let mesh = edited(&entity);
            let off = mesh
                .data()
                .vertices
                .iter()
                .filter(|v| !scene.contains(&bits(at(Vec3::from(v.position)))))
                .count();
            if off > 0 {
                missed.push(format!(
                    "{shape:?} with {} sides, {:?}: {off} of {} points",
                    entity.segments,
                    entity.dimensions,
                    mesh.data().vertices.len()
                ));
            }
        }
    }
    assert!(missed.is_empty(), "points off the scene's own: {missed:#?}");
    // A mesh of its own is drawn from its own points: they are taken as they are.
    let mut entity = Entity::new("Peça", Some(Primitive::Torus));
    entity.dimensions = [1.3, 0.7, 2.9];
    let mesh = edited(&entity);
    entity.mesh = Some(mesh.clone());
    entity.primitive = None;
    entity.dimensions = [1.; 3];
    let (_, placement) = drawn(&entity, Mat4::IDENTITY).placement(Mat4::IDENTITY);
    let at = scene_points(placement);
    for vertex in &mesh.data().vertices {
        let p = Vec3::from(vertex.position);
        assert_eq!(bits(at(p)), bits(p));
    }
}

#[test]
fn a_piece_keeps_the_scene_s_own_instance_matrix() {
    let mut entity = Entity::new("Peça", Some(Primitive::Cube));
    entity.dimensions = [1.7, 0.02, 3.1];
    let world = Mat4::from_scale_rotation_translation(
        Vec3::splat(1.3),
        Quat::from_euler(EulerRot::XYZ, 0.3, -1.1, 2.0),
        Vec3::new(812.25, 61.5, -903.75),
    );
    let piece = drawn(&entity, world);
    let instance = |w: Mat4| piece.placement(w).0.to_cols_array().map(f32::to_bits);
    let scene = piece.instance.to_cols_array().map(f32::to_bits);
    assert_eq!(instance(world), scene);
    // The same place composed another way, as a hierarchy may: still the scene's matrix.
    let rounded = Mat4::from_cols_array(&world.to_cols_array().map(f32::next_up));
    assert_ne!(rounded, world);
    assert_eq!(instance(rounded), scene);
    // Somewhere else: where the caller asks.
    let moved = Mat4::from_translation(Vec3::X * 0.5) * world;
    assert_eq!(
        instance(moved),
        (moved * Mat4::from_scale(Vec3::from(entity.dimensions)))
            .to_cols_array()
            .map(f32::to_bits)
    );
    // Dimensions that no point can be divided back by leave the points as they are.
    entity.dimensions = [1., 0., 1.];
    let (instance, placement) = drawn(&entity, world).placement(world);
    assert_eq!(placement.unscale, Vec3::ONE);
    assert_eq!(instance, world);
}

/// Matrix times vector as a GPU may compute it: the columns summed in either order, with fused
/// multiply-adds or not.
fn transform(m: Mat4, v: Vec4, (reversed, fused): (bool, bool)) -> Vec4 {
    let mut terms = [
        (m.x_axis, v.x),
        (m.y_axis, v.y),
        (m.z_axis, v.z),
        (m.w_axis, v.w),
    ];
    if reversed {
        terms.reverse();
    }
    let mut sum = terms[0].0 * terms[0].1;
    for (column, x) in &terms[1..] {
        sum = if fused {
            Vec4::from_array(std::array::from_fn(|i| column[i].mul_add(*x, sum[i])))
        } else {
            sum + *column * *x
        };
    }
    sum
}

const WAYS: [(bool, bool); 4] = [(false, false), (false, true), (true, false), (true, true)];

/// The scene's vs_main: the instance, then the camera.
fn scene_clip(view_projection: Mat4, instance: Mat4, p: Vec3, way: (bool, bool)) -> Vec4 {
    transform(view_projection, transform(instance, p.extend(1.), way), way)
}

#[test]
fn the_overlay_rounds_as_the_scene_does_where_one_matrix_did_not() {
    let scene = Scene::new("Arredondamento", SceneKind::ThreeD);
    let mut random = Lcg(0x0C0F_FEE5);
    // How far the depth of the former placement, the camera and world multiplied on the CPU
    // and the corner with its dimensions on the GPU, fell from the scene's: in its fixed
    // tolerance of 2e-7 in NDC, near the origin and far from it.
    let mut former = [0f64; 2];
    let mut measured = 0;
    for case in 0..3000 {
        let spread = [0., 3., 10., 300., 2000.][case % 5];
        let mut camera = CameraState::for_scene(&scene);
        camera.target = random.vec(-1., 1.) * spread;
        camera.distance = random.log(0.3, 200.);
        camera.yaw = random.range(-PI, PI);
        camera.pitch = random.range(-1.5, 1.5);
        camera.orthographic = case % 3 == 0;
        let view_projection = camera.matrix([1920, 1080]);
        let rotation = Quat::from_euler(
            EulerRot::XYZ,
            random.range(-PI, PI),
            random.range(-PI, PI),
            random.range(-PI, PI),
        );
        let place = camera.target + random.vec(-1., 1.) * camera.distance.min(20.);
        let world = Mat4::from_scale_rotation_translation(
            Vec3::splat(random.log(0.1, 10.)),
            rotation,
            place,
        );
        // A primitive the Studio has not converted yet, and a mesh of its own. The cube is drawn
        // by the renderer's generator, the cone and the bevelled cube by the Studio's.
        let shape = [Primitive::Cube, Primitive::Cone, Primitive::BeveledCube][case % 3];
        let mut entity = Entity::new("Peça", Some(shape));
        entity.dimensions = random.dimensions().to_array();
        let mesh = edited(&entity);
        let unit = primitives::for_entity(&entity).unwrap();
        let own = case % 2 == 0;
        if own {
            entity.mesh = Some(mesh.clone());
            entity.primitive = None;
            entity.dimensions = [1.; 3];
        }
        let piece = drawn(&entity, world);
        let (instance, placement) = piece.placement(world);
        let at = scene_points(placement);
        let mvp = view_projection * world;
        // The points the scene's vertex buffer holds, whichever generator made them.
        let uploaded: Vec<Vec3> = if own {
            Vec::new()
        } else {
            mesh::cached_primitive(piece.key.unwrap())
                .vertices
                .iter()
                .map(|v| v.position)
                .collect()
        };
        for (vertex, unit) in mesh
            .data()
            .vertices
            .iter()
            .zip(&unit.data().vertices)
            .take(24)
        {
            let p = Vec3::from(vertex.position);
            // What the scene's vertex buffer holds for this point: the nearest of its points to
            // the unit one.
            let unit = Vec3::from(unit.position);
            let held = if own {
                p
            } else {
                let held = uploaded
                    .iter()
                    .copied()
                    .min_by(|a, b| a.distance(unit).total_cmp(&b.distance(unit)))
                    .unwrap();
                assert!(held.distance(unit) < 1e-5, "{shape:?}: {held} for {unit}");
                held
            };
            for way in WAYS {
                let scene = scene_clip(view_projection, piece.instance, held, way);
                let overlay = scene_clip(view_projection, instance, at(p), way);
                assert_eq!(
                    overlay.to_array().map(f32::to_bits),
                    scene.to_array().map(f32::to_bits),
                    "case {case}: {shape:?} {camera:?} {world}"
                );
                let old = transform(mvp, p.extend(1.), way);
                if scene.w <= 0. || old.w <= 0. {
                    continue;
                }
                let depth = |c: Vec4| f64::from(c.z) / f64::from(c.w);
                if !(0. ..=1.).contains(&depth(scene)) {
                    continue;
                }
                measured += 1;
                let missed = (depth(old) - depth(scene)).abs() / 2e-7;
                let far = usize::from(spread >= 300.);
                former[far] = former[far].max(missed);
            }
        }
    }
    assert!(measured > 50_000, "{measured} corners in view");
    eprintln!(
        "former placement: up to {:.1} (near the origin) and {:.1} (far from it) times its tolerance",
        former[0], former[1]
    );
    // The one matrix missed the scene's depth by more than its own tolerance, even within a few
    // metres of the origin, and by orders of magnitude far from it: the band of the report.
    assert!(former[0] > 1., "{former:?}");
    assert!(former[1] > 100., "{former:?}");
}

/// The depth of the plane through three points of a piece at a pixel, and its slope per pixel,
/// as the rasterizer sees them: corners placed as the scene's vs_main places them.
fn face_depth(
    view_projection: Mat4,
    instance: Mat4,
    corners: [Vec3; 3],
    size: [u32; 2],
    pixel: (f64, f64),
) -> (f64, f64) {
    let [w, h] = size.map(f64::from);
    let [a, b, c] = corners.map(|p| {
        let clip = scene_clip(view_projection, instance, p, (false, false));
        let clip = clip.as_dvec4();
        DVec3::new(
            (clip.x / clip.w * 0.5 + 0.5) * w,
            (0.5 - clip.y / clip.w * 0.5) * h,
            clip.z / clip.w,
        )
    });
    let normal = (b - a).cross(c - a);
    let (dx, dy) = (-normal.x / normal.z, -normal.y / normal.z);
    let depth = a.z + dx * (pixel.0 - a.x) + dy * (pixel.1 - a.y);
    (depth, dx.abs().max(dy.abs()))
}

/// One step of a Depth32Float buffer at `depth`, as the constant of a bias counts it.
fn step(depth: f64) -> f64 {
    2f64.powi(depth.log2().floor() as i32 - 23)
}

fn biased(depth: (f64, f64), bias: wgpu::DepthBiasState) -> f64 {
    depth.0 + f64::from(bias.constant) * step(depth.0) + f64::from(bias.slope_scale) * depth.1
}

/// A view of a plate `dimensions` long at `place`, seen from its +z side.
#[derive(Clone, Copy, Debug)]
struct PlateView {
    place: Vec3,
    dimensions: Vec3,
    distance: f32,
    /// Yaw from straight on to the plate, in degrees.
    angle: f32,
    orthographic: bool,
    size: [u32; 2],
    /// The scene drew its faces under their edges, and the overlay's faces are pushed with them.
    under_edges: bool,
}

/// How much of the depth between the near side of the plate and its far side the bias of the
/// overlay's faces takes, at the worst of a few pixels around the middle: 1 or more and the far
/// side, selected, passes for visible. Checks on the way that the near side, selected, does.
fn share_of_the_plate(view: PlateView, bias: wgpu::DepthBiasState) -> f64 {
    let PlateView {
        place,
        dimensions,
        distance,
        angle,
        orthographic,
        size,
        under_edges,
    } = view;
    let scene = Scene::new("Placa", SceneKind::ThreeD);
    let mut camera = CameraState::for_scene(&scene);
    camera.target = place;
    camera.distance = distance;
    camera.yaw = angle.to_radians();
    camera.pitch = 0.1;
    camera.orthographic = orthographic;
    let view_projection = camera.matrix(size);
    let instance = Mat4::from_translation(place) * Mat4::from_scale(dimensions);
    let face = |z: f32| {
        [
            Vec3::new(-0.5, -0.5, z),
            Vec3::new(0.5, -0.5, z),
            Vec3::new(0.5, 0.5, z),
        ]
    };
    let pushed = if under_edges {
        display::FACES_UNDER_EDGES
    } else {
        wgpu::DepthBiasState::default()
    };
    let mut worst = 0f64;
    // Pixels on the near side, around its middle.
    for (x, y) in [(0., 0.), (0.3, 0.2), (-0.3, -0.25)] {
        let clip = (view_projection * instance)
            .project_point3(Vec3::new(x, y, 0.5))
            .as_dvec3();
        let pixel = (
            (clip.x * 0.5 + 0.5) * f64::from(size[0]),
            (0.5 - clip.y * 0.5) * f64::from(size[1]),
        );
        let front = face_depth(view_projection, instance, face(0.5), size, pixel);
        let back = face_depth(view_projection, instance, face(-0.5), size, pixel);
        // The scene itself keeps the near side in front.
        assert!(back.0 > front.0, "{view:?}: {front:?} {back:?}");
        let stored = biased(front, pushed);
        // The near side, selected, passes the visible test.
        assert!(biased(front, bias) <= stored, "{view:?}");
        let far = biased(back, bias);
        worst = worst.max((back.0 - far + stored - front.0) / (back.0 - front.0));
    }
    worst
}

/// Every view of `places` from `distances`, at the angles and sizes the Studio shows.
fn plate_views(places: &[(Vec3, Vec3)], distances: &[f32], sizes: &[[u32; 2]]) -> Vec<PlateView> {
    let mut views = Vec::new();
    for &(place, dimensions) in places {
        for &distance in distances {
            for angle in [0f32, 45., 60., 75.] {
                for orthographic in [false, true] {
                    for &size in sizes {
                        for under_edges in [false, true] {
                            views.push(PlateView {
                                place,
                                dimensions,
                                distance,
                                angle,
                                orthographic,
                                size,
                                under_edges,
                            });
                        }
                    }
                }
            }
        }
    }
    views
}

fn worst_share(views: &[PlateView]) -> (f64, PlateView) {
    views
        .iter()
        .map(|view| {
            (
                share_of_the_plate(*view, component_bias(view.under_edges)),
                *view,
            )
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap()
}

/// The targets of the Studio's view: a small window, a laptop, a full screen.
const TARGETS: [[u32; 2]; 3] = [[512, 384], [1244, 700], [1920, 1080]];

#[test]
fn what_is_really_behind_a_thin_plate_stays_behind() {
    let two = Vec3::new(3., 3., 0.02);
    let five = Vec3::new(3., 3., 0.05);
    // Two centimetres near the origin and sixty metres up, five a hundred and fifty metres out.
    let places = [
        (Vec3::ZERO, two),
        (Vec3::new(0., 60., 0.), two),
        (Vec3::new(100., 30., -100.), five),
    ];
    let near = worst_share(&plate_views(&places, &[5., 6., 12.], &TARGETS));
    eprintln!(
        "within 12 m the bias takes {:.3} of the plate in {:?}",
        near.0, near.1
    );
    assert!(near.0 < 0.3, "{near:?}");
    // How far the Studio frames a thin piece: a plate from 20 to 35 m, a 30 m rail two
    // centimetres thick at the 37.5 m `frame_camera` puts it, five centimetres to 40 m. Its two
    // sides stay apart, though there a pixel is several times thicker than the plate.
    let far = worst_share(&plate_views(&places[..2], &[20., 25., 30., 35.], &TARGETS));
    eprintln!("from 20 to 35 m: {:.3} in {:?}", far.0, far.1);
    assert!(far.0 < 0.9, "{far:?}");
    // The rail on a laptop's view or a full screen; in a window of 512 by 384 a pixel is 12 cm
    // there, and it is at the limit.
    let rail = worst_share(&plate_views(
        &[(Vec3::ZERO, Vec3::new(30., 1., 0.02))],
        &[37.5],
        &TARGETS[1..],
    ));
    eprintln!("a rail framed whole: {:.3} in {:?}", rail.0, rail.1);
    assert!(rail.0 < 0.95, "{rail:?}");
    let thicker = worst_share(&plate_views(&places[2..], &[20., 30., 40.], &TARGETS));
    eprintln!(
        "five centimetres to 40 m: {:.3} in {:?}",
        thicker.0, thicker.1
    );
    assert!(thicker.0 < 0.9, "{thicker:?}");
    // Past that the depth buffer itself runs out: from 60 m four of its steps alone, which the
    // overlay needs to stand on the scene's own triangle, are more than two centimetres.
    let limit = plate_views(&places[..1], &[60.], &TARGETS[1..2]);
    let steps = wgpu::DepthBiasState {
        slope_scale: 0.,
        ..ON_THE_SURFACE
    };
    let alone = limit
        .iter()
        .filter(|view| !view.orthographic && !view.under_edges && view.angle == 0.)
        .map(|view| share_of_the_plate(*view, steps))
        .fold(0., f64::max);
    assert!(alone > 1., "{alone}");
}

#[test]
fn a_face_split_another_way_lies_on_the_scene_s_own_plane() {
    // A sphere's, a cylinder's and a circle's faces the scene splits along other diagonals, or
    // in another fan, than the edited mesh: the overlay's triangles there are not the scene's,
    // only on the same plane. How far off it they may be is what the slope term of
    // `ON_THE_SURFACE` has to cover, with the tilt of the rasterizer's subpixel grid.
    let mut other = 0;
    let mut worst = (0f32, String::new());
    for shape in SHAPES {
        for segments in [3, 8, 24, 64] {
            let mut entity = Entity::new("Peça", Some(shape));
            entity.segments = segments;
            entity.dimensions = [1.3, 0.7, 2.1];
            let piece = drawn(&entity, Mat4::IDENTITY);
            let (_, placement) = piece.placement(Mat4::IDENTITY);
            let at = scene_points(placement);
            let scene = mesh::cached_primitive(piece.key.unwrap());
            let key = |t: [Vec3; 3]| {
                let mut v = t.map(bits);
                v.sort();
                v
            };
            let drawn: HashSet<_> = scene
                .indices
                .chunks(3)
                .map(|c| key([0, 1, 2].map(|i| scene.vertices[c[i] as usize].position)))
                .collect();
            let mesh = edited(&entity);
            for triangle in &mesh.prepared().triangles {
                let points = mesh.triangle_points(triangle).map(&at);
                if drawn.contains(&key(points)) {
                    continue;
                }
                other += 1;
                // Every corner of its face on the plane of this triangle.
                let [a, b, c] = points;
                let normal = (b - a).cross(c - a).normalize();
                let face = mesh.face(triangle.face).unwrap();
                let corners: Vec<Vec3> = face
                    .corners
                    .iter()
                    .map(|corner| at(mesh.position(corner.vertex).unwrap()))
                    .collect();
                let reach = corners
                    .iter()
                    .flat_map(|p| corners.iter().map(move |q| p.distance(*q)))
                    .fold(0., f32::max);
                for p in &corners {
                    let off = (*p - a).dot(normal).abs() / reach;
                    if off > worst.0 {
                        worst = (off, format!("{shape:?} with {segments} sides"));
                    }
                }
            }
        }
    }
    assert!(
        other > 0,
        "no face is split another way: the test sees nothing"
    );
    eprintln!(
        "{other} triangles split another way, off their face's plane by up to {:.2e} of it in {}",
        worst.0, worst.1
    );
    // A face a few thousand pixels across is then off by a hundredth of a pixel of its slope:
    // well inside the sixteenth the bias gives it.
    assert!(worst.0 < 4e-6, "{worst:?}");
}

/// A point of a piece on the screen, with its depth, placed as the scene's vs_main places it.
fn on_screen(view_projection: Mat4, instance: Mat4, p: Vec3, size: [u32; 2]) -> DVec3 {
    let [w, h] = size.map(f64::from);
    let clip = scene_clip(view_projection, instance, p, (false, false)).as_dvec4();
    DVec3::new(
        (clip.x / clip.w * 0.5 + 0.5) * w,
        (0.5 - clip.y / clip.w * 0.5) * h,
        clip.z / clip.w,
    )
}

#[test]
fn edges_on_an_oblique_face_stay_in_front_of_it_under_the_edges() {
    // In a display with edges the scene pushes its faces back by `FACES_UNDER_EDGES`. An edge of
    // the overlay is a quad whose depth is the edge's across its width, so its slope is only the
    // face's along the edge. Pushed back with the faces by that slope it fell behind the face it
    // lies on wherever the face's depth runs along the edge, even on its centre line with the
    // larger of the two slopes (D3D12). Kept to the surface it stays in front, on the face's side
    // of the line up to 1.2 pixels out: the half width of a selected edge at one pixel per point,
    // of an unselected one at more than two.
    let scene = Scene::new("Arestas", SceneKind::ThreeD);
    let cube = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
    let size = [1920, 1080];
    let draws = instance_draws(true, 12, 50);
    let edge_bias = component_bias(draws.last().unwrap().0);
    assert_eq!(edge_bias, ON_THE_SURFACE);
    let pushed = display::FACES_UNDER_EDGES;
    // Samples hidden with the edge bias, and with the faces' (the former design), out of all.
    let (mut hidden, mut hidden_pushed, mut samples) = (0, 0, 0);
    let rotations = [
        Quat::IDENTITY,
        Quat::from_euler(EulerRot::YXZ, 25f32.to_radians(), 35f32.to_radians(), 0.),
        Quat::from_euler(EulerRot::YXZ, 40f32.to_radians(), 15f32.to_radians(), 0.3),
    ];
    for rotation in rotations {
        let instance = Mat4::from_quat(rotation);
        for distance in [3f32, 6.] {
            for yaw_step in 0..24 {
                for pitch in [-0.6f32, -0.2, 0.3, 0.7] {
                    let mut camera = CameraState::for_scene(&scene);
                    camera.target = Vec3::ZERO;
                    camera.distance = distance;
                    camera.yaw = yaw_step as f32 * PI / 12.;
                    camera.pitch = pitch;
                    let view_projection = camera.matrix(size);
                    let eye = camera.eye();
                    for face in &cube.data().faces {
                        let corners: Vec<Vec3> = face
                            .corners
                            .iter()
                            .map(|c| cube.position(c.vertex).unwrap())
                            .collect();
                        let centre = corners.iter().copied().sum::<Vec3>() / corners.len() as f32;
                        let world_centre = instance.transform_point3(centre);
                        let toward = (eye - world_centre).normalize();
                        let outward = rotation * centre.normalize();
                        if outward.dot(toward) < 0.1 {
                            continue;
                        }
                        let screen: Vec<DVec3> = corners
                            .iter()
                            .map(|p| on_screen(view_projection, instance, *p, size))
                            .collect();
                        let normal = (screen[1] - screen[0]).cross(screen[2] - screen[0]);
                        let gradient = glam::DVec2::new(-normal.x / normal.z, -normal.y / normal.z);
                        let centroid = screen.iter().copied().sum::<DVec3>() / screen.len() as f64;
                        for i in 0..screen.len() {
                            let (a, b) = (screen[i], screen[(i + 1) % screen.len()]);
                            let along = (b - a).truncate();
                            if along.length() < 8. {
                                continue;
                            }
                            let e = along.normalize();
                            let mut inward = glam::DVec2::new(-e.y, e.x);
                            if inward.dot(centroid.truncate() - a.truncate()) < 0. {
                                inward = -inward;
                            }
                            let quad = e * gradient.dot(e);
                            for euclidean in [false, true] {
                                let slope = |g: glam::DVec2| {
                                    if euclidean {
                                        g.length()
                                    } else {
                                        g.x.abs().max(g.y.abs())
                                    }
                                };
                                let (face_slope, quad_slope) = (slope(gradient), slope(quad));
                                for t in 1..10 {
                                    let t = f64::from(t) * 0.1;
                                    let line = a.z + (b.z - a.z) * t;
                                    for offset in 0..=4 {
                                        let d = f64::from(offset) * 0.3;
                                        let face_depth = line + gradient.dot(inward) * d;
                                        let stored = face_depth
                                            + f64::from(pushed.constant) * step(face_depth)
                                            + f64::from(pushed.slope_scale) * face_slope;
                                        let edge = |bias: wgpu::DepthBiasState| {
                                            line + f64::from(bias.constant) * step(line)
                                                + f64::from(bias.slope_scale) * quad_slope
                                        };
                                        samples += 1;
                                        hidden += usize::from(edge(edge_bias) > stored);
                                        hidden_pushed +=
                                            usize::from(edge(component_bias(true)) > stored);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    eprintln!(
        "{samples} samples: {hidden} hidden kept to the surface, {hidden_pushed} pushed back"
    );
    assert!(samples > 50_000, "{samples}");
    assert_eq!(hidden, 0, "edges hidden behind the face they lie on");
    // The former design, for the record of what this guards against.
    assert!(hidden_pushed > 0);
}

pub(crate) fn shader(source: &str) -> wgpu::naga::Module {
    let module = wgpu::naga::front::wgsl::parse_str(source).unwrap();
    wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap();
    module
}

/// Whether every vertex entry point of `module` named in `names` returns an invariant position.
fn invariant_positions(module: &wgpu::naga::Module, names: &[&str]) {
    use wgpu::naga::{Binding, BuiltIn, ShaderStage, TypeInner};
    for name in names {
        let entry = module
            .entry_points
            .iter()
            .find(|entry| entry.stage == ShaderStage::Vertex && entry.name == *name)
            .unwrap_or_else(|| panic!("{name}"));
        let result = entry.function.result.as_ref().unwrap();
        let TypeInner::Struct { members, .. } = &module.types[result.ty].inner else {
            panic!("{name} returns a struct");
        };
        assert!(
            members.iter().any(|member| member.binding
                == Some(Binding::BuiltIn(BuiltIn::Position { invariant: true }))),
            "{name}"
        );
    }
}

#[test]
fn the_overlay_and_the_scene_place_a_point_at_the_same_invariant_position() {
    use wgpu::naga::{ShaderStage, TypeInner};
    let overlay = shader(include_str!("../component_overlay.wgsl"));
    let names: Vec<_> = overlay
        .entry_points
        .iter()
        .filter(|entry| entry.stage == ShaderStage::Vertex)
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(names, ["vs_component", "vs_unchosen", "vs_chosen"]);
    invariant_positions(&overlay, &names);
    invariant_positions(&shader(include_str!("../shader.wgsl")), &["vs_main"]);
    // Both shaders that read the overlay's uniform read it as the CPU writes it.
    let expected = [
        (
            "view_projection",
            std::mem::offset_of!(Uniform, view_projection),
        ),
        ("instance", std::mem::offset_of!(Uniform, instance)),
        ("viewport", std::mem::offset_of!(Uniform, viewport)),
        ("ranges", std::mem::offset_of!(Uniform, ranges)),
        ("layer", std::mem::offset_of!(Uniform, layer)),
        ("style", std::mem::offset_of!(Uniform, style)),
    ]
    .map(|(name, offset)| (name.to_owned(), offset as u32));
    for module in [overlay, shader(include_str!("../component_depth_2d.wgsl"))] {
        let (_, uniform) = module
            .types
            .iter()
            .find(|(_, ty)| ty.name.as_deref() == Some("OverlayUniform"))
            .unwrap();
        let TypeInner::Struct { members, span } = &uniform.inner else {
            panic!("a struct");
        };
        let members: Vec<_> = members
            .iter()
            .map(|m| (m.name.clone().unwrap(), m.offset))
            .collect();
        assert_eq!(members, expected);
        assert_eq!(*span as usize, std::mem::size_of::<Uniform>());
    }
}
