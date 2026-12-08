//! Mesh editing context. Previews share the normal scene renderer and commit one history delta.
use super::*;
#[cfg(test)]
mod atlas_tests;
mod creation;
mod curve;
#[cfg(test)]
pub(crate) use curve::QaCurve;
pub(super) use curve::{TIP as CURVE_TIP, operation_blocks_navigation};
mod cutting;
mod direct;
mod help;
#[cfg(test)]
mod measure;
mod numeric;
pub(super) mod pieces;
mod proportional;
mod rounding;
mod selection;
mod snapping;
mod topology;
mod viewport;
use glam::Mat4;
use oxy_core::geometry::{
    EditableMesh, merge, mirror, primitives,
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
    /// Why Enter did not apply the card in preview, as the notice told it.
    refusal_told: Option<String>,
    pub creation: Option<Creation>,
    selection_gesture: Option<selection::BoxGesture>,
    /// Where the last click in the scene pressed and what it hit: a double click is the same
    /// place twice. Egui alone only times two clicks, wherever each one lands.
    last_click: Option<(Pos2, Option<u32>)>,
    projection_cache: selection::ProjectionCache,
    pub help: bool,
    global: bool,
    snap: Option<snapping::Snap>,
    hovered_edge: Option<u32>,
    note: Option<Note>,
    /// Edição proporcional: the switch of this session and the weights it shows.
    proportional: proportional::Session,
    /// Desenhar curva while it is open, and the last curve applied or cancelled, which
    /// "Reabrir a última curva" brings back. Neither enters the project.
    curve: Option<curve::Session>,
    curve_memory: Option<curve::Memory>,
    /// The last "Destino" chosen on the card: Solta, or Dentro (false). Kept for this session.
    curve_loose: bool,
}

/// Commits the pending step of the undo, unless a mesh operation still owns it: what the end of
/// every idle frame does. Answers the commit's result when there was one to make.
pub(super) fn close_pending_step(
    modeling: &ModelState,
    history: &mut CommandHistory,
    project: &Project,
    images: &mut TextureCache,
) -> Option<Result<bool, String>> {
    if modeling.operation_active() || !history.is_pending() {
        return None;
    }
    Some(history.commit(project, images))
}
/// What the last weld did, or where a key that does nothing here works, told in the status
/// line while the person sees what it was said of: the same piece, mesh and selection.
struct Note {
    text: String,
    /// The piece selected, if any, and the revision of its mesh, if it has one yet.
    entity: Option<Id>,
    revision: Option<u64>,
    selection: Components,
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
    Merge(merge::Target),
    MergeDistance,
    Dissolve,
    DuplicateFaces,
    Mirror,
    Solidify,
}
/// How the Malha menu grows the selection.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grow {
    Linked,
    Loop,
    Ring,
}
/// What the keys that came with the selection and weld operations ask for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ComponentKey {
    SelectLinked,
    MergeCenter,
    Dissolve,
    DuplicateFaces,
    /// Ctrl+D in Edge or Vertex mode: nothing is duplicated, and the status line says where
    /// the key works.
    DuplicateElsewhere,
}
/// What the status line says after Ctrl+D in Edge or Vertex mode.
const DUPLICATE_HINT: &str = "Ctrl+D não duplica arestas nem vértices · no modo Face (2) duplica \
    as faces · no modo Objeto (1), a peça";
const SWAP_REFUSAL: &str =
    "Selecione uma face dobrada no modo Face; termine ou cancele o gesto atual.";

/// Why `operation` cannot apply to this mode and selection, in the person's words; nothing when
/// it can. Whether a face is folded, and what the mesh itself refuses, is not seen from here.
fn refusal(operation: Operation, selection: &Components) -> Option<&'static str> {
    let (mode, count) = (selection.mode, selection.ids.len());
    let components = mode != Mode::Object;
    match operation {
        Operation::Merge(_) => {
            let enough = if mode == Mode::Vertex { 2 } else { 1 };
            (!components || count < enough)
                .then_some("Selecione pelo menos dois vértices, ou uma aresta ou face, para mesclar.")
        }
        Operation::MergeDistance if !components => {
            Some("Mesclar por distância usa o modo Face, Aresta ou Vértice.")
        }
        Operation::MergeDistance => (mode == Mode::Vertex && count == 1).then_some(
            "Selecione pelo menos dois vértices, ou nenhum para valer a peça inteira.",
        ),
        Operation::Dissolve if !components || count == 0 => {
            Some("Selecione arestas, vértices ou faces vizinhas para dissolver.")
        }
        Operation::Dissolve => (mode == Mode::Face && count < 2).then_some(
            "Selecione pelo menos duas faces vizinhas: dissolver une as faces que dividem uma aresta.",
        ),
        Operation::DuplicateFaces => (mode != Mode::Face || count == 0)
            .then_some("Selecione as faces a duplicar, no modo Face."),
        Operation::Solidify => match mode {
            Mode::Object => None,
            Mode::Face if count > 0 => None,
            Mode::Face => Some(
                "Selecione as faces que vão ganhar espessura, ou use o modo Objeto para a peça inteira.",
            ),
            _ => Some("Dar espessura usa faces selecionadas, ou o modo Objeto para a peça inteira."),
        },
        Operation::Delete => {
            (!components || count == 0).then_some("Selecione os componentes a excluir.")
        }
        Operation::Triangulate => (mode != Mode::Face || count == 0)
            .then_some("Selecione as faces a triangular, no modo Face."),
        Operation::SwapDiagonal => (mode != Mode::Face || count == 0).then_some(SWAP_REFUSAL),
        _ => None,
    }
}

/// Why the Malha menu and Ctrl+L cannot grow this selection; nothing when they can.
fn grow_refusal(grow: Grow, selection: &Components) -> Option<&'static str> {
    let one_edge = selection.mode == Mode::Edge && selection.ids.len() == 1;
    match grow {
        Grow::Linked => selection.ids.is_empty().then_some(
            "Selecione um componente: a seleção cresce até tudo o que está ligado a ele. Na cena, o duplo clique faz o mesmo.",
        ),
        Grow::Loop | Grow::Ring if one_edge => None,
        Grow::Loop if selection.mode == Mode::Edge => {
            Some("Selecione uma só aresta: o loop sai dela. Na cena, use Alt+clique.")
        }
        Grow::Loop => Some(
            "Pelo menu, o loop sai de uma aresta selecionada no modo Aresta. Neste modo, use Alt+clique na cena.",
        ),
        Grow::Ring if selection.mode == Mode::Edge => {
            Some("Selecione uma só aresta: o anel sai dela. Na cena, use Ctrl+Alt+clique.")
        }
        Grow::Ring => Some(
            "Pelo menu, o anel sai de uma aresta selecionada no modo Aresta. Na cena, use Ctrl+Alt+clique.",
        ),
    }
}

/// What a weld did or would do, for the card and the status line: of `total` vertices in its
/// reach, `removed` are gone. `done` tells it as something that happened.
fn merge_summary(total: usize, removed: usize, done: bool) -> String {
    let left = total.saturating_sub(removed);
    match (removed, done) {
        (0, _) => "Nenhum vértice mais perto de outro que a distância".to_owned(),
        (_, false) => format!("{total} vértices viram {left}"),
        (_, true) => format!("{total} vértices mesclados em {left}"),
    }
}

/// Title and next step of the status line for `n` components of `mode` selected, `folds` of
/// them folded faces.
fn selection_status(mode: Mode, n: usize, folds: usize) -> (String, &'static str) {
    let (one, many, female, hint) = match mode {
        Mode::Face => (
            "face",
            "faces",
            true,
            "Alt+clique seleciona o loop de faces · duplo clique, o conectado",
        ),
        Mode::Edge => (
            "aresta",
            "arestas",
            true,
            "Alt+clique seleciona o loop · duplo clique, o conectado",
        ),
        _ => (
            "vértice",
            "vértices",
            false,
            "Alt+clique seleciona os vértices do loop · duplo clique, o conectado",
        ),
    };
    if n == 0 {
        let none = if female { "Nenhuma" } else { "Nenhum" };
        let chosen = if female { "selecionada" } else { "selecionado" };
        return (
            format!("{none} {one} {chosen}"),
            "clique ou arraste um retângulo para selecionar",
        );
    }
    let word = match (folds == n, n == 1) {
        (true, true) => "face dobrada",
        (true, false) => "faces dobradas",
        (false, true) => one,
        (false, false) => many,
    };
    let chosen = match (female, n == 1) {
        (true, true) => "selecionada",
        (true, false) => "selecionadas",
        (false, true) => "selecionado",
        (false, false) => "selecionados",
    };
    let hint = if folds > 0 {
        "Shift+D troca a diagonal · Shift+E extrudir"
    } else {
        hint
    };
    (format!("{n} {word} {chosen}"), hint)
}

/// A hint of the status line with the edição proporcional's segment, when the switch is on,
/// appended: the hint keeps saying what it says without the switch.
fn with_segment(
    hint: std::borrow::Cow<'static, str>,
    segment: Option<String>,
) -> std::borrow::Cow<'static, str> {
    match segment {
        Some(segment) => format!("{hint} · {segment}").into(),
        None => hint,
    }
}

/// The keys of the component modes that came with the selection and weld operations. Each one
/// acts once per press: held down, it must not repeat step after step in the undo.
fn component_key(input: &egui::InputState, mode: Mode) -> Option<ComponentKey> {
    use egui::{Key, Modifiers};
    if mode == Mode::Object {
        return None;
    }
    let once = |key| crate::widgets::pressed_once(input, key);
    let command = input.modifiers.matches_exact(Modifiers::COMMAND);
    if command && once(Key::L) {
        Some(ComponentKey::SelectLinked)
    } else if input.modifiers.matches_exact(Modifiers::SHIFT) && once(Key::M) {
        Some(ComponentKey::MergeCenter)
    } else if command && once(Key::Delete) {
        Some(ComponentKey::Dissolve)
    } else if command && once(Key::D) {
        // Only Object mode duplicates the piece: with edges or vertices selected, a copy of the
        // whole piece is not what was asked for.
        Some(if mode == Mode::Face {
            ComponentKey::DuplicateFaces
        } else {
            ComponentKey::DuplicateElsewhere
        })
    } else {
        None
    }
}
/// Whether Espelhar geometria welds `source`, the mesh of `original`, across `axis` until the
/// person says otherwise: only a piece that stays on one side of the plane through its pivot.
/// Across the plane the weld is refused, and a new shape is centred on its pivot.
fn welds_by_default(source: &EditableMesh, original: &Entity, axis: mirror::Axis) -> bool {
    let pivot = original.transform.pivot[axis as usize];
    !oxy_core::studio::mesh::mirror_crosses(source, axis, pivot)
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
    /// Espelhar geometria: the axis and whether the halves are welded on the plane.
    axis: mirror::Axis,
    weld: bool,
    /// The vertices in reach of the last weld previewed and how many of them it removes.
    merged: Option<(usize, usize)>,
    /// Edição proporcional of a Transform: its setting and its weights.
    proportional: proportional::Gesture,
    /// Arredondar: the plan of the selection with the segments, asked for when they change, and
    /// where the last refusal stopped the bevel.
    plan: Option<oxy_core::geometry::bevel::Plan>,
    refusal: Option<oxy_core::geometry::bevel::Refusal>,
    /// Arredondar: the ends of the last preview that passed which close in a step.
    steps: Vec<oxy_core::geometry::bevel::Step>,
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
impl Preview {
    /// `operation` armed on `original` with its first values, nothing previewed yet. Where the
    /// piece is, its texture and the edge under the pointer are for the caller to fill in.
    fn armed(
        original: Entity,
        source: EditableMesh,
        selection: Components,
        operation: Operation,
    ) -> Self {
        // Espelhar geometria opens on X.
        let weld =
            operation != Operation::Mirror || welds_by_default(&source, &original, mirror::Axis::X);
        Self {
            entity: original.id.clone(),
            original,
            source,
            selection,
            operation,
            values: match operation {
                Operation::Transform(Gizmo::Scale) => [1.; 3],
                // The distance and the thickness the cards open with, in metres.
                Operation::MergeDistance => [0.01, 0., 0.],
                Operation::Solidify => [0.05, 0., 0.],
                _ => [0.; 3],
            },
            previous: [f32::NAN; 3],
            world: Mat4::IDENTITY,
            center: Vec3::ZERO,
            global: false,
            keep_edges: true,
            error: None,
            drag: None,
            per_face: false,
            texture: None,
            expanded_texture: None,
            allow_expansion: false,
            needs_space: false,
            count: 1,
            cut_edge: None,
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
            axis: mirror::Axis::X,
            weld,
            merged: None,
            proportional: proportional::Gesture::off(),
            plan: None,
            refusal: None,
            steps: Vec::new(),
        }
    }
    /// A preview on a piece of its own, for the tests of the cards and of what they compute.
    #[cfg(test)]
    fn sample(source: EditableMesh, selection: Components, operation: Operation) -> Self {
        let mut original = Entity::new("Fonte", None);
        original.mesh = Some(source.clone());
        Self::armed(original, source, selection, operation)
    }
}

impl Editor {
    pub(crate) fn mesh_components(&self) -> &Components {
        &self.modeling.selection
    }
    pub(crate) fn select_mesh_face(&mut self, face: Option<u32>, toggle: bool) {
        self.modeling.selection.mode = Mode::Face;
        self.modeling.selection.click(face, toggle);
    }
    /// Makes `faces` the selection of the piece, in the mode of faces: what the UV tab selects
    /// is what Modelagem and Pintura see.
    pub(crate) fn select_mesh_faces(&mut self, faces: Vec<u32>) {
        self.modeling.selection.mode = Mode::Face;
        self.modeling.selection.ids = faces;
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
        self.modeling.operation_active()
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
        let mesh = oxy_core::studio::mesh::source(entity)?;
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
        // The switch of the edição proporcional and its arrow come last, and give way first.
        let switch = Self::proportional_controls_width(ui, false);
        let named_switch = Self::proportional_controls_width(ui, true);
        let available = ui.available_width() - space_width - switch;
        let names = available >= segmented_icons_width(ui, &labels, true) + named_switch - switch;
        let inline = names || available >= segmented_icons_width(ui, &labels, false);
        ui.add_enabled_ui(!self.mesh_operation_active(), |ui| {
            if inline {
                let mut mode = self.modeling.selection.mode;
                if segmented_icons(ui, &mut mode, &modes, names) {
                    self.model_mode(mode);
                }
                segmented(ui, &mut self.modeling.global, &spaces);
                self.proportional_controls(ui, names);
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
                        crate::widgets::menu_label(ui, "Edição proporcional");
                        let mut on = self.modeling.proportional.on;
                        if ui
                            .checkbox(&mut on, "Ligada (O)")
                            .on_hover_text(proportional::TIP)
                            .changed()
                        {
                            self.toggle_proportional();
                        }
                        self.proportional_options(ui, false);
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
        // Every name starts past the check mark's column, as Edição proporcional's does.
        proportional::indent_menu(ui);
        if self.selected.as_deref().and_then(|id|self.scene().entity(id)).is_some_and(|e|e.primitive.is_some())
            && ui.button("Converter em malha editável").on_hover_text("A primeira edição também converte a forma automaticamente, junto de seu comando de desfazer.").clicked() {
            self.convert_selected_mesh();ui.close();
        }
        menu_label(ui, "Mover");
        let on = self.modeling.proportional.on;
        let enabled = !self.mesh_operation_active();
        if ui
            .add_enabled_ui(enabled, |ui| proportional::menu_entry(ui, on))
            .inner
            .on_hover_text(proportional::TIP)
            .clicked()
        {
            self.toggle_proportional();
        }
        if self.components_active() {
            menu_label(ui, "Seleção");
            if menu_item(ui, "Inverter seleção", "Shift+I").clicked()
                && let Ok(mesh) = self.model_source()
            {
                self.modeling.selection.invert(&mesh);
                ui.close();
            }
            for (label, shortcut, tip, grow) in [
                (
                    "Selecionar conectado",
                    "Ctrl+L",
                    "Leva a seleção a tudo o que está ligado a ela por arestas.",
                    Grow::Linked,
                ),
                (
                    "Selecionar loop",
                    "Alt+clique",
                    "As arestas que continuam a aresta selecionada, ponta com ponta.",
                    Grow::Loop,
                ),
                (
                    "Selecionar anel",
                    "Ctrl+Alt+clique",
                    "As arestas lado a lado com a selecionada, ao longo da faixa de faces.",
                    Grow::Ring,
                ),
            ] {
                let reason = grow_refusal(grow, &self.modeling.selection);
                let response = ui
                    .add_enabled(
                        reason.is_none(),
                        egui::Button::new(label).shortcut_text(shortcut),
                    )
                    .on_hover_text(tip)
                    .on_disabled_hover_text(reason.unwrap_or_default());
                if response.clicked() {
                    self.grow_selection(grow);
                    ui.close();
                }
            }
            menu_label(ui, "Editar");
            crate::icons::menu_button(
                ui,
                crate::icons::Icon::Vertex,
                "Mesclar vértices",
                "Junta num só os vértices selecionados, ou os que estão perto uns dos outros.",
                true,
                |ui| {
                    ui.set_min_width(220.);
                    for (label, shortcut, tip, target) in [
                        (
                            "No centro",
                            "Shift+M",
                            "O vértice que sobra fica no meio dos selecionados.",
                            merge::Target::Center,
                        ),
                        (
                            "No primeiro selecionado",
                            "",
                            "O vértice que sobra fica onde está o primeiro que você selecionou.",
                            merge::Target::First,
                        ),
                        (
                            "No último selecionado",
                            "",
                            "O vértice que sobra fica onde está o último que você selecionou.",
                            merge::Target::Last,
                        ),
                    ] {
                        self.operation_item(ui, label, shortcut, tip, Operation::Merge(target));
                    }
                    self.operation_item(
                        ui,
                        "Por distância…",
                        "",
                        "Junta os vértices mais próximos que uma distância; sem seleção, na peça inteira.",
                        Operation::MergeDistance,
                    );
                },
            );
            for (label, shortcut, tip, operation) in [
                (
                    "Dissolver",
                    "Ctrl+Delete",
                    "Tira arestas ou vértices sem abrir buraco: as faces em volta viram uma só.",
                    Operation::Dissolve,
                ),
                (
                    "Duplicar faces",
                    "Ctrl+D",
                    "Copia as faces selecionadas no mesmo lugar, prontas para mover. As cópias dividem a pintura com as originais.",
                    Operation::DuplicateFaces,
                ),
                ("Excluir componentes", "Delete", "", Operation::Delete),
                ("Triangular faces", "", "", Operation::Triangulate),
                ("Trocar diagonal", "Shift+D", "", Operation::SwapDiagonal),
            ] {
                self.operation_item(ui, label, shortcut, tip, operation);
            }
        } else if menu_item(ui, "Encaixar vértices", "Shift+V").clicked() {
            self.begin_snap();
            ui.close();
        }
        // The first two work on the whole piece, so Object mode offers them too; the third is
        // listed there as well, with what it asks for.
        menu_label(ui, "Peça");
        self.operation_item(
            ui,
            "Espelhar geometria…",
            "",
            "Cria a outra metade da peça do outro lado do pivô.",
            Operation::Mirror,
        );
        self.operation_item(
            ui,
            "Dar espessura…",
            "",
            "Transforma uma superfície aberta numa peça com paredes.",
            Operation::Solidify,
        );
        self.separate_item(ui);
        self.curve_menu_items(ui);
        menu_label(ui, "Todas as operações");
        self.topology_menu(ui);
        ui.separator();
        if menu_item(ui, "Ajuda da modelagem", "F1").clicked() {
            self.modeling.help = true;
            ui.close();
        }
    }
    /// A menu entry that starts `operation`, disabled with the reason when it cannot start.
    fn operation_item(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        shortcut: &str,
        tip: &str,
        operation: Operation,
    ) {
        let reason = self.operation_refusal(operation);
        let mut button = egui::Button::new(label);
        if !shortcut.is_empty() {
            button = button.shortcut_text(shortcut);
        }
        let mut response = ui
            .add_enabled(reason.is_none(), button)
            .on_disabled_hover_text(reason.unwrap_or_default());
        if !tip.is_empty() {
            response = response.on_hover_text(tip);
        }
        if response.clicked() {
            self.begin_mesh_operation(operation);
            ui.close();
        }
    }
    /// Why `operation` cannot start now, for the menu; nothing when it can.
    fn operation_refusal(&mut self, operation: Operation) -> Option<&'static str> {
        if self.mesh_operation_active() {
            return Some("Termine ou cancele a operação em curso.");
        }
        if let Some(reason) = refusal(operation, &self.modeling.selection) {
            return Some(reason);
        }
        let folded = |editor: &mut Self| {
            editor
                .model_source()
                .is_ok_and(|mesh| editor.selected_folds(&mesh) > 0)
        };
        (operation == Operation::SwapDiagonal && !folded(self)).then_some(SWAP_REFUSAL)
    }
    /// Selecionar conectado, loop and anel of the Malha menu, and Ctrl+L.
    fn grow_selection(&mut self, grow: Grow) {
        if let Some(reason) = grow_refusal(grow, &self.modeling.selection) {
            self.warn(reason);
            return;
        }
        let mesh = match self.model_source() {
            Ok(mesh) => mesh,
            Err(error) => {
                self.warn(error);
                return;
            }
        };
        let selected = &mut self.modeling.selection;
        let pick = match grow {
            Grow::Linked => {
                selected.select_linked(&mesh);
                return;
            }
            Grow::Loop => selection::Pick::Loop,
            Grow::Ring => selection::Pick::Ring,
        };
        let edge = selected.ids.first().copied();
        selected.ids = selection::pick_ids(&mesh, Mode::Edge, pick, edge, edge);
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
        let summary = MeshSummary {
            parametric,
            counts: mesh_counts(&mesh),
            selected: selected_line(
                self.modeling.selection.mode,
                self.modeling.selection.ids.len(),
            ),
            folds: mesh.prepared().folded.len(),
            can_swap: self.selected_folds(&mesh) > 0,
            idle: !self.mesh_operation_active(),
        };
        if mesh_card(ui, &summary) {
            self.begin_mesh_operation(Operation::SwapDiagonal);
        }
    }
    /// Short description of the Modelagem state for the viewport status line.
    pub(super) fn model_status(&self) -> (egui::Color32, String, std::borrow::Cow<'static, str>) {
        use crate::theme;
        if let Some(status) = self.curve_status() {
            return status;
        }
        if let Some(p) = &self.modeling.preview {
            // A refused Arredondar, or its handle held at the widest width, says so.
            let hint = p.bevel_status().unwrap_or(match p.operation {
                Operation::Knife => {
                    "clique nas bordas · duplo clique ou Enter conclui · Esc cancela"
                }
                Operation::Loop => {
                    "clique na aresta apontada · arraste para deslizar · Esc cancela"
                }
                _ if p.waits_for_apply() => {
                    "ajuste os valores nas Propriedades · Enter aplica · Esc cancela"
                }
                _ => "arraste a alça ou digite um valor · Enter aplica · Esc cancela",
            });
            // A proportional Transform names the gesture and says its radius and what it takes
            // along, or its error.
            let hint = p
                .proportional_hint()
                .map_or(std::borrow::Cow::Borrowed(hint), std::borrow::Cow::Owned);
            let dot = if p.proportional.on && p.error.is_some() || p.holds_refusal() {
                theme::WARNING
            } else {
                theme::ACCENT_BRIGHT
            };
            let title = p
                .proportional_title()
                .unwrap_or_else(|| format!("{} em prévia", p.title()));
            return (dot, title, hint);
        }
        let mesh = self
            .selected
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .and_then(|e| e.mesh.as_ref());
        let proportional = self.proportional_status();
        let name = self
            .selected
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .map(|e| e.name.clone());
        match self.modeling.selection.mode {
            Mode::Object => match name {
                Some(name) => (
                    theme::ACCENT_BRIGHT,
                    match self.selection.ids.len() {
                        0 | 1 => format!("Selecionado: {name}"),
                        n => format!("{n} objetos selecionados"),
                    },
                    with_segment(
                        if self.scene().kind == SceneKind::ThreeD {
                            self.view_state_hint().into()
                        } else {
                            "W mover · E girar · R escalar · duplo clique enquadra".into()
                        },
                        proportional,
                    ),
                ),
                None => (
                    theme::TEXT_MUTED,
                    "Nenhuma peça selecionada".into(),
                    "clique numa peça para editar".into(),
                ),
            },
            mode => {
                let n = self.modeling.selection.ids.len();
                let folds = mesh.map_or(0, |mesh| self.selected_folds(mesh));
                let (title, hint) = selection_status(mode, n, folds);
                // What a weld just did, or where a key works, until the person selects or edits
                // something else.
                let note = self.modeling.note.as_ref().filter(|note| {
                    self.selected == note.entity
                        && mesh.map(EditableMesh::revision) == note.revision
                        && note.selection == self.modeling.selection
                });
                (
                    if n == 0 {
                        theme::TEXT_MUTED
                    } else {
                        theme::HIGHLIGHT
                    },
                    title,
                    // With the switch on, its segment comes after the hint or a weld's note.
                    with_segment(
                        note.map_or(hint.into(), |note| note.text.clone().into()),
                        proportional,
                    ),
                )
            }
        }
    }
    /// Says `text` in the status line of a component mode, in place of its hint, while the
    /// piece, its mesh and the selection stay as they are now.
    fn note_selection(&mut self, text: &str) {
        let entity = self.selected.clone();
        let revision = entity
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .and_then(|e| e.mesh.as_ref())
            .map(EditableMesh::revision);
        self.modeling.note = Some(Note {
            text: text.to_owned(),
            entity,
            revision,
            selection: self.modeling.selection.clone(),
        });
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
        if let Some(reason) = refusal(operation, &self.modeling.selection) {
            self.warn(reason);
            return;
        }
        // These work on the whole piece when nothing is selected.
        if self.modeling.selection.ids.is_empty()
            && !matches!(
                operation,
                Operation::Knife
                    | Operation::Loop
                    | Operation::MergeDistance
                    | Operation::Mirror
                    | Operation::Solidify
            )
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
        self.modeling.preview = Some(Preview {
            world,
            center,
            global: self.modeling.global,
            texture,
            cut_edge,
            ..Preview::armed(original, source, self.modeling.selection.clone(), operation)
        });
        self.arm_proportional();
        // Arredondar knows the widest width of the selection from its first frame.
        if let Some(preview) = self.modeling.preview.as_mut() {
            preview.refresh_plan();
        }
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
                | Operation::Merge(_)
                | Operation::Dissolve
                | Operation::DuplicateFaces
        ) {
            self.update_mesh_preview();
            self.confirm_mesh_operation();
        } else if self
            .modeling
            .preview
            .as_ref()
            .is_some_and(Preview::waits_for_apply)
        {
            // The card opens on the preview of its first values.
            self.update_mesh_preview();
            if self.modeling.preview.as_ref().is_some_and(|p| !p.started) {
                self.cancel_mesh_operation();
            }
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
                | Operation::Merge(_)
                | Operation::MergeDistance
                | Operation::Dissolve
                | Operation::DuplicateFaces
                | Operation::Mirror
                | Operation::Solidify
        ) {
            self.update_topology_preview();
            return;
        }
        let result = match preview.operation {
            Operation::Transform(tool) => preview.transform_mesh(tool),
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
        preview.note_transform(&result);
        match result {
            Ok(mesh) => {
                preview.error = None;
                let id = preview.entity.clone();
                if mesh.shares_storage(&preview.source) {
                    let original = preview.original.clone();
                    *self.scene_mut().entity_mut(&id).unwrap() = original;
                } else {
                    let entity = self.scene_mut().entity_mut(&id).unwrap();
                    let texture = entity.material.texture.clone();
                    oxy_core::studio::mesh::set_piece_mesh(entity, mesh, texture);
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
        if self.cancel_curve() {
            return true;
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
        // While drawing a curve only its own keys work.
        if self.curve_shortcuts(ctx) {
            return true;
        }
        // Read before a gesture swallows the keys: the switch and the radius work mid-drag.
        if self.proportional_shortcuts(ctx) {
            return true;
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
        // Not with a button held: the press under it belongs to another gesture.
        if ctx.input(|i| {
            i.modifiers == egui::Modifiers::SHIFT
                && crate::widgets::pressed_once(i, egui::Key::C)
                && !i.pointer.any_down()
        }) {
            self.begin_curve();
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
            let mode = self.modeling.selection.mode;
            // With the last click in the Library, Ctrl+A, Delete and Ctrl+D act on its items.
            let library = self.library_focused();
            match ctx.input(|i| component_key(i, mode)) {
                Some(ComponentKey::SelectLinked) => {
                    self.grow_selection(Grow::Linked);
                    return true;
                }
                Some(ComponentKey::MergeCenter) => {
                    self.begin_mesh_operation(Operation::Merge(merge::Target::Center));
                    return true;
                }
                Some(ComponentKey::Dissolve) if !library => {
                    self.begin_mesh_operation(Operation::Dissolve);
                    return true;
                }
                Some(ComponentKey::DuplicateFaces) if !library => {
                    ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::D));
                    self.begin_mesh_operation(Operation::DuplicateFaces);
                    return true;
                }
                Some(ComponentKey::DuplicateElsewhere) if !library => {
                    ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::D));
                    self.note_selection(DUPLICATE_HINT);
                    return true;
                }
                _ => {}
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
            if !library {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::A)) {
                    if let Ok(mesh) = self.model_source() {
                        self.modeling.selection.ids = self.modeling.selection.available(&mesh);
                    }
                    return true;
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
                    // Ctrl+Delete dissolved above, on its first press. Its repeats stop here
                    // too: let through, they would delete the components or the piece itself.
                    if !ctx.input(|i| i.modifiers.command) {
                        self.begin_mesh_operation(Operation::Delete);
                    }
                    return true;
                }
                // Ctrl+D duplicated faces above, or said where it works: a repeat must not go
                // on to duplicate the piece.
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::D)) {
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

/// What the Malha card of the inspector shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MeshSummary {
    /// The shape is still parametric: the first edit makes it an editable mesh.
    pub(crate) parametric: bool,
    /// Vertices, edges, faces and triangles.
    pub(crate) counts: [usize; 4],
    /// What is selected, as [`selected_line`] says it.
    pub(crate) selected: String,
    /// How many faces of the mesh are folded.
    pub(crate) folds: usize,
    /// A folded face is selected: Trocar diagonal applies.
    pub(crate) can_swap: bool,
    /// No operation is in progress.
    pub(crate) idle: bool,
}

/// How many vertices, edges, faces and triangles `mesh` has, in the order the card shows them.
pub(crate) fn mesh_counts(mesh: &EditableMesh) -> [usize; 4] {
    let data = mesh.data();
    [
        data.vertices.len(),
        data.edges.len(),
        data.faces.len(),
        mesh.prepared().triangles.len(),
    ]
}

/// "1 face", "3 arestas": `count` of what `names` gives in the singular and in the plural.
fn counted(count: usize, names: (&str, &str)) -> String {
    format!("{count} {}", if count == 1 { names.0 } else { names.1 })
}

/// What the card says is selected in `mode`, with `count` components picked.
pub(crate) fn selected_line(mode: Mode, count: usize) -> String {
    match mode {
        Mode::Object => "Peça inteira".to_owned(),
        Mode::Face => counted(count, MESH_PARTS[2]),
        Mode::Edge => counted(count, MESH_PARTS[1]),
        _ => counted(count, MESH_PARTS[0]),
    }
}

/// The names under the card's four numbers, in the singular and in the plural.
const MESH_PARTS: [(&str, &str); 4] = [
    ("vértice", "vértices"),
    ("aresta", "arestas"),
    ("face", "faces"),
    ("triângulo", "triângulos"),
];

/// The Malha card: whether the mesh is editable or still parametric, its four counts in equal
/// cells, what is selected and how many faces are folded, and Trocar diagonal when a folded
/// face is selected. Answers whether Trocar diagonal was clicked.
pub(crate) fn mesh_card(ui: &mut egui::Ui, summary: &MeshSummary) -> bool {
    use crate::theme;
    let (kind, tip) = if summary.parametric {
        (
            "Paramétrica",
            "A primeira edição converte a forma em malha editável.",
        )
    } else {
        (
            "Editável",
            "Vértices, arestas e faces podem ser editados diretamente.",
        )
    };
    let header = crate::widgets::CardHeader {
        fixed: true,
        detail: kind,
        detail_tip: tip,
        ..Default::default()
    };
    let mut swap = false;
    crate::widgets::header_card(ui, "mesh_info", "Malha", header, |ui| {
        ui.spacing_mut().item_spacing.y = 6.;
        let gap = 4.;
        let parts: Vec<(usize, &str)> = summary
            .counts
            .iter()
            .zip(MESH_PARTS)
            .map(|(count, names)| (*count, if *count == 1 { names.0 } else { names.1 }))
            .collect();
        let name_font = egui::FontId::proportional(11.);
        let widest = parts.iter().fold(0., |widest: f32, (_, name)| {
            let painter = ui.painter();
            let name = painter.layout_no_wrap((*name).into(), name_font.clone(), theme::TEXT);
            widest.max(name.size().x)
        });
        // Two rows of two where a name does not fit a quarter of the card.
        let quarter = (ui.available_width() - 3. * gap) / 4.;
        let columns = if widest + 4. <= quarter { 4 } else { 2 };
        let width = ((ui.available_width() - (columns - 1) as f32 * gap) / columns as f32).max(8.);
        for row in parts.chunks(columns) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (count, name) in row {
                    let (cell, _) = ui.allocate_exact_size(Vec2::new(width, 38.), Sense::hover());
                    crate::icons::register_qa(ui, &format!("Malha: {name}"), cell);
                    // Narrow cells cut their texts instead of growing the side panel.
                    let painter = ui.painter_at(cell);
                    painter.rect_filled(cell, 4., theme::VIEW_TRACK);
                    painter.text(
                        egui::pos2(cell.center().x, cell.top() + 12.),
                        egui::Align2::CENTER_CENTER,
                        count,
                        egui::FontId::monospace(13.),
                        theme::TEXT,
                    );
                    painter.text(
                        egui::pos2(cell.center().x, cell.bottom() - 10.),
                        egui::Align2::CENTER_CENTER,
                        name,
                        name_font.clone(),
                        theme::TEXT_MUTED,
                    );
                }
            });
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let muted = |text: &str| egui::RichText::new(text).size(12.).color(theme::TEXT_MUTED);
            let value = |text: &str| egui::RichText::new(text).size(12.5);
            ui.label(muted("Selecionado"));
            ui.label(value(&summary.selected).color(theme::HIGHLIGHT));
            if summary.folds > 0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(value(&counted(summary.folds, MESH_PARTS[2])));
                    ui.label(muted("Dobra"));
                });
            }
        });
        if summary.can_swap {
            let shortcut = egui::RichText::new("Shift+D")
                .monospace()
                .size(11.)
                .color(theme::VIEW_SHORTCUT);
            let button = egui::Button::new("Trocar diagonal")
                .shortcut_text(shortcut)
                .fill(theme::BG_HEADER)
                .min_size(egui::vec2(ui.available_width(), 28.));
            swap = ui
                .add_enabled(summary.idle, button)
                .on_hover_text(
                    "Dobra as faces selecionadas na outra diagonal. Borda interna e arredondar \
                     pedem faces planas.",
                )
                .on_disabled_hover_text("Termine ou cancele o gesto atual.")
                .clicked();
        }
    });
    swap
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selected(mode: Mode, count: u32) -> Components {
        Components {
            mode,
            ids: (0..count).collect(),
            through: false,
        }
    }

    #[test]
    fn each_operation_says_why_it_cannot_start_on_a_mode_or_selection() {
        use Mode::{Edge, Face, Object, Vertex};
        let center = Operation::Merge(merge::Target::Center);
        let allowed = |operation, mode, count| refusal(operation, &selected(mode, count)).is_none();
        // One vertex has nothing to meet; one edge or one face already has two.
        assert!(!allowed(center, Vertex, 1));
        assert!(allowed(center, Vertex, 2));
        assert!(allowed(center, Edge, 1));
        assert!(allowed(center, Face, 1));
        assert!(!allowed(center, Edge, 0));
        assert!(!allowed(center, Object, 0));
        // By distance nothing selected is the whole piece, but one vertex alone is a mistake.
        assert!(allowed(Operation::MergeDistance, Vertex, 0));
        assert!(!allowed(Operation::MergeDistance, Vertex, 1));
        assert!(allowed(Operation::MergeDistance, Edge, 1));
        assert!(!allowed(Operation::MergeDistance, Object, 0));
        assert!(allowed(Operation::Dissolve, Edge, 1));
        assert!(allowed(Operation::Dissolve, Vertex, 1));
        assert!(!allowed(Operation::Dissolve, Face, 1));
        assert!(allowed(Operation::Dissolve, Face, 2));
        assert!(!allowed(Operation::Dissolve, Edge, 0));
        assert!(allowed(Operation::DuplicateFaces, Face, 1));
        assert!(!allowed(Operation::DuplicateFaces, Face, 0));
        assert!(!allowed(Operation::DuplicateFaces, Edge, 3));
        // The whole piece in Object mode, or the selected faces.
        assert!(allowed(Operation::Solidify, Object, 0));
        assert!(allowed(Operation::Solidify, Face, 1));
        assert!(!allowed(Operation::Solidify, Face, 0));
        assert!(!allowed(Operation::Solidify, Vertex, 4));
        for mode in [Object, Face, Edge, Vertex] {
            assert!(allowed(Operation::Mirror, mode, 0));
        }
        assert!(!allowed(Operation::Delete, Edge, 0));
        assert!(allowed(Operation::Delete, Edge, 1));
        assert!(!allowed(Operation::Triangulate, Edge, 1));
        assert!(allowed(Operation::Triangulate, Face, 1));
        assert!(!allowed(Operation::SwapDiagonal, Vertex, 1));
        // The older operations keep the checks they had.
        for operation in [Operation::Extrude, Operation::Bevel, Operation::Knife] {
            assert!(allowed(operation, Object, 0));
        }
        // Every reason is a sentence for the person.
        for (operation, mode) in [
            (center, Vertex),
            (Operation::MergeDistance, Object),
            (Operation::Dissolve, Face),
            (Operation::DuplicateFaces, Edge),
            (Operation::Solidify, Edge),
            (Operation::Delete, Face),
            (Operation::Triangulate, Vertex),
        ] {
            let reason = refusal(operation, &selected(mode, 0)).unwrap();
            assert!(
                reason.ends_with('.') && reason.chars().count() > 20,
                "{reason}"
            );
        }
    }

    #[test]
    fn the_menu_grows_the_selection_from_one_edge_or_says_what_to_select() {
        assert!(grow_refusal(Grow::Linked, &selected(Mode::Face, 1)).is_none());
        assert!(grow_refusal(Grow::Linked, &selected(Mode::Vertex, 0)).is_some());
        for grow in [Grow::Loop, Grow::Ring] {
            assert!(grow_refusal(grow, &selected(Mode::Edge, 1)).is_none());
            let many = grow_refusal(grow, &selected(Mode::Edge, 2)).unwrap();
            assert!(many.contains("uma só aresta"), "{many}");
            for mode in [Mode::Face, Mode::Vertex] {
                let other = grow_refusal(grow, &selected(mode, 1)).unwrap();
                assert!(other.contains("modo Aresta"), "{other}");
            }
        }
        let face = grow_refusal(Grow::Loop, &selected(Mode::Face, 1)).unwrap();
        assert!(face.contains("Alt+clique"), "{face}");
        let ring = grow_refusal(Grow::Ring, &selected(Mode::Edge, 0)).unwrap();
        assert!(ring.contains("Ctrl+Alt+clique"), "{ring}");
    }

    #[test]
    fn a_weld_tells_how_many_vertices_became_how_many() {
        assert_eq!(merge_summary(6, 4, false), "6 vértices viram 2");
        assert_eq!(merge_summary(6, 4, true), "6 vértices mesclados em 2");
        assert_eq!(merge_summary(3, 2, true), "3 vértices mesclados em 1");
        for done in [false, true] {
            assert_eq!(
                merge_summary(8, 0, done),
                "Nenhum vértice mais perto de outro que a distância"
            );
        }
    }

    #[test]
    fn the_status_line_counts_the_selection_and_teaches_the_loop_and_the_connected() {
        assert_eq!(
            selection_status(Mode::Edge, 4, 0),
            (
                "4 arestas selecionadas".to_owned(),
                "Alt+clique seleciona o loop · duplo clique, o conectado"
            )
        );
        assert_eq!(
            selection_status(Mode::Face, 1, 0),
            (
                "1 face selecionada".to_owned(),
                "Alt+clique seleciona o loop de faces · duplo clique, o conectado"
            )
        );
        assert_eq!(
            selection_status(Mode::Vertex, 2, 0),
            (
                "2 vértices selecionados".to_owned(),
                "Alt+clique seleciona os vértices do loop · duplo clique, o conectado"
            )
        );
        // Folded faces keep the hint of their own.
        assert_eq!(
            selection_status(Mode::Face, 1, 1),
            (
                "1 face dobrada selecionada".to_owned(),
                "Shift+D troca a diagonal · Shift+E extrudir"
            )
        );
        assert_eq!(
            selection_status(Mode::Face, 3, 3).0,
            "3 faces dobradas selecionadas"
        );
        assert_eq!(
            selection_status(Mode::Face, 3, 1),
            (
                "3 faces selecionadas".to_owned(),
                "Shift+D troca a diagonal · Shift+E extrudir"
            )
        );
        for (mode, title) in [
            (Mode::Face, "Nenhuma face selecionada"),
            (Mode::Edge, "Nenhuma aresta selecionada"),
            (Mode::Vertex, "Nenhum vértice selecionado"),
        ] {
            assert_eq!(
                selection_status(mode, 0, 0),
                (
                    title.to_owned(),
                    "clique ou arraste um retângulo para selecionar"
                )
            );
        }
    }

    #[test]
    fn the_proportional_segment_is_appended_to_the_hint_never_in_its_place() {
        let (_, folded) = selection_status(Mode::Face, 1, 1);
        let segment = "Proporcional · raio 0,40 m · 23 pontos no raio".to_owned();
        assert_eq!(
            with_segment(folded.into(), Some(segment.clone())),
            "Shift+D troca a diagonal · Shift+E extrudir · Proporcional · raio 0,40 m · 23 \
             pontos no raio"
        );
        let (_, nothing) = selection_status(Mode::Vertex, 0, 0);
        assert_eq!(
            with_segment(nothing.into(), Some("Proporcional ligada".into())),
            "clique ou arraste um retângulo para selecionar · Proporcional ligada"
        );
        assert_eq!(with_segment(nothing.into(), None), nothing);
    }

    /// What a key press asks for in `mode`; `held` looks at the frame after it, while it repeats.
    fn key(
        key: egui::Key,
        modifiers: egui::Modifiers,
        mode: Mode,
        held: bool,
    ) -> Option<ComponentKey> {
        let ctx = egui::Context::default();
        let mut result = None;
        for _ in 0..=u32::from(held) {
            let input = egui::RawInput {
                modifiers,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                result = Some(ctx.input(|i| component_key(i, mode)));
            });
        }
        result.unwrap()
    }

    #[test]
    fn the_new_keys_act_once_per_press_and_only_in_the_component_modes() {
        use egui::{Key, Modifiers};
        // Ctrl as Windows reports it: the command modifier with it.
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        for (pressed, modifiers, asked) in [
            (Key::L, ctrl, ComponentKey::SelectLinked),
            (Key::M, Modifiers::SHIFT, ComponentKey::MergeCenter),
            (Key::Delete, ctrl, ComponentKey::Dissolve),
        ] {
            for mode in [Mode::Face, Mode::Edge, Mode::Vertex] {
                assert_eq!(key(pressed, modifiers, mode, false), Some(asked));
                // Held down, the key must not go on repeating the operation.
                assert_eq!(key(pressed, modifiers, mode, true), None);
            }
            assert_eq!(key(pressed, modifiers, Mode::Object, false), None);
            // Another modifier is another shortcut.
            assert_eq!(key(pressed, Modifiers::NONE, Mode::Edge, false), None);
            assert_eq!(
                key(pressed, modifiers | Modifiers::ALT, Mode::Edge, false),
                None
            );
        }
        // Ctrl+D duplicates faces in Face mode and the piece in Object mode, where the key is
        // not a component's. With edges or vertices it duplicates nothing and says where it
        // works, once per press.
        assert_eq!(
            key(Key::D, ctrl, Mode::Face, false),
            Some(ComponentKey::DuplicateFaces)
        );
        assert_eq!(key(Key::D, ctrl, Mode::Face, true), None);
        for mode in [Mode::Edge, Mode::Vertex] {
            assert_eq!(
                key(Key::D, ctrl, mode, false),
                Some(ComponentKey::DuplicateElsewhere)
            );
            assert_eq!(key(Key::D, ctrl, mode, true), None);
        }
        assert_eq!(key(Key::D, ctrl, Mode::Object, false), None);
        for mode in ["modo Face", "modo Objeto"] {
            assert!(DUPLICATE_HINT.contains(mode), "{DUPLICATE_HINT}");
        }
        // Shift+D stays the diagonal swap and plain Delete the deletion.
        assert_eq!(key(Key::D, Modifiers::SHIFT, Mode::Face, false), None);
        assert_eq!(key(Key::Delete, Modifiers::NONE, Mode::Face, false), None);
        assert_eq!(key(Key::M, ctrl, Mode::Vertex, false), None);
        assert_eq!(key(Key::L, Modifiers::SHIFT, Mode::Vertex, false), None);
    }

    #[test]
    fn each_card_opens_with_the_values_of_the_board() {
        let cube = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
        let armed = |operation| Preview::sample(cube.clone(), selected(Mode::Object, 0), operation);
        let distance = armed(Operation::MergeDistance);
        assert_eq!(distance.values, [0.01, 0., 0.]);
        // A new shape is centred on its pivot, across the plane of the mirror: the weld would be
        // refused there, so Espelhar opens with it off.
        let mirrored = armed(Operation::Mirror);
        assert!(mirrored.axis == mirror::Axis::X && !mirrored.weld);
        // With the pivot on the border where the halves meet, the weld is on as before.
        let mut half = Entity::new("Metade", None);
        half.mesh = Some(cube.clone());
        half.transform.pivot = [-0.5, 0., 0.];
        let welded = Preview::armed(
            half.clone(),
            cube.clone(),
            selected(Mode::Object, 0),
            Operation::Mirror,
        );
        assert!(welded.weld);
        // Only the mirror's own axis counts, and only for the mirror.
        half.transform.pivot = [0., -0.5, 0.];
        let across = |operation| {
            Preview::armed(
                half.clone(),
                cube.clone(),
                selected(Mode::Object, 0),
                operation,
            )
        };
        assert!(!across(Operation::Mirror).weld);
        assert!(across(Operation::Solidify).weld);
        let thickness = armed(Operation::Solidify);
        assert_eq!(thickness.values, [0.05, 0., 0.]);
        for card in [&distance, &mirrored, &thickness] {
            assert!(card.waits_for_apply());
            assert!(!card.neutral());
        }
        // The ones that apply at once, and the older cards, never wait.
        for operation in [
            Operation::Merge(merge::Target::Center),
            Operation::Dissolve,
            Operation::DuplicateFaces,
            Operation::Bevel,
            Operation::Extrude,
        ] {
            assert!(!armed(operation).waits_for_apply());
        }
        // Adjusted as the last operation, a card applies at the end of each edit like the others.
        let mut adjusting = armed(Operation::Mirror);
        adjusting.amendment = Some(7);
        assert!(!adjusting.waits_for_apply());
    }

    #[test]
    fn the_mesh_card_counts_the_mesh_and_what_is_selected() {
        let cube = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
        assert_eq!(mesh_counts(&cube), [8, 12, 6, 12]);
        assert_eq!(selected_line(Mode::Object, 0), "Peça inteira");
        assert_eq!(selected_line(Mode::Face, 1), "1 face");
        assert_eq!(selected_line(Mode::Face, 3), "3 faces");
        assert_eq!(selected_line(Mode::Edge, 1), "1 aresta");
        assert_eq!(selected_line(Mode::Edge, 0), "0 arestas");
        assert_eq!(selected_line(Mode::Vertex, 2), "2 vértices");
    }

    /// How many times `label` is drawn.
    fn drawn(output: &egui::FullOutput, label: &str) -> usize {
        fn count(shape: &egui::Shape, label: &str) -> usize {
            match shape {
                egui::Shape::Text(text) => usize::from(text.galley.text() == label),
                egui::Shape::Vec(shapes) => shapes.iter().map(|s| count(s, label)).sum(),
                _ => 0,
            }
        }
        output.shapes.iter().map(|s| count(&s.shape, label)).sum()
    }

    #[test]
    fn the_mesh_card_is_compact_always_open_and_as_wide_as_the_panel() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        // The registry of the controls' names fills from the frame after it is first asked.
        crate::icons::qa_control_rect(&ctx, "");
        let cube = MeshSummary {
            parametric: false,
            counts: [8, 12, 6, 12],
            selected: "1 face".into(),
            folds: 1,
            can_swap: true,
            idle: true,
        };
        // One frame of the card `width` points wide: what it drew, whether Trocar diagonal was
        // clicked, the width it took and where its cells and its button are.
        let frame = |summary: &MeshSummary, width: f32, events: Vec<egui::Event>| {
            let (mut swap, mut used, mut cells) = (false, 0., Vec::new());
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800., 600.))),
                events,
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.allocate_ui(egui::vec2(width, 400.), |ui| {
                        swap = mesh_card(ui, summary);
                        used = ui.min_rect().width();
                    });
                });
                cells = ["vértices", "arestas", "faces", "triângulos"]
                    .map(|name| crate::icons::qa_control_rect(ctx, &format!("Malha: {name}")))
                    .to_vec();
            });
            (output, swap, used, cells)
        };
        for width in [260., 180.] {
            frame(&cube, width, vec![]);
            let (output, swap, used, cells) = frame(&cube, width, vec![]);
            assert!(!swap && used <= width + 0.5, "{used} > {width}");
            for (label, times) in [
                ("Malha", 1),
                ("Editável", 1),
                ("8", 1),
                ("12", 2),
                ("6", 1),
                ("vértices", 1),
                ("arestas", 1),
                ("faces", 1),
                ("triângulos", 1),
                ("Selecionado", 1),
                ("1 face", 2),
                ("Dobra", 1),
                ("Trocar diagonal", 1),
                // Said when the button is pointed at, and the old rows are gone.
                ("Borda interna e arredondar pedem faces planas.", 0),
                ("Tipo", 0),
                ("Componentes", 0),
            ] {
                assert_eq!(drawn(&output, label), times, "{label} at {width}");
            }
            // Four equal cells, side by side or, where "triângulos" does not fit one of the four,
            // in two rows of two.
            let cells: Vec<Rect> = cells.into_iter().map(Option::unwrap).collect();
            let columns = if width == 260. { 4 } else { 2 };
            for row in cells.chunks(columns) {
                for pair in row.windows(2) {
                    assert!((pair[0].width() - pair[1].width()).abs() < 0.01);
                    assert_eq!(pair[0].top(), pair[1].top());
                    assert!(pair[1].left() > pair[0].right());
                }
            }
            assert_eq!(cells[0].top() == cells[3].top(), columns == 4, "{width}");
            assert!(cells[3].width() > 49., "{width}: room for the longest name");
            // The card has no chevron: it is always open.
            let chevron = ["Recolher Malha", "Expandir Malha"];
            let mut found = [None, None];
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| mesh_card(ui, &cube));
                found = chevron.map(|name| crate::icons::qa_control_rect(ctx, name));
            });
            assert_eq!(found, [None, None]);
        }
        // A parametric shape with nothing folded: no Dobra and no button.
        let plain = MeshSummary {
            parametric: true,
            selected: "Peça inteira".into(),
            folds: 0,
            can_swap: false,
            ..cube.clone()
        };
        frame(&plain, 260., vec![]);
        let (output, ..) = frame(&plain, 260., vec![]);
        assert_eq!(drawn(&output, "Paramétrica"), 1);
        assert_eq!(drawn(&output, "Peça inteira"), 1);
        assert_eq!(
            drawn(&output, "Dobra") + drawn(&output, "Trocar diagonal"),
            0
        );
        // The button asks for the operation.
        frame(&cube, 260., vec![]);
        let (output, ..) = frame(&cube, 260., vec![]);
        fn middle(shape: &egui::Shape, label: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| middle(s, label)),
                _ => None,
            }
        }
        let at = output
            .shapes
            .iter()
            .find_map(|s| middle(&s.shape, "Trocar diagonal"))
            .unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let (_, pressed, ..) = frame(
            &cube,
            260.,
            vec![egui::Event::PointerMoved(at), button(true)],
        );
        let (_, released, ..) = frame(&cube, 260., vec![button(false)]);
        assert!(pressed || released);
    }
}
