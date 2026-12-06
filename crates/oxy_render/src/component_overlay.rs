//! GPU component overlays. One immutable local instance stream; depth is from this frame.
//! No visibility rays, readback, per-camera geometry or egui shape per edge.
//!
//! Each fragment of a face, edge or vertex is told hidden or visible by the depth the scene
//! wrote this frame. A face lies exactly on a triangle the scene drew, so the overlay places it
//! as the scene does: the scene's own camera and instance matrices, the scene's own vertex
//! bits, the same expression in the shader, `@invariant` on both. The depth of the two draws
//! then agrees to the rasterizer's last steps wherever the piece is, and the bias of the passes
//! only has to cover those.
use super::*;
use crate::mesh::MeshKey;
use oxy_core::geometry::{
    EditableMesh,
    selection::{Mode, Selection},
};
use std::ops::Range;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ComponentInstance {
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
    ordinal: u32,
}
#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    /// The scene's camera uniform.
    view_projection: [f32; 16],
    /// The scene's instance matrix of the piece: its world and its dimensions.
    instance: [f32; 16],
    viewport: [f32; 4],
    ranges: [u32; 4],
    /// 2D, the selected piece's layer depth, the number of scene draws, the pull of the layer.
    layer: [f32; 4],
    /// Whether the selection is emphasized (`Renderer::emphasized_components`), then unused.
    style: [f32; 4],
}

/// How the last render drew the selected piece.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawnPiece {
    /// Its place among the scene's draws.
    pub order: u32,
    /// Its world matrix, before its dimensions.
    pub world: Mat4,
    /// The instance matrix the scene drew it with: `world` and its dimensions.
    pub instance: Mat4,
    pub dimensions: Vec3,
    /// The mesh the scene drew it with.
    pub key: Option<MeshKey>,
}

/// How the points of the edited mesh become the points of the scene's vertex buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placement {
    /// The dimensions the edited mesh has in its points and the scene in its instance matrix:
    /// those of a primitive not yet converted, one for a mesh of its own.
    unscale: Vec3,
    /// The scene's mesh, whose own points the overlay takes where the edited ones fall on them.
    key: Option<MeshKey>,
}

impl DrawnPiece {
    /// The instance matrix for an overlay of this piece drawn at `world`, and how its points
    /// map to the scene's. Where `world` is where the scene drew the piece, the matrix is the
    /// scene's own, bit for bit, however the caller came to its world.
    fn placement(&self, world: Mat4) -> (Mat4, Placement) {
        let d = self.dimensions;
        let unscale = if d.is_finite() && d.cmpne(Vec3::ZERO).all() {
            d
        } else {
            Vec3::ONE
        };
        let instance = if unscale == d && same_place(world, self.world) {
            self.instance
        } else {
            world * Mat4::from_scale(unscale)
        };
        (
            instance,
            Placement {
                unscale,
                key: self.key,
            },
        )
    }
}

/// Whether two world matrices place a piece in the same spot, up to how two ways of composing a
/// hierarchy round.
fn same_place(a: Mat4, b: Mat4) -> bool {
    let (a, b) = (a.to_cols_array(), b.to_cols_array());
    let reach = a.iter().chain(&b).fold(1f32, |m, x| m.max(x.abs()));
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= 1e-5 * reach)
}

/// How near, relative to the size of the scene's mesh, an edited point must be to a point of
/// the scene's vertex buffer to be taken for it. Two generators of a primitive, or a point
/// scaled by the dimensions and divided back, differ by a few roundings: millions of times less.
const SNAP: f32 = 1e-5;

/// The points of the scene's vertex buffer, found by place.
struct ScenePoints {
    cell: f32,
    cells: HashMap<[i32; 3], Vec<Vec3>>,
}

impl ScenePoints {
    fn new(points: impl IntoIterator<Item = Vec3>) -> Self {
        let points: Vec<Vec3> = points.into_iter().filter(|p| p.is_finite()).collect();
        let reach = points
            .iter()
            .map(|p| p.abs().max_element())
            .fold(0., f32::max);
        let cell = SNAP * (1. + reach);
        let mut cells: HashMap<[i32; 3], Vec<Vec3>> = HashMap::new();
        for p in points {
            let list = cells.entry(Self::key(p, cell)).or_default();
            let bits = p.to_array().map(f32::to_bits);
            if !list.iter().any(|q| q.to_array().map(f32::to_bits) == bits) {
                list.push(p);
            }
        }
        Self { cell, cells }
    }
    fn key(p: Vec3, cell: f32) -> [i32; 3] {
        (p / cell).floor().as_ivec3().to_array()
    }
    /// The scene's point at `p`, or `p` where the scene has none.
    fn snap(&self, p: Vec3) -> Vec3 {
        let [x, y, z] = Self::key(p, self.cell);
        let mut best = (self.cell, p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(list) = self.cells.get(&[x + dx, y + dy, z + dz]) else {
                        continue;
                    };
                    for q in list {
                        let distance = q.distance(p);
                        if distance <= best.0 {
                            best = (distance, *q);
                        }
                    }
                }
            }
        }
        best.1
    }
}

/// The function that takes a point of the edited mesh to the scene's vertex buffer.
fn scene_points(placement: Placement) -> impl Fn(Vec3) -> Vec3 {
    // A mesh of its own is drawn from its own points; a primitive from the scene's generator.
    let points = placement
        .key
        .filter(|key| !matches!(key, MeshKey::Authored(_)))
        .map(|key| {
            ScenePoints::new(
                mesh::cached_primitive(key)
                    .vertices
                    .iter()
                    .map(|v| v.position),
            )
        });
    move |p| {
        let unit = p / placement.unscale;
        points.as_ref().map_or(unit, |points| points.snap(unit))
    }
}

struct Geometry {
    revision: u64,
    placement: Placement,
    instances: wgpu::Buffer,
    flags: wgpu::Buffer,
    group: wgpu::BindGroup,
    /// The instances of the faces' triangles, which come first; edges and vertices follow.
    triangles: u32,
    count: u32,
    bytes: u64,
    /// The selection the flags hold, and whether they mark the outline of selected faces.
    selection: Option<(Mode, Vec<u32>, bool)>,
}
/// The three draws of the overlay with one depth bias.
struct Passes {
    hidden: wgpu::RenderPipeline,
    visible: wgpu::RenderPipeline,
    chosen: wgpu::RenderPipeline,
}
impl Passes {
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        pushed: bool,
    ) -> Self {
        let make = |pass| component_pipeline(device, layout, shader, pass, pushed);
        Self {
            hidden: make(Pass::Hidden),
            visible: make(Pass::Visible),
            chosen: make(Pass::Chosen),
        }
    }
    fn get(&self, pass: Pass) -> &wgpu::RenderPipeline {
        match pass {
            Pass::Hidden => &self.hidden,
            Pass::Visible => &self.visible,
            Pass::Chosen => &self.chosen,
        }
    }
}
pub(crate) struct ComponentOverlay {
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    previous: Option<Uniform>,
    pipeline_layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    /// Every component on the surface it lies on: the edges and vertices always, the faces
    /// where the scene drew its faces as they are.
    level: Passes,
    /// The faces where the scene pushed its faces back under their edges, pushed as much; made
    /// when a view first shows them.
    pushed: Option<Passes>,
    depth_2d: wgpu::RenderPipeline,
    geometry: Option<Geometry>,
}
impl ComponentOverlay {
    pub fn new(
        device: &wgpu::Device,
        camera: &wgpu::BindGroupLayout,
        texture: &wgpu::BindGroupLayout,
    ) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("OXY component overlay resources"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("OXY component camera and settings"),
            size: std::mem::size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("OXY component pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OXY component shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("component_overlay.wgsl").into()),
        });
        let level = Passes::new(device, &pipeline_layout, &shader, false);
        let depth_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("OXY private 2D depth layout"),
            bind_group_layouts: &[camera, texture, &layout],
            push_constant_ranges: &[],
        });
        let depth_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OXY private 2D depth shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("component_depth_2d.wgsl").into()),
        });
        let depth_2d = depth_pipeline(device, &depth_layout, &depth_shader);
        Self {
            layout,
            uniform,
            previous: None,
            pipeline_layout,
            shader,
            level,
            pushed: None,
            depth_2d,
            geometry: None,
        }
    }
    pub fn clear(&mut self) {
        self.geometry = None;
        self.previous = None;
    }
    pub fn bytes(&self) -> u64 {
        self.geometry.as_ref().map_or(0, |g| g.bytes)
    }
    /// Makes the passes of the faces over faces drawn under their edges the first time a view
    /// needs them.
    fn make_passes(&mut self, device: &wgpu::Device, under_edges: bool) {
        if under_edges && self.pushed.is_none() {
            self.pushed = Some(Passes::new(
                device,
                &self.pipeline_layout,
                &self.shader,
                true,
            ));
        }
    }
    /// The draws of one pass: the passes and the instances each draws.
    fn draws(&self, under_edges: bool, geometry: &Geometry) -> Vec<(&Passes, Range<u32>)> {
        instance_draws(under_edges, geometry.triangles, geometry.count)
            .into_iter()
            .map(|(pushed, instances)| match &self.pushed {
                Some(passes) if pushed => (passes, instances),
                _ => (&self.level, instances),
            })
            .collect()
    }
    fn prepare(
        &mut self,
        rs: &RenderState,
        mesh: &EditableMesh,
        placement: Placement,
        selection: &Selection,
        uniform: Uniform,
        stats: &mut RendererStats,
    ) {
        if self
            .geometry
            .as_ref()
            .is_none_or(|g| g.revision != mesh.revision() || g.placement != placement)
        {
            let data = mesh.data();
            let scene = scene_points(placement);
            let at = |p: Vec3| scene(p).to_array();
            let mut instances = Vec::with_capacity(
                mesh.prepared().triangles.len() + data.edges.len() + data.vertices.len(),
            );
            for triangle in &mesh.prepared().triangles {
                let [a, b, c] = mesh.triangle_points(triangle).map(at);
                instances.push(ComponentInstance {
                    a,
                    b,
                    c,
                    ordinal: mesh.prepared().faces[&triangle.face] as u32,
                });
            }
            let edges_offset = data.faces.len() as u32;
            for (i, edge) in data.edges.iter().enumerate() {
                let [a, b] = edge
                    .vertices
                    .map(|id| at(mesh.position(id).expect("Validated edge")));
                instances.push(ComponentInstance {
                    a,
                    b,
                    c: a,
                    ordinal: edges_offset + i as u32,
                });
            }
            let vertices_offset = edges_offset + data.edges.len() as u32;
            for (i, vertex) in data.vertices.iter().enumerate() {
                let p = at(Vec3::from(vertex.position));
                instances.push(ComponentInstance {
                    a: p,
                    b: p,
                    c: p,
                    ordinal: vertices_offset + i as u32,
                });
            }
            let flags_size = (data.faces.len() + data.edges.len() + data.vertices.len()).max(1) * 4;
            let flags = rs.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("OXY component selection flags"),
                size: flags_size as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let instances_buffer =
                rs.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("OXY cached component instances"),
                        contents: if instances.is_empty() {
                            &[0; 40]
                        } else {
                            bytemuck::cast_slice(&instances)
                        },
                        usage: wgpu::BufferUsages::VERTEX,
                    });
            let group = rs.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("OXY component resources"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: flags.as_entire_binding(),
                    },
                ],
            });
            self.geometry = Some(Geometry {
                revision: mesh.revision(),
                placement,
                bytes: instances_buffer.size() + flags.size(),
                instances: instances_buffer,
                flags,
                group,
                triangles: mesh.prepared().triangles.len() as u32,
                count: instances.len() as u32,
                selection: None,
            });
            stats.component_mesh_uploads += 1;
            stats.buffer_allocations += 2;
        }
        let geometry = self.geometry.as_mut().expect("Prepared component stream");
        let outline = uniform.style[0] > 0.5 && selection.mode == Mode::Face;
        if geometry
            .selection
            .as_ref()
            .is_none_or(|(mode, ids, outlined)| {
                *mode != selection.mode || ids != &selection.ids || *outlined != outline
            })
        {
            let d = mesh.data();
            let mut flags = vec![0u32; (d.faces.len() + d.edges.len() + d.vertices.len()).max(1)];
            for id in &selection.ids {
                let index = match selection.mode {
                    Mode::Object => None,
                    Mode::Face => mesh.prepared().faces.get(id).copied(),
                    Mode::Edge => mesh.prepared().edges.get(id).map(|i| d.faces.len() + i),
                    Mode::Vertex => mesh
                        .prepared()
                        .vertices
                        .get(id)
                        .map(|i| d.faces.len() + d.edges.len() + i),
                };
                if let Some(index) = index {
                    flags[index] = 1;
                }
            }
            if outline {
                // The edges of exactly one selected face: the outline the emphasis draws.
                for (i, faces) in mesh.prepared().incident_faces.iter().enumerate() {
                    let selected = faces.iter().filter(|(face, _)| flags[*face] == 1).count();
                    if selected == 1 {
                        flags[d.faces.len() + i] = 2;
                    }
                }
            }
            rs.queue
                .write_buffer(&geometry.flags, 0, bytemuck::cast_slice(&flags));
            geometry.selection = Some((selection.mode, selection.ids.clone(), outline));
            stats.component_selection_uploads += 1;
        }
        if self.previous != Some(uniform) {
            rs.queue
                .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
            self.previous = Some(uniform);
            stats.uniform_uploads += 1;
        }
    }
}

impl Renderer {
    /// Batched overlays on the current color/depth target. Must follow render for this scene.
    /// Selection updates only flags; camera changes only uniforms. The game never calls this API.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_mesh_components(
        &mut self,
        rs: &RenderState,
        mesh: &EditableMesh,
        world: Mat4,
        camera: &CameraState,
        pixels_per_point: f32,
        selection: &Selection,
        temporary_through: bool,
    ) {
        let Some(piece) = self.last_selected else {
            return;
        };
        let size = self.target.size;
        let data = mesh.data();
        let is_2d = self.last_kind == SceneKind::TwoD;
        let (instance, placement) = piece.placement(world);
        let uniform = Uniform {
            view_projection: camera.matrix(size).to_cols_array(),
            instance: instance.to_cols_array(),
            viewport: [
                size[0] as f32,
                size[1] as f32,
                pixels_per_point,
                u8::from(selection.through || temporary_through) as f32,
            ],
            ranges: [
                match selection.mode {
                    Mode::Object => 0,
                    Mode::Face => 1,
                    Mode::Edge => 2,
                    Mode::Vertex => 3,
                },
                data.faces.len() as u32,
                data.edges.len() as u32,
                data.vertices.len() as u32,
            ],
            layer: [
                u8::from(is_2d) as f32,
                1. - (piece.order + 1) as f32 / (self.last_entity_count + 1) as f32,
                self.last_entity_count as f32,
                if is_2d { LAYER_PULL } else { 0. },
            ],
            style: [f32::from(u8::from(self.emphasized_components)), 0., 0., 0.],
        };
        self.components
            .prepare(rs, mesh, placement, selection, uniform, &mut self.stats);
        let under_edges = !is_2d && self.last_faces_under_edges;
        self.components.make_passes(&rs.device, under_edges);
        let components = &self.components;
        let geometry = components.geometry.as_ref().expect("Prepared overlay");
        let draws = components.draws(under_edges, geometry);
        let mut encoder = rs
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("OXY current frame component overlay"),
            });
        if is_2d {
            let colors = [Some(wgpu::RenderPassColorAttachment {
                view: &self.target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("OXY layer ordered component depth"),
                color_attachments: &colors,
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
            pass.set_pipeline(&components.depth_2d);
            pass.set_bind_group(0, &self.uniform_group, &[]);
            pass.set_bind_group(2, &geometry.group, &[]);
            pass.set_vertex_buffer(1, self.instances.buffer.slice(..));
            for draw in &self.last_draws {
                pass.set_vertex_buffer(0, draw.mesh.vertices.slice(..));
                pass.set_index_buffer(draw.mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.set_bind_group(1, &draw.texture, &[]);
                pass.draw_indexed(
                    0..draw.mesh.index_count,
                    0,
                    draw.instance..draw.instance + 1,
                );
            }
            self.stats.component_draw_calls += self.last_draws.len() as u64;
        }
        {
            let colors = [Some(wgpu::RenderPassColorAttachment {
                view: &self.target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("OXY visible and hidden components"),
                color_attachments: &colors,
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_bind_group(0, &geometry.group, &[]);
            pass.set_vertex_buffer(0, geometry.instances.slice(..));
            // Each instance keeps one bias through the three passes, so the hidden one still
            // keeps exactly what the others reject.
            for step in [Pass::Hidden, Pass::Visible, Pass::Chosen] {
                for (passes, instances) in &draws {
                    pass.set_pipeline(passes.get(step));
                    pass.draw(0..6, instances.clone());
                }
            }
            self.stats.component_draw_calls += 3 * draws.len() as u64;
        }
        rs.queue.submit([encoder.finish()]);
    }
    /// Drop the single active mesh stream when leaving component editing or changing project.
    pub fn clear_mesh_components(&mut self) {
        self.components.clear();
    }
}

/// The draws of the overlay, in the order they paint.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pass {
    Hidden,
    Visible,
    Chosen,
}

/// How far toward the eye every pass places a component, in steps of the depth buffer at the
/// triangle's depth and in its slope per pixel (negative: the scene clears depth to 1 and keeps
/// the nearer fragment). A face of the overlay is the scene's own triangle on the same bits, but
/// the rasterizer sets up and interpolates each draw on its own, and a primitive not yet
/// converted may be split another way than the scene's (the other diagonal of a sphere's or a
/// cylinder's quads, another fan of a cap): the two depths differ by a few steps, and on an
/// oblique face by what snapping its corners to the rasterizer's subpixel grid (1/256 of a
/// pixel) tilts the plane, a small part of a sixteenth of its slope.
///
/// No more: what lies behind a surface must stay behind it. With the Studio's near plane of 2
/// cm, the far side of a plank 2 cm thick stays behind its near side up to 35 m on every
/// target, and a 30 m rail as `frame_camera` frames it, at 37.5 m, on a laptop's view or a full
/// screen (in a 512 by 384 window it is at the limit there). Past that the depth buffer itself
/// runs out: from about 60 m its four steps alone are more than the plank
/// (`what_is_really_behind_a_thin_plate_stays_behind`).
const ON_THE_SURFACE: wgpu::DepthBiasState = wgpu::DepthBiasState {
    constant: -4,
    slope_scale: -0.0625,
    clamp: 0.,
};

/// The bias of a pass. `pushed` is for the faces over faces the scene pushed back under their
/// edges: the overlay pushes them back by as much, so that what it compares is where the faces
/// really are, a face against itself, a face against the one in front of it. Edges and
/// vertices are never pushed (`ComponentOverlay::draws`).
fn component_bias(pushed: bool) -> wgpu::DepthBiasState {
    if !pushed {
        return ON_THE_SURFACE;
    }
    let pushed = display::FACES_UNDER_EDGES;
    wgpu::DepthBiasState {
        constant: pushed.constant + ON_THE_SURFACE.constant,
        slope_scale: pushed.slope_scale + ON_THE_SURFACE.slope_scale,
        clamp: 0.,
    }
}

/// Which instances each pass draws pushed back with the faces (`true`) and which on the
/// surface, of `count` whose first `triangles` are the faces'. Under the edges only the faces
/// are pushed: an edge or a vertex keeps to the surface, in front of the pushed face it lies on
/// as the scene's own lines are. Pushed with the faces by their slope along the edge, the far
/// edges of an oblique face would be hatched along their inner half, as the face was.
fn instance_draws(under_edges: bool, triangles: u32, count: u32) -> Vec<(bool, Range<u32>)> {
    let triangles = triangles.min(count);
    if !under_edges || triangles == 0 {
        return vec![(false, 0..count)];
    }
    let mut draws = vec![(true, 0..triangles)];
    if triangles < count {
        draws.push((false, triangles..count));
    }
    draws
}

/// The fixed pull of the 2D overlay on its layer depth, in NDC: the CPU and the private depth
/// replay divide the layer order on their own.
const LAYER_PULL: f32 = 0.0000002;

/// The depth test of one pass. The hidden pass keeps exactly what the others reject: the same
/// bias on the same invariant position, with the complementary comparison.
fn component_depth(pass: Pass, pushed: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: wgpu::TextureFormat::Depth32Float,
        depth_write_enabled: false,
        depth_compare: if pass == Pass::Hidden {
            wgpu::CompareFunction::Greater
        } else {
            wgpu::CompareFunction::LessEqual
        },
        stencil: Default::default(),
        bias: component_bias(pushed),
    }
}

fn component_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    pass: Pass,
    pushed: bool,
) -> wgpu::RenderPipeline {
    const ATTR: [wgpu::VertexAttribute; 4] =
        wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x3,3=>Uint32];
    let hidden = pass == Pass::Hidden;
    let (label, entry) = match pass {
        Pass::Hidden => ("OXY hidden component pass", "vs_component"),
        Pass::Visible => ("OXY visible component pass", "vs_unchosen"),
        Pass::Chosen => ("OXY chosen component pass", "vs_chosen"),
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: 40,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &ATTR,
            }],
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(component_depth(pass, pushed)),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(if hidden { "fs_hidden" } else { "fs_visible" }),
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
fn depth_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    const VERT: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2];
    const INST: [wgpu::VertexAttribute; 10] = wgpu::vertex_attr_array![3=>Float32x4,4=>Float32x4,5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4,9=>Float32x4,10=>Float32x4,11=>Float32x4,12=>Float32x4];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("OXY private 2D layer depth"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<MeshVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &VERT,
                },
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<InstanceData>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &INST,
                },
            ],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Always,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::empty(),
            })],
        }),
        multiview: None,
        cache: None,
    })
}

#[cfg(test)]
pub(crate) mod tests;
