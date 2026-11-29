//! The keys of the Animação tab, and the list of them the Studio shows.
//!
//! Ctrl+C and Ctrl+V never reach egui as key presses: egui-winit turns them into
//! `Event::Copy` and, while the system clipboard holds a text, `Event::Paste`. So those two are
//! read as events (with Shift for the pose), and copying puts a short text on the clipboard so
//! that the next Ctrl+V arrives.
use super::keys_menu::KeyOp;
use crate::{app::Editor, theme, widgets};
use egui::{Event, Key, Modifiers, RichText};

/// The name of the button that shows the list, beside Visualização.
pub(crate) const HELP: &str = "Atalhos da animação";

/// What the keys and the mouse do in the Animação tab, as the list tells it.
pub(crate) const SHORTCUTS: [(&str, &str); 11] = [
    ("Quadro-chave no cursor", "Q"),
    ("Mover quadros 1 e 10", "Ctrl(+Shift)+setas"),
    ("Copiar e colar quadros", "Ctrl+C, Ctrl+V"),
    ("Copiar e colar pose", "Ctrl+Shift+C/V"),
    ("Duplicar", "Ctrl+D"),
    ("Selecionar tudo", "Ctrl+A"),
    ("Excluir", "Delete"),
    ("Mover sem encaixe", "Alt ao arrastar"),
    ("Zoom no tempo", "Ctrl+roda"),
    ("Rolar no tempo", "Shift+roda"),
    ("Reproduzir, quadro a quadro", "Espaço, setas"),
];

/// The key that records a key at the cursor.
pub(crate) const RECORD_KEY: Key = Key::Q;

/// Takes the events of `kind` out of `input`; whether there was one.
fn take(input: &mut egui::InputState, kind: impl Fn(&Event) -> bool) -> bool {
    let before = input.events.len();
    input.events.retain(|event| !kind(event));
    input.events.len() != before
}

/// What this frame's keys ask of the keys or the poses, consumed from `input` when they ask
/// something. Without the timeline's focus only Q and the pose's keys answer: Ctrl+D, Ctrl+A
/// and Delete are then the Hierarchy's, and Ctrl+C and Ctrl+V are left to the rest of the
/// editor. With text selected on screen (a Console message), Ctrl+C and Ctrl+V are left to it
/// too, so the text is what gets copied.
pub(crate) fn animation_key(
    input: &mut egui::InputState,
    focus: bool,
    text_selected: bool,
) -> Option<KeyOp> {
    let modifiers = input.modifiers;
    if modifiers.alt {
        return None;
    }
    let shift = modifiers.shift;
    let command = Modifiers::COMMAND;
    let both = Modifiers::COMMAND | Modifiers::SHIFT;
    // The events egui-winit makes of Ctrl+C and Ctrl+V; the keys too, where a platform sends
    // them, once each. Taken only when a copy or a paste of the animation follows.
    if (shift || focus) && !text_selected {
        let copy = take(input, |e| matches!(e, Event::Copy))
            | input.consume_key(both, Key::C)
            | input.consume_key(command, Key::C);
        if copy {
            return Some(if shift { KeyOp::CopyPose } else { KeyOp::Copy });
        }
        let paste = take(input, |e| matches!(e, Event::Paste(_)))
            | input.consume_key(both, Key::V)
            | input.consume_key(command, Key::V);
        if paste {
            return Some(if shift {
                KeyOp::PastePose
            } else {
                KeyOp::Paste
            });
        }
    }
    if modifiers.is_none() && widgets::pressed_once(input, RECORD_KEY) {
        input.consume_key(Modifiers::NONE, RECORD_KEY);
        return Some(KeyOp::RecordKey);
    }
    if !focus {
        return None;
    }
    // Shift first: egui lets a pattern without it match a press with it.
    for (pattern, frames) in [(both, 10), (command, 1)] {
        if input.consume_key(pattern, Key::ArrowLeft) {
            return Some(KeyOp::Nudge(-frames));
        }
        if input.consume_key(pattern, Key::ArrowRight) {
            return Some(KeyOp::Nudge(frames));
        }
    }
    if modifiers.matches_exact(command) && widgets::pressed_once(input, Key::D) {
        input.consume_key(command, Key::D);
        return Some(KeyOp::Duplicate);
    }
    if modifiers.matches_exact(command) && widgets::pressed_once(input, Key::A) {
        input.consume_key(command, Key::A);
        return Some(KeyOp::SelectAll);
    }
    if modifiers.is_none() && input.consume_key(Modifiers::NONE, Key::Delete) {
        return Some(KeyOp::Delete);
    }
    None
}

/// The list of shortcuts, as the menu of its button shows it.
pub(crate) fn list(ui: &mut egui::Ui) {
    ui.set_min_width(270.);
    widgets::menu_label(ui, HELP);
    egui::Grid::new("animation_shortcuts")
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
    /// The keys of the timeline. A pending pose holds the cursor, so they ask for it to be
    /// settled; the keys of the selection act only while the timeline has the focus.
    pub(crate) fn animation_shortcuts(&mut self, ctx: &egui::Context) {
        if self.spatial.base_pose
            || ctx.memory(|memory| memory.focused().is_some() || memory.top_modal_layer().is_some())
        {
            return;
        }
        let Some(duration) = self.chosen_animation().map(|clip| clip.duration) else {
            return;
        };
        let focus = self.studio.animation.focus;
        let text_selected = ctx
            .with_plugin(|labels: &mut egui::text_selection::LabelSelectionState| {
                labels.has_selection()
            })
            .unwrap_or(false);
        if let Some(op) = ctx.input_mut(|input| animation_key(input, focus, text_selected)) {
            // In the middle of a drag of the timeline the selection stays as it is.
            if self.studio.animation.gesture.is_none() {
                self.run_key_op(op);
            }
            return;
        }
        let (play, step, jump) = ctx.input_mut(|input| super::timeline_keys(input, duration));
        if !play && step == 0. && jump.is_none() {
            return;
        }
        if !self.studio.animation.drafts.is_empty() {
            self.studio.animation.message =
                "Grave ou descarte as poses alteradas antes de mudar o cursor.".into();
            return;
        }
        if play {
            self.toggle_animation_playback(duration);
            return;
        }
        self.studio.animation.time =
            jump.unwrap_or_else(|| super::stepped_time(self.studio.animation.time, step, duration));
        self.studio.animation.preview = true;
        self.studio.playing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a frame with `events` and `modifiers` held asks, with the timeline's focus or not,
    /// and how many of the events it leaves for the rest of the editor.
    fn asked_leaving(
        events: Vec<Event>,
        modifiers: Modifiers,
        focus: bool,
        text_selected: bool,
    ) -> (Option<KeyOp>, usize) {
        let ctx = egui::Context::default();
        let mut result = (None, 0);
        let input = egui::RawInput {
            modifiers,
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            result = ctx.input_mut(|input| {
                let op = animation_key(input, focus, text_selected);
                (op, input.events.len())
            });
        });
        result
    }
    fn asked(events: Vec<Event>, modifiers: Modifiers, focus: bool) -> Option<KeyOp> {
        asked_leaving(events, modifiers, focus, false).0
    }
    fn key(key: Key, modifiers: Modifiers, focus: bool) -> Option<KeyOp> {
        asked(
            vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            modifiers,
            focus,
        )
    }
    const CTRL: Modifiers = Modifiers {
        alt: false,
        ctrl: true,
        shift: false,
        mac_cmd: false,
        command: true,
    };

    #[test]
    fn copy_and_paste_arrive_as_events_and_shift_takes_the_pose() {
        let paste = || Event::Paste("Quadros".into());
        assert_eq!(asked(vec![Event::Copy], CTRL, true), Some(KeyOp::Copy));
        assert_eq!(asked(vec![paste()], CTRL, true), Some(KeyOp::Paste));
        let both = CTRL | Modifiers::SHIFT;
        assert_eq!(asked(vec![Event::Copy], both, true), Some(KeyOp::CopyPose));
        assert_eq!(asked(vec![paste()], both, true), Some(KeyOp::PastePose));
        // Without the timeline's focus the keys are not copied; the pose still is.
        assert_eq!(asked(vec![Event::Copy], CTRL, false), None);
        assert_eq!(asked(vec![paste()], CTRL, false), None);
        assert_eq!(asked(vec![Event::Copy], both, false), Some(KeyOp::CopyPose));
        // A platform that sends the key itself gets the same answer, once.
        assert_eq!(key(Key::C, CTRL, true), Some(KeyOp::Copy));
        assert_eq!(key(Key::V, both, true), Some(KeyOp::PastePose));
    }

    #[test]
    fn a_copy_the_animation_does_not_take_is_left_for_the_selected_text() {
        let paste = || Event::Paste("Quadros".into());
        // Without the timeline's focus nothing is copied here, and the event stays.
        assert_eq!(
            asked_leaving(vec![Event::Copy], CTRL, false, false),
            (None, 1)
        );
        assert_eq!(asked_leaving(vec![paste()], CTRL, false, false), (None, 1));
        // With a Console message selected, Ctrl+C copies the text, focus or not, Shift or not.
        for (modifiers, focus) in [(CTRL, true), (CTRL | Modifiers::SHIFT, false)] {
            assert_eq!(
                asked_leaving(vec![Event::Copy], modifiers, focus, true),
                (None, 1)
            );
            assert_eq!(
                asked_leaving(vec![paste()], modifiers, focus, true),
                (None, 1)
            );
        }
        // What the animation does take is taken.
        assert_eq!(
            asked_leaving(vec![Event::Copy], CTRL, true, false),
            (Some(KeyOp::Copy), 0)
        );
    }

    #[test]
    fn ctrl_and_the_arrows_move_the_keys_one_and_ten_frames() {
        assert_eq!(key(Key::ArrowRight, CTRL, true), Some(KeyOp::Nudge(1)));
        assert_eq!(key(Key::ArrowLeft, CTRL, true), Some(KeyOp::Nudge(-1)));
        let both = CTRL | Modifiers::SHIFT;
        assert_eq!(key(Key::ArrowRight, both, true), Some(KeyOp::Nudge(10)));
        assert_eq!(key(Key::ArrowLeft, both, true), Some(KeyOp::Nudge(-10)));
        // The plain arrows stay with the cursor, and no focus moves nothing.
        assert_eq!(key(Key::ArrowRight, Modifiers::NONE, true), None);
        assert_eq!(key(Key::ArrowRight, Modifiers::SHIFT, true), None);
        assert_eq!(key(Key::ArrowRight, CTRL, false), None);
        assert_eq!(key(Key::ArrowRight, Modifiers::ALT | CTRL, true), None);
    }

    #[test]
    fn duplicate_select_all_and_delete_need_the_timeline() {
        assert_eq!(key(Key::D, CTRL, true), Some(KeyOp::Duplicate));
        assert_eq!(key(Key::A, CTRL, true), Some(KeyOp::SelectAll));
        assert_eq!(key(Key::Delete, Modifiers::NONE, true), Some(KeyOp::Delete));
        for (pressed, modifiers) in [
            (Key::D, CTRL),
            (Key::A, CTRL),
            (Key::Delete, Modifiers::NONE),
        ] {
            assert_eq!(key(pressed, modifiers, false), None, "{pressed:?}");
        }
        // Ctrl+Delete is Modelagem's Dissolver, and Shift+D its diagonal.
        assert_eq!(key(Key::Delete, CTRL, true), None);
        assert_eq!(key(Key::D, Modifiers::SHIFT, true), None);
    }

    #[test]
    fn q_records_a_key_with_or_without_the_focus() {
        assert_eq!(
            key(RECORD_KEY, Modifiers::NONE, false),
            Some(KeyOp::RecordKey)
        );
        assert_eq!(
            key(RECORD_KEY, Modifiers::NONE, true),
            Some(KeyOp::RecordKey)
        );
        assert_eq!(key(RECORD_KEY, CTRL, true), None);
        assert_eq!(key(RECORD_KEY, Modifiers::SHIFT, true), None);
        // The keys of the other tabs ask nothing here.
        for other in [Key::W, Key::E, Key::R, Key::C, Key::P, Key::Space] {
            assert_eq!(key(other, Modifiers::NONE, true), None, "{other:?}");
        }
    }

    #[test]
    fn the_list_tells_the_keys_the_tab_answers_to() {
        let keys = |what: &str| {
            SHORTCUTS
                .iter()
                .find(|(name, _)| *name == what)
                .map(|(_, keys)| *keys)
        };
        assert_eq!(keys("Quadro-chave no cursor"), Some(RECORD_KEY.name()));
        assert_eq!(keys("Duplicar"), Some("Ctrl+D"));
        assert_eq!(keys("Excluir"), Some("Delete"));
        // No line of the list reads as a label the native flows click.
        for (what, keys) in SHORTCUTS {
            for label in [
                " Quadro-chave",
                " Cursor",
                " Animação",
                " Modelo",
                " Pose-base",
            ] {
                assert!(!what.ends_with(label) && !keys.ends_with(label), "{what}");
            }
        }
    }

    #[test]
    fn the_guide_lists_the_same_shortcuts() {
        let guide = include_str!("../../../../../docs/guia-do-editor.md");
        let row = guide
            .lines()
            .find(|line| line.starts_with("| Animação |"))
            .expect("The table of shortcuts has a row for Animação");
        for (what, keys) in SHORTCUTS {
            assert!(row.contains(&format!("**{keys}** {what}")), "{what}: {row}");
        }
    }
}
