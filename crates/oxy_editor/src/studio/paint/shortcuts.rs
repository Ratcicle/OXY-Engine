//! The keys of the Pintura tab, and the list of them the Studio shows.
use crate::app::Editor;
use crate::studio::PaintTool;
use crate::{theme, widgets};
use egui::{Event, Key, Modifiers, RichText};
use oxy_core::painting::Flip;

/// The name of the button that shows the list, beside Visualização.
pub(crate) const HELP: &str = "Atalhos da pintura";

/// What the keys and the mouse do in the Pintura tab, as the list tells it.
pub(crate) const SHORTCUTS: [(&str, &str); 22] = [
    ("Pincel", "B"),
    ("Borracha", "E"),
    ("Carimbo", "S"),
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
    ("Origem do carimbo", "Ctrl+clique"),
    ("Selecionar tudo", "Ctrl+A"),
    ("Copiar, cortar e colar", "Ctrl+C, Ctrl+X, Ctrl+V"),
    ("Apagar a área", "Delete"),
    ("Mover 1 pixel", "Setas"),
    ("Espelhar ↔ e ↕, girar 90°", "H, V e R"),
    ("Pousar e desistir", "Enter e Esc"),
    ("Zoom na textura", "Roda do mouse"),
    ("Deslocar a textura", "Botão do meio"),
];

/// The key that chooses each tool.
const TOOL_KEYS: [(Key, PaintTool); 9] = [
    (Key::B, PaintTool::Brush),
    (Key::E, PaintTool::Eraser),
    (Key::S, PaintTool::Stamp),
    (Key::G, PaintTool::Fill),
    (Key::D, PaintTool::Gradient),
    (Key::U, PaintTool::Shapes),
    (Key::I, PaintTool::Sample),
    (Key::F, PaintTool::Select),
    (Key::M, PaintTool::Area),
];

/// How far an arrow with Shift takes the piece, in pixels; alone, one.
const LONG_NUDGE: i64 = 8;

/// What a key asks of the area, or of its pixels with Selecionar área.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PieceKey {
    /// An arrow: this many pixels across and down.
    Nudge([i64; 2]),
    Turn,
    Flip(Flip),
    /// Enter.
    Land,
    /// The keys of the clipboard, which arrive as events of their own (see `clipboard`).
    Copy,
    Cut,
    Paste,
    /// Ctrl+A.
    All,
    /// Delete, with any modifier and with its repeats.
    Erase,
}

/// What this event asks of the area or of its pixels. The letters and Enter go alone and once for
/// each press; the arrows go alone or with Shift, and repeat while held.
fn piece_key(event: &Event) -> Option<PieceKey> {
    match event {
        Event::Copy => return Some(PieceKey::Copy),
        Event::Cut => return Some(PieceKey::Cut),
        Event::Paste(_) => return Some(PieceKey::Paste),
        _ => {}
    }
    let Event::Key {
        key,
        pressed: true,
        repeat,
        modifiers,
        ..
    } = event
    else {
        return None;
    };
    match key {
        Key::Delete => return Some(PieceKey::Erase),
        Key::A if modifiers.matches_logically(Modifiers::COMMAND) => return Some(PieceKey::All),
        _ => {}
    }
    let step = match *modifiers {
        Modifiers::NONE => 1,
        Modifiers::SHIFT => LONG_NUDGE,
        _ => return None,
    };
    let once = step == 1 && !repeat;
    Some(match key {
        Key::ArrowLeft => PieceKey::Nudge([-step, 0]),
        Key::ArrowRight => PieceKey::Nudge([step, 0]),
        Key::ArrowUp => PieceKey::Nudge([0, -step]),
        Key::ArrowDown => PieceKey::Nudge([0, step]),
        Key::R if once => PieceKey::Turn,
        Key::H if once => PieceKey::Flip(Flip::Horizontal),
        Key::V if once => PieceKey::Flip(Flip::Vertical),
        Key::Enter if once => PieceKey::Land,
        _ => return None,
    })
}

/// Every press of this frame that asks something of the area or of its pixels, in order: a slow
/// frame may hold more than one.
pub(super) fn piece_keys(input: &egui::InputState) -> Vec<PieceKey> {
    input.events.iter().filter_map(piece_key).collect()
}

/// Whether Enter, alone, went down this frame.
pub(super) fn enter_pressed(input: &egui::InputState) -> bool {
    piece_keys(input).contains(&PieceKey::Land)
}

/// Takes Enter from this frame's keys, so a control with the focus of the keyboard is not
/// clicked by it.
pub(super) fn take_enter(input: &mut egui::InputState) {
    input.consume_key(Modifiers::NONE, Key::Enter);
}

/// Takes the arrows from this frame's keys, so they change no text selected in a label.
pub(super) fn take_arrows(input: &mut egui::InputState) {
    input.events.retain(|event| {
        !matches!(
            event,
            Event::Key {
                key: Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown,
                pressed: true,
                ..
            }
        )
    });
}

/// Takes the repeats of Enter and of Space from this frame's keys: each would click again the
/// control with the focus of the keyboard.
pub(super) fn take_click_repeats(input: &mut egui::InputState) {
    input.events.retain(|event| {
        !matches!(
            event,
            Event::Key {
                key: Key::Enter | Key::Space,
                pressed: true,
                repeat: true,
                ..
            }
        )
    });
}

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
    /// Whether the Pintura tab shows with Selecionar área in use.
    pub(crate) fn marks_area(&self) -> bool {
        self.painting_shown() && self.studio.tool == PaintTool::Area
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
            Some(PaintKey::Tool(tool)) => {
                if tool == PaintTool::Area && self.studio.tool != tool {
                    // Its Ctrl+C is of the pixels, and a click on a label may have left one
                    // (see `widgets::drop_clicked_label`).
                    widgets::drop_text_selection(ctx);
                }
                self.studio.tool = tool;
            }
            Some(PaintKey::SwapColors) => self.studio.swap_colors(),
            Some(PaintKey::Radius { larger }) => self.studio.options.step_radius(larger),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            (Key::S, PaintTool::Stamp),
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
            ("Carimbo", PaintTool::Stamp),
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
        assert_eq!(keys("Origem do carimbo"), Some("Ctrl+clique"));
        assert_eq!(keys("Selecionar tudo"), Some("Ctrl+A"));
        let clipboard = Some("Ctrl+C, Ctrl+X, Ctrl+V");
        assert_eq!(keys("Copiar, cortar e colar"), clipboard);
        assert_eq!(keys("Apagar a área"), Some("Delete"));
        assert_eq!(keys("Mover 1 pixel"), Some("Setas"));
        assert_eq!(keys("Espelhar ↔ e ↕, girar 90°"), Some("H, V e R"));
        assert_eq!(keys("Pousar e desistir"), Some("Enter e Esc"));
    }

    #[test]
    fn the_keys_of_the_piece_go_alone_and_only_the_arrows_repeat() {
        let ask = |key, modifiers, repeat| {
            piece_key(&Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat,
                modifiers,
            })
        };
        let others = [Modifiers::CTRL, Modifiers::COMMAND, Modifiers::ALT];
        for (key, by) in [
            (Key::ArrowLeft, [-1, 0]),
            (Key::ArrowRight, [1, 0]),
            (Key::ArrowUp, [0, -1]),
            (Key::ArrowDown, [0, 1]),
        ] {
            for repeat in [false, true] {
                let alone = ask(key, Modifiers::NONE, repeat);
                assert_eq!(alone, Some(PieceKey::Nudge(by)));
                let long = PieceKey::Nudge(by.map(|by| by * 8));
                assert_eq!(ask(key, Modifiers::SHIFT, repeat), Some(long));
                for modifiers in others {
                    assert_eq!(ask(key, modifiers, repeat), None);
                }
            }
        }
        for (key, asked) in [
            (Key::R, PieceKey::Turn),
            (Key::H, PieceKey::Flip(Flip::Horizontal)),
            (Key::V, PieceKey::Flip(Flip::Vertical)),
            (Key::Enter, PieceKey::Land),
        ] {
            assert_eq!(ask(key, Modifiers::NONE, false), Some(asked));
            assert_eq!(ask(key, Modifiers::NONE, true), None, "{key:?} held");
            for modifiers in others.into_iter().chain([Modifiers::SHIFT]) {
                assert_eq!(ask(key, modifiers, false), None, "{key:?} {modifiers:?}");
            }
        }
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
