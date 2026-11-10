//! Shared, non-wrapping viewport controls. Layout never changes the simulation or document.
use super::*;
use crate::icons::{self, Icon};
use oxy_render::CameraView;

/// The Studio's ready-made views: name, shortcut as drawn and its key, Alt being the modifier.
const STUDIO_VIEWS: [(CameraView, &str, &str, egui::Key); 6] = [
    (CameraView::Front, "Frente", "Alt+1", egui::Key::Num1),
    (CameraView::Back, "Trás", "Alt+2", egui::Key::Num2),
    (CameraView::Right, "Direita", "Alt+3", egui::Key::Num3),
    (CameraView::Left, "Esquerda", "Alt+4", egui::Key::Num4),
    (CameraView::Top, "Topo", "Alt+5", egui::Key::Num5),
    (CameraView::Bottom, "Base", "Alt+6", egui::Key::Num6),
];
const VIEW_BUTTON: Vec2 = Vec2::new(82., 40.);
/// Width of the view menu in the Studio: three view buttons and the gaps between them.
const VIEW_MENU_WIDTH: f32 = VIEW_BUTTON.x * 3. + 8.;
const VIEW_ACTION_GAP: f32 = 6.;
/// The two actions at the top of that menu, side by side across it.
const VIEW_ACTION: Vec2 = Vec2::new((VIEW_MENU_WIDTH - VIEW_ACTION_GAP) / 2., 26.);

const ORIENTATION_SIZE: f32 = 82.;
const ORIENTATION_MARGIN: f32 = 10.;
/// From the middle of the disc to the end of an axis that lies across the view.
const ORIENTATION_REACH: f32 = 29.;
/// Below this the disc would cover the piece more than it helps.
const ORIENTATION_MIN_VIEWPORT: Vec2 = Vec2::new(260., 200.);
/// Ends of the axes on the disc: where each one points, the view it leads to, its color, its
/// letter (none on the negative side) and its name.
const ORIENTATION_AXES: [(Vec3, CameraView, Color32, &str, &str); 6] = [
    (
        Vec3::X,
        CameraView::Right,
        crate::theme::ORIENTATION_X,
        "X",
        "Vista da direita",
    ),
    (
        Vec3::Y,
        CameraView::Top,
        crate::theme::ORIENTATION_Y,
        "Y",
        "Vista do topo",
    ),
    (
        Vec3::Z,
        CameraView::Front,
        crate::theme::ORIENTATION_Z,
        "Z",
        "Vista da frente",
    ),
    (
        Vec3::NEG_X,
        CameraView::Left,
        crate::theme::ORIENTATION_X,
        "",
        "Vista da esquerda",
    ),
    (
        Vec3::NEG_Y,
        CameraView::Bottom,
        crate::theme::ORIENTATION_Y,
        "",
        "Vista da base",
    ),
    (
        Vec3::NEG_Z,
        CameraView::Back,
        crate::theme::ORIENTATION_Z,
        "",
        "Vista de trás",
    ),
];

struct OrientationMark {
    view: CameraView,
    offset: Vec2,
    color: Color32,
    letter: &'static str,
    name: &'static str,
}

/// Whether `p` is on the disc drawn in `area`. Its corners are the view under it.
fn on_orientation_disc(area: Rect, p: Pos2) -> bool {
    area.center().distance(p) <= ORIENTATION_SIZE * 0.5
}

/// The ends of the axes as `view` shows them, from the middle of the disc: the farthest first,
/// so the nearest paint over them and take the click.
fn orientation_marks(view: glam::Mat4) -> Vec<OrientationMark> {
    let mut marks: Vec<_> = ORIENTATION_AXES
        .iter()
        .map(|&(axis, target, color, letter, name)| {
            let seen = view.transform_vector3(axis);
            (
                seen.z,
                OrientationMark {
                    view: target,
                    offset: Vec2::new(seen.x, -seen.y) * ORIENTATION_REACH,
                    color,
                    letter,
                    name,
                },
            )
        })
        .collect();
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    marks.into_iter().map(|(_, mark)| mark).collect()
}

/// A ready-made view in the menu: its name over its shortcut.
fn view_button(ui: &mut egui::Ui, label: &str, shortcut: &str, active: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(VIEW_BUTTON, Sense::click());
    icons::register_qa(ui, label, rect);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            active,
            label,
        )
    });
    let fill = if active {
        crate::theme::VIEW_ACTIVE
    } else if response.hovered() {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        crate::theme::BG_HEADER
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 4., fill);
    painter.text(
        Pos2::new(rect.center().x, rect.top() + 13.),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.),
        crate::theme::TEXT,
    );
    painter.text(
        Pos2::new(rect.center().x, rect.top() + 29.),
        egui::Align2::CENTER_CENTER,
        shortcut,
        egui::FontId::monospace(10.5),
        crate::theme::VIEW_SHORTCUT,
    );
    response
}

impl Editor {
    fn transform_controls(&mut self, ui: &mut egui::Ui, names: bool) {
        ui.add_enabled_ui(!self.mesh_operation_active(),|ui| {
            for (gizmo,icon,label) in [(Gizmo::Move,Icon::Move,"Mover (W)"),(Gizmo::Rotate,Icon::Rotate,"Girar (E)"),(Gizmo::Scale,Icon::Scale,"Escalar (R)")] {
                if icons::button(ui,icon,label,label,self.spatial.mode==Tool::Object&&self.transform_ui.gizmo==gizmo,names).clicked(){self.set_spatial_tool(Tool::Object);self.transform_ui.gizmo=gizmo;}
            }
            for (tool,icon,label,tip) in [
                (Tool::Collider,Icon::Collider,"Editar colisor (C)","Edite a caixa real, inclusive em grupos vazios. O centro desloca somente o colisor; Alt suspende encaixe e Esc cancela."),
                (Tool::Pivot,Icon::Pivot,"Editar pivô (P)","Pivô — ponto de giro. Reposicione sem mover a peça ou seus filhos; Alt suspende encaixe e Esc cancela."),
            ] {
                if icons::button(ui,icon,label,tip,self.spatial.mode==tool,names).clicked(){self.set_spatial_tool(tool);}
            }
        });
    }
    fn active_tool(&self) -> (Icon, &'static str) {
        match self.spatial.mode {
            Tool::Collider => (Icon::Collider, "Colisor (C)"),
            Tool::Pivot => (Icon::Pivot, "Pivô (P)"),
            Tool::Object => match self.transform_ui.gizmo {
                Gizmo::Move => (Icon::Move, "Mover (W)"),
                Gizmo::Rotate => (Icon::Rotate, "Girar (E)"),
                Gizmo::Scale => (Icon::Scale, "Escalar (R)"),
            },
        }
    }
    /// Tool row of the Scene and the Studio: transform tools at the left, then the
    /// operations of the current mode; menus and view options sit at the right edge.
    pub(super) fn viewport_tools_row(&mut self, ui: &mut egui::Ui) {
        let names = self.preferences.tool_names;
        let modeling = self.modeling_active();
        let studio = self.tab == Tab::Studio;
        let (rect, mut right) = crate::widgets::toolbar_right(ui, crate::studio::ROW_HEIGHT);
        if modeling {
            icons::menu_button(
                &mut right,
                Icon::More,
                "Malha",
                "Todas as operações da malha, a seleção e a ajuda da modelagem.",
                rect.width() >= 560.,
                |ui| self.model_secondary_menu(ui),
            );
        } else {
            if !studio {
                self.visualization_button(&mut right, false);
            }
            if self.spatial.mode != Tool::Object {
                icons::menu_button(
                    &mut right,
                    Icon::More,
                    "Valores",
                    "Valores numéricos e centralização da ferramenta.",
                    false,
                    |ui| self.spatial_value_controls(ui),
                );
            }
            if studio && self.studio.tab == StudioTab::Animation {
                self.pose_base_toggle(&mut right);
            }
        }
        let mut left = crate::widgets::toolbar_left(ui, rect, &right);
        // Buttons of a group sit close together; dividers separate the groups.
        left.spacing_mut().item_spacing.x = 2.;
        let (icon, label) = self.active_tool();
        let spacing = left.spacing().item_spacing.x;
        let tools_width = |ui: &mut egui::Ui, names: bool| {
            [
                "Mover (W)",
                "Girar (E)",
                "Escalar (R)",
                "Editar colisor (C)",
                "Editar pivô (P)",
            ]
            .iter()
            .map(|label| icons::width(ui, label, names) + spacing)
            .sum::<f32>()
                + 10.
        };
        // Tool names are the first thing to go: operations keep their labels longer.
        let operations = if modeling {
            self.topology_width(&mut left) + 9. + spacing
        } else {
            0.
        };
        let available = left.available_width();
        if names && available >= tools_width(&mut left, true) + operations {
            self.transform_controls(&mut left, true);
        } else if available >= tools_width(&mut left, false) {
            self.transform_controls(&mut left, false);
        } else {
            icons::menu_button(
                &mut left,
                icon,
                "Ferramentas",
                &format!(
                    "Ferramenta ativa: {label}. Mover/Girar/Escalar (W/E/R), colisor (C) e pivô (P)."
                ),
                false,
                |ui| {
                    self.transform_controls(ui, true);
                    self.spatial_value_controls(ui);
                },
            );
        }
        if modeling {
            crate::widgets::divider(&mut left);
            self.model_tools_controls(&mut left);
        }
        #[cfg(test)]
        {
            if self.tab == Tab::Studio {
                self.studio.header_bottom = ui.cursor().top();
            }
        }
    }
    /// View options; always an icon, at the right edge of the work area.
    pub(crate) fn visualization_button(&mut self, ui: &mut egui::Ui, runtime: bool) {
        icons::menu_button(
            ui,
            Icon::View,
            "Visualização",
            if runtime {
                "Visualização: depuração da instância do jogo, somente leitura. Alterações de edição exigem Parar e Jogar novamente."
            } else if self.tab == Tab::Studio && self.scene().kind == SceneKind::ThreeD {
                "Visualização: vistas e projeção, fundo do Estúdio, grade, encaixe, colisores, câmeras e seleção através."
            } else {
                "Visualização: grade, encaixe, colisores, câmeras e seleção através."
            },
            false,
            |ui| self.view_options(ui, runtime),
        );
    }
    pub(super) fn view_options(&mut self, ui: &mut egui::Ui, runtime: bool) {
        let studio_views =
            !runtime && self.tab == Tab::Studio && self.scene().kind == SceneKind::ThreeD;
        ui.set_min_width(if studio_views { VIEW_MENU_WIDTH } else { 240. });
        if !runtime {
            // Actions first: they stay visible when a short window scrolls the menu.
            const FRAME: &str = "Enquadrar seleção";
            const FRAME_TIP: &str = "Centraliza a câmera na peça ou hierarquia selecionada. Duplo clique na peça faz o mesmo.";
            const RESTORE: &str = "Restaurar vista";
            const RESTORE_TIP: &str = "Volta à câmera inicial de edição desta cena.";
            let (frame, restore) = ui
                .horizontal(|ui| {
                    if studio_views {
                        ui.spacing_mut().item_spacing.x = VIEW_ACTION_GAP;
                        let action = |label: &'static str| {
                            egui::Button::new(label)
                                .fill(crate::theme::BG_HEADER)
                                .corner_radius(4)
                                .min_size(VIEW_ACTION)
                        };
                        (
                            ui.add(action(FRAME)).on_hover_text(FRAME_TIP),
                            ui.add(action(RESTORE)).on_hover_text(RESTORE_TIP),
                        )
                    } else {
                        (
                            icons::button(ui, Icon::Frame, FRAME, FRAME_TIP, false, true),
                            ui.button(RESTORE).on_hover_text(RESTORE_TIP),
                        )
                    }
                })
                .inner;
            if frame.clicked() {
                self.frame_selection();
                ui.close();
            }
            if restore.clicked() {
                self.camera = CameraState::for_scene(self.scene());
                ui.close();
            }
            if studio_views {
                self.studio_view_options(ui);
            }
            crate::widgets::menu_label(ui, "Grade");
            if studio_views {
                ui.checkbox(&mut self.view.studio_grid, "Mostrar grade")
                    .on_hover_text(
                        "Desmarcada, a grade só aparece enquanto você move uma peça ou um componente. Ocultá-la não desativa o encaixe.",
                    );
            } else {
                ui.checkbox(&mut self.view.grid, "Mostrar grade")
                    .on_hover_text(
                        "A grade é somente uma referência visual; ocultá-la não desativa o encaixe.",
                    );
            }
            ui.checkbox(&mut self.view.snap_grid,"Encaixe na grade").on_hover_text("Arredonda movimento e ferramentas ao intervalo escolhido. Alt suspende o encaixe durante o gesto.");
            ui.add(
                egui::DragValue::new(&mut self.view.grid_size)
                    .range(0.01..=10.)
                    .speed(0.01)
                    .prefix("Intervalo ")
                    .suffix(" m"),
            );
        }
        crate::widgets::menu_label(ui, "Depuração");
        ui.checkbox(&mut self.view.debug,"Colisores").on_hover_text("Mostra as caixas reais usadas pela simulação. Na Cena, o colisor selecionado continua visível mesmo com a opção desligada; no Estúdio, ele só aparece com esta opção ou com a ferramenta Colisor.");
        ui.checkbox(
            &mut self.view.show_disabled_colliders,
            "Mostrar desativados",
        )
        .on_hover_text("Mostra caixas desativadas com traço atenuado, sem ativá-las na física.");
        if !runtime {
            if self.components_active() {
                crate::widgets::menu_label(ui, "Seleção");
                ui.checkbox(&mut self.modeling.selection.through,"Selecionar através (Shift+X)").on_hover_text("Inclui componentes ocultos em toda seleção retangular. Ctrl + arrasto ativa através somente naquele gesto, sem mudar esta preferência.");
            }
            if self.scene().kind == SceneKind::ThreeD {
                self.camera_display_menu(ui);
            }
        }
    }
    /// Projection, ready-made views and backdrop of the Studio's 3D view.
    fn studio_view_options(&mut self, ui: &mut egui::Ui) {
        crate::widgets::menu_label(ui, "Vista");
        let mut orthographic = self.camera.orthographic;
        if crate::widgets::segmented_columns(
            ui,
            &mut orthographic,
            &[(false, "Perspectiva"), (true, "Ortográfica")],
            VIEW_MENU_WIDTH,
        ) {
            self.camera.orthographic = orthographic;
        }
        let current = self.camera.current_view();
        for row in STUDIO_VIEWS.chunks(3) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                for &(view, label, shortcut, _) in row {
                    if view_button(ui, label, shortcut, current == Some(view)).clicked() {
                        self.camera.apply_view(view);
                    }
                }
            });
        }
        crate::widgets::menu_label(ui, "Fundo do Estúdio");
        crate::widgets::segmented_columns(
            ui,
            &mut self.view.studio_backdrop,
            &[
                (StudioBackdrop::Neutral, "Neutro"),
                (StudioBackdrop::Scene, "Céu da cena"),
            ],
            VIEW_MENU_WIDTH,
        );
    }
    pub(super) fn studio_view_shortcuts(&mut self, ctx: &egui::Context) {
        if self.tab != Tab::Studio || self.showing_game() || self.scene().kind != SceneKind::ThreeD
        {
            return;
        }
        match ctx.input(studio_view_key) {
            Some(ViewKey::View(view)) => self.camera.apply_view(view),
            Some(ViewKey::ToggleProjection) => self.camera.orthographic = !self.camera.orthographic,
            None => {}
        }
    }
    fn studio_3d(&self) -> bool {
        self.tab == Tab::Studio && self.scene().kind == SceneKind::ThreeD
    }
    /// Whether this frame's view draws the grid. The Studio's 3D stage stays clear of it, except
    /// while a move needs something to be measured against.
    pub(super) fn grid_shown(&self) -> bool {
        if !self.studio_3d() {
            return self.view.grid;
        }
        let object_moving =
            self.transform_ui.gizmo == Gizmo::Move && self.transform_ui.gizmo_drag.is_some();
        self.view.studio_grid || object_moving || self.mesh_move_dragging()
    }
    /// In the Studio a piece hides its own far edges, unless selection goes through it.
    pub(super) fn studio_box_is_solid(&self) -> bool {
        self.studio_3d() && !self.modeling.selection.through
    }
    /// The Studio's background and grid for this frame's render. 2D scenes keep theirs: the
    /// choice is offered for 3D scenes only.
    pub(super) fn studio_backdrop(&self) -> Option<oxy_render::BackgroundOverride> {
        (self.tab == Tab::Studio && self.scene().kind == SceneKind::ThreeD).then_some(
            match self.view.studio_backdrop {
                StudioBackdrop::Neutral => oxy_render::BackgroundOverride {
                    color: Some(crate::theme::STUDIO_STAGE),
                    grid: crate::theme::STUDIO_GRID,
                },
                StudioBackdrop::Scene => oxy_render::BackgroundOverride {
                    color: None,
                    grid: crate::theme::STUDIO_SKY_GRID,
                },
            },
        )
    }
    /// Projection and ready-made view of the Studio camera, for the status line.
    pub(super) fn view_state_hint(&self) -> String {
        view_state_text(self.camera.orthographic, self.camera.current_view())
    }
    /// Where the orientation disc sits in the viewport `rect`, when it shows.
    fn orientation_area(&self, rect: Rect) -> Option<Rect> {
        (self.tab == Tab::Studio
            && self.scene().kind == SceneKind::ThreeD
            && rect.width() >= ORIENTATION_MIN_VIEWPORT.x
            && rect.height() >= ORIENTATION_MIN_VIEWPORT.y)
            .then(|| {
                Rect::from_min_size(
                    Pos2::new(
                        rect.right() - ORIENTATION_MARGIN - ORIENTATION_SIZE,
                        rect.top() + ORIENTATION_MARGIN,
                    ),
                    Vec2::splat(ORIENTATION_SIZE),
                )
            })
    }
    /// Whether the viewport's tools may use the pointer at `p`: egui keeps the disc's clicks
    /// from the view under it, but the tools read the pointer straight from the input.
    pub(super) fn viewport_free_at(&self, rect: Rect, p: Pos2) -> bool {
        rect.contains(p)
            && !self
                .orientation_area(rect)
                .is_some_and(|area| on_orientation_disc(area, p))
    }
    /// The axes as the camera sees them. Drawn after everything else in the viewport, so it
    /// stays over the handles and is the topmost target; `interactive` is false under a dialog.
    pub(super) fn orientation_widget(&mut self, ui: &mut egui::Ui, rect: Rect, interactive: bool) {
        let Some(area) = self.orientation_area(rect) else {
            return;
        };
        let center = area.center();
        let painter = ui.painter_at(rect);
        painter.circle_filled(
            center,
            ORIENTATION_SIZE * 0.5,
            crate::theme::ORIENTATION_DISC,
        );
        let marks = orientation_marks(self.camera.view());
        for mark in marks.iter().filter(|mark| !mark.letter.is_empty()) {
            painter.line_segment(
                [center, center + mark.offset],
                egui::Stroke::new(2., mark.color),
            );
        }
        let id = ui.id().with("orientation_disc");
        // Only with the pointer on the circle: egui hits rectangles, and what sticks out of it
        // belongs to the view, as `viewport_free_at` tells the tools that read the pointer.
        let on_disc = ui
            .input(|i| i.pointer.latest_pos())
            .is_some_and(|p| on_orientation_disc(area, p));
        // The whole disc, so a press between the axes reaches nothing under it either.
        if interactive && on_disc {
            ui.interact(area, id, Sense::click_and_drag());
        }
        let mut chosen = None;
        for mark in &marks {
            let at = center + mark.offset;
            let main = !mark.letter.is_empty();
            let radius = if main { 9. } else { 6. };
            let hovered = interactive && {
                let target = Rect::from_center_size(at, Vec2::splat(radius * 2. + 2.));
                icons::register_qa(ui, mark.name, target);
                on_disc && {
                    let response = ui
                        .interact(target, id.with(mark.view), Sense::click())
                        .on_hover_text(mark.name)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, mark.name)
                    });
                    if response.clicked() {
                        chosen = Some(mark.view);
                    }
                    response.hovered()
                }
            };
            if main {
                painter.circle_filled(at, radius, mark.color);
                painter.text(
                    at,
                    egui::Align2::CENTER_CENTER,
                    mark.letter,
                    crate::theme::medium(10.5),
                    crate::theme::ORIENTATION_INK,
                );
            } else {
                painter.circle_stroke(at, radius - 0.75, egui::Stroke::new(1.5, mark.color));
            }
            if hovered {
                painter.circle_stroke(at, radius + 1., egui::Stroke::new(1., Color32::WHITE));
            }
        }
        if let Some(view) = chosen {
            self.camera.apply_view(view);
        }
    }
    fn spatial_value_controls(&mut self, ui: &mut egui::Ui) {
        if self.spatial.mode == Tool::Pivot {
            ui.label("Mover pivô sem mover a peça")
                .on_hover_text("A compensação preserva a montagem e os colisores na pose-base.");
            if ui.button("Centralizar na peça").clicked() {
                self.center_pivot(false);
            }
            if ui.button("Centralizar no conjunto").clicked() {
                self.center_pivot(true);
            }
        }
        if self.spatial.base_pose {
            ui.label("Editando a pose-base")
                .on_hover_text("W/E/R ou Esc retorna ao contexto da animação.");
        }
        if let Some(id) = self.selected.clone()
            && let Some(entity) = self.scene().entity(&id).cloned()
        {
            if self.spatial.mode == Tool::Pivot {
                let mut pivot = entity.transform.pivot;
                vector3(ui, "Pivô — ponto de giro", &mut pivot, 0.05, false);
                if pivot != entity.transform.pivot
                    && let Err(error) =
                        oxy_core::spatial::move_pivot(self.scene_mut(), &id, Vec3::from(pivot))
                {
                    self.log(error);
                    self.notice_last(false);
                }
            } else if self.spatial.mode == Tool::Collider
                && let Some(mut collider) = entity.collider.clone()
            {
                vector3(ui, "Tamanho da caixa", &mut collider.size, 0.05, true);
                vector3(ui, "Deslocamento", &mut collider.offset, 0.05, false);
                if Some(&collider) != entity.collider.as_ref() {
                    let mut candidate = self.scene().clone();
                    candidate.entity_mut(&id).unwrap().collider = Some(collider);
                    match oxy_core::spatial::collider_bounds(&candidate, &id) {
                        Ok(_) => *self.scene_mut() = candidate,
                        Err(e) => self.log(e),
                    }
                }
            }
        }
    }
}

/// What this frame's keys ask of the Studio camera.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ViewKey {
    View(CameraView),
    ToggleProjection,
}

/// Alt+1 to Alt+6 pick a ready-made view and Alt+0 toggles the projection. Plain digits are the
/// selection modes. With NumLock on the numeric keypad reaches egui as the same keys.
fn studio_view_key(input: &egui::InputState) -> Option<ViewKey> {
    if input.modifiers != egui::Modifiers::ALT {
        return None;
    }
    STUDIO_VIEWS
        .iter()
        .find(|(_, _, _, key)| input.key_pressed(*key))
        .map(|(view, ..)| ViewKey::View(*view))
        .or_else(|| {
            crate::widgets::pressed_once(input, egui::Key::Num0)
                .then_some(ViewKey::ToggleProjection)
        })
}

/// The status line's words for a projection and a ready-made view.
fn view_state_text(orthographic: bool, current: Option<CameraView>) -> String {
    let projection = if orthographic {
        "Ortográfica"
    } else {
        "Perspectiva"
    };
    match current.and_then(|current| STUDIO_VIEWS.iter().find(|(view, ..)| *view == current)) {
        Some((_, name, ..)) => format!("{projection} · {name} · Alt+0 alterna a projeção"),
        None => format!("{projection} · Alt+0 alterna a projeção"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a key press asks of the camera; `held` looks at the frame after it, while it repeats.
    fn view_key(key: egui::Key, modifiers: egui::Modifiers, held: bool) -> Option<ViewKey> {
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
            let _ = ctx.run(input, |ctx| result = Some(ctx.input(studio_view_key)));
        }
        result.unwrap()
    }

    #[test]
    fn alt_and_a_digit_pick_the_view_and_alt_zero_the_projection() {
        use egui::{Key, Modifiers};
        for (view, _, _, key) in STUDIO_VIEWS {
            assert_eq!(
                view_key(key, Modifiers::ALT, false),
                Some(ViewKey::View(view))
            );
            // Plain digits are the selection modes.
            assert_eq!(view_key(key, Modifiers::NONE, false), None);
            assert_eq!(
                view_key(key, Modifiers::ALT | Modifiers::SHIFT, false),
                None
            );
        }
        assert_eq!(
            view_key(Key::Num0, Modifiers::ALT, false),
            Some(ViewKey::ToggleProjection)
        );
        assert_eq!(view_key(Key::Num0, Modifiers::NONE, false), None);
        // Held down, the projection must not flicker.
        assert_eq!(view_key(Key::Num0, Modifiers::ALT, true), None);
    }

    #[test]
    fn the_status_names_the_projection_and_the_view() {
        assert_eq!(
            view_state_text(true, Some(CameraView::Front)),
            "Ortográfica · Frente · Alt+0 alterna a projeção"
        );
        assert_eq!(
            view_state_text(false, Some(CameraView::Bottom)),
            "Perspectiva · Base · Alt+0 alterna a projeção"
        );
        assert_eq!(
            view_state_text(true, None),
            "Ortográfica · Alt+0 alterna a projeção"
        );
    }

    #[test]
    fn the_studio_opens_on_the_neutral_stage() {
        assert_eq!(
            ViewOptions::default().studio_backdrop,
            StudioBackdrop::Neutral
        );
        assert!(!ViewOptions::default().studio_grid);
    }

    fn camera() -> CameraState {
        CameraState::for_scene(&Scene::new("Vista", SceneKind::ThreeD))
    }
    fn mark(marks: &[OrientationMark], view: CameraView) -> &OrientationMark {
        marks.iter().find(|m| m.view == view).unwrap()
    }

    #[test]
    fn the_nearest_end_of_an_axis_comes_last_and_takes_the_click() {
        let mut camera = camera();
        camera.apply_view(CameraView::Front);
        let marks = orientation_marks(camera.view());
        assert_eq!(marks.len(), 6);
        // Facing the piece from +Z: Z points at the eye, -Z away from it, both in the middle.
        assert_eq!(marks.first().unwrap().view, CameraView::Back);
        assert_eq!(marks.last().unwrap().view, CameraView::Front);
        assert!(mark(&marks, CameraView::Front).offset.length() < 1e-3);
        // +X to the right and +Y up, as the board draws it.
        assert!((mark(&marks, CameraView::Right).offset - Vec2::new(29., 0.)).length() < 1e-3);
        assert!((mark(&marks, CameraView::Top).offset - Vec2::new(0., -29.)).length() < 1e-3);
        assert!((mark(&marks, CameraView::Left).offset + Vec2::new(29., 0.)).length() < 1e-3);
    }

    #[test]
    fn the_axes_follow_the_camera_and_stay_on_the_disc() {
        let mut camera = camera();
        let before = orientation_marks(camera.view());
        camera.orbit([60., 40.]);
        let after = orientation_marks(camera.view());
        for view in CameraView::ALL {
            assert!(mark(&before, view).offset != mark(&after, view).offset);
            let radius = mark(&after, view).offset.length();
            assert!(radius <= ORIENTATION_REACH + 1e-3, "{view:?}");
        }
        // The dots fit inside the disc however the camera turns.
        const { assert!(ORIENTATION_REACH + 9. < ORIENTATION_SIZE * 0.5) };
    }

    #[test]
    fn the_disc_takes_its_circle_and_leaves_the_corners_of_its_square() {
        let area = Rect::from_min_size(Pos2::new(100., 50.), Vec2::splat(ORIENTATION_SIZE));
        assert!(on_orientation_disc(area, area.center()));
        // Where the circle ends, on the sides and on the diagonal.
        assert!(on_orientation_disc(
            area,
            area.center() + Vec2::new(40.9, 0.)
        ));
        assert!(on_orientation_disc(area, area.center() + Vec2::splat(28.9)));
        for corner in [
            area.left_top(),
            area.right_top(),
            area.left_bottom(),
            area.right_bottom(),
        ] {
            assert!(!on_orientation_disc(area, corner));
        }
        assert!(!on_orientation_disc(
            area,
            area.center() + Vec2::splat(29.1)
        ));
    }

    #[test]
    fn each_axis_leads_to_the_side_it_points_at() {
        for (axis, view, ..) in ORIENTATION_AXES {
            let mut camera = camera();
            camera.apply_view(view);
            assert!(
                camera.forward().abs_diff_eq(-axis, 1e-5),
                "{view:?}: {}",
                camera.forward()
            );
        }
    }

    #[test]
    fn the_view_table_covers_each_view_once_with_its_own_key() {
        let views: std::collections::HashSet<_> = STUDIO_VIEWS.iter().map(|v| v.0).collect();
        let keys: std::collections::HashSet<_> = STUDIO_VIEWS.iter().map(|v| v.3).collect();
        assert_eq!(views.len(), CameraView::ALL.len());
        assert_eq!(keys.len(), CameraView::ALL.len());
    }
}
