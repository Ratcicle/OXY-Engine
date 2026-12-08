//! What only an editor view asks of the renderer: the pieces without their painting or as their
//! edges alone, those edges over the pieces, and a picture behind them. Each is set around the
//! render that wants it; the game, the previews and the captures of a scene see none of them.
use super::*;

/// How an editor view draws the pieces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisplayMode {
    /// As the game draws them.
    #[default]
    Textured,
    /// Without texture or material colour, in one grey with the usual shading: the form alone.
    Solid,
    /// Their edges only, all of them in sight.
    Wireframe,
}

/// How an editor view draws the pieces, and whether their edges go over them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Display {
    pub mode: DisplayMode,
    /// The real edges of each mesh over its faces, hidden where the piece hides them. The
    /// wireframe shows them whatever this says.
    pub edges: bool,
}

/// The display modes as agents name them, in the order of [`DisplayMode`].
pub const DISPLAY_MODES: [&str; 3] = ["textured", "solid", "wireframe"];

impl DisplayMode {
    /// The mode an agent names, if any.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "textured" => Some(Self::Textured),
            "solid" => Some(Self::Solid),
            "wireframe" => Some(Self::Wireframe),
            _ => None,
        }
    }

    /// The name agents use for this mode.
    pub fn name(self) -> &'static str {
        DISPLAY_MODES[self as usize]
    }
}

impl Display {
    /// `base` with the mode named `mode` and `edges`, as an agent asks for them; what is left
    /// out stays as `base` has it.
    pub fn asked(base: Self, mode: Option<&str>, edges: Option<bool>) -> Result<Self, String> {
        let mode = match mode {
            None => base.mode,
            Some(name) => DisplayMode::from_name(name).ok_or_else(|| {
                format!(
                    "display não conhece {name}; use {}",
                    DISPLAY_MODES.join(", ")
                )
            })?,
        };
        Ok(Self {
            mode,
            edges: edges.unwrap_or(base.edges),
        })
    }

    /// Whether the faces of the pieces are drawn.
    pub fn fills(self) -> bool {
        self.mode != DisplayMode::Wireframe
    }

    /// Whether the edges of the pieces are drawn.
    pub fn shows_edges(self) -> bool {
        self.edges || !self.fills()
    }

    /// Whether the pieces keep the texture of their material.
    pub(crate) fn textured(self) -> bool {
        self.mode == DisplayMode::Textured
    }

    /// The colour a piece of this material colour is drawn in. The grey takes the place of a
    /// see-through colour too: the form is what shows.
    pub(crate) fn piece_color(self, material: [f32; 4]) -> [f32; 4] {
        if self.mode == DisplayMode::Solid {
            line_rgba(theme::STUDIO_SOLID)
        } else {
            material
        }
    }

    /// Dark over the faces, light where the edges are all there is.
    pub(crate) fn edge_color(self) -> [f32; 4] {
        line_rgba(if self.fills() {
            theme::STUDIO_EDGE
        } else {
            theme::STUDIO_WIRE
        })
    }
}

/// An opaque colour as the shader takes it: the target shows its bytes as they are.
fn line_rgba(color: egui::Color32) -> [f32; 4] {
    color.to_normalized_gamma_f32()
}

/// How much farther than they are the faces are drawn under their edges, in steps of the depth
/// buffer and in the slope of the face: the edges lie on them and must win the depth test, and
/// wgpu has no depth bias for lines.
pub(crate) const FACES_UNDER_EDGES: wgpu::DepthBiasState = wgpu::DepthBiasState {
    constant: 4,
    slope_scale: 2.,
    clamp: 0.,
};

/// A picture an editor view shows behind the pieces: a rectangle standing in the world, so it
/// stays put while the camera pans and zooms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReferencePlane {
    /// The picture, as [`Renderer::set_reference_image`] took it.
    pub image: u64,
    pub center: Vec3,
    /// From the centre to the middle of its right side.
    pub right: Vec3,
    /// From the centre to the middle of its top.
    pub up: Vec3,
    /// From 0, unseen, to 1, hiding what is behind it.
    pub opacity: f32,
}

impl ReferencePlane {
    /// The plane of a picture of `size` pixels facing `view`: around `center`, upright on the
    /// screen and in its own proportions, its larger side `larger_side` long.
    pub fn facing(
        image: u64,
        size: [u32; 2],
        view: CameraView,
        center: Vec3,
        larger_side: f32,
        opacity: f32,
    ) -> Self {
        let [right, up] = view.screen_axes();
        let [width, height] = size.map(|side| side.max(1) as f32);
        let half = larger_side * 0.5 / width.max(height);
        Self {
            image,
            center,
            right: right * (width * half),
            up: up * (height * half),
            opacity,
        }
    }

    /// Two triangles over the plane. The picture's first row is its top.
    fn vertices(&self) -> [Vertex; 6] {
        let corner = |x: f32, y: f32| Vertex {
            position: (self.center + self.right * x + self.up * y).to_array(),
            normal: [0., 1., 0.],
            uv: [x * 0.5 + 0.5, 0.5 - y * 0.5],
            color: [1., 1., 1., self.opacity.clamp(0., 1.)],
            lit: 0.,
        };
        [
            corner(-1., -1.),
            corner(1., -1.),
            corner(1., 1.),
            corner(-1., -1.),
            corner(1., 1.),
            corner(-1., 1.),
        ]
    }
}

/// The larger side of the box from `min` to `max` as `view` shows it.
pub fn seen_side(view: CameraView, min: Vec3, max: Vec3) -> f32 {
    let size = max - min;
    let [across, upward] = view.screen_axes().map(|axis| size.dot(axis).abs());
    across.max(upward)
}

/// A piece as the animation poses it at another instant (onion skin): its edges alone, in its
/// own colour, drawn over everything after the pieces so that it reads through the body. Set
/// around the render of the Studio's Animação tab, like [`Display`].
#[derive(Clone, Debug, PartialEq)]
pub struct Ghost {
    pub piece: Id,
    /// The piece's world matrix at that instant, before its dimensions.
    pub world: Mat4,
    /// Straight colour and opacity of the lines.
    pub color: [f32; 4],
}

/// Whether a frame needs the pipelines of this module: another display, a reference picture or
/// ghosts. The game's own display with none of them never makes them.
pub(crate) fn needs_pipelines(display: Display, reference: bool, ghosts: bool) -> bool {
    display != Display::default() || reference || ghosts
}

/// The pipelines of the display modes and of the reference picture, made by the first frame
/// that asks for one: the player and the captures of a scene never make them.
pub(crate) struct DisplayPipelines {
    faces_under_edges: wgpu::RenderPipeline,
    edges_hidden: wgpu::RenderPipeline,
    edges_through: wgpu::RenderPipeline,
    reference: wgpu::RenderPipeline,
}

impl DisplayPipelines {
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
    ) -> Self {
        let make =
            |depth, shape, bias| make_pipeline(device, layout, shader, shader, depth, shape, bias);
        let level = wgpu::DepthBiasState::default();
        Self {
            faces_under_edges: make(DepthUse::Written, Shape::Pieces, FACES_UNDER_EDGES),
            edges_hidden: make(DepthUse::Tested, Shape::PieceEdges, level),
            edges_through: make(DepthUse::Ignored, Shape::PieceEdges, level),
            // Behind everything: drawn first, it neither tests nor writes depth.
            reference: make(DepthUse::Ignored, Shape::Surface, level),
        }
    }

    pub(crate) fn faces_under_edges(&self) -> &wgpu::RenderPipeline {
        &self.faces_under_edges
    }

    /// The pipeline of the edges: under the depth of the faces drawn, or over everything when
    /// the faces are not.
    pub(crate) fn edges(&self, display: Display) -> &wgpu::RenderPipeline {
        if display.fills() {
            &self.edges_hidden
        } else {
            &self.edges_through
        }
    }

    pub(crate) fn reference(&self) -> &wgpu::RenderPipeline {
        &self.reference
    }

    /// The pipeline of the ghosts: their edges over everything, faces of the pose included.
    pub(crate) fn ghosts(&self) -> &wgpu::RenderPipeline {
        &self.edges_through
    }
}

/// The edges of one piece in a frame, with the instance that places and colours them.
pub(crate) struct EdgeDraw {
    pub edges: Arc<cache::GpuEdges>,
    pub instance: u32,
}

impl Renderer {
    /// Uploads the picture a [`ReferencePlane`] shows as `image`, in place of the one it had.
    pub fn set_reference_image(
        &mut self,
        rs: &RenderState,
        image: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), String> {
        let limit = rs.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width as usize * height as usize * 4 != rgba.len() {
            return Err("Dimensões ou pixels da imagem inválidos para a placa de vídeo".into());
        }
        if width > limit || height > limit {
            return Err(format!(
                "A imagem tem {width} × {height} pixels e a placa de vídeo aceita até {limit} de lado"
            ));
        }
        self.reference_images.insert(
            image,
            upload_texture(rs, &self.texture_layout, width, height, rgba, false),
        );
        self.stats.texture_uploads += 1;
        Ok(())
    }

    /// Drops the picture `image`; a plane that still names it draws nothing.
    pub fn forget_reference_image(&mut self, image: u64) {
        self.reference_images.remove(&image);
    }

    /// The plane this frame draws and its picture, when there is one to show.
    pub(crate) fn reference_draw(&self) -> Option<([Vertex; 6], wgpu::BindGroup)> {
        let plane = self.reference?;
        let picture = self.reference_images.get(&plane.image)?;
        Some((plane.vertices(), picture.bind_group.clone()))
    }

    /// Makes the pipelines of this module when `display`, a reference picture or ghosts need
    /// them.
    pub(crate) fn prepare_display(
        &mut self,
        rs: &RenderState,
        display: Display,
        reference: bool,
        ghosts: bool,
    ) {
        if needs_pipelines(display, reference, ghosts) && self.display_pipelines.is_none() {
            self.display_pipelines = Some(DisplayPipelines::new(
                &rs.device,
                &self.pipeline_layout,
                &self.shader,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_display_is_what_the_game_draws() {
        let display = Display::default();
        assert_eq!(display.mode, DisplayMode::Textured);
        assert!(display.fills() && display.textured() && !display.shows_edges());
        let material = [0.2, 0.4, 0.8, 0.5];
        assert_eq!(display.piece_color(material), material);
    }

    #[test]
    fn agents_name_the_modes_and_keep_what_they_leave_out() {
        for mode in [
            DisplayMode::Textured,
            DisplayMode::Solid,
            DisplayMode::Wireframe,
        ] {
            assert_eq!(DisplayMode::from_name(mode.name()), Some(mode));
        }
        let base = Display {
            mode: DisplayMode::Solid,
            edges: true,
        };
        assert_eq!(Display::asked(base, None, None), Ok(base));
        assert_eq!(
            Display::asked(base, Some("wireframe"), Some(false)),
            Ok(Display {
                mode: DisplayMode::Wireframe,
                edges: false
            })
        );
        let error = Display::asked(base, Some("Solid"), None).unwrap_err();
        assert!(error.contains("textured, solid, wireframe"), "{error}");
    }

    #[test]
    fn solid_trades_the_painting_for_one_opaque_grey() {
        let solid = Display {
            mode: DisplayMode::Solid,
            edges: false,
        };
        assert!(solid.fills() && !solid.textured() && !solid.shows_edges());
        let grey = solid.piece_color([0.9, 0.1, 0.1, 0.3]);
        assert_eq!(grey, solid.piece_color([0., 1., 0., 1.]));
        assert_eq!(grey[3], 1.);
        for (channel, byte) in grey.iter().zip(theme::STUDIO_SOLID.to_array()) {
            assert!((channel * 255. - f32::from(byte)).abs() < 0.01, "{grey:?}");
        }
        // Light and neutral: the shading is what tells the faces apart.
        assert!(grey[..3].iter().all(|channel| *channel > 0.7));
        assert!((grey[0] - grey[2]).abs() < 0.03);
    }

    #[test]
    fn the_wireframe_always_shows_its_edges_and_no_face() {
        for edges in [false, true] {
            let wire = Display {
                mode: DisplayMode::Wireframe,
                edges,
            };
            assert!(!wire.fills() && !wire.textured() && wire.shows_edges());
            assert_eq!(wire.edge_color(), line_rgba(theme::STUDIO_WIRE));
        }
        for mode in [DisplayMode::Textured, DisplayMode::Solid] {
            let over = Display { mode, edges: true };
            assert!(over.fills() && over.shows_edges());
            assert_eq!(over.edge_color(), line_rgba(theme::STUDIO_EDGE));
            assert!(!Display { mode, edges: false }.shows_edges());
        }
        // Dark over the faces and light on the stage.
        assert!(line_rgba(theme::STUDIO_EDGE)[..3].iter().all(|c| *c < 0.2));
        assert!(line_rgba(theme::STUDIO_WIRE)[..3].iter().all(|c| *c > 0.85));
    }

    #[test]
    fn ghosts_alone_ask_for_the_pipelines_of_the_editor_views() {
        let game = Display::default();
        assert!(!needs_pipelines(game, false, false), "the game makes none");
        assert!(
            needs_pipelines(game, false, true),
            "ghosts in the game's display"
        );
        assert!(needs_pipelines(game, true, false));
        let solid = Display {
            mode: DisplayMode::Solid,
            edges: false,
        };
        assert!(needs_pipelines(solid, false, false));
    }

    #[test]
    fn the_faces_go_back_under_their_edges_and_nowhere_else() {
        let bias = FACES_UNDER_EDGES;
        assert!(bias.constant > 0 && bias.slope_scale > 0.);
        // No clamp: that would ask the device for a feature the player never needs.
        assert_eq!(bias.clamp, 0.);
        assert!(!wgpu::DepthBiasState::default().is_enabled());
    }

    const SIZE: [u32; 2] = [800, 600];

    #[test]
    fn a_reference_plane_keeps_the_proportions_of_its_picture() {
        let center = Vec3::new(2., 1., -3.);
        let tall = ReferencePlane::facing(7, [330, 520], CameraView::Front, center, 2.6, 0.6);
        assert_eq!((tall.image, tall.center, tall.opacity), (7, center, 0.6));
        assert!(tall.up.abs_diff_eq(Vec3::Y * 1.3, 1e-6), "{}", tall.up);
        assert!(
            tall.right.abs_diff_eq(Vec3::X * (1.3 * 330. / 520.), 1e-6),
            "{}",
            tall.right
        );
        let wide = ReferencePlane::facing(7, [400, 100], CameraView::Top, center, 2., 1.);
        assert!(wide.right.abs_diff_eq(Vec3::X, 1e-6));
        assert!(wide.up.abs_diff_eq(Vec3::NEG_Z * 0.25, 1e-6));
        // A picture with no size is not a division by zero.
        let empty = ReferencePlane::facing(7, [0, 0], CameraView::Front, center, 2., 1.);
        assert!(empty.right.is_finite() && empty.up.is_finite());
    }

    #[test]
    fn a_reference_plane_faces_its_view_upright_and_unmirrored() {
        let scene = Scene::new("Referência", SceneKind::ThreeD);
        let center = Vec3::new(0.5, 1., -0.25);
        for view in CameraView::ALL {
            let plane = ReferencePlane::facing(1, [200, 100], view, center, 4., 0.5);
            let vertices = plane.vertices();
            assert!(vertices.iter().all(|v| v.color == [1., 1., 1., 0.5]));
            assert!(vertices.iter().all(|v| v.lit == 0.));
            for orthographic in [true, false] {
                let mut camera = CameraState::for_scene(&scene);
                camera.target = center;
                camera.apply_view(view);
                camera.orthographic = orthographic;
                // It stands across the view, at the depth of its centre.
                let forward = camera.forward();
                assert!(plane.right.dot(forward).abs() < 1e-4, "{view:?}");
                assert!(plane.up.dot(forward).abs() < 1e-4, "{view:?}");
                for vertex in vertices {
                    let [x, y] = camera
                        .world_to_screen(Vec3::from(vertex.position), SIZE)
                        .unwrap();
                    let [u, v] = vertex.uv;
                    // The left of the picture is to the left on the screen, its top at the top.
                    assert_eq!(u < 0.5, x < SIZE[0] as f32 * 0.5, "{view:?} {x}");
                    assert_eq!(v < 0.5, y < SIZE[1] as f32 * 0.5, "{view:?} {y}");
                    assert!(u == 0. || u == 1.);
                    assert!(v == 0. || v == 1.);
                }
                // Twice as wide as tall on the screen, as the picture is.
                let corner = |i: usize| {
                    camera
                        .world_to_screen(Vec3::from(vertices[i].position), SIZE)
                        .unwrap()
                };
                let width = (corner(1)[0] - corner(0)[0]).abs();
                let height = (corner(2)[1] - corner(1)[1]).abs();
                assert!(
                    (width / height - 2.).abs() < 1e-3,
                    "{view:?}: {width} {height}"
                );
            }
        }
    }

    #[test]
    fn the_seen_side_of_a_box_is_its_larger_side_across_the_view() {
        let (min, max) = (Vec3::new(-1., 0., -2.5), Vec3::new(1., 3., 2.5));
        for (view, side) in [
            (CameraView::Front, 3.),
            (CameraView::Back, 3.),
            (CameraView::Right, 5.),
            (CameraView::Left, 5.),
            (CameraView::Top, 5.),
            (CameraView::Bottom, 5.),
        ] {
            assert_eq!(seen_side(view, min, max), side, "{view:?}");
        }
        assert_eq!(seen_side(CameraView::Front, min, min), 0.);
    }
}
