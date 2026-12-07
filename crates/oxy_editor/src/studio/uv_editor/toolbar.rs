//! The rows of the UV tab: what a click selects, in the Studio's first row, and the edits of
//! the second, which fold into a menu where the row is short.
use super::select::UvMode;
use super::shortcuts;
use crate::studio::paint;
use crate::{icons, theme, widgets};
use egui::{Color32, RichText, Ui, Vec2};
use oxy_core::geometry::uv;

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
    Unfold,
    Project,
    Snap,
    Carry,
}

/// The controls in the order of the row.
pub(crate) const TOOLS: [Tool; 8] = [
    Tool::Rotate,
    Tool::MirrorAcross,
    Tool::MirrorDown,
    Tool::Auto,
    Tool::Unfold,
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
            Self::Unfold => "Desdobrar",
            Self::Project => "Projetar da vista",
            Self::Snap => "Encaixar em pixels",
            Self::Carry => "Mover a pintura junto",
        }
    }
    /// The hover text: the name, its key where it has one, and what it does, Desdobrar with the
    /// angle it would use.
    pub(crate) fn tip(self, angle: u8) -> String {
        let (key, does) = match self {
            Self::Unfold => {
                return format!(
                    "{}. Abre as faces selecionadas como uma caixa de papel: vizinhas que dobram \
                     até {angle}° ficam juntas numa ilha; as dobras maiores viram corte.",
                    self.label()
                );
            }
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
/// mirror need a selection with a size, and the three that lay faces out need faces: by point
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
    let lays_out = matches!(tool, Tool::Auto | Tool::Unfold | Tool::Project);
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

/// The angles Dobra até takes, in whole degrees, and the one it starts with.
pub(crate) const UNFOLD_ANGLES: std::ops::RangeInclusive<u8> = 0..=uv::MAX_UNFOLD_ANGLE as u8;
pub(crate) const UNFOLD_ANGLE: u8 = uv::UNFOLD_ANGLE as u8;

/// The name of the field of the angle, which is also its QA name, and of the arrow that opens
/// the menu it is in.
pub(crate) const ANGLE: &str = "Dobra até";
pub(crate) const ANGLE_MENU: &str = "Opções do desdobrar";
const ANGLE_TIP: &str = "Faces vizinhas que dobram até este ângulo ficam na mesma ilha; uma \
    dobra maior vira corte. De 0° a 180°.";
/// The hover text of the field in the Opções menu, where the suggestions do not show.
const ANGLE_TIP_NARROW: &str = "Faces vizinhas que dobram até este ângulo ficam na mesma ilha; \
    uma dobra maior vira corte. 20° serve a bolas e vasos, 36° a quase tudo, 45° a peças de 8 \
    lados.";
/// The angles the menu of the arrow suggests, and what each one is for.
const SUGGESTIONS: [(u8, &str); 3] = [
    (20, "· bolas e vasos"),
    (36, "· padrão, para quase tudo"),
    (45, "· peças de 8 lados"),
];
/// What the menu of the arrow adds with Mover a pintura junto ticked.
const CARRY_NOTE: &str = "Com Mover a pintura junto, as ilhas ficam no tamanho de hoje.";
/// Width of the field, and of what is in the menu of the arrow: 220 points with its margins.
const ANGLE_FIELD: f32 = 48.;
const ANGLE_MENU_WIDTH: f32 = 210.;
/// Text of the suggestion that is the angle now, on the selection blue.
const CHOSEN_TEXT: Color32 = Color32::from_rgb(185, 211, 243);

/// The angle of Desdobrar on a frame of the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Angle {
    /// The angle the editor keeps.
    pub(crate) kept: u8,
    /// The one being typed or dragged in the field, until the edit ends.
    pub(crate) draft: Option<u8>,
    /// Whether the field is still being edited.
    editing: bool,
    /// Whether the field is on the screen in this frame, and whether it was in the last one.
    pub(crate) shown: bool,
    was_shown: bool,
}
impl Angle {
    pub(crate) fn new(kept: u8, draft: Option<u8>) -> Self {
        Self {
            kept,
            draft,
            editing: false,
            shown: false,
            was_shown: false,
        }
    }
    /// With the field on the screen, or not, in the last frame.
    pub(crate) fn after(self, was_shown: bool) -> Self {
        Self { was_shown, ..self }
    }
    /// The angle Desdobrar would use now.
    pub(crate) fn now(self) -> u8 {
        self.draft.unwrap_or(self.kept)
    }
    /// Ends the edit of the field: what was typed is the angle. `now` ends it in the middle, as
    /// a click on Desdobrar does.
    fn settle(&mut self, now: bool) {
        if (now || !self.editing)
            && let Some(typed) = self.draft.take()
        {
            self.kept = typed;
        }
    }
}

/// What a text typed in the field asks for: a number, with or without the sign of degrees. It is
/// rounded to a whole angle, and the field brings it into its range.
fn typed_angle(text: &str) -> Option<f64> {
    let text = text.trim().trim_end_matches('°').trim_end();
    let typed: f64 = text.replace(',', ".").parse().ok()?;
    typed.is_finite().then(|| typed.round())
}

/// Selects all of the number of the field `id`, which reads `text` when nothing was typed.
fn select_number(ui: &Ui, id: egui::Id, text: &str) {
    let typed = ui.data(|data| data.get_temp::<String>(id));
    let count = typed.as_deref().unwrap_or(text).chars().count();
    let all = egui::text::CCursorRange::two(
        egui::text::CCursor::default(),
        egui::text::CCursor::new(count),
    );
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    state.cursor.set_char_range(Some(all));
    state.store(ui.ctx(), id);
}

/// Dobra até and its field, with the hover text `tip`, off while `refused` tells why Desdobrar
/// is. With `focus` the field takes the keyboard when it comes to the screen. A number typed
/// counts once the edit ends; Esc leaves the field without it.
fn angle_field(ui: &mut Ui, angle: &mut Angle, tip: &str, refused: Option<&str>, focus: bool) {
    ui.spacing_mut().item_spacing.x = 4.;
    ui.label(
        RichText::new(ANGLE)
            .font(label_font())
            .color(theme::TEXT_MUTED),
    );
    // The look of a menu leaves a field without its box.
    let usual = ui.ctx().style();
    ui.visuals_mut().widgets = usual.visuals.widgets.clone();
    ui.spacing_mut().button_padding = usual.spacing.button_padding;
    let size = Vec2::new(ANGLE_FIELD, theme::CONTROL_HEIGHT);
    ui.spacing_mut().interact_size = size;
    let mut shown = angle.now();
    let unread = std::cell::Cell::new(false);
    let response = ui.add_sized(
        size,
        egui::DragValue::new(&mut shown)
            .range(UNFOLD_ANGLES)
            .speed(1.)
            .max_decimals(0)
            // Not a suffix, which the field drops while it has the keyboard.
            .custom_formatter(|angle, _| format!("{angle}°"))
            .custom_parser(|text| {
                let typed = typed_angle(text);
                unread.set(typed.is_none());
                typed
            }),
    );
    icons::register_qa(ui, ANGLE, response.rect);
    if response.changed() {
        angle.draft = Some(shown);
    }
    // An emptied field, or a text that is no number, asks for nothing: not for the last number
    // it had on the way there.
    if unread.get() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        angle.draft = None;
    }
    // A new menu is first measured, invisible: there the field cannot take the keyboard yet.
    angle.shown = ui.is_visible();
    let text = format!("{}°", angle.now());
    if focus && angle.shown && !angle.was_shown {
        // What an edit left with Esc had typed is not for this one.
        ui.data_mut(|data| data.remove::<String>(response.id));
        response.request_focus();
        select_number(ui, response.id, &text);
    } else if response.clicked() && angle.draft.is_none() {
        // Until something is typed a click selects the number, whoever gave it the keyboard.
        select_number(ui, response.id, &text);
    }
    angle.editing = response.has_focus() || response.dragged();
    response
        .on_hover_text(tip)
        .on_disabled_hover_text(refused.unwrap_or_default());
}

/// Desdobrar on the row: its name, and the arrow that opens the menu of the angle under the
/// whole button. Answers whether the name was clicked.
fn unfold_button(ui: &mut Ui, angle: &mut Angle, carry: bool, refused: Option<&str>) -> bool {
    let label = Tool::Unfold.label();
    let (name, arrow) = ui
        .add_enabled_ui(refused.is_none(), |ui| {
            icons::text_split_button(ui, label, ANGLE_MENU)
        })
        .inner;
    let why = refused.unwrap_or_default();
    let arrow = arrow.on_hover_text(ANGLE_MENU).on_disabled_hover_text(why);
    if refused.is_none() {
        egui::Popup::menu(&arrow)
            .anchor(name.rect.union(arrow.rect))
            .gap(2.)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| angle_menu(ui, angle, carry));
    }
    name.on_hover_text(Tool::Unfold.tip(angle.now()))
        .on_disabled_hover_text(why)
        .clicked()
}

/// The menu of the arrow: the field, ready for a number to be typed, the suggestions, each of
/// which sets the angle and closes the menu, and what Mover a pintura junto changes.
fn angle_menu(ui: &mut Ui, angle: &mut Angle, carry: bool) {
    ui.set_width(ANGLE_MENU_WIDTH);
    widgets::menu_label(ui, Tool::Unfold.label());
    ui.horizontal(|ui| angle_field(ui, angle, ANGLE_TIP, None, true));
    ui.separator();
    for (degrees, good_for) in SUGGESTIONS {
        let chosen = angle.now() == degrees;
        let [number, rest] = if chosen {
            [CHOSEN_TEXT; 2]
        } else {
            [theme::TEXT, theme::TEXT_MUTED]
        };
        let name = format!("{degrees}°");
        let font = egui::TextStyle::Button.resolve(ui.style());
        let mut text = egui::text::LayoutJob::default();
        for (part, gap, color) in [(name.as_str(), 0., number), (good_for, 4., rest)] {
            text.append(part, gap, egui::TextFormat::simple(font.clone(), color));
        }
        let response = ui.add(egui::Button::selectable(chosen, text));
        icons::register_qa(ui, &name, response.rect);
        if response.clicked() {
            angle.draft = Some(degrees);
            angle.editing = false;
            ui.close();
        }
    }
    if carry {
        ui.separator();
        // Left-aligned: the justified layout of a menu would stretch the spaces of a line.
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            let note = RichText::new(CARRY_NOTE).size(12.).color(theme::TEXT_MUTED);
            ui.add(egui::Label::new(note).wrap());
        });
    }
}

fn label_font() -> egui::FontId {
    egui::FontId::proportional(theme::LABEL_SIZE)
}

/// How wide `tool` is on the row, with the line before it when it starts a group.
fn width(ui: &Ui, tool: Tool, first: bool) -> f32 {
    let control = if tool.ticks() {
        paint::check_width(ui, tool.label())
    } else if tool == Tool::Unfold {
        icons::text_split_width(ui, tool.label())
    } else {
        icons::text_button_width(ui, tool.label())
    };
    if tool.starts_group() && !first {
        DIVIDER + SPACING + control
    } else {
        control
    }
}

/// One control, on the row or, with `menu`, in a line of the Opções menu, where Desdobrar has
/// its field beside it in place of the arrow. `refused` is why its edit cannot be made now.
/// Answers whether a button was clicked; a box ticks itself.
fn control(
    ui: &mut Ui,
    tool: Tool,
    checks: &mut Checks,
    angle: &mut Angle,
    refused: Option<&str>,
    menu: bool,
) -> bool {
    if tool.ticks() {
        let on = match tool {
            Tool::Snap => &mut checks.snap,
            _ => &mut checks.carry,
        };
        paint::check(ui, on, tool.label()).on_hover_text(tool.tip(angle.now()));
        return false;
    }
    if tool == Tool::Unfold && !menu {
        return unfold_button(ui, angle, checks.carry, refused);
    }
    let width = icons::text_button_width(ui, tool.label());
    let size = Vec2::new(width, theme::CONTROL_HEIGHT);
    let button = egui::Button::new(RichText::new(tool.label()).font(label_font())).min_size(size);
    let response = ui.add_enabled(refused.is_none(), button);
    icons::register_qa(ui, tool.label(), response.rect);
    let clicked = response
        .on_hover_text(tool.tip(angle.now()))
        .on_disabled_hover_text(refused.unwrap_or_default())
        .clicked();
    if tool == Tool::Unfold {
        ui.add_enabled_ui(refused.is_none(), |ui| {
            angle_field(ui, angle, ANGLE_TIP_NARROW, refused, false);
        });
    }
    clicked
}

/// The controls of the second row on what is left of it in `ui`, a left-to-right layout: as
/// many as fit, and the others in the Opções menu, which stays open under the boxes and the
/// field of the angle and closes with a button. `refused` tells why the edit of a button
/// cannot be made now. Answers the button clicked; `angle` then has the one it goes with.
pub(crate) fn row(
    ui: &mut Ui,
    checks: &mut Checks,
    angle: &mut Angle,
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
        if control(ui, *tool, checks, angle, refused(*tool), false) {
            clicked = Some(*tool);
        }
    }
    if let Some(names) = fold.menu {
        icons::lit_menu_button(
            ui,
            icons::Icon::More,
            "Opções",
            "Os comandos e as opções do UV que não cabem na linha.",
            names,
            |ui| {
                ui.set_min_width(220.);
                for tool in &TOOLS[fold.inline..] {
                    ui.horizontal(|ui| {
                        if control(ui, *tool, checks, angle, refused(*tool), true) {
                            clicked = Some(*tool);
                            ui.close();
                        }
                    });
                }
            },
        );
    }
    // A number typed and not yet confirmed counts when Desdobrar is clicked.
    angle.settle(clicked == Some(Tool::Unfold));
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
        let mut angle = Angle::new(UNFOLD_ANGLE, None);
        drawn(width, |ui| {
            assert_eq!(row(ui, &mut checks, &mut angle, &|_| refused), None);
        })
    }

    #[test]
    fn the_row_has_the_eight_controls_of_the_prototype_in_its_order() {
        assert_eq!(
            TOOLS.map(Tool::label),
            [
                "Girar 90°",
                "Espelhar ↔",
                "Espelhar ↕",
                "Auto UV",
                "Desdobrar",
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
        assert_eq!(edits, TOOLS[..6]);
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
            Tool::Unfold,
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
        for tool in [Tool::Auto, Tool::Unfold, Tool::Project] {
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
        for (tool, start) in [
            (Tool::Rotate, "Girar 90° (R). Gira"),
            (Tool::MirrorAcross, "Espelhar ↔ (H). Troca"),
            (Tool::MirrorDown, "Espelhar ↕ (V). Troca"),
            (Tool::Auto, "Auto UV. Dá"),
        ] {
            assert!(tool.tip(36).starts_with(start), "{}", tool.tip(36));
        }
        assert!(Tool::Snap.tip(36).contains("Ctrl ao arrastar"));
        // Desdobrar tells the angle it would use.
        assert_eq!(
            Tool::Unfold.tip(36),
            "Desdobrar. Abre as faces selecionadas como uma caixa de papel: vizinhas que dobram \
             até 36° ficam juntas numa ilha; as dobras maiores viram corte."
        );
        assert!(Tool::Unfold.tip(20).contains("dobram até 20° ficam"));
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
        // The whole row as the prototype measures it, from x 228 to 1027. That it fits what a
        // window of 1440 points has for it, with its panels as they open, is checked in the
        // whole editor (`unfold/tests.rs`).
        assert!((right - 799.).abs() <= 4., "{right}");
        let (_, narrow) = tools(330., None);
        assert!(narrow.iter().any(|found| found == "Girar 90°"));
        assert!(narrow.iter().any(|found| found == "Opções"));
        assert!(!narrow.iter().any(|found| found == "Mover a pintura junto"));
        // With nothing selected the buttons are still there, off.
        let (_, off) = tools(900., Some("Selecione uma ilha, uma face ou pontos."));
        assert!(off.iter().any(|found| found == "Girar 90°"));
    }

    #[test]
    fn a_typed_angle_is_a_number_with_or_without_its_sign() {
        for (text, read) in [
            ("45", Some(45.)),
            (" 45° ", Some(45.)),
            ("45 °", Some(45.)),
            ("22,5", Some(23.)),
            ("22.4", Some(22.)),
            ("-3", Some(-3.)),
            ("", None),
            ("°", None),
            ("quarenta", None),
            ("inf", None),
            ("NaN", None),
        ] {
            assert_eq!(typed_angle(text), read, "{text}");
        }
        assert_eq!((UNFOLD_ANGLES, UNFOLD_ANGLE), (0..=180, 36));
    }

    #[test]
    fn the_name_and_the_arrow_are_one_button_like_its_neighbours() {
        for on in [true, false] {
            let mut halves = None;
            let mut width = 0.;
            drawn(400., |ui| {
                width = icons::text_split_width(ui, "Desdobrar");
                ui.add_enabled_ui(on, |ui| {
                    halves = Some(icons::text_split_button(ui, "Desdobrar", ANGLE_MENU));
                });
            });
            let (name, arrow) = halves.unwrap();
            assert_eq!(name.rect.right(), arrow.rect.left(), "no gap");
            assert_eq!(name.rect.height(), theme::CONTROL_HEIGHT);
            assert_eq!(arrow.rect.width(), 20.);
            // 71 + 20 points in the prototype.
            assert!((width - 91.).abs() <= 1., "{width}");
            assert!((name.rect.width() + 20. - width).abs() < 1e-3);
            assert_eq!((name.enabled(), arrow.enabled()), (on, on));
        }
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
