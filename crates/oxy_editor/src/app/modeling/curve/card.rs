//! The card "Desenhar curva" in Propriedades: what the curve becomes, its numbers, what it
//! gives and why not, and Aplicar or Cancelar. Each change is a step of the in-tool undo.
use super::tool::{
    self, Field, Kind, LINE_REACH, Origin, Settings, cap_label, ends_hint, half_labels, measures,
};
use super::*;
use crate::widgets::{hint, label_column, property_row_wrap, segmented_fitted, toggle};
use oxy_core::geometry::curve::{
    Half, Line, MAX_RINGS, MAX_SEGMENTS, MAX_SIDES, MAX_THICKNESS, MIN_SIDES, Side,
};

/// The label column, as on the board: the card is narrow and its choices need the room, so a
/// longer label takes a second line, and the choices share the width by their labels.
const COLUMN: f32 = 104.;
/// The views the card offers when the tool starts outside one, first the three most used.
const MAIN_VIEWS: [CameraView; 3] = [CameraView::Front, CameraView::Right, CameraView::Top];
const OTHER_VIEWS: [CameraView; 3] = [CameraView::Back, CameraView::Left, CameraView::Bottom];
/// What to do next while the curve is being drawn, above the footer, by what it becomes.
const HELP_HALF: &str = "Clique para pôr pontos e termine na linha do meio: a outra metade sai \
     espelhada, sem costura. Arraste um ponto para mover; Shift+clique na linha põe um ponto no \
     meio; Backspace tira.";
const HELP_PLATE: &str = "Clique para pôr pontos em volta e clique no primeiro para fechar o \
     contorno. Arraste um ponto para mover; Shift+clique na linha põe um ponto no meio; \
     Backspace tira.";
const HELP_LATHE: &str = "Clique para pôr os pontos do perfil, de um lado do eixo, e dê um duplo \
     clique no último para terminar. Arraste um ponto para mover; Shift+clique na linha põe um \
     ponto no meio; Backspace tira.";
const MIRROR_TIP: &str = "Desenhe só um lado; o outro sai espelhado na linha do meio, sem costura.";
/// Turning Metade espelhada on with points on the far side of the line asks first.
const MIRROR_ASK: &str = "Os pontos do outro lado da linha serão tirados.";
const SEGMENTS_TIP: &str = "Arestas entre dois pontos clicados. 1 deixa retas entre os pontos; \
     trechos entre dois cantos são sempre retos.";
const CROSSING_HINT: &str = "Os trechos em vermelho mostram onde. Aplicar fica desligado até \
     resolver; Ctrl+Z desfaz o último ponto.";
const HALF_HINT: &str =
    "Corta a silhueta no eixo e fica com um lado só: o vaso sai igual, sem redesenhar.";
const THIN: &str = "Espessura muito pequena: sai uma face só.";
const FILL_TIP: &str = "Uma face: cada lado é uma face só, e só a borda tem pontos para mover. \
     Anéis: cópias do contorno por dentro, com pontos para arquear o tampo com a edição \
     proporcional.";

/// The paragraph above the footer while the curve is still being drawn, by what it becomes;
/// none once it is done.
pub(super) fn help_paragraph(kind: Kind, mirrored: bool, finished: bool) -> Option<&'static str> {
    if finished {
        None
    } else if mirrored {
        Some(HELP_HALF)
    } else if kind == Kind::Lathe {
        Some(HELP_LATHE)
    } else {
        Some(HELP_PLATE)
    }
}

/// How a refusal reads on the card: red where the curve is wrong, amber for a whole Torno
/// silhouette, which only asks which half to keep.
pub(super) fn error_color(halves: [bool; 2]) -> egui::Color32 {
    if halves.iter().any(|&h| h) {
        crate::theme::WARNING
    } else {
        crate::theme::ERROR
    }
}

/// What the card asked for this frame, done once it is drawn.
#[derive(Default)]
struct Asked {
    settings: Option<(Settings, Option<Field>)>,
    /// "Destino": Solta (true) or Dentro.
    loose: Option<bool>,
    mirror: Option<bool>,
    /// The answer to "Os pontos do outro lado da linha serão tirados": take them, or keep the
    /// switch off.
    mirror_answer: Option<bool>,
    corner: bool,
    half: Option<Half>,
    view: Option<CameraView>,
    apply: bool,
    cancel: bool,
    frame: bool,
    /// The field being dragged or typed, whose edits join one step.
    active: Option<Field>,
    /// A numeric field is being dragged: the result may wait for its release.
    dragging: bool,
    invalid: bool,
}

/// What the card shows of the result, copied out of the tool.
struct Shown {
    waiting: Option<String>,
    error: Option<String>,
    /// Red marks where the line is wrong, which the card points to.
    marked: bool,
    halves: [bool; 2],
    thin: bool,
    result: Option<(usize, usize, usize, Vec3)>,
}

fn plane_line(from: Origin) -> &'static str {
    match from {
        Origin::Reference => "Plano: no centro da imagem de referência",
        Origin::Piece => "Plano: no centro da peça",
        Origin::Camera => "Plano: no foco da câmera",
    }
}

/// The tip of "Destino", with the name of the piece open in the Studio.
fn destination_tip(parent: &str) -> String {
    format!(
        "Dentro: a peça nova entra em {parent} e se move junto com ela. Solta: vira um objeto \
         separado, no mesmo nível de {parent}, e o Estúdio passa a mostrá-la quando você aplicar."
    )
}

impl Editor {
    pub(in crate::app) fn curve_panel(&mut self, ui: &mut egui::Ui) {
        // A value typed and finished with Enter applies too: the keys were the field's.
        let typing = oxy_render::input::text_input_active(ui.ctx());
        let in_view = self.curve_in_view();
        // What the viewport or the keys changed since the frame began shows now, not a frame
        // later; nothing is built again when nothing changed.
        self.refresh_curve();
        let Some(session) = self.modeling.curve.as_ref() else {
            return;
        };
        let parent = self
            .scene()
            .entity(&session.parent)
            .map(|e| e.name.clone())
            .unwrap_or_default();
        let loose = session.loose;
        let goes = match super::destination(self.scene(), session).flatten() {
            _ if !loose => format!("Entra em: {parent}"),
            Some(id) => format!(
                "Fica solta em: {}",
                self.scene()
                    .entity(&id)
                    .map(|e| e.name.clone())
                    .unwrap_or_default()
            ),
            None => "Fica solta na cena".to_owned(),
        };
        let destination_tip = destination_tip(&parent);
        let tool = &session.tool;
        let mut settings = *tool.settings();
        let frame = tool.frame();
        let mirrored = tool.mirrored();
        let line_shown = tool.line_shown();
        let selected = tool
            .drawing
            .selected
            .and_then(|i| tool.drawing.points.get(i))
            .map(|p| p.corner);
        let mut thickness = tool.thickness();
        let ends = tool.ends();
        let ends_on_axis = tool.ends_on_axis();
        let caps = match tool.core_shape() {
            oxy_core::geometry::curve::Shape::Lathe(lathe) => [lathe.cap_first, lathe.cap_last],
            oxy_core::geometry::curve::Shape::Plate(_) => [false; 2],
        };
        let closed = tool.drawing.closed;
        let help = help_paragraph(settings.kind, mirrored, tool.finished());
        // Metade espelhada asked for, with points it would take away: the card asks first.
        let asking = session
            .ask_mirror
            .then(|| tool.mirror_removes())
            .filter(|&removes| removes > 0);
        let shown = tool.outcome().map_or(
            Shown {
                waiting: None,
                error: None,
                marked: false,
                halves: [false; 2],
                thin: false,
                result: None,
            },
            |o| Shown {
                waiting: o.waiting.clone(),
                error: o.error.clone(),
                // A whole silhouette is red past the axis too, but it asks for a half instead.
                marked: (!o.crossings.is_empty() || !o.across.is_empty())
                    && !o.halves.iter().any(|&h| h),
                halves: o.halves,
                thin: o.thin,
                result: o.placed.as_ref().map(|p| {
                    let data = p.built.mesh.data();
                    (
                        p.built.outline.len(),
                        data.faces.len(),
                        data.vertices.len(),
                        p.built.size,
                    )
                }),
            },
        );
        let valid = shown.result.is_some();
        let mut asked = Asked::default();
        let trailing = if valid { "Em prévia" } else { "Desenhando" };
        crate::widgets::panel_card(
            ui,
            crate::icons::Icon::Curve,
            "Desenhar curva",
            trailing,
            true,
            |ui| {
                let place = match frame {
                    Some(frame) => format!(
                        "Vista {} · {goes}",
                        crate::app::viewport_controls::view_name(frame.view)
                    ),
                    None => goes.clone(),
                };
                hint(ui, &place);
                match frame {
                    None => {
                        crate::widgets::callout(ui, true, "Escolha a vista em que vai desenhar.");
                        view_buttons(ui, &mut asked);
                    }
                    Some(frame) => {
                        hint(ui, plane_line(frame.from));
                        if !in_view {
                            crate::widgets::callout(ui, true, &super::back_to_view(frame.view));
                            let name = crate::app::viewport_controls::view_name(frame.view);
                            if ui.button(format!("Voltar à vista {name}")).clicked() {
                                asked.view = Some(frame.view);
                            }
                        }
                    }
                }
                ui.add_space(2.);
                let column = label_column(
                    ui,
                    &[
                        "Destino",
                        "Resultado",
                        "Metade espelhada",
                        "Linha do meio",
                        "Segmentos por trecho",
                        "Ponto escolhido",
                        "Lado da espessura",
                        "Preenchimento",
                        "Encaixar na grade",
                        "Tampar em cima",
                        "Tampar à esquerda",
                    ],
                )
                .min(COLUMN);
                let fill = |ui: &mut egui::Ui| {
                    ui.spacing_mut().interact_size.x = ui.available_width().max(24.);
                };
                property_row_wrap(ui, column, "Destino", &destination_tip, |ui| {
                    let mut chosen = loose;
                    if segmented_fitted(
                        ui,
                        &mut chosen,
                        &[(false, "Dentro"), (true, "Solta")],
                        ui.available_width(),
                    ) {
                        asked.loose = Some(chosen);
                    }
                });
                property_row_wrap(
                    ui,
                    column,
                    "Resultado",
                    "Placa: o contorno fechado preenchido, com espessura. Torno: o perfil girado em volta do eixo.",
                    |ui| {
                        let changed = segmented_fitted(
                            ui,
                            &mut settings.kind,
                            &[(Kind::Plate, "Placa"), (Kind::Lathe, "Torno")],
                            ui.available_width(),
                        );
                        choice(&settings, &mut asked, changed);
                    },
                );
                if settings.kind == Kind::Plate {
                    property_row_wrap(ui, column, "Metade espelhada", MIRROR_TIP, |ui| {
                        let mut on = settings.mirror;
                        if toggle(ui, &mut on, "Metade espelhada").changed() {
                            asked.mirror = Some(on);
                        }
                        ui.label(
                            egui::RichText::new(if on { "Ligada" } else { "Desligada" }).size(12.5),
                        );
                    });
                    if let Some(removes) = asking {
                        crate::widgets::callout(ui, true, MIRROR_ASK);
                        ui.horizontal_wrapped(|ui| {
                            let take = if removes == 1 {
                                "Tirar 1 ponto".to_owned()
                            } else {
                                format!("Tirar {removes} pontos")
                            };
                            if ui.button(take).clicked() {
                                asked.mirror_answer = Some(true);
                            }
                            if ui.button("Deixar desligada").clicked() {
                                asked.mirror_answer = Some(false);
                            }
                        });
                    }
                }
                if line_shown {
                    let (label, tip) = if mirrored {
                        ("Linha do meio", "Onde a metade desenhada é espelhada.")
                    } else {
                        ("Eixo", "A linha em volta da qual o perfil gira.")
                    };
                    property_row_wrap(ui, column, label, tip, |ui| {
                        let changed = segmented_fitted(
                            ui,
                            &mut settings.line,
                            &[
                                (Line::Vertical, "Vertical"),
                                (Line::Horizontal, "Horizontal"),
                            ],
                            ui.available_width(),
                        );
                        choice(&settings, &mut asked, changed);
                    });
                    property_row_wrap(
                        ui,
                        column,
                        "Posição",
                        "Onde fica a linha, em metros a partir do centro do plano.",
                        |ui| {
                            fill(ui);
                            let response = super::super::numeric::metres(
                                ui,
                                "",
                                &mut settings.axis_offset,
                                0.005,
                                -LINE_REACH..=LINE_REACH,
                                &mut asked.invalid,
                            );
                            field(&mut asked, &settings, &response, Field::Offset);
                        },
                    );
                }
                property_row_wrap(ui, column, "Segmentos por trecho", SEGMENTS_TIP, |ui| {
                    fill(ui);
                    let response = super::super::numeric::integer(
                        ui,
                        "",
                        &mut settings.segments,
                        1..=MAX_SEGMENTS,
                        &mut asked.invalid,
                    );
                    field(&mut asked, &settings, &response, Field::Segments);
                });
                property_row_wrap(
                    ui,
                    column,
                    "Ponto escolhido",
                    "Suave: a linha passa curva pelo ponto. Canto: faz uma quina ali (tecla V).",
                    |ui| {
                        // The key's label after the control, as on the board.
                        let key = egui::RichText::new("V")
                            .size(11.5)
                            .color(crate::theme::TEXT_MUTED);
                        let key = egui::Label::new(key);
                        let key_width = 16.;
                        ui.add_enabled_ui(selected.is_some(), |ui| {
                            let mut corner = selected.unwrap_or(false);
                            let changed = segmented_fitted(
                                ui,
                                &mut corner,
                                &[(false, "Suave"), (true, "Canto")],
                                (ui.available_width() - key_width).max(60.),
                            );
                            if changed && Some(corner) != selected {
                                asked.corner = true;
                            }
                        })
                        .response
                        .on_disabled_hover_text("Clique num ponto da curva para escolhê-lo.");
                        ui.add(key);
                    },
                );
                // The drawing above, what it becomes below, as on the board.
                ui.separator();
                match settings.kind {
                    Kind::Plate => {
                        plate_rows(ui, column, &mut settings, &mut thickness, &mut asked)
                    }
                    Kind::Lathe => lathe_rows(ui, column, &mut settings, ends, &mut asked),
                }
                property_row_wrap(
                    ui,
                    column,
                    "Encaixar na grade",
                    "Os pontos caem na grade da vista. Desligado, seguem o ponteiro, para contornar uma imagem; Alt também tira o encaixe.",
                    |ui| {
                        let response = toggle(ui, &mut settings.snap_grid, "Encaixar na grade");
                        choice(&settings, &mut asked, response.changed());
                        ui.label(
                            egui::RichText::new(if settings.snap_grid {
                                "Ligado"
                            } else {
                                "Desligado"
                            })
                            .size(12.5),
                        );
                    },
                );
                // And the counts and measures under a line of their own.
                ui.separator();
                if let Some((samples, faces, vertices, size)) = shown.result {
                    let what = if settings.kind == Kind::Plate {
                        "contorno"
                    } else {
                        "perfil"
                    };
                    // The ends of a Torno first, above its counts, as on the board.
                    if settings.kind == Kind::Lathe
                        && let Some(text) = ends_hint(ends_on_axis, caps, settings.line)
                    {
                        hint(ui, &text);
                    }
                    hint(ui, &format!("{samples} pontos no {what}"));
                    hint(
                        ui,
                        &format!("Resultado: {faces} faces, {vertices} vértices"),
                    );
                    hint(ui, &measures(size));
                    if shown.thin {
                        hint(ui, THIN);
                    }
                } else if let Some(waiting) = &shown.waiting {
                    hint(ui, waiting);
                }
                if let Some(error) = &shown.error {
                    ui.colored_label(error_color(shown.halves), error);
                    if shown.marked {
                        hint(ui, CROSSING_HINT);
                    }
                    if closed && shown.halves.iter().any(|&h| h) {
                        let labels = half_labels(settings.line);
                        half_buttons(ui, labels, shown.halves, &mut asked);
                        hint(ui, HALF_HINT);
                    }
                }
                let disabled = shown
                    .error
                    .as_deref()
                    .or(shown.waiting.as_deref())
                    .unwrap_or("Termine a curva primeiro.");
                if let Some(help) = help {
                    ui.add_space(2.);
                    hint(ui, help);
                }
                let footer = crate::widgets::preview_footer(ui, valid, disabled, 26., |ui| {
                    asked.frame =
                        crate::icons::small(ui, crate::icons::Icon::Frame, "Enquadrar curva", 26.)
                            .clicked();
                });
                match footer {
                    Some(true) => asked.apply = true,
                    Some(false) => asked.cancel = true,
                    None => {}
                }
            },
        );
        let enter = typing && ui.input(|i| i.key_pressed(egui::Key::Enter));
        self.answer_card(asked, enter);
    }
    /// Does what the card asked for.
    fn answer_card(&mut self, asked: Asked, enter: bool) {
        if asked.invalid {
            self.warn(
                "Valor inválido: o valor anterior ficou. Informe um número dentro dos limites do campo.",
            );
        }
        if asked.cancel {
            self.cancel_mesh_operation();
            return;
        }
        if let Some(view) = asked.view {
            self.camera.apply_view(view);
        }
        if let Some(loose) = asked.loose {
            self.modeling.curve_loose = loose;
            if let Some(session) = self.modeling.curve.as_mut() {
                session.loose = loose;
            }
        }
        let mut removed = 0;
        let mut refused = None;
        let drawn = self.curve_drawn();
        if let Some(session) = self.modeling.curve.as_mut() {
            // The line held by its tab in the view joins one step, as the field does.
            let line_held = matches!(session.pointer.press, Some(super::gesture::Press::Line(_)));
            let tool = &mut session.tool;
            match (asked.mirror, asked.mirror_answer) {
                // Points on the other side would go: the card asks first.
                (Some(true), _) if tool.mirror_removes() > 0 => session.ask_mirror = true,
                (Some(on), _) => {
                    session.ask_mirror = false;
                    removed = tool.set_mirror(on);
                }
                (None, Some(take)) => {
                    session.ask_mirror = false;
                    if take {
                        removed = tool.set_mirror(true);
                    }
                }
                // Nothing left on the other side (an undo took it): nothing to ask.
                (None, None) => session.ask_mirror &= tool.mirror_removes() > 0,
            }
            tool.hold_field(asked.dragging);
            if let Some((mut settings, field)) = asked.settings {
                // The switch's own change is not to be undone by the copy of the rows.
                settings.mirror = tool.settings().mirror;
                tool.set_settings(settings, field);
            }
            if asked.corner {
                tool.toggle_selected_corner();
            }
            if let Some(which) = asked.half {
                refused = tool.use_half(which).err();
            }
            tool.keep_field(asked.active.or(line_held.then_some(Field::Offset)));
        }
        if let Some(reason) = refused {
            self.warn(reason);
        }
        if removed > 0 {
            self.inform(format!(
                "{} do outro lado da linha {}; Ctrl+Z traz de volta.",
                if removed == 1 {
                    "1 ponto".to_owned()
                } else {
                    format!("{removed} pontos")
                },
                if removed == 1 { "saiu" } else { "saíram" }
            ));
        }
        // The result of the values just changed, also before it is applied.
        let ready = self.refresh_curve();
        // The view may have drawn this frame before the card changed the curve.
        if self.curve_drawn() != drawn {
            self.context.request_repaint();
        }
        if asked.frame {
            self.frame_curve();
        }
        // Enter at the end of a value applies only a curve that has a result; Aplicar is only
        // enabled then.
        if asked.apply || enter && ready {
            self.apply_curve();
        }
    }
}

/// Records a choice of a segmented control or a switch, a step of its own.
fn choice(settings: &Settings, asked: &mut Asked, changed: bool) {
    if changed {
        asked.settings = Some((*settings, None));
    }
}

/// Records an edit of a numeric `field`, and whether it is still being dragged or typed.
fn field(asked: &mut Asked, settings: &Settings, response: &egui::Response, which: Field) {
    if response.changed() {
        asked.settings = Some((*settings, Some(which)));
    }
    if response.dragged() || response.has_focus() {
        asked.active = Some(which);
    }
    asked.dragging |= response.dragged();
}

/// Frente, Direita and Topo, and the other three in a menu.
fn view_buttons(ui: &mut egui::Ui, asked: &mut Asked) {
    use crate::app::viewport_controls::{view_name, view_shortcut};
    ui.horizontal_wrapped(|ui| {
        for view in MAIN_VIEWS {
            if ui
                .add(egui::Button::new(view_name(view)).shortcut_text(view_shortcut(view)))
                .clicked()
            {
                asked.view = Some(view);
            }
        }
        ui.menu_button("Outras", |ui| {
            for view in OTHER_VIEWS {
                if ui
                    .add(egui::Button::new(view_name(view)).shortcut_text(view_shortcut(view)))
                    .clicked()
                {
                    asked.view = Some(view);
                    ui.close();
                }
            }
        });
    });
}

/// "Usar a metade da direita" and "Usar a da esquerda" side by side on one row, each half the
/// card's width; a name longer than its half takes a second line, and both buttons are then
/// as tall, rather than cut short.
fn half_buttons(ui: &mut egui::Ui, labels: [&str; 2], halves: [bool; 2], asked: &mut Asked) {
    let gap = ui.spacing().item_spacing.x;
    let width = ((ui.available_width() - gap) / 2.).floor();
    let padding = ui.spacing().button_padding;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let tallest = labels
        .iter()
        .map(|label| {
            ui.painter()
                .layout(
                    (*label).to_owned(),
                    font.clone(),
                    egui::Color32::WHITE,
                    width - 2. * padding.x,
                )
                .size()
                .y
        })
        .fold(0., f32::max);
    let size = egui::vec2(
        width,
        (tallest + 2. * padding.y).max(crate::theme::CONTROL_HEIGHT),
    );
    ui.horizontal(|ui| {
        for ((which, label), available) in [Half::Positive, Half::Negative]
            .into_iter()
            .zip(labels)
            .zip(halves)
        {
            let clicked = ui
                .allocate_ui(size, |ui| {
                    ui.add_enabled(available, egui::Button::new(label).wrap().min_size(size))
                })
                .inner
                .clicked();
            if clicked {
                asked.half = Some(which);
            }
        }
    });
}

fn plate_rows(
    ui: &mut egui::Ui,
    column: f32,
    settings: &mut Settings,
    thickness: &mut f32,
    asked: &mut Asked,
) {
    let fill = |ui: &mut egui::Ui| {
        ui.spacing_mut().interact_size.x = ui.available_width().max(24.);
    };
    property_row_wrap(
        ui,
        column,
        "Espessura",
        "Em metros. 0 deixa uma face só, para uma placa fina.",
        |ui| {
            fill(ui);
            let response = super::super::numeric::metres(
                ui,
                "",
                thickness,
                0.005,
                0. ..=MAX_THICKNESS,
                &mut asked.invalid,
            );
            if response.changed() {
                settings.thickness = Some(*thickness);
            }
            field(asked, settings, &response, Field::Thickness);
        },
    );
    property_row_wrap(
        ui,
        column,
        "Lado da espessura",
        "Para onde a espessura cresce a partir do desenho: Atrás é para longe da câmera.",
        |ui| {
            if segmented_fitted(
                ui,
                &mut settings.side,
                &[
                    (Side::Back, "Atrás"),
                    (Side::Center, "Centro"),
                    (Side::Front, "Frente"),
                ],
                ui.available_width(),
            ) {
                asked.settings = Some((*settings, None));
            }
        },
    );
    property_row_wrap(
        ui,
        column,
        "Laterais",
        "Lisas: a borda parece redonda. Facetadas: cada face da borda aparece.",
        |ui| {
            if segmented_fitted(
                ui,
                &mut settings.smooth_walls,
                &[(true, "Lisas"), (false, "Facetadas")],
                ui.available_width(),
            ) {
                asked.settings = Some((*settings, None));
            }
        },
    );
    property_row_wrap(ui, column, "Preenchimento", FILL_TIP, |ui| {
        if segmented_fitted(
            ui,
            &mut settings.fill_rings,
            &[(false, "Uma face"), (true, "Anéis")],
            ui.available_width(),
        ) {
            asked.settings = Some((*settings, None));
        }
    });
    if settings.fill_rings {
        property_row_wrap(
            ui,
            column,
            "Anéis",
            "Quantas cópias do contorno por dentro, de 1 a 8.",
            |ui| {
                fill(ui);
                let response = super::super::numeric::integer(
                    ui,
                    "",
                    &mut settings.rings,
                    1..=MAX_RINGS,
                    &mut asked.invalid,
                );
                field(asked, settings, &response, Field::Rings);
            },
        );
    }
}

fn lathe_rows(
    ui: &mut egui::Ui,
    column: f32,
    settings: &mut Settings,
    ends: [Option<tool::End>; 2],
    asked: &mut Asked,
) {
    property_row_wrap(
        ui,
        column,
        "Lados",
        "Quantas faces a peça tem em volta do eixo, de 3 a 64.",
        |ui| {
            ui.spacing_mut().interact_size.x = ui.available_width().max(24.);
            let response = super::super::numeric::integer(
                ui,
                "",
                &mut settings.sides,
                MIN_SIDES..=MAX_SIDES,
                &mut asked.invalid,
            );
            field(asked, settings, &response, Field::Sides);
        },
    );
    // Lower end first, as the person reads the piece; each named by where it is.
    let mut present: Vec<tool::End> = ends.into_iter().flatten().collect();
    present.sort_by_key(|end| !end.low);
    present.dedup();
    for end in present {
        let label = cap_label(end, settings.line);
        property_row_wrap(
            ui,
            column,
            &label,
            "Fecha essa ponta do perfil com uma face.",
            |ui| {
                let value = if end.low {
                    &mut settings.cap_low
                } else {
                    &mut settings.cap_high
                };
                let changed = toggle(ui, value, &label).changed();
                let on = *value;
                ui.label(egui::RichText::new(if on { "Fechado" } else { "Aberto" }).size(12.5));
                if changed {
                    asked.settings = Some((*settings, None));
                }
            },
        );
    }
    property_row_wrap(
        ui,
        column,
        "Superfície",
        "Lisa: a volta parece redonda. Facetada: cada lado aparece.",
        |ui| {
            if segmented_fitted(
                ui,
                &mut settings.smooth,
                &[(true, "Lisa"), (false, "Facetada")],
                ui.available_width(),
            ) {
                asked.settings = Some((*settings, None));
            }
        },
    );
}
