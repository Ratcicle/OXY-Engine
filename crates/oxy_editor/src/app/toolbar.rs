//! Shell bars: the single top bar (project, modes, play test) and the status bar.
use super::*;
use crate::icons::{self, Icon};
use crate::theme;
use crate::widgets;
use egui::{Align, Layout, RichText, UiBuilder};

/// The Pausado chip's tooltip when the test paused because the window lost the focus.
const FOCUS_PAUSE: &str = "Pausado porque a OXY perdeu o foco. Para seguir jogando enquanto usa \
    outra janela, ligue em Preferências do editor › Teste.";

const MODES: [(Tab, &str); 2] = [(Tab::Scene, "Cena"), (Tab::Studio, "Estúdio")];

/// The texts of the save status beside its dot.
const SAVE_STATUSES: [&str; 3] = ["Não salvo", "Sem arquivo", "Salvo"];

/// The least room worth giving the project's name: under it only the ellipsis would show.
const NAME_ROOM: f32 = 24.;

/// What the left side of the top bar shows after the Projeto menu, in the room it has before
/// the mode switch in the middle.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LeftFit {
    /// The room for the project's name, cut short to it; none when it has to give way.
    name: Option<f32>,
    /// Whether the save status is written beside its dot. Without room for it the dot alone
    /// tells it, with the text in its tooltip, as in the compact layout.
    status_label: bool,
}

/// What fits in `available` points after the Projeto menu: undo, redo and the dot of the save
/// status always stay; the name is cut short first and then goes; the text of the status goes
/// last. `status` is the width of the text shown now and `widest` that of the widest one, so
/// the text does not come and go as the project is edited and saved; `spacing` is the gap
/// between two items.
fn left_fit(available: f32, status: f32, widest: f32, spacing: f32) -> LeftFit {
    // The gap, undo, redo and the dot, with the two gaps between them.
    let fixed = 4. + 28. + 28. + 14. + 2. * spacing;
    let status_label = available >= fixed + spacing + widest;
    // The name's own gap, and one to spare before the mode switch.
    let name = available - fixed - spacing - status - 2. * spacing;
    LeftFit {
        name: (status_label && name >= NAME_ROOM).then_some(name),
        status_label,
    }
}

impl Editor {
    pub(crate) fn compact_layout(ctx: &egui::Context) -> bool {
        ctx.content_rect().width() < 800. || ctx.content_rect().height() < 490.
    }
    /// Changes the work mode. The Studio waits for Parar.
    pub(crate) fn switch_tab(&mut self, tab: Tab) {
        if tab == self.tab {
            return;
        }
        if self.playing() && tab == Tab::Studio {
            self.warn("Pare o teste para editar no Estúdio.");
            return;
        }
        self.set_tab(tab);
        self.cancel_camera_drag();
        self.set_spatial_tool(Tool::Object);
        self.spatial.fit = None;
    }
    fn mode_switch(&mut self, ui: &mut egui::Ui) {
        let mut tab = self.tab;
        if widgets::segmented(ui, &mut tab, &MODES) {
            self.switch_tab(tab);
        }
    }
    fn mode_switch_width(ui: &egui::Ui) -> f32 {
        let padding = ui.spacing().button_padding.x * 2.;
        let text: f32 = MODES
            .iter()
            .map(|(_, label)| {
                ui.painter()
                    .layout_no_wrap(
                        (*label).into(),
                        egui::TextStyle::Button.resolve(ui.style()),
                        Color32::WHITE,
                    )
                    .size()
                    .x
                    + padding
            })
            .sum();
        text + 2. * (MODES.len() as f32 - 1.) + 10.
    }
    fn project_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.menu_button("Projeto", |ui| {
            if self.play.capture {
                self.pause();
                oxy_render::input::release_cursor(ctx);
            }
            if ui.button("Novo projeto").clicked() {
                self.new_project_dialog();
                ui.close();
            }
            if ui.button("Abrir projeto…").clicked() {
                self.pause();
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Projeto OXY", &["json"])
                    .pick_file()
                {
                    self.transition(Transition::Open(path));
                }
                ui.close();
            }
            if ui.button("Salvar   Ctrl+S").clicked() {
                self.save_requested = true;
                ui.close();
            }
            if ui.button("Exportar jogo…").clicked() {
                ui.close();
                self.open_export();
            }
            ui.separator();
            if ui.button("Ações de entrada…").clicked() {
                self.open_input_actions();
                ui.close();
            }
            if ui.button("Variáveis do jogo…").clicked() {
                self.open_variables();
                ui.close();
            }
            ui.separator();
            if ui.button("Importar PNG…").clicked() {
                self.import(AssetKind::Texture);
                ui.close();
            }
            if ui.button("Importar WAV…").clicked() {
                self.import(AssetKind::Audio);
                ui.close();
            }
            self.trash_menu_item(ui);
            ui.separator();
            if ui.button("Tela inicial").clicked() {
                self.pause();
                self.transition(Transition::Home);
                ui.close();
            }
        });
    }
    fn save_status(&self) -> (&'static str, Color32) {
        if self.dirty() {
            (SAVE_STATUSES[0], theme::WARNING)
        } else if self.path.is_none() {
            (SAVE_STATUSES[1], theme::TEXT_MUTED)
        } else {
            (SAVE_STATUSES[2], theme::SUCCESS)
        }
    }
    fn toolbar_left(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, compact: bool) {
        ui.add_space(4.);
        let (mark, _) = ui.allocate_exact_size(Vec2::splat(20.), Sense::hover());
        ui.painter().circle_stroke(
            mark.center(),
            7.,
            egui::Stroke::new(2.2, theme::ACCENT_BRIGHT),
        );
        ui.painter()
            .circle_filled(mark.center(), 2.4, theme::ACCENT_BRIGHT);
        ui.label(RichText::new("OXY").strong().size(14.));
        ui.add_space(6.);
        self.project_menu(ui, ctx);
        // The name gives way first: what follows it (undo, redo and the save status) keeps its
        // room before the mode switch in the middle. Where even the text of the status would
        // slide under the switch, its dot alone stays.
        let fit = if compact {
            LeftFit {
                name: None,
                status_label: false,
            }
        } else {
            let width = |text: &str| {
                ui.painter()
                    .layout_no_wrap(
                        text.to_owned(),
                        egui::FontId::proportional(12.),
                        Color32::WHITE,
                    )
                    .size()
                    .x
            };
            let (status, _) = self.save_status();
            left_fit(
                ui.max_rect().right() - ui.cursor().left(),
                width(status),
                SAVE_STATUSES.into_iter().map(width).fold(0., f32::max),
                ui.spacing().item_spacing.x,
            )
        };
        if let Some(room) = fit.name {
            ui.scope(|ui| {
                ui.set_max_width(room);
                ui.add(
                    egui::Label::new(
                        RichText::new(&self.state.project.name).color(theme::TEXT_MUTED),
                    )
                    .truncate(),
                );
            });
        }
        ui.add_space(4.);
        let undoes = self.history.can_undo() || self.paint_piece_floats();
        ui.add_enabled_ui(undoes, |ui| {
            if icons::small(ui, Icon::Undo, "Desfazer", 28.).clicked() {
                self.undo(false);
            }
        });
        ui.add_enabled_ui(self.history.can_redo(), |ui| {
            if icons::small(ui, Icon::Redo, "Refazer", 28.).clicked() {
                self.undo(true);
            }
        });
        let (status, color) = self.save_status();
        let (dot, response) = ui.allocate_exact_size(Vec2::splat(14.), Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.5, color);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), status)
        });
        if fit.status_label {
            ui.label(RichText::new(status).size(12.).color(color))
                .on_hover_text("Salvar: Ctrl+S");
        } else {
            response.on_hover_text(format!("{status} · Salvar: Ctrl+S"));
        }
        if compact {
            ui.add_space(6.);
            self.mode_switch(ui);
        }
    }
    fn toolbar_right(&mut self, ui: &mut egui::Ui, compact: bool) {
        ui.add_space(4.);
        icons::menu_button(ui, Icon::Help, "Ajuda", "Ajuda e Guia (F1)", false, |ui| {
            if ui.button("Guia").clicked() {
                self.open_guide("");
                ui.close();
            }
        });
        ui.add_space(4.);
        let Some((paused, game_paused)) = self
            .play
            .runtime
            .as_ref()
            .map(|r| (r.paused, r.game_paused()))
        else {
            // No tooltip: after Stop the pointer rests here, and an idle editor must not repaint.
            if widgets::icon_text_button(ui, Icon::Play, "Jogar", true, false).clicked() {
                self.start();
            }
            return;
        };
        if widgets::icon_text_button(ui, Icon::Stop, "Parar", false, compact).clicked() {
            self.stop();
        }
        let (icon, label) = if paused {
            (Icon::Play, "Retomar")
        } else {
            (Icon::Pause, "Pausar")
        };
        if widgets::icon_text_button(ui, icon, label, false, compact).clicked() {
            if paused {
                self.resume_for(Driver::Person);
            } else {
                self.pause();
            }
        }
        let agent = self.play.driver == Driver::Agent;
        if agent
            && widgets::primary_button(ui, "Assumir", true)
                .on_hover_text("Assumir o teste: o mouse e o teclado passam a controlar o jogo")
                .clicked()
        {
            self.resume_for(Driver::Person);
        }
        self.visualization_button(ui, true);
        if !compact {
            // Painted at the buttons' exact height; a Frame would stretch to the bar. The test's
            // pause wins over the game's: Retomar returns to the game's menu. A test an agent
            // plays says so while it runs, and so does one going on without the focus.
            let (text, fill, border, color) = if paused {
                (
                    "Pausado",
                    theme::BG_RAISED,
                    Color32::from_rgb(70, 70, 76),
                    Color32::from_rgb(196, 196, 202),
                )
            } else if agent {
                (
                    "Agente jogando",
                    Color32::from_rgb(46, 42, 68),
                    Color32::from_rgb(70, 63, 107),
                    Color32::from_rgb(201, 189, 242),
                )
            } else if game_paused {
                (
                    "Pausa do jogo",
                    Color32::from_rgb(43, 58, 79),
                    Color32::from_rgb(60, 83, 116),
                    Color32::from_rgb(183, 210, 245),
                )
            } else {
                (
                    if self.play.unfocused {
                        "Jogando · fora de foco"
                    } else {
                        "Jogando"
                    },
                    Color32::from_rgb(58, 46, 26),
                    Color32::from_rgb(87, 70, 31),
                    theme::WARNING,
                )
            };
            let font = egui::FontId::proportional(12.);
            let width = ui
                .painter()
                .layout_no_wrap(text.into(), font.clone(), color)
                .size()
                .x;
            // The agent's chip leads with its mark.
            let icon = if agent && !paused { 19. } else { 0. };
            let (rect, response) = ui.allocate_exact_size(
                Vec2::new(width + icon + 20., theme::CONTROL_HEIGHT + 4.),
                Sense::hover(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), text)
            });
            // Its advice, while it still applies.
            if paused && self.play.focus_paused && !self.preferences.play_unfocused {
                response.on_hover_text(FOCUS_PAUSE);
            }
            ui.painter().rect(
                rect,
                6.,
                fill,
                egui::Stroke::new(1., border),
                egui::StrokeKind::Inside,
            );
            if icon > 0. {
                icons::paint(
                    ui,
                    Rect::from_center_size(
                        egui::pos2(rect.left() + 16.5, rect.center().y),
                        Vec2::splat(13.),
                    ),
                    Icon::Agent,
                    color,
                );
            }
            ui.painter().text(
                egui::pos2(rect.center().x + icon / 2., rect.center().y),
                egui::Align2::CENTER_CENTER,
                text,
                font,
                color,
            );
        }
    }
    pub(super) fn toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar")
            .exact_height(theme::TOPBAR_HEIGHT)
            .show(ctx, |ui| {
                if self.mesh_operation_active() {
                    ui.disable();
                }
                let compact = Self::compact_layout(ctx);
                let rect = ui.max_rect();
                // Beside the mode switch the left side stops short of it, so the project's name
                // is cut before the save status slides under the switch.
                let center = Rect::from_center_size(
                    rect.center(),
                    Vec2::new(Self::mode_switch_width(ui), rect.height()),
                );
                let left_rect = if compact {
                    rect
                } else {
                    Rect::from_min_max(
                        rect.min,
                        egui::pos2((center.left() - 12.).max(rect.left()), rect.max.y),
                    )
                };
                let mut left = ui.new_child(
                    UiBuilder::new()
                        .max_rect(left_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                self.toolbar_left(&mut left, ctx, compact);
                let mut right = ui.new_child(
                    UiBuilder::new()
                        .max_rect(rect)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                self.toolbar_right(&mut right, compact);
                if !compact {
                    let mut middle = ui.new_child(
                        UiBuilder::new()
                            .max_rect(center)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    self.mode_switch(&mut middle);
                }
            });
    }
    fn panels_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Painéis", |ui| {
            ui.label("Exibir um painel por vez");
            for (panel, label) in [
                (CompactPanel::Hierarchy, "Hierarquia"),
                (CompactPanel::Properties, "Propriedades"),
                (CompactPanel::Library, "Biblioteca"),
                (CompactPanel::None, "Ampliar viewport"),
            ] {
                if ui
                    .selectable_value(&mut self.compact_panel, panel, label)
                    .clicked()
                {
                    ui.close();
                }
            }
            ui.small("Na Animação, selecione as peças pela linha do tempo.");
        })
        .response
        .on_hover_text("Em janelas pequenas, alterne os painéis para preservar espaço de criação.");
    }
    pub(super) fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status")
            .exact_height(theme::STATUS_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(30, 30, 32))
                    .inner_margin(egui::Margin::symmetric(8, 0)),
            )
            .show(ctx, |ui| {
                let muted = |text: String| RichText::new(text).size(12.).color(theme::TEXT_MUTED);
                // The buttons at the right first: the texts at the left take only the room they
                // leave, cut short before they reach them.
                let rect = ui.max_rect();
                let mut right = ui.new_child(
                    UiBuilder::new()
                        .max_rect(rect)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                right.label(muted(
                    concat!("OXY Engine ", env!("OXY_APP_VERSION")).into(),
                ));
                self.interface_button(&mut right);
                self.agent_indicator(&mut right);
                let performance = right
                    .add(egui::Button::selectable(
                        self.frame.visible,
                        muted("Desempenho".into()),
                    ))
                    .on_hover_text("Tempos medidos, objetos, texturas, malhas e tarefas do jogo.");
                if performance.clicked() {
                    self.frame.visible = !self.frame.visible;
                }
                let console = right.add(egui::Button::selectable(
                    self.console_visible(),
                    muted("Console".into()),
                ));
                if console.clicked() {
                    if self.console_visible() {
                        self.set_dock_open(false);
                    } else {
                        self.show_dock(DockTab::Console);
                    }
                }
                if Self::compact_layout(ctx) {
                    self.panels_menu(&mut right);
                }
                let buttons = right.min_rect();
                let left_rect = Rect::from_min_max(
                    rect.min,
                    egui::pos2((buttons.left() - 12.).max(rect.left()), rect.max.y),
                );
                let mut left = ui.new_child(
                    UiBuilder::new()
                        .max_rect(left_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                left.shrink_clip_rect(left_rect);
                let scene = self.scene();
                left.add(
                    egui::Label::new(muted(format!(
                        "{} · {}",
                        scene.name,
                        library::model::count(scene.entities.len(), "objeto", "objetos")
                    )))
                    .truncate(),
                );
                if let Some(name) = self
                    .selected
                    .as_deref()
                    .and_then(|id| self.scene().entity(id))
                    .map(|e| e.name.clone())
                {
                    left.add_space(8.);
                    let text = match self.selection.ids.len() {
                        0 | 1 => format!("Selecionado: {name}"),
                        n => format!("{n} objetos selecionados"),
                    };
                    left.add(egui::Label::new(muted(text)).truncate());
                }
                if let Some(place) = self.library_status() {
                    left.add_space(8.);
                    left.add(egui::Label::new(muted(place)).truncate());
                }
                ui.advance_cursor_after_rect(rect);
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACING: f32 = 8.;
    /// Undo, redo and the dot of the save status, with the gap before them.
    const FIXED: f32 = 4. + 28. + 28. + 14.;

    #[test]
    fn the_name_gives_way_first_and_the_status_text_last() {
        let (status, widest) = (50., 62.);
        // Room to spare: the name takes what the rest leaves, as before.
        assert_eq!(
            left_fit(400., status, widest, SPACING),
            LeftFit {
                name: Some(400. - FIXED - status - 5. * SPACING),
                status_label: true,
            }
        );
        // Less room cuts the name shorter, down to a few letters; then it goes.
        let least = FIXED + status + 5. * SPACING + NAME_ROOM;
        assert_eq!(
            left_fit(least, status, widest, SPACING).name,
            Some(NAME_ROOM)
        );
        assert_eq!(
            left_fit(least - 1., status, widest, SPACING),
            LeftFit {
                name: None,
                status_label: true,
            }
        );
        // The text of the status stays while the widest of them fits after the dot, whichever
        // is shown: it does not come and go as the project is edited and saved.
        let last = FIXED + 3. * SPACING + widest;
        for shown in [30., status, widest] {
            assert!(left_fit(last, shown, widest, SPACING).status_label);
            // Short of that the dot alone tells it, and the name is long gone.
            assert_eq!(
                left_fit(last - 0.5, shown, widest, SPACING),
                LeftFit {
                    name: None,
                    status_label: false,
                }
            );
        }
        assert!(!left_fit(0., status, widest, SPACING).status_label);
    }

    /// The items after the Projeto menu, laid out by egui as `toolbar_left` lays them out with
    /// what `left_fit` answers, end inside the room they were given at every width: the text
    /// of the save status never slides under the mode switch.
    #[test]
    fn what_fits_ends_inside_its_room() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        // How often the dot was alone, with its text, and with the text and the name.
        let mut seen = [0; 3];
        let mut past = Vec::new();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let spacing = ui.spacing().item_spacing.x;
                let width = |ui: &egui::Ui, text: &str| {
                    ui.painter()
                        .layout_no_wrap(
                            text.to_owned(),
                            egui::FontId::proportional(12.),
                            Color32::WHITE,
                        )
                        .size()
                        .x
                };
                let widest = SAVE_STATUSES
                    .into_iter()
                    .map(|text| width(ui, text))
                    .fold(0., f32::max);
                for status in SAVE_STATUSES {
                    // From the dot alone to the whole name.
                    for available in (FIXED + 2. * spacing).ceil() as usize..=420 {
                        let available = available as f32;
                        let fit = left_fit(available, width(ui, status), widest, spacing);
                        let rect = Rect::from_min_size(
                            egui::pos2(10., 10.),
                            Vec2::new(available, theme::TOPBAR_HEIGHT),
                        );
                        let mut left = ui.new_child(
                            UiBuilder::new()
                                .max_rect(rect)
                                .layout(Layout::left_to_right(Align::Center)),
                        );
                        if let Some(room) = fit.name {
                            left.scope(|ui| {
                                ui.set_max_width(room);
                                ui.add(
                                    egui::Label::new("Um projeto de nome bem comprido").truncate(),
                                );
                            });
                        }
                        left.add_space(4.);
                        for size in [28., 28., 14.] {
                            left.allocate_exact_size(Vec2::splat(size), Sense::hover());
                        }
                        if fit.status_label {
                            left.label(RichText::new(status).size(12.));
                        }
                        seen[usize::from(fit.status_label) + usize::from(fit.name.is_some())] += 1;
                        let end = left.min_rect().right();
                        if end > rect.right() + 0.01 {
                            past.push((status, available, end - rect.right()));
                        }
                    }
                }
            });
        });
        assert!(past.is_empty(), "{past:?}");
        assert!(seen.iter().all(|&count| count > 0), "{seen:?}");
    }
}
