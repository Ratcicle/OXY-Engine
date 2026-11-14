//! The keys of the UV tab, and the list of them the Studio shows.
use super::select::UvMode;
use crate::app::Editor;
use crate::{theme, widgets};
use egui::{Key, Modifiers, RichText};
use oxy_core::geometry::uv::Flip;

/// The name of the button that shows the list, beside Visualização.
pub(crate) const HELP: &str = "Atalhos do UV";

/// What the keys and the mouse do in the UV tab, as the list tells it.
pub(crate) const SHORTCUTS: [(&str, &str); 9] = [
    ("Ilha, Face, Ponto", "1, 2, 3"),
    ("Selecionar tudo", "Ctrl+A"),
    ("Mover 1 pixel", "Setas"),
    ("Girar 90°", "R"),
    ("Espelhar ↔ e ↕", "H e V"),
    ("Mover sem encaixe", "Ctrl ao arrastar"),
    ("Escalar na proporção", "Shift na alça"),
    ("Zoom na textura", "Roda do mouse"),
    ("Deslocar a textura", "Botão do meio"),
];

/// The key that chooses each mode.
const MODE_KEYS: [(Key, UvMode); 3] = [
    (Key::Num1, UvMode::Island),
    (Key::Num2, UvMode::Face),
    (Key::Num3, UvMode::Point),
];

/// The arrows, and the way each one moves the selection across and down the image.
const ARROWS: [(Key, [i8; 2]); 4] = [
    (Key::ArrowLeft, [-1, 0]),
    (Key::ArrowRight, [1, 0]),
    (Key::ArrowUp, [0, -1]),
    (Key::ArrowDown, [0, 1]),
];

pub(crate) const ROTATE_KEY: Key = Key::R;
pub(crate) const MIRROR_KEYS: [(Key, Flip); 2] =
    [(Key::H, Flip::Horizontal), (Key::V, Flip::Vertical)];

/// What a key asks of the UV tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UvKey {
    Mode(UvMode),
    SelectAll,
    /// An arrow: one pixel this way, across and down.
    Nudge([i8; 2]),
    /// A quarter turn.
    Rotate,
    Mirror(Flip),
}

/// What this frame's keys ask of the UV tab. Ctrl+A goes with Ctrl alone; every other key goes
/// with no modifier. The arrows repeat while held, and the others answer once for each press.
pub(crate) fn uv_key(input: &egui::InputState) -> Option<UvKey> {
    let modifiers = input.modifiers;
    if modifiers.matches_exact(Modifiers::COMMAND) && widgets::pressed_once(input, Key::A) {
        return Some(UvKey::SelectAll);
    }
    if !modifiers.is_none() {
        return None;
    }
    if let Some((_, by)) = ARROWS.into_iter().find(|(key, _)| input.key_pressed(*key)) {
        return Some(UvKey::Nudge(by));
    }
    if let Some((_, mode)) = MODE_KEYS
        .into_iter()
        .find(|(key, _)| widgets::pressed_once(input, *key))
    {
        return Some(UvKey::Mode(mode));
    }
    if widgets::pressed_once(input, ROTATE_KEY) {
        return Some(UvKey::Rotate);
    }
    MIRROR_KEYS
        .into_iter()
        .find(|(key, _)| widgets::pressed_once(input, *key))
        .map(|(_, flip)| UvKey::Mirror(flip))
}

/// The key of `mode`, for its tooltip.
pub(crate) fn mode_key(mode: UvMode) -> &'static str {
    MODE_KEYS
        .into_iter()
        .find(|(_, other)| *other == mode)
        .map_or("", |(key, _)| key.name())
}

/// The list of shortcuts, as the menu of its button shows it.
pub(crate) fn list(ui: &mut egui::Ui) {
    ui.set_min_width(250.);
    widgets::menu_label(ui, HELP);
    egui::Grid::new("uv_shortcuts")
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
    /// Whether the UV tab of the Studio is what the window shows.
    pub(crate) fn uv_shown(&self) -> bool {
        self.tab == crate::app::Tab::Studio
            && self.studio.tab == crate::studio::StudioTab::Uv
            && !self.showing_game()
    }
    /// The keys of the UV tab. The caller keeps them from text fields, dialogs and the
    /// navigation of the view.
    pub(crate) fn uv_shortcuts(&mut self, ctx: &egui::Context) {
        let key = ctx.input(uv_key);
        if key == Some(UvKey::SelectAll) {
            // Elsewhere Ctrl+A selects every piece of the Studio: here, of the image.
            ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A));
        }
        // In the middle of a gesture the selection and the mode stay as they are.
        if ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        match key {
            Some(UvKey::Mode(mode)) => self.set_uv_mode(mode),
            Some(UvKey::SelectAll) => self.uv_select_all(),
            Some(UvKey::Nudge(by)) => self.uv_nudge(by),
            Some(UvKey::Rotate) => self.uv_rotate_quarter(),
            Some(UvKey::Mirror(flip)) => self.uv_mirror(flip),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a key press asks; `held` looks at the frame of its first repeat.
    fn key(key: Key, modifiers: Modifiers, held: bool) -> Option<UvKey> {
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
            let _ = ctx.run(input, |ctx| result = Some(ctx.input(uv_key)));
        }
        result.unwrap()
    }

    #[test]
    fn the_digits_choose_what_a_click_selects() {
        for (digit, mode) in [
            (Key::Num1, UvMode::Island),
            (Key::Num2, UvMode::Face),
            (Key::Num3, UvMode::Point),
        ] {
            assert_eq!(key(digit, Modifiers::NONE, false), Some(UvKey::Mode(mode)));
            // Alt+digit is a ready-made view of the Studio, and a held key chooses once.
            assert_eq!(key(digit, Modifiers::ALT, false), None, "{digit:?}");
            assert_eq!(key(digit, Modifiers::SHIFT, false), None);
            assert_eq!(key(digit, Modifiers::NONE, true), None);
        }
        // Modelagem has a fourth mode; this tab has three.
        assert_eq!(key(Key::Num4, Modifiers::NONE, false), None);
        assert_eq!(mode_key(UvMode::Island), "1");
        assert_eq!(mode_key(UvMode::Point), "3");
    }

    #[test]
    fn the_arrows_move_a_pixel_and_repeat_while_held() {
        for (arrow, by) in [
            (Key::ArrowLeft, [-1, 0]),
            (Key::ArrowRight, [1, 0]),
            (Key::ArrowUp, [0, -1]),
            (Key::ArrowDown, [0, 1]),
        ] {
            assert_eq!(key(arrow, Modifiers::NONE, false), Some(UvKey::Nudge(by)));
            assert_eq!(key(arrow, Modifiers::NONE, true), Some(UvKey::Nudge(by)));
            for modifiers in [Modifiers::SHIFT, Modifiers::CTRL, Modifiers::ALT] {
                assert_eq!(key(arrow, modifiers, false), None, "{arrow:?}");
            }
        }
    }

    #[test]
    fn r_h_and_v_turn_and_mirror_once_for_each_press() {
        assert_eq!(key(Key::R, Modifiers::NONE, false), Some(UvKey::Rotate));
        assert_eq!(
            key(Key::H, Modifiers::NONE, false),
            Some(UvKey::Mirror(Flip::Horizontal))
        );
        assert_eq!(
            key(Key::V, Modifiers::NONE, false),
            Some(UvKey::Mirror(Flip::Vertical))
        );
        for letter in [Key::R, Key::H, Key::V] {
            // Held down, the selection must not spin. With Shift, R and V are of Modelagem.
            assert_eq!(key(letter, Modifiers::NONE, true), None, "{letter:?}");
            for modifiers in [Modifiers::SHIFT, Modifiers::CTRL, Modifiers::ALT] {
                assert_eq!(key(letter, modifiers, false), None, "{letter:?}");
            }
        }
        // The keys of the other tabs ask nothing here.
        for other in [Key::W, Key::E, Key::B, Key::G, Key::X, Key::Space] {
            assert_eq!(key(other, Modifiers::NONE, false), None, "{other:?}");
        }
    }

    #[test]
    fn ctrl_a_selects_everything() {
        assert_eq!(
            key(Key::A, Modifiers::CTRL | Modifiers::COMMAND, false),
            Some(UvKey::SelectAll)
        );
        assert_eq!(key(Key::A, Modifiers::NONE, false), None);
        assert_eq!(key(Key::A, Modifiers::SHIFT, false), None);
        let more = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(key(Key::A, more, false), None);
        // Held down, it selects once.
        assert_eq!(
            key(Key::A, Modifiers::CTRL | Modifiers::COMMAND, true),
            None
        );
    }

    #[test]
    fn the_list_tells_every_key_the_tab_answers_to() {
        let keys = |what: &str| {
            SHORTCUTS
                .iter()
                .find(|(name, _)| *name == what)
                .map(|(_, keys)| *keys)
        };
        let modes = UvMode::ALL.map(|(_, name)| name).join(", ");
        let digits = UvMode::ALL.map(|(mode, _)| mode_key(mode)).join(", ");
        assert_eq!(keys(&modes), Some(digits.as_str()));
        assert_eq!(keys("Selecionar tudo"), Some("Ctrl+A"));
        assert_eq!(keys("Mover 1 pixel"), Some("Setas"));
        assert_eq!(keys("Girar 90°"), Some(ROTATE_KEY.name()));
        let mirrors = MIRROR_KEYS.map(|(key, _)| key.name()).join(" e ");
        assert_eq!(keys("Espelhar ↔ e ↕"), Some(mirrors.as_str()));
        assert_eq!(keys("Mover sem encaixe"), Some("Ctrl ao arrastar"));
        assert_eq!(keys("Escalar na proporção"), Some("Shift na alça"));
    }

    #[test]
    fn the_guide_lists_the_same_shortcuts() {
        let guide = include_str!("../../../../../docs/guia-do-editor.md");
        let row = guide
            .lines()
            .find(|line| line.starts_with("| UV |"))
            .expect("The table of shortcuts has a row for UV");
        for (what, keys) in SHORTCUTS {
            let keys = keys.replace(" e ", "** e **");
            assert!(row.contains(&format!("**{keys}** {what}")), "{what}: {row}");
        }
    }
}
