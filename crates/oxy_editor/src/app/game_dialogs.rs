//! The dialogs on the whole game: Ações de entrada and Variáveis do jogo, in the Projeto menu,
//! and the Guia (F1 and the "?" menu).
mod guide;
#[cfg(test)]
mod tests;
mod variables;
use super::*;
use crate::icons::{self, Icon};
use oxy_core::{input_actions, script::Citation};
pub(super) use variables::value_text;

#[derive(Default)]
pub(super) struct GameDialogs {
    pub inputs: bool,
    variables: variables::VariablesUi,
    pub guide: bool,
    /// Guide page: empty or "script:key" for a page of Scripts, "script-recipe:key" (the
    /// recipe's folder) or "api:Área" (or "api:Área#nome", at that row). Keys are names, never
    /// places in a list; a topic the Guide does not have shows Primeiro script.
    pub topic: String,
    /// The page asks for its row (`api:Área#nome`) to scroll into view, once.
    jump: bool,
    search: String,
    action_name: String,
    action_key: String,
    remove: Option<Id>,
}
impl GameDialogs {
    pub(super) fn variables_open(&self) -> bool {
        self.variables.open
    }
}
impl Editor {
    /// Ações de entrada, from any work mode.
    pub(super) fn open_input_actions(&mut self) {
        if self.ready_for_game_dialog() {
            self.game_dialogs.inputs = true;
        }
    }
    /// Variáveis do jogo, from any work mode.
    pub(super) fn open_variables(&mut self) {
        if self.ready_for_game_dialog() {
            self.game_dialogs.variables.show();
        }
    }
    /// Before a dialog that edits the project opens over any work mode: the test and the
    /// animation stop, and floating pixels land, so the first Ctrl+Z after it undoes what the
    /// dialog changed. A provisional pose stays as it is. False, telling why, in the middle of a
    /// mesh operation, whose step the edit would go into.
    fn ready_for_game_dialog(&mut self) -> bool {
        if self.mesh_operation_active() {
            self.warn("Termine o gesto de modelagem ou pressione Esc antes.");
            return false;
        }
        self.pause();
        self.studio.playing = false;
        self.land_paint_piece();
        true
    }
    pub(super) fn open_guide(&mut self, topic: &str) {
        self.pause();
        self.studio.playing = false;
        self.game_dialogs.guide = true;
        self.game_dialogs.topic = topic.into();
        self.game_dialogs.jump = false;
    }
    pub(super) fn game_dialogs_ui(&mut self, ctx: &egui::Context) {
        if self.game_dialogs.inputs {
            self.input_actions_dialog(ctx);
        }
        if self.game_dialogs.variables.open {
            self.variables_dialog(ctx);
        }
        if self.game_dialogs.guide {
            self.guide_ui(ctx);
        }
    }
    /// Project input actions as a table: name, key, where each is used and deletion.
    fn input_actions_dialog(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let content = ctx.content_rect();
        let width = (content.width() - 48.).clamp(160., 660.);
        let response = egui::Modal::new("input_actions".into()).show(ctx, |ui| {
            ui.set_width(width);
            dialog_header(
                ui,
                "Ações de entrada",
                "As ações pertencem ao projeto. Scripts e controladores usam os mesmos vínculos.",
                &mut close,
            );
            let wide = width >= 520.;
            let name_width = if wide { 190. } else { (width - 160.).max(80.) };
            let citations = self.script_status.citations(&self.state.project);
            egui::ScrollArea::vertical()
                .max_height((content.height() - 230.).max(90.))
                .show(ui, |ui| {
                    if wide {
                        // Same widths as the fields below: a text field adds its margins.
                        ui.horizontal(|ui| {
                            column_title(ui, "Ação", name_width + 8.);
                            column_title(ui, "Tecla", 110.);
                            column_title(ui, "Usada por", 160.);
                        });
                    }
                    for (id, key) in self.state.project.input_bindings.clone() {
                        ui.push_id(&id, |ui| {
                            let cited = citations.get(&id).map_or(&[][..], Vec::as_slice);
                            self.input_action_row(ui, &id, &key, cited, name_width, wide);
                        });
                    }
                    ui.add_space(6.);
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.game_dialogs.action_name)
                                .hint_text("Nome da nova ação")
                                .desired_width(name_width),
                        );
                        if self.game_dialogs.action_key.is_empty() {
                            self.game_dialogs.action_key = "K".into();
                        }
                        key_choice(ui, &mut self.game_dialogs.action_key, "new_action_key");
                        if ui
                            .add_enabled(
                                !self.game_dialogs.action_name.trim().is_empty(),
                                egui::Button::new("Criar ação"),
                            )
                            .clicked()
                        {
                            match input_actions::create(
                                &mut self.state.project,
                                &self.game_dialogs.action_name,
                                &self.game_dialogs.action_key,
                            ) {
                                Ok(_) => self.game_dialogs.action_name.clear(),
                                Err(e) => self.warn(e),
                            }
                        }
                    });
                    self.controller_actions(ui);
                });
            ui.add_space(8.);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let response = crate::widgets::primary_button(ui, "Fechar", true);
                    icons::register_qa(ui, "Fechar ações de entrada", response.rect);
                    if response.clicked() {
                        close = true;
                    }
                });
            });
        });
        if close || response.should_close() {
            self.game_dialogs.inputs = false;
            self.game_dialogs.remove = None;
        }
    }
    fn input_action_row(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        old_key: &str,
        cited: &[Citation],
        name_width: f32,
        wide: bool,
    ) {
        use crate::theme;
        let uses = input_actions::references(&self.state.project, id);
        let mut name = input_actions::label(&self.state.project, id).into_owned();
        ui.horizontal(|ui| {
            if ui
                .add(egui::TextEdit::singleline(&mut name).desired_width(name_width))
                .changed()
                && let Err(e) = input_actions::rename(&mut self.state.project, id, &name)
            {
                self.warn(e);
            }
            let mut key = old_key.to_owned();
            key_choice(ui, &mut key, id);
            if key != old_key {
                self.state.project.input_bindings.insert(id.into(), key);
            }
            if wide {
                // What is bound to it, then the scripts that name it.
                let scripts = citing_scripts(cited);
                let used = match (uses.as_slice(), scripts.as_slice()) {
                    ([], []) => "—".to_owned(),
                    ([], scripts) => library::model::listed(scripts),
                    ([one], []) => one.clone(),
                    (uses, scripts) => format!("{} usos", uses.len() + scripts.len()),
                };
                let cell = Vec2::new((ui.available_width() - 34.).max(20.), 22.);
                ui.allocate_ui_with_layout(
                    cell,
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let label = ui.add(
                            egui::Label::new(
                                egui::RichText::new(used).size(12.).color(theme::TEXT_MUTED),
                            )
                            .truncate(),
                        );
                        let mut detail = uses.clone();
                        detail.extend(citation_lines(cited));
                        if !detail.is_empty() {
                            label.on_hover_text(detail.join("\n"));
                        }
                    },
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let delete = icons::small(ui, Icon::Trash, "Excluir ação", 24.);
                icons::register_qa(ui, &format!("Excluir ação {name}"), delete.rect);
                if delete.clicked() {
                    self.game_dialogs.remove = Some(id.into());
                }
            });
        });
        if self.game_dialogs.remove.as_deref() != Some(id) {
            return;
        }
        // Deleting asks in place, under its own row.
        egui::Frame::new()
            .fill(egui::Color32::from_rgb(46, 39, 24))
            .stroke(egui::Stroke::new(1., egui::Color32::from_rgb(74, 61, 34)))
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if uses.is_empty() {
                    if cited.is_empty() {
                        let none = if self.script_status.all_read() {
                            "Nenhum script a usa."
                        } else {
                            "Nenhum script que a OXY conseguiu ler a usa."
                        };
                        ui.label(format!("Excluir a ação {name}? {none}"));
                    } else {
                        ui.label(format!("Excluir a ação {name}? Estes scripts a usam:"));
                        for line in citation_lines(cited) {
                            ui.label(egui::RichText::new(line).size(12.).color(theme::TEXT_MUTED));
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Cancelar exclusão").clicked() {
                            self.game_dialogs.remove = None;
                        }
                        if ui
                            .button(
                                egui::RichText::new("Confirmar exclusão da ação")
                                    .color(theme::ERROR),
                            )
                            .clicked()
                        {
                            let names = self.script_names_before();
                            match input_actions::remove(&mut self.state.project, id) {
                                Ok(()) => {
                                    self.game_dialogs.remove = None;
                                    self.warn_script_names(
                                        names,
                                        &[oxy_core::script::NameKind::Action],
                                    );
                                }
                                Err(e) => self.warn(e),
                            }
                        }
                    });
                } else {
                    ui.label(
                        egui::RichText::new(format!(
                            "Altere estes vínculos antes de excluir a ação {name}:"
                        ))
                        .color(egui::Color32::from_rgb(232, 210, 160)),
                    );
                    for usage in &uses {
                        ui.label(
                            egui::RichText::new(usage)
                                .size(12.)
                                .color(theme::TEXT_MUTED),
                        );
                    }
                    if ui.button("Cancelar exclusão").clicked() {
                        self.game_dialogs.remove = None;
                    }
                }
            });
    }
    /// Movement actions of the selected object's controller, inside Ações de entrada.
    fn controller_actions(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let Some(mut actions) = self.scene().entity(&id).and_then(|e| {
            e.character3d
                .as_ref()
                .map(|c| c.actions.clone())
                .or_else(|| e.controller.as_ref().map(|c| c.actions.clone()))
        }) else {
            return;
        };
        ui.add_space(6.);
        let choices: Vec<_> = self
            .state
            .project
            .input_bindings
            .keys()
            .map(|id| {
                (
                    id.clone(),
                    input_actions::label(&self.state.project, id).into_owned(),
                )
            })
            .collect();
        let kind = self.scene().kind;
        crate::widgets::open_card(
            ui,
            "controller_actions",
            "Controlador do objeto selecionado",
            |ui| {
                for (label, action) in [
                    ("Esquerda", &mut actions.left),
                    ("Direita", &mut actions.right),
                    ("Pular", &mut actions.jump),
                    ("Frente", &mut actions.forward),
                    ("Trás", &mut actions.back),
                ] {
                    if kind == SceneKind::TwoD && matches!(label, "Frente" | "Trás") {
                        continue;
                    }
                    crate::widgets::property_row(ui, label, "", |ui| {
                        egui::ComboBox::from_id_salt(("controller_action", label))
                            .selected_text(
                                choices
                                    .iter()
                                    .find(|(id, _)| id == action)
                                    .map_or("Escolha uma ação", |(_, name)| name.as_str()),
                            )
                            .show_ui(ui, |ui| {
                                for (id, name) in &choices {
                                    ui.selectable_value(action, id.clone(), name);
                                }
                            });
                    });
                }
            },
        );
        if let Some(entity) = self.scene_mut().entity_mut(&id) {
            if let Some(c) = &mut entity.character3d {
                c.actions = actions;
            } else if let Some(c) = &mut entity.controller {
                c.actions = actions;
            }
        }
    }
}
/// The file names of the scripts `cited` is in, each once.
fn citing_scripts(cited: &[Citation]) -> Vec<String> {
    let paths: std::collections::BTreeSet<&str> = cited.iter().map(|c| c.path.as_str()).collect();
    paths
        .into_iter()
        .map(|path| script_status::file_name(path).to_owned())
        .collect()
}
/// The scripts `cited` is in, one line each with the lines that name it:
/// "Pista/checkpoint.luau, linhas 12 e 20".
fn citation_lines(cited: &[Citation]) -> Vec<String> {
    let mut scripts = std::collections::BTreeMap::<&str, std::collections::BTreeSet<u32>>::new();
    for citation in cited {
        let lines = scripts.entry(&citation.path).or_default();
        if citation.line > 0 {
            lines.insert(citation.line);
        }
    }
    scripts
        .into_iter()
        .map(|(path, lines)| {
            let lines: Vec<String> = lines.iter().map(u32::to_string).collect();
            match lines.as_slice() {
                [] => path.to_owned(),
                [one] => format!("{path}, linha {one}"),
                [first @ .., last] => format!("{path}, linhas {} e {last}", first.join(", ")),
            }
        })
        .collect()
}

fn dialog_header(ui: &mut egui::Ui, title: &str, subtitle: &str, close: &mut bool) {
    use crate::theme;
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title)
                .font(theme::medium(15.))
                .color(theme::TEXT),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::small(ui, Icon::Close, "Fechar", 24.).clicked() {
                *close = true;
            }
        });
    });
    ui.label(
        egui::RichText::new(subtitle)
            .size(12.)
            .color(theme::TEXT_MUTED),
    );
    ui.add_space(6.);
}
fn column_title(ui: &mut egui::Ui, text: &str, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 18.), Sense::hover());
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        text.to_uppercase(),
        crate::theme::medium(10.5),
        crate::theme::TEXT_MUTED,
    );
}
fn key_choice(ui: &mut egui::Ui, key: &mut String, salt: impl std::hash::Hash) {
    egui::ComboBox::from_id_salt(salt).selected_text(crate::labels::key(key)).width(110.).show_ui(ui,|ui| {
        let mut common:Vec<_>=egui::Key::ALL.iter().filter(|k|k.name().len()==1 && k.name().as_bytes()[0].is_ascii_alphanumeric()).collect();
        common.sort_by_key(|k|k.name());
        egui::Grid::new("common_keys").num_columns(8).show(ui,|ui| {
            for (i,candidate) in common.iter().enumerate() {ui.selectable_value(key,candidate.name().into(),candidate.name());if (i+1)%8==0 {ui.end_row();}}
        });
        ui.selectable_value(key,"Space".into(),"Espaço");
        ui.selectable_value(key,"Shift".into(),"Shift (segurar)");
        ui.collapsing("Mouse",|ui|{for candidate in ["MouseLeft","MouseRight","MouseMiddle","Mouse4","Mouse5","WheelUp","WheelDown"] {ui.selectable_value(key,candidate.into(),crate::labels::key(candidate));}});
        ui.collapsing("Outras teclas",|ui| {for candidate in egui::Key::ALL {
            if !matches!(candidate,egui::Key::Escape|egui::Key::F3) && !common.contains(&candidate) {
                ui.selectable_value(key,candidate.name().into(),crate::labels::key(candidate.name()));
            }
        }});
    }).response.on_hover_text("Tecla que aciona este vínculo. Escape abre o menu de pausa do jogo, quando a cena tem um, ou pausa e libera o jogo; F3 pertence ao diagnóstico do player.");
}
