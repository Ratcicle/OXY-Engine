//! The choice of the paint tool in the Studio's first row.
use super::shortcuts::tool_key;
use crate::app::Editor;
use crate::icons::{self, Icon};
use crate::studio::PaintTool;
use crate::{theme, widgets};
use egui::{Color32, Pos2, Rect, Sense, Ui, Vec2};

/// The paint tools, in the order of the Studio's first row: tool, icon, name and what it does.
/// The hover text starts with the name and the key of the tool (see [`entries`]).
const PAINT_TOOLS: &[(PaintTool, Icon, &str, &str)] = &[
    (
        PaintTool::Brush,
        Icon::Brush,
        "Pincel",
        "Pinta pixels reais; arraste para fazer uma pincelada e Ctrl+Z desfaz o traço inteiro. \
         Shift+clique traça uma linha reta desde o último ponto pintado.",
    ),
    (
        PaintTool::Eraser,
        Icon::Eraser,
        "Borracha",
        "Apaga pixels até ficarem transparentes; arraste para fazer um traço e Ctrl+Z desfaz o \
         traço inteiro.",
    ),
    (
        PaintTool::Fill,
        Icon::Fill,
        "Preencher",
        "Preenche com a cor escolhida os pixels vizinhos da mesma cor, uma face, a peça inteira \
         ou toda a cor clicada.",
    ),
    (
        PaintTool::Gradient,
        Icon::Gradient,
        "Gradiente",
        "Passa de uma cor a outra ao longo do arrasto, na textura. Shift encaixa o ângulo; Esc \
         desiste.",
    ),
    (
        PaintTool::Shapes,
        Icon::Shapes,
        "Formas",
        "Desenha um retângulo ou uma elipse na textura: arraste de um canto ao outro. Shift faz \
         um quadrado ou um círculo; Esc desiste.",
    ),
    (
        PaintTool::Sample,
        Icon::Sample,
        "Conta-gotas",
        "Copia a cor do pixel apontado para o pincel, sem alterar a imagem. Com outra \
         ferramenta, Alt+clique faz o mesmo.",
    ),
    (
        PaintTool::Select,
        Icon::PaintSelect,
        "Selecionar faces",
        "Escolha uma face na peça ou em sua ilha de textura. Ctrl alterna a seleção sem pintar.",
    ),
    (
        PaintTool::Area,
        Icon::PaintArea,
        "Selecionar área",
        "Arraste na textura para marcar um retângulo de pixels: as outras ferramentas só pintam \
         dentro dele. Arraste por dentro para mover os pixels. Esc solta a área.",
    ),
];

/// The name of the button that holds the tools in a short row.
pub(crate) const MENU: &str = "Pintar";
/// What a line of the menu leaves between its edge and what it shows.
const LINE_PADDING: f32 = 2.;
/// The width of the lines of the menu, 210 points with its margin and border.
const MENU_WIDTH: f32 = 200.;
/// The name and the key of the chosen line of the menu.
const CHOSEN_TEXT: Color32 = Color32::from_rgb(185, 211, 243);

/// One tool of the choice.
struct Entry<T> {
    tool: T,
    icon: Icon,
    name: &'static str,
    key: &'static str,
    /// The hover text: "Pincel (B). Pinta…".
    tip: String,
}

/// The paint tools as the choice shows them.
fn entries() -> Vec<Entry<PaintTool>> {
    PAINT_TOOLS
        .iter()
        .map(|&(tool, icon, name, tip)| {
            let key = tool_key(tool);
            Entry {
                tool,
                icon,
                name,
                key,
                tip: format!("{name} ({key}). {tip}"),
            }
        })
        .collect()
}

/// How the tools show in the room the first row has for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToolsFit {
    /// Side by side, the chosen one with its name.
    Named,
    /// Side by side, only the icons.
    Icons,
    /// In the menu of one button.
    Menu,
}

/// How the tools show in `room` points. Only the room counts, never the tool in use: the
/// longest name is the one that has to fit, so the row keeps its form when the tool changes.
fn tools_fit(ui: &Ui, room: f32, names: &[&str]) -> ToolsFit {
    if room >= widgets::segmented_icons_active_width(ui, names) {
        ToolsFit::Named
    } else if room >= widgets::segmented_icons_width(ui, names, false) {
        ToolsFit::Icons
    } else {
        ToolsFit::Menu
    }
}

/// The choice between `entries` on what is left of the row in `ui`.
fn choice<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, entries: &[Entry<T>]) {
    let names: Vec<&str> = entries.iter().map(|entry| entry.name).collect();
    let fit = tools_fit(ui, ui.available_width(), &names);
    if fit == ToolsFit::Menu {
        menu(ui, current, entries);
        return;
    }
    let items: Vec<_> = entries
        .iter()
        .map(|entry| (entry.tool, entry.icon, entry.name, entry.tip.as_str()))
        .collect();
    if fit == ToolsFit::Named {
        widgets::segmented_icons_active(ui, current, &items);
    } else {
        widgets::segmented_icons(ui, current, &items, false);
    }
}

/// The tools of a short row: a button with the icon of the tool in use, which opens them all
/// in a menu.
fn menu<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, entries: &[Entry<T>]) {
    let Some(shown) = entries
        .iter()
        .find(|entry| entry.tool == *current)
        .or(entries.first())
    else {
        return;
    };
    let tip = format!(
        "Ferramenta: {}. Abra para escolher outra ferramenta de pintura.",
        shown.name
    );
    icons::lit_menu_button(ui, shown.icon, MENU, &tip, false, |ui| {
        ui.set_width(MENU_WIDTH);
        for entry in entries {
            if menu_line(ui, entry, entry.tool == *current).clicked() {
                *current = entry.tool;
                ui.close();
            }
        }
    });
}

/// A line of the menu: the icon and the name of the tool, and its key at the right.
fn menu_line<T>(ui: &mut Ui, entry: &Entry<T>, chosen: bool) -> egui::Response {
    let size = Vec2::new(MENU_WIDTH, ui.spacing().interact_size.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    icons::register_qa(ui, entry.name, rect);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            chosen,
            entry.name,
        )
    });
    let visuals = ui.style().interact(&response);
    let (fill, ink, key_ink) = if chosen {
        (theme::ACCENT_SOFT, CHOSEN_TEXT, CHOSEN_TEXT)
    } else {
        (
            visuals.weak_bg_fill,
            visuals.fg_stroke.color,
            theme::TEXT_MUTED,
        )
    };
    let painter = ui.painter();
    painter.rect_filled(rect, visuals.corner_radius, fill);
    let icon = Rect::from_center_size(
        Pos2::new(rect.left() + LINE_PADDING + 7., rect.center().y),
        Vec2::splat(14.),
    );
    icons::paint(ui, icon, entry.icon, ink);
    let font = egui::TextStyle::Button.resolve(ui.style());
    painter.text(
        Pos2::new(icon.right() + 6., rect.center().y),
        egui::Align2::LEFT_CENTER,
        entry.name,
        font.clone(),
        ink,
    );
    painter.text(
        Pos2::new(rect.right() - LINE_PADDING, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        entry.key,
        font,
        key_ink,
    );
    response.on_hover_text(&entry.tip)
}

impl Editor {
    /// Paint tools in the Studio's first row.
    pub(crate) fn paint_tool_choice(&mut self, ui: &mut Ui) {
        choice(ui, &mut self.studio.tool, &entries());
    }
    /// The names of the paint tools, in their order, and the one in use, for the native flows.
    #[cfg(test)]
    pub(crate) fn qa_paint_tools(&self) -> (Vec<&'static str>, &'static str) {
        let names = PAINT_TOOLS.iter().map(|(_, _, name, _)| *name).collect();
        let chosen = PAINT_TOOLS
            .iter()
            .find(|(tool, ..)| *tool == self.studio.tool)
            .map_or("", |(_, _, name, _)| name);
        (names, chosen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::StudioTab;
    use egui::{Shape, vec2};

    /// The tools of the finished 0.7.3 and their keys.
    const NINE: [(&str, &str); 9] = [
        ("Pincel", "B"),
        ("Borracha", "E"),
        ("Carimbo", "S"),
        ("Preencher", "G"),
        ("Gradiente", "D"),
        ("Formas", "U"),
        ("Conta-gotas", "I"),
        ("Selecionar faces", "F"),
        ("Selecionar área", "M"),
    ];

    /// The tools of now and the nine of the finished version, each chosen by its place.
    fn sets() -> [Vec<Entry<usize>>; 2] {
        let now = entries()
            .into_iter()
            .enumerate()
            .map(|(tool, entry)| Entry {
                tool,
                icon: entry.icon,
                name: entry.name,
                key: entry.key,
                tip: entry.tip,
            })
            .collect();
        let nine = NINE
            .into_iter()
            .enumerate()
            .map(|(tool, (name, key))| Entry {
                tool,
                // Any icon is as wide as another.
                icon: Icon::Brush,
                name,
                key,
                tip: format!("{name} ({key})."),
            })
            .collect();
        [now, nine]
    }

    /// The first row of the Studio, drawn without a window.
    struct Row {
        ctx: egui::Context,
        chosen: usize,
    }

    /// What a frame of [`Row`] drew.
    struct Drawn {
        fit: ToolsFit,
        /// The room the row had for the tools, and how much of it they took.
        room: f32,
        used: f32,
        /// The button or the line of each tool, under the name the native flows click.
        tools: Vec<Option<Rect>>,
        /// The button of the menu.
        menu: Option<Rect>,
        texts: Vec<(String, Color32)>,
        /// The filled areas, with their colours.
        areas: Vec<(Rect, Color32)>,
    }

    impl Drawn {
        fn shows(&self, text: &str) -> bool {
            self.texts.iter().any(|(drawn, _)| drawn == text)
        }
    }

    fn read(shape: &Shape, drawn: &mut Drawn) {
        match shape {
            Shape::Text(text) => {
                let color = text.galley.job.sections[0].format.color;
                drawn.texts.push((text.galley.text().to_owned(), color));
            }
            Shape::Rect(area) => drawn.areas.push((area.rect, area.fill)),
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| read(shape, drawn)),
            _ => {}
        }
    }

    impl Row {
        fn new() -> Self {
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            // The first question turns the registry of the native flows on.
            let _ = icons::qa_control_rect(&ctx, MENU);
            Self { ctx, chosen: 0 }
        }

        /// A frame of a row `width` points wide, laid out as `studio_context_row` does: the
        /// tabs, a line and the tools, up to Visualização and the help at the right.
        fn frame(
            &mut self,
            width: f32,
            entries: &[Entry<usize>],
            events: Vec<egui::Event>,
        ) -> Drawn {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1900., 900.))),
                events,
                ..Default::default()
            };
            let chosen = &mut self.chosen;
            let mut drawn = None;
            let output = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let right = 26. + ui.spacing().item_spacing.x + 26. + 8.;
                        let rect = Rect::from_min_size(
                            Pos2::new(10., 10.),
                            vec2((width - right).max(0.), 30.),
                        );
                        let mut left = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        let mut tab = StudioTab::Paint;
                        crate::studio::tabs_row(&mut left, &mut tab);
                        widgets::divider(&mut left);
                        let room = left.available_width();
                        let start = left.cursor().left();
                        let names: Vec<_> = entries.iter().map(|entry| entry.name).collect();
                        let fit = tools_fit(&left, room, &names);
                        choice(&mut left, chosen, entries);
                        let found = |name: &str| icons::qa_control_rect(ctx, name);
                        drawn = Some(Drawn {
                            fit,
                            room,
                            used: left.min_rect().right() - start,
                            tools: names.iter().map(|name| found(name)).collect(),
                            menu: found(MENU),
                            texts: Vec::new(),
                            areas: Vec::new(),
                        });
                    });
            });
            let mut drawn = drawn.unwrap();
            for shape in &output.shapes {
                read(&shape.shape, &mut drawn);
            }
            drawn
        }

        fn click(&mut self, width: f32, entries: &[Entry<usize>], at: Pos2) {
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for event in [egui::Event::PointerMoved(at), button(true), button(false)] {
                self.frame(width, entries, vec![event]);
            }
        }
    }

    /// The width of the Studio's rows in a window `window` points wide with its side panels as
    /// they open (the numbers of `Editor::hierarchy` and `widgets::properties_panel`; under 800
    /// points only one of them shows) and 8 points of margin at each side of the centre.
    fn centre(window: f32) -> f32 {
        let hierarchy = (window * 0.17).clamp(120., 220.);
        let properties = (window * 0.23).clamp(140., 290.);
        let properties = if window < 800. { 0. } else { properties };
        window - hierarchy - properties - 16.
    }

    #[test]
    fn the_tools_keep_the_approved_order() {
        let names: Vec<_> = entries().iter().map(|entry| entry.name).collect();
        assert_eq!(
            names,
            [
                "Pincel",
                "Borracha",
                "Preencher",
                "Gradiente",
                "Formas",
                "Conta-gotas",
                "Selecionar faces",
                "Selecionar área"
            ]
        );
        // The tools of now are among the nine, in the same order and with the same keys.
        let mut nine = NINE.iter();
        for entry in entries() {
            assert!(
                nine.any(|tool| *tool == (entry.name, entry.key)),
                "{} is out of its place",
                entry.name
            );
        }
    }

    #[test]
    fn the_hover_text_of_a_tool_starts_with_its_name_and_its_key() {
        let starts = [
            "Pincel (B). Pinta",
            "Borracha (E). Apaga",
            "Preencher (G). Preenche",
            "Gradiente (D). Passa de uma cor a outra ao longo do arrasto, na textura. Shift",
            "Formas (U). Desenha um retângulo ou uma elipse na textura: arraste",
            "Conta-gotas (I). Copia",
            "Selecionar faces (F). Escolha",
            "Selecionar área (M). Arraste na textura para marcar um retângulo de pixels: as outras \
             ferramentas só pintam dentro dele. Arraste por dentro para mover os pixels. Esc solta \
             a área.",
        ];
        assert_eq!(entries().len(), starts.len());
        for (entry, start) in entries().iter().zip(starts) {
            assert!(entry.tip.starts_with(start), "{}", entry.tip);
        }
    }

    #[test]
    fn each_window_of_the_layout_matrix_has_its_form_of_the_tools() {
        use ToolsFit::*;
        let mut row = Row::new();
        let [now, nine] = sets();
        // The window in pixels, the scale of the interface, and the form of the nine tools.
        for (window, scale, expected) in [
            (1440., 0.8, Named),
            (1440., 1., Named),
            (1440., 1.6, Menu),
            (920., 0.8, Icons),
            (920., 1., Menu),
            (920., 1.6, Menu),
        ] {
            let drawn = row.frame(centre(window / scale), &nine, vec![]);
            assert_eq!(drawn.fit, expected, "{window} at {scale}: {}", drawn.room);
        }
        // The room the captures of the prototype have: the window of 1440, and the one of 920
        // with the wide Propriedades it keeps from a larger window.
        for (width, room, expected) in [(914., 584., Named), (437., 107., Menu)] {
            for entries in [&now, &nine] {
                let drawn = row.frame(width, entries, vec![]);
                assert!((drawn.room - room).abs() < 2., "{} of {room}", drawn.room);
                assert_eq!(drawn.fit, expected, "at {width}");
            }
        }
    }

    #[test]
    fn the_chosen_tool_alone_shows_its_name_and_the_tools_keep_inside_the_row() {
        let mut row = Row::new();
        for entries in sets() {
            let mut seen = Vec::new();
            for width in (0..=1800).step_by(10).map(|width| width as f32) {
                let mut fits = Vec::new();
                for chosen in 0..entries.len() {
                    row.chosen = chosen;
                    let drawn = row.frame(width, &entries, vec![]);
                    let case = format!("{} tools, {chosen} at {width}", entries.len());
                    assert_eq!(row.chosen, chosen, "{case}");
                    let in_menu = drawn.fit == ToolsFit::Menu;
                    assert_eq!(drawn.menu.is_some(), in_menu, "{case}");
                    for (place, entry) in entries.iter().enumerate() {
                        let named = drawn.fit == ToolsFit::Named && place == chosen;
                        assert_eq!(drawn.shows(entry.name), named, "{case}: {}", entry.name);
                        // Named or not, each button answers to the name of its tool.
                        let button = drawn.tools[place];
                        assert_eq!(button.is_none(), in_menu, "{case}: {}", entry.name);
                        if let Some(button) = button {
                            assert!((button.height() - 24.).abs() < 0.1, "{case}");
                            let icon_only = (button.width() - 26.).abs() < 0.1;
                            assert_eq!(icon_only, !named, "{case}: {button:?}");
                        }
                    }
                    assert!(
                        in_menu || drawn.used <= drawn.room + 0.5,
                        "{case}: {} of {}",
                        drawn.used,
                        drawn.room
                    );
                    fits.push(drawn.fit);
                }
                // Choosing another tool never changes the form of the row.
                assert!(fits.iter().all(|fit| *fit == fits[0]), "{width}: {fits:?}");
                seen.push(fits[0]);
            }
            // As the row grows: the menu, the icons, and the icons with the name in use.
            seen.dedup();
            let last = seen.len().saturating_sub(3);
            assert_eq!(
                seen[last..],
                [ToolsFit::Menu, ToolsFit::Icons, ToolsFit::Named]
            );
        }
    }

    #[test]
    fn the_choice_is_as_wide_as_the_prototype_draws_it() {
        let mut row = Row::new();
        let [_, nine] = sets();
        // 230 points and the button of the chosen tool.
        for (name, wide) in [
            ("Pincel", 302.),
            ("Formas", 310.),
            ("Selecionar área", 355.),
            ("Selecionar faces", 360.),
        ] {
            row.chosen = nine.iter().position(|entry| entry.name == name).unwrap();
            let used = row.frame(914., &nine, vec![]).used;
            assert!((used - wide).abs() <= 2., "{name}: {used} of {wide}");
        }
    }

    #[test]
    fn a_short_row_opens_the_tools_in_a_menu_with_their_keys() {
        const WIDTH: f32 = 437.;
        for entries in sets() {
            let mut row = Row::new();
            row.chosen = 1;
            let button = row.frame(WIDTH, &entries, vec![]).menu.unwrap();
            assert!((button.size() - vec2(26., 24.)).length() < 0.1);
            row.click(WIDTH, &entries, button.center());
            // A menu fades in over a few frames.
            for _ in 0..20 {
                row.frame(WIDTH, &entries, vec![]);
            }
            let open = row.frame(WIDTH, &entries, vec![]);
            let filled = |color| {
                let found = open.areas.iter().find(|(_, fill)| *fill == color);
                found.expect("an area of this colour").0
            };
            // The button is lit while its menu, 210 points wide with its border, is open.
            assert!(filled(theme::ACCENT_SOFT).contains(button.center()));
            let menu = filled(theme::BG_WINDOW).width();
            assert!((208. ..=212.).contains(&menu), "{menu}");
            for (place, entry) in entries.iter().enumerate() {
                let line = open.tools[place].unwrap();
                assert!((line.height() - 20.).abs() < 0.1, "{}", entry.name);
                assert!((line.width() - MENU_WIDTH).abs() < 1., "{}", line.width());
                let ink = |text: &str| {
                    let found = open.texts.iter().find(|(drawn, _)| drawn == text);
                    found.unwrap_or_else(|| panic!("{text} is missing")).1
                };
                let expected = if place == 1 {
                    [CHOSEN_TEXT; 2]
                } else {
                    [theme::TEXT, theme::TEXT_MUTED]
                };
                assert_eq!(
                    [ink(entry.name), ink(entry.key)],
                    expected,
                    "{}",
                    entry.name
                );
            }
            // A click on a line chooses its tool and closes the menu.
            let last = entries.len() - 1;
            let at = open.tools[last].unwrap().center();
            row.click(WIDTH, &entries, at);
            row.frame(WIDTH, &entries, vec![]);
            let closed = row.frame(WIDTH, &entries, vec![]);
            assert_eq!(row.chosen, last);
            assert!(!closed.shows(entries[last].key));
        }
    }
}
