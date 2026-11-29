//! Rendering without a window: a GPU device of its own and pixel readback, for scene
//! screenshots requested by tools (the MCP server, the editor's agent channel) and for GPU
//! tests. Captures can carry the game interface and the editor's collider view, and look
//! through a free camera.
use super::*;
use glam::Quat;
pub use oxy_core::studio::shot::Highlighted;
use oxy_core::{character::GameCameraPose, collision::Aabb, runtime::Runtime};
use std::{
    future::Future,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    time::Duration,
};

/// Runs a future to completion on this thread; wgpu's setup calls are the only users.
pub fn block_on<T>(future: impl Future<Output = T>) -> T {
    struct ThreadWake(std::thread::Thread);
    impl Wake for ThreadWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(ThreadWake(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = Box::pin(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park_timeout(Duration::from_secs(1)),
        }
    }
}

/// A render state backed by the default GPU adapter, with no window or surface.
pub fn headless_state() -> Result<RenderState, String> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .map_err(|e| format!("Nenhuma placa de vídeo disponível para renderizar: {e}"))?;
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .map_err(|e| format!("Não foi possível abrir a placa de vídeo: {e}"))?;
    let egui_renderer =
        egui_wgpu::Renderer::new(&device, wgpu::TextureFormat::Rgba8Unorm, Default::default());
    Ok(RenderState {
        adapter,
        available_adapters: Vec::new(),
        device,
        queue,
        target_format: wgpu::TextureFormat::Rgba8Unorm,
        renderer: Arc::new(egui::epaint::mutex::RwLock::new(egui_renderer)),
    })
}

/// The collider view drawn over a capture, as the editor paints it over the viewport: solid
/// colliders green, sensor areas yellow.
pub struct ColliderOverlay<'a> {
    /// Objects drawn as selected, with their name.
    pub selected: &'a [Id],
    pub show_disabled: bool,
    /// The running game's physics; without it, the scene's own colliders.
    pub runtime_world: Option<&'a oxy_core::physics3d::PhysicsWorld>,
}

/// Components of the selected piece drawn over a capture, as the Estúdio shows a selection:
/// the piece passed to `capture` as `selected` must be the one this mesh belongs to.
pub struct ComponentsOverlay<'a> {
    /// The piece's mesh as the Estúdio edits it.
    pub mesh: &'a oxy_core::geometry::EditableMesh,
    /// The piece's world matrix, before its dimensions.
    pub world: Mat4,
    pub selection: &'a oxy_core::geometry::selection::Selection,
}

/// What `capture` paints over the scene, in the order the editor's game view does.
pub struct Overlays<'a> {
    /// The game interface (texts, images, buttons and bars), as the player draws it.
    pub interface: bool,
    pub colliders: Option<ColliderOverlay<'a>>,
    /// Components of the selected piece, drawn first, without the piece's selection box.
    pub components: Option<ComponentsOverlay<'a>>,
    /// Pixels per egui point, which sets the interface sizes and the stroke widths. At 1, as
    /// off the editor, the interface rects are the `ui` rects of a simulation of that size.
    pub pixels_per_point: f32,
}

/// What `capture` paints the interface and the collider view with: an egui context with the
/// player's fonts and a painter of its own, so the editor's fonts and textures are never
/// touched. Interface images come from the project files: unsaved painting is not seen.
pub(crate) struct CapturePainter {
    context: egui::Context,
    painter: egui_wgpu::Renderer,
    game_ui: GameUi,
}

impl CapturePainter {
    /// Forgets the interface image `id`, or every one, so the next capture reads the file.
    pub(crate) fn forget_image(&mut self, id: Option<&str>) {
        match id {
            Some(id) => self.game_ui.invalidate_texture(id),
            None => self.game_ui = GameUi::new(),
        }
    }
}

impl Renderer {
    /// RGBA pixels of the last frame drawn by `render`, row by row, and its size.
    pub fn read_pixels(&self, rs: &RenderState) -> Result<(Vec<u8>, [u32; 2]), String> {
        let [width, height] = self.target.size;
        let stride = (width * 4).div_ceil(256) * 256;
        let buffer = rs.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("OXY readback"),
            size: u64::from(stride * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = rs.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.target._color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        rs.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        rs.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(20)),
            })
            .map_err(|e| format!("A placa de vídeo não terminou a imagem: {e}"))?;
        receiver
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "A leitura da imagem não terminou a tempo".to_owned())?
            .map_err(|e| format!("Não foi possível ler a imagem: {e}"))?;
        let mapped = buffer.slice(..).get_mapped_range();
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for row in mapped.chunks(stride as usize) {
            pixels.extend_from_slice(&row[..(width * 4) as usize]);
        }
        drop(mapped);
        buffer.unmap();
        Ok((pixels, [width, height]))
    }

    /// Size of the last frame drawn by `render`.
    pub fn target_size(&self) -> [u32; 2] {
        self.target.size
    }

    /// Renders `scene` into a target of its own, so the one the editor shows stays as it is,
    /// paints `overlays` on top and reads the pixels back.
    #[allow(clippy::too_many_arguments)]
    pub fn capture(
        &mut self,
        rs: &RenderState,
        project: &Project,
        scene: &Scene,
        root: &Path,
        camera: &CameraState,
        size: [u32; 2],
        selected: Option<Id>,
        overlays: Overlays,
    ) -> Result<(Vec<u8>, [u32; 2]), String> {
        let mut target = make_target(rs, [size[0].max(1), size[1].max(1)], None);
        std::mem::swap(&mut self.target, &mut target);
        let debug = self.debug_colliders;
        let selection_box = self.selection_box;
        self.selection_box &= overlays.components.is_none();
        self.render(
            rs,
            project,
            scene,
            root,
            camera,
            size,
            selected,
            overlays.colliders.is_some(),
        );
        self.selection_box = selection_box;
        if let Some(components) = &overlays.components {
            let emphasized = std::mem::replace(&mut self.emphasized_components, true);
            self.draw_mesh_components(
                rs,
                components.mesh,
                components.world,
                camera,
                overlays.pixels_per_point,
                components.selection,
                false,
            );
            self.emphasized_components = emphasized;
        }
        if overlays.interface || overlays.colliders.is_some() {
            self.draw_overlays(rs, project, scene, root, camera, &overlays);
        }
        let pixels = self.read_pixels(rs);
        self.debug_colliders = debug;
        std::mem::swap(&mut self.target, &mut target);
        rs.renderer.write().free_texture(&target.id);
        pixels
    }

    /// Paints the game interface, then the collider view, over the target with the drawing
    /// code of the player and the editor.
    fn draw_overlays(
        &mut self,
        rs: &RenderState,
        project: &Project,
        scene: &Scene,
        root: &Path,
        camera: &CameraState,
        overlays: &Overlays,
    ) {
        let size = self.target.size;
        let CapturePainter {
            context,
            mut painter,
            mut game_ui,
        } = self.capture_painter.take().unwrap_or_else(|| {
            let context = egui::Context::default();
            crate::theme::apply(&context);
            CapturePainter {
                context,
                painter: egui_wgpu::Renderer::new(
                    &rs.device,
                    wgpu::TextureFormat::Rgba8Unorm,
                    egui_wgpu::RendererOptions {
                        dithering: false,
                        ..Default::default()
                    },
                ),
                game_ui: GameUi::new(),
            }
        });
        let pixels_per_point = if overlays.pixels_per_point.is_finite() {
            overlays.pixels_per_point.clamp(0.25, 8.)
        } else {
            1.
        };
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(size[0] as f32, size[1] as f32) / pixels_per_point,
            )),
            max_texture_side: Some(rs.device.limits().max_texture_dimension_2d as usize),
            ..Default::default()
        };
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(pixels_per_point);
        let output = context.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let rect = ui.max_rect();
                    if overlays.interface {
                        game_ui.draw(ui, project, scene, root, rect);
                    }
                    if let Some(colliders) = &overlays.colliders {
                        self.draw_runtime_colliders(
                            ui,
                            scene,
                            camera,
                            rect,
                            colliders.selected,
                            colliders.show_disabled,
                            colliders.runtime_world,
                        );
                    }
                });
        });
        // An image that does not load is reported where the person sees the game, not here.
        game_ui.take_errors();
        let primitives = context.tessellate(output.shapes, output.pixels_per_point);
        for (id, delta) in &output.textures_delta.set {
            painter.update_texture(&rs.device, &rs.queue, *id, delta);
        }
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: output.pixels_per_point,
        };
        let mut encoder = rs
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("OXY capture overlay encoder"),
            });
        let mut commands =
            painter.update_buffers(&rs.device, &rs.queue, &mut encoder, &primitives, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("OXY capture overlay"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.target.view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                })
                .forget_lifetime();
            painter.render(&mut pass, &primitives, &screen);
        }
        commands.push(encoder.finish());
        rs.queue.submit(commands);
        for id in &output.textures_delta.free {
            painter.free_texture(id);
        }
        self.capture_painter = Some(CapturePainter {
            context,
            painter,
            game_ui,
        });
    }
}

/// PNG bytes of RGBA pixels.
pub fn encode_png(pixels: Vec<u8>, size: [u32; 2]) -> Result<Vec<u8>, String> {
    let image = image::RgbaImage::from_raw(size[0], size[1], pixels)
        .ok_or("Tamanho de imagem inconsistente")?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(bytes.into_inner())
}

/// How a capture looks at a scene: a running game or the document as it is.
#[derive(Clone, Debug, PartialEq)]
pub enum ShotView {
    /// The game camera, as the player shows it.
    Game,
    /// A perspective camera at `eye` looking at `target`, `fov` degrees high (3D scenes).
    Free { eye: Vec3, target: Vec3, fov: f32 },
    /// Orthographic, straight down on the bounds, -Z up in the image and +X to the right.
    Top(Aabb),
    /// Orthographic and level, across the bounds: along -Z (+X to the right), or along -X
    /// (-Z to the right) when they are deeper than wide, so their long side spans the image.
    Side(Aabb),
    /// Orthographic from one of the six ready-made views of the editor, framing the bounds with
    /// a margin of [`ORTHO_MARGIN`] and at least [`ORTHO_MIN_HEIGHT`] high, as the Estúdio's
    /// Frente, Topo… show them: right and up in the image are [`CameraView::screen_axes`]
    /// turned by `turn`, and the bounds are measured along the scene's axes turned by it (see
    /// [`framed_bounds_turned`]); the identity is the scene's own axes.
    Ortho {
        direction: CameraView,
        bounds: Aabb,
        turn: Quat,
    },
    /// Perspective around the centre of the bounds, as the editor's orbit: `yaw` degrees around
    /// +Y from the front (+Z; 90 looks from +X), `pitch` degrees above the horizon, `fov` degrees
    /// high, far enough for the whole bounds to fit the image.
    Orbit {
        bounds: Aabb,
        yaw: f32,
        pitch: f32,
        fov: f32,
    },
}

/// The steepest pitch an orbit takes, in degrees: past it, up in the image is no longer sure.
pub const MAX_ORBIT_PITCH: f32 = 89.;
/// The vertical fields of view the free and orbit views take, in degrees; a value outside is
/// held at the nearest end.
pub const FOV_DEGREES: std::ops::RangeInclusive<f32> = 10.0..=150.0;
/// How much wider than the framed box an ortho view is, on its longer side in the image.
pub const ORTHO_MARGIN: f32 = 1.08;
/// The least an ortho view shows from bottom to top, in metres (scene units): a point or a
/// sliver still gets a picture with some room around it.
pub const ORTHO_MIN_HEIGHT: f32 = 0.01;

/// A field of view held to [`FOV_DEGREES`].
pub fn held_fov(fov: f32) -> f32 {
    fov.clamp(*FOV_DEGREES.start(), *FOV_DEGREES.end())
}

/// Half the height an ortho view shows for a box whose half extents are `across` and `up` in
/// the image, in an image `aspect` times wider than high.
fn ortho_half_height(across: f32, up: f32, aspect: f32) -> f32 {
    (up.max(across / aspect) * ORTHO_MARGIN).max(ORTHO_MIN_HEIGHT * 0.5)
}

impl ShotView {
    /// The camera for an image of `size` pixels of the running scene. In 2D scenes top and
    /// side both show the scene plane, framed.
    pub fn runtime_camera(&self, runtime: &Runtime, size: [u32; 2]) -> Result<CameraState, String> {
        match self {
            Self::Game => Ok(CameraState::for_runtime(runtime)),
            _ => self.camera(runtime.scene(), runtime.presentation_worlds(), size),
        }
    }

    /// The camera for an image of `size` pixels of `scene`, whose objects stand where `worlds`
    /// puts them (a running game's presentation) or where the document has them. The game
    /// view of a scene that does not run is its active camera, as the editor shows it.
    pub fn camera(
        &self,
        scene: &Scene,
        worlds: Option<Arc<std::collections::HashMap<Id, Mat4>>>,
        size: [u32; 2],
    ) -> Result<CameraState, String> {
        let aspect = size[0].max(1) as f32 / size[1].max(1) as f32;
        let (pose, framed) = match self {
            Self::Game => {
                let mut camera = CameraState::for_game(scene);
                camera.worlds = worlds;
                return Ok(camera);
            }
            Self::Free { eye, target, fov } => {
                if scene.kind == SceneKind::TwoD {
                    return Err("Cenas 2D não têm vista livre; use view=top ou side.".into());
                }
                if !eye.is_finite() || !target.is_finite() || !fov.is_finite() {
                    return Err("eye, target e fov precisam ser números finitos".into());
                }
                if eye.distance(*target) < 1e-3 {
                    return Err("eye e target precisam ser pontos diferentes".into());
                }
                let pose = GameCameraPose {
                    position: *eye,
                    rotation: look_rotation(*target - *eye),
                    fov: held_fov(*fov),
                    hidden: Vec::new(),
                };
                (pose, None)
            }
            Self::Ortho {
                direction,
                bounds,
                turn,
            } if scene.kind == SceneKind::ThreeD => {
                if !turn.is_finite() || !turn.is_normalized() {
                    return Err("A rotação da vista precisa ser uma rotação válida".into());
                }
                let center = (bounds.min + bounds.max) * 0.5;
                let half = (bounds.max - bounds.min) * 0.5;
                let [right, up] = direction.screen_axes();
                let (across, upward) = (half.dot(right).abs(), half.dot(up).abs());
                let mut camera = CameraState::for_scene(scene);
                camera.target = *turn * center;
                camera.apply_view(*direction);
                camera.fov = 60.;
                let height = ortho_half_height(across, upward, aspect);
                camera.distance = height / (camera.fov.to_radians() * 0.5).tan();
                camera.turn_view(*turn);
                camera.worlds = worlds;
                return Ok(camera);
            }
            Self::Ortho { direction, .. } if *direction != CameraView::Front => {
                return Err(format!(
                    "Cenas 2D só têm a vista de frente (direction=front); veio {}",
                    direction.name()
                ));
            }
            Self::Ortho { turn, .. } if !turn.abs_diff_eq(Quat::IDENTITY, 1e-7) => {
                return Err(
                    "Cenas 2D mostram o plano da cena sem girar a vista; tire align".into(),
                );
            }
            Self::Orbit {
                bounds,
                yaw,
                pitch,
                fov,
            } => {
                if scene.kind == SceneKind::TwoD {
                    return Err("Cenas 2D não têm vista orbit; use view=ortho.".into());
                }
                if !yaw.is_finite() || !pitch.is_finite() || !fov.is_finite() {
                    return Err("yaw, pitch e fov precisam ser números finitos".into());
                }
                let center = (bounds.min + bounds.max) * 0.5;
                let radius = ((bounds.max - bounds.min) * 0.5).length().max(0.05);
                let mut camera = CameraState::for_scene(scene);
                camera.target = center;
                camera.yaw = yaw.to_radians();
                camera.pitch = pitch.clamp(-MAX_ORBIT_PITCH, MAX_ORBIT_PITCH).to_radians();
                camera.fov = held_fov(*fov);
                camera.orthographic = false;
                // The narrower of the two angles of view must hold the sphere around the
                // bounds.
                let vertical = (camera.fov.to_radians() * 0.5).min(1.5);
                let horizontal = (vertical.tan() * aspect).atan();
                camera.distance = radius / vertical.min(horizontal).sin() * 1.05;
                camera.worlds = worlds;
                return Ok(camera);
            }
            Self::Top(bounds) | Self::Side(bounds) | Self::Ortho { bounds, .. } => {
                let center = (bounds.min + bounds.max) * 0.5;
                let half = (bounds.max - bounds.min) * 0.5;
                // Forward, then the half extents across and up the image, and in depth.
                let (forward, across, up, depth) = match self {
                    _ if scene.kind == SceneKind::TwoD => (Vec3::NEG_Z, half.x, half.y, half.z),
                    Self::Top(_) => (Vec3::NEG_Y, half.x, half.z, half.y),
                    _ if half.z > half.x => (Vec3::NEG_X, half.z, half.y, half.x),
                    _ => (Vec3::NEG_Z, half.x, half.y, half.z),
                };
                let pose = GameCameraPose {
                    position: center - forward * (depth + 1.),
                    rotation: look_rotation(forward),
                    fov: 60.,
                    hidden: Vec::new(),
                };
                (pose, Some((across, up)))
            }
        };
        let mut camera = CameraState::from_pose(scene, &pose);
        if let Some((across, up)) = framed {
            // The kind only picks the projection here; the scene keeps its own pipeline.
            camera.kind = SceneKind::TwoD;
            camera.orthographic_size = if matches!(self, Self::Ortho { .. }) {
                ortho_half_height(across, up, aspect)
            } else {
                up.max(across / aspect) * 1.08 + 0.25
            };
        }
        camera.worlds = worlds;
        Ok(camera)
    }

    /// Whether this view looks at the document as it is, with no game running: what the
    /// Estúdio's work is checked with.
    pub fn is_modeling(&self) -> bool {
        matches!(self, Self::Ortho { .. } | Self::Orbit { .. })
    }
}

/// Rotation of a camera looking along `forward`, level with the horizon; straight up or down,
/// -Z is up in the image.
fn look_rotation(forward: Vec3) -> glam::Quat {
    let forward = forward.normalize();
    let up = if forward.y.abs() > 0.999 {
        Vec3::NEG_Z
    } else {
        Vec3::Y
    };
    let (_, rotation, _) = Mat4::look_at_rh(Vec3::ZERO, forward, up)
        .inverse()
        .to_scale_rotation_translation();
    rotation
}

/// World bounds of what `ids` and their children show in `scene`; with no IDs, of every
/// object with geometry, hidden ones included. Groups, cameras, interface elements and
/// objects squashed to nothing add nothing.
pub fn framed_bounds(scene: &Scene, ids: &[Id]) -> Result<Aabb, String> {
    framed_bounds_turned(scene, ids, Quat::IDENTITY)
}

/// [`framed_bounds`] measured along the scene's axes turned by `turn`, as
/// [`oxy_core::spatial::visual_bounds_turned`]: what an ortho view turned by `turn` frames.
pub fn framed_bounds_turned(scene: &Scene, ids: &[Id], turn: Quat) -> Result<Aabb, String> {
    let view = oxy_core::scene_view::SceneView::new(scene);
    let mut targets = Vec::new();
    if ids.is_empty() {
        targets.extend(scene.entities.iter().map(|e| e.id.clone()));
    }
    for id in ids {
        if view.entity(id).is_none() {
            return Err(format!("Objeto {id} não existe na cena {}", scene.name));
        }
        targets.extend(view.descendants(id));
    }
    targets.retain(|id| {
        view.entity(id).is_some_and(|e| {
            e.has_geometry()
                && e.camera.is_none()
                && e.ui.is_none()
                && view
                    .world_matrix(id)
                    .is_ok_and(|m| m.is_finite() && m.determinant().abs() >= 1e-8)
        })
    });
    if targets.is_empty() {
        return Err("Nada com forma para enquadrar".into());
    }
    oxy_core::spatial::visual_bounds_turned(&view, &targets, turn)
}

/// The sides a capture may have, in pixels.
pub const SHOT_SIDES: std::ops::RangeInclusive<u32> = 16..=4096;
/// How many instants one capture of an animation shows, tiled.
pub const MAX_TILES: usize = 9;
/// The colour of a tile of the grid that no instant fills.
const EMPTY_TILE: [u8; 4] = [32, 32, 32, 255];

/// How a capture draws the scene, besides where it looks from.
#[derive(Clone, Copy, Default)]
pub struct ShotOptions<'a> {
    /// The game interface, as the player draws it, one pixel per point, so its elements sit at
    /// the rects of `game_ui::ui_state` for the size of the image.
    pub interface: bool,
    /// The collider view on top.
    pub colliders: bool,
    /// How the pieces are drawn, as in an editor view; the game's way by default.
    pub display: Display,
    /// Components of one piece drawn as the Estúdio shows a selection.
    pub highlight: Option<&'a oxy_core::studio::shot::Highlighted>,
    /// What is drawn in place of the scene's background, as an editor view does (the
    /// Estúdio's neutral stage); the scene's own without it.
    pub background: Option<BackgroundOverride>,
}

fn check_size(size: [u32; 2]) -> Result<(), String> {
    if size.iter().any(|v| !SHOT_SIDES.contains(v)) {
        return Err(format!(
            "A imagem deve ter entre {} e {} pixels de lado",
            SHOT_SIDES.start(),
            SHOT_SIDES.end()
        ));
    }
    Ok(())
}

/// `scene` through `camera`, drawn as `options` asks, as RGBA pixels. `physics` is the running
/// game's, for the collider view.
#[allow(clippy::too_many_arguments)]
fn capture_scene(
    rs: &RenderState,
    renderer: &mut Renderer,
    project: &Project,
    scene: &Scene,
    root: &Path,
    camera: &CameraState,
    size: [u32; 2],
    options: &ShotOptions,
    physics: Option<&oxy_core::physics3d::PhysicsWorld>,
) -> Result<(Vec<u8>, [u32; 2]), String> {
    let components = match options.highlight {
        Some(highlight) => Some(ComponentsOverlay {
            mesh: &highlight.mesh,
            world: camera.scene_view(scene).world_matrix(&highlight.entity)?,
            selection: &highlight.selection,
        }),
        None => None,
    };
    renderer.show_grid = false;
    let display = renderer.display;
    renderer.display = options.display;
    let background = std::mem::replace(&mut renderer.background_override, options.background);
    let overlays = Overlays {
        interface: options.interface,
        colliders: options.colliders.then_some(ColliderOverlay {
            selected: &[],
            show_disabled: false,
            runtime_world: physics,
        }),
        components,
        pixels_per_point: 1.,
    };
    let captured = renderer.capture(
        rs,
        project,
        scene,
        root,
        camera,
        size,
        options.highlight.map(|h| h.entity.clone()),
        overlays,
    );
    renderer.display = display;
    renderer.background_override = background;
    captured
}

/// `runtime` at its current time seen through `view`, as PNG, and the camera used, drawn as
/// `options` asks.
#[allow(clippy::too_many_arguments)]
pub fn view_png(
    rs: &RenderState,
    renderer: &mut Renderer,
    runtime: &mut Runtime,
    root: &Path,
    size: [u32; 2],
    view: &ShotView,
    options: &ShotOptions,
) -> Result<(Vec<u8>, CameraState), String> {
    check_size(size)?;
    runtime.set_viewport_aspect(size[0] as f32 / size[1] as f32);
    let camera = view.runtime_camera(runtime, size)?;
    let (pixels, size) = capture_scene(
        rs,
        renderer,
        runtime.project(),
        runtime.scene(),
        root,
        &camera,
        size,
        options,
        runtime.physics_world(),
    )?;
    Ok((encode_png(pixels, size)?, camera))
}

/// `scene` of `project` as the document has it, with no game running, seen through `view`:
/// RGBA pixels, their size and the camera used.
#[allow(clippy::too_many_arguments)]
pub fn scene_pixels(
    rs: &RenderState,
    renderer: &mut Renderer,
    project: &Project,
    scene: &Scene,
    root: &Path,
    size: [u32; 2],
    view: &ShotView,
    options: &ShotOptions,
) -> Result<(Vec<u8>, [u32; 2], CameraState), String> {
    check_size(size)?;
    let camera = view.camera(scene, None, size)?;
    let (pixels, size) = capture_scene(
        rs, renderer, project, scene, root, &camera, size, options, None,
    )?;
    Ok((pixels, size, camera))
}

/// The columns and rows of the grid that tiles `count` images: as square as it gets, filled
/// row by row.
pub fn tile_grid(count: usize) -> [u32; 2] {
    let count = count.max(1) as u32;
    let columns = (1..=count).find(|c| c * c >= count).unwrap_or(count);
    [columns, count.div_ceil(columns)]
}

/// The grid of [`tile_grid`] for `count` images of `size` pixels each, or why [`tile`] would
/// refuse it: 1 to [`MAX_TILES`] images, the whole grid at most [`SHOT_SIDES`] on each side.
/// Known before any image is captured, so a capture asks it first.
pub fn check_grid(count: usize, size: [u32; 2]) -> Result<[u32; 2], String> {
    if count == 0 || count > MAX_TILES {
        return Err(format!("Uma grade tem de 1 a {MAX_TILES} imagens"));
    }
    let grid = tile_grid(count);
    let total = [
        size[0].saturating_mul(grid[0]),
        size[1].saturating_mul(grid[1]),
    ];
    if total[0] > *SHOT_SIDES.end() || total[1] > *SHOT_SIDES.end() {
        return Err(format!(
            "A grade de {} × {} imagens de {} × {} pixels teria {} × {}; o máximo é {} de lado: \
             peça width e height menores",
            grid[0],
            grid[1],
            size[0],
            size[1],
            total[0],
            total[1],
            SHOT_SIDES.end()
        ));
    }
    Ok(grid)
}

/// Images side by side in a grid (see [`tile`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Tiled {
    /// RGBA, row by row.
    pub pixels: Vec<u8>,
    pub size: [u32; 2],
    /// Columns and rows.
    pub grid: [u32; 2],
}

/// Images of `size` pixels each (RGBA), side by side in the grid of [`tile_grid`]: left to
/// right, then top to bottom, in the order given; the tiles no image fills are dark grey.
pub fn tile(images: &[Vec<u8>], size: [u32; 2]) -> Result<Tiled, String> {
    let grid = check_grid(images.len(), size)?;
    let total = [size[0] * grid[0], size[1] * grid[1]];
    let row = (size[0] * 4) as usize;
    let mut pixels = EMPTY_TILE.repeat((total[0] * total[1]) as usize);
    for (index, image) in images.iter().enumerate() {
        if image.len() != row * size[1] as usize {
            return Err("Tamanho de imagem inconsistente".into());
        }
        let (column, line) = (index as u32 % grid[0], index as u32 / grid[0]);
        for y in 0..size[1] {
            let start = (((line * size[1] + y) * total[0] + column * size[0]) * 4) as usize;
            let from = y as usize * row;
            pixels[start..start + row].copy_from_slice(&image[from..from + row]);
        }
    }
    Ok(Tiled {
        pixels,
        size: total,
        grid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::document::{Entity, Primitive};

    fn level(kind: SceneKind) -> Project {
        let mut project = Project::new("Enquadrar");
        project.scenes[0].kind = kind;
        let mut floor = Entity::new("Chão", Some(Primitive::Cube));
        floor.dimensions = [4., 1., 40.];
        floor.transform.position = [10., 0., -20.];
        let mut group = Entity::new("Grupo", None);
        group.transform.position = [0., 5., 0.];
        let mut child = Entity::new("Caixa", Some(Primitive::Cube));
        child.parent = Some(group.id.clone());
        let mut flat = Entity::new("Achatado", Some(Primitive::Cube));
        flat.transform.scale = [0., 1., 1.];
        project.scenes[0]
            .entities
            .extend([floor, group, child, flat]);
        project
    }

    #[test]
    fn framing_follows_children_and_skips_what_has_no_shape() {
        let project = level(SceneKind::ThreeD);
        let scene = &project.scenes[0];
        let all = framed_bounds(scene, &[]).unwrap();
        assert!(
            all.min.abs_diff_eq(Vec3::new(-0.5, -0.5, -40.), 1e-4),
            "{all:?}"
        );
        assert!(
            all.max.abs_diff_eq(Vec3::new(12., 5.5, 0.5), 1e-4),
            "{all:?}"
        );
        let group = scene.entities[1].id.clone();
        let only = framed_bounds(scene, &[group]).unwrap();
        assert!(only.min.abs_diff_eq(Vec3::new(-0.5, 4.5, -0.5), 1e-4));
        let flat = scene.entities[3].id.clone();
        assert!(framed_bounds(scene, &[flat]).is_err());
        let error = framed_bounds(scene, &["fantasma".into()]).unwrap_err();
        assert!(error.contains("fantasma"), "{error}");
    }

    #[test]
    fn free_top_and_side_cameras_frame_what_they_are_given() {
        let mut project = level(SceneKind::ThreeD);
        // The game refuses objects squashed to nothing.
        project.scenes[0].entities.pop();
        let runtime = Runtime::new(&project, &project.start_scene).unwrap();
        let size = [800, 400];
        let free = ShotView::Free {
            eye: Vec3::new(0., 10., 10.),
            target: Vec3::new(10., 0., -20.),
            fov: 50.,
        }
        .runtime_camera(&runtime, size)
        .unwrap();
        let center = free
            .world_to_screen(Vec3::new(10., 0., -20.), size)
            .unwrap();
        assert!((center[0] - 400.).abs() < 0.5 && (center[1] - 200.).abs() < 0.5);
        assert!(free.eye().abs_diff_eq(Vec3::new(0., 10., 10.), 1e-4));
        assert_eq!(free.fov, 50.);
        assert_eq!(free.kind, SceneKind::ThreeD, "perspective");
        // Straight down still has a usable orientation.
        let down = ShotView::Free {
            eye: Vec3::new(0., 10., 0.),
            target: Vec3::ZERO,
            fov: 60.,
        }
        .runtime_camera(&runtime, size)
        .unwrap();
        assert!(down.forward().abs_diff_eq(Vec3::NEG_Y, 1e-4));
        for view in [
            ShotView::Free {
                eye: Vec3::ONE,
                target: Vec3::ONE,
                fov: 60.,
            },
            ShotView::Free {
                eye: Vec3::new(f32::NAN, 0., 0.),
                target: Vec3::ONE,
                fov: 60.,
            },
        ] {
            assert!(view.runtime_camera(&runtime, size).is_err());
        }

        let bounds = framed_bounds(runtime.scene(), &[]).unwrap();
        let inside = |camera: &CameraState| {
            let corners = crate::collider_debug::corners(bounds, false);
            corners.iter().all(|corner| {
                camera
                    .world_to_screen(*corner, size)
                    .is_some_and(|[x, y]| (0.0..=800.).contains(&x) && (0.0..=400.).contains(&y))
            })
        };
        let top = ShotView::Top(bounds)
            .runtime_camera(&runtime, size)
            .unwrap();
        assert!(top.forward().abs_diff_eq(Vec3::NEG_Y, 1e-4));
        assert_eq!(top.kind, SceneKind::TwoD, "orthographic");
        assert!(inside(&top));
        // -Z is up in the image.
        let far = top.world_to_screen(Vec3::new(10., 0., -40.), size).unwrap();
        let near = top.world_to_screen(Vec3::new(10., 0., 0.), size).unwrap();
        assert!(far[1] < near[1]);
        // The level is deeper than wide: the side view looks along -X.
        let side = ShotView::Side(bounds)
            .runtime_camera(&runtime, size)
            .unwrap();
        assert!(side.forward().abs_diff_eq(Vec3::NEG_X, 1e-4));
        assert!(inside(&side));
        let wide = Aabb {
            min: Vec3::new(-20., 0., -1.),
            max: Vec3::new(20., 2., 1.),
        };
        let side = ShotView::Side(wide).runtime_camera(&runtime, size).unwrap();
        assert!(side.forward().abs_diff_eq(Vec3::NEG_Z, 1e-4));
        assert!(
            (side.orthographic_size - (20. / 2. * 1.08 + 0.25)).abs() < 1e-4,
            "the width sets the scale: {}",
            side.orthographic_size
        );

        let mut flat = Project::new("Plano");
        flat.scenes[0].kind = SceneKind::TwoD;
        let runtime = Runtime::new(&flat, &flat.start_scene).unwrap();
        let top = ShotView::Top(bounds)
            .runtime_camera(&runtime, size)
            .unwrap();
        assert!(top.forward().abs_diff_eq(Vec3::NEG_Z, 1e-4), "the 2D plane");
        assert!(
            ShotView::Free {
                eye: Vec3::Z,
                target: Vec3::ZERO,
                fov: 60.,
            }
            .runtime_camera(&runtime, size)
            .unwrap_err()
            .contains("2D")
        );
    }

    #[test]
    fn ortho_and_orbit_frame_the_document_without_a_run() {
        let project = level(SceneKind::ThreeD);
        let scene = &project.scenes[0];
        let size = [600, 400];
        let bounds = Aabb {
            min: Vec3::new(-1., 0., -2.),
            max: Vec3::new(1., 3., 2.),
        };
        let corners = crate::collider_debug::corners(bounds, false);
        let inside = |camera: &CameraState| {
            corners.iter().all(|corner| {
                camera
                    .world_to_screen(*corner, size)
                    .is_some_and(|[x, y]| (0.0..=600.).contains(&x) && (0.0..=400.).contains(&y))
            })
        };
        for direction in CameraView::ALL {
            let camera = ShotView::Ortho {
                direction,
                bounds,
                turn: Quat::IDENTITY,
            }
            .camera(scene, None, size)
            .unwrap();
            assert_eq!(camera.kind, SceneKind::ThreeD, "{direction:?}");
            assert!(camera.orthographic_3d(), "{direction:?}");
            assert!(
                camera.forward().abs_diff_eq(-direction.axis(), 1e-5),
                "{direction:?}: {}",
                camera.forward()
            );
            assert!(inside(&camera), "{direction:?}");
            // Right and up in the image are the view's screen axes.
            let [right, up] = direction.screen_axes();
            let middle = camera
                .world_to_screen(Vec3::new(0., 1.5, 0.), size)
                .unwrap();
            let across = camera
                .world_to_screen(Vec3::new(0., 1.5, 0.) + right * 0.5, size)
                .unwrap();
            let above = camera
                .world_to_screen(Vec3::new(0., 1.5, 0.) + up * 0.5, size)
                .unwrap();
            assert!(across[0] > middle[0] + 1., "{direction:?}");
            assert!(above[1] < middle[1] - 1., "{direction:?}");
        }
        // The front view of a box 3 high and 2 wide on a wide image: the height sets the scale.
        let front = ShotView::Ortho {
            direction: CameraView::Front,
            bounds,
            turn: Quat::IDENTITY,
        }
        .camera(scene, None, size)
        .unwrap();
        assert!((front.orthographic_half_height() - 1.5 * ORTHO_MARGIN).abs() < 1e-4);

        let orbit = |yaw: f32, pitch: f32, fov: f32| {
            ShotView::Orbit {
                bounds,
                yaw,
                pitch,
                fov,
            }
            .camera(scene, None, size)
        };
        let from_right = orbit(90., 0., 50.).unwrap();
        assert_eq!(from_right.kind, SceneKind::ThreeD);
        assert!(!from_right.is_orthographic());
        assert!(from_right.forward().abs_diff_eq(Vec3::NEG_X, 1e-5));
        assert_eq!(from_right.fov, 50.);
        assert!(inside(&from_right));
        let above = orbit(30., 60., 40.).unwrap();
        assert!(
            above.forward().y < -0.8,
            "looking down: {}",
            above.forward()
        );
        assert!(inside(&above));
        // Straight above is held just short of the pole.
        let pole = orbit(0., 120., 60.).unwrap();
        assert!((pole.pitch - MAX_ORBIT_PITCH.to_radians()).abs() < 1e-6);
        assert!(orbit(f32::NAN, 0., 60.).is_err());

        let mut flat = Project::new("Plano");
        flat.scenes[0].kind = SceneKind::TwoD;
        let plane = &flat.scenes[0];
        let front = ShotView::Ortho {
            direction: CameraView::Front,
            bounds,
            turn: Quat::IDENTITY,
        }
        .camera(plane, None, size)
        .unwrap();
        assert!(
            front.forward().abs_diff_eq(Vec3::NEG_Z, 1e-4),
            "the 2D plane"
        );
        assert!((front.orthographic_size - 1.5 * ORTHO_MARGIN).abs() < 1e-4);
        let error = ShotView::Ortho {
            direction: CameraView::Top,
            bounds,
            turn: Quat::IDENTITY,
        }
        .camera(plane, None, size)
        .unwrap_err();
        assert!(error.contains("frente"), "{error}");
        let error = ShotView::Ortho {
            direction: CameraView::Front,
            bounds,
            turn: Quat::from_rotation_z(0.3),
        }
        .camera(plane, None, size)
        .unwrap_err();
        assert!(error.contains("align"), "{error}");
        assert!(
            ShotView::Orbit {
                bounds,
                yaw: 0.,
                pitch: 0.,
                fov: 60.
            }
            .camera(plane, None, size)
            .unwrap_err()
            .contains("2D")
        );
        assert!(
            ShotView::Ortho {
                direction: CameraView::Front,
                bounds,
                turn: Quat::IDENTITY,
            }
            .is_modeling()
        );
        assert!(!ShotView::Top(bounds).is_modeling());
    }

    /// The pistol of the agent's log: a slide 0.195 long, 0.03 high and 0.028 deep, alone in
    /// front of a stand a metre high. The ortho view used to add a quarter of a metre around
    /// whatever it framed, so the slide took a fifth of the image and the stand came in too.
    #[test]
    fn ortho_frames_a_small_piece_tightly_and_turns_with_it() {
        let mut project = level(SceneKind::ThreeD);
        let scene = &mut project.scenes[0];
        scene.entities.clear();
        let yaw = 19.4f32.to_radians();
        let mut stand = Entity::new("Suporte", Some(Primitive::Cube));
        stand.dimensions = [0.22, 1., 0.16];
        stand.transform.position = [0., 0.5, 0.];
        let mut slide = Entity::new("Ferrolho", Some(Primitive::Cube));
        slide.dimensions = [0.195, 0.03, 0.028];
        slide.transform.position = [0., 1.2, 0.];
        slide.transform.rotation = [0., yaw, 0.];
        let slide_id = slide.id.clone();
        scene.entities.extend([stand, slide]);
        let scene = &project.scenes[0];
        let size = [1024, 640];
        let aspect = 1024. / 640.;

        let bounds = framed_bounds(scene, std::slice::from_ref(&slide_id)).unwrap();
        let front = ShotView::Ortho {
            direction: CameraView::Front,
            bounds,
            turn: Quat::IDENTITY,
        }
        .camera(scene, None, size)
        .unwrap();
        let width = front.orthographic_half_height() * 2. * aspect;
        // Turned 19.4°, the slide spans 0.195 cos + 0.028 sin across the front view.
        let across = 0.195 * yaw.cos() + 0.028 * yaw.sin();
        assert!(
            (width - across * ORTHO_MARGIN).abs() < 1e-4,
            "{width} for {across}"
        );
        // The stand's top, 0.2 m below, stays out of the picture.
        assert!(
            front
                .world_to_screen(Vec3::new(0., 1.0, 0.), size)
                .is_none_or(|[_, y]| y > 640.)
        );

        // Turned with the slide, the view meets it square: its full length across, and its
        // own -Z as the view direction.
        let turn = Quat::from_rotation_y(yaw);
        let bounds = framed_bounds_turned(scene, std::slice::from_ref(&slide_id), turn).unwrap();
        assert!(
            ((bounds.max.x - bounds.min.x) - 0.195).abs() < 1e-5,
            "{bounds:?}"
        );
        assert!(
            ((bounds.max.z - bounds.min.z) - 0.028).abs() < 1e-5,
            "{bounds:?}"
        );
        let square = ShotView::Ortho {
            direction: CameraView::Front,
            bounds,
            turn,
        }
        .camera(scene, None, size)
        .unwrap();
        assert!(square.orthographic_3d());
        assert!(
            square.forward().abs_diff_eq(turn * Vec3::NEG_Z, 1e-5),
            "{}",
            square.forward()
        );
        assert!(
            square.right().abs_diff_eq(turn * Vec3::X, 1e-5),
            "{}",
            square.right()
        );
        let width = square.orthographic_half_height() * 2. * aspect;
        assert!((width - 0.195 * ORTHO_MARGIN).abs() < 1e-4, "{width}");
        // The slide's two ends sit on the image's middle row, the margin's width in from the
        // edges.
        let world = scene.world_matrix(&slide_id).unwrap();
        let ends = [-0.0975, 0.0975].map(|x| {
            square
                .world_to_screen(world.transform_point3(Vec3::new(x, 0., 0.)), size)
                .unwrap()
        });
        let margin = 1024. * (1. - 1. / ORTHO_MARGIN) / 2.;
        assert!((ends[0][0] - margin).abs() < 0.5, "{ends:?}");
        assert!((ends[1][0] - (1024. - margin)).abs() < 0.5, "{ends:?}");
        assert!((ends[0][1] - 320.).abs() < 0.5, "{ends:?}");
        // From the top, turned, the slide's +X still runs right.
        let top = ShotView::Ortho {
            direction: CameraView::Top,
            bounds,
            turn,
        }
        .camera(scene, None, size)
        .unwrap();
        assert!(top.forward().abs_diff_eq(Vec3::NEG_Y, 1e-5));
        assert!(top.right().abs_diff_eq(turn * Vec3::X, 1e-5));

        // A point is still framed, in a view a centimetre high.
        let dot = Aabb::from_center_half(Vec3::ONE, Vec3::ZERO);
        let tiny = ShotView::Ortho {
            direction: CameraView::Front,
            bounds: dot,
            turn: Quat::IDENTITY,
        }
        .camera(scene, None, size)
        .unwrap();
        assert!((tiny.orthographic_half_height() * 2. - ORTHO_MIN_HEIGHT).abs() < 1e-6);
        assert_eq!(held_fov(7.), 10.);
        assert_eq!(held_fov(200.), 150.);
        assert_eq!(held_fov(45.), 45.);
    }

    #[test]
    fn tiles_fill_a_square_grid_row_by_row() {
        assert_eq!(tile_grid(1), [1, 1]);
        assert_eq!(tile_grid(2), [2, 1]);
        assert_eq!(tile_grid(3), [2, 2]);
        assert_eq!(tile_grid(5), [3, 2]);
        assert_eq!(tile_grid(9), [3, 3]);
        let size = [2, 1];
        let images: Vec<Vec<u8>> = (1..=3u8).map(|i| [i, i, i, 255].repeat(2)).collect();
        let Tiled {
            pixels,
            size: total,
            grid,
        } = tile(&images, size).unwrap();
        assert_eq!((total, grid), ([4, 2], [2, 2]));
        let at = |x: usize, y: usize| pixels[(y * 4 + x) * 4];
        assert_eq!([at(0, 0), at(1, 0), at(2, 0), at(3, 0)], [1, 1, 2, 2]);
        assert_eq!([at(0, 1), at(1, 1)], [3, 3]);
        assert_eq!(&pixels[(4 + 2) * 4..(4 + 3) * 4], &EMPTY_TILE);
        assert!(tile(&[], size).is_err());
        assert!(tile(&vec![vec![0; 8]; 10], size).is_err());
        let error = tile(&vec![vec![0; 3000 * 4 * 16]; 4], [3000, 16]).unwrap_err();
        assert!(error.contains("6000"), "{error}");
    }
}
