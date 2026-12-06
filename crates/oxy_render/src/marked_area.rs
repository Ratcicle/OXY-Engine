//! The area marked on the texture of a piece, shown on the piece: what is past it is 35% darker.
//! Like the display modes it is set around the render of the one editor view that wants it, and
//! only the draw of that piece changes: its faces go through a pipeline of their own, made by the
//! first frame with an area. Every other draw keeps its shader, its streams and its uniforms, so
//! the game, the captures of a scene and a view without an area are drawn exactly as without it.
//!
//! Nothing is uploaded but the two corners of the area, when they change: the shader asks of each
//! fragment which pixel of the image it shows, and the texture stays the one painting updates.
use super::*;
use oxy_core::painting::PixelBox;

/// The area of one piece, in whole pixels of the texture of its material.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkedArea {
    pub piece: Id,
    pub pixels: PixelBox,
}

/// `Area` of marked_area.wgsl: 16 bytes, a size every backend takes for a uniform.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Corners {
    first: [u32; 2],
    last: [u32; 2],
}

impl Corners {
    fn of(pixels: PixelBox) -> Self {
        Self {
            first: pixels.min(),
            last: pixels.max(),
        }
    }
}

/// What the faces of the marked piece are drawn with.
pub(crate) struct AreaPass {
    layout: wgpu::PipelineLayout,
    fragment: wgpu::ShaderModule,
    corners: wgpu::Buffer,
    written: Corners,
    group: wgpu::BindGroup,
    /// One for each way the faces were drawn with an area so far: in 2D, in 3D and in 3D under
    /// their edges.
    pipelines: Vec<(DepthUse, wgpu::DepthBiasState, wgpu::RenderPipeline)>,
}

impl AreaPass {
    fn new(
        device: &wgpu::Device,
        camera: &wgpu::BindGroupLayout,
        texture: &wgpu::BindGroupLayout,
        corners: Corners,
    ) -> Self {
        let area = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("OXY marked area layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("OXY marked area"),
            contents: bytemuck::bytes_of(&corners),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        Self {
            layout: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("OXY marked area pipeline layout"),
                bind_group_layouts: &[camera, texture, &area],
                push_constant_ranges: &[],
            }),
            fragment: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("OXY marked area shader"),
                source: wgpu::ShaderSource::Wgsl(include_str!("marked_area.wgsl").into()),
            }),
            group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("OXY marked area group"),
                layout: &area,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            }),
            corners: buffer,
            written: corners,
            pipelines: Vec::new(),
        }
    }

    /// Takes the place of the pipeline of the faces, for the draw of the marked piece.
    pub(crate) fn begin(
        &self,
        pass: &mut wgpu::RenderPass,
        depth: DepthUse,
        bias: wgpu::DepthBiasState,
    ) {
        let mut made = self.pipelines.iter();
        if let Some((.., pipeline)) = made.find(|p| (p.0, p.1) == (depth, bias)) {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(2, &self.group, &[]);
        }
    }
}

impl Renderer {
    /// Makes what a frame with an area needs, once, and writes the area when it changed.
    pub(crate) fn prepare_area(
        &mut self,
        rs: &RenderState,
        pixels: PixelBox,
        depth: DepthUse,
        bias: wgpu::DepthBiasState,
    ) {
        let corners = Corners::of(pixels);
        let area = self.area_pass.get_or_insert_with(|| {
            self.stats.buffer_allocations += 1;
            AreaPass::new(
                &rs.device,
                &self.uniform_layout,
                &self.texture_layout,
                corners,
            )
        });
        if area.written != corners {
            rs.queue
                .write_buffer(&area.corners, 0, bytemuck::bytes_of(&corners));
            area.written = corners;
            self.stats.uniform_uploads += 1;
        }
        if !area.pipelines.iter().any(|p| (p.0, p.1) == (depth, bias)) {
            let pipeline = make_pipeline(
                &rs.device,
                &area.layout,
                &self.shader,
                &area.fragment,
                depth,
                Shape::Pieces,
                bias,
            );
            area.pipelines.push((depth, bias, pipeline));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component_overlay::tests::shader;
    use wgpu::naga::{Binding, Module, ShaderStage, TypeInner};

    const SCENE: &str = include_str!("shader.wgsl");
    const AREA: &str = include_str!("marked_area.wgsl");

    /// The members of the struct `name` of `module`, and its size.
    fn members<'a>(module: &'a Module, name: &str) -> (&'a [wgpu::naga::StructMember], u32) {
        let mut types = module.types.iter();
        let found = types.find(|(_, ty)| ty.name.as_deref() == Some(name));
        let TypeInner::Struct { members, span } = &found.unwrap().1.inner else {
            panic!("{name} is a struct");
        };
        (members, *span)
    }

    #[test]
    fn the_shader_reads_the_corners_as_they_are_written() {
        let module = shader(AREA);
        let (area, span) = members(&module, "Area");
        let found: Vec<_> = area
            .iter()
            .map(|m| (m.name.as_deref().unwrap(), m.offset as usize))
            .collect();
        assert_eq!(
            found,
            [
                ("first", std::mem::offset_of!(Corners, first)),
                ("last", std::mem::offset_of!(Corners, last)),
            ]
        );
        assert_eq!(span as usize, std::mem::size_of::<Corners>());
        assert_eq!(span % 16, 0);
        let corners = Corners::of(PixelBox::new([9, 40], [3, 70]));
        assert_eq!(bytemuck::cast::<_, [u32; 4]>(corners), [3, 40, 9, 70]);
    }

    #[test]
    fn inside_the_area_the_piece_is_drawn_by_the_lines_of_the_scene() {
        // The two take the same from the vertices...
        let (scene, area) = (shader(SCENE), shader(AREA));
        let inputs = |module: &Module| -> Vec<_> {
            let (members, _) = members(module, "VertexOutput");
            members
                .iter()
                .filter(|m| matches!(m.binding, Some(Binding::Location { .. })))
                .map(|m| {
                    let ty = module.types[m.ty].inner.clone();
                    (m.name.clone(), m.binding.clone(), ty)
                })
                .collect()
        };
        assert_eq!(inputs(&scene).len(), 4);
        assert_eq!(inputs(&scene), inputs(&area));
        let stages: Vec<_> = area.entry_points.iter().map(|e| e.stage).collect();
        assert_eq!(stages, [ShaderStage::Fragment]);
        // ...and light it alike, up to the line that answers.
        let source = SCENE.replace('\r', "");
        let (_, body) = source.split_once("@fragment fn fs_main").unwrap();
        let (_, body) = body.split_once('\n').unwrap();
        let (body, _) = body.split_once("    return ").unwrap();
        assert!(body.lines().count() >= 5, "{body}");
        assert!(AREA.replace('\r', "").contains(body), "{body}");
        // 35% darker past it, and the very colour of the scene inside.
        assert!(AREA.contains("select(0.65, 1.0, inside)"));
    }
}
