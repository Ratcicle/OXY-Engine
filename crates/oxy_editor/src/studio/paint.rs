//! Basic PNG painting shared by the pixel canvas and the native viewport.
use super::PaintTool;
use crate::app::Editor;
use crate::icons::Icon;
use egui::{Color32, Pos2, Rect, Sense, Vec2};
use oxy_core::{
    document::*,
    painting::{PaintImage, StrokeMask},
    persistence,
};
use oxy_render::PickHit;

/// How far a stroke on a piece may jump on the image, as a fraction of its size, beyond what the
/// motion on the surface explains, and still keep its line. The triangles of a cone are apart on
/// the image and the line between them crosses nothing; a longer jump is another part of the
/// texture, as across a seam, and a line to it would streak over what lies between. Never more
/// than the smaller of the two triangles it joins: the gap beside a triangle of a cone is at most
/// that wide, and the next cell of an atlas is at least the island of either and the gutter away.
const STROKE_JUMP: f32 = 0.1;

/// The paint tools, in the order of the Studio's first row: tool, icon, name and hover text.
const PAINT_TOOLS: [(PaintTool, Icon, &str, &str); 5] = [
    (
        PaintTool::Brush,
        Icon::Brush,
        "Pincel",
        "Pinta pixels reais; arraste para fazer uma pincelada e Ctrl+Z desfaz o traço inteiro.",
    ),
    (
        PaintTool::Eraser,
        Icon::Eraser,
        "Borracha",
        "Apaga pixels até ficarem transparentes; arraste para fazer um traço e Ctrl+Z desfaz o traço inteiro.",
    ),
    (
        PaintTool::Fill,
        Icon::Fill,
        "Preencher região",
        "Preenche a região de pixels conectados com a cor escolhida.",
    ),
    (
        PaintTool::Sample,
        Icon::Sample,
        "Conta-gotas",
        "Copia a cor do pixel apontado para o pincel, sem alterar a imagem.",
    ),
    (
        PaintTool::Select,
        Icon::PaintSelect,
        "Selecionar faces",
        "Escolha uma face na peça ou em sua ilha de textura. Ctrl alterna a seleção sem pintar.",
    ),
];

/// What the piece under the pointer says about this frame's part of a stroke, in fractions of
/// the image.
#[derive(Clone, Copy)]
struct SurfaceStep {
    /// How far the motion on the surface goes on the image.
    motion: glam::Vec2,
    /// Width and height of the smaller of the triangles the step joins, per axis.
    extent: [f32; 2],
}

impl SurfaceStep {
    /// The step onto `hit` from `last`, the position and the triangle extent the stroke left.
    fn onto(hit: &PickHit, last: Option<(glam::Vec3, [f32; 2])>) -> Self {
        let (moved, before) = last.map_or((glam::Vec3::ZERO, hit.uv_extent), |(at, extent)| {
            (hit.position - at, extent)
        });
        Self {
            motion: image_motion(moved, hit.uv_axes),
            extent: [
                hit.uv_extent[0].min(before[0]),
                hit.uv_extent[1].min(before[1]),
            ],
        }
    }
}

/// How far on the image, as a fraction of its size, a motion on a surface whose texture axes are
/// `axes` goes. Solves moved = u * first + v * second in the plane of the two axes.
fn image_motion(moved: glam::Vec3, axes: Option<[glam::Vec3; 2]>) -> glam::Vec2 {
    let Some([first, second]) = axes else {
        return glam::Vec2::ZERO;
    };
    let (aa, ab, bb) = (first.dot(first), first.dot(second), second.dot(second));
    let determinant = aa * bb - ab * ab;
    if determinant <= 1e-6 * aa * bb {
        return glam::Vec2::ZERO;
    }
    let (along_a, along_b) = (moved.dot(first), moved.dot(second));
    glam::Vec2::new(along_a * bb - along_b * ab, along_b * aa - along_a * ab) / determinant
}

/// Whether the jump on the image from `last` to `point`, in pixels of an image of `size`, is one
/// the motion on the surface explains.
fn stroke_continues(last: [f32; 2], point: [f32; 2], step: SurfaceStep, size: [f32; 2]) -> bool {
    (0..2).all(|axis| {
        // One pixel more: both ends of the jump were rounded to pixels.
        let limit = STROKE_JUMP.min(step.extent[axis] + 1. / size[axis]);
        ((point[axis] - last[axis]) / size[axis] - step.motion[axis]).abs() <= limit
    })
}

/// Whether what the last stroke left no longer counts on this frame. The frame of the release
/// still belongs to it, since a click paints there. A new press never does: when a frame runs
/// long, the second of two quick clicks arrives with no idle frame after the first.
fn stroke_is_over(input: &egui::InputState) -> bool {
    input.pointer.primary_pressed()
        || !(input.pointer.primary_down() || input.pointer.primary_released())
}

impl super::Studio {
    /// The stroke is over: what comes next starts a new line over an empty mask.
    pub(crate) fn end_stroke(&mut self) {
        self.last_pixel = None;
        self.last_hit = None;
        self.stroke_mask = None;
    }
    /// Where this frame's part of a stroke on the texture `id` starts, and what the stroke
    /// already painted there. `surface` is what the piece says about the jump, when the stroke
    /// runs over the 3D view.
    fn stroke_part_start(
        &mut self,
        id: &str,
        image: &PaintImage,
        point: [f32; 2],
        surface: Option<SurfaceStep>,
    ) -> ([f32; 2], &mut StrokeMask) {
        match &self.stroke_mask {
            Some((owner, mask)) if owner == id && mask.fits(image) => {}
            current => {
                // Another image in the middle of a stroke: the last point was not on this one.
                if current.is_some() {
                    self.last_pixel = None;
                }
                self.stroke_mask = Some((id.to_owned(), StrokeMask::new(image)));
            }
        }
        let size = [image.width as f32, image.height as f32];
        let start = self
            .last_pixel
            .filter(|last| surface.is_none_or(|step| stroke_continues(*last, point, step, size)))
            .unwrap_or(point);
        self.last_pixel = Some(point);
        (start, &mut self.stroke_mask.as_mut().expect("Just made").1)
    }
}

impl PaintTool {
    /// Whether the tool draws strokes with the round footprint of the brush.
    fn strokes(self) -> bool {
        matches!(self, Self::Brush | Self::Eraser)
    }
    /// The colour its stroke lays down. The Eraser carries its own, so the brush keeps its colour.
    fn stroke_color(self, brush: [u8; 4]) -> [u8; 4] {
        if self == Self::Eraser { [0; 4] } else { brush }
    }
}

impl Editor {
    fn texture_id(&self) -> Option<Id> {
        self.selected
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .and_then(|e| {
                e.material
                    .texture
                    .clone()
                    .or_else(|| e.ui.as_ref().and_then(|u| u.texture.clone()))
            })
    }
    fn texture_uses(&self, id: &str) -> usize {
        self.state
            .project
            .scenes
            .iter()
            .flat_map(|s| &s.entities)
            .chain(
                self.state
                    .project
                    .assets
                    .iter()
                    .filter_map(|a| a.model.as_ref())
                    .flatten(),
            )
            .filter(|e| {
                e.material.texture.as_deref() == Some(id)
                    || e.ui.as_ref().and_then(|u| u.texture.as_deref()) == Some(id)
            })
            .count()
    }
    /// The name and path a new image called `name` gets, its file written at the next save (see
    /// `persistence::new_asset_file`).
    fn new_texture_file(&self, id: &str, name: &str) -> (String, String) {
        let root = self.path.as_deref().and_then(std::path::Path::parent);
        persistence::new_asset_file(&self.state.project, root, id, name, AssetKind::Texture)
    }
    fn create_texture(&mut self, size: u32) {
        let Some(entity_id) = self.selected.clone() else {
            return;
        };
        let id = new_id();
        let name = format!(
            "Pintura {size} · {}",
            self.scene()
                .entity(&entity_id)
                .map(|e| e.name.as_str())
                .unwrap_or("peça")
        );
        match PaintImage::new(size, size, [235, 231, 218, 255]) {
            Ok(image) => {
                self.state.images.insert(id.clone(), image);
                let (name, path) = self.new_texture_file(&id, &name);
                self.state.project.assets.push(Asset {
                    id: id.clone(),
                    name,
                    path,
                    kind: AssetKind::Texture,
                    model: None,
                });
                if let Some(e) = self.scene_mut().entity_mut(&entity_id) {
                    if !e.has_geometry()
                        && let Some(element) = &mut e.ui
                    {
                        element.texture = Some(id.clone());
                    } else {
                        e.material.texture = Some(id.clone());
                    }
                    e.material.color = [1.; 4];
                }
                self.refresh_texture(&id);
                self.studio.shared_edit = Some(id);
            }
            Err(e) => self.log(e),
        }
    }
    fn copy_texture(&mut self, id: &str) {
        if !self.ensure_texture(id) {
            return;
        }
        let Some(image) = self.state.images.get(id).cloned() else {
            return;
        };
        let Some(entity_id) = self.selected.clone() else {
            return;
        };
        let copy = new_id();
        let name = self
            .state
            .project
            .asset(id)
            .map(|a| format!("{} (cópia)", a.name))
            .unwrap_or("Textura independente".into());
        let (name, path) = self.new_texture_file(&copy, &name);
        self.state.project.assets.push(Asset {
            id: copy.clone(),
            name,
            path,
            kind: AssetKind::Texture,
            model: None,
        });
        self.state.images.insert(copy.clone(), image);
        if let Some(e) = self.scene_mut().entity_mut(&entity_id) {
            if !e.has_geometry()
                && let Some(element) = &mut e.ui
            {
                element.texture = Some(copy.clone());
            } else {
                e.material.texture = Some(copy.clone());
            }
        }
        self.refresh_texture(&copy);
        self.studio.shared_edit = Some(copy);
    }
    #[cfg(test)]
    pub(crate) fn qa_paint_color(&mut self, color: [u8; 4]) {
        self.studio.color = color;
    }
    #[cfg(test)]
    pub(crate) fn qa_brush_color(&self) -> [u8; 4] {
        self.studio.color
    }
    /// Paints from the texture panel, where the pointer already moves over the image.
    pub fn paint_at_uv(&mut self, uv: [f32; 2]) {
        self.paint_pixels(uv, None);
    }
    /// Paints from the piece in the 3D view, where the next face may be elsewhere on the image.
    pub(crate) fn paint_on_surface(&mut self, hit: &PickHit) {
        let step = SurfaceStep::onto(hit, self.studio.last_hit);
        self.studio.last_hit = Some((hit.position, hit.uv_extent));
        self.paint_pixels(hit.uv, Some(step));
    }
    fn paint_pixels(&mut self, uv: [f32; 2], surface: Option<SurfaceStep>) {
        if self.studio.tool == PaintTool::Select {
            return;
        }
        let Some(id) = self.texture_id() else { return };
        if !self.ensure_texture(&id) {
            return;
        }
        if self.texture_uses(&id) > 1 && self.studio.shared_edit.as_ref() != Some(&id) {
            return;
        }
        if self.studio.tool == PaintTool::Sample {
            if let Some(image) = self.state.images.get(&id) {
                self.studio.color = image.sample_uv(uv);
            }
            return;
        }
        let Some(image) = self.state.images.get_mut(&id) else {
            return;
        };
        let [x, y] = image.uv_pixel(uv);
        let point = [x as f32 + 0.5, y as f32 + 0.5];
        let changed = match self.studio.tool {
            PaintTool::Brush | PaintTool::Eraser => {
                let color = self.studio.tool.stroke_color(self.studio.color);
                let radius = self.studio.radius;
                let (start, mask) = self.studio.stroke_part_start(&id, image, point, surface);
                image.stroke_part(mask, start, point, radius, color)
            }
            PaintTool::Fill => image.flood_fill(x, y, self.studio.color),
            PaintTool::Sample => {
                self.studio.color = image.pixel(x, y);
                false
            }
            PaintTool::Select => false,
        };
        if changed {
            self.refresh_texture(&id);
        }
    }
    /// Paint tools in the Studio's first row.
    pub(crate) fn paint_tool_choice(&mut self, ui: &mut egui::Ui) {
        let tools = PAINT_TOOLS;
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
    /// Brush colour: a swatch that opens the picker with the palette below it.
    fn paint_color_button(&mut self, ui: &mut egui::Ui) {
        use crate::{icons, theme};
        let [r, g, b, a] = self.studio.color;
        let text = if a == 0 {
            "Transparente".to_owned()
        } else {
            format!("#{r:02X}{g:02X}{b:02X}")
        };
        let font = egui::FontId::monospace(12.);
        let text_width = ui
            .painter()
            .layout_no_wrap(text.clone(), font.clone(), Color32::WHITE)
            .size()
            .x;
        let size = Vec2::new(
            8. + 18. + 8. + text_width + 8. + 12. + 6.,
            theme::CONTROL_HEIGHT + 2.,
        );
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        icons::register_qa(ui, "Cor do pincel", rect);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "Cor do pincel")
        });
        let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
        if response.hovered() || open {
            ui.painter()
                .rect_filled(rect, 5., ui.style().interact(&response).weak_bg_fill);
        }
        let swatch = Rect::from_min_size(
            egui::pos2(rect.left() + 8., rect.center().y - 9.),
            Vec2::splat(18.),
        );
        paint_swatch(ui, swatch, self.studio.color, false);
        ui.painter().text(
            egui::pos2(swatch.right() + 8., rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            font,
            theme::TEXT,
        );
        icons::paint(
            ui,
            Rect::from_center_size(
                egui::pos2(rect.right() - 12., rect.center().y),
                Vec2::splat(11.),
            ),
            icons::Icon::ChevronDown,
            theme::TEXT_MUTED,
        );
        let response = response.on_hover_text(
            "Cor do pincel e do preenchimento; o último valor controla a transparência.",
        );
        egui::Popup::from_toggle_button_response(&response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(220.);
                let mut color = Color32::from_rgba_unmultiplied(r, g, b, a);
                if egui::color_picker::color_picker_color32(
                    ui,
                    &mut color,
                    egui::color_picker::Alpha::OnlyBlend,
                ) {
                    self.studio.color = color.to_srgba_unmultiplied();
                }
                ui.add_space(4.);
                crate::widgets::menu_label(ui, "Paleta");
                self.paint_palette(ui);
            });
    }
    fn paint_palette(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.);
            for (color, name) in [
                ([235, 231, 218, 255], "Creme"),
                ([38, 44, 55, 255], "Ardósia escura"),
                ([184, 64, 53, 255], "Vermelho"),
                ([213, 165, 77, 255], "Ocre"),
                ([91, 168, 152, 255], "Verde-água"),
                ([86, 127, 181, 255], "Azul"),
                ([122, 84, 152, 255], "Roxo"),
                ([0, 0, 0, 0], "Transparente"),
            ] {
                let (rect, response) = ui.allocate_exact_size(Vec2::splat(22.), Sense::click());
                crate::icons::register_qa(ui, name, rect);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name)
                });
                paint_swatch(
                    ui,
                    rect,
                    color,
                    response.hovered() || self.studio.color == color,
                );
                if response
                    .on_hover_text(format!(
                        "{name} · RGBA {}, {}, {}, {}",
                        color[0], color[1], color[2], color[3]
                    ))
                    .clicked()
                {
                    self.studio.color = color;
                }
            }
        });
        ui.add_space(4.);
        ui.add(
            egui::Label::new(
                egui::RichText::new(
                    "Transparente apaga com o Preencher e com o Pincel. A Borracha faz o mesmo sem trocar a cor do pincel.",
                )
                .size(12.)
                .color(crate::theme::PALETTE_NOTE),
            )
            .wrap(),
        );
    }
    fn paint_texture_actions(&mut self, ui: &mut egui::Ui) {
        use crate::icons::{self, Icon};
        ui.set_min_width(240.);
        ui.add_enabled_ui(self.selected.is_some(), |ui| {
            icons::menu_button(
                ui,
                Icon::TextureNew,
                "Criar textura",
                "Cria uma imagem editável e a associa à peça selecionada.",
                true,
                |ui| {
                    if ui.button("Criar 256×256").clicked() {
                        self.create_texture(256);
                        ui.close();
                    }
                    if ui.button("Criar 512×512").clicked() {
                        self.create_texture(512);
                        ui.close();
                    }
                },
            );
        });
        if icons::button(
            ui,
            Icon::Import,
            "Importar PNG",
            "Importa uma cópia do PNG para o projeto, preservando o arquivo original.",
            false,
            true,
        )
        .clicked()
        {
            self.import(AssetKind::Texture);
        }
        let id = self.texture_id();
        if ui
            .add_enabled_ui(id.is_some(), |ui| {
                icons::button(
                    ui,
                    Icon::Export,
                    "Exportar PNG",
                    "Salva os pixels atuais em uma imagem PNG.",
                    false,
                    true,
                )
            })
            .inner
            .on_disabled_hover_text("Aplique ou crie uma textura primeiro.")
            .clicked()
            && let Some(id) = id
            && let Some(image) = self.state.images.get(&id)
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("PNG", &["png"])
                .set_file_name("pintura.png")
                .save_file()
        {
            match image.save(&path) {
                Ok(_) => self.log("PNG exportado com pixels reais."),
                Err(error) => self.log(error),
            }
        }
        if let Some(id) = self.selected.clone()
            && let Some(mut entity) = self.scene().entity(&id).cloned()
        {
            ui.separator();
            let interface = !entity.has_geometry() && entity.ui.is_some();
            self.texture_controls(ui, &mut entity, interface);
            if let Some(original) = self.scene_mut().entity_mut(&id) {
                *original = entity;
            }
        }
    }
    /// Second Pintura row: colour and radius at the left, texture actions at the right.
    fn paint_toolbar(&mut self, ui: &mut egui::Ui) {
        use crate::icons::{self, Icon};
        let (rect, mut right) = crate::widgets::toolbar_right(ui, super::ROW_HEIGHT);
        icons::menu_button(
            &mut right,
            Icon::TextureNew,
            "Textura",
            "Criar, importar, exportar, substituir ou remover o vínculo da textura.",
            true,
            |ui| self.paint_texture_actions(ui),
        );
        let mut left = crate::widgets::toolbar_left(ui, rect, &right);
        self.paint_color_button(&mut left);
        if left.available_width() > 190. {
            left.add_space(6.);
            left.label(
                egui::RichText::new("Raio")
                    .size(12.5)
                    .color(crate::theme::TEXT_MUTED),
            );
            left.spacing_mut().slider_width = 110.;
            left.add(
                egui::Slider::new(&mut self.studio.radius, 0.5..=64.)
                    .logarithmic(true)
                    .max_decimals(1)
                    .suffix(" px"),
            )
            .on_hover_text("Raio do pincel em pixels da textura, independente do zoom da câmera.");
        } else if left.available_width() > 90. {
            left.add(
                egui::DragValue::new(&mut self.studio.radius)
                    .speed(0.25)
                    .range(0.5..=64.)
                    .prefix("Raio ")
                    .suffix(" px"),
            )
            .on_hover_text("Raio do pincel em pixels da textura, independente do zoom da câmera.");
        }
        #[cfg(test)]
        {
            self.studio.header_bottom = ui.cursor().top();
        }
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
        let uses = self.texture_uses(&id);
        if uses > 1 && self.studio.shared_edit.as_ref() != Some(&id) {
            let text = format!(
                "Esta textura está vinculada a {uses} peças ou imagens. A pintura afetará todas essas referências."
            );
            crate::widgets::banner(ui, &text, |ui| {
                if ui.button("Editar textura compartilhada").clicked() {
                    self.studio.shared_edit = Some(id.clone());
                }
                if ui.button("Criar cópia independente").clicked() {
                    self.copy_texture(&id)
                }
            });
        }
        let texture_name = self
            .state
            .project
            .asset(&id)
            .map_or_else(|| "Textura".to_owned(), |a| a.name.clone());
        let width = (ui.available_width() * if compact { 0.35 } else { 0.48 }).max(100.);
        let max_width = if compact {
            width
        } else {
            (ui.available_width() * 0.65).max(100.)
        };
        let mesh = self.model_source().ok();
        let key = self
            .state
            .images
            .buffer_identity(&id)
            .map(|identity| (id.clone(), identity));
        egui::SidePanel::left("paint_pixels")
            .resizable(true)
            .default_width(width)
            .width_range(100.0..=max_width)
            .show_inside(ui, |ui| {
                if let Some(image) = self.state.images.get(&id) {
                    if self.studio.texture_key != key || self.studio.texture.is_none() {
                        let color_image = egui::ColorImage::from_rgba_unmultiplied(
                            [image.width as usize, image.height as usize],
                            &image.pixels,
                        );
                        if let Some(handle) = &mut self.studio.texture {
                            handle.set(color_image, egui::TextureOptions::NEAREST);
                        } else {
                            self.studio.texture = Some(ui.ctx().load_texture(
                                "oxy_paint",
                                color_image,
                                egui::TextureOptions::NEAREST,
                            ));
                        }
                        self.studio.texture_key = key.clone();
                        self.studio.canvas_uploads += 1;
                    }
                    let size_text = format!("{} × {} · RGBA", image.width, image.height);
                    let show_uv = &mut self.studio.show_uv;
                    egui::containers::Sides::new()
                        .height(crate::theme::CONTROL_HEIGHT + 4.)
                        .shrink_left()
                        .truncate()
                        .show(
                            ui,
                            |ui| {
                                ui.label(
                                    egui::RichText::new(&texture_name)
                                        .font(crate::theme::medium(12.5)),
                                );
                                ui.label(
                                    egui::RichText::new(size_text)
                                        .size(12.)
                                        .color(crate::theme::TEXT_MUTED),
                                );
                            },
                            |ui| {
                                crate::widgets::toggle(ui, show_uv, "Ilhas UV");
                                ui.label(
                                    egui::RichText::new("Ilhas UV")
                                        .size(12.)
                                        .color(crate::theme::TEXT_MUTED),
                                );
                            },
                        );
                    let ratio = image.width as f32 / image.height as f32;
                    let h = (ui.available_width() / ratio).min(ui.available_height().max(10.));
                    let size = Vec2::new(h * ratio, h);
                    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
                    for y in 0..((rect.height() / 16.).ceil() as usize) {
                        for x in 0..((rect.width() / 16.).ceil() as usize) {
                            let r = Rect::from_min_size(
                                rect.min + Vec2::new(x as f32 * 16., y as f32 * 16.),
                                Vec2::splat(16.),
                            )
                            .intersect(rect);
                            ui.painter().rect_filled(
                                r,
                                0.,
                                if (x + y) % 2 == 0 {
                                    Color32::from_gray(62)
                                } else {
                                    Color32::from_gray(90)
                                },
                            );
                        }
                    }
                    ui.painter().image(
                        self.studio.texture.as_ref().unwrap().id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                        Color32::WHITE,
                    );
                    if self.studio.show_uv
                        && let Some(mesh) = &mesh
                    {
                        self.draw_uv_islands(ui, rect, mesh);
                    }
                    let ring = if self.studio.tool.strokes() {
                        (self.studio.radius * rect.width() / image.width as f32).max(2.)
                    } else {
                        5.
                    };
                    let on_surface = self.studio.hover_uv.map(|uv| {
                        rect.min + Vec2::new(uv[0] * rect.width(), uv[1] * rect.height())
                    });
                    let painter = ui.painter_at(rect);
                    for p in on_surface.into_iter().chain(response.hover_pos()) {
                        painter.circle_stroke(p, ring, RING_SHADOW);
                        painter.circle_stroke(p, ring, RING);
                    }
                    // Menus may overlap the UV image. Only the image's own hit target can
                    // start a stroke, so a popup click cannot leave a hidden brush origin.
                    let press = response
                        .hovered()
                        .then(|| {
                            ui.input(|i| {
                                i.events.iter().find_map(|event| match event {
                                    egui::Event::PointerButton {
                                        pos,
                                        button: egui::PointerButton::Primary,
                                        pressed: true,
                                        ..
                                    } if rect.contains(*pos) => Some(*pos),
                                    _ => None,
                                })
                            })
                        })
                        .flatten();
                    if press.is_some() {
                        // A press that closes an open menu must not paint under it.
                        self.studio.stroke_blocked = egui::Popup::is_any_open(ui.ctx());
                    }
                    if let Some(p) = press.filter(|_| !self.studio.stroke_blocked) {
                        self.studio.last_pixel = Some([
                            (p.x - rect.left()) / rect.width() * image.width as f32,
                            (p.y - rect.top()) / rect.height() * image.height as f32,
                        ]);
                    }
                    if (response.dragged_by(egui::PointerButton::Primary)
                        || response.clicked()
                        || press.is_some())
                        && !self.studio.stroke_blocked
                        && let Some(p) = response.interact_pointer_pos()
                    {
                        let uv = [
                            (p.x - rect.min.x) / rect.width(),
                            (p.y - rect.min.y) / rect.height(),
                        ];
                        if self.paint_selecting() {
                            if response.clicked() {
                                self.select_paint_face(None, uv, ui.input(|i| i.modifiers.ctrl));
                            }
                        } else {
                            self.paint_at_uv(uv);
                        }
                    }
                } else {
                    ui.colored_label(
                        crate::theme::ERROR,
                        "Não foi possível carregar os pixels desta textura.",
                    );
                }
            });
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
        const POINTS: usize = 48;
        let painter = ui.painter_at(rect);
        let size = self
            .texture_id()
            .and_then(|id| self.state.images.get(&id))
            .map(|image| [image.width as f32, image.height as f32]);
        if self.studio.tool.strokes()
            && let (Some([u, v]), Some([width, height])) = (hit.uv_axes, size)
        {
            let (along_u, along_v) = (
                u * self.studio.radius / width,
                v * self.studio.radius / height,
            );
            let outline: Vec<_> = (0..POINTS)
                .filter_map(|i| {
                    let angle = i as f32 / POINTS as f32 * std::f32::consts::TAU;
                    let point = hit.position + along_u * angle.cos() + along_v * angle.sin();
                    oxy_render::collider_debug::project(&self.camera, rect, point)
                })
                .collect();
            if outline.len() == POINTS {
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
        let Some(id) = self.texture_id() else {
            return (
                crate::theme::TEXT_MUTED,
                "Sem textura".into(),
                "crie uma textura para pintar esta peça",
            );
        };
        if self.texture_uses(&id) > 1 && self.studio.shared_edit.as_ref() != Some(&id) {
            return (
                crate::theme::WARNING,
                "Pintura pausada".into(),
                "escolha uma opção no aviso acima",
            );
        }
        match self.studio.tool {
            PaintTool::Brush => (
                brush,
                format!("Pincel · raio {:.1} px", self.studio.radius),
                "arraste na peça ou na textura · Ctrl+Z desfaz o traço inteiro",
            ),
            PaintTool::Eraser => (
                crate::theme::TEXT_MUTED,
                format!("Borracha · raio {:.1} px", self.studio.radius),
                "Ctrl+Z desfaz o traço",
            ),
            PaintTool::Fill => (
                brush,
                "Preenchimento".into(),
                "clique numa área de pixels conectados",
            ),
            PaintTool::Sample => (
                crate::theme::ACCENT_BRIGHT,
                "Conta-gotas ativo".into(),
                "clique num pixel para copiar a cor",
            ),
            PaintTool::Select => (
                crate::theme::HIGHLIGHT,
                "Seleção de faces".into(),
                "clique numa face na peça ou na ilha · Ctrl alterna",
            ),
        }
    }
    /// A piece without a texture shows how to get one instead of an empty view.
    fn paint_missing_texture(&mut self, ui: &mut egui::Ui, area: Rect) {
        let Some(name) = self
            .selected
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .map(|e| e.name.clone())
        else {
            return;
        };
        crate::widgets::empty_state(
            ui,
            area,
            crate::icons::Icon::Sprite,
            &format!("{name} ainda não tem textura"),
            "Crie uma imagem para pintar pixels nesta peça ou aplique uma textura da Biblioteca.",
            |ui| {
                let width = 180.;
                if ui
                    .add_sized(
                        [width, 28.],
                        egui::Button::new(
                            egui::RichText::new("Criar 256×256").color(Color32::WHITE),
                        )
                        .fill(crate::theme::ACCENT),
                    )
                    .clicked()
                {
                    self.create_texture(256);
                }
                if ui
                    .add_sized([width, 28.], egui::Button::new("Criar 512×512"))
                    .clicked()
                {
                    self.create_texture(512);
                }
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Escolher na Biblioteca")
                                .color(crate::theme::ACCENT_BRIGHT),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    self.show_dock(crate::app::DockTab::Library);
                }
            },
        );
    }
    /// Texture block of the inspector while painting.
    pub(crate) fn paint_texture_card(&mut self, ui: &mut egui::Ui) {
        let id = self.texture_id();
        crate::widgets::open_card(ui, "paint_texture", "Textura", |ui| {
            let Some(id) = id else {
                crate::widgets::hint(ui, "Sem textura. A peça usa só a cor do material.");
                ui.horizontal(|ui| {
                    if ui.button("Criar 256×256").clicked() {
                        self.create_texture(256);
                    }
                    if ui.button("Criar 512×512").clicked() {
                        self.create_texture(512);
                    }
                });
                return;
            };
            let name = self
                .state
                .project
                .asset(&id)
                .map_or_else(|| "Textura ausente".to_owned(), |a| a.name.clone());
            let size = self
                .state
                .images
                .get(&id)
                .map(|image| format!("{} × {} · RGBA", image.width, image.height))
                .unwrap_or_default();
            let uses = self.texture_uses(&id);
            ui.horizontal(|ui| {
                self.texture_thumbnail_sized(ui, &id, 52.);
                ui.vertical(|ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&name).font(crate::theme::medium(13.)),
                        )
                        .truncate(),
                    );
                    ui.label(
                        egui::RichText::new(size)
                            .size(12.)
                            .color(crate::theme::TEXT_MUTED),
                    );
                    let (text, color) = if uses > 1 {
                        (format!("Usada por {uses} peças"), crate::theme::WARNING)
                    } else {
                        (
                            "Usada só por esta peça".to_owned(),
                            crate::theme::TEXT_MUTED,
                        )
                    };
                    ui.label(egui::RichText::new(text).size(12.).color(color));
                });
            });
            ui.horizontal(|ui| {
                let width = ((ui.available_width() - ui.spacing().item_spacing.x) / 2.).max(40.);
                if ui
                    .add_sized([width, 26.], egui::Button::new("Exportar PNG"))
                    .clicked()
                {
                    self.export_texture(&id);
                }
                if ui
                    .add_sized([width, 26.], egui::Button::new("Substituir…"))
                    .on_hover_text("Importe uma cópia de outro PNG e aplique somente a esta peça.")
                    .clicked()
                    && let Some(entity) = self.selected.clone()
                    && let Some(updated) = self.import_selected(AssetKind::Texture)
                    && let Some(e) = self.scene_mut().entity_mut(&entity)
                {
                    if !e.has_geometry()
                        && let Some(element) = &mut e.ui
                    {
                        element.texture = Some(updated);
                    } else {
                        e.material.texture = Some(updated);
                    }
                }
            });
        });
    }
    fn export_texture(&mut self, id: &str) {
        if let Some(image) = self.state.images.get(id)
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("PNG", &["png"])
                .set_file_name("pintura.png")
                .save_file()
        {
            match image.save(&path) {
                Ok(_) => self.log("PNG exportado com pixels reais."),
                Err(error) => self.log(error),
            }
        }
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

/// How round a colour square is.
const SWATCH_RADIUS: f32 = 4.;
/// Side of a square of the checkerboard behind a translucent colour.
const CHECK: f32 = 6.;

/// What of a convex outline lies on the `side` of `limit` along `axis`, in its order.
fn keep_side(outline: &[Pos2], axis: usize, limit: f32, side: f32) -> Vec<Pos2> {
    let mut kept = Vec::with_capacity(outline.len() + 1);
    for (index, &from) in outline.iter().enumerate() {
        let to = outline[(index + 1) % outline.len()];
        let (before, after) = ((from[axis] - limit) * side, (to[axis] - limit) * side);
        if before >= 0. {
            kept.push(from);
        }
        if (before >= 0.) != (after >= 0.) {
            kept.push(from.lerp(to, before / (before - after)));
        }
    }
    kept
}

/// The outlines of the light squares of the checkerboard behind a translucent colour, clockwise,
/// cut by the rounded edge of the swatch: egui limits the rounding of a rectangle to half its
/// side, too little for squares this small. The whole squares sit in the middle.
fn swatch_light_checks(rect: Rect) -> Vec<Vec<Pos2>> {
    const ARC_STEPS: usize = 6;
    use std::f32::consts::{FRAC_PI_2, PI};
    let inner = rect.shrink(SWATCH_RADIUS);
    let edge: Vec<Pos2> = [
        inner.left_top(),
        inner.right_top(),
        inner.right_bottom(),
        inner.left_bottom(),
    ]
    .into_iter()
    .enumerate()
    .flat_map(|(corner, center)| {
        (0..=ARC_STEPS).map(move |step| {
            let quarters = corner as f32 + step as f32 / ARC_STEPS as f32;
            center + Vec2::angled(PI + quarters * FRAC_PI_2) * SWATCH_RADIUS
        })
    })
    .collect();
    let start =
        rect.min + Vec2::new(rect.width().round() % CHECK, rect.height().round() % CHECK) * 0.5;
    let mut outlines = Vec::new();
    for y in -1..=(rect.height() / CHECK) as i32 {
        for x in -1..=(rect.width() / CHECK) as i32 {
            if (x + y).rem_euclid(2) == 0 {
                continue;
            }
            let square = Rect::from_min_size(
                start + Vec2::new(x as f32, y as f32) * CHECK,
                Vec2::splat(CHECK),
            );
            let shown = square.intersect(rect);
            if shown.width() < 0.01 || shown.height() < 0.01 {
                continue;
            }
            let sides = [
                (0, square.left(), 1.),
                (0, square.right(), -1.),
                (1, square.top(), 1.),
                (1, square.bottom(), -1.),
            ];
            outlines.push(
                sides
                    .into_iter()
                    .fold(edge.clone(), |outline, (axis, limit, side)| {
                        keep_side(&outline, axis, limit, side)
                    }),
            );
        }
    }
    outlines
}

/// Colour square; transparency shows over a checkerboard.
fn paint_swatch(ui: &egui::Ui, rect: Rect, color: [u8; 4], highlight: bool) {
    let painter = ui.painter();
    if color[3] < 255 {
        painter.rect_filled(rect, SWATCH_RADIUS, Color32::from_gray(90));
        for outline in swatch_light_checks(rect) {
            painter.add(egui::Shape::convex_polygon(
                outline,
                Color32::from_gray(138),
                egui::Stroke::NONE,
            ));
        }
    }
    painter.rect_filled(
        rect,
        SWATCH_RADIUS,
        Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3]),
    );
    painter.rect_stroke(
        rect,
        SWATCH_RADIUS,
        egui::Stroke::new(
            if highlight { 2. } else { 1. },
            if highlight {
                crate::theme::ACCENT_BRIGHT
            } else {
                Color32::from_gray(86)
            },
        ),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRUSH: [u8; 4] = [198, 82, 63, 255];
    const SIZE: [f32; 2] = [512., 512.];

    fn piece(primitive: Primitive, segments: u32) -> Scene {
        let mut piece = Entity::new("Peça", Some(primitive));
        piece.segments = segments;
        let mut scene = Scene::new("Pintura", SceneKind::ThreeD);
        scene.entities.push(piece);
        scene
    }
    /// What the piece shows at `point` to a ray going along `direction`.
    fn hit(scene: &Scene, point: glam::Vec3, direction: glam::Vec3) -> PickHit {
        let picker = oxy_render::ScenePicker::new(scene);
        picker.ray(point - direction * 5., direction).unwrap()
    }
    /// Whether a stroke from one hit to the next keeps its line on an image of `size`.
    fn keeps_line_on(from: &PickHit, to: &PickHit, size: [f32; 2]) -> bool {
        let pixel = |hit: &PickHit| [hit.uv[0] * size[0], hit.uv[1] * size[1]];
        let step = SurfaceStep::onto(to, Some((from.position, from.uv_extent)));
        stroke_continues(pixel(from), pixel(to), step, size)
    }
    fn keeps_line(from: &PickHit, to: &PickHit) -> bool {
        keeps_line_on(from, to, SIZE)
    }
    /// Two rays from the front, side by side at `(x ± gap, y)`.
    fn across(scene: &Scene, x: f32, y: f32, gap: f32) -> (PickHit, PickHit) {
        let point = |x: f32| glam::Vec3::new(x, y, 0.);
        (
            hit(scene, point(x - gap), glam::Vec3::NEG_Z),
            hit(scene, point(x + gap), glam::Vec3::NEG_Z),
        )
    }

    #[test]
    fn a_stroke_across_the_seam_of_a_round_piece_breaks() {
        for primitive in [Primitive::Sphere, Primitive::Cylinder, Primitive::Tube] {
            let scene = piece(primitive, 24);
            // The seam is at the front: the first column starts there and the last one ends.
            let (before, after) = across(&scene, 0., 0.1, 0.01);
            assert!(before.uv[0] > 0.9 && after.uv[0] < 0.1, "{primitive:?}");
            assert!(!keeps_line(&before, &after), "{primitive:?}");
            assert!(!keeps_line(&after, &before), "{primitive:?}");
            // Beside the seam the same motion goes straight on, across a column too.
            let (before, after) = across(&scene, 0.13, 0.1, 0.03);
            assert!(keeps_line(&before, &after), "{primitive:?}");
        }
    }

    #[test]
    fn a_stroke_between_the_triangles_of_a_cone_keeps_its_line() {
        let scene = piece(Primitive::Cone, 24);
        let border = (15f32).to_radians().sin();
        for (y, radius) in [(0., 0.25), (0.45, 0.025)] {
            let (before, after) = across(&scene, radius * border, y, 0.001);
            assert!(
                (before.uv[0] - after.uv[0]).abs() > 0.005,
                "they are apart on the image"
            );
            assert!(keeps_line(&before, &after), "at height {y}");
        }
        // And across its seam it breaks, like any other.
        let (before, after) = across(&scene, 0., 0., 0.01);
        assert!(!keeps_line(&before, &after));
    }

    #[test]
    fn a_stroke_between_cells_of_the_cube_atlas_breaks_even_a_short_way_apart() {
        let scene = piece(Primitive::Cube, 8);
        // From the back face onto the left one, at the corner they share.
        let toward_the_corner = glam::Vec3::new(1., 0., 1.).normalize();
        let back = hit(&scene, glam::Vec3::new(-0.49, 0., -0.5), toward_the_corner);
        let left = hit(&scene, glam::Vec3::new(-0.5, 0., -0.49), toward_the_corner);
        assert!(!keeps_line(&back, &left));
        // From the left face onto the top, where the cells are less than 30% apart.
        let down_the_edge = glam::Vec3::new(1., -1., 0.).normalize();
        let left = hit(&scene, glam::Vec3::new(-0.5, 0.49, 0.), down_the_edge);
        let top = hit(&scene, glam::Vec3::new(-0.49, 0.5, 0.), down_the_edge);
        assert!((left.uv[0] - top.uv[0]).abs() < 0.3 && (left.uv[1] - top.uv[1]).abs() < 0.3);
        assert!(!keeps_line(&left, &top));
        // A band of faces that share their edges on the image is continuous.
        let toward_the_edge = glam::Vec3::new(-1., 0., -1.).normalize();
        let front = hit(&scene, glam::Vec3::new(0.49, 0., 0.5), toward_the_edge);
        let right = hit(&scene, glam::Vec3::new(0.5, 0., 0.49), toward_the_edge);
        assert!(keeps_line(&front, &right));
    }

    /// A cube with its top extruded by half a unit, as an expanded copy of a `texture` wide
    /// image leaves it: the walls are in cells of 1/32 or 1/64 of the image, side by side.
    fn cube_with_walls_in_an_atlas(texture: u32) -> Scene {
        use oxy_core::geometry::{
            atlas, operations,
            primitives::{self, Parameters},
            selection::{Mode, Selection},
        };
        let cube = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
        let top = cube
            .data()
            .faces
            .iter()
            .find(|f| {
                f.corners
                    .iter()
                    .all(|c| cube.position(c.vertex).unwrap().y > 0.)
            })
            .unwrap()
            .id;
        let selection = Selection {
            mode: Mode::Face,
            ids: vec![top],
            through: false,
        };
        let extruded = operations::extrude(&cube, &selection, glam::Vec3::Y * 0.5, false).unwrap();
        assert_eq!(extruded.new_faces.len(), 4);
        let allocation =
            atlas::allocate(&extruded.mesh, &extruded.new_faces, [texture, texture], 2).unwrap();
        let mut piece = Entity::new("Peça", None);
        piece.mesh = Some(allocation.mesh);
        let mut scene = Scene::new("Pintura", SceneKind::ThreeD);
        scene.entities.push(piece);
        scene
    }

    #[test]
    fn a_stroke_between_a_small_wall_and_the_big_face_beside_it_breaks() {
        let scene = cube_with_walls_in_an_atlas(512);
        let size = [1024., 1024.];
        let inward = glam::Vec3::Z;
        for x in [-0.45, -0.3, -0.22, 0., 0.3, 0.45] {
            let wall = hit(&scene, glam::Vec3::new(x, 0.51, -0.5), inward);
            let face = hit(&scene, glam::Vec3::new(x, 0.49, -0.5), inward);
            assert!(wall.uv_extent[0] < face.uv_extent[0], "at {x}");
            assert!(!keeps_line_on(&wall, &face, size), "at {x}");
            assert!(!keeps_line_on(&face, &wall, size), "at {x}");
        }
        // The first point of a stroke has no other triangle to go by.
        let face = hit(&scene, glam::Vec3::new(0., 0., -0.5), inward);
        assert_eq!(SurfaceStep::onto(&face, None).extent, face.uv_extent);
    }

    #[test]
    fn a_stroke_between_walls_in_cells_of_an_atlas_breaks() {
        for (texture, pixels) in [(256, 512.), (512, 1024.)] {
            let scene = cube_with_walls_in_an_atlas(texture);
            let size = [pixels, pixels];
            // Around the walls, each pair at the edge they share, both ways.
            let y = 0.75;
            for (first, second) in [
                ((0.49, 0.5), (0.5, 0.49)),
                ((0.5, -0.49), (0.49, -0.5)),
                ((-0.49, -0.5), (-0.5, -0.49)),
                ((-0.5, 0.49), (-0.49, 0.5)),
            ] {
                let toward = |(x, z): (f32, f32)| -glam::Vec3::new(x, 0., z).normalize();
                let at = |(x, z): (f32, f32)| glam::Vec3::new(x, y, z);
                let one = hit(&scene, at(first), toward(first));
                let other = hit(&scene, at(second), toward(second));
                assert!(
                    pixels < 1024. || (one.uv[0] - other.uv[0]).abs() <= STROKE_JUMP,
                    "at 1024 every wall is closer than the absolute limit: {first:?}"
                );
                assert!(!keeps_line_on(&one, &other, size), "{first:?} at {pixels}");
                assert!(!keeps_line_on(&other, &one, size), "{first:?} at {pixels}");
            }
            // Inside one wall the line goes on, across the diagonal of its two triangles.
            let forward = glam::Vec3::NEG_Z;
            let low = hit(&scene, glam::Vec3::new(-0.2, 0.55, 0.5), forward);
            let high = hit(&scene, glam::Vec3::new(0.2, 0.95, 0.5), forward);
            assert!(keeps_line_on(&low, &high, size));
            assert!(keeps_line_on(&high, &low, size));
        }
    }

    #[test]
    fn a_tiny_triangle_keeps_the_line_of_a_stroke_rounded_to_pixels() {
        // Less than a pixel wide: the jump is only the rounding of its two ends.
        let step = SurfaceStep {
            motion: glam::Vec2::ZERO,
            extent: [0.5 / SIZE[0], 0.5 / SIZE[1]],
        };
        assert!(stroke_continues([10.5, 10.5], [11.5, 10.5], step, SIZE));
        assert!(!stroke_continues([10.5, 10.5], [13.5, 10.5], step, SIZE));
    }

    #[test]
    fn a_nearer_part_passing_under_the_pointer_breaks_the_line() {
        // Same chart, but the motion from the far side to the near one does not go that way on
        // the image: the texture coordinates jump against it.
        let u = glam::Vec3::X * 4.;
        let v = glam::Vec3::NEG_Y * 4.;
        let step = SurfaceStep {
            motion: image_motion(glam::Vec3::Z * 3., Some([u, v])),
            extent: [1., 1.],
        };
        assert_eq!(step.motion, glam::Vec2::ZERO);
        assert!(!stroke_continues([0., 0.], [256., 0.], step, SIZE));
    }

    #[test]
    fn the_motion_on_a_surface_reads_along_its_texture_axes() {
        let axes = Some([glam::Vec3::X * 2., glam::Vec3::NEG_Y * 4.]);
        let motion = image_motion(glam::Vec3::new(0.5, -1., 0.), axes);
        assert!(motion.abs_diff_eq(glam::Vec2::new(0.25, 0.25), 1e-6));
        // Sheared axes, as on a triangle whose apex sits between its base corners.
        let axes = Some([glam::Vec3::X, glam::Vec3::new(1., 1., 0.)]);
        let motion = image_motion(glam::Vec3::new(0.5, 0.25, 0.), axes);
        assert!(motion.abs_diff_eq(glam::Vec2::new(0.25, 0.25), 1e-6));
        assert_eq!(image_motion(glam::Vec3::X, None), glam::Vec2::ZERO);
    }

    #[test]
    fn the_mask_belongs_to_one_texture_and_ends_with_the_stroke() {
        let mut image = PaintImage::new(8, 8, [255; 4]).unwrap();
        let mut studio = crate::studio::Studio::default();
        let at = [3.5, 3.5];
        let (start, mask) = studio.stroke_part_start("a", &image, at, None);
        assert_eq!(start, at);
        assert!(image.stroke_part(mask, start, at, 1., BRUSH));
        // The same stroke does not paint the same pixels twice.
        let (start, mask) = studio.stroke_part_start("a", &image, at, None);
        assert_eq!(start, at);
        assert!(!image.stroke_part(mask, start, at, 1., [1, 2, 3, 255]));
        // Another texture of the same size starts over, away from the last point.
        let other = [6.5, 6.5];
        let (start, mask) = studio.stroke_part_start("b", &image, other, None);
        assert_eq!(start, other);
        assert!(image.stroke_part(mask, at, at, 1., [1, 2, 3, 255]));
        // And so does the next stroke, say after undoing the one still under the pointer.
        studio.end_stroke();
        let (start, mask) = studio.stroke_part_start("b", &image, at, None);
        assert_eq!(start, at);
        assert!(image.stroke_part(mask, at, at, 1., BRUSH));
    }

    #[test]
    fn a_new_press_ends_the_last_stroke_even_with_no_idle_frame_after_it() {
        let ctx = egui::Context::default();
        let frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut over = false;
            let _ = ctx.run(input, |ctx| over = ctx.input(stroke_is_over));
            over
        };
        let at = Pos2::new(10., 10.);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(frame(vec![egui::Event::PointerMoved(at)]), "idle");
        assert!(frame(vec![button(true)]), "the first press");
        assert!(!frame(Vec::new()), "the stroke goes on");
        assert!(!frame(vec![button(false)]), "a click paints on the release");
        assert!(frame(vec![button(true)]), "the next press, right after");
        assert!(!frame(vec![button(false)]), "and its release");
        assert!(frame(Vec::new()), "idle again");
        assert!(frame(vec![button(true), button(false)]), "all in one frame");
    }

    #[test]
    fn the_transparent_swatch_is_a_checkerboard_of_six_points_inside_its_rounding() {
        // The palette's: three whole squares across, inside a border of two points.
        let rect = Rect::from_min_size(Pos2::new(30.25, 40.5), Vec2::splat(22.));
        let lights = swatch_light_checks(rect);
        assert_eq!(lights.len(), 12, "the light half of five rows of five, cut");
        let inside = |p: Pos2| {
            let beyond = (p - rect.center()).abs() - (rect.size() * 0.5 - Vec2::splat(4.));
            beyond.max(Vec2::ZERO).length() <= 4.001
        };
        assert!(lights.iter().flatten().all(|p| inside(*p)));
        let bounds = |outline: &Vec<Pos2>| Rect::from_points(outline);
        // Dark at the top left of the whole squares, then light and six points wide.
        let in_light = |p: Pos2| lights.iter().any(|o| bounds(o).contains(p));
        assert!(!in_light(rect.min + Vec2::splat(5.)));
        assert!(in_light(rect.min + Vec2::new(11., 5.)));
        let whole = lights
            .iter()
            .map(bounds)
            .find(|b| b.contains(rect.min + Vec2::new(11., 5.)))
            .unwrap();
        assert!((whole.min - (rect.min + Vec2::new(8., 2.))).length() < 1e-3);
        assert!((whole.size() - Vec2::splat(6.)).length() < 1e-3);
        // The smaller swatch of the toolbar is three whole squares across, with no others.
        let small = Rect::from_min_size(Pos2::new(8., 9.), Vec2::splat(18.));
        assert_eq!(swatch_light_checks(small).len(), 4);
    }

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
                "Preencher região",
                "Conta-gotas",
                "Selecionar faces"
            ]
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
