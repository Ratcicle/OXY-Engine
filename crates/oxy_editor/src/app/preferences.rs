use super::*;

/// The switch of Teste › Fora de foco, and the text beside it.
const PLAY_UNFOCUSED: &str = "Continuar o teste quando a OXY perde o foco";

#[derive(Clone)]
pub(super) struct Preferences {
    pub scale_percent: u16,
    pub tool_names: bool,
    pub navigation_speed: f32,
    pub navigation_sensitivity: f32,
    /// Keeps the person's test going while the editor's window is in the background, without
    /// their input (Teste › Fora de foco). Off by default: losing the focus pauses it.
    pub play_unfocused: bool,
    /// Lets AI agents connect to this editor through the local channel. Off by default.
    pub allow_agents: bool,
    /// Lets connected agents save the project, the person's unsaved changes included. Off by
    /// default, and off whenever `allow_agents` is.
    pub allow_agent_save: bool,
    /// The folder Exportar jogo last exported to; none until the first export.
    pub export_folder: Option<PathBuf>,
    /// Gravar ao mover, in the Animação tab: a move of the gizmo or the pose card writes a key
    /// at the cursor. Off by default, when the moves make a provisional pose.
    pub record_on_move: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            scale_percent: 100,
            tool_names: false,
            navigation_speed: 8.,
            navigation_sensitivity: 0.003,
            play_unfocused: false,
            allow_agents: false,
            allow_agent_save: false,
            export_folder: None,
            record_on_move: false,
        }
    }
}
impl Preferences {
    fn path() -> Option<PathBuf> {
        if cfg!(test) {
            None
        } else {
            std::env::var_os("LOCALAPPDATA")
                .map(|p| PathBuf::from(p).join("OXY Engine/interface.json"))
        }
    }
    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let json: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        let value = Self {
            scale_percent: json["scale_percent"]
                .as_u64()
                .and_then(|v| u16::try_from(v).ok())
                .ok_or("Percentual inválido")?,
            tool_names: json
                .get("tool_names")
                .map(|v| v.as_bool().ok_or("Preferência de nomes inválida"))
                .transpose()?
                .unwrap_or(false),
            navigation_speed: local_number(
                &json,
                "navigation_speed",
                8.,
                navigation::MIN_SPEED,
                navigation::MAX_SPEED,
            )?,
            navigation_sensitivity: local_number(
                &json,
                "navigation_sensitivity",
                0.003,
                navigation::MIN_SENSITIVITY,
                navigation::MAX_SENSITIVITY,
            )?,
            play_unfocused: json
                .get("play_unfocused")
                .map(|v| {
                    v.as_bool()
                        .ok_or("Preferência de teste fora de foco inválida")
                })
                .transpose()?
                .unwrap_or(false),
            allow_agents: json
                .get("allow_agents")
                .map(|v| v.as_bool().ok_or("Preferência de agentes inválida"))
                .transpose()?
                .unwrap_or(false),
            allow_agent_save: json
                .get("allow_agent_save")
                .map(|v| {
                    v.as_bool()
                        .ok_or("Preferência de salvamento por agentes inválida")
                })
                .transpose()?
                .unwrap_or(false),
            export_folder: json
                .get("export_folder")
                .map(|v| {
                    v.as_str()
                        .map(PathBuf::from)
                        .ok_or("Pasta de exportação inválida")
                })
                .transpose()?,
            // Optional and of the Animação tab alone: a file without it, or with a value of
            // another kind, keeps every other preference and leaves the switch off.
            record_on_move: json
                .get("record_on_move")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        };
        if !(80..=160).contains(&value.scale_percent) {
            return Err("A escala deve ficar entre 80% e 160%.".into());
        }
        Ok(value)
    }
    pub fn load() -> (Self, Option<String>) {
        let result = Self::path().filter(|p| p.exists()).map(|p| {
            std::fs::read(p)
                .map_err(|e| e.to_string())
                .and_then(|b| Self::decode(&b))
        });
        match result {
            Some(Ok(v)) => (v, None),
            Some(Err(e)) => (
                Self::default(),
                Some(format!(
                    "Preferência de interface inválida; restaurada para 100%. {e}"
                )),
            ),
            None => (Self::default(), None),
        }
    }
    pub(super) fn save(&self) -> Result<(), String> {
        if let Some(path) = Self::path() {
            self.save_to(&path)?;
        }
        Ok(())
    }
    fn save_to(&self, path: &Path) -> Result<(), String> {
        let mut json = serde_json::json!({"scale_percent":self.scale_percent,
            "tool_names":self.tool_names,"navigation_speed":self.navigation_speed,
            "navigation_sensitivity":self.navigation_sensitivity,
            "play_unfocused":self.play_unfocused,
            "allow_agents":self.allow_agents,"allow_agent_save":self.allow_agent_save,
            "record_on_move":self.record_on_move});
        if let Some(folder) = &self.export_folder {
            json["export_folder"] = folder.to_string_lossy().into();
        }
        let bytes = serde_json::to_vec_pretty(&json).map_err(|e| e.to_string())?;
        Ok(persistence::safe_write(path, &bytes)?)
    }
}
fn local_number(
    json: &serde_json::Value,
    name: &str,
    default: f32,
    min: f32,
    max: f32,
) -> Result<f32, String> {
    let Some(value) = json.get(name) else {
        return Ok(default);
    };
    let value = value
        .as_f64()
        .ok_or_else(|| format!("Preferência inválida: {name}"))? as f32;
    if !value.is_finite() {
        return Err("Preferência numérica inválida".into());
    }
    Ok(value.clamp(min, max))
}
impl Editor {
    /// Gravar ao mover, as the editor's preferences keep it.
    pub(crate) fn record_on_move(&self) -> bool {
        self.preferences.record_on_move
    }
    /// Turns Gravar ao mover on or off and keeps it for the next session. A pending change of
    /// the preferences dialog takes it too, so Aplicar does not turn it back.
    pub(crate) fn set_record_on_move(&mut self, on: bool) {
        if self.preferences.record_on_move == on {
            return;
        }
        self.preferences.record_on_move = on;
        if let Some(pending) = &mut self.pending_preferences {
            pending.record_on_move = on;
        }
        if let Err(error) = self.preferences.save() {
            self.warn(format!("Não foi possível guardar a preferência: {error}"));
        }
    }
    pub(super) fn interface_button(&mut self, ui: &mut egui::Ui) {
        let label = egui::RichText::new(format!("Interface: {:.0}%", self.scale * 100.))
            .size(12.)
            .color(crate::theme::TEXT_MUTED);
        if ui
            .add(egui::Button::new(label).frame(false))
            .on_hover_text("Ajuste o tamanho dos controles e confirme em Aplicar.")
            .clicked()
        {
            self.pause();
            self.pending_preferences = Some(self.preferences.clone());
        }
    }
    pub(super) fn preferences_ui(&mut self, ctx: &egui::Context) {
        let Some(mut pending) = self.pending_preferences.take() else {
            return;
        };
        let mut apply = false;
        let mut cancel = false;
        let response = egui::Modal::new("interface_preferences".into()).show(ctx, |ui| {
            use crate::widgets;
            ui.set_width((ctx.content_rect().width() - 48.).clamp(160., 480.));
            cancel = widgets::dialog_header(ui, "Preferências do editor");
            let column = widgets::label_column(
                ui,
                &[
                    "Sensibilidade do olhar",
                    "Nomes das ferramentas",
                    "Permitir que agentes salvem",
                ],
            );
            let section = |ui: &mut egui::Ui, text: &str| {
                ui.label(
                    egui::RichText::new(text)
                        .font(crate::theme::medium(11.))
                        .color(crate::theme::TEXT_MUTED),
                );
            };
            // Sections scroll so the footer stays visible in small windows at large scales.
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 150.).max(120.))
                .show(ui, |ui| {
                section(ui, "INTERFACE");
                widgets::property_row_with(ui, column, "Escala", "", |ui| {
                    widgets::segmented(
                        ui,
                        &mut pending.scale_percent,
                        &[
                            (80, "80%"),
                            (100, "100%"),
                            (125, "125%"),
                            (150, "150%"),
                            (160, "160%"),
                        ],
                    );
                });
                widgets::property_row_with(ui, column, "", "", |ui| {
                    ui.spacing_mut().slider_width = (ui.available_width() - 60.).max(80.);
                    ui.add(egui::Slider::new(&mut pending.scale_percent, 80..=160).suffix("%"));
                });
                widgets::property_row_with(ui, column, "Nomes das ferramentas", "", |ui| {
                    widgets::toggle(ui, &mut pending.tool_names, "Mostrar nomes das ferramentas");
                    ui.label(
                        egui::RichText::new(if pending.tool_names {
                            "visíveis"
                        } else {
                            "só ícones"
                        })
                        .size(12.)
                        .color(crate::theme::TEXT_MUTED),
                    );
                });
                if u16::try_from((self.scale * 100.).round() as i32).ok() != Some(pending.scale_percent)
                {
                    widgets::hint(ui, "A nova escala é aplicada ao confirmar.");
                }
                ui.add_space(6.);
                ui.separator();
                section(ui, "NAVEGAÇÃO 3D");
                widgets::property_row_with(
                    ui,
                    column,
                    "Velocidade",
                    "Velocidade local da vista. RMB + roda ajusta em passos de ×1,2; Shift ×4, \
                     Ctrl ×0,25; juntos usam a base.",
                    |ui| {
                        ui.add(
                            egui::DragValue::new(&mut pending.navigation_speed)
                                .range(navigation::MIN_SPEED..=navigation::MAX_SPEED)
                                .speed(0.1)
                                .suffix(" m/s"),
                        );
                    },
                );
                widgets::property_row_with(
                    ui,
                    column,
                    "Sensibilidade do olhar",
                    "Sensibilidade local do mouse na vista de edição. Não altera a câmera de jogo \
                     nem depende da escala da interface.",
                    |ui| {
                        ui.add(
                            egui::DragValue::new(&mut pending.navigation_sensitivity)
                                .range(navigation::MIN_SENSITIVITY..=navigation::MAX_SENSITIVITY)
                                .speed(0.0001)
                                .max_decimals(4),
                        );
                    },
                );
                widgets::hint(
                    ui,
                    "Na vista, segure o botão direito e use a roda para mudar a velocidade \
                     (Shift ×4, Ctrl ×0,25).",
                );
                ui.add_space(6.);
                ui.separator();
                section(ui, "TESTE");
                widgets::property_row_with(ui, column, "Fora de foco", "", |ui| {
                    widgets::toggle(ui, &mut pending.play_unfocused, PLAY_UNFOCUSED);
                    ui.add(egui::Label::new(PLAY_UNFOCUSED).wrap());
                });
                widgets::hint(
                    ui,
                    "O jogo segue rodando enquanto você usa outra janela, como o VS Code ou a \
                     conversa com o agente de IA, e você vê a recarga dos scripts na hora. \
                     Teclado e mouse só chegam ao jogo com a OXY em foco: o que estava apertado \
                     é solto ao sair. Desligado, o teste pausa ao perder o foco, como hoje.",
                );
                ui.add_space(6.);
                ui.separator();
                section(ui, "AGENTES DE IA");
                widgets::property_row_with(ui, column, "Permitir agentes", "", |ui| {
                    widgets::toggle(ui, &mut pending.allow_agents, "Permitir agentes de IA");
                    ui.label(
                        egui::RichText::new(if pending.allow_agents {
                            "ligado"
                        } else {
                            "desligado"
                        })
                        .size(12.)
                        .color(crate::theme::TEXT_MUTED),
                    );
                });
                widgets::hint(
                    ui,
                    "Agentes conectados pelo servidor MCP da OXY (oxy-mcp) leem e editam o \
                     projeto aberto. Cada mudança pode ser desfeita com Ctrl+Z.",
                );
                // Saving waits for agents to be allowed at all.
                ui.add_enabled_ui(pending.allow_agents, |ui| {
                    widgets::property_row_with(ui, column, "Permitir que agentes salvem", "", |ui| {
                        let mut on = pending.allow_agents && pending.allow_agent_save;
                        if widgets::toggle(ui, &mut on, "Permitir que agentes salvem").changed() {
                            pending.allow_agent_save = on;
                        }
                        ui.label(
                            egui::RichText::new(if !pending.allow_agents {
                                "ligue Permitir agentes primeiro"
                            } else if on {
                                "ligado"
                            } else {
                                "desligado"
                            })
                            .size(12.)
                            .color(crate::theme::TEXT_MUTED),
                        );
                    });
                });
                widgets::hint(
                    ui,
                    "Quando ligado, o agente pode salvar o projeto, inclusive alterações suas que \
                     ainda não foram salvas. Antes de salvar, a OXY guarda uma cópia do arquivo \
                     anterior (project.oxy.json.agente.bak). Desligado por padrão.",
                );
                });
            widgets::dialog_footer(ui, |ui| {
                apply = widgets::primary_button(ui, "Aplicar", true).clicked();
                cancel |= widgets::secondary_button(ui, "Cancelar").clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new("Restaurar 100%").frame(false))
                        .on_hover_text("Prepare 100% e confirme em Aplicar.")
                        .clicked()
                    {
                        pending.scale_percent = 100;
                    }
                });
            });
        });
        cancel |= response.should_close() || ctx.input(|i| i.key_pressed(egui::Key::Escape));
        apply |= response.is_top_modal && ctx.input(|i| i.key_pressed(egui::Key::Enter));
        if cancel {
            return;
        }
        if apply && !ctx.input(|i| i.pointer.any_down()) {
            pending.allow_agent_save &= pending.allow_agents;
            self.scale = pending.scale_percent as f32 / 100.;
            self.preferences = pending;
            ctx.set_zoom_factor(self.scale);
            if let Err(error) = self.preferences.save() {
                self.warn(format!("Não foi possível guardar a preferência: {error}"));
                self.notice_last(true);
            }
        } else {
            self.pending_preferences = Some(pending);
        }
    }
}
#[cfg(test)]
impl Editor {
    /// Teste › Continuar o teste quando a OXY perde o foco, as applied.
    pub(crate) fn qa_play_unfocused(&self) -> bool {
        self.preferences.play_unfocused
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_preferences_load_older_settings_and_roundtrip_locally() {
        let old = Preferences::decode(br#"{"scale_percent":120,"tool_names":true}"#).unwrap();
        assert_eq!(old.navigation_speed, 8.);
        assert_eq!(old.navigation_sensitivity, 0.003);
        assert!(
            !old.allow_agents,
            "agents stay off unless the person turns them on"
        );
        assert!(!old.allow_agent_save, "and so does their saving");
        assert!(
            !old.play_unfocused,
            "an older file pauses the test on losing the focus"
        );
        assert_eq!(old.export_folder, None);
        let mut changed = old;
        changed.play_unfocused = true;
        changed.allow_agents = true;
        changed.allow_agent_save = true;
        changed.export_folder = Some(PathBuf::from("D:\\Jogos\\Exportados"));
        changed.navigation_speed = 9.6;
        changed.navigation_sensitivity = 0.006;
        let folder = std::env::temp_dir().join(format!("oxy-preferences-{}", new_id()));
        let path = folder.join("interface.json");
        changed.save_to(&path).unwrap();
        let loaded = Preferences::decode(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            loaded.export_folder.as_deref(),
            Some(Path::new("D:\\Jogos\\Exportados"))
        );
        // Before the first export the key stays out of the file.
        let mut fresh = loaded.clone();
        fresh.export_folder = None;
        fresh.save_to(&path).unwrap();
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(written.get("export_folder").is_none(), "{written}");
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&folder).unwrap();
        assert_eq!(loaded.navigation_speed, 9.6);
        assert_eq!(loaded.navigation_sensitivity, 0.006);
        assert_eq!(loaded.scale_percent, 120);
        assert!(loaded.tool_names);
        assert!(loaded.play_unfocused);
        assert!(loaded.allow_agents);
        assert!(loaded.allow_agent_save);
        assert!(Preferences::decode(br#"{"scale_percent":100,"allow_agent_save":"sim"}"#).is_err());
        assert!(Preferences::decode(br#"{"scale_percent":100,"play_unfocused":1}"#).is_err());
        assert!(Preferences::decode(br#"{"scale_percent":100,"export_folder":3}"#).is_err());
        let bounded = Preferences::decode(
            br#"{"scale_percent":100,"navigation_speed":100000,"navigation_sensitivity":-9}"#,
        )
        .unwrap();
        assert_eq!(bounded.navigation_speed, navigation::MAX_SPEED);
        assert_eq!(bounded.navigation_sensitivity, navigation::MIN_SENSITIVITY);
        assert!(Preferences::decode(br#"{"scale_percent":100,"navigation_speed":"bad"}"#).is_err());
    }
    #[test]
    fn gravar_ao_mover_is_optional_and_never_resets_the_rest() {
        // An older file has no such field: everything it has stays, and the switch is off.
        let old = Preferences::decode(
            br#"{"scale_percent":125,"tool_names":true,"navigation_speed":9.5}"#,
        )
        .unwrap();
        assert!(!old.record_on_move);
        assert_eq!((old.scale_percent, old.tool_names), (125, true));
        assert_eq!(old.navigation_speed, 9.5);
        // A value of another kind is not a broken file: the rest is kept.
        let odd = Preferences::decode(br#"{"scale_percent":150,"record_on_move":"sim"}"#).unwrap();
        assert!(!odd.record_on_move);
        assert_eq!(odd.scale_percent, 150);
        let on = Preferences::decode(br#"{"scale_percent":100,"record_on_move":true}"#).unwrap();
        assert!(on.record_on_move);
        assert!(!Preferences::default().record_on_move, "off by default");
        // It goes to the file and comes back.
        let folder = std::env::temp_dir().join(format!("oxy-preferences-{}", new_id()));
        let path = folder.join("interface.json");
        on.save_to(&path).unwrap();
        assert!(
            Preferences::decode(&std::fs::read(&path).unwrap())
                .unwrap()
                .record_on_move
        );
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }
    #[test]
    fn preferences_validate_and_draft_is_independent() {
        assert!(Preferences::decode(br#"{"scale_percent":200}"#).is_err());
        assert!(Preferences::decode(b"invalid").is_err());
        let applied = Preferences::default();
        let mut draft = applied.clone();
        draft.scale_percent = 160;
        assert_eq!(applied.scale_percent, 100);
        assert_eq!(
            Preferences::decode(
                format!("{{\"scale_percent\":{}}}", draft.scale_percent).as_bytes()
            )
            .unwrap()
            .scale_percent,
            160
        );
    }
}
