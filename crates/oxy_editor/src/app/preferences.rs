use super::*;
use oxy_core::{
    geometry::proportional::{Falloff, MAX_RADIUS, MIN_RADIUS},
    painting::ShapeKind,
};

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
    /// Espelhar ao vivo, in the Animação tab's Pose menu: a move of a piece that has a partner
    /// gives the partner the same pose, mirrored. Off by default.
    pub mirror_live: bool,
    /// How the Library lists what the open place holds: in rows or as icons, and the side of
    /// the icons' squares. A list of 72-point squares by default.
    pub library_view: super::library::View,
    pub library_icon_size: u8,
    /// The options of the paint tools the Pintura tab remembers: what Formas draws, and how
    /// and where Gradiente paints.
    pub paint: crate::studio::KeptOptions,
    /// Dobra até, in the UV tab: the angle Desdobrar joins faces up to, in whole degrees.
    pub unfold_angle: u8,
    /// Edição proporcional, in Modelagem: the radius the person chose, in world metres. It
    /// counts only with `proportional_radius_set`; until then the radius is automatic, from the
    /// size of the piece being edited. Whether the switch is on is never kept: a switch
    /// forgotten on would move half the mesh the next day with no hint.
    pub proportional_radius: f32,
    pub proportional_radius_set: bool,
    pub proportional_falloff: Falloff,
    /// "Só a parte ligada". On by default.
    pub proportional_connected: bool,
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
            mirror_live: false,
            library_view: super::library::View::List,
            library_icon_size: super::library::grid::DEFAULT,
            paint: Default::default(),
            unfold_angle: crate::studio::UNFOLD_ANGLE,
            proportional_radius: DEFAULT_RADIUS,
            proportional_radius_set: false,
            proportional_falloff: Falloff::Smooth,
            proportional_connected: true,
        }
    }
}
/// How the file names the Library's two views.
const LIBRARY_LIST: &str = "lista";
const LIBRARY_ICONS: &str = "icones";
/// How the file names the shapes of Formas.
const SHAPE_KEYS: [(ShapeKind, &str); 2] = [
    (ShapeKind::Rect, "retangulo"),
    (ShapeKind::Ellipse, "elipse"),
];
/// The radius kept before the person sets one; only used once it is set.
const DEFAULT_RADIUS: f32 = 0.5;
/// How the file names each shape of the edição proporcional.
const FALLOFF_KEYS: [(Falloff, &str); 3] = [
    (Falloff::Smooth, "suave"),
    (Falloff::Round, "redonda"),
    (Falloff::Sharp, "pontuda"),
];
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
        // The settings of the edição proporcional are optional, as Gravar ao mover: a missing
        // key or a value of another kind keeps every other preference and its own default.
        let proportional_radius = json
            .get("proportional_radius")
            .and_then(serde_json::Value::as_f64)
            .map(|v| v as f32)
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(MIN_RADIUS, MAX_RADIUS));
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
            // Optional in the same way as Gravar ao mover.
            mirror_live: json
                .get("mirror_live")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            // Optional too: a file without them, or with a value of another kind, keeps the
            // list; a size between the slider's steps takes the nearest step.
            library_view: match json.get("library_view").and_then(serde_json::Value::as_str) {
                Some(LIBRARY_ICONS) => super::library::View::Icons,
                _ => super::library::View::List,
            },
            library_icon_size: json
                .get("library_icon_size")
                .and_then(serde_json::Value::as_f64)
                .filter(|v| v.is_finite())
                .map_or(super::library::grid::DEFAULT, super::library::grid::snap),
            paint: paint_options(&json),
            // Optional too: whatever is not a whole number of degrees in the range is the
            // angle the editor starts with.
            unfold_angle: json
                .get("uv_unfold_angle")
                .and_then(serde_json::Value::as_u64)
                .and_then(|angle| u8::try_from(angle).ok())
                .filter(|angle| crate::studio::UNFOLD_ANGLES.contains(angle))
                .unwrap_or(crate::studio::UNFOLD_ANGLE),
            proportional_radius: proportional_radius.unwrap_or(DEFAULT_RADIUS),
            // A flag whose radius is missing or broken leaves the radius automatic.
            proportional_radius_set: proportional_radius.is_some()
                && json
                    .get("proportional_radius_set")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
            proportional_falloff: json
                .get("proportional_falloff")
                .and_then(serde_json::Value::as_str)
                .and_then(|key| FALLOFF_KEYS.iter().find(|(_, name)| *name == key))
                .map_or(Falloff::Smooth, |(falloff, _)| *falloff),
            proportional_connected: json
                .get("proportional_connected")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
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
            "record_on_move":self.record_on_move,
            "mirror_live":self.mirror_live,
            "library_view":match self.library_view {
                super::library::View::List => LIBRARY_LIST,
                super::library::View::Icons => LIBRARY_ICONS,
            },
            "library_icon_size":self.library_icon_size,
            "paint_shape_outline":self.paint.outline,
            "paint_shape_thickness":self.paint.thickness,
            "paint_gradient_transparent":self.paint.fade,
            "paint_gradient_banded":self.paint.banded,
            "paint_gradient_bands":self.paint.bands,
            "paint_gradient_whole_piece":self.paint.whole_piece,
            "paint_stamp_fixed":self.paint.stamp_fixed,
            "uv_unfold_angle":self.unfold_angle,
            "proportional_radius_set":self.proportional_radius_set,
            "proportional_connected":self.proportional_connected});
        if let Some(folder) = &self.export_folder {
            json["export_folder"] = folder.to_string_lossy().into();
        }
        // Only a radius the person chose: the automatic one follows the piece being edited.
        if self.proportional_radius_set {
            json["proportional_radius"] = self.proportional_radius.into();
        }
        if let Some((_, key)) = SHAPE_KEYS
            .iter()
            .find(|(kind, _)| *kind == self.paint.shape)
        {
            json["paint_shape"] = (*key).into();
        }
        if let Some((_, key)) = FALLOFF_KEYS
            .iter()
            .find(|(falloff, _)| *falloff == self.proportional_falloff)
        {
            json["proportional_falloff"] = (*key).into();
        }
        let bytes = serde_json::to_vec_pretty(&json).map_err(|e| e.to_string())?;
        Ok(persistence::safe_write(path, &bytes)?)
    }
}
/// The options of the paint tools in the file. Each is optional, as Gravar ao mover: a missing
/// key or a value of another kind keeps the default, and a number out of range the nearest.
fn paint_options(json: &serde_json::Value) -> crate::studio::KeptOptions {
    let default = crate::studio::KeptOptions::default();
    let flag = |key: &str, default: bool| {
        let value = json.get(key).and_then(serde_json::Value::as_bool);
        value.unwrap_or(default)
    };
    let whole = |key: &str, range: std::ops::RangeInclusive<u32>, default: u32| {
        let value = json.get(key).and_then(serde_json::Value::as_f64);
        value.filter(|v| v.is_finite()).map_or(default, |v| {
            (v.round() as u32).clamp(*range.start(), *range.end())
        })
    };
    crate::studio::KeptOptions {
        shape: json
            .get("paint_shape")
            .and_then(serde_json::Value::as_str)
            .and_then(|key| SHAPE_KEYS.iter().find(|(_, name)| *name == key))
            .map_or(default.shape, |(kind, _)| *kind),
        outline: flag("paint_shape_outline", default.outline),
        thickness: whole(
            "paint_shape_thickness",
            crate::studio::THICKNESS,
            default.thickness,
        ),
        fade: flag("paint_gradient_transparent", default.fade),
        banded: flag("paint_gradient_banded", default.banded),
        bands: whole("paint_gradient_bands", crate::studio::BANDS, default.bands),
        whole_piece: flag("paint_gradient_whole_piece", default.whole_piece),
        stamp_fixed: flag("paint_stamp_fixed", default.stamp_fixed),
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
    /// Espelhar ao vivo, as the editor's preferences keep it.
    pub(crate) fn mirror_live(&self) -> bool {
        self.preferences.mirror_live
    }
    /// Turns Espelhar ao vivo on or off and keeps it for the next session, as
    /// [`Self::set_record_on_move`] does.
    pub(crate) fn set_mirror_live(&mut self, on: bool) {
        if self.preferences.mirror_live == on {
            return;
        }
        self.preferences.mirror_live = on;
        if let Some(pending) = &mut self.pending_preferences {
            pending.mirror_live = on;
        }
        if let Err(error) = self.preferences.save() {
            self.warn(format!("Não foi possível guardar a preferência: {error}"));
        }
    }
    /// How the Library lists what the open place holds, and the side of its icons.
    pub(crate) fn library_view(&self) -> (super::library::View, u8) {
        (
            self.preferences.library_view,
            self.preferences.library_icon_size,
        )
    }
    /// Shows the Library as `view` and keeps it for the next session, as
    /// [`Self::set_record_on_move`] does.
    pub(crate) fn set_library_view(&mut self, view: super::library::View) {
        if self.preferences.library_view == view {
            return;
        }
        self.preferences.library_view = view;
        if let Some(pending) = &mut self.pending_preferences {
            pending.library_view = view;
        }
        self.keep_preferences();
    }
    /// Gives the Library's icons squares `size` points wide; `keep` writes it for the next
    /// session (once the slider is let go, not at every step of a drag).
    pub(crate) fn set_library_icon_size(&mut self, size: u8, keep: bool) {
        let size = super::library::grid::snap(f64::from(size));
        self.preferences.library_icon_size = size;
        if let Some(pending) = &mut self.pending_preferences {
            pending.library_icon_size = size;
        }
        if keep {
            self.keep_preferences();
        }
    }
    /// Dobra até: the angle Desdobrar joins faces up to, in degrees.
    pub(crate) fn unfold_angle(&self) -> u8 {
        self.preferences.unfold_angle
    }
    /// Sets Dobra até and keeps it for the next session, as [`Self::set_record_on_move`] does.
    pub(crate) fn set_unfold_angle(&mut self, angle: u8) {
        if self.preferences.unfold_angle == angle {
            return;
        }
        self.preferences.unfold_angle = angle;
        if let Some(pending) = &mut self.pending_preferences {
            pending.unfold_angle = angle;
        }
        self.keep_preferences();
    }
    /// Keeps for the next session what the person changed in the options of the paint tools,
    /// once the button is up: not at every step of a drag on a field.
    pub(super) fn keep_paint_options(&mut self, ctx: &egui::Context) {
        let kept = self.studio.kept_options();
        if self.preferences.paint == kept || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        self.preferences.paint = kept;
        if let Some(pending) = &mut self.pending_preferences {
            pending.paint = kept;
        }
        self.keep_preferences();
    }
    fn keep_preferences(&mut self) {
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
    /// Takes the preferences of `other` from the file it would leave for the next session, as
    /// an editor opened after it reads them.
    pub(crate) fn qa_open_after(&mut self, other: &Self) {
        let folder = std::env::temp_dir().join(format!("oxy-preferences-{}", new_id()));
        let path = folder.join("interface.json");
        other.preferences.save_to(&path).unwrap();
        self.preferences = Preferences::decode(&std::fs::read(&path).unwrap()).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
    }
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
    fn espelhar_ao_vivo_starts_off_and_is_remembered() {
        assert!(!Preferences::default().mirror_live, "off by default");
        // A file from before it, or with a value of another kind, keeps the rest and leaves it
        // off; it never turns Gravar ao mover on or off.
        let old = Preferences::decode(br#"{"scale_percent":125,"record_on_move":true}"#).unwrap();
        assert!(!old.mirror_live && old.record_on_move);
        let odd = Preferences::decode(br#"{"scale_percent":150,"mirror_live":1}"#).unwrap();
        assert!(!odd.mirror_live);
        assert_eq!(odd.scale_percent, 150);
        let on = Preferences::decode(br#"{"scale_percent":100,"mirror_live":true}"#).unwrap();
        assert!(on.mirror_live && !on.record_on_move);
        // It goes to the file and comes back, for the next session, and so does turning it off.
        let folder = std::env::temp_dir().join(format!("oxy-preferences-{}", new_id()));
        let path = folder.join("interface.json");
        on.save_to(&path).unwrap();
        let read = Preferences::decode(&std::fs::read(&path).unwrap()).unwrap();
        assert!(read.mirror_live && !read.record_on_move);
        let mut off = read;
        off.mirror_live = false;
        off.save_to(&path).unwrap();
        assert!(
            !Preferences::decode(&std::fs::read(&path).unwrap())
                .unwrap()
                .mirror_live
        );
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }
    #[test]
    fn the_library_view_and_its_icon_size_are_remembered() {
        use super::super::library::{View, grid};
        let default = Preferences::default();
        assert_eq!(default.library_view, View::List, "a list by default");
        assert_eq!(default.library_icon_size, grid::DEFAULT);
        // A file from before them, or with values of another kind, keeps the rest.
        let old = Preferences::decode(br#"{"scale_percent":125,"mirror_live":true}"#).unwrap();
        assert_eq!(
            (old.library_view, old.library_icon_size, old.mirror_live),
            (View::List, 72, true)
        );
        let odd = Preferences::decode(
            br#"{"scale_percent":150,"library_view":true,"library_icon_size":"grande"}"#,
        )
        .unwrap();
        assert_eq!((odd.library_view, odd.library_icon_size), (View::List, 72));
        assert_eq!(odd.scale_percent, 150);
        // A size off the slider's steps, or beyond its ends, takes the nearest step.
        for (written, read) in [(77., 80), (10., 48), (500., 112), (104., 104)] {
            let json = format!(r#"{{"scale_percent":100,"library_icon_size":{written}}}"#);
            assert_eq!(
                Preferences::decode(json.as_bytes())
                    .unwrap()
                    .library_icon_size,
                read
            );
        }
        // Icons and their size go to the file and come back; so does the list again.
        let folder = std::env::temp_dir().join(format!("oxy-preferences-{}", new_id()));
        let path = folder.join("interface.json");
        let mut icons = Preferences {
            library_view: View::Icons,
            library_icon_size: 112,
            ..Preferences::default()
        };
        icons.save_to(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(r#""library_view": "icones""#), "{text}");
        let read = Preferences::decode(text.as_bytes()).unwrap();
        assert_eq!(
            (read.library_view, read.library_icon_size),
            (View::Icons, 112)
        );
        assert!(!read.mirror_live && !read.record_on_move);
        icons.library_view = View::List;
        icons.save_to(&path).unwrap();
        let read = Preferences::decode(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            (read.library_view, read.library_icon_size),
            (View::List, 112)
        );
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }
    #[test]
    fn the_options_of_formas_gradiente_and_carimbo_are_remembered() {
        use crate::studio::{BANDS, KeptOptions, THICKNESS};
        use oxy_core::painting::ShapeKind;
        // A file from before them, or with values of another kind, keeps the rest.
        let default = KeptOptions::default();
        let old = Preferences::decode(br#"{"scale_percent":125,"mirror_live":true}"#).unwrap();
        assert_eq!((old.paint, old.mirror_live), (default, true));
        assert_eq!(
            (default.shape, default.outline, default.thickness),
            (ShapeKind::Rect, false, 2)
        );
        assert_eq!(
            (default.fade, default.banded, default.bands),
            (false, false, 4)
        );
        assert!(!default.whole_piece && !default.stamp_fixed);
        for odd in [
            r#""paint_shape":"estrela","paint_shape_outline":1,"paint_shape_thickness":"grossa""#,
            r#""paint_shape":7,"paint_shape_outline":null,"paint_shape_thickness":[3]"#,
            r#""paint_gradient_transparent":"sim","paint_gradient_banded":1,"paint_gradient_bands":"8""#,
            r#""paint_gradient_whole_piece":null,"paint_gradient_bands":{}"#,
            r#""paint_stamp_fixed":"fixo""#,
            r#""paint_stamp_fixed":1"#,
        ] {
            let json = format!(r#"{{"scale_percent":150,{odd}}}"#);
            let read = Preferences::decode(json.as_bytes()).unwrap();
            assert_eq!((read.paint, read.scale_percent), (default, 150), "{odd}");
        }
        // A thickness out of range takes the nearest one, in whole pixels.
        for (written, read) in [("0", 1), ("-9", 1), ("2.6", 3), ("64", 64), ("1e30", 64)] {
            let json = format!(r#"{{"scale_percent":100,"paint_shape_thickness":{written}}}"#);
            let paint = Preferences::decode(json.as_bytes()).unwrap().paint;
            assert_eq!(paint.thickness, read, "{written}");
            assert!(THICKNESS.contains(&paint.thickness));
        }
        // And so does the number of bands.
        for (written, read) in [("0", 2), ("-9", 2), ("5.4", 5), ("256", 256), ("1e30", 256)] {
            let json = format!(r#"{{"scale_percent":100,"paint_gradient_bands":{written}}}"#);
            let paint = Preferences::decode(json.as_bytes()).unwrap().paint;
            assert_eq!(paint.bands, read, "{written}");
            assert!(BANDS.contains(&paint.bands));
        }
        let folder = std::env::temp_dir().join(format!("oxy-preferences-{}", new_id()));
        let path = folder.join("interface.json");
        for shape in [ShapeKind::Ellipse, ShapeKind::Rect] {
            let paint = KeptOptions {
                shape,
                outline: shape == ShapeKind::Ellipse,
                thickness: 5,
                fade: shape == ShapeKind::Rect,
                banded: shape == ShapeKind::Ellipse,
                bands: 17,
                whole_piece: shape == ShapeKind::Rect,
                stamp_fixed: shape == ShapeKind::Ellipse,
            };
            let preferences = Preferences {
                paint,
                ..Preferences::default()
            };
            preferences.save_to(&path).unwrap();
            let read = Preferences::decode(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(read.paint, paint);
        }
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }
    #[test]
    fn the_angle_of_desdobrar_starts_at_36_and_is_remembered() {
        let old = Preferences::decode(br#"{"scale_percent":125,"mirror_live":true}"#).unwrap();
        assert_eq!((old.unfold_angle, old.mirror_live), (36, true));
        assert_eq!(Preferences::default().unfold_angle, 36);
        // What is not an angle the field takes gives the one it starts with, and the rest stays.
        for odd in [
            "181", "-1", "300", "20.5", "1e30", "null", "\"45\"", "[45]", "true",
        ] {
            let json = format!(r#"{{"scale_percent":150,"uv_unfold_angle":{odd}}}"#);
            let read = Preferences::decode(json.as_bytes()).unwrap();
            assert_eq!((read.unfold_angle, read.scale_percent), (36, 150), "{odd}");
        }
        let folder = std::env::temp_dir().join(format!("oxy-preferences-{}", new_id()));
        let path = folder.join("interface.json");
        for unfold_angle in [0, 20, 45, 180] {
            let preferences = Preferences {
                unfold_angle,
                ..Preferences::default()
            };
            preferences.save_to(&path).unwrap();
            let read = Preferences::decode(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(read.unfold_angle, unfold_angle);
        }
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }
    #[test]
    fn the_proportional_settings_round_trip_but_never_the_switch() {
        // An older file: an automatic radius, the soft shape and only the connected part.
        let old = Preferences::decode(br#"{"scale_percent":125,"tool_names":true}"#).unwrap();
        assert!(!old.proportional_radius_set);
        assert_eq!(old.proportional_falloff, Falloff::Smooth);
        assert!(old.proportional_connected);
        let mut chosen = old.clone();
        chosen.proportional_radius = 0.37;
        chosen.proportional_radius_set = true;
        chosen.proportional_falloff = Falloff::Round;
        chosen.proportional_connected = false;
        let folder = std::env::temp_dir().join(format!("oxy-preferences-{}", new_id()));
        let path = folder.join("interface.json");
        chosen.save_to(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let loaded = Preferences::decode(&bytes).unwrap();
        assert_eq!(loaded.proportional_radius, 0.37);
        assert!(loaded.proportional_radius_set);
        assert_eq!(loaded.proportional_falloff, Falloff::Round);
        assert!(!loaded.proportional_connected);
        assert_eq!((loaded.scale_percent, loaded.tool_names), (125, true));
        // The file keeps the settings, and no key says whether the switch was on.
        let written: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let mut keys: Vec<&str> = written
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .filter(|key| key.starts_with("proportional"))
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "proportional_connected",
                "proportional_falloff",
                "proportional_radius",
                "proportional_radius_set"
            ]
        );
        assert_eq!(written["proportional_falloff"], "redonda");
        // An automatic radius is not written: the next piece gives its own.
        let mut automatic = loaded;
        automatic.proportional_radius_set = false;
        automatic.save_to(&path).unwrap();
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(written.get("proportional_radius").is_none(), "{written}");
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }
    #[test]
    fn a_bad_proportional_value_keeps_the_other_preferences() {
        let odd = Preferences::decode(
            br#"{"scale_percent":150,"navigation_speed":9.5,"record_on_move":true,
                "proportional_radius":"grande","proportional_radius_set":true,
                "proportional_falloff":"quadrada","proportional_connected":"sim"}"#,
        )
        .unwrap();
        assert_eq!(odd.scale_percent, 150);
        assert_eq!(odd.navigation_speed, 9.5);
        assert!(odd.record_on_move);
        // A broken radius stays automatic, whatever the flag says.
        assert!(!odd.proportional_radius_set);
        assert_eq!(odd.proportional_falloff, Falloff::Smooth);
        assert!(odd.proportional_connected);
        // Out of range, it comes back inside it; a flag of another kind is no choice.
        let far = Preferences::decode(
            br#"{"scale_percent":100,"proportional_radius":1000,"proportional_radius_set":true}"#,
        )
        .unwrap();
        assert_eq!(far.proportional_radius, MAX_RADIUS);
        assert!(far.proportional_radius_set);
        let tiny = Preferences::decode(
            br#"{"scale_percent":100,"proportional_radius":0,"proportional_radius_set":"sim"}"#,
        )
        .unwrap();
        assert_eq!(tiny.proportional_radius, MIN_RADIUS);
        assert!(!tiny.proportional_radius_set);
        let pointed =
            Preferences::decode(br#"{"scale_percent":100,"proportional_falloff":"pontuda"}"#)
                .unwrap();
        assert_eq!(pointed.proportional_falloff, Falloff::Sharp);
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
