//! Shared, non-wrapping viewport controls. Layout never changes the simulation or document.
use super::*;
use crate::icons::{self, Icon};
use oxy_render::{CameraView, Display, DisplayMode};

/// The Studio's ready-made views: name, shortcut as drawn and its key, Alt being the modifier.
const STUDIO_VIEWS: [(CameraView, &str, &str, egui::Key); 6] = [
    (CameraView::Front, "Frente", "Alt+1", egui::Key::Num1),
    (CameraView::Back, "Trás", "Alt+2", egui::Key::Num2),
    (CameraView::Right, "Direita", "Alt+3", egui::Key::Num3),
    (CameraView::Left, "Esquerda", "Alt+4", egui::Key::Num4),
    (CameraView::Top, "Topo", "Alt+5", egui::Key::Num5),
    (CameraView::Bottom, "Base", "Alt+6", egui::Key::Num6),
];
/// The Studio's display modes, in the order of the menu, with their names.
const STUDIO_DISPLAYS: [(DisplayMode, &str); 3] = [
    (DisplayMode::Textured, "Textura"),
    (DisplayMode::Solid, "Sólido"),
    (DisplayMode::Wireframe, "Aramado"),
];
/// Height of the three display buttons: low, so the choice does not weigh as much as a view.
const DISPLAY_BUTTON: f32 = 26.;
/// Side of the reference picture in its row of the menu.
const REFERENCE_THUMBNAIL: f32 = 34.;
const VIEW_BUTTON: Vec2 = Vec2::new(82., 40.);
/// Width of the view menu in the Studio: three view buttons and the gaps between them.
pub(super) const VIEW_MENU_WIDTH: f32 = VIEW_BUTTON.x * 3. + 8.;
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

/// The id of one end of the axes on the disc `disc`. Not `disc.with(view)`: egui names the
/// disc's tooltip `disc.with(0usize)`, which hashes like `disc.with(CameraView::Front)`, and the
/// same id in the tooltip layer and the viewport stopped a debug build when the tooltip was up.
fn orientation_mark_id(disc: egui::Id, view: CameraView) -> egui::Id {
    disc.with("orientation_mark").with(view)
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

/// The name of a ready-made view, as the menu, the status line and the cards write it.
pub(super) fn view_name(view: CameraView) -> &'static str {
    STUDIO_VIEWS
        .iter()
        .find(|(listed, ..)| *listed == view)
        .map_or("", |(_, name, ..)| name)
}

/// The shortcut of a ready-made view, as drawn: "Alt+1".
pub(super) fn view_shortcut(view: CameraView) -> &'static str {
    STUDIO_VIEWS
        .iter()
        .find(|(listed, ..)| *listed == view)
        .map_or("", |(_, _, shortcut, _)| shortcut)
}

/// How this frame's view draws the pieces: the Studio's choice in its 3D view (`studio_3d`),
/// and as the game does in the Scene, in the game and everywhere else.
fn display_for(studio_3d: bool, view: &ViewOptions) -> Display {
    if studio_3d {
        Display {
            mode: view.studio_display,
            edges: view.studio_edges,
        }
    } else {
        Display::default()
    }
}

/// A hint under a group of the view menu, wrapped at the width of the menu: left to itself it
/// would take the widest the popup allows and stretch the menu.
fn menu_hint(ui: &mut egui::Ui, text: &str) {
    // A menu justifies what it lays out, and a justified paragraph spreads its words apart.
    ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
        ui.set_max_width(VIEW_MENU_WIDTH);
        crate::widgets::hint(ui, text);
    });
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
                // Their names go first where the row is short: the tools keep theirs longer.
                self.onion_toggles(&mut right, rect.width() >= 640.);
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
                "Visualização: vistas e projeção, exibição, fundo do Estúdio, imagem de referência, grade, encaixe, colisores, câmeras e seleção através."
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
    /// Projection, ready-made views, display mode, backdrop and reference picture of the
    /// Studio's 3D view.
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
        self.display_options(ui);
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
        self.reference_options(ui);
    }
    /// How the Studio draws the pieces: with their painting, without it or as their edges.
    fn display_options(&mut self, ui: &mut egui::Ui) {
        crate::widgets::menu_label(ui, "Exibição");
        crate::widgets::segmented_columns_sized(
            ui,
            &mut self.view.studio_display,
            &STUDIO_DISPLAYS,
            &[],
            VIEW_MENU_WIDTH,
            DISPLAY_BUTTON,
        );
        // Aramado is its edges: the box shows them on and stays as the person left it.
        let locked = self.view.studio_display == DisplayMode::Wireframe;
        let mut edges = display_for(true, &self.view).shows_edges();
        ui.add_enabled(
            !locked,
            egui::Checkbox::new(&mut edges, "Arestas sobre a peça"),
        )
        .on_hover_text("Desenha as arestas da malha sobre a peça, ocultas onde a peça as esconde.")
        .on_disabled_hover_text("O Aramado sempre mostra as arestas.");
        if !locked {
            self.view.studio_edges = edges;
        }
        menu_hint(
            ui,
            "Sólido mostra a forma sem a pintura. Aramado mostra só as arestas. Vale só no Estúdio e não muda o jogo.",
        );
    }
    /// The picture of the ready-made view the camera is in: choosing one, or showing, fading,
    /// changing and removing the one it has.
    fn reference_options(&mut self, ui: &mut egui::Ui) {
        const CHOOSE: &str = "Escolher imagem…";
        const CHANGE: &str = "Trocar imagem…";
        const REMOVE: &str = "Remover";
        crate::widgets::menu_label(ui, "Imagem de referência");
        let button = |label: &'static str, width: f32| {
            egui::Button::new(label)
                .fill(crate::theme::BG_HEADER)
                .corner_radius(4)
                .min_size(Vec2::new(width, VIEW_ACTION.y))
        };
        let Some(view) = self.camera.current_view() else {
            // In a row of its own: straight in the menu it would stretch to the menu's width.
            ui.horizontal(|ui| ui.add_enabled(false, button(CHOOSE, VIEW_MENU_WIDTH)));
            menu_hint(
                ui,
                "Uma imagem de referência pertence a uma vista pronta. Escolha uma vista primeiro.",
            );
            return;
        };
        let name = view_name(view);
        let (mut choose, mut remove) = (false, false);
        if let Some(reference) = self.view.references.get_mut(view) {
            ui.allocate_ui_with_layout(
                Vec2::new(VIEW_MENU_WIDTH, REFERENCE_THUMBNAIL),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    // The menu may be wider than its sections: the row ends where they do.
                    ui.set_max_width(VIEW_MENU_WIDTH);
                    reference.draw_thumbnail(ui, REFERENCE_THUMBNAIL);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.checkbox(&mut reference.visible, "Mostrar")
                            .on_hover_text("Mostra ou oculta a imagem sem tirá-la da vista.");
                        // What is left between the picture and the box: a long name is cut.
                        ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                            ui.spacing_mut().item_spacing.y = 1.;
                            ui.add(egui::Label::new(reference.name.as_str()).truncate())
                                .on_hover_text(reference.name.as_str());
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!("aparece na vista {name}"))
                                        .size(12.)
                                        .color(crate::theme::TEXT_MUTED),
                                )
                                .truncate(),
                            );
                        });
                    });
                },
            );
            ui.horizontal(|ui| {
                const VALUE: f32 = 34.;
                let label =
                    ui.label(egui::RichText::new("Opacidade").color(crate::theme::TEXT_MUTED));
                let gap = ui.spacing().item_spacing.x;
                ui.spacing_mut().slider_width =
                    (VIEW_MENU_WIDTH - label.rect.width() - VALUE - 2. * gap).max(60.);
                let slider = ui.add(
                    egui::Slider::new(
                        &mut reference.opacity,
                        super::reference_image::OPACITY_RANGE,
                    )
                    .step_by(super::reference_image::OPACITY_STEP)
                    .show_value(false),
                );
                icons::register_qa(ui, "Opacidade da imagem de referência", slider.rect);
                ui.add_sized(
                    [VALUE, slider.rect.height()],
                    egui::Label::new(
                        egui::RichText::new(format!("{}%", reference.opacity))
                            .font(egui::FontId::monospace(11.)),
                    ),
                );
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = VIEW_ACTION_GAP;
                choose = ui
                    .add(button(CHANGE, VIEW_ACTION.x))
                    .on_hover_text(
                        "Escolhe outro PNG para esta vista, posto de novo em volta da peça.",
                    )
                    .clicked();
                remove = ui
                    .add(button(REMOVE, VIEW_ACTION.x))
                    .on_hover_text("Tira a imagem desta vista. O arquivo não é alterado.")
                    .clicked();
            });
        } else {
            choose = ui
                .horizontal(|ui| ui.add(button(CHOOSE, VIEW_MENU_WIDTH)))
                .inner
                .on_hover_text(
                    "Escolhe um PNG para desenhar atrás da peça, em volta dela, nesta vista.",
                )
                .clicked();
            menu_hint(ui, &format!("Vai aparecer na vista {name}."));
        }
        menu_hint(
            ui,
            "Uma imagem por vista pronta, atrás da peça. Fica no Estúdio: não entra no jogo nem na exportação.",
        );
        if choose {
            ui.close();
            self.choose_reference_image(view);
        }
        if remove {
            self.remove_reference_image(view);
        }
    }
    pub(super) fn studio_view_shortcuts(&mut self, ctx: &egui::Context) {
        if self.tab != Tab::Studio || self.playing() || self.scene().kind != SceneKind::ThreeD {
            return;
        }
        match ctx.input(studio_view_key) {
            Some(ViewKey::View(view)) => self.camera.apply_view(view),
            Some(ViewKey::ToggleProjection) => self.camera.orthographic = !self.camera.orthographic,
            None => {}
        }
    }
    pub(super) fn studio_3d(&self) -> bool {
        self.tab == Tab::Studio && self.scene().kind == SceneKind::ThreeD
    }
    /// How this frame's render draws the pieces, set only around it as the backdrop is.
    pub(super) fn studio_display(&self) -> Display {
        display_for(self.studio_3d(), &self.view)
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
                StudioBackdrop::Neutral => oxy_render::STUDIO_NEUTRAL,
                StudioBackdrop::Scene => oxy_render::BackgroundOverride {
                    color: None,
                    grid: crate::theme::STUDIO_SKY_GRID,
                },
            },
        )
    }
    /// Projection, ready-made view and display mode of the Studio's view, for the status line.
    pub(super) fn view_state_hint(&self) -> String {
        view_state_text(
            self.camera.orthographic,
            self.camera.current_view(),
            self.view.studio_display,
        )
    }
    /// Where the orientation disc sits in the viewport `rect`, when it shows.
    pub(super) fn orientation_area(&self, rect: Rect) -> Option<Rect> {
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
        // The whole disc, so a press between the axes reaches nothing under it either. A drag
        // that starts on it turns the camera, and goes on when the pointer leaves the circle.
        let mut turned = Vec2::ZERO;
        if interactive && (on_disc || ui.ctx().is_being_dragged(id)) {
            let disc = ui
                .interact(area, id, Sense::click_and_drag())
                .on_hover_text("Arraste para girar a câmera; clique numa ponta para ir à vista.");
            turned += disc.drag_delta();
        }
        let mut chosen = None;
        for mark in &marks {
            let at = center + mark.offset;
            let main = !mark.letter.is_empty();
            let radius = if main { 9. } else { 6. };
            let hovered = interactive && {
                let target = Rect::from_center_size(at, Vec2::splat(radius * 2. + 2.));
                icons::register_qa(ui, mark.name, target);
                let mark_id = orientation_mark_id(id, mark.view);
                (on_disc || ui.ctx().is_being_dragged(mark_id)) && {
                    let response = ui
                        .interact(target, mark_id, Sense::click_and_drag())
                        .on_hover_text(mark.name)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, mark.name)
                    });
                    if response.clicked() {
                        chosen = Some(mark.view);
                    }
                    // A drag may start on an end as well as between them.
                    turned += response.drag_delta();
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
        } else if turned != Vec2::ZERO {
            self.camera.orbit([turned.x, turned.y]);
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

/// The status line's words for a projection, a ready-made view and a display mode. Textura is
/// what is always there, so only the other modes are named.
fn view_state_text(
    orthographic: bool,
    current: Option<CameraView>,
    display: DisplayMode,
) -> String {
    let projection = if orthographic {
        "Ortográfica"
    } else {
        "Perspectiva"
    };
    let view = current.map(view_name);
    let mode = STUDIO_DISPLAYS
        .iter()
        .find(|(mode, _)| *mode == display && display != DisplayMode::Textured)
        .map(|(_, name)| *name);
    [Some(projection), view, mode]
        .into_iter()
        .flatten()
        .chain(["Alt+0 alterna a projeção"])
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_end_of_the_axes_shares_an_id_with_the_tooltip_of_the_disc() {
        let disc = egui::Id::new("viewport").with("orientation_disc");
        // The old id of an end: Frente matched the disc's first tooltip.
        assert_eq!(
            disc.with(CameraView::Front),
            egui::Tooltip::tooltip_id(disc, 0)
        );
        let mut ids = std::collections::HashSet::new();
        for view in CameraView::ALL {
            let mark = orientation_mark_id(disc, view);
            assert!(ids.insert(mark), "{view:?} repeats an id");
            for count in 0..8 {
                assert_ne!(mark, egui::Tooltip::tooltip_id(disc, count), "{view:?}");
                assert_ne!(mark, disc, "{view:?}");
            }
        }
    }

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
            view_state_text(true, Some(CameraView::Front), DisplayMode::Textured),
            "Ortográfica · Frente · Alt+0 alterna a projeção"
        );
        assert_eq!(
            view_state_text(false, Some(CameraView::Bottom), DisplayMode::Textured),
            "Perspectiva · Base · Alt+0 alterna a projeção"
        );
        assert_eq!(
            view_state_text(true, None, DisplayMode::Textured),
            "Ortográfica · Alt+0 alterna a projeção"
        );
    }

    #[test]
    fn the_status_names_a_display_mode_other_than_textura_after_the_view() {
        assert_eq!(
            view_state_text(true, Some(CameraView::Front), DisplayMode::Solid),
            "Ortográfica · Frente · Sólido · Alt+0 alterna a projeção"
        );
        assert_eq!(
            view_state_text(false, Some(CameraView::Top), DisplayMode::Wireframe),
            "Perspectiva · Topo · Aramado · Alt+0 alterna a projeção"
        );
        // Outside a ready-made view the mode comes after the projection.
        assert_eq!(
            view_state_text(false, None, DisplayMode::Solid),
            "Perspectiva · Sólido · Alt+0 alterna a projeção"
        );
        for (view, name, ..) in STUDIO_VIEWS {
            assert_eq!(view_name(view), name);
            assert_eq!(
                view_state_text(true, Some(view), DisplayMode::Wireframe),
                format!("Ortográfica · {name} · Aramado · Alt+0 alterna a projeção")
            );
        }
    }

    #[test]
    fn the_studio_opens_on_textura_with_no_edges_and_no_reference() {
        let view = ViewOptions::default();
        assert_eq!(view.studio_display, DisplayMode::Textured);
        assert!(!view.studio_edges);
        assert_eq!(display_for(true, &view), Display::default());
        for view in CameraView::ALL {
            assert!(ViewOptions::default().references.get(view).is_none());
        }
        // The menu lists the three modes once, Textura first.
        let modes: Vec<_> = STUDIO_DISPLAYS.iter().map(|(mode, _)| *mode).collect();
        assert_eq!(
            modes,
            [
                DisplayMode::Textured,
                DisplayMode::Solid,
                DisplayMode::Wireframe
            ]
        );
        assert_eq!(
            STUDIO_DISPLAYS.map(|(_, name)| name),
            ["Textura", "Sólido", "Aramado"]
        );
    }

    #[test]
    fn aramado_shows_the_edges_and_keeps_the_choice_for_the_other_modes() {
        let mut view = ViewOptions::default();
        for mode in [DisplayMode::Textured, DisplayMode::Solid] {
            view.studio_display = mode;
            view.studio_edges = false;
            assert!(!display_for(true, &view).shows_edges());
            view.studio_edges = true;
            assert!(display_for(true, &view).shows_edges());
            assert!(display_for(true, &view).fills());
        }
        // Aramado draws its edges with the box unmarked, and leaves the box as it was.
        view.studio_display = DisplayMode::Wireframe;
        view.studio_edges = false;
        let wire = display_for(true, &view);
        assert!(wire.shows_edges() && !wire.fills());
        assert!(!view.studio_edges);
        view.studio_display = DisplayMode::Solid;
        assert!(!display_for(true, &view).shows_edges());
    }

    #[test]
    fn the_row_of_a_reference_picture_fits_the_longest_view_name() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut widest = 0f32;
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let gap = ui.spacing().item_spacing.x;
                let mut shown = true;
                let check = ui.checkbox(&mut shown, "Mostrar").rect.width();
                for (_, name, ..) in STUDIO_VIEWS {
                    // The line under the file's name, in the size the menu writes it.
                    let line = ui
                        .painter()
                        .layout_no_wrap(
                            format!("aparece na vista {name}"),
                            egui::FontId::proportional(12.),
                            Color32::WHITE,
                        )
                        .size()
                        .x;
                    widest = widest.max(REFERENCE_THUMBNAIL + gap + line + gap + check);
                }
            });
        });
        assert!(widest > 200. && widest <= VIEW_MENU_WIDTH, "{widest}");
    }

    #[test]
    fn the_display_mode_stays_in_the_studio() {
        let mut view = ViewOptions::default();
        for mode in [DisplayMode::Solid, DisplayMode::Wireframe] {
            view.studio_display = mode;
            view.studio_edges = true;
            assert_eq!(display_for(true, &view), Display { mode, edges: true });
            // The Scene, a 2D scene and the game draw the pieces as the game does.
            assert_eq!(display_for(false, &view), Display::default());
        }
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
