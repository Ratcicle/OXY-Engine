//! The keys of the Pintura tab, and the list of them the Studio shows.
use crate::app::Editor;
use crate::studio::PaintTool;
use crate::{theme, widgets};
use egui::{Key, RichText};

/// The name of the button that shows the list, beside Visualização.
pub(crate) const HELP: &str = "Atalhos da pintura";

/// What the keys and the mouse do in the Pintura tab, as the list tells it.
pub(crate) const SHORTCUTS: [(&str, &str); 16] = [
    ("Pincel", "B"),
    ("Borracha", "E"),
    ("Preencher", "G"),
    ("Gradiente", "D"),
    ("Formas", "U"),
    ("Conta-gotas", "I"),
    ("Selecionar faces", "F"),
    ("Selecionar área", "M"),
    ("Trocar as duas cores", "X"),
    ("Raio menor e maior", "[ e ]"),
    ("Linha reta até o clique", "Shift+clique"),
    ("Conta-gotas rápido", "Alt+clique"),
    ("Selecionar tudo", "Ctrl+A"),
    ("Apagar a área", "Delete"),
    ("Zoom na textura", "Roda do mouse"),
    ("Deslocar a textura", "Botão do meio"),
];

/// The key that chooses each tool.
const TOOL_KEYS: [(Key, PaintTool); 8] = [
    (Key::B, PaintTool::Brush),
    (Key::E, PaintTool::Eraser),
    (Key::G, PaintTool::Fill),
    (Key::D, PaintTool::Gradient),
    (Key::U, PaintTool::Shapes),
    (Key::I, PaintTool::Sample),
    (Key::F, PaintTool::Select),
    (Key::M, PaintTool::Area),
];

/// What a key asks of the Pintura tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaintKey {
    Tool(PaintTool),
    SwapColors,
    /// `[` and `]`.
    Radius {
        larger: bool,
    },
}

/// What this frame's keys ask of the Pintura tab. The letters go alone, with no modifier, and
/// once for each press; the brackets repeat while held, and count with the AltGr some keyboards
/// need to type them.
pub(crate) fn paint_key(input: &egui::InputState) -> Option<PaintKey> {
    if let Some(larger) = widgets::bracket_step(input) {
        return Some(PaintKey::Radius { larger });
    }
    if !input.modifiers.is_none() {
        return None;
    }
    if widgets::pressed_once(input, Key::X) {
        return Some(PaintKey::SwapColors);
    }
    TOOL_KEYS
        .into_iter()
        .find(|(key, _)| widgets::pressed_once(input, *key))
        .map(|(_, tool)| PaintKey::Tool(tool))
}

/// The key of `tool`, for its tooltip.
pub(crate) fn tool_key(tool: PaintTool) -> &'static str {
    TOOL_KEYS
        .into_iter()
        .find(|(_, other)| *other == tool)
        .map_or("", |(key, _)| key.name())
}

/// The list of shortcuts, as the menu of its button shows it.
pub(crate) fn list(ui: &mut egui::Ui) {
    ui.set_min_width(250.);
    widgets::menu_label(ui, HELP);
    egui::Grid::new("paint_shortcuts")
        .num_columns(2)
        .spacing([18., 6.])
        .show(ui, |ui| {
            for (what, keys) in SHORTCUTS {
                ui.label(RichText::new(what).size(12.5).color(theme::TEXT));
                ui.label(
                    RichText::new(keys)
                        .font(egui::FontId::monospace(12.))
                        .color(theme::VIEW_SHORTCUT),
                );
                ui.end_row();
            }
        });
}

impl Editor {
    /// Whether the Pintura tab of the Studio is what the window shows.
    pub(crate) fn painting_shown(&self) -> bool {
        self.tab == crate::app::Tab::Studio
            && self.studio.tab == crate::studio::StudioTab::Paint
            && !self.showing_game()
    }
    /// The keys of the Pintura tab. The caller keeps them from text fields, dialogs and the
    /// navigation of the view.
    pub(crate) fn paint_shortcuts(&mut self, ctx: &egui::Context) {
        // In the middle of a stroke the tool and the brush stay as they are. So they do in the
        // frame where a drag ends: the panel still has to take it.
        if ctx.input(|i| i.pointer.any_down()) || self.paint_dragging() {
            return;
        }
        match ctx.input(paint_key) {
            Some(PaintKey::Tool(tool)) => self.studio.tool = tool,
            Some(PaintKey::SwapColors) => self.studio.swap_colors(),
            Some(PaintKey::Radius { larger }) => self.studio.options.step_radius(larger),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    /// What a key press asks; `held` looks at the frame of its first repeat.
    fn key(key: Key, modifiers: Modifiers, held: bool) -> Option<PaintKey> {
        let ctx = egui::Context::default();
        let mut result = None;
        for repeat in [false, true].into_iter().take(1 + usize::from(held)) {
            let input = egui::RawInput {
                modifiers,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| result = Some(ctx.input(paint_key)));
        }
        result.unwrap()
    }

    #[test]
    fn a_letter_alone_chooses_its_tool() {
        for (letter, tool) in [
            (Key::B, PaintTool::Brush),
            (Key::E, PaintTool::Eraser),
            (Key::G, PaintTool::Fill),
            (Key::D, PaintTool::Gradient),
            (Key::U, PaintTool::Shapes),
            (Key::I, PaintTool::Sample),
            (Key::F, PaintTool::Select),
            (Key::M, PaintTool::Area),
        ] {
            assert_eq!(
                key(letter, Modifiers::NONE, false),
                Some(PaintKey::Tool(tool))
            );
            // With a modifier the letter is another command: Ctrl+E, Shift+F, Alt+B.
            for modifiers in [
                Modifiers::CTRL,
                Modifiers::COMMAND,
                Modifiers::SHIFT,
                Modifiers::ALT,
            ] {
                assert_eq!(key(letter, modifiers, false), None, "{letter:?}");
            }
            // Held down, it chooses once.
            assert_eq!(key(letter, Modifiers::NONE, true), None);
        }
        // The keys of the other tabs ask nothing here.
        for other in [Key::W, Key::R, Key::C, Key::P, Key::Num1, Key::Space] {
            assert_eq!(key(other, Modifiers::NONE, false), None, "{other:?}");
        }
    }

    #[test]
    fn x_swaps_the_colours_once_for_each_press() {
        assert_eq!(
            key(Key::X, Modifiers::NONE, false),
            Some(PaintKey::SwapColors)
        );
        // Held down, the colours must not flicker.
        assert_eq!(key(Key::X, Modifiers::NONE, true), None);
        assert_eq!(key(Key::X, Modifiers::SHIFT, false), None);
    }

    #[test]
    fn the_brackets_change_the_radius_and_repeat_while_held() {
        let smaller = Some(PaintKey::Radius { larger: false });
        let larger = Some(PaintKey::Radius { larger: true });
        assert_eq!(key(Key::OpenBracket, Modifiers::NONE, false), smaller);
        assert_eq!(key(Key::CloseBracket, Modifiers::NONE, false), larger);
        assert_eq!(key(Key::CloseBracket, Modifiers::NONE, true), larger);
        // AltGr, as the keyboards that have no bracket key of their own type them.
        let alt_gr = Modifiers::CTRL | Modifiers::ALT;
        assert_eq!(key(Key::OpenBracket, alt_gr, false), smaller);
        assert_eq!(key(Key::CloseBracket, Modifiers::CTRL, false), None);
        assert_eq!(key(Key::CloseBracket, Modifiers::SHIFT, false), None);
    }

    #[test]
    fn the_list_tells_every_key_the_tab_answers_to() {
        let keys = |what: &str| {
            SHORTCUTS
                .iter()
                .find(|(name, _)| *name == what)
                .map(|(_, keys)| *keys)
        };
        for (name, tool) in [
            ("Pincel", PaintTool::Brush),
            ("Borracha", PaintTool::Eraser),
            ("Preencher", PaintTool::Fill),
            ("Gradiente", PaintTool::Gradient),
            ("Formas", PaintTool::Shapes),
            ("Conta-gotas", PaintTool::Sample),
            ("Selecionar faces", PaintTool::Select),
            ("Selecionar área", PaintTool::Area),
        ] {
            assert_eq!(keys(name), Some(tool_key(tool)), "{name}");
        }
        assert_eq!(tool_key(PaintTool::Brush), "B");
        assert_eq!(keys("Trocar as duas cores"), Some("X"));
        assert_eq!(keys("Raio menor e maior"), Some("[ e ]"));
        assert_eq!(keys("Linha reta até o clique"), Some("Shift+clique"));
        assert_eq!(keys("Conta-gotas rápido"), Some("Alt+clique"));
        assert_eq!(keys("Selecionar tudo"), Some("Ctrl+A"));
        assert_eq!(keys("Apagar a área"), Some("Delete"));
    }

    #[test]
    fn the_guide_lists_the_same_shortcuts() {
        let guide = include_str!("../../../../../docs/guia-do-editor.md");
        let row = guide
            .lines()
            .find(|line| line.starts_with("| Pintura |"))
            .expect("The table of shortcuts has a row for Pintura");
        for (what, keys) in SHORTCUTS {
            let keys = keys.replace(" e ", "** e **");
            assert!(row.contains(&format!("**{keys}** {what}")), "{what}: {row}");
        }
    }
}
