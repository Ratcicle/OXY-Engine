//! The rows of the UV tab: what a click selects, in the Studio's first row, and the edits of
//! the second, which fold into a menu where the row is short.
use super::select::UvMode;
use super::shortcuts;
use crate::studio::paint;
use crate::{icons, theme, widgets};
use egui::{Color32, RichText, Ui, Vec2};

/// Space between two controls of the second row.
const SPACING: f32 = 6.;
/// Width of the line that parts two groups of the row.
const DIVIDER: f32 = 9.;

/// A control of the second row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    Rotate,
    MirrorAcross,
    MirrorDown,
    Auto,
    Project,
    Snap,
    Carry,
}

/// The controls in the order of the row.
pub(crate) const TOOLS: [Tool; 7] = [
    Tool::Rotate,
    Tool::MirrorAcross,
    Tool::MirrorDown,
    Tool::Auto,
    Tool::Project,
    Tool::Snap,
    Tool::Carry,
];

impl Tool {
    /// What the control shows, which is also its QA name.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Rotate => "Girar 90°",
            Self::MirrorAcross => "Espelhar ↔",
            Self::MirrorDown => "Espelhar ↕",
            Self::Auto => "Auto UV",
            Self::Project => "Projetar da vista",
            Self::Snap => "Encaixar em pixels",
            Self::Carry => "Mover a pintura junto",
        }
    }
    /// The hover text: the name, its key where it has one, and what it does.
    pub(crate) fn tip(self) -> String {
        let (key, does) = match self {
            Self::Rotate => (
                Some(shortcuts::ROTATE_KEY),
                "Gira a seleção um quarto de volta, no sentido horário.",
            ),
            Self::MirrorAcross => (
                Some(shortcuts::MIRROR_KEYS[0].0),
                "Troca a esquerda e a direita da seleção.",
            ),
            Self::MirrorDown => (
                Some(shortcuts::MIRROR_KEYS[1].0),
                "Troca o lado de cima e o de baixo da seleção.",
            ),
            Self::Auto => (
                None,
                "Dá às faces selecionadas um lugar livre na textura, planas e no tamanho das outras.",
            ),
            Self::Project => (
                None,
                "Mapeia as faces selecionadas como a câmera do Estúdio as vê agora.",
            ),
            Self::Snap => (
                None,
                "A seleção anda e escala em pixels inteiros. Ctrl ao arrastar suspende.",
            ),
            Self::Carry => (
                None,
                "Os pixels pintados acompanham as faces que mudam de lugar na textura.",
            ),
        };
        match key {
            Some(key) => format!("{} ({}). {does}", self.label(), key.name()),
            None => format!("{}. {does}", self.label()),
        }
    }
    /// Whether the control is a box to tick, not a button.
    fn ticks(self) -> bool {
        matches!(self, Self::Snap | Self::Carry)
    }
    /// Whether a line parts the control from the one before it.
    fn starts_group(self) -> bool {
        matches!(self, Self::Auto | Self::Snap)
    }
    /// Whether the control changes the UVs, and so needs something selected.
    pub(crate) fn edits(self) -> bool {
        !self.ticks()
    }
}

/// Why the button `tool` has nothing to act on, in the mode `mode` with `faces` faces lit on
/// the image and `points` points selected; nothing when it has. The buttons that turn and
/// mirror need a selection with a size, and the two that lay faces out need faces: by point
/// they say to choose the faces in another mode. The two boxes are never refused.
pub(crate) fn refusal(
    tool: Tool,
    mode: UvMode,
    faces: usize,
    points: usize,
) -> Option<&'static str> {
    if !tool.edits() {
        return None;
    }
    let lays_out = matches!(tool, Tool::Auto | Tool::Project);
    match mode {
        UvMode::Point if lays_out => Some("Use o modo Ilha ou Face para escolher as faces."),
        UvMode::Point if points < 2 => Some("Selecione dois pontos ou mais."),
        UvMode::Island if faces == 0 => Some("Selecione uma ilha."),
        UvMode::Face if faces == 0 => Some("Selecione uma face."),
        _ => None,
    }
}

/// The two boxes of the row. They belong to the editor, not to the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Checks {
    /// Encaixar em pixels.
    pub(crate) snap: bool,
    /// Mover a pintura junto.
    pub(crate) carry: bool,
}
impl Default for Checks {
    fn default() -> Self {
        Self {
            snap: true,
            carry: true,
        }
    }
}

fn label_font() -> egui::FontId {
    egui::FontId::proportional(theme::LABEL_SIZE)
}

/// How wide the button of `tool` is.
fn button_width(ui: &Ui, tool: Tool) -> f32 {
    let text = ui
        .painter()
        .layout_no_wrap(tool.label().to_owned(), label_font(), Color32::WHITE);
    (text.size().x + 2. * ui.spacing().button_padding.x).ceil()
}

/// How wide `tool` is on the row, with the line before it when it starts a group.
fn width(ui: &Ui, tool: Tool, first: bool) -> f32 {
    let control = if tool.ticks() {
        paint::check_width(ui, tool.label())
    } else {
        button_width(ui, tool)
    };
    if tool.starts_group() && !first {
        DIVIDER + SPACING + control
    } else {
        control
    }
}

/// One control, on the row or in a line of the Opções menu. `refused` is why its edit cannot
/// be made now. Answers whether a button was clicked; a box ticks itself.
fn control(ui: &mut Ui, tool: Tool, checks: &mut Checks, refused: Option<&str>) -> bool {
    if tool.ticks() {
        let on = match tool {
            Tool::Snap => &mut checks.snap,
            _ => &mut checks.carry,
        };
        paint::check(ui, on, tool.label()).on_hover_text(tool.tip());
        return false;
    }
    let size = Vec2::new(button_width(ui, tool), theme::CONTROL_HEIGHT);
    let button = egui::Button::new(RichText::new(tool.label()).font(label_font())).min_size(size);
    let response = ui.add_enabled(refused.is_none(), button);
    icons::register_qa(ui, tool.label(), response.rect);
    response
        .on_hover_text(tool.tip())
        .on_disabled_hover_text(refused.unwrap_or_default())
        .clicked()
}

/// The controls of the second row on what is left of it in `ui`, a left-to-right layout: as
/// many as fit, and the others in the Opções menu. `refused` tells why the edit of a button
/// cannot be made now. Answers the button clicked.
pub(crate) fn row(
    ui: &mut Ui,
    checks: &mut Checks,
    refused: &dyn Fn(Tool) -> Option<&'static str>,
) -> Option<Tool> {
    ui.spacing_mut().item_spacing.x = SPACING;
    let widths: Vec<f32> = TOOLS
        .iter()
        .enumerate()
        .map(|(index, tool)| width(ui, *tool, index == 0))
        .collect();
    let named = icons::width(ui, "Opções", true);
    let icon = icons::width(ui, "Opções", false);
    // The row's spacing after its last control is not needed.
    let room = ui.available_width() + SPACING;
    let fold = paint::fold(&widths, SPACING, room, named, icon);
    let mut clicked = None;
    for (index, tool) in TOOLS[..fold.inline].iter().enumerate() {
        if tool.starts_group() && index > 0 {
            widgets::divider(ui);
        }
        if control(ui, *tool, checks, refused(*tool)) {
            clicked = Some(*tool);
        }
    }
    if let Some(names) = fold.menu {
        icons::menu_button(
            ui,
            icons::Icon::More,
            "Opções",
            "Os comandos e as opções do UV que não cabem na linha.",
            names,
            |ui| {
                ui.set_min_width(220.);
                for tool in &TOOLS[fold.inline..] {
                    ui.horizontal(|ui| {
                        if control(ui, *tool, checks, refused(*tool)) {
                            clicked = Some(*tool);
                            ui.close();
                        }
                    });
                }
            },
        );
    }
    clicked
}

/// The hover text of each mode, in the order of [`UvMode::ALL`].
fn mode_tips() -> [String; 3] {
    UvMode::ALL.map(|(mode, name)| {
        let does = match mode {
            UvMode::Island => "um clique seleciona as faces unidas na imagem.",
            UvMode::Face => "um clique seleciona uma face, que se solta das vizinhas ao mover.",
            UvMode::Point => "um clique seleciona um ponto; pontos unidos andam juntos.",
        };
        format!("{name} ({}): {does}", shortcuts::mode_key(mode))
    })
}

/// What a click selects, in the Studio's first row: the three modes side by side, closer
/// together where the row is short, and in a menu where it is shorter still.
pub(crate) fn mode_choice(ui: &mut Ui, mode: &mut UvMode) {
    let labels = UvMode::ALL.map(|(_, name)| name);
    let tips = mode_tips();
    let tips = tips.each_ref().map(String::as_str);
    let room = ui.available_width();
    if room >= widgets::segmented_named_width(ui, &labels, false) {
        widgets::segmented_named(ui, mode, &UvMode::ALL, &tips, false);
    } else if room >= widgets::segmented_named_width(ui, &labels, true) {
        widgets::segmented_named(ui, mode, &UvMode::ALL, &tips, true);
    } else {
        let icon = if *mode == UvMode::Point {
            icons::Icon::Vertex
        } else {
            icons::Icon::Face
        };
        icons::menu_button(
            ui,
            icon,
            "Selecionar por",
            &format!(
                "Seleção por {}. Abra para escolher entre ilha, face e ponto.",
                mode.label().to_lowercase()
            ),
            false,
            |ui| {
                for ((value, name), tip) in UvMode::ALL.into_iter().zip(tips) {
                    let response = ui.selectable_label(*mode == value, name);
                    icons::register_qa(ui, name, response.rect);
                    if response.on_hover_text(tip).clicked() {
                        *mode = value;
                        ui.close();
                    }
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Rect, Shape, vec2};

    fn texts(shape: &Shape, found: &mut Vec<String>) {
        match shape {
            Shape::Text(text) => found.push(text.galley.text().to_owned()),
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, found)),
            _ => {}
        }
    }

    /// The right edge of everything `draw` puts in a row `width` points wide, and the texts.
    fn drawn(width: f32, mut draw: impl FnMut(&mut Ui)) -> (f32, Vec<String>) {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut right = 0.;
        let mut output = None;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600., 600.))),
                ..Default::default()
            };
            output = Some(ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let rect = Rect::from_min_size(Pos2::new(10., 10.), vec2(width, 30.));
                        let mut left = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        draw(&mut left);
                        right = left.min_rect().right() - rect.left();
                    });
            }));
        }
        let mut found = Vec::new();
        for shape in &output.unwrap().shapes {
            texts(&shape.shape, &mut found);
        }
        (right, found)
    }

    fn tools(width: f32, refused: Option<&'static str>) -> (f32, Vec<String>) {
        let mut checks = Checks::default();
        drawn(width, |ui| {
            assert_eq!(row(ui, &mut checks, &|_| refused), None);
        })
    }

    #[test]
    fn the_row_has_the_seven_controls_of_the_prototype_in_its_order() {
        assert_eq!(
            TOOLS.map(Tool::label),
            [
                "Girar 90°",
                "Espelhar ↔",
                "Espelhar ↕",
                "Auto UV",
                "Projetar da vista",
                "Encaixar em pixels",
                "Mover a pintura junto"
            ]
        );
        // The two boxes start on: they are of the editor, and change no UV by themselves.
        assert_eq!(
            Checks::default(),
            Checks {
                snap: true,
                carry: true
            }
        );
        let edits: Vec<_> = TOOLS.into_iter().filter(|tool| tool.edits()).collect();
        assert_eq!(edits, TOOLS[..5]);
        let groups: Vec<_> = TOOLS
            .into_iter()
            .filter(|tool| tool.starts_group())
            .collect();
        assert_eq!(groups, [Tool::Auto, Tool::Snap]);
    }

    #[test]
    fn each_mode_offers_the_buttons_its_selection_can_take() {
        let edits = [
            Tool::Rotate,
            Tool::MirrorAcross,
            Tool::MirrorDown,
            Tool::Auto,
            Tool::Project,
        ];
        // With nothing selected every button says what to select, in the words of its mode.
        for tool in edits {
            assert_eq!(
                refusal(tool, UvMode::Island, 0, 0),
                Some("Selecione uma ilha.")
            );
            assert_eq!(
                refusal(tool, UvMode::Face, 0, 0),
                Some("Selecione uma face.")
            );
            // By island and by face, one face is enough for all of them.
            assert_eq!(refusal(tool, UvMode::Island, 3, 0), None);
            assert_eq!(refusal(tool, UvMode::Face, 1, 0), None);
        }
        // By point, turning and mirroring need two points, which have a size between them.
        for tool in [Tool::Rotate, Tool::MirrorAcross, Tool::MirrorDown] {
            for few in [0, 1] {
                assert_eq!(
                    refusal(tool, UvMode::Point, 0, few),
                    Some("Selecione dois pontos ou mais.")
                );
            }
            assert_eq!(refusal(tool, UvMode::Point, 0, 2), None);
        }
        // Laying faces out takes faces: by point, however many points are selected, it asks
        // for another mode.
        for tool in [Tool::Auto, Tool::Project] {
            for points in [0, 2, 40] {
                assert_eq!(
                    refusal(tool, UvMode::Point, 0, points),
                    Some("Use o modo Ilha ou Face para escolher as faces.")
                );
            }
        }
        // The two boxes are there in every mode, whatever is selected.
        for tool in [Tool::Snap, Tool::Carry] {
            for mode in [UvMode::Island, UvMode::Face, UvMode::Point] {
                assert_eq!(refusal(tool, mode, 0, 0), None);
            }
        }
    }

    #[test]
    fn the_hover_text_of_a_button_starts_with_its_name_and_its_key() {
        assert!(Tool::Rotate.tip().starts_with("Girar 90° (R). Gira"));
        assert!(
            Tool::MirrorAcross
                .tip()
                .starts_with("Espelhar ↔ (H). Troca")
        );
        assert!(Tool::MirrorDown.tip().starts_with("Espelhar ↕ (V). Troca"));
        assert!(Tool::Auto.tip().starts_with("Auto UV. Dá"));
        assert!(Tool::Snap.tip().contains("Ctrl ao arrastar"));
        let tips = mode_tips();
        for (tip, start) in tips.iter().zip(["Ilha (1): ", "Face (2): ", "Ponto (3): "]) {
            assert!(tip.starts_with(start), "{tip}");
        }
    }

    #[test]
    fn a_wide_row_shows_every_control_and_a_narrow_one_the_menu() {
        let (right, wide) = tools(900., None);
        for tool in TOOLS {
            assert!(
                wide.iter().any(|found| found == tool.label()),
                "{}: {wide:?}",
                tool.label()
            );
        }
        assert!(!wide.iter().any(|found| found == "Opções"));
        // The whole row fits what the UV tab has for it in a window of 1440 points with its
        // panels as they open, as the prototype shows it: 836 points, less the Textura menu.
        assert!(right <= 836. - 90., "{right}");
        let (_, narrow) = tools(330., None);
        assert!(narrow.iter().any(|found| found == "Girar 90°"));
        assert!(narrow.iter().any(|found| found == "Opções"));
        assert!(!narrow.iter().any(|found| found == "Mover a pintura junto"));
        // With nothing selected the buttons are still there, off.
        let (_, off) = tools(900., Some("Selecione uma ilha, uma face ou pontos."));
        assert!(off.iter().any(|found| found == "Girar 90°"));
    }

    #[test]
    fn the_row_never_runs_past_its_room() {
        for refused in [None, Some("Selecione uma ilha, uma face ou pontos.")] {
            for width in (0..=900).step_by(7).map(|width| width as f32) {
                let (right, _) = tools(width, refused);
                assert!(right <= width + 0.5, "at {width}: drew up to {right}");
            }
        }
    }

    #[test]
    fn the_modes_stay_inside_the_row_and_give_way_to_a_menu() {
        let modes = |width: f32, mode: UvMode| {
            let mut mode = mode;
            drawn(width, |ui| mode_choice(ui, &mut mode))
        };
        for width in (26..=400).step_by(3).map(|width| width as f32) {
            for mode in [UvMode::Island, UvMode::Point] {
                let (right, _) = modes(width, mode);
                assert!(right <= width + 0.5, "at {width}: drew up to {right}");
            }
        }
        let (_, wide) = modes(300., UvMode::Island);
        assert_eq!(wide, ["Ilha", "Face", "Ponto"]);
        // Shorter than the three names, the row keeps a button that opens them.
        let (_, narrow) = modes(40., UvMode::Island);
        assert!(narrow.is_empty(), "{narrow:?}");
    }
}
