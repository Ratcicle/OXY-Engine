//! PNG painting shared by the texture panel and the native viewport: the tools, what a click or
//! a drag paints, the second row of the Pintura tab and its status line. The stroke from frame
//! to frame, the options row, the two colours and the palette, the fills, the texture panel and
//! its zoom, the texture of a piece and its size, and the keys are each in a module of their own.
mod colors;
mod fill;
mod options;
mod panel;
mod resize;
mod shortcuts;
mod stroke;
mod swatch;
mod texture;
mod zoom;

use super::PaintTool;
use crate::app::Editor;
use crate::icons::Icon;
use egui::{Color32, Pos2, Rect};
pub(crate) use fill::FaceLock;
pub(crate) use options::PaintOptions;
// What the UV tab shares with this one: the rows that fold into a menu, the box to tick, the
// image in its panel and where a point of it is on the screen.
pub(crate) use options::{check, check_width, fold};
use oxy_core::painting::BrushShape;
use oxy_render::PickHit;
pub(crate) use panel::{Canvas, primary_press};
pub(crate) use resize::ResizeDialog;
pub(crate) use shortcuts::{HELP as SHORTCUTS_HELP, list as shortcuts_list};
pub(crate) use stroke::{Gesture, LineAnchor};
use stroke::{SurfaceStep, stroke_is_over};
use swatch::paint_swatch;
pub(crate) use zoom::{TextureView, position_of, uv_at};

/// The paint tools, in the order of the Studio's first row: tool, icon, name and what it does.
/// The hover text starts with the name and the key of the tool (see [`tool_tips`]).
const PAINT_TOOLS: [(PaintTool, Icon, &str, &str); 5] = [
    (
        PaintTool::Brush,
        Icon::Brush,
        "Pincel",
        "Pinta pixels reais; arraste para fazer uma pincelada e Ctrl+Z desfaz o traço inteiro. \
         Shift+clique traça uma linha reta desde o último ponto pintado.",
    ),
    (
        PaintTool::Eraser,
        Icon::Eraser,
        "Borracha",
        "Apaga pixels até ficarem transparentes; arraste para fazer um traço e Ctrl+Z desfaz o \
         traço inteiro.",
    ),
    (
        PaintTool::Fill,
        Icon::Fill,
        "Preencher",
        "Preenche com a cor escolhida os pixels vizinhos da mesma cor, uma face, a peça inteira \
         ou toda a cor clicada.",
    ),
    (
        PaintTool::Sample,
        Icon::Sample,
        "Conta-gotas",
        "Copia a cor do pixel apontado para o pincel, sem alterar a imagem. Com outra \
         ferramenta, Alt+clique faz o mesmo.",
    ),
    (
        PaintTool::Select,
        Icon::PaintSelect,
        "Selecionar faces",
        "Escolha uma face na peça ou em sua ilha de textura. Ctrl alterna a seleção sem pintar.",
    ),
];

/// The hover text of each tool, in the order of [`PAINT_TOOLS`]: "Pincel (B). Pinta…".
fn tool_tips() -> [String; 5] {
    PAINT_TOOLS
        .map(|(tool, _, label, tip)| format!("{label} ({}). {tip}", shortcuts::tool_key(tool)))
}

/// The pixels of the selected faces, shared with the cache that keeps them between frames.
type LockedPixels = std::sync::Arc<oxy_core::painting::PixelMask>;

/// Where the pointer paints this frame.
struct PaintPoint {
    /// The point of the image, as fractions of its sides.
    uv: [f32; 2],
    /// What the piece says about the jump from the last point, on the 3D view.
    surface: Option<SurfaceStep>,
    /// The face under the pointer, on the 3D view.
    face: Option<u32>,
}

/// The Pintura tab as the native flows read it.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct QaPaint {
    pub(crate) tool: PaintTool,
    pub(crate) color: [u8; 4],
    pub(crate) second: [u8; 4],
    pub(crate) radius: f32,
    /// Opacity and softness in per cent.
    pub(crate) opacity: u32,
    pub(crate) softness: u32,
    pub(crate) square: bool,
    pub(crate) face_lock: bool,
    /// The mode of Preencher as its button names it.
    pub(crate) fill: &'static str,
    pub(crate) tolerance: u8,
    pub(crate) zoom_percent: u32,
    pub(crate) fitted: bool,
    pub(crate) resizing: bool,
}

impl PaintTool {
    /// Whether the tool draws strokes with the footprint of the brush, round or square.
    fn strokes(self) -> bool {
        matches!(self, Self::Brush | Self::Eraser)
    }
    /// The colour its stroke lays down. The Eraser carries its own, so the brush keeps its colour.
    fn stroke_color(self, brush: [u8; 4]) -> [u8; 4] {
        if self == Self::Eraser { [0; 4] } else { brush }
    }
}

impl Editor {
    #[cfg(test)]
    pub(crate) fn qa_paint_color(&mut self, color: [u8; 4]) {
        self.studio.color = color;
    }
    #[cfg(test)]
    pub(crate) fn qa_brush_color(&self) -> [u8; 4] {
        self.studio.color
    }
    /// What the native flows read of the Pintura tab: the two colours, the brush, the fill, the
    /// lock, the zoom of the texture panel and whether Tamanho da textura is open.
    #[cfg(test)]
    pub(crate) fn qa_paint(&self) -> QaPaint {
        let options = self.studio.options;
        QaPaint {
            tool: self.studio.tool,
            color: self.studio.color,
            second: self.studio.second,
            radius: options.radius,
            opacity: (options.opacity * 100.).round() as u32,
            softness: (options.softness * 100.).round() as u32,
            square: options.shape == BrushShape::Square,
            face_lock: options.face_lock,
            fill: options.fill.short(),
            tolerance: options.tolerance,
            zoom_percent: self.studio.view.percent(),
            fitted: self.studio.view.fitted(),
            resizing: self.studio.resizing(),
        }
    }
    /// The pixels the selected faces show on the texture of the selected piece, as the lock
    /// holds painting to them.
    #[cfg(test)]
    pub(crate) fn qa_selected_faces_mask(
        &mut self,
    ) -> Result<oxy_core::painting::PixelMask, String> {
        let id = self.texture_id().ok_or("Textura ausente")?;
        let image = self.state.images.get(&id).ok_or("Pixels ausentes")?;
        let size = [image.width, image.height];
        let nearest = self.paints_nearest();
        let faces = self.mesh_components().ids.clone();
        let mesh = self.model_source()?;
        fill::faces_mask(&mesh, &faces, size, nearest)
    }
    /// Paints from the texture panel, where the pointer already moves over the image.
    pub fn paint_at_uv(&mut self, uv: [f32; 2]) {
        self.paint_pixels(&PaintPoint {
            uv,
            surface: None,
            face: None,
        });
    }
    /// Paints from the piece in the 3D view, where the next face may be elsewhere on the image.
    pub(crate) fn paint_on_surface(&mut self, hit: &PickHit) {
        // A Shift+click starts from where the last stroke ended, on the piece too.
        self.arm_line();
        let step = SurfaceStep::onto(hit, self.studio.last_hit);
        self.studio.last_hit = Some((hit.position, hit.uv_extent));
        self.paint_pixels(&PaintPoint {
            uv: hit.uv,
            surface: Some(step),
            face: hit.face,
        });
    }
    /// Shift+click: see [`super::Studio::arm_line`].
    fn arm_line(&mut self) {
        let Some(id) = self.texture_id() else { return };
        if let Some(image) = self.state.images.get(&id) {
            self.studio.arm_line(&id, [image.width, image.height]);
        }
    }
    /// Whether the material of the selected piece shows its texture pixel by pixel.
    fn paints_nearest(&self) -> bool {
        self.selected
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .is_none_or(|piece| piece.material.nearest)
    }
    /// Keeps the mask of the lock for the texture `id` as the selection is now, and answers the
    /// pixels painting is held to: `Some(None)` when it is not locked, and `None` when it is
    /// but the pixels of the selected faces could not be found, so nothing may be painted.
    fn locked_pixels(&mut self, id: &str) -> Option<Option<LockedPixels>> {
        if !self.studio.locks_to(self.mesh_components()) {
            self.studio.face_lock.clear();
            return Some(None);
        }
        let image = self.state.images.get(id)?;
        let size = [image.width, image.height];
        let piece = self.scene().entity(self.selected.as_deref()?)?;
        let faces = self.mesh_components().ids.clone();
        let key = fill::LockKey::new(id, size, piece, &faces);
        let nearest = piece.material.nearest;
        // The mesh is asked for only when the mask has to be made again.
        let mut source = None;
        if !self.studio.face_lock.holds(&key) {
            source = Some(self.model_source());
        }
        let refused = self.studio.face_lock.refresh(key, || {
            let mesh = source.unwrap_or_else(|| Err("Peça não encontrada.".into()))?;
            fill::faces_mask(&mesh, &faces, size, nearest)
        });
        if let Some(why) = refused {
            self.log_once(why);
        }
        self.studio.face_lock.mask().map(Some)
    }
    /// Tells the Console of a refusal, once while it repeats frame after frame.
    fn log_once(&mut self, message: String) {
        if self.console.messages.last() != Some(&message) {
            self.log(message);
        }
    }
    fn paint_pixels(&mut self, point: &PaintPoint) {
        let tool = self.studio.tool;
        if tool == PaintTool::Select {
            return;
        }
        let Some(id) = self.texture_id() else { return };
        if !self.ensure_texture(&id) {
            return;
        }
        if self.shared_texture_waits(&id) {
            return;
        }
        if tool == PaintTool::Sample || self.studio.gesture.sample {
            if let Some(image) = self.state.images.get(&id) {
                self.studio.color = image.sample_uv(point.uv);
            }
            return;
        }
        let painted = if tool.strokes() {
            self.paint_stroke(&id, point)
        } else {
            self.paint_fill(&id, point)
        };
        match painted {
            Ok(true) => self.refresh_texture(&id),
            Ok(false) => {}
            Err(why) => self.log_once(why),
        }
    }
    /// One part of a stroke of the brush or the eraser, up to `point`.
    fn paint_stroke(&mut self, id: &str, point: &PaintPoint) -> Result<bool, String> {
        let Some(lock) = self.locked_pixels(id) else {
            return Ok(false);
        };
        let color = self.studio.tool.stroke_color(self.studio.color);
        let brush = self.studio.options.brush();
        let Some(image) = self.state.images.get_mut(id) else {
            return Ok(false);
        };
        let size = [image.width, image.height];
        let at = if point.surface.is_some() {
            let [x, y] = image.uv_pixel(point.uv);
            [x as f32 + 0.5, y as f32 + 0.5]
        } else {
            // On the panel the pointer may be past the border, and the stroke follows it there.
            [0, 1].map(|axis| (point.uv[axis] * size[axis] as f32).floor() + 0.5)
        };
        if !at.iter().all(|value| value.is_finite()) {
            return Ok(false);
        }
        let (start, mask) = self.studio.stroke_part_start(id, image, at, point.surface);
        let painted = image.stroke_part_with(mask, start, at, &brush, color, lock.as_deref());
        self.studio.line_anchor = Some(LineAnchor {
            texture: id.to_owned(),
            size,
            pixel: at,
            hit: point.surface.and(self.studio.last_hit),
        });
        painted
    }
    /// One click of Preencher at `point`: the first of the gesture fills, the drag after it
    /// does not.
    fn paint_fill(&mut self, id: &str, point: &PaintPoint) -> Result<bool, String> {
        if std::mem::replace(&mut self.studio.gesture.filled, true) {
            return Ok(false);
        }
        let Some(lock) = self.locked_pixels(id) else {
            return Ok(false);
        };
        let options = self.studio.options;
        let by_faces = matches!(
            options.fill,
            options::FillMode::Face | options::FillMode::Piece
        );
        let mesh = if by_faces {
            self.model_source().ok()
        } else {
            None
        };
        let face = match (&mesh, options.fill) {
            (Some(mesh), options::FillMode::Face) => point.face.or_else(|| {
                oxy_core::geometry::uv::pick(
                    mesh,
                    glam::Vec2::from(point.uv),
                    &self.mesh_components().ids,
                )
            }),
            _ => None,
        };
        let nearest = self.paints_nearest();
        let color = self.studio.color;
        let Some(image) = self.state.images.get_mut(id) else {
            return Ok(false);
        };
        fill::Fill {
            mode: options.fill,
            at: image.uv_pixel(point.uv),
            face,
            color,
            tolerance: options.tolerance,
            nearest,
            mesh: mesh.as_ref(),
            lock: lock.as_deref(),
        }
        .apply(image)
    }
    /// Paint tools in the Studio's first row.
    pub(crate) fn paint_tool_choice(&mut self, ui: &mut egui::Ui) {
        let tips = tool_tips();
        let tools: [(PaintTool, Icon, &str, &str); 5] = std::array::from_fn(|index| {
            let (tool, icon, label, _) = PAINT_TOOLS[index];
            (tool, icon, label, tips[index].as_str())
        });
        let labels = tools.map(|(_, _, label, _)| label);
        let names =
            ui.available_width() >= crate::widgets::segmented_icons_width(ui, &labels, true);
        if names
            || ui.available_width() >= crate::widgets::segmented_icons_width(ui, &labels, false)
        {
            crate::widgets::segmented_icons(ui, &mut self.studio.tool, &tools, names);
        } else {
            let (_, icon, label, _) = tools
                .into_iter()
                .find(|(tool, ..)| *tool == self.studio.tool)
                .unwrap_or(tools[0]);
            crate::icons::menu_button(
                ui,
                icon,
                "Pintar",
                &format!("Ferramenta: {label}. Abra para escolher outra ferramenta de pintura."),
                false,
                |ui| {
                    for (tool, icon, label, tip) in tools {
                        if crate::icons::button(
                            ui,
                            icon,
                            label,
                            tip,
                            self.studio.tool == tool,
                            true,
                        )
                        .clicked()
                        {
                            self.studio.tool = tool;
                            ui.close();
                        }
                    }
                },
            );
        }
    }
    /// Second Pintura row: the two colours and the options of the tool at the left, the texture
    /// actions at the right.
    fn paint_toolbar(&mut self, ui: &mut egui::Ui) {
        use crate::icons::{self, Icon};
        let (rect, mut right) = crate::widgets::toolbar_right(ui, super::ROW_HEIGHT);
        icons::menu_button(
            &mut right,
            Icon::TextureNew,
            "Textura",
            "Criar, importar, exportar, mudar o tamanho, substituir ou remover o vínculo da textura.",
            true,
            |ui| self.paint_texture_actions(ui),
        );
        let mut left = crate::widgets::toolbar_left(ui, rect, &right);
        left.spacing_mut().item_spacing.x = options::SPACING;
        // What the left of the row asks for: the two colours, the name of the colour and every
        // option of the tool. In a short row the name of the colour goes first, and then the
        // options that still do not fit go into the Opções menu.
        let (color, tool) = (self.studio.color, self.studio.tool);
        let every_option = options::needed(&mut left, tool, &self.studio.options);
        let room = left.available_width();
        let named = room >= colors::button_width(&left, color, true) + every_option;
        if named || room >= colors::button_width(&left, color, false) {
            self.paint_colors(&mut left, named);
            options::row(&mut left, tool, &mut self.studio.options);
        }
        #[cfg(test)]
        {
            self.studio.header_bottom = ui.cursor().top();
        }
    }
    /// Whether changing the pixels of the texture `id` waits for the person: other pieces or
    /// images show it too, and they have not yet chosen between it and a copy of their own.
    pub(in crate::studio) fn shared_texture_waits(&self, id: &str) -> bool {
        self.texture_uses(id) > 1 && self.studio.shared_edit.as_deref() != Some(id)
    }
    /// The warning over a texture that waits ([`Self::shared_texture_waits`]), with the two
    /// ways on: change it for every piece that shows it, or work on a copy.
    pub(in crate::studio) fn shared_texture_banner(&mut self, ui: &mut egui::Ui, id: &str) {
        if !self.shared_texture_waits(id) {
            return;
        }
        let uses = self.texture_uses(id);
        let text = format!(
            "Esta textura está vinculada a {uses} peças ou imagens. A pintura afetará todas essas referências."
        );
        crate::widgets::banner(ui, &text, |ui| {
            if ui.button("Editar textura compartilhada").clicked() {
                self.studio.shared_edit = Some(id.to_owned());
            }
            if ui.button("Criar cópia independente").clicked() {
                self.copy_texture(id)
            }
        });
    }
    pub(super) fn paint_ui(&mut self, ui: &mut egui::Ui) {
        let compact = ui.available_width() < 620. || ui.available_height() < 340.;
        if ui.input(stroke_is_over) {
            self.studio.end_stroke();
        }
        if let Some(id) = self.texture_id() {
            self.ensure_texture(&id);
        }
        self.paint_toolbar(ui);
        if self.selected.is_none() {
            self.viewport(ui, true);
            return;
        }
        let Some(id) = self.texture_id() else {
            let area = ui.available_rect_before_wrap();
            self.viewport(ui, true);
            self.paint_missing_texture(ui, area);
            return;
        };
        self.shared_texture_banner(ui, &id);
        let texture_name = self
            .state
            .project
            .asset(&id)
            .map_or_else(|| "Textura".to_owned(), |a| a.name.clone());
        let mesh = self.model_source().ok();
        let key = self
            .state
            .images
            .buffer_identity(&id)
            .map(|identity| (id.clone(), identity));
        self.texture_and_view(ui, compact, |editor, ui| {
            editor.texture_panel(ui, &id, &texture_name, mesh.as_ref(), key);
        });
    }
    /// The work area of the tabs that show the texture: its panel at the left, drawn by
    /// `panel`, and the 3D view of the piece at the right. The Pintura and the UV tabs share
    /// the panel, so its width is the same in both. `compact` is a small work area, where the
    /// panel takes less of it.
    pub(in crate::studio) fn texture_and_view(
        &mut self,
        ui: &mut egui::Ui,
        compact: bool,
        panel: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        let width = (ui.available_width() * if compact { 0.35 } else { 0.48 }).max(100.);
        let max_width = if compact {
            width
        } else {
            (ui.available_width() * 0.65).max(100.)
        };
        egui::SidePanel::left("paint_pixels")
            .resizable(true)
            .default_width(width)
            .width_range(100.0..=max_width)
            .show_inside(ui, |ui| panel(self, ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| {
                self.viewport(ui, true);
            });
    }
    /// Outline of the brush where the pointer is on the piece: what a stamp would cover there.
    pub(crate) fn draw_brush_on_surface(
        &self,
        ui: &egui::Ui,
        rect: Rect,
        hit: &PickHit,
        pointer: Pos2,
    ) {
        let painter = ui.painter_at(rect);
        let size = self
            .texture_id()
            .and_then(|id| self.state.images.get(&id))
            .map(|image| [image.width, image.height]);
        // With Alt held the click picks a colour: the brush covers nothing.
        let strokes = self.studio.tool.strokes() && !ui.input(|i| i.modifiers.alt);
        if strokes && let (Some([u, v]), Some(size)) = (hit.uv_axes, size) {
            let [width, height] = size.map(|side| side.max(1) as f32);
            let radius = self.studio.options.radius;
            let (along_u, along_v) = (u * radius / width, v * radius / height);
            // The stamp is centred on the pixel under the pointer, not on the pointer.
            let pixel = zoom::pixel_center(hit.uv, size);
            let center = hit.position + u * (pixel[0] - hit.uv[0]) + v * (pixel[1] - hit.uv[1]);
            let points = brush_points(self.studio.options.shape);
            let outline: Vec<_> = points
                .iter()
                .filter_map(|[across, down]| {
                    let point = center + along_u * *across + along_v * *down;
                    oxy_render::collider_debug::project(&self.camera, rect, point)
                })
                .collect();
            if outline.len() == points.len() {
                painter.add(egui::Shape::closed_line(outline.clone(), RING_SHADOW));
                painter.add(egui::Shape::closed_line(outline, RING));
                return;
            }
        }
        painter.circle_stroke(pointer, 8., RING_SHADOW);
        painter.circle_stroke(pointer, 8., RING);
    }
    /// Tool, colour and next step for the viewport status line.
    pub(crate) fn paint_status(&self) -> (Color32, String, &'static str) {
        let [r, g, b, a] = self.studio.color;
        let brush = if a == 0 {
            crate::theme::TEXT_MUTED
        } else {
            Color32::from_rgb(r, g, b)
        };
        let tool = self.studio.tool;
        let locked = self.studio.locks_to(self.mesh_components());
        let title = options::status(tool, &self.studio.options, locked);
        let Some(id) = self.texture_id() else {
            return (
                crate::theme::TEXT_MUTED,
                "Sem textura".into(),
                "crie uma textura para pintar esta peça",
            );
        };
        if self.shared_texture_waits(&id) {
            return (
                crate::theme::WARNING,
                "Pintura pausada".into(),
                "escolha uma opção no aviso acima",
            );
        }
        let (dot, hint) = match tool {
            PaintTool::Brush => (
                brush,
                "arraste na peça ou na textura · Shift+clique traça uma linha",
            ),
            PaintTool::Eraser => (
                crate::theme::TEXT_MUTED,
                "arraste para apagar · Ctrl+Z desfaz o traço",
            ),
            PaintTool::Fill => (brush, self.studio.options.fill.hint()),
            PaintTool::Sample => (
                crate::theme::ACCENT_BRIGHT,
                "clique num pixel para copiar a cor",
            ),
            PaintTool::Select => (
                crate::theme::HIGHLIGHT,
                "clique numa face na peça ou na ilha · Ctrl alterna",
            ),
        };
        (dot, title, hint)
    }
}

/// The outline of the brush reads over any texture: light, on a dark edge.
const RING: egui::Stroke = egui::Stroke {
    width: 1.,
    color: Color32::WHITE,
};
const RING_SHADOW: egui::Stroke = egui::Stroke {
    width: 3.,
    color: Color32::from_black_alpha(130),
};

/// The outline of a brush of radius 1 around its centre, across and down the image: a circle
/// in enough points to look round, or the four corners of a square.
fn brush_points(shape: BrushShape) -> Vec<[f32; 2]> {
    const ROUND: usize = 48;
    match shape {
        BrushShape::Round => (0..ROUND)
            .map(|index| {
                let angle = index as f32 / ROUND as f32 * std::f32::consts::TAU;
                [angle.cos(), angle.sin()]
            })
            .collect(),
        BrushShape::Square => vec![[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::painting::PaintImage;

    const BRUSH: [u8; 4] = [198, 82, 63, 255];

    #[test]
    fn the_eraser_lays_down_transparency_whatever_the_brush_colour() {
        assert_eq!(PaintTool::Eraser.stroke_color(BRUSH), [0; 4]);
        assert_eq!(PaintTool::Brush.stroke_color(BRUSH), BRUSH);
    }

    #[test]
    fn the_eraser_comes_right_after_the_brush() {
        assert_eq!(
            PAINT_TOOLS.map(|(_, _, label, _)| label),
            [
                "Pincel",
                "Borracha",
                "Preencher",
                "Conta-gotas",
                "Selecionar faces"
            ]
        );
    }

    #[test]
    fn the_hover_text_of_a_tool_starts_with_its_name_and_its_key() {
        let tips = tool_tips();
        for (tip, start) in tips.iter().zip([
            "Pincel (B). Pinta",
            "Borracha (E). Apaga",
            "Preencher (G). Preenche",
            "Conta-gotas (I). Copia",
            "Selecionar faces (F). Escolha",
        ]) {
            assert!(tip.starts_with(start), "{tip}");
        }
    }

    #[test]
    fn the_outline_of_the_brush_is_round_or_square_as_the_brush_is() {
        let round = brush_points(BrushShape::Round);
        assert_eq!(round.len(), 48);
        assert!(
            round
                .iter()
                .all(|[x, y]| ((x * x + y * y).sqrt() - 1.).abs() < 1e-5)
        );
        assert_eq!(
            brush_points(BrushShape::Square),
            [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]
        );
    }

    #[test]
    fn only_the_brush_and_the_eraser_draw_strokes() {
        assert!(PaintTool::Brush.strokes() && PaintTool::Eraser.strokes());
        for tool in [PaintTool::Fill, PaintTool::Sample, PaintTool::Select] {
            assert!(!tool.strokes());
        }
    }

    #[test]
    fn an_eraser_stroke_clears_what_a_brush_stroke_would_cover() {
        let (from, to) = ([6.5, 6.5], [24.5, 20.5]);
        let mut erased = PaintImage::new(32, 32, BRUSH).unwrap();
        let color = PaintTool::Eraser.stroke_color(BRUSH);
        assert!(erased.stroke(from, to, 3., color));
        let mut reach = PaintImage::new(32, 32, [255; 4]).unwrap();
        reach.stroke(from, to, 3., [10, 10, 10, 255]);
        for y in 0..32 {
            for x in 0..32 {
                let covered = reach.pixel(x, y) != [255; 4];
                let expected = if covered { [0; 4] } else { BRUSH };
                assert_eq!(erased.pixel(x, y), expected, "pixel {x}, {y}");
            }
        }
    }
}
