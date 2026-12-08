//! Shared native WGPU rendering for OXY Engine, Studio and the standalone player.
//! No editor state is read here. Meshes use real perspective/depth and stable UVs.
pub mod branding;
mod cache;
pub mod camera;
pub mod collider_debug;
mod component_overlay;
mod display;
pub mod game_ui;
pub mod input;
pub mod labels;
mod marked_area;
pub mod mesh;
pub mod mesh_selection;
pub mod offscreen;
pub mod sky;
pub mod theme;
pub use camera::{CameraState, CameraView};
pub use display::{DISPLAY_MODES, Display, DisplayMode, Ghost, ReferencePlane, seen_side};
pub use game_ui::GameUi;
pub use game_ui::pick_ui;
pub use marked_area::MarkedArea;
#[cfg(test)]
mod gpu_test;

use cache::{DynamicBuffer, EdgeCache, GeometryCache, GpuMesh, InstanceData, MeshVertex};
pub use egui_wgpu::RenderState;
use egui_wgpu::wgpu;
use glam::{Mat4, Vec2, Vec3};
#[cfg(test)]
use oxy_core::document::Primitive;
use oxy_core::document::{Background, Entity, Id, Project, Scene, SceneKind};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
    lit: f32,
}

impl Vertex {
    fn line(position: Vec3, color: [f32; 4]) -> Self {
        Self {
            position: position.to_array(),
            normal: [0., 1., 0.],
            uv: [0.; 2],
            color,
            lit: 0.,
        }
    }
}

struct TextureEntry {
    _texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}
struct TextureOverride {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}
struct Target {
    _color: wgpu::Texture,
    view: wgpu::TextureView,
    _depth: wgpu::Texture,
    depth_view: wgpu::TextureView,
    size: [u32; 2],
    id: egui::TextureId,
}
struct Draw {
    mesh: Arc<GpuMesh>,
    instance: u32,
    texture: wgpu::BindGroup,
}

/// Frame counts describe actual submitted draws, including non-empty debug line batches.
/// Upload/hit/allocation counters are cumulative since this renderer was created.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RendererStats {
    pub visible_objects: u64,
    pub draw_calls: u64,
    /// Those of them that darkened a piece past the area marked on its texture.
    pub marked_draws: u64,
    pub vertices: u64,
    pub triangles: u64,
    pub meshes: usize,
    /// Asset texture resources; distinct filtering modes each occupy one cache entry.
    pub textures: usize,
    pub cached_vertices: u64,
    pub cached_triangles: u64,
    pub mesh_cache_hits: u64,
    pub mesh_uploads: u64,
    pub texture_cache_hits: u64,
    pub texture_uploads: u64,
    pub instance_uploads: u64,
    /// Edge lists built for an editor view that shows the edges of the pieces.
    pub edge_uploads: u64,
    pub line_uploads: u64,
    pub uniform_uploads: u64,
    /// Vertex, index, instance, line and camera buffers; excludes egui and readback buffers.
    pub buffer_allocations: u64,
    /// Cumulative component stream/flag uploads; separate from rendered surface uploads.
    pub component_mesh_uploads: u64,
    pub component_selection_uploads: u64,
    /// Component draw submissions in the current frame, including private 2D depth replay.
    pub component_draw_calls: u64,
    /// Actual allocated component instance/flag buffer sizes, not measured VRAM.
    pub component_buffer_bytes: u64,
}

/// What an editor view draws in place of the scene's own background and grid. `color` is a flat
/// backdrop; without it the scene keeps its background. The colors are the ones the screen
/// shows: the target is Rgba8Unorm and egui draws its bytes as they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackgroundOverride {
    pub color: Option<egui::Color32>,
    pub grid: egui::Color32,
}

/// The one light of a lit surface, as `fs_main` (shader.wgsl) draws it: toward this world
/// direction (normalized there), a face shows its colour times
/// `AMBIENT + (1 - AMBIENT) × max(n · l, 0)`, so a face turned away keeps `AMBIENT` of it.
pub const LIGHT_TOWARD: [f32; 3] = [0.45, 0.8, 0.55];
pub const AMBIENT: f32 = 0.35;

/// The Studio's neutral backdrop, as its stage shows it: the editor and the captures of the
/// document draw it in place of the scene's sky in 3D scenes.
pub const STUDIO_NEUTRAL: BackgroundOverride = BackgroundOverride {
    color: Some(theme::STUDIO_STAGE),
    grid: theme::STUDIO_GRID,
};

pub struct Renderer {
    components: component_overlay::ComponentOverlay,
    last_draws: Vec<Draw>,
    last_kind: SceneKind,
    /// How the last render drew the selected piece, for the component overlay to stand on.
    last_selected: Option<component_overlay::DrawnPiece>,
    /// Whether the last render pushed the faces back under their edges (`FACES_UNDER_EDGES`).
    last_faces_under_edges: bool,
    last_entity_count: usize,
    pipeline_3d: wgpu::RenderPipeline,
    pipeline_2d: wgpu::RenderPipeline,
    pipeline_lines: wgpu::RenderPipeline,
    pipeline_lines_tested: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    last_view: [f32; 16],
    uniform_layout: wgpu::BindGroupLayout,
    uniform_group: wgpu::BindGroup,
    geometry: GeometryCache,
    instances: DynamicBuffer,
    grid: DynamicBuffer,
    overlays: DynamicBuffer,
    stats: RendererStats,
    texture_layout: wgpu::BindGroupLayout,
    textures: HashMap<(Id, bool), TextureEntry>,
    overrides: HashMap<Id, TextureOverride>,
    white: TextureEntry,
    target: Target,
    preview_target: Option<Target>,
    project_root: PathBuf,
    errors: Vec<String>,
    /// Grid is normally visible for editing and disabled for gameplay.
    pub show_grid: bool,
    /// Whether what stands in front of the selection box hides it, as the piece hides its own
    /// far edges. Off, the box shows through everything so that a selection is never lost.
    pub hide_selection_behind: bool,
    /// Whether the selected piece gets its box. Captures that highlight components of the
    /// piece turn it off around their render: the components are what they show.
    pub selection_box: bool,
    /// Whether the component overlay draws the selection to be told apart on any material, a
    /// dark-and-light outline over a stronger fill, as the captures agents read do; the
    /// Estúdio's own view keeps its pale tint. Set around the overlay that wants it.
    pub emphasized_components: bool,
    /// Set only around the render that wants it: previews, tests and captures see the scene.
    background_override: Option<BackgroundOverride>,
    /// How this render draws the pieces. Set around the render of an editor view that asks for
    /// another way and put back after it: everything else draws them as the game does.
    pub display: Display,
    /// A picture behind the pieces, set and taken away around the same render.
    pub reference: Option<ReferencePlane>,
    /// The onion skin of the Animação tab, set and taken away around the same render.
    pub ghosts: Vec<Ghost>,
    /// Pieces whose faces keep the opacity of their material whatever the display asks, set
    /// and taken away around the same render: a result still being drawn over a reference
    /// picture lets the picture show through it, in Sólido too.
    pub see_through: Vec<Id>,
    /// The area marked on the texture of a piece, set and taken away around the same render:
    /// where that texture shows, the piece is darker past the area.
    pub marked_area: Option<MarkedArea>,
    /// Made by the first frame with an area.
    area_pass: Option<marked_area::AreaPass>,
    reference_images: HashMap<u64, TextureEntry>,
    edges: EdgeCache,
    /// For the pipelines only an editor view asks for, made when one first does.
    pipeline_layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    display_pipelines: Option<display::DisplayPipelines>,
    debug_colliders: bool,
    physics_debug: std::cell::RefCell<Option<oxy_core::physics3d::PhysicsWorld>>,
    /// Draws the game interface and the collider view on captures; created by the first one
    /// that asks for them.
    capture_painter: Option<offscreen::CapturePainter>,
    /// The sky, made by the first frame that shows it; Err when it could not be made, which
    /// was reported then.
    sky: Option<Result<sky::SkyPass, ()>>,
}

impl Renderer {
    pub fn new(rs: &RenderState) -> Self {
        let device = &rs.device;
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("OXY camera layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("OXY texture layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OXY camera"),
            contents: bytemuck::cast_slice(&Mat4::IDENTITY.to_cols_array()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let uniform_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("OXY camera group"),
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("OXY shared graphics layout"),
            bind_group_layouts: &[&uniform_layout, &texture_layout],
            push_constant_ranges: &[],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OXY material shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let make = |depth, shape| {
            let bias = Default::default();
            make_pipeline(device, &layout, &shader, &shader, depth, shape, bias)
        };
        let pipeline_3d = make(DepthUse::Written, Shape::Pieces);
        let pipeline_2d = make(DepthUse::Ignored, Shape::Pieces);
        let pipeline_lines = make(DepthUse::Ignored, Shape::Lines);
        let pipeline_lines_tested = make(DepthUse::Tested, Shape::Lines);
        let white = upload_texture(rs, &texture_layout, 1, 1, &[255; 4], true);
        let target = make_target(rs, [1, 1], None);
        Self {
            components: component_overlay::ComponentOverlay::new(
                device,
                &uniform_layout,
                &texture_layout,
            ),
            last_draws: Vec::new(),
            last_kind: SceneKind::ThreeD,
            last_selected: None,
            last_faces_under_edges: false,
            last_entity_count: 0,
            pipeline_3d,
            pipeline_2d,
            pipeline_lines,
            pipeline_lines_tested,
            uniform,
            last_view: Mat4::IDENTITY.to_cols_array(),
            uniform_layout,
            uniform_group,
            geometry: GeometryCache::default(),
            instances: DynamicBuffer::new(device, "OXY object instance stream"),
            grid: DynamicBuffer::new(device, "OXY persistent grid vertices"),
            overlays: DynamicBuffer::new(device, "OXY persistent overlay vertices"),
            stats: RendererStats {
                buffer_allocations: 4,
                ..Default::default()
            },
            texture_layout,
            textures: HashMap::new(),
            overrides: HashMap::new(),
            white,
            target,
            preview_target: None,
            project_root: PathBuf::new(),
            errors: Vec::new(),
            show_grid: true,
            hide_selection_behind: false,
            selection_box: true,
            emphasized_components: false,
            background_override: None,
            display: Display::default(),
            reference: None,
            ghosts: Vec::new(),
            see_through: Vec::new(),
            marked_area: None,
            area_pass: None,
            reference_images: HashMap::new(),
            edges: EdgeCache::default(),
            pipeline_layout: layout,
            shader,
            display_pipelines: None,
            debug_colliders: false,
            physics_debug: Default::default(),
            capture_painter: None,
            sky: None,
        }
    }

    pub fn stats(&self) -> RendererStats {
        let (meshes, cached_vertices, cached_triangles) = self.geometry.counts();
        RendererStats {
            component_buffer_bytes: self.components.bytes(),
            meshes,
            textures: self.textures.len(),
            cached_vertices,
            cached_triangles,
            ..self.stats
        }
    }

    pub fn invalidate_texture(&mut self, id: &str) {
        self.textures.retain(|(key, _), _| key != id);
        if let Some(capture) = &mut self.capture_painter {
            capture.forget_image(Some(id));
        }
    }

    pub fn clear_texture_override(&mut self, id: &str) {
        self.overrides.remove(id);
        self.invalidate_texture(id);
    }

    /// Call only after the entire project save succeeds. Cached GPU textures stay
    /// intact; a later cache miss reads the now-current PNG from the project.
    pub fn release_saved_texture_pixels(&mut self) -> usize {
        let released = self.texture_override_bytes();
        // Captures read interface images from the files, which now hold the painting.
        if let Some(capture) = &mut self.capture_painter {
            for id in self.overrides.keys() {
                capture.forget_image(Some(id));
            }
        }
        self.overrides.clear();
        released
    }

    /// The pixels last sent for the texture `id` in place of its file's, until a save lets go
    /// of them.
    pub fn texture_override(&self, id: &str) -> Option<&[u8]> {
        self.overrides.get(id).map(|entry| &entry.pixels[..])
    }

    /// CPU RGBA allocations retained for unsaved painting, excluding GPU resources.
    pub fn texture_override_bytes(&self) -> usize {
        self.overrides
            .values()
            .map(|entry| entry.pixels.capacity())
            .sum()
    }

    pub fn clear_textures(&mut self) {
        self.textures.clear();
        self.overrides.clear();
        if let Some(capture) = &mut self.capture_painter {
            capture.forget_image(None);
        }
    }

    /// In-memory painting never writes the source PNG. A document save commits pixels separately.
    pub fn set_texture_pixels(
        &mut self,
        rs: &RenderState,
        id: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
        nearest: bool,
    ) -> Result<(), String> {
        let limit = rs.device.limits().max_texture_dimension_2d;
        if width == 0
            || height == 0
            || width > limit
            || height > limit
            || width as usize * height as usize * 4 != rgba.len()
        {
            return Err("Dimensões ou pixels da textura inválidos para a GPU".into());
        }
        let unchanged = self.overrides.get(id).is_some_and(|pixels| {
            pixels.width == width && pixels.height == height && pixels.pixels == rgba
        });
        if !unchanged {
            // Brush strokes update existing allocations, including both cached sampling modes.
            self.textures.retain(|(key, _), entry| {
                key != id || (entry._texture.width() == width && entry._texture.height() == height)
            });
            for ((key, _), entry) in &self.textures {
                if key == id {
                    write_texture_pixels(rs, &entry._texture, width, height, rgba);
                    self.stats.texture_uploads += 1;
                }
            }
            self.overrides.insert(
                id.to_owned(),
                TextureOverride {
                    width,
                    height,
                    pixels: rgba.to_vec(),
                },
            );
        }
        self.textures
            .entry((id.to_owned(), nearest))
            .or_insert_with(|| {
                self.stats.texture_uploads += 1;
                upload_texture(rs, &self.texture_layout, width, height, rgba, nearest)
            });
        Ok(())
    }

    pub fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }

    pub fn set_background_override(&mut self, background: Option<BackgroundOverride>) {
        self.background_override = background;
    }

    fn texture(
        &mut self,
        rs: &RenderState,
        project: &Project,
        root: &Path,
        id: Option<&str>,
        nearest: bool,
    ) -> wgpu::BindGroup {
        let Some(id) = id else {
            return self.white.bind_group.clone();
        };
        let key = (id.to_owned(), nearest);
        if !self.textures.contains_key(&key) {
            let loaded = if let Some(pixels) = self.overrides.get(id) {
                Ok((pixels.width, pixels.height, pixels.pixels.clone()))
            } else {
                project
                    .asset(id)
                    .ok_or_else(|| format!("Referência de textura ausente: {id}"))
                    .and_then(|asset| {
                        oxy_core::names::resolve(root, &asset.path)
                            .map_err(|error| error.to_string())
                            .and_then(|path| image::open(path).map_err(|error| error.to_string()))
                            .map_err(|error| format!("Textura {}: {error}", asset.name))
                    })
                    .map(|image| {
                        let image = image.to_rgba8();
                        (image.width(), image.height(), image.into_raw())
                    })
            };
            let pixels = loaded.and_then(|(width, height, pixels)| {
                let limit = rs.device.limits().max_texture_dimension_2d;
                if width > limit || height > limit {
                    Err(format!(
                        "Textura {id} excede o limite de {limit} pixels da GPU"
                    ))
                } else {
                    Ok((width, height, pixels))
                }
            });
            let entry = match pixels {
                Ok((width, height, pixels)) => {
                    upload_texture(rs, &self.texture_layout, width, height, &pixels, nearest)
                }
                Err(error) => {
                    self.errors.push(error);
                    upload_texture(
                        rs,
                        &self.texture_layout,
                        2,
                        2,
                        &[
                            255, 0, 190, 255, 30, 30, 30, 255, 30, 30, 30, 255, 255, 0, 190, 255,
                        ],
                        nearest,
                    )
                }
            };
            self.textures.insert(key.clone(), entry);
            self.stats.texture_uploads += 1;
        } else {
            self.stats.texture_cache_hits += 1;
        }
        self.textures[&key].bind_group.clone()
    }

    /// One extra output, sharing all geometry, textures, pipelines and buffers.
    /// Commands are submitted before the next view; no GPU readback is involved.
    pub fn render_preview(
        &mut self,
        rs: &RenderState,
        project: &Project,
        scene: &Scene,
        root: &Path,
        camera: &CameraState,
        size: [u32; 2],
    ) -> egui::TextureId {
        let mut target = self
            .preview_target
            .take()
            .unwrap_or_else(|| make_target(rs, [1, 1], None));
        std::mem::swap(&mut self.target, &mut target);
        let grid = self.show_grid;
        let debug = self.debug_colliders;
        self.show_grid = false;
        // A preview shows the scene as the game draws it, whatever the view beside it asks for.
        let display = std::mem::take(&mut self.display);
        let reference = self.reference.take();
        let ghosts = std::mem::take(&mut self.ghosts);
        let see_through = std::mem::take(&mut self.see_through);
        let marked_area = self.marked_area.take();
        let result = self.render(rs, project, scene, root, camera, size, None, false);
        self.display = display;
        self.reference = reference;
        self.ghosts = ghosts;
        self.see_through = see_through;
        self.marked_area = marked_area;
        self.show_grid = grid;
        self.debug_colliders = debug;
        std::mem::swap(&mut self.target, &mut target);
        self.preview_target = Some(target);
        result
    }
    pub fn close_preview(&mut self, rs: &RenderState) {
        if let Some(target) = self.preview_target.take() {
            rs.renderer.write().free_texture(&target.id);
        }
    }
    /// Draw into a color/depth target, then expose it as a native egui texture.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        rs: &RenderState,
        project: &Project,
        scene: &Scene,
        root: &Path,
        camera: &CameraState,
        size: [u32; 2],
        selected: Option<Id>,
        debug_colliders: bool,
    ) -> egui::TextureId {
        self.debug_colliders = debug_colliders;
        if self.project_root != root {
            self.textures.clear();
            self.components.clear();
            self.project_root = root.to_owned();
        }
        let limit = rs.device.limits().max_texture_dimension_2d.min(8192);
        let factor = (limit as f32 / size[0].max(size[1]).max(1) as f32).min(1.);
        let size = [
            (size[0] as f32 * factor).round().max(1.) as u32,
            (size[1] as f32 * factor).round().max(1.) as u32,
        ];
        if self.target.size != size {
            self.target = make_target(rs, size, Some(self.target.id));
        }
        let view = camera.matrix(size).to_cols_array();
        if self.last_view != view {
            rs.queue
                .write_buffer(&self.uniform, 0, bytemuck::cast_slice(&view));
            self.last_view = view;
            self.stats.uniform_uploads += 1;
        }
        self.stats.visible_objects = 0;
        self.stats.component_draw_calls = 0;
        self.last_kind = scene.kind;
        self.last_selected = None;
        self.stats.draw_calls = 0;
        self.stats.vertices = 0;
        self.stats.triangles = 0;
        let display = self.display;
        let mut instances = Vec::new();
        let mut draws = Vec::new();
        // The instance of the piece with an area marked on the texture it shows.
        let mut marked = None;
        let mut edge_draws = Vec::new();
        let entities = prepare_scene(scene, camera);
        self.last_entity_count = entities.len();
        for (order, entity) in entities.iter().enumerate() {
            let world = entity.world;
            let world = world * Mat4::from_scale(Vec3::from(entity.dimensions));
            if selected.as_ref() == Some(&entity.id) {
                self.last_selected = Some(component_overlay::DrawnPiece {
                    order: order as u32,
                    world: entity.world,
                    instance: world,
                    dimensions: Vec3::from(entity.dimensions),
                    key: mesh::MeshKey::for_entity(entity),
                });
            }
            let (mesh, hit) = self.geometry.get(&rs.device, entity);
            if mesh.index_count == 0 {
                continue;
            }
            self.stats.mesh_cache_hits += u64::from(hit);
            self.stats.mesh_uploads += u64::from(!hit);
            self.stats.buffer_allocations += 2 * u64::from(!hit);
            self.stats.visible_objects += 1;
            if display.fills() {
                self.stats.vertices += u64::from(mesh.vertex_count);
                self.stats.triangles += u64::from(mesh.index_count / 3);
            }
            let mut color = display.piece_color(entity.material.color);
            if self.see_through.contains(&entity.id) {
                color[3] = color[3].min(entity.material.color[3]);
            }
            let instance = instances.len() as u32;
            let area = self.marked_area.as_ref();
            if let Some(area) = area.filter(|area| area.piece == entity.id)
                && entity.material.texture.is_some()
                && display.textured()
            {
                marked = Some((instance, area.pixels));
            }
            instances.push(InstanceData {
                world: world.to_cols_array_2d(),
                normal: world.inverse().transpose().to_cols_array_2d(),
                color,
                parameters: [
                    if scene.kind == SceneKind::ThreeD {
                        1.
                    } else {
                        0.
                    },
                    0.,
                    0.,
                    order as f32,
                ],
            });
            draws.push(Draw {
                mesh,
                instance,
                texture: self.texture(
                    rs,
                    project,
                    root,
                    entity
                        .material
                        .texture
                        .as_deref()
                        .filter(|_| display.textured()),
                    entity.material.nearest,
                ),
            });
            if display.shows_edges() {
                let (edges, hit) = self.edges.get(&rs.device, entity);
                self.stats.edge_uploads += u64::from(!hit);
                self.stats.buffer_allocations += 2 * u64::from(!hit);
                if edges.index_count > 0 {
                    self.stats.vertices += u64::from(edges.index_count);
                    // The piece's own place, in the colour of the lines and with no shading.
                    let instance = instances.len() as u32;
                    instances.push(InstanceData {
                        world: world.to_cols_array_2d(),
                        normal: Mat4::IDENTITY.to_cols_array_2d(),
                        color: display.edge_color(),
                        parameters: [0., 0., 0., order as f32],
                    });
                    edge_draws.push(display::EdgeDraw { edges, instance });
                }
            }
        }
        // The ghosts: the edges of a shown piece, placed and coloured by their own instance.
        let mut ghost_draws = Vec::new();
        let ghosts = std::mem::take(&mut self.ghosts);
        for ghost in &ghosts {
            let Some((order, entity)) = entities
                .iter()
                .enumerate()
                .find(|(_, entity)| entity.id == ghost.piece)
            else {
                continue;
            };
            let (edges, hit) = self.edges.get(&rs.device, entity);
            self.stats.edge_uploads += u64::from(!hit);
            self.stats.buffer_allocations += 2 * u64::from(!hit);
            if edges.index_count == 0 {
                continue;
            }
            let world = ghost.world * Mat4::from_scale(Vec3::from(entity.dimensions));
            let instance = instances.len() as u32;
            instances.push(InstanceData {
                world: world.to_cols_array_2d(),
                normal: Mat4::IDENTITY.to_cols_array_2d(),
                color: ghost.color,
                parameters: [0., 0., 0., order as f32],
            });
            ghost_draws.push(display::EdgeDraw { edges, instance });
        }
        self.ghosts = ghosts;
        let reference = self.reference_draw();
        self.prepare_display(rs, display, reference.is_some(), !ghost_draws.is_empty());
        // The same choice the pass below makes for the faces.
        self.last_faces_under_edges = scene.kind == SceneKind::ThreeD
            && display.fills()
            && display.shows_edges()
            && self.display_pipelines.is_some();
        // As the pipelines of the faces below have it, for the one of the marked piece.
        let (depth, bias) = if scene.kind != SceneKind::ThreeD {
            (DepthUse::Ignored, Default::default())
        } else if self.last_faces_under_edges {
            (DepthUse::Written, display::FACES_UNDER_EDGES)
        } else {
            (DepthUse::Written, Default::default())
        };
        if let Some((_, pixels)) = marked {
            self.prepare_area(rs, pixels, depth, bias);
        }
        self.stats.marked_draws = u64::from(marked.is_some());
        // The picture leads the buffer of the grid: both are drawn behind the pieces.
        let mut grid = Vec::new();
        if let Some((vertices, _)) = &reference {
            grid.extend(vertices);
        }
        let reference_vertices = grid.len() as u32;
        if self.show_grid {
            let color = self
                .background_override
                .map(|background| grid_rgba(background.grid));
            grid_lines(&mut grid, camera, scene.kind, size, color);
        }
        let mut overlays = Vec::new();
        if let Some(selected) = selected.as_deref().filter(|_| self.selection_box) {
            for entity in &entities {
                if entity.id == selected
                    && let Ok(world) = scene.world_matrix(&entity.id)
                {
                    let world = world * Mat4::from_scale(Vec3::from(entity.dimensions));
                    let (min, max) = entity
                        .mesh
                        .as_ref()
                        .and_then(|m| m.prepared().bounds)
                        .unwrap_or((Vec3::splat(-0.5), Vec3::splat(0.5)));
                    box_lines(
                        &mut overlays,
                        min,
                        max,
                        world,
                        [1., 0.7, 0.24, 1.],
                        scene.kind == SceneKind::TwoD,
                    );
                }
            }
        }
        if self.hide_selection_behind {
            pull_toward_eye(&mut overlays, camera);
        }
        let (allocated, uploaded) = self.instances.update(rs, bytemuck::cast_slice(&instances));
        self.stats.buffer_allocations += u64::from(allocated);
        self.stats.instance_uploads += u64::from(uploaded);
        for (buffer, vertices) in [(&mut self.grid, &grid), (&mut self.overlays, &overlays)] {
            let (allocated, uploaded) = buffer.update(rs, bytemuck::cast_slice(vertices));
            self.stats.buffer_allocations += u64::from(allocated);
            self.stats.line_uploads += u64::from(uploaded);
            if !vertices.is_empty() {
                self.stats.draw_calls += 1;
                self.stats.vertices += vertices.len() as u64;
            }
        }
        if reference_vertices > 0 && grid.len() as u32 > reference_vertices {
            // The picture and the grid share a buffer, not a draw.
            self.stats.draw_calls += 1;
        }
        if display.fills() {
            self.stats.draw_calls += draws.len() as u64;
        }
        self.stats.draw_calls += (edge_draws.len() + ghost_draws.len()) as u64;
        let (clear, sky) = self.background(rs, scene, camera, size);
        let mut encoder = rs
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("OXY viewport encoder"),
            });
        {
            let attachments = [Some(wgpu::RenderPassColorAttachment {
                view: &self.target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("OXY real 2D/3D viewport"),
                color_attachments: &attachments,
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if sky && let Some(Ok(sky)) = &self.sky {
                sky.draw(&mut pass);
            }
            pass.set_bind_group(0, &self.uniform_group, &[]);
            pass.set_bind_group(1, &self.white.bind_group, &[]);
            if let (Some((_, picture)), Some(pipelines)) = (&reference, &self.display_pipelines) {
                pass.set_pipeline(pipelines.reference());
                pass.set_bind_group(1, picture, &[]);
                pass.set_vertex_buffer(0, self.grid.buffer.slice(..));
                pass.draw(0..reference_vertices, 0..1);
                pass.set_bind_group(1, &self.white.bind_group, &[]);
            }
            if grid.len() as u32 > reference_vertices {
                pass.set_pipeline(&self.pipeline_lines);
                pass.set_vertex_buffer(0, self.grid.buffer.slice(..));
                pass.draw(reference_vertices..grid.len() as u32, 0..1);
            }
            pass.set_vertex_buffer(1, self.instances.buffer.slice(..));
            if display.fills() {
                let faces = match &self.display_pipelines {
                    _ if scene.kind != SceneKind::ThreeD => &self.pipeline_2d,
                    Some(pipelines) if display.shows_edges() => pipelines.faces_under_edges(),
                    _ => &self.pipeline_3d,
                };
                pass.set_pipeline(faces);
                for draw in &draws {
                    let area = self.area_pass.as_ref();
                    let area = area.filter(|_| marked.is_some_and(|m| m.0 == draw.instance));
                    if let Some(area) = area {
                        area.begin(&mut pass, depth, bias);
                    }
                    pass.set_vertex_buffer(0, draw.mesh.vertices.slice(..));
                    pass.set_index_buffer(draw.mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.set_bind_group(1, &draw.texture, &[]);
                    // Keep material/layer ordering. Adjacent compatible draws can later be
                    // batched simply by widening this instance range, without another vertex
                    // format change.
                    pass.draw_indexed(
                        0..draw.mesh.index_count,
                        0,
                        draw.instance..draw.instance + 1,
                    );
                    if area.is_some() {
                        pass.set_pipeline(faces);
                    }
                }
            }
            if !edge_draws.is_empty()
                && let Some(pipelines) = &self.display_pipelines
            {
                // After every face, so a piece hides the edges of the pieces behind it too.
                pass.set_pipeline(pipelines.edges(display));
                pass.set_bind_group(1, &self.white.bind_group, &[]);
                for draw in &edge_draws {
                    pass.set_vertex_buffer(0, draw.edges.vertices.slice(..));
                    pass.set_index_buffer(draw.edges.indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(
                        0..draw.edges.index_count,
                        0,
                        draw.instance..draw.instance + 1,
                    );
                }
            }
            if !ghost_draws.is_empty()
                && let Some(pipelines) = &self.display_pipelines
            {
                // Over everything: a ghost reads through the pose it stands in.
                pass.set_pipeline(pipelines.ghosts());
                pass.set_bind_group(1, &self.white.bind_group, &[]);
                for draw in &ghost_draws {
                    pass.set_vertex_buffer(0, draw.edges.vertices.slice(..));
                    pass.set_index_buffer(draw.edges.indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(
                        0..draw.edges.index_count,
                        0,
                        draw.instance..draw.instance + 1,
                    );
                }
            }
            if !overlays.is_empty() {
                pass.set_pipeline(if self.hide_selection_behind {
                    &self.pipeline_lines_tested
                } else {
                    &self.pipeline_lines
                });
                pass.set_bind_group(1, &self.white.bind_group, &[]);
                pass.set_vertex_buffer(0, self.overlays.buffer.slice(..));
                pass.draw(0..overlays.len() as u32, 0..1);
            }
        }
        rs.queue.submit([encoder.finish()]);
        self.last_draws = draws;
        self.target.id
    }
    /// The color the target is cleared to, and whether the sky is drawn over it.
    fn background(
        &mut self,
        rs: &RenderState,
        scene: &Scene,
        camera: &CameraState,
        size: [u32; 2],
    ) -> (wgpu::Color, bool) {
        let (color, directions) = backdrop(scene, camera, size, self.background_override);
        let mut drawn = false;
        if let Some(directions) = directions {
            if self.sky.is_none() {
                let made = sky::SkyPass::new(rs, &self.texture_layout);
                self.sky = Some(made.map_err(|error| self.errors.push(error)));
            }
            if let Some(Ok(pass)) = &mut self.sky {
                if pass.aim(rs, directions) {
                    self.stats.uniform_uploads += 1;
                }
                self.stats.draw_calls += 1;
                drawn = true;
            }
        }
        let [r, g, b, _] = color.map(f64::from);
        (wgpu::Color { r, g, b, a: 1. }, drawn)
    }
    /// Complete the debug_colliders path after the viewport image/game UI is drawn.
    /// Stroke widths are logical screen points, independent of zoom and scene depth.
    pub fn draw_colliders(
        &self,
        ui: &egui::Ui,
        scene: &Scene,
        camera: &CameraState,
        rect: egui::Rect,
        selected: &[Id],
        show_disabled: bool,
    ) -> collider_debug::OverlayFrame {
        self.draw_runtime_colliders(ui, scene, camera, rect, selected, show_disabled, None)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn draw_runtime_colliders(
        &self,
        ui: &egui::Ui,
        scene: &Scene,
        camera: &CameraState,
        rect: egui::Rect,
        selected: &[Id],
        show_disabled: bool,
        runtime_world: Option<&oxy_core::physics3d::PhysicsWorld>,
    ) -> collider_debug::OverlayFrame {
        let mut overlay = collider_debug::draw(
            ui,
            scene,
            camera,
            rect,
            self.debug_colliders,
            selected,
            show_disabled,
        );
        if !self.debug_colliders && selected.is_empty() {
            return overlay;
        }
        if scene
            .entities
            .iter()
            .any(|e| e.physics3d.is_some() || e.character3d.is_some())
        {
            let mut cache = self.physics_debug.borrow_mut();
            let include_disabled = runtime_world.is_some()
                && scene.entities.iter().any(|e| {
                    (e.physics3d.as_ref().is_some_and(|c| !c.enabled)
                        || e.character3d.as_ref().is_some_and(|c| !c.body.enabled))
                        && (show_disabled || selected.contains(&e.id))
                });
            if runtime_world.is_none() || include_disabled {
                let world = cache.get_or_insert_with(oxy_core::physics3d::PhysicsWorld::new);
                if let Err(error) = world.sync_scene(scene, true) {
                    overlay.errors.push(error);
                    return overlay;
                }
            }
            let world = runtime_world.or(cache.as_ref()).unwrap();
            let disabled = include_disabled.then(|| cache.as_ref()).flatten();
            let painter = ui.painter().with_clip_rect(rect);
            let actual = oxy_core::scene_view::SceneView::new(scene);
            let view = camera.scene_view(scene);
            for body in world.debug_shapes().chain(
                disabled
                    .into_iter()
                    .flat_map(|w| w.debug_shapes())
                    .filter(|b| {
                        view.entity(b.id).is_some_and(|e| {
                            e.physics3d.as_ref().is_some_and(|c| !c.enabled)
                                || e.character3d.as_ref().is_some_and(|c| !c.body.enabled)
                        })
                    }),
            ) {
                let Some(entity) = view.entity(body.id) else {
                    continue;
                };
                let movement = entity
                    .character3d
                    .as_ref()
                    .and_then(|c| c.body.collider(false, c.crouch_height).ok());
                let Some(config) = movement.as_ref().or(entity.physics3d.as_ref()) else {
                    continue;
                };
                let active = selected.iter().any(|id| id == body.id);
                if !(active || self.debug_colliders && (config.enabled || show_disabled)) {
                    continue;
                }
                let color = if config.sensor {
                    egui::Color32::YELLOW
                } else {
                    egui::Color32::LIGHT_GREEN
                };
                let color = if config.enabled {
                    color
                } else {
                    color.gamma_multiply(0.45)
                };
                // Match the visible interpolated root/platform while retaining
                // the runtime's actual posture/shape. Never rebuild its mesh.
                let delta = view
                    .world_matrix(body.id)
                    .ok()
                    .zip(actual.world_matrix(body.id).ok())
                    .map(|(shown, current)| shown * current.inverse())
                    .unwrap_or(glam::Mat4::IDENTITY);
                let position = delta.transform_point3(body.position);
                let points: Vec<_> = body
                    .geometry
                    .vertices
                    .iter()
                    .map(|p| {
                        collider_debug::project(
                            camera,
                            rect,
                            delta.transform_point3(
                                body.position + body.rotation * glam::Vec3::from(*p),
                            ),
                        )
                    })
                    .collect();
                let mut edges = Vec::new();
                for [a, b] in &body.geometry.edges {
                    if let (Some(a), Some(b)) = (points[*a as usize], points[*b as usize]) {
                        painter.line_segment(
                            [a, b],
                            egui::Stroke::new(if active { 2. } else { 1. }, color),
                        );
                        edges.push([a, b]);
                    }
                }
                if active && let Some(center) = collider_debug::project(camera, rect, position) {
                    collider_debug::label(
                        &painter,
                        center,
                        egui::Align2::LEFT_BOTTOM,
                        format!(
                            "{} · {}{}",
                            entity.name,
                            if entity.character3d.is_some() {
                                "Corpo de movimento"
                            } else if config.sensor {
                                "Área 3D"
                            } else {
                                "Colisor 3D"
                            },
                            if config.enabled { "" } else { " · desativado" }
                        ),
                        12.,
                        color,
                    );
                }
                overlay.outlines.push((body.id.to_owned(), edges));
            }
        } else {
            self.physics_debug.borrow_mut().take();
        }
        overlay
    }
}

/// What the frame shows behind the scene: an opaque color and, when the sky shows, the
/// directions it is drawn along. The sky needs a perspective camera; through an orthographic
/// one it is its horizon color ([`sky::HORIZON`]).
fn backdrop(
    scene: &Scene,
    camera: &CameraState,
    size: [u32; 2],
    replaced: Option<BackgroundOverride>,
) -> ([f32; 4], Option<Mat4>) {
    if let Some(color) = replaced.and_then(|background| background.color) {
        return (color.to_normalized_gamma_f32(), None);
    }
    match scene.shown_background() {
        Background::Color(color) => (color, None),
        Background::Sky => (sky::HORIZON, sky::directions(camera, size)),
    }
}

/// What a pipeline does with the depth buffer.
#[derive(Clone, Copy, PartialEq)]
enum DepthUse {
    Ignored,
    /// Hidden by what is in front, without hiding what comes after.
    Tested,
    Written,
}

/// What a pipeline draws, which says the vertex stream it reads.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// The triangles of the cached meshes, one instance for each piece.
    Pieces,
    /// The lines of the cached edges, placed by the same instances.
    PieceEdges,
    /// Lines given in the world.
    Lines,
    /// Triangles given in the world, in the stream of the lines.
    Surface,
}

fn make_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    fragment: &wgpu::ShaderModule,
    depth: DepthUse,
    shape: Shape,
    bias: wgpu::DepthBiasState,
) -> wgpu::RenderPipeline {
    let lines = matches!(shape, Shape::PieceEdges | Shape::Lines);
    let pieces = matches!(shape, Shape::Pieces | Shape::PieceEdges);
    const MESH_ATTRIBUTES: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];
    const INSTANCE_ATTRIBUTES: [wgpu::VertexAttribute; 10] = wgpu::vertex_attr_array![
        3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4,
        7 => Float32x4, 8 => Float32x4, 9 => Float32x4, 10 => Float32x4,
        11 => Float32x4, 12 => Float32x4
    ];
    const LINE_ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4, 4 => Float32];
    let mesh_layouts = [
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MeshVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &MESH_ATTRIBUTES,
        },
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<InstanceData>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &INSTANCE_ATTRIBUTES,
        },
    ];
    let line_layouts = [wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Vertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &LINE_ATTRIBUTES,
    }];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("OXY primitive pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(if pieces { "vs_main" } else { "vs_line" }),
            compilation_options: Default::default(),
            buffers: if pieces { &mesh_layouts } else { &line_layouts },
        },
        primitive: wgpu::PrimitiveState {
            topology: if lines {
                wgpu::PrimitiveTopology::LineList
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: depth == DepthUse::Written,
            depth_compare: if depth == DepthUse::Ignored {
                wgpu::CompareFunction::Always
            } else {
                wgpu::CompareFunction::LessEqual
            },
            stencil: Default::default(),
            bias,
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: fragment,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}

fn upload_texture(
    rs: &RenderState,
    layout: &wgpu::BindGroupLayout,
    width: u32,
    height: u32,
    rgba: &[u8],
    nearest: bool,
) -> TextureEntry {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = rs.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("OXY editable PNG"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    write_texture_pixels(rs, &texture, width, height, rgba);
    let view = texture.create_view(&Default::default());
    let filter = if nearest {
        wgpu::FilterMode::Nearest
    } else {
        wgpu::FilterMode::Linear
    };
    let sampler = rs.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("OXY PNG sampler"),
        mag_filter: filter,
        min_filter: filter,
        ..Default::default()
    });
    let bind_group = rs.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("OXY material texture"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    });
    TextureEntry {
        _texture: texture,
        bind_group,
    }
}

fn write_texture_pixels(
    rs: &RenderState,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    rgba: &[u8],
) {
    rs.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

fn make_target(rs: &RenderState, size: [u32; 2], id: Option<egui::TextureId>) -> Target {
    let extent = wgpu::Extent3d {
        width: size[0],
        height: size[1],
        depth_or_array_layers: 1,
    };
    let color = rs.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("OXY viewport color"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = color.create_view(&Default::default());
    let depth = rs.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("OXY viewport depth"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth.create_view(&Default::default());
    let mut renderer = rs.renderer.write();
    let id = if let Some(id) = id {
        renderer.update_egui_texture_from_wgpu_texture(
            &rs.device,
            &view,
            wgpu::FilterMode::Linear,
            id,
        );
        id
    } else {
        renderer.register_native_texture(&rs.device, &view, wgpu::FilterMode::Linear)
    };
    Target {
        _color: color,
        view,
        _depth: depth,
        depth_view,
        size,
        id,
    }
}

pub fn entity_mesh(entity: &Entity) -> mesh::Mesh {
    mesh::cached_entity(entity)
        .map(|mesh| (*mesh).clone())
        .unwrap_or_default()
}

#[derive(Clone, Debug)]
pub struct PickHit {
    pub entity: Id,
    pub uv: [f32; 2],
    pub position: Vec3,
    pub distance: f32,
    pub face: Option<oxy_core::geometry::ComponentId>,
    /// How far, in the world, one whole texture width and height reach at the hit, along the
    /// surface. None where the hit triangle has no usable UV map.
    pub uv_axes: Option<[Vec3; 2]>,
    /// How much of the image the hit triangle spans, as fractions of its width and height.
    pub uv_extent: [f32; 2],
}

pub fn pick(
    scene: &Scene,
    camera: &CameraState,
    size: [u32; 2],
    pixel: [f32; 2],
) -> Option<PickHit> {
    let view = camera.scene_view(scene);
    let mut picker = ScenePicker::from_view(&view);
    picker
        .entries
        .retain(|e| !camera.hidden.contains(&e.entity.id));
    let (origin, direction) = camera.ray(size, pixel);
    picker.ray(origin, direction)
}

struct PickEntry<'a> {
    entity: &'a Entity,
    world: Mat4,
    inverse: Mat4,
    mesh: Arc<mesh::Mesh>,
}
/// One indexed scene evaluation for a batch of CPU picking/visibility queries.
pub struct ScenePicker<'a> {
    kind: SceneKind,
    entries: Vec<PickEntry<'a>>,
}
impl<'a> ScenePicker<'a> {
    pub fn new(scene: &'a Scene) -> Self {
        let view = oxy_core::scene_view::SceneView::new(scene);
        Self::from_view(&view)
    }
    /// Reuse a caller's indexed evaluation for a batch of component hover queries.
    pub fn from_view(view: &oxy_core::scene_view::SceneView<'a>) -> Self {
        let scene = view.scene;
        let mut entries = Vec::new();
        for entity in &scene.entities {
            if !entity.has_geometry() || entity.ui.is_some() || !view.visible(entity) {
                continue;
            }
            let Ok(world) = view.world_matrix(&entity.id) else {
                continue;
            };
            let world = world * Mat4::from_scale(Vec3::from(entity.dimensions));
            let Some(mesh) = mesh::cached_entity(entity) else {
                continue;
            };
            let inverse = world.inverse();
            if !inverse.is_finite() {
                continue;
            }
            entries.push(PickEntry {
                entity,
                world,
                inverse,
                mesh,
            });
        }
        Self {
            kind: scene.kind,
            entries,
        }
    }
    pub fn ray(&self, origin: Vec3, direction: Vec3) -> Option<PickHit> {
        let mut best: Option<PickHit> = None;
        let mut best_layer = i32::MIN;
        for PickEntry {
            entity,
            world,
            inverse,
            mesh,
        } in &self.entries
        {
            if let Some((triangle_index, distance, barycentric)) = mesh.acceleration.hit(
                inverse.transform_point3(origin),
                inverse.transform_vector3(direction),
                |i| {
                    let triangle = &mesh.indices[i * 3..i * 3 + 3];
                    triangle.map_indices(&mesh.vertices).map(|v| v.position)
                },
            ) {
                let triangle = &mesh.indices[triangle_index * 3..triangle_index * 3 + 3];
                let vertices = triangle.map_indices(&mesh.vertices);
                let closer = if self.kind == SceneKind::TwoD {
                    entity.layer >= best_layer
                } else {
                    best.as_ref().is_none_or(|hit| distance < hit.distance)
                };
                if closer {
                    let uv = vertices
                        .iter()
                        .zip(barycentric)
                        .fold(Vec2::ZERO, |sum, (vertex, weight)| sum + vertex.uv * weight);
                    best = Some(PickHit {
                        entity: entity.id.clone(),
                        uv: uv.to_array(),
                        position: origin + direction * distance,
                        distance,
                        face: entity
                            .mesh
                            .as_ref()
                            .map(|m| m.prepared().triangles[triangle_index].face),
                        uv_axes: uv_axes(vertices)
                            .map(|axes| axes.map(|axis| world.transform_vector3(axis))),
                        uv_extent: uv_extent(vertices),
                    });
                    best_layer = entity.layer;
                }
            }
        }
        best
    }
}

/// Solves position = origin + u * first + v * second over one triangle.
fn uv_axes([a, b, c]: [&mesh::MeshVertex; 3]) -> Option<[Vec3; 2]> {
    let (edge_b, edge_c) = (b.position - a.position, c.position - a.position);
    let (uv_b, uv_c) = (b.uv - a.uv, c.uv - a.uv);
    let determinant = uv_b.perp_dot(uv_c);
    (determinant.abs() > 1e-12).then(|| {
        [
            (edge_b * uv_c.y - edge_c * uv_b.y) / determinant,
            (edge_c * uv_b.x - edge_b * uv_c.x) / determinant,
        ]
    })
}

/// Width and height of a triangle on the image.
fn uv_extent([a, b, c]: [&mesh::MeshVertex; 3]) -> [f32; 2] {
    (a.uv.max(b.uv).max(c.uv) - a.uv.min(b.uv).min(c.uv)).to_array()
}

trait TriangleVertices {
    fn map_indices<'a>(&self, vertices: &'a [mesh::MeshVertex]) -> [&'a mesh::MeshVertex; 3];
}
impl TriangleVertices for [u32] {
    fn map_indices<'a>(&self, vertices: &'a [mesh::MeshVertex]) -> [&'a mesh::MeshVertex; 3] {
        [
            &vertices[self[0] as usize],
            &vertices[self[1] as usize],
            &vertices[self[2] as usize],
        ]
    }
}

/// Colors of the X, Y and Z lines of the grid.
const AXIS_LINES: [[f32; 4]; 3] = [
    [0.48, 0.22, 0.24, 1.],
    [0.26, 0.44, 0.28, 1.],
    [0.24, 0.38, 0.48, 1.],
];
/// Lines at each side of the middle of the grid.
const GRID_LINES: i32 = 40;
/// How far from the focus along the view the grid of an orthographic view may go. Inside what
/// the view sees: a far-away piece keeps its grid.
const GRID_PLANE_REACH: f32 = 400.;

/// How far lines come off a surface they lie on, as a fraction of the distance to the eye (of
/// the half height in orthographic), and at least this many units.
const LINE_LIFT: f32 = 0.002;
const LINE_LIFT_MIN: f32 = 0.001;

/// Moves lines a hair toward the eye along the ray through each point: the same pixels, but they
/// win the depth test against the surface they lie on. Wgpu has no depth bias for lines.
fn pull_toward_eye(vertices: &mut [Vertex], camera: &CameraState) {
    let eye = camera.eye();
    for vertex in vertices {
        let point = Vec3::from(vertex.position);
        let (toward, scale) = if camera.orthographic_3d() {
            (-camera.forward(), camera.orthographic_half_height())
        } else {
            ((eye - point).normalize_or_zero(), eye.distance(point))
        };
        vertex.position = (point + toward * (scale * LINE_LIFT).max(LINE_LIFT_MIN)).to_array();
    }
}

/// A grid colour as the line pipeline wants it: it blends by alpha, and `Color32` is premultiplied.
fn grid_rgba(color: egui::Color32) -> [f32; 4] {
    color.to_srgba_unmultiplied().map(|c| c as f32 / 255.)
}

fn grid_lines(
    vertices: &mut Vec<Vertex>,
    camera: &CameraState,
    kind: SceneKind,
    size: [u32; 2],
    color: Option<[f32; 4]>,
) {
    let color = color.unwrap_or([0.135, 0.135, 0.145, 1.]);
    if camera.orthographic_3d() {
        orthographic_grid(vertices, camera, size, color);
        return;
    }
    let span = if kind == SceneKind::TwoD {
        camera.orthographic_size * 3.
    } else {
        camera.distance * 2.
    };
    let step = 10f32.powf((span / 40.).log10().ceil()).max(0.1);
    let center = (camera.target / step).round() * step;
    let extent = step * 40.;
    // The grid lies along X and the Y of a 2D scene or the Z of the ground.
    let (up, middle) = if kind == SceneKind::TwoD {
        (Vec3::Y, center.y)
    } else {
        (Vec3::Z, center.z)
    };
    for index in -40..=40 {
        let offset = index as f32 * step;
        // The line at 0 is the axis: one of the grid over it would hide its colour.
        let (x, along) = (center.x + offset, middle + offset);
        if x.abs() > step * 0.5 {
            let x = Vec3::X * x;
            let ends = [middle - extent, middle + extent].map(|end| x + up * end);
            line(vertices, ends[0], ends[1], color);
        }
        if along.abs() > step * 0.5 {
            let along = up * along;
            let ends = [center.x - extent, center.x + extent].map(|end| Vec3::X * end + along);
            line(vertices, ends[0], ends[1], color);
        }
    }
    // Along the grid, which follows the view.
    line(
        vertices,
        Vec3::X * (center.x - extent),
        Vec3::X * (center.x + extent),
        AXIS_LINES[0],
    );
    line(
        vertices,
        up * (middle - extent),
        up * (middle + extent),
        AXIS_LINES[2],
    );
}
/// Without perspective a ground plane seen from the front is a line, so the grid lies in the
/// world plane most perpendicular to the view, with square cells sized from what is visible.
fn orthographic_grid(
    vertices: &mut Vec<Vertex>,
    camera: &CameraState,
    size: [u32; 2],
    color: [f32; 4],
) {
    let forward = camera.forward();
    let normal = forward.abs().max_position();
    let (first, second) = match normal {
        0 => (2, 1),
        1 => (0, 2),
        _ => (0, 1),
    };
    let aspect = size[0].max(1) as f32 / size[1].max(1) as f32;
    // The corner of the view, stretched by the most a plane can lean from it.
    let reach = camera.orthographic_half_height() * aspect.max(1.) * 2.45;
    let step = 10f32
        .powf((reach / (GRID_LINES - 1) as f32).log10().ceil())
        .max(0.01);
    let extent = step * GRID_LINES as f32;
    let plane = 0f32
        .max(camera.target[normal] - GRID_PLANE_REACH)
        .min(camera.target[normal] + GRID_PLANE_REACH);
    // Around what the middle of the view shows on that plane, not above the focus: with the view
    // leaning, a focus far from the plane looks at a place far from the point under it.
    let seen = camera.target + forward * ((plane - camera.target[normal]) / forward[normal]);
    let center = (seen / step).round() * step;
    let point = |along_first: f32, along_second: f32| {
        let mut point = Vec3::ZERO;
        point[normal] = plane;
        point[first] = along_first;
        point[second] = along_second;
        point
    };
    for index in -GRID_LINES..=GRID_LINES {
        let offset = index as f32 * step;
        line(
            vertices,
            point(center[first] + offset, center[second] - extent),
            point(center[first] + offset, center[second] + extent),
            color,
        );
        line(
            vertices,
            point(center[first] - extent, center[second] + offset),
            point(center[first] + extent, center[second] + offset),
            color,
        );
    }
    line(
        vertices,
        point(center[first] - extent, 0.),
        point(center[first] + extent, 0.),
        AXIS_LINES[first],
    );
    line(
        vertices,
        point(0., center[second] - extent),
        point(0., center[second] + extent),
        AXIS_LINES[second],
    );
}
fn line(vertices: &mut Vec<Vertex>, a: Vec3, b: Vec3, color: [f32; 4]) {
    vertices.extend([Vertex::line(a, color), Vertex::line(b, color)]);
}
fn box_lines(
    vertices: &mut Vec<Vertex>,
    min: Vec3,
    max: Vec3,
    world: Mat4,
    color: [f32; 4],
    flat: bool,
) {
    let z = if flat { (min.z + max.z) * 0.5 } else { min.z };
    let points = [
        Vec3::new(min.x, min.y, z),
        Vec3::new(max.x, min.y, z),
        Vec3::new(max.x, max.y, z),
        Vec3::new(min.x, max.y, z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(max.x, max.y, max.z),
        Vec3::new(min.x, max.y, max.z),
    ]
    .map(|p| world.transform_point3(p));
    for [a, b] in [[0, 1], [1, 2], [2, 3], [3, 0]] {
        line(vertices, points[a], points[b], color);
    }
    if !flat {
        for [a, b] in [
            [4, 5],
            [5, 6],
            [6, 7],
            [7, 4],
            [0, 4],
            [1, 5],
            [2, 6],
            [3, 7],
        ] {
            line(vertices, points[a], points[b], color);
        }
    }
}

pub struct PreparedEntity<'a> {
    pub entity: &'a Entity,
    pub world: Mat4,
}
impl std::ops::Deref for PreparedEntity<'_> {
    type Target = Entity;
    fn deref(&self) -> &Entity {
        self.entity
    }
}
/// CPU visibility, stable ordering and instance transform preparation. No GPU timing.
pub fn prepare_scene<'a>(scene: &'a Scene, camera: &CameraState) -> Vec<PreparedEntity<'a>> {
    let view = camera.scene_view(scene);
    let mut entities: Vec<_> = scene
        .entities
        .iter()
        .filter(|entity| entity.has_geometry() && entity.ui.is_none() && view.visible(entity))
        .filter(|entity| !camera.hidden.contains(&entity.id))
        .collect();
    if scene.kind == SceneKind::TwoD {
        entities.sort_by_key(|entity| entity.layer);
    } else {
        // Without perspective far means along the view: the eye may even be among the pieces.
        let along_view = camera.orthographic_3d().then(|| camera.forward());
        // Opaque geometry first; alpha materials far-to-near. Depth still handles occlusion.
        entities.sort_by(|a, b| {
            let aa = a.material.color[3] < 1.;
            let ba = b.material.color[3] < 1.;
            aa.cmp(&ba).then_with(|| {
                if !aa {
                    return std::cmp::Ordering::Equal;
                }
                let distance = |e: &Entity| {
                    view.world_matrix(&e.id)
                        .map(|w| {
                            let position = w.transform_point3(Vec3::ZERO);
                            along_view.map_or_else(
                                || position.distance_squared(camera.eye()),
                                |forward| position.dot(forward),
                            )
                        })
                        .unwrap_or(0.)
                };
                distance(b).total_cmp(&distance(a))
            })
        });
    }

    entities
        .into_iter()
        .filter_map(|entity| {
            view.world_matrix(&entity.id)
                .ok()
                .map(|world| PreparedEntity { entity, world })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uv_axes_measure_the_whole_texture_along_the_surface() {
        let vertex = |position, uv| mesh::MeshVertex {
            position,
            normal: Vec3::Z,
            uv,
        };
        let a = vertex(Vec3::ZERO, Vec2::ZERO);
        let b = vertex(Vec3::new(2., 0., 0.), Vec2::new(0.5, 0.));
        let c = vertex(Vec3::new(0., 3., 0.), Vec2::new(0., 0.25));
        let [u, v] = uv_axes([&a, &b, &c]).unwrap();
        assert!(u.abs_diff_eq(Vec3::new(4., 0., 0.), 1e-5), "{u}");
        assert!(v.abs_diff_eq(Vec3::new(0., 12., 0.), 1e-5), "{v}");
        let same_uv = vertex(Vec3::X, Vec2::ZERO);
        assert!(uv_axes([&a, &same_uv, &c]).is_none());
    }
    #[test]
    fn picking_obeys_2d_layers_and_returns_texture_coordinates() {
        let mut scene = Scene::new("Teste", SceneKind::TwoD);
        let mut back = Entity::new("Fundo", Some(Primitive::Rectangle));
        back.layer = -1;
        let mut front = Entity::new("Frente", Some(Primitive::Rectangle));
        front.layer = 10;
        let id = front.id.clone();
        scene.entities = vec![front, back];
        let camera = CameraState::for_scene(&scene);
        let hit = pick(&scene, &camera, [640, 480], [320., 240.]).unwrap();
        assert_eq!(hit.entity, id);
        assert!((hit.uv[0] - 0.5).abs() < 0.001 && (hit.uv[1] - 0.5).abs() < 0.001);
    }

    const NEUTRAL: BackgroundOverride = BackgroundOverride {
        color: Some(egui::Color32::from_rgb(46, 46, 50)),
        grid: egui::Color32::from_rgb(68, 68, 74),
    };
    const SIZE: [u32; 2] = [800, 600];

    fn sky_scene() -> Scene {
        let mut scene = Scene::new("Céu", SceneKind::ThreeD);
        scene.background = Some(Background::Sky);
        scene
    }

    #[test]
    fn the_override_replaces_the_background_with_the_bytes_the_screen_shows() {
        for scene in [sky_scene(), Scene::new("Cor", SceneKind::ThreeD)] {
            let camera = CameraState::for_scene(&scene);
            let (color, sky) = backdrop(&scene, &camera, SIZE, Some(NEUTRAL));
            assert!(sky.is_none());
            for (channel, byte) in color.iter().zip([46., 46., 50., 255.]) {
                assert!((channel * 255. - byte).abs() < 0.01, "{color:?}");
            }
        }
    }

    #[test]
    fn the_light_agents_are_told_of_is_the_one_the_shader_draws() {
        let shader = include_str!("shader.wgsl");
        let [x, y, z] = LIGHT_TOWARD;
        let toward = format!("normalize(vec3<f32>({x}, {y}, {z}))");
        assert!(shader.contains(&toward), "{toward}");
        let light = format!("{AMBIENT} + 0.65 * diffuse");
        assert!(shader.contains(&light), "{light}");
        assert!((1. - AMBIENT - 0.65).abs() < 1e-6);
        assert_eq!(STUDIO_NEUTRAL, NEUTRAL);
    }

    #[test]
    fn pulled_lines_keep_their_pixels_and_come_closer() {
        let mut camera = CameraState::for_scene(&Scene::new("Linhas", SceneKind::ThreeD));
        for orthographic in [false, true] {
            camera.orthographic = orthographic;
            let point = Vec3::new(1.5, -0.5, 2.);
            let mut vertices = [Vertex::line(point, [1.; 4])];
            pull_toward_eye(&mut vertices, &camera);
            let pulled = Vec3::from(vertices[0].position);
            let before = camera.world_to_screen(point, SIZE).unwrap();
            let after = camera.world_to_screen(pulled, SIZE).unwrap();
            assert!(
                (before[0] - after[0]).abs() < 0.01 && (before[1] - after[1]).abs() < 0.01,
                "{before:?} {after:?}"
            );
            let along = (point - pulled).dot(camera.forward());
            assert!(along > 0.001, "{along}");
        }
    }

    #[test]
    fn an_override_without_a_color_keeps_the_sky_and_a_see_through_grid() {
        let scene = sky_scene();
        let camera = CameraState::for_scene(&scene);
        let grid = egui::Color32::from_rgba_unmultiplied(30, 30, 40, 140);
        let only_grid = BackgroundOverride { color: None, grid };
        assert_eq!(
            backdrop(&scene, &camera, SIZE, Some(only_grid)),
            backdrop(&scene, &camera, SIZE, None)
        );
        let [r, g, b, a] = grid_rgba(grid).map(|channel| channel * 255.);
        // Premultiplied values would darken the line a second time when it blends.
        assert!((r - 30.).abs() < 2. && (g - 30.).abs() < 2. && (b - 40.).abs() < 2.);
        assert!((a - 140.).abs() < 0.01);
    }

    #[test]
    fn the_sky_takes_a_perspective_camera() {
        let scene = sky_scene();
        let mut camera = CameraState::for_scene(&scene);
        let (color, sky) = backdrop(&scene, &camera, SIZE, None);
        assert_eq!(color, sky::HORIZON);
        assert!(sky.is_some());
        camera.orthographic = true;
        let (color, sky) = backdrop(&scene, &camera, SIZE, None);
        assert_eq!(color, sky::HORIZON);
        assert!(sky.is_none());
    }

    fn grid_of(camera: &CameraState) -> Vec<Vertex> {
        let mut vertices = Vec::new();
        grid_lines(&mut vertices, camera, camera.kind, SIZE, None);
        vertices
    }

    /// Nothing else of the grid lies on the axes, whose colours would come and go, and they
    /// reach as far as the grid wherever the view is.
    #[test]
    fn the_axes_are_the_only_lines_at_zero() {
        for (kind, up) in [(SceneKind::TwoD, 1), (SceneKind::ThreeD, 2)] {
            let mut camera = CameraState::for_scene(&Scene::new("Grade", kind));
            for target in [Vec3::ZERO, Vec3::new(37.3, -12.1, 8.6)] {
                camera.target = target;
                let vertices = grid_of(&camera);
                let ends = |axis: usize| {
                    vertices
                        .iter()
                        .fold([f32::MAX, f32::MIN], |[low, high], v| {
                            [low.min(v.position[axis]), high.max(v.position[axis])]
                        })
                };
                for (along, across, color) in [(0, up, AXIS_LINES[0]), (up, 0, AXIS_LINES[2])] {
                    let mut at_zero = vertices
                        .chunks_exact(2)
                        .filter(|l| l.iter().all(|v| v.position[across].abs() < 1e-4));
                    let axis = at_zero.next().expect("the axis");
                    assert!(at_zero.next().is_none(), "{kind:?} {target}");
                    assert_eq!(axis[0].color, color);
                    let reach = [axis[0].position[along], axis[1].position[along]];
                    assert_eq!(reach, ends(along), "{kind:?} {target}");
                }
            }
        }
    }

    #[test]
    fn an_orthographic_grid_lies_across_the_view_in_square_cells() {
        let mut camera = CameraState::for_scene(&Scene::new("Grade", SceneKind::ThreeD));
        camera.target = Vec3::new(0.4, 1., -0.3);
        for (view, normal) in [
            (camera::CameraView::Front, 2),
            (camera::CameraView::Back, 2),
            (camera::CameraView::Right, 0),
            (camera::CameraView::Left, 0),
            (camera::CameraView::Top, 1),
            (camera::CameraView::Bottom, 1),
        ] {
            camera.apply_view(view);
            let vertices = grid_of(&camera);
            assert!(
                vertices.iter().all(|v| v.position[normal] == 0.),
                "{view:?}"
            );
            let axes: Vec<_> = (0..3).filter(|axis| *axis != normal).collect();
            let spacing = |along: usize, across: usize| {
                let mut values: Vec<f32> = vertices
                    .chunks_exact(2)
                    .filter(|l| l[0].position[across] != l[1].position[across])
                    .map(|l| l[0].position[along])
                    .collect();
                values.sort_by(f32::total_cmp);
                values.dedup();
                values[1] - values[0]
            };
            let (a, b) = (spacing(axes[0], axes[1]), spacing(axes[1], axes[0]));
            assert!((a - b).abs() < 1e-4 && a > 0., "{view:?}: {a} {b}");
            // It covers the corners of the view.
            let half = camera.orthographic_half_height() * SIZE[0] as f32 / SIZE[1] as f32;
            let reach = vertices
                .iter()
                .map(|v| (Vec3::from(v.position) - camera.target)[axes[0]].abs())
                .fold(0., f32::max);
            assert!(reach > half, "{view:?}");
        }
    }

    #[test]
    fn a_leaning_orthographic_view_keeps_the_grid_of_a_far_piece_in_sight() {
        let mut camera = CameraState::for_scene(&Scene::new("Grade", SceneKind::ThreeD));
        camera.target = Vec3::new(0., 0., 60.);
        camera.distance = 2.17;
        camera.orthographic = true;
        let vertices = grid_of(&camera);
        let forward = camera.forward();
        let seen = camera.target + forward * (-camera.target.z / forward.z);
        // The lines of the grid are around what the middle of the view shows on it, in reach of
        // the view however far the focus is.
        let half = camera.orthographic_half_height();
        for axis in [0, 1] {
            let (low, high) = vertices
                .iter()
                .fold((f32::MAX, f32::MIN), |(low, high), v| {
                    (low.min(v.position[axis]), high.max(v.position[axis]))
                });
            assert!(
                low < seen[axis] - half && high > seen[axis] + half,
                "{axis}"
            );
        }
        let center = camera.world_to_screen(seen, SIZE).unwrap();
        assert!((center[0] - SIZE[0] as f32 * 0.5).abs() < 1.);
        assert!((center[1] - SIZE[1] as f32 * 0.5).abs() < 1.);
        // In a ready-made view the focus is what the middle of the view shows.
        camera.apply_view(camera::CameraView::Front);
        camera.target = Vec3::new(3., -2., 60.);
        let reach = grid_of(&camera)
            .iter()
            .map(|v| Vec3::from(v.position))
            .fold(Vec3::splat(f32::MAX), Vec3::min);
        assert_eq!(reach.z, 0.);
        assert!(reach.x < 3. - half && reach.y < -2. - half);
    }

    #[test]
    fn the_perspective_grid_stays_on_the_ground() {
        let camera = CameraState::for_scene(&Scene::new("Grade", SceneKind::ThreeD));
        assert!(grid_of(&camera).iter().all(|v| v.position[1] == 0.));
    }

    #[test]
    fn translucent_pieces_sort_along_an_orthographic_view() {
        let mut scene = Scene::new("Ordem", SceneKind::ThreeD);
        let mut piece = |name: &str, z: f32| {
            let mut entity = Entity::new(name, Some(Primitive::Cube));
            entity.material.color[3] = 0.5;
            entity.transform.position = [0., 0., z];
            scene.entities.push(entity);
        };
        // Zoomed in, the eye is between them: by distance from it the order would flip.
        piece("Perto", 30.);
        piece("Longe", -20.);
        let mut camera = CameraState::for_scene(&scene);
        camera.target = Vec3::ZERO;
        camera.apply_view(camera::CameraView::Front);
        camera.distance = 1.;
        let names: Vec<_> = prepare_scene(&scene, &camera)
            .iter()
            .map(|e| e.name.clone())
            .collect();
        assert_eq!(names, ["Longe", "Perto"]);
    }
}
