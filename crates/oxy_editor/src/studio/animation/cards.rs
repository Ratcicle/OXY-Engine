//! The Properties panel while animating: the selected piece, the key or keys selected (or the
//! pose being made) and the animation itself.
use super::keys_menu::{INTERPOLATIONS, KeyOp};
use super::{EPSILON, Rename};
use crate::{
    app::Editor,
    icons::{self, Icon},
    theme, widgets,
};
use egui::{Rect, Sense, Vec2};
use oxy_core::{
    animation::{Clip, Interpolation, keys::KeySelection},
    document::Transform,
};

/// What Suave costs, under its segment.
pub(crate) const SMOOTH_NOTE: &str = "Projetos com Suave não abrem na 0.7.0.";

/// The name being typed in the card of event `index` of `clip`, and the event's name as the
/// card last saw or wrote it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct EventName {
    clip: oxy_core::document::Id,
    index: usize,
    seen: String,
    text: String,
}

impl EventName {
    /// Keeps the name being typed while the card shows the same event under the name it left
    /// it with; starts over from `name` for another event, or when something else renamed this
    /// one (an undo, an agent), so an undone rename does not come back.
    pub(super) fn follow(buffer: &mut Option<Self>, clip: &str, index: usize, name: &str) {
        if buffer
            .as_ref()
            .is_none_or(|b| b.clip != clip || b.index != index || b.seen != name)
        {
            *buffer = Some(Self {
                clip: clip.to_owned(),
                index,
                seen: name.to_owned(),
                text: name.to_owned(),
            });
        }
    }
    /// Writes the name typed into `name` when it is one and differs; whether it did.
    pub(super) fn apply(&mut self, name: &mut String) -> bool {
        let typed = self.text.trim();
        if typed.is_empty() || *name == typed {
            return false;
        }
        *name = typed.to_owned();
        self.seen = name.clone();
        true
    }
}

impl Editor {
    /// The inspector while animating: the selected piece, its pose or key, and the clip.
    pub(crate) fn animation_properties_panel(&mut self, ctx: &egui::Context) {
        properties_panel(ctx, |ui| {
            self.animation_piece_header(ui);
            let Some(mut clip) = self.chosen_animation().cloned() else {
                widgets::hint(
                    ui,
                    if self.studio.owner.is_some() {
                        "Este modelo ainda não tem animações. Crie uma na linha do tempo."
                    } else {
                        "Selecione uma raiz, grupo ou peça para começar."
                    },
                );
                return;
            };
            let old = clip.clone();
            self.animation_properties(ui, &mut clip);
            self.animation_clip_card(ui, &mut clip);
            if clip != old {
                // The card changed the clip itself: a recording gesture still held by a field
                // would write its own start over the change.
                self.studio.animation.record = None;
                self.store_animation(clip);
            }
        });
    }
    fn animation_piece_header(&mut self, ui: &mut egui::Ui) {
        let Some(entity) = self
            .selected
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .cloned()
        else {
            widgets::hint(ui, "Nenhuma peça selecionada.");
            return;
        };
        ui.horizontal(|ui| {
            let (tile, _) = ui.allocate_exact_size(Vec2::splat(26.), Sense::hover());
            ui.painter().rect_filled(tile, 6., theme::ACCENT_SOFT);
            icons::paint(
                ui,
                Rect::from_center_size(tile.center(), Vec2::splat(15.)),
                crate::app::entity_icon(&entity),
                theme::ACCENT_BRIGHT,
            );
            ui.add(
                egui::Label::new(egui::RichText::new(&entity.name).font(theme::medium(13.5)))
                    .truncate(),
            );
        });
        let owner = self
            .studio
            .owner
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .map(|owner| owner.name.clone());
        let clip = self.chosen_animation().map(|clip| clip.name.clone());
        let line = match (owner, clip) {
            (Some(owner), Some(clip)) => format!("Modelo {owner} · animação {clip}"),
            (Some(owner), None) => format!("Modelo {owner}"),
            _ => String::new(),
        };
        if !line.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(34.);
                ui.add(
                    egui::Label::new(egui::RichText::new(line).size(12.).color(theme::TEXT_MUTED))
                        .truncate(),
                );
            });
        }
        ui.add_space(4.);
    }
    fn animation_properties(&mut self, ui: &mut egui::Ui, clip: &mut Clip) {
        let selection = self.studio.animation.selection.clone();
        let keys = selection.resolve(clip);
        let events = selection.resolve_events(clip);
        match (keys.as_slice(), events.as_slice()) {
            ([(track, key)], []) => self.key_card(ui, clip, *track, *key),
            ([], [event]) => self.event_card(ui, clip, *event),
            ([], []) => self.pose_card(ui),
            _ => self.keys_card(ui, clip, &selection, keys.len() + events.len()),
        }
    }
    /// One key: its instant, its pose, how it goes on to the next one, copy and delete.
    fn key_card(&mut self, ui: &mut egui::Ui, clip: &mut Clip, track: usize, index: usize) {
        let duration = clip.duration;
        let target = clip.tracks[track].target.clone();
        let time = clip.tracks[track].keyframes[index].time;
        let other_times: Vec<f32> = clip.tracks[track]
            .keyframes
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, key)| key.time)
            .collect();
        let free = self.studio.animation.drafts.is_empty();
        let mirrors = self.key_card_mirrors(time);
        let key = &mut clip.tracks[track].keyframes[index];
        let mut queued = None;
        let mut posed = None;
        widgets::panel_card(
            ui,
            Icon::Keyframe,
            "Quadro-chave",
            &format!("{time:.2} s"),
            true,
            |ui| {
                let changed = widgets::property_row(
                    ui,
                    "Instante",
                    "Momento do quadro na animação.",
                    |ui| {
                        ui.add_sized(
                            [ui.available_width(), theme::CONTROL_HEIGHT],
                            egui::DragValue::new(&mut key.time)
                                .range(0.0..=duration)
                                .speed(1.0 / 60.0)
                                .max_decimals(3)
                                .suffix(" s"),
                        )
                        .changed()
                    },
                );
                if changed {
                    if other_times
                        .iter()
                        .any(|other| (*other - key.time).abs() < EPSILON)
                    {
                        key.time = time;
                        self.studio.animation.message =
                            "Já existe um quadro neste instante. O quadro anterior foi preservado."
                                .into();
                    }
                    self.studio.animation.selection = KeySelection::key(&target, key.time);
                    self.studio.animation.time = key.time;
                }
                let before = key.transform.clone();
                edit_pose(ui, &mut key.transform);
                if mirrors && key.transform != before {
                    // The gesture writes it, with the partner's: not this copy of the clip.
                    posed = Some(std::mem::replace(&mut key.transform, before));
                }
                interpolation_row(
                    ui,
                    "Linear interpola até o quadro seguinte; Manter segura esta pose até ele; \
                     Suave passa pelos quadros numa curva, sem quinas.",
                    true,
                    &mut key.interpolation,
                    &INTERPOLATIONS,
                );
                if key.interpolation == Interpolation::Smooth {
                    widgets::hint(ui, SMOOTH_NOTE);
                }
                ui.add_space(2.);
                ui.horizontal(|ui| {
                    let width =
                        ((ui.available_width() - ui.spacing().item_spacing.x) / 2.).max(40.);
                    if ui
                        .add_sized([width, 26.], egui::Button::new("Copiar quadro"))
                        .on_hover_text("Copia este quadro (Ctrl+C).")
                        .clicked()
                    {
                        queued = Some(KeyOp::Copy);
                    }
                    if ui
                        .add_enabled(
                            free,
                            egui::Button::new(
                                egui::RichText::new("Excluir quadro").color(theme::ERROR),
                            )
                            .min_size(Vec2::new(width, 26.)),
                        )
                        .on_hover_text("Exclui este quadro (Delete).")
                        .on_disabled_hover_text(super::DRAFTS)
                        .clicked()
                    {
                        queued = Some(KeyOp::Delete);
                    }
                });
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Voltar à pose provisória")
                                .color(theme::ACCENT_BRIGHT),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    self.studio.animation.selection = KeySelection::default();
                }
            },
        );
        if let Some(posed) = posed {
            let key = clip.tracks[track].keyframes[index].transform.clone();
            self.pose_animation_key(&target, &key, posed);
        }
        if let Some(op) = queued {
            self.studio.animation.queued.push(op);
        }
    }
    /// Several keys: their span, how they all go on to the next one, copy, reverse and delete.
    fn keys_card(
        &mut self,
        ui: &mut egui::Ui,
        clip: &Clip,
        selection: &KeySelection,
        count: usize,
    ) {
        let span = selection.span(clip).map_or_else(String::new, span_text);
        let menu = self.menu_state(clip);
        let free = !menu.drafts;
        let mut queued = None;
        widgets::panel_card(
            ui,
            Icon::Keyframe,
            &format!("{count} quadros"),
            &span,
            true,
            |ui| {
                if menu.keys > 0 {
                    // Mixed keys show no segment chosen, so that any of the three applies.
                    let mut chosen = menu.interpolation;
                    let items = INTERPOLATIONS.map(|(value, name)| (Some(value), name));
                    if interpolation_row(
                        ui,
                        "Vale para todos os quadros selecionados.",
                        free,
                        &mut chosen,
                        &items,
                    ) && let Some(chosen) = chosen
                    {
                        queued = Some(KeyOp::Interpolation(chosen));
                    }
                    if menu.interpolation.is_none() {
                        widgets::hint(
                            ui,
                            "Os quadros selecionados vão ao próximo de jeitos diferentes.",
                        );
                    }
                    if menu.interpolation == Some(Interpolation::Smooth) {
                        widgets::hint(ui, SMOOTH_NOTE);
                    }
                }
                ui.add_space(2.);
                ui.horizontal(|ui| {
                    // Rounded down: three widths rounded up to the pixel grid add up to more
                    // than the row.
                    let width = ((ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.)
                        .floor()
                        .max(36.);
                    for (label, op, danger) in [
                        ("Copiar", KeyOp::Copy, false),
                        ("Inverter", KeyOp::Reverse, false),
                        ("Excluir", KeyOp::Delete, true),
                    ] {
                        let text = if danger {
                            egui::RichText::new(label).color(theme::ERROR)
                        } else {
                            egui::RichText::new(label)
                        };
                        let response = ui
                            .add_enabled(
                                free,
                                egui::Button::new(text).min_size(Vec2::new(width, 26.)),
                            )
                            .on_disabled_hover_text(super::DRAFTS);
                        icons::register_qa(ui, &format!("{label} os quadros"), response.rect);
                        if response.clicked() {
                            queued = Some(op);
                        }
                    }
                });
            },
        );
        if let Some(op) = queued {
            self.studio.animation.queued.push(op);
        }
    }
    /// One event: its name, its instant, copy and delete.
    fn event_card(&mut self, ui: &mut egui::Ui, clip: &mut Clip, index: usize) {
        let duration = clip.duration;
        let clip_id = clip.id.clone();
        let event = &mut clip.events[index];
        let mut queued = None;
        widgets::panel_card(ui, Icon::Flag, "Evento de animação", "", false, |ui| {
            EventName::follow(
                &mut self.studio.animation.event_name,
                &clip_id,
                index,
                &event.name,
            );
            widgets::property_row(
                ui,
                "Nome",
                "Nome lido pelo nó Marcador de animação.",
                |ui| {
                    let buffer = self.studio.animation.event_name.as_mut().unwrap();
                    ui.add(
                        egui::TextEdit::singleline(&mut buffer.text)
                            .desired_width(ui.available_width()),
                    );
                    if buffer.apply(&mut event.name) {
                        // The selection follows the marker by its name.
                        self.studio.animation.selection =
                            KeySelection::event(event.time, &event.name);
                    }
                },
            );
            if self
                .studio
                .animation
                .event_name
                .as_ref()
                .is_some_and(|buffer| buffer.text.trim().is_empty())
            {
                widgets::hint(
                    ui,
                    "Informe um nome; o nome anterior fica preservado até lá.",
                );
            }
            let moved = widgets::property_row(ui, "Instante", "", |ui| {
                ui.add_sized(
                    [ui.available_width(), theme::CONTROL_HEIGHT],
                    egui::DragValue::new(&mut event.time)
                        .range(0.0..=duration)
                        .speed(1.0 / 60.0)
                        .max_decimals(3)
                        .suffix(" s"),
                )
                .changed()
            });
            if moved {
                self.studio.animation.time = event.time;
                self.studio.animation.selection = KeySelection::event(event.time, &event.name);
            }
            widgets::hint(
                ui,
                "O jogo emite este evento ao passar pelo instante. Use Marcador de animação na \
                 Lógica para reagir a ele.",
            );
            ui.horizontal(|ui| {
                let width = ((ui.available_width() - ui.spacing().item_spacing.x) / 2.).max(40.);
                if ui
                    .add_sized([width, 26.], egui::Button::new("Copiar evento"))
                    .clicked()
                {
                    queued = Some(KeyOp::Copy);
                }
                if ui
                    .add_sized(
                        [width, 26.],
                        egui::Button::new(
                            egui::RichText::new("Excluir evento").color(theme::ERROR),
                        ),
                    )
                    .clicked()
                {
                    queued = Some(KeyOp::Delete);
                }
            });
        });
        if let Some(op) = queued {
            self.studio.animation.queued.push(op);
        }
    }
    /// No key selected: the pose being made of the selected piece, which + Quadro-chave records
    /// (while recording on move, a change here writes the key at once).
    fn pose_card(&mut self, ui: &mut egui::Ui) {
        let pending = !self.studio.animation.drafts.is_empty();
        let recording = self.recording();
        let trailing = format!("{:.2} s", self.studio.animation.time);
        let (title, hint) = if recording {
            (
                "Pose",
                "Ajuste a peça na cena ou aqui: o quadro vai para o cursor na hora.",
            )
        } else {
            (
                "Pose provisória",
                "Ajuste a peça na cena ou aqui e grave com + Quadro-chave. A pose-base do modelo \
                 fica preservada.",
            )
        };
        let mut queued = None;
        widgets::panel_card(ui, Icon::Person, title, &trailing, pending, |ui| {
            widgets::hint(ui, hint);
            if let Some(id) = self.selected.clone()
                && let Some(mut transform) = self.animation_draft_transform(&id)
            {
                let before = transform.clone();
                edit_pose(ui, &mut transform);
                if transform != before {
                    self.pose_animation_piece(&id, transform);
                }
                if self.studio.animation.copied.is_some()
                    && ui
                        .add_enabled(!pending, egui::Button::new("Colar quadro"))
                        .on_hover_text("Cola o quadro copiado no cursor, na peça selecionada.")
                        .on_disabled_hover_text(super::DRAFTS)
                        .clicked()
                {
                    queued = Some(KeyOp::Paste);
                }
            } else {
                widgets::hint(ui, "Selecione uma peça, raiz ou grupo.");
            }
        });
        if let Some(op) = queued {
            self.studio.animation.queued.push(op);
        }
    }
    /// Name, length, repetition and Tocar ao iniciar of the chosen animation.
    fn animation_clip_card(&mut self, ui: &mut egui::Ui, clip: &mut Clip) {
        let end = clip
            .tracks
            .iter()
            .flat_map(|track| track.keyframes.iter().map(|key| key.time))
            .chain(clip.events.iter().map(|event| event.time))
            .fold(
                self.studio.animation.draft_time.unwrap_or(0.1).max(0.1),
                f32::max,
            );
        widgets::open_card(ui, "animation_clip", "Animação", |ui| {
            widgets::property_row(ui, "Nome", "Enter confirma · Escape cancela.", |ui| {
                let editing = self
                    .studio
                    .animation
                    .rename
                    .as_ref()
                    .filter(|rename| rename.id == clip.id)
                    .map(|rename| (rename.text.clone(), rename.focus));
                let (mut text, focus) = editing.unwrap_or_else(|| (clip.name.clone(), false));
                let response = ui.add(
                    egui::TextEdit::singleline(&mut text)
                        .id_salt("animation_name")
                        .desired_width(ui.available_width()),
                );
                if focus {
                    response.request_focus();
                }
                if response.changed() || focus {
                    self.studio.animation.rename = Some(Rename {
                        id: clip.id.clone(),
                        text: text.clone(),
                        focus: false,
                    });
                }
                if ui.input(|input| input.key_pressed(egui::Key::Escape)) && response.lost_focus() {
                    self.studio.animation.rename = None;
                } else if response.lost_focus()
                    && let Some(rename) = self.studio.animation.rename.take()
                {
                    let name = rename.text.trim();
                    if rename.id == clip.id && !name.is_empty() {
                        clip.name = name.to_owned();
                    } else if rename.id == clip.id {
                        self.studio.animation.message =
                            "Informe o nome da animação ou pressione Escape para cancelar a renomeação."
                                .into();
                    }
                }
            });
            widgets::property_row(
                ui,
                "Duração",
                "A duração inclui o último quadro e evento. Mova-os antes de encurtar a animação.",
                |ui| {
                    ui.add_sized(
                        [ui.available_width(), theme::CONTROL_HEIGHT],
                        egui::DragValue::new(&mut clip.duration)
                            .range(end..=3600.0)
                            .speed(0.05)
                            .max_decimals(2)
                            .suffix(" s"),
                    );
                },
            );
            widgets::toggle_row(
                ui,
                "Repetir",
                "Ao chegar ao fim, volta ao início e emite novamente os eventos atravessados.",
                &mut clip.looping,
            );
            widgets::hint(
                ui,
                if clip.looping {
                    "Volta ao início e repete os eventos."
                } else {
                    "Para no último instante."
                },
            );
            widgets::toggle_row(
                ui,
                "Tocar ao iniciar",
                "O objeto toca uma animação por vez: ligar aqui desliga nas outras animações dele.",
                &mut clip.play_on_start,
            );
            widgets::hint(ui, "Começa sozinha quando a cena abre.");
        });
    }
}

/// "0.50 – 1.00 s", or "0.50 s" when both ends read the same.
fn span_text((from, to): (f32, f32)) -> String {
    let [from, to] = [from, to].map(|time| format!("{time:.2}"));
    if from == to {
        format!("{to} s")
    } else {
        format!("{from} – {to} s")
    }
}

/// The Properties panel while animating, with `add` for its cards. The panel keeps the width
/// the person gave it: a card asking for more is cut at the edge instead of widening it.
fn properties_panel(ctx: &egui::Context, add: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    widgets::properties_panel(ctx, |ui| {
        widgets::panel_header(ui, "Propriedades", |_| {});
        ui.add_space(8.);
        egui::ScrollArea::vertical().show(ui, |ui| {
            widgets::keep_width(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.;
                add(ui);
            });
        });
    })
    .response
}

/// Até o próximo with its Linear, Manter and Suave beside it: smaller where the panel is
/// narrow, and under the label where even that does not fit. Answers whether one was clicked.
fn interpolation_row<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    hint: &str,
    enabled: bool,
    current: &mut T,
    items: &[(T, &str)],
) -> bool {
    let labels: Vec<&str> = items.iter().map(|(_, label)| *label).collect();
    let width = widgets::segmented_named_width(ui, &labels, true);
    let mut changed = false;
    widgets::property_row_fit(
        ui,
        theme::LABEL_COLUMN,
        "Até o próximo",
        hint,
        width,
        |ui| {
            changed = ui
                .add_enabled_ui(enabled, |ui| widgets::segmented_fit(ui, current, items))
                .inner;
        },
    );
    changed
}

pub(super) fn edit_pose(ui: &mut egui::Ui, transform: &mut Transform) {
    widgets::vec3_row(
        ui,
        "Posição",
        "Distância da origem nos eixos X, Y e Z.",
        &mut transform.position,
        0.02,
        false,
    );
    let mut degrees = transform.rotation.map(f32::to_degrees);
    let previous = degrees;
    widgets::vec3_row(
        ui,
        "Rotação",
        "Giro em graus nos eixos da peça.",
        &mut degrees,
        0.5,
        false,
    );
    if degrees != previous {
        transform.rotation = degrees.map(f32::to_radians);
    }
    widgets::vec3_row(
        ui,
        "Escala",
        "Multiplica o tamanho sem alterar a forma original.",
        &mut transform.scale,
        0.02,
        true,
    );
}

#[cfg(test)]
mod tests {
    use super::EventName;

    /// The card as it runs each frame: follow the event, then the field's text, then apply.
    fn frame(buffer: &mut Option<EventName>, name: &mut String, typed: Option<&str>) -> bool {
        EventName::follow(buffer, "clip", 0, name);
        let buffer = buffer.as_mut().unwrap();
        if let Some(typed) = typed {
            buffer.text = typed.to_owned();
        }
        buffer.apply(name)
    }

    /// A card of the panel, drawn for a test.
    type Card<'a> = &'a dyn Fn(&mut egui::Ui);

    /// The width of the animation's Properties panel, frame after frame, on a window `screen`
    /// wide showing `card`; and whether the cards stayed within the panel every frame.
    fn panel_widths(screen: egui::Vec2, card: Card) -> (Vec<f32>, bool) {
        use egui::{Pos2, Rect};
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut widths = Vec::new();
        let mut inside = true;
        for _ in 0..30 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                let panel = super::properties_panel(ctx, |ui| {
                    // Taken first: a row wider than the room widens max_rect with it.
                    let edge = ui.max_rect().right();
                    card(ui);
                    inside &= ui.min_rect().right() <= edge + 0.01;
                });
                widths.push(panel.rect.width());
            });
        }
        (widths, inside)
    }

    #[test]
    fn the_properties_panel_keeps_its_width_whatever_card_it_shows() {
        use super::*;
        // A pose with a rotation of three decimals, the widest values of the captures.
        let pose = Transform {
            position: [-0.8, 1., 0.],
            rotation: [26.613_f32.to_radians(), -12.345_f32.to_radians(), 0.],
            scale: [0.3, 0.9, 0.3],
            ..Default::default()
        };
        let key = |ui: &mut egui::Ui| {
            widgets::panel_card(ui, Icon::Keyframe, "Quadro-chave", "0.40 s", true, |ui| {
                edit_pose(ui, &mut pose.clone());
                let mut chosen = Interpolation::Smooth;
                interpolation_row(ui, "", true, &mut chosen, &INTERPOLATIONS);
                widgets::hint(ui, SMOOTH_NOTE);
            });
        };
        let keys = |ui: &mut egui::Ui| {
            widgets::panel_card(
                ui,
                Icon::Keyframe,
                "4 quadros",
                "0.50 – 1.00 s",
                true,
                |ui| {
                    let mut chosen = Some(Interpolation::Smooth);
                    let items = INTERPOLATIONS.map(|(value, name)| (Some(value), name));
                    interpolation_row(ui, "", false, &mut chosen, &items);
                    widgets::hint(ui, SMOOTH_NOTE);
                },
            );
        };
        let draft = |ui: &mut egui::Ui| {
            widgets::panel_card(ui, Icon::Person, "Pose provisória", "0.25 s", true, |ui| {
                widgets::hint(
                    ui,
                    "Ajuste a peça na cena ou aqui e grave com + Quadro-chave.",
                );
                edit_pose(ui, &mut pose.clone());
            });
        };
        let cards: [(&str, Card); 3] =
            [("um quadro", &key), ("4 quadros", &keys), ("pose", &draft)];
        // The captures' window, the narrow one, the 1600 one at 160% and ones narrow enough
        // that the fields go under their labels and Até o próximo becomes a drop-down.
        for (screen, fits) in [
            (egui::vec2(1600., 900.), true),
            (egui::vec2(920., 600.), true),
            (egui::vec2(1000., 562.5), true),
            (egui::vec2(700., 500.), true),
            (egui::vec2(560., 400.), true),
        ] {
            for (name, card) in cards {
                let (widths, inside) = panel_widths(screen, card);
                assert!(
                    widths.iter().all(|w| (w - widths[0]).abs() < 0.01),
                    "{name} at {screen:?}: {widths:?}"
                );
                if fits {
                    assert!(inside, "{name} sticks out of the panel at {screen:?}");
                }
            }
        }
        // The default width on the captures' window, not a width already grown.
        assert_eq!(panel_widths(egui::vec2(1600., 900.), &keys).0[0], 290.);
    }

    #[test]
    fn an_undone_event_rename_stays_undone_when_the_event_is_shown_again() {
        let mut buffer = None;
        let mut name = "Impacto".to_owned();
        assert!(!frame(&mut buffer, &mut name, None));
        assert!(frame(&mut buffer, &mut name, Some("Golpe")));
        assert_eq!(name, "Golpe");
        // Ctrl+Z puts the old name back: the card shows it and writes nothing.
        name = "Impacto".to_owned();
        assert!(!frame(&mut buffer, &mut name, None));
        assert_eq!(name, "Impacto");
        assert_eq!(buffer.as_ref().unwrap().text, "Impacto");
        // An empty field keeps the name, and typing goes on from what is typed.
        assert!(!frame(&mut buffer, &mut name, Some("  ")));
        assert!(!frame(&mut buffer, &mut name, None));
        assert_eq!(buffer.as_ref().unwrap().text, "  ");
        assert!(frame(&mut buffer, &mut name, Some(" Golpe ")));
        assert_eq!(name, "Golpe");
        // Another event starts over.
        EventName::follow(&mut buffer, "clip", 1, "Passo");
        assert_eq!(buffer.as_ref().unwrap().text, "Passo");
    }

    #[test]
    fn a_span_of_one_instant_reads_as_one() {
        assert_eq!(super::span_text((0.5, 1.)), "0.50 – 1.00 s");
        assert_eq!(super::span_text((0.3, 0.3)), "0.30 s");
        assert_eq!(super::span_text((0.3, 0.301)), "0.30 s");
    }
}
