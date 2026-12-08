//! PNG painting shared by the texture panel and the native viewport: the tools, what a click or
//! a drag paints, the second row of the Pintura tab and its status line. The stroke from frame
//! to frame, the area painting is held to and its ants, the piece of the image that floats over
//! it, what was copied of it, where the Carimbo copies from, the drag of a shape, a gradient or an
//! area, the choice of the tool, the options row, the two colours and the palette, the fills, the
//! texture panel and its zoom, the texture of a piece and its size, and the keys are each in a
//! module of their own.
mod ants;
mod area;
mod clipboard;
mod colors;
mod drag;
mod fill;
mod floating;
mod options;
mod panel;
mod resize;
mod shortcuts;
mod stamp;
mod stroke;
mod swatch;
mod texture;
mod tools;
mod zoom;

use super::PaintTool;
use crate::app::Editor;
pub(crate) use area::AreaClip;
pub(crate) use clipboard::{ClipboardKeys, CopiedPixels};
pub(crate) use drag::PaintDrag;
use egui::{Color32, Pos2, Rect};
pub(crate) use fill::FaceLock;
pub(crate) use floating::{AGENT_CHANGED, FILE_CHANGED, FloatingPiece};
pub(crate) use options::{BANDS, KeptOptions, PaintOptions, THICKNESS};
// What the UV tab shares with this one: the rows that fold into a menu, the box to tick, the
// image in its panel and where a point of it is on the screen.
pub(crate) use options::{check, check_width, fold};
use oxy_core::painting::{BrushShape, ShapeKind};
use oxy_render::PickHit;
pub(crate) use panel::{Canvas, press_event, primary_press};
pub(crate) use resize::ResizeDialog;
pub(crate) use shortcuts::{HELP as SHORTCUTS_HELP, list as shortcuts_list};
pub(crate) use stamp::Stamp;
pub(crate) use stroke::{Gesture, LineAnchor};
use stroke::{SurfaceStep, stroke_is_over};
use swatch::paint_swatch;
pub(crate) use zoom::{TextureView, position_of, uv_at};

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
    /// Formas: an ellipse or a rectangle, the thickness of its outline (none when filled), and
    /// the size in pixels of the one being dragged, or of the gradient.
    pub(crate) ellipse: bool,
    pub(crate) outline: Option<u32>,
    pub(crate) dragging: Option<[u32; 2]>,
    /// Gradiente: to transparent or to the second colour, its bands (none when smooth), and the
    /// whole piece or one face.
    pub(crate) fade: bool,
    pub(crate) bands: Option<u32>,
    pub(crate) whole_piece: bool,
    /// Carimbo: the pixel it copies from, when it is of the texture on screen, and its mode.
    pub(crate) origin: Option<[u32; 2]>,
    pub(crate) stamp_fixed: bool,
    /// The area marked on the texture: its first and its last pixel.
    pub(crate) area: Option<[[u32; 2]; 2]>,
    /// The floating piece: where its top-left pixel is, its size, and whether it was lifted.
    pub(crate) piece: Option<([i64; 2], [u32; 2], bool)>,
}

impl PaintTool {
    /// Whether the tool draws strokes with the footprint of the brush, round or square.
    fn strokes(self) -> bool {
        matches!(self, Self::Brush | Self::Eraser | Self::Stamp)
    }
    /// Whether the tool changes pixels, so that what holds the painting holds it.
    fn paints(self) -> bool {
        !matches!(self, Self::Sample | Self::Select | Self::Area)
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
            ellipse: options.kept.shape == ShapeKind::Ellipse,
            outline: options.kept.outline.then_some(options.kept.thickness),
            dragging: self.studio.drag.as_ref().and_then(PaintDrag::extent),
            fade: options.kept.fade,
            bands: options.kept.banded.then_some(options.kept.bands),
            whole_piece: options.kept.whole_piece,
            origin: self.stamp_origin(),
            stamp_fixed: options.kept.stamp_fixed,
            area: self.studio.area.pixels().map(|a| [a.min(), a.max()]),
            piece: self.qa_paint_piece(),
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
    /// The pixels every tool that paints is held to on the texture `id`: those of the selected
    /// faces, when painting is locked to them, that are in the area, when one is marked. Answers
    /// as [`Self::locked_pixels`]. A gradient has faces of its own (see `drag`).
    fn painting_clip(&mut self, id: &str) -> Option<Option<LockedPixels>> {
        let lock = self.locked_pixels(id)?;
        self.hold_to_area(lock)
    }
    /// Tells the Console of a refusal, once while it repeats frame after frame.
    fn log_once(&mut self, message: String) {
        if self.console.messages.last() != Some(&message) {
            self.log(message);
        }
    }
    /// Whether a click selects the face under it. With Alt it picks a colour, as with any tool.
    pub(crate) fn paint_selecting(&self) -> bool {
        self.studio.tool == PaintTool::Select && !self.studio.gesture.sample
    }
    fn paint_pixels(&mut self, point: &PaintPoint) {
        let tool = self.studio.tool;
        if self.paint_selecting() {
            return;
        }
        let Some(id) = self.texture_id() else { return };
        if !self.ensure_texture(&id) {
            return;
        }
        // Reading a colour changes no texture, so a shared one does not have to wait.
        if tool == PaintTool::Sample || self.studio.gesture.sample {
            // The colour the person sees, a floating piece with it.
            if let Some(color) = self.shown_image(&id).map(|image| image.sample_uv(point.uv)) {
                self.studio.color = color;
            }
            return;
        }
        if self.shared_texture_waits(&id) {
            return;
        }
        // Drawn only in the texture panel, from one point to another (see `drag`).
        if tool.drags() {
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
    /// One part of a stroke of the brush, the eraser or the Carimbo, up to `point`. With nowhere
    /// to copy from the Carimbo does nothing.
    fn paint_stroke(&mut self, id: &str, point: &PaintPoint) -> Result<bool, String> {
        let clones = self.studio.tool == PaintTool::Stamp;
        if clones && self.stamp_origin().is_none() {
            return Ok(false);
        }
        let Some(clip) = self.painting_clip(id) else {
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
        let start = self
            .studio
            .stroke_part_start(id, image, at, point.surface)
            .0;
        let source = clones.then(|| self.studio.clone_source(start)).flatten();
        let Some((_, mask)) = &mut self.studio.stroke_mask else {
            return Ok(false);
        };
        let clip = clip.as_deref();
        let painted = match source {
            Some(source) => image.stroke_part_from(mask, start, at, &brush, source, clip),
            None => image.stroke_part_with(mask, start, at, &brush, color, clip),
        };
        if painted == Ok(true) {
            self.studio.clone_painted();
        }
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
        let Some(clip) = self.painting_clip(id) else {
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
            lock: clip.as_deref(),
        }
        .apply(image)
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
        // options that still do not fit go into the Opções menu. The Carimbo lays no colour of
        // its own, so its row has no name.
        let (color, tool) = (self.studio.color, self.studio.tool);
        let every_option = options::needed(&mut left, tool, &self.studio.options);
        let room = left.available_width();
        let named = tool != PaintTool::Stamp
            && room >= colors::button_width(&left, color, true) + every_option;
        if named || room >= colors::button_width(&left, color, false) {
            self.paint_colors(&mut left, named);
            let area = options::AreaState {
                marked: self.studio.area.pixels().is_some(),
                lifted: self.studio.floating.as_ref().map(|piece| piece.told().1),
                copied: self.copied_pixels.is_some(),
            };
            if let Some(asked) = options::row(&mut left, tool, &mut self.studio.options, area) {
                self.paint_area_action(asked);
            }
        }
        #[cfg(test)]
        {
            self.studio.header_bottom = ui.cursor().top();
        }
    }
    /// What a button of Selecionar área does.
    fn paint_area_action(&mut self, asked: options::AreaAction) {
        use options::AreaAction;
        match asked {
            AreaAction::Copy => {
                self.copy_paint_area();
            }
            AreaAction::Cut => self.cut_paint_area(),
            AreaAction::Paste => self.paste_copied_pixels(),
            AreaAction::Erase => self.erase_paint_area(area::ERASE_STEP),
            AreaAction::Turn => {
                self.turn_paint_piece();
            }
            AreaAction::Flip(flip) => {
                self.flip_paint_piece(flip);
            }
            AreaAction::Land => {
                self.land_paint_piece();
            }
            AreaAction::GiveUp => {
                self.give_up_paint_piece();
            }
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
        self.studio.follow_stamp_mode();
        if let Some(id) = self.texture_id() {
            self.ensure_texture(&id);
        }
        // A key or a click in another panel may have changed the piece or the image in this
        // frame: what is drawn from here on is never the area of the one before.
        self.follow_paint_area();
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
        let ctx = ui.ctx().clone();
        let range = 100.0..=max_width;
        crate::widgets::held_panel(&ctx, "paint_pixels", width, range, true, |range| {
            egui::SidePanel::left("paint_pixels")
                .resizable(true)
                .default_width(width)
                .width_range(range)
                .show_inside(ui, |ui| panel(self, ui))
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| {
                self.viewport(ui, true);
            });
    }
    /// Outline of the brush where the pointer is on the piece: what a stamp would cover there. A
    /// ring for a tool whose click does something there, and nothing for one that draws only on
    /// the texture.
    pub(crate) fn draw_brush_on_surface(
        &self,
        ui: &egui::Ui,
        rect: Rect,
        hit: &PickHit,
        pointer: Pos2,
    ) {
        // With Alt held the click picks a colour with any tool, and with Ctrl the origin of the
        // Carimbo: the brush covers nothing.
        let picks = self.studio.click_picks(ui.input(|i| i.modifiers));
        if self.studio.tool.drags() && !picks {
            return;
        }
        let painter = ui.painter_at(rect);
        let size = self
            .texture_id()
            .and_then(|id| self.state.images.get(&id))
            .map(|image| [image.width, image.height]);
        let strokes = self.studio.tool.strokes() && !picks;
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
        ring(&painter, pointer, 8., RING_SHADOW);
        ring(&painter, pointer, 8., RING);
    }
    /// Tool, colour and next step for the viewport status line. `fits` tells whether the line
    /// has room for a title and the hint after it, if any: a title too wide would take the whole
    /// line away.
    pub(crate) fn paint_status(
        &self,
        fits: impl Fn(&str, &str) -> bool,
    ) -> (Color32, String, &'static str) {
        let [r, g, b, a] = self.studio.color;
        let brush = if a == 0 {
            crate::theme::TEXT_MUTED
        } else {
            Color32::from_rgb(r, g, b)
        };
        let tool = self.studio.tool;
        let locked = self.studio.locks_to(self.mesh_components());
        let dragged = self.studio.drag.as_ref().and_then(PaintDrag::extent);
        let area = self.shown_paint_area();
        let in_area = self.studio.area.pixels().is_some();
        let floating = self.studio.floating.as_ref().map(FloatingPiece::told);
        let origin = self.stamp_origin().is_some();
        let title = match dragged {
            _ if tool == PaintTool::Area => floating.map_or_else(
                || options::area_status(area),
                |(size, lifted, _)| options::piece_status(size, lifted),
            ),
            Some(size) => {
                let fits = |title: &str| fits(title, "");
                options::dragging_status(tool, &self.studio.options, size, fits)
            }
            None if tool.drags() && self.studio.hover_uv.is_some() => {
                let kept = &self.studio.options.kept;
                options::status_on_piece(tool, kept, in_area, ON_PIECE, &fits)
            }
            None => {
                let fits = |title: &str| fits(title, "");
                let options = &self.studio.options;
                if in_area {
                    options::status_in_area(tool, options, origin, locked, fits)
                } else {
                    options::status_in(tool, options, origin, locked, fits)
                }
            }
        };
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
            PaintTool::Stamp if origin => (
                Color32::WHITE,
                "arraste para copiar · Ctrl+clique muda a origem",
            ),
            PaintTool::Stamp => (crate::theme::TEXT_MUTED, "Ctrl+clique marca de onde copiar"),
            PaintTool::Fill => (brush, self.studio.options.fill.hint()),
            PaintTool::Gradient => {
                let hint = if dragged.is_some() {
                    "solte para pintar · Esc desiste"
                } else if self.studio.hover_uv.is_some() {
                    ON_PIECE
                } else {
                    "arraste do começo ao fim, na textura"
                };
                (brush, hint)
            }
            PaintTool::Shapes => {
                let hint = if dragged.is_some() {
                    "solte para desenhar · Esc desiste"
                } else if self.studio.hover_uv.is_some() {
                    ON_PIECE
                } else if self.studio.options.kept.shape == ShapeKind::Rect {
                    "arraste na textura · Shift faz um quadrado"
                } else {
                    "arraste na textura · Shift faz um círculo"
                };
                (brush, hint)
            }
            PaintTool::Sample => (
                crate::theme::ACCENT_BRIGHT,
                "clique num pixel para copiar a cor",
            ),
            PaintTool::Select => (
                crate::theme::HIGHLIGHT,
                "clique numa face na peça ou na ilha · Ctrl alterna",
            ),
            PaintTool::Area => {
                let redo_waits = floating.is_some_and(|(.., waits)| waits);
                let hint = if redo_waits {
                    "pouse ou desista antes de refazer"
                } else if let Some((_, lifted, _)) = floating {
                    // On the piece too, where the person looks at how the pixels fit.
                    if lifted {
                        "Enter pousa · Esc desiste"
                    } else {
                        "arraste até o lugar · Enter pousa · Esc desiste"
                    }
                } else if dragged.is_some() {
                    "solte para marcar · Esc cancela"
                } else if self.studio.hover_uv.is_some() {
                    ON_PIECE
                } else if area.is_some() {
                    "arraste por dentro para mover · Esc solta"
                } else {
                    "arraste na textura para marcar um retângulo"
                };
                let dot = if redo_waits {
                    crate::theme::WARNING
                } else if area.is_some() {
                    Color32::WHITE
                } else {
                    crate::theme::TEXT_MUTED
                };
                (dot, hint)
            }
        };
        (dot, title, hint)
    }
}

/// What the status line tells a tool that draws only on the texture with the pointer on the
/// piece.
const ON_PIECE: &str = "desenhe na textura, à esquerda";

/// The outline of the brush reads over any texture: light, on a dark edge.
const RING: egui::Stroke = egui::Stroke {
    width: 1.,
    color: Color32::WHITE,
};
const RING_SHADOW: egui::Stroke = egui::Stroke {
    width: 3.,
    color: Color32::from_black_alpha(130),
};

/// A circle whose line is centred on `radius`, as egui's other lines are: its own circles have
/// the line outside, which would leave the dark edge at one side of the light line only.
fn ring(painter: &egui::Painter, center: Pos2, radius: f32, stroke: egui::Stroke) {
    painter.circle_stroke(center, (radius - stroke.width / 2.).max(0.), stroke);
}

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
    fn only_the_brush_the_eraser_and_the_stamp_draw_strokes() {
        for tool in [PaintTool::Brush, PaintTool::Eraser, PaintTool::Stamp] {
            assert!(tool.strokes() && tool.paints() && !tool.drags());
        }
        for tool in [
            PaintTool::Fill,
            PaintTool::Gradient,
            PaintTool::Shapes,
            PaintTool::Sample,
            PaintTool::Select,
            PaintTool::Area,
        ] {
            assert!(!tool.strokes());
            let drags = [PaintTool::Gradient, PaintTool::Shapes, PaintTool::Area].contains(&tool);
            assert_eq!(tool.drags(), drags);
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
