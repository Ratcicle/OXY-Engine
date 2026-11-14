//! The texture a piece is painted on: making one, copying a shared one, and the Textura menu
//! and card that reach it.
use super::resize;
use crate::app::Editor;
use egui::{Color32, Rect};
use oxy_core::{document::*, painting::PaintImage, persistence};

impl Editor {
    /// The texture of the selected piece, or of the selected image of the interface.
    pub(in crate::studio) fn texture_id(&self) -> Option<Id> {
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
    /// How many pieces and images of the interface show the texture `id`, in the scenes and in
    /// the models.
    pub(in crate::studio) fn texture_uses(&self, id: &str) -> usize {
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
    pub(in crate::studio) fn copy_texture(&mut self, id: &str) {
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
    /// The entries of the Textura menu of the second Pintura row.
    pub(in crate::studio) fn paint_texture_actions(&mut self, ui: &mut egui::Ui) {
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
        if ui
            .add_enabled_ui(self.texture_id().is_some(), |ui| {
                icons::button(
                    ui,
                    Icon::Scale,
                    resize::OPEN,
                    "Estica a pintura para outro tamanho, ou muda a área em volta dela.",
                    false,
                    true,
                )
            })
            .inner
            .on_disabled_hover_text("Aplique ou crie uma textura primeiro.")
            .clicked()
        {
            self.open_texture_size();
            ui.close();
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
    /// A piece without a texture shows how to get one instead of an empty view.
    pub(in crate::studio) fn paint_missing_texture(&mut self, ui: &mut egui::Ui, area: Rect) {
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
            if ui
                .add_sized([ui.available_width(), 26.], egui::Button::new(resize::OPEN))
                .on_hover_text("Estica a pintura para outro tamanho, ou muda a área em volta dela.")
                .clicked()
            {
                self.open_texture_size();
            }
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
