//! Mesh editing context. Previews share the normal scene renderer and commit one history delta.
use super::*;
#[cfg(test)]
mod atlas_tests;
mod creation;
mod cutting;
mod direct;
mod help;
#[cfg(test)]
mod measure;
mod numeric;
mod selection;
mod snapping;
mod topology;
mod viewport;
use glam::Mat4;
use oxy_core::geometry::{
    EditableMesh, primitives,
    selection::{Mode, Selection as Components},
};

#[derive(Clone, PartialEq)]
struct SourceKey {
    id: Id,
    primitive: Option<Primitive>,
    segments: u32,
    dimensions: [f32; 3],
    parameters: Option<primitives::Parameters>,
    revision: u64,
}
#[derive(Default)]
pub(super) struct ModelState {
    pub selection: Components,
    source: Option<(SourceKey, EditableMesh)>,
    pub preview: Option<Preview>,
    last_operation: Option<direct::LastOperation>,
    pub creation: Option<Creation>,
    selection_gesture: Option<selection::BoxGesture>,
    projection_cache: selection::ProjectionCache,
    pub help: bool,
    global: bool,
    snap: Option<snapping::Snap>,
    hovered_edge: Option<u32>,
}
pub(super) struct Creation {
    candidate: Entity,
    original: Option<Entity>,
    selection: Selection,
    selected: Option<Id>,
    error: Option<String>,
    allow_mapping: bool,
    last_checked: Option<(Primitive, u32, primitives::Parameters)>,
}
#[derive(Clone, Copy, PartialEq)]
enum Operation {
    Transform(Gizmo),
    Delete,
    Triangulate,
    SwapDiagonal,
    Extrude,
    Inset,
    Create,
    Flip,
    Loop,
    Knife,
    Bevel,
}
#[derive(Clone)]
pub(super) struct Preview {
    entity: Id,
    original: Entity,
    source: EditableMesh,
    selection: Components,
    operation: Operation,
    values: [f32; 3],
    previous: [f32; 3],
    world: Mat4,
    center: Vec3,
    global: bool,
    keep_edges: bool,
    error: Option<String>,
    drag: Option<Drag>,
    per_face: bool,
    texture: Option<(Id, [u32; 2])>,
    expanded_texture: Option<Id>,
    allow_expansion: bool,
    needs_space: bool,
    count: u32,
    cut_edge: Option<u32>,
    path: cutting::Path,
    notes: Vec<String>,
    started: bool,
    numeric_edit: bool,
    amendment: Option<u64>,
    rollback_selection: Option<Components>,
    inner_size: f32,
    direction: direct::Direction,
}
#[derive(Clone)]
struct Drag {
    axis: Option<usize>,
    start: Pos2,
    direction: Vec2,
    base: [f32; 3],
    plane_origin: Vec3,
    plane_normal: Vec3,
    world_axis: Vec3,
    start_world: Vec3,
}

impl Editor {
    pub(crate) fn mesh_components(&self) -> &Components {
        &self.modeling.selection
    }
    pub(crate) fn select_mesh_face(&mut self, face: Option<u32>, toggle: bool) {
        self.modeling.selection.mode = Mode::Face;
        self.modeling.selection.click(face, toggle);
    }
    #[cfg(test)]
    pub(crate) fn qa_icon_rect(&self, label: &str) -> Option<egui::Rect> {
        crate::icons::qa_control_rect(&self.context, label)
    }
    #[cfg(test)]
    pub(crate) fn qa_mesh_info(&self) -> (Mode, usize, bool, usize) {
        (
            self.modeling.selection.mode,
            self.modeling.selection.ids.len(),
            self.modeling.preview.is_some(),
            self.history.undo_len(),
        )
    }
    pub(crate) fn mesh_operation_active(&self) -> bool {
        self.modeling
            .preview
            .as_ref()
            .is_some_and(|p| p.started || !p.path.segments.is_empty())
            || self.modeling.creation.is_some()
            || self.modeling.snap.is_some()
    }
    pub(crate) fn open_model_help(&mut self) {
        self.modeling.help = true;
    }
    pub(super) fn modeling_active(&self) -> bool {
        self.tab == Tab::Studio && self.studio.tab == StudioTab::Model
    }
    pub(super) fn components_active(&self) -> bool {
        self.modeling_active() && self.modeling.selection.mode != Mode::Object
    }
    pub(crate) fn model_source(&mut self) -> Result<EditableMesh, String> {
        if self.selection.ids.len() != 1 {
            return Err("Escolha uma peça para editar seus componentes.".into());
        }
        let id = self.selected.as_ref().ok_or("Selecione uma peça.")?;
        let entity = self.scene().entity(id).ok_or("Peça não encontrada.")?;
        let key = SourceKey {
            id: id.clone(),
            primitive: entity.primitive,
            segments: entity.segments,
            dimensions: entity.dimensions,
            parameters: entity.primitive_parameters,
            revision: entity.mesh.as_ref().map_or(0, EditableMesh::revision),
        };
        if let Some((old, mesh)) = &self.modeling.source
            && old == &key
        {
            return Ok(mesh.clone());
        }
        let mesh = if let Some(mesh) = &entity.mesh {
            mesh.clone()
        } else {
            let mut candidate = entity.clone();
            primitives::convert(&mut candidate)?;
            candidate.mesh.unwrap()
        };
        if self
            .modeling
            .source
            .as_ref()
            .is_some_and(|(old, _)| old.id != key.id)
        {
            self.modeling.selection.ids.clear();
        }
        self.modeling.selection.sanitize(&mesh);
        self.modeling.source = Some((key, mesh.clone()));
        Ok(mesh)
    }
    fn model_mode(&mut self, mode: Mode) {
        self.cancel_box_selection();
        if self.mesh_operation_active() {
            self.warn("Termine o gesto ou pressione Esc antes de trocar de modo.");
            return;
        }
        self.cancel_mesh_operation();
        if self.modeling.selection.mode != mode {
            self.modeling.selection.ids.clear();
            self.modeling.selection.mode = mode;
        }
        self.set_spatial_tool(Tool::Object);
    }
    /// First Studio row in Modelagem: selection mode and coordinate space. Names give way
    /// to icons before anything moves into a menu.
    pub(super) fn model_toolbar(&mut self, ui: &mut egui::Ui) {
        use crate::icons::{Icon, menu_button};
        use crate::widgets::{segmented, segmented_icons, segmented_icons_width, segmented_width};
        let modes = [
            (
                Mode::Object,
                Icon::Object,
                "Objeto",
                "Objeto (1): mova, gire e escale a peça inteira.",
            ),
            (
                Mode::Face,
                Icon::Face,
                "Face",
                "Face (2): selecione faces da malha.",
            ),
            (
                Mode::Edge,
                Icon::Edge,
                "Aresta",
                "Aresta (3): selecione arestas da malha.",
            ),
            (
                Mode::Vertex,
                Icon::Vertex,
                "Vértice",
                "Vértice (4): selecione pontos da malha.",
            ),
        ];
        let labels = modes.map(|(_, _, label, _)| label);
        let spaces = [(false, "Local"), (true, "Global")];
        let space_width = segmented_width(ui, &["Local", "Global"]) + ui.spacing().item_spacing.x;
        let available = ui.available_width() - space_width;
        let names = available >= segmented_icons_width(ui, &labels, true);
        let inline = names || available >= segmented_icons_width(ui, &labels, false);
        ui.add_enabled_ui(!self.mesh_operation_active(), |ui| {
            if inline {
                let mut mode = self.modeling.selection.mode;
                if segmented_icons(ui, &mut mode, &modes, names) {
                    self.model_mode(mode);
                }
                segmented(ui, &mut self.modeling.global, &spaces);
            } else {
                let (_, icon, label, _) = modes
                    .into_iter()
                    .find(|(mode, ..)| *mode == self.modeling.selection.mode)
                    .unwrap();
                menu_button(
                    ui,
                    icon,
                    label,
                    "Modo de seleção (1/2/3/4) e espaço de transformação.",
                    false,
                    |ui| {
                        for (mode, _, label, _) in modes {
                            if ui
                                .selectable_label(self.modeling.selection.mode == mode, label)
                                .clicked()
                            {
                                self.model_mode(mode);
                                ui.close();
                            }
                        }
                        crate::widgets::menu_label(ui, "Espaço da transformação");
                        ui.selectable_value(&mut self.modeling.global, false, "Local");
                        ui.selectable_value(&mut self.modeling.global, true, "Global");
                    },
                );
            }
        });
    }
    pub(crate) fn model_context_controls(&mut self, ui: &mut egui::Ui) {
        self.model_toolbar(ui);
    }
    pub(super) fn model_tools_controls(&mut self, ui: &mut egui::Ui) {
        self.topology_toolbar(ui);
    }
    pub(super) fn model_secondary_menu(&mut self, ui: &mut egui::Ui) {
        use crate::widgets::{menu_item, menu_label};
        ui.set_min_width(250.);
        if self.selected.as_deref().and_then(|id|self.scene().entity(id)).is_some_and(|e|e.primitive.is_some())
            && ui.button("Converter em malha editável").on_hover_text("A primeira edição também converte a forma automaticamente, junto de seu comando de desfazer.").clicked() {
            self.convert_selected_mesh();ui.close();
        }
        if self.components_active() {
            menu_label(ui, "Seleção");
            if menu_item(ui, "Inverter seleção", "Shift+I").clicked()
                && let Ok(mesh) = self.model_source()
            {
                self.modeling.selection.invert(&mesh);
                ui.close();
            }
            if menu_item(ui, "Excluir componentes", "Delete").clicked() {
                self.begin_mesh_operation(Operation::Delete);
                ui.close();
            }
            if ui.button("Triangular faces").clicked() {
                self.begin_mesh_operation(Operation::Triangulate);
                ui.close();
            }
            let enabled = !self.mesh_operation_active()
                && self
                    .model_source()
                    .is_ok_and(|mesh| self.selected_folds(&mesh) > 0);
            if ui
                .add_enabled_ui(enabled, |ui| menu_item(ui, "Trocar diagonal", "Shift+D"))
                .inner
                .on_disabled_hover_text(
                    "Selecione uma face dobrada no modo Face; termine ou cancele o gesto atual.",
                )
                .clicked()
            {
                self.begin_mesh_operation(Operation::SwapDiagonal);
                ui.close();
            }
        } else if menu_item(ui, "Encaixar vértices", "Shift+V").clicked() {
            self.begin_snap();
            ui.close();
        }
        menu_label(ui, "Todas as operações");
        self.topology_menu(ui);
        ui.separator();
        if menu_item(ui, "Ajuda da modelagem", "F1").clicked() {
            self.modeling.help = true;
            ui.close();
        }
    }
    /// How many faces of the current selection are folded; none outside Face mode.
    fn selected_folds(&self, mesh: &EditableMesh) -> usize {
        let folded = &mesh.prepared().folded;
        if self.modeling.selection.mode != Mode::Face || folded.is_empty() {
            return 0;
        }
        let ids = &self.modeling.selection.ids;
        ids.iter().filter(|id| folded.contains(id)).count()
    }
    /// Counts of the edited mesh and of the current selection, shown in the inspector.
    pub(super) fn mesh_info_card(&mut self, ui: &mut egui::Ui) {
        let Ok(mesh) = self.model_source() else {
            return;
        };
        let parametric = self
            .selected
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .is_some_and(|e| e.primitive.is_some());
        let selected = match self.modeling.selection.mode {
            Mode::Object => "Peça inteira".to_owned(),
            mode => {
                let n = self.modeling.selection.ids.len();
                let (one, many) = match mode {
                    Mode::Face => ("face", "faces"),
                    Mode::Edge => ("aresta", "arestas"),
                    _ => ("vértice", "vértices"),
                };
                format!("{n} {}", if n == 1 { one } else { many })
            }
        };
        let data = mesh.data();
        let components = format!(
            "{} vértices · {} arestas · {} faces",
            data.vertices.len(),
            data.edges.len(),
            data.faces.len()
        );
        let triangles = mesh.prepared().triangles.len().to_string();
        let folds = match mesh.prepared().folded.len() {
            1 => "1 face da malha".to_owned(),
            n => format!("{n} faces da malha"),
        };
        let any_fold = !mesh.prepared().folded.is_empty();
        let can_swap = self.selected_folds(&mesh) > 0;
        let idle = !self.mesh_operation_active();
        let mut swap = false;
        crate::widgets::open_card(ui, "mesh_info", "Malha", |ui| {
            let muted = |text: &str| egui::RichText::new(text).size(12.5);
            crate::widgets::property_row(ui, "Tipo", "", |ui| {
                ui.label(muted(if parametric {
                    "Forma paramétrica"
                } else {
                    "Malha editável"
                }))
                .on_hover_text(if parametric {
                    "A primeira edição converte a forma em malha editável."
                } else {
                    "Vértices, arestas e faces podem ser editados diretamente."
                });
            });
            crate::widgets::property_row(ui, "Componentes", "", |ui| {
                ui.add(egui::Label::new(muted(&components)).truncate());
            });
            crate::widgets::property_row(ui, "Triângulos", "", |ui| {
                ui.label(muted(&triangles));
            });
            crate::widgets::property_row(ui, "Selecionado", "", |ui| {
                ui.label(muted(&selected).color(crate::theme::HIGHLIGHT));
            });
            if any_fold {
                crate::widgets::property_row(ui, "Dobra", "", |ui| {
                    ui.label(muted(&folds));
                });
            }
            if can_swap {
                let shortcut = egui::RichText::new("Shift+D")
                    .monospace()
                    .size(11.)
                    .color(crate::theme::VIEW_SHORTCUT);
                let button = egui::Button::new("Trocar diagonal")
                    .shortcut_text(shortcut)
                    .fill(crate::theme::BG_HEADER)
                    .min_size(egui::vec2(ui.available_width(), 28.));
                swap = ui
                    .add_enabled(idle, button)
                    .on_hover_text("Dobra as faces selecionadas na outra diagonal.")
                    .on_disabled_hover_text("Termine ou cancele o gesto atual.")
                    .clicked();
                crate::widgets::hint(ui, "Borda interna e arredondar pedem faces planas.");
            }
        });
        if swap {
            self.begin_mesh_operation(Operation::SwapDiagonal);
        }
    }
    /// Short description of the Modelagem state for the viewport status line.
    pub(super) fn model_status(&self) -> (egui::Color32, String, std::borrow::Cow<'static, str>) {
        use crate::theme;
        if let Some(p) = &self.modeling.preview {
            let hint = match p.operation {
                Operation::Knife => {
                    "clique nas bordas · duplo clique ou Enter conclui · Esc cancela"
                }
                Operation::Loop => {
                    "clique na aresta apontada · arraste para deslizar · Esc cancela"
                }
                _ => "arraste a alça ou digite um valor · Enter aplica · Esc cancela",
            };
            return (
                theme::ACCENT_BRIGHT,
                format!("{} em prévia", p.title()),
                hint.into(),
            );
        }
        let name = self
            .selected
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .map(|e| e.name.clone());
        match self.modeling.selection.mode {
            Mode::Object => match name {
                Some(name) => (
                    theme::ACCENT_BRIGHT,
                    format!("{name} selecionado"),
                    if self.scene().kind == SceneKind::ThreeD {
                        self.view_state_hint().into()
                    } else {
                        "W mover · E girar · R escalar · duplo clique enquadra".into()
                    },
                ),
                None => (
                    theme::TEXT_MUTED,
                    "Nenhuma peça selecionada".into(),
                    "clique numa peça para editar".into(),
                ),
            },
            mode => {
                let n = self.modeling.selection.ids.len();
                let folds = self
                    .selected
                    .as_deref()
                    .and_then(|id| self.scene().entity(id))
                    .and_then(|e| e.mesh.as_ref())
                    .map_or(0, |mesh| self.selected_folds(mesh));
                let (one, many, female, hint) = match mode {
                    Mode::Face => (
                        "face",
                        "faces",
                        true,
                        "Shift+E extrudir · Shift+U borda interna",
                    ),
                    Mode::Edge => (
                        "aresta",
                        "arestas",
                        true,
                        "Shift+R corte em loop · Shift+B arredondar",
                    ),
                    _ => (
                        "vértice",
                        "vértices",
                        false,
                        "Shift+B arredondar · Shift+F criar face",
                    ),
                };
                if n == 0 {
                    let none = if female { "Nenhuma" } else { "Nenhum" };
                    let chosen = if female { "selecionada" } else { "selecionado" };
                    (
                        theme::TEXT_MUTED,
                        format!("{none} {one} {chosen}"),
                        "clique ou arraste um retângulo para selecionar".into(),
                    )
                } else {
                    let word = match (folds == n, n == 1) {
                        (true, true) => "face dobrada",
                        (true, false) => "faces dobradas",
                        (false, true) => one,
                        (false, false) => many,
                    };
                    let hint = if folds > 0 {
                        "Shift+D troca a diagonal · Shift+E extrudir"
                    } else {
                        hint
                    };
                    let chosen = match (female, n == 1) {
                        (true, true) => "selecionada",
                        (true, false) => "selecionadas",
                        (false, true) => "selecionado",
                        (false, false) => "selecionados",
                    };
                    (
                        theme::HIGHLIGHT,
                        format!("{n} {word} {chosen}"),
                        hint.into(),
                    )
                }
            }
        }
    }
    fn convert_selected_mesh(&mut self) {
        if self.mesh_operation_active() {
            return;
        }
        if !self.studio.animation.drafts.is_empty() || self.studio.playing {
            self.warn("Pause e grave ou descarte a pose provisória antes de editar a geometria na pose-base.");
            return;
        }
        let Some(id) = self.selected.clone() else {
            return;
        };
        let Some(mut e) = self.scene().entity(&id).cloned() else {
            return;
        };
        match primitives::convert(&mut e) {
            Ok(()) => {
                self.finish_history(true);
                self.history.begin(
                    "Converter forma em malha",
                    &self.state.project,
                    &self.state.images,
                );
                *self.scene_mut().entity_mut(&id).unwrap() = e;
                self.finish_history(true);
            }
            Err(e) => self.warn(e),
        }
    }
    fn begin_mesh_operation(&mut self, operation: Operation) {
        if self.modeling.preview.is_some() {
            if self.mesh_operation_active() {
                return;
            }
            self.cancel_mesh_operation();
        }
        if !self.operation_available(operation) {
            self.warn("A ferramenta não está disponível neste modo. Arredondar usa Aresta/Vértice; orientação e diagonal usam Face; corte em loop usa Face/Aresta.");
            return;
        }
        if !self.studio.animation.drafts.is_empty() || self.studio.playing {
            self.warn("Pause e grave ou descarte a pose provisória antes de editar a geometria na pose-base.");
            return;
        }
        if self.modeling.selection.ids.is_empty()
            && !matches!(operation, Operation::Knife | Operation::Loop)
        {
            self.warn("Selecione componentes da malha.");
            return;
        }
        let source = match self.model_source() {
            Ok(v) => v,
            Err(e) => {
                self.warn(e);
                return;
            }
        };
        let id = self.selected.clone().unwrap();
        let cut_edge = self.modeling.hovered_edge.or_else(|| {
            (self.modeling.selection.mode == Mode::Edge)
                .then(|| self.modeling.selection.ids.first().copied())
                .flatten()
        });
        let world = match self.scene().world_matrix(&id) {
            Ok(m) if m.is_finite() && m.determinant().abs() > 1e-8 => m,
            _ => {
                self.warn("A transformação da peça não pode ser invertida.");
                return;
            }
        };
        let vertices = self.modeling.selection.vertices(&source);
        let center = vertices
            .iter()
            .filter_map(|id| source.position(*id))
            .sum::<Vec3>()
            / vertices.len().max(1) as f32;
        let texture = self
            .scene()
            .entity(&id)
            .and_then(|e| e.material.texture.clone());
        let texture = if let Some(texture) = texture {
            if !self.ensure_texture(&texture) {
                return;
            }
            let image = self.state.images.get(&texture).unwrap();
            Some((texture, [image.width, image.height]))
        } else {
            None
        };
        self.finish_history(true);
        let original = self.scene().entity(&id).unwrap().clone();
        let values = if operation == Operation::Transform(Gizmo::Scale) {
            [1.; 3]
        } else {
            [0.; 3]
        };
        self.modeling.preview = Some(Preview {
            entity: id,
            original,
            source,
            selection: self.modeling.selection.clone(),
            operation,
            values,
            previous: [f32::NAN; 3],
            world,
            center,
            global: self.modeling.global,
            keep_edges: true,
            error: None,
            drag: None,
            per_face: false,
            texture,
            expanded_texture: None,
            allow_expansion: false,
            needs_space: false,
            count: 1,
            cut_edge,
            path: cutting::Path::default(),
            notes: Vec::new(),
            started: false,
            numeric_edit: false,
            amendment: None,
            rollback_selection: None,
            inner_size: if operation == Operation::Inset {
                75.
            } else {
                100.
            },
            direction: direct::Direction::Normal,
        });
        if operation == Operation::Knife {
            self.modeling.selection.mode = Mode::Edge;
        }
        if matches!(
            operation,
            Operation::Delete
                | Operation::Triangulate
                | Operation::SwapDiagonal
                | Operation::Create
                | Operation::Flip
        ) {
            self.update_mesh_preview();
            self.confirm_mesh_operation();
        }
    }
    fn update_mesh_preview(&mut self) {
        if !self.start_mesh_gesture() {
            return;
        }
        if self.restore_neutral_mesh() {
            return;
        }
        let Some(preview) = self.modeling.preview.as_mut() else {
            return;
        };
        if preview.values == preview.previous {
            return;
        }
        preview.previous = preview.values;
        if matches!(
            preview.operation,
            Operation::Extrude
                | Operation::Inset
                | Operation::Create
                | Operation::Flip
                | Operation::Loop
                | Operation::Knife
                | Operation::Bevel
        ) {
            self.update_topology_preview();
            return;
        }
        let center = if preview.global {
            preview.world.transform_point3(preview.center)
        } else {
            preview.center
        };
        let result = match preview.operation {
            Operation::Transform(tool) => {
                let delta = match tool {
                    Gizmo::Move => Mat4::from_translation(Vec3::from(preview.values)),
                    Gizmo::Rotate => {
                        Mat4::from_translation(center)
                            * Mat4::from_quat(glam::Quat::from_euler(
                                glam::EulerRot::XYZ,
                                preview.values[0].to_radians(),
                                preview.values[1].to_radians(),
                                preview.values[2].to_radians(),
                            ))
                            * Mat4::from_translation(-center)
                    }
                    Gizmo::Scale => {
                        Mat4::from_translation(center)
                            * Mat4::from_scale(Vec3::from(preview.values))
                            * Mat4::from_translation(-center)
                    }
                };
                let delta = if preview.global {
                    preview.world.inverse() * delta * preview.world
                } else {
                    delta
                };
                oxy_core::geometry::edit::transform(&preview.source, &preview.selection, delta)
            }
            Operation::Delete => oxy_core::geometry::edit::delete(
                &preview.source,
                &preview.selection,
                preview.keep_edges,
            ),
            Operation::Triangulate => {
                oxy_core::geometry::edit::triangulate(&preview.source, &preview.selection)
            }
            Operation::SwapDiagonal => {
                oxy_core::geometry::edit::swap_diagonal(&preview.source, &preview.selection)
            }
            _ => unreachable!(),
        };
        match result {
            Ok(mesh) => {
                preview.error = None;
                let id = preview.entity.clone();
                if mesh.shares_storage(&preview.source) {
                    let original = preview.original.clone();
                    *self.scene_mut().entity_mut(&id).unwrap() = original;
                } else {
                    let entity = self.scene_mut().entity_mut(&id).unwrap();
                    entity.mesh = Some(mesh);
                    entity.primitive = None;
                    entity.primitive_parameters = None;
                    entity.dimensions = [1.; 3];
                }
            }
            Err(error) => {
                preview.error = Some(error);
            }
        }
    }
    pub(super) fn cancel_mesh_operation(&mut self) -> bool {
        if self.mesh_operation_active() {
            self.context.memory_mut(|memory| {
                if let Some(id) = memory.focused() {
                    memory.surrender_focus(id);
                }
            });
        }
        if let Some(snap) = self.modeling.snap.take() {
            self.history
                .cancel(&mut self.state.project, &mut self.state.images);
            self.selection = snap.selection;
            self.selected = snap.selected;
            return true;
        }
        if let Some(creation) = self.modeling.creation.take() {
            self.history
                .cancel(&mut self.state.project, &mut self.state.images);
            self.selection = creation.selection;
            self.selected = creation.selected;
            self.modeling.source = None;
            return true;
        }
        if let Some(preview) = self.modeling.preview.take() {
            if let Some(id) = &preview.expanded_texture {
                self.renderer.clear_texture_override(id);
                self.play.game_ui.clear_texture_override(id);
            }
            if preview.started {
                self.history
                    .cancel(&mut self.state.project, &mut self.state.images);
                if let Some(id) = self
                    .scene()
                    .entity(&preview.entity)
                    .and_then(|e| e.material.texture.clone())
                {
                    self.refresh_texture(&id);
                }
            }
            self.modeling.selection = preview.rollback_selection.unwrap_or(preview.selection);
            self.modeling.source = None;
            return true;
        }
        false
    }
    pub(super) fn mesh_shortcuts(&mut self, ctx: &egui::Context) -> bool {
        if !self.modeling_active() {
            return false;
        }
        if self.modeling.preview.is_some() {
            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.confirm_mesh_operation();
                return true;
            }
            if self.mesh_operation_active() {
                return true;
            }
        }
        if self.modeling.snap.is_some() {
            return true;
        }
        if ctx.input(|i| i.modifiers == egui::Modifiers::SHIFT && i.key_pressed(egui::Key::K)) {
            self.begin_mesh_operation(Operation::Knife);
            return true;
        }
        if ctx.input(|i| i.modifiers == egui::Modifiers::SHIFT && i.key_pressed(egui::Key::V)) {
            self.begin_snap();
            return true;
        }
        if ctx.input(|i| i.modifiers.is_none()) {
            for (key, mode) in [
                (egui::Key::Num1, Mode::Object),
                (egui::Key::Num2, Mode::Face),
                (egui::Key::Num3, Mode::Edge),
                (egui::Key::Num4, Mode::Vertex),
            ] {
                // A repeat is no new choice: Alt let go first, Alt+3 goes on repeating as a bare 3.
                if ctx.input(|i| crate::widgets::pressed_once(i, key)) {
                    self.model_mode(mode);
                    return true;
                }
            }
        }
        if self.components_active() {
            for (key, operation) in [
                (egui::Key::E, Operation::Extrude),
                (egui::Key::U, Operation::Inset),
                (egui::Key::F, Operation::Create),
                (egui::Key::N, Operation::Flip),
                (egui::Key::R, Operation::Loop),
                (egui::Key::B, Operation::Bevel),
                (egui::Key::D, Operation::SwapDiagonal),
            ] {
                // Some apply at once: a held key would repeat them, and step by step in the undo.
                if ctx.input(|i| {
                    i.modifiers == egui::Modifiers::SHIFT && crate::widgets::pressed_once(i, key)
                }) {
                    self.begin_mesh_operation(operation);
                    return true;
                }
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::I)) {
                if let Ok(mesh) = self.model_source() {
                    self.modeling.selection.invert(&mesh);
                }
                return true;
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::X)) {
                self.modeling.selection.through = !self.modeling.selection.through;
                return true;
            }
            // With the last click in the Library, Ctrl+A and Delete act on its items.
            if !self.library_focused() {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::A)) {
                    if let Ok(mesh) = self.model_source() {
                        self.modeling.selection.ids = self.modeling.selection.available(&mesh);
                    }
                    return true;
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
                    self.begin_mesh_operation(Operation::Delete);
                    return true;
                }
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
            self.modeling.help = true;
            return true;
        }
        false
    }
}
