//! The timeline's toolbar: the animation, playback and the cursor at the left; Gravar ao
//! mover, Pose ▾, + Quadro-chave and ⋯ at the right. A short row folds Gravar ao mover and the
//! pose into ⋯ so that + Quadro-chave and the cursor always stay on screen. Espelhar ao vivo is
//! the first entry of the pose, and Pose ▾ is lit while it is on.
use super::{DRAFTS, keys_menu::KeyOp, mirror_live, record};
use crate::{
    icons::{self, Icon},
    theme, widgets,
};
use egui::{Color32, Rect, RichText, Sense, Ui, Vec2};

/// Below this many points one row cannot hold the animation, playback, the cursor and the key
/// actions: playback and the cursor take a second row.
pub(crate) const ONE_ROW: f32 = 700.;
/// From this many points Gravar ao mover and Pose ▾ fit on the row beside + Quadro-chave.
pub(crate) const INLINE_POSE: f32 = 880.;
/// The QA name of the Pose menu's button.
pub(crate) const POSE_MENU: &str = "Pose ▾";
pub(crate) const MORE: &str = "Mais ações da linha do tempo";
/// The word of Pose ▾ while Espelhar ao vivo is on.
const LIT_TEXT: Color32 = theme::ACCENT_TEXT;

/// What the row shows, by its width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Fit {
    pub two_rows: bool,
    pub inline_pose: bool,
}

pub(crate) fn fit(width: f32) -> Fit {
    Fit {
        two_rows: width < ONE_ROW,
        inline_pose: width >= INLINE_POSE,
    }
}

/// What the toolbar needs to know.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Model {
    pub playing: bool,
    pub drafts: bool,
    pub duration: f32,
    /// A piece of the model is selected, which + Quadro-chave records.
    pub piece: bool,
    /// Gravar ao mover is on.
    pub record: bool,
    /// Espelhar ao vivo is on.
    pub mirror: bool,
    pub copied_keys: bool,
    pub copied_events: bool,
    pub copied_pose: bool,
    pub long_turns: bool,
}

/// What a click on the toolbar asks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    Op(KeyOp),
    Start,
    TogglePlay,
    /// The cursor's field changed the time.
    Cursor,
    ToggleRecord,
    ToggleMirror,
}

/// Draws the toolbar on a row as wide as `ui` has; `selector` draws the animation's selector in
/// the width it is given. Answers the clicks.
pub(crate) fn toolbar(
    ui: &mut Ui,
    model: &Model,
    time: &mut f32,
    selector: impl FnOnce(&mut Ui, f32),
) -> Vec<Action> {
    let mut actions = Vec::new();
    let fit = fit(ui.available_width());
    let (rect, mut right) = widgets::toolbar_right(ui, crate::studio::ROW_HEIGHT + 6.);
    more_menu(&mut right, model, fit, &mut actions);
    record_key_button(&mut right, model, &mut actions);
    if fit.inline_pose {
        pose_menu(&mut right, model, &mut actions);
        let response = right
            .add_enabled_ui(!model.drafts, |ui| record_toggle(ui, model.record))
            .inner;
        if response
            .on_hover_text(
                "Gravar ao mover: girar ou mover uma peça grava o quadro no cursor, sem pose \
                 provisória.",
            )
            .on_disabled_hover_text(DRAFTS)
            .clicked()
        {
            actions.push(Action::ToggleRecord);
        }
    }
    let mut left = widgets::toolbar_left(ui, rect, &right);
    if !fit.two_rows {
        let width = (left.available_width() * 0.28).clamp(72., 180.);
        selector(&mut left, width);
        widgets::divider(&mut left);
        playback(&mut left, model, &mut actions);
        widgets::divider(&mut left);
        cursor(&mut left, model, time, &mut actions);
        return actions;
    }
    // Narrow timelines keep the clip and its actions on the first row, and move playback and
    // the cursor to a second one instead of letting them overlap.
    let width = (left.available_width() - 34.).clamp(72., 220.);
    selector(&mut left, width);
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), crate::studio::ROW_HEIGHT),
        Sense::hover(),
    );
    let mut second = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(row)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    playback(&mut second, model, &mut actions);
    widgets::divider(&mut second);
    cursor(&mut second, model, time, &mut actions);
    actions
}

/// Gravar ao mover: a switch with a red dot, filled while it is on.
fn record_toggle(ui: &mut Ui, on: bool) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(record::LABEL.into(), font, Color32::PLACEHOLDER);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(galley.size().x + 32., theme::CONTROL_HEIGHT),
        Sense::click(),
    );
    icons::register_qa(ui, record::LABEL, rect);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox,
            ui.is_enabled(),
            on,
            record::LABEL,
        )
    });
    let visuals = ui.style().interact_selectable(&response, false);
    let (fill, stroke) = if on {
        (
            theme::RECORD_FILL,
            egui::Stroke::new(1., theme::RECORD_BORDER),
        )
    } else {
        (visuals.weak_bg_fill, visuals.bg_stroke)
    };
    ui.painter()
        .rect(rect, 4., fill, stroke, egui::StrokeKind::Inside);
    let dot = if on { theme::RECORD } else { theme::TEXT_MUTED };
    ui.painter()
        .circle_filled(egui::pos2(rect.left() + 12., rect.center().y), 4., dot);
    let ink = if !ui.is_enabled() {
        theme::TEXT_MUTED
    } else if on {
        Color32::WHITE
    } else {
        visuals.fg_stroke.color
    };
    ui.painter().galley(
        egui::pos2(rect.left() + 22., rect.center().y - galley.size().y / 2.),
        galley,
        ink,
    );
    response
}

/// A button with a word and a chevron, for a menu; `lit` while something it holds is on.
fn chevron_button(ui: &mut Ui, text: &str, qa: &str, lit: bool) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), font, Color32::PLACEHOLDER);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(galley.size().x + 30., theme::CONTROL_HEIGHT),
        Sense::click(),
    );
    icons::register_qa(ui, qa, rect);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), qa));
    let visuals = ui.style().interact(&response);
    let (fill, ink, chevron) = if lit {
        (theme::ACCENT_SOFT, LIT_TEXT, theme::ACCENT_BRIGHT)
    } else {
        (
            visuals.weak_bg_fill,
            visuals.fg_stroke.color,
            visuals.fg_stroke.color,
        )
    };
    ui.painter()
        .rect(rect, 4., fill, visuals.bg_stroke, egui::StrokeKind::Inside);
    ui.painter().galley(
        egui::pos2(rect.left() + 9., rect.center().y - galley.size().y / 2.),
        galley,
        ink,
    );
    icons::paint(
        ui,
        Rect::from_center_size(
            egui::pos2(rect.right() - 12., rect.center().y),
            Vec2::splat(10.),
        ),
        Icon::ChevronDown,
        chevron,
    );
    response
}

/// A switch of the menus, with its QA name.
fn menu_switch(ui: &mut Ui, label: &str, on: bool, enabled: bool) -> egui::Response {
    let mut on = on;
    let response = ui.add_enabled(enabled, egui::Checkbox::new(&mut on, label));
    icons::register_qa(ui, label, response.rect);
    response
}

/// Espelhar ao vivo, first in Pose ▾ and under Gravar ao mover in ⋯.
fn mirror_switch(ui: &mut Ui, model: &Model, actions: &mut Vec<Action>) {
    if menu_switch(ui, mirror_live::LABEL, model.mirror, true)
        .on_hover_text(mirror_live::HINT)
        .clicked()
    {
        actions.push(Action::ToggleMirror);
    }
}

/// A menu entry; off with `why` on hover.
fn entry(ui: &mut Ui, label: &str, shortcut: &str, enabled: bool, why: &str) -> bool {
    let response = ui
        .add_enabled(enabled, egui::Button::new(label).shortcut_text(shortcut))
        .on_disabled_hover_text(why);
    icons::register_qa(ui, label, response.rect);
    let clicked = response.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// The pose's entries, in Pose ▾ and in ⋯ when the row folds them.
fn pose_entries(ui: &mut Ui, model: &Model, actions: &mut Vec<Action>) {
    let free = !model.drafts;
    if entry(ui, "Copiar pose", "Ctrl+Shift+C", free, DRAFTS) {
        actions.push(Action::Op(KeyOp::CopyPose));
    }
    if entry(
        ui,
        "Colar pose",
        "Ctrl+Shift+V",
        free && model.copied_pose,
        if model.drafts {
            DRAFTS
        } else {
            "Copie uma pose primeiro."
        },
    ) {
        actions.push(Action::Op(KeyOp::PastePose));
    }
    ui.separator();
    if entry(ui, "Espelhar pose", "", free, DRAFTS) {
        actions.push(Action::Op(KeyOp::MirrorPose));
    }
    if entry(ui, "Espelhar animação", "", free, DRAFTS) {
        actions.push(Action::Op(KeyOp::MirrorClip));
    }
}

fn pose_menu(ui: &mut Ui, model: &Model, actions: &mut Vec<Action>) {
    let response = chevron_button(ui, "Pose", POSE_MENU, model.mirror).on_hover_text(
        "Copiar e colar a pose no cursor, e espelhar a pose ou a animação inteira de um lado \
         para o outro.",
    );
    egui::Popup::menu(&response).show(|ui| {
        ui.set_min_width(220.);
        mirror_switch(ui, model, actions);
        ui.separator();
        pose_entries(ui, model, actions);
    });
}

fn record_key_button(ui: &mut Ui, model: &Model, actions: &mut Vec<Action>) {
    let button = egui::Button::new(RichText::new("+ Quadro-chave").color(Color32::WHITE))
        .fill(theme::ACCENT);
    if ui
        .add_enabled(model.piece, button)
        .on_hover_text(
            "Grava posição, rotação e escala da peça selecionada no cursor, incluindo a pose \
             provisória (Q).",
        )
        .on_disabled_hover_text("Selecione uma peça do modelo na hierarquia ou na linha do tempo.")
        .clicked()
    {
        actions.push(Action::Op(KeyOp::RecordKey));
    }
}

fn more_menu(ui: &mut Ui, model: &Model, fit: Fit, actions: &mut Vec<Action>) {
    icons::menu_button(
        ui,
        Icon::More,
        MORE,
        "Colar quadros e eventos, selecionar tudo, inverter, velocidade e mais.",
        false,
        |ui| {
            let free = !model.drafts;
            if !fit.inline_pose {
                // Folded from the row, first: the menu opens near the bottom of the window and
                // scrolls, so what the row lost stays in sight.
                widgets::menu_label(ui, "Pose");
                if menu_switch(ui, record::LABEL, model.record, free)
                    .on_disabled_hover_text(DRAFTS)
                    .clicked()
                {
                    actions.push(Action::ToggleRecord);
                }
                mirror_switch(ui, model, actions);
                pose_entries(ui, model, actions);
                ui.separator();
            }
            if entry(
                ui,
                "Colar quadro",
                "Ctrl+V",
                free && model.copied_keys,
                if model.drafts {
                    DRAFTS
                } else {
                    "Copie um quadro primeiro."
                },
            ) {
                actions.push(Action::Op(KeyOp::Paste));
            }
            ui.separator();
            if entry(ui, "+ Evento no cursor", "", free, DRAFTS) {
                actions.push(Action::Op(KeyOp::AddEvent));
            }
            if entry(
                ui,
                "Colar evento",
                "",
                free && model.copied_events,
                if model.drafts {
                    DRAFTS
                } else {
                    "Copie um evento primeiro."
                },
            ) {
                actions.push(Action::Op(KeyOp::Paste));
            }
            ui.separator();
            if entry(ui, "Selecionar tudo", "Ctrl+A", free, DRAFTS) {
                actions.push(Action::Op(KeyOp::SelectAll));
            }
            if entry(ui, "Inverter animação", "", free, DRAFTS) {
                actions.push(Action::Op(KeyOp::ReverseClip));
            }
            if entry(ui, "Velocidade…", "", free, DRAFTS) {
                actions.push(Action::Op(KeyOp::OpenSpeed));
            }
            if model.long_turns && entry(ui, "Dividir voltas longas", "", free, DRAFTS) {
                actions.push(Action::Op(KeyOp::SplitLongTurns));
            }
        },
    );
}

fn playback(ui: &mut Ui, model: &Model, actions: &mut Vec<Action>) {
    let free = !model.drafts;
    let blocked = "Grave ou descarte a pose provisória antes de reproduzir ou mover o cursor.";
    let start = ui
        .add_enabled_ui(free, |ui| icons::small(ui, Icon::SkipStart, "Início", 26.))
        .inner;
    if start.on_disabled_hover_text(blocked).clicked() {
        actions.push(Action::Start);
    }
    let (icon, label, name) = if model.playing {
        (Icon::Pause, "Pausar", "Ⅱ Pausar")
    } else {
        (Icon::Play, "Reproduzir", "▶ Reproduzir")
    };
    let compact = ui.available_width() < 300.;
    let response = ui
        .add_enabled_ui(free, |ui| {
            widgets::icon_text_button(ui, icon, label, false, compact)
        })
        .inner;
    icons::register_qa(ui, name, response.rect);
    if response
        .on_hover_text(
            "Espaço reproduz ou pausa. ← e → andam um quadro, com Shift dez, e Home e End vão ao \
             início e ao fim.",
        )
        .on_disabled_hover_text(blocked)
        .clicked()
    {
        actions.push(Action::TogglePlay);
    }
}

fn cursor(ui: &mut Ui, model: &Model, time: &mut f32, actions: &mut Vec<Action>) {
    ui.label(RichText::new("Cursor").size(12.5).color(theme::TEXT_MUTED));
    if ui
        .add_enabled(
            !model.drafts,
            egui::DragValue::new(time)
                .range(0.0..=model.duration)
                .speed(1.0 / 60.0)
                .max_decimals(2)
                .suffix(" s"),
        )
        .on_hover_text("Instante da linha do tempo.")
        .on_disabled_hover_text(
            "O cursor fica preso ao tempo da pose provisória até gravar ou descartar.",
        )
        .changed()
    {
        actions.push(Action::Cursor);
    }
    if ui.available_width() > 64. {
        ui.label(
            RichText::new(format!("de {:.2} s", model.duration))
                .size(12.)
                .color(theme::TEXT_MUTED),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Shape, vec2};

    fn texts(shape: &Shape, found: &mut Vec<(String, Rect, Color32)>) {
        match shape {
            Shape::Text(text) => found.push((
                text.galley.text().to_owned(),
                Rect::from_min_size(text.pos, text.galley.size()),
                // The colour really painted: the one given to the painter is only for a text
                // laid out without its own.
                match text.galley.job.sections[0].format.color {
                    Color32::PLACEHOLDER => text.fallback_color,
                    color => color,
                },
            )),
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, found)),
            _ => {}
        }
    }

    /// The texts the toolbar paints in a timeline `width` points wide, at `scale`.
    fn drawn(width: f32, scale: f32) -> Vec<(String, Rect)> {
        let model = Model {
            duration: 1.,
            piece: true,
            ..Default::default()
        };
        drawn_with(width, scale, &model)
            .into_iter()
            .map(|(text, rect, _)| (text, rect))
            .collect()
    }

    /// The texts, with their colours, the toolbar paints for `model`.
    fn drawn_with(width: f32, scale: f32, model: &Model) -> Vec<(String, Rect, Color32)> {
        let ctx = context(scale);
        for _ in 0..2 {
            frame(&ctx, width, scale, model, Vec::new());
        }
        frame(&ctx, width, scale, model, Vec::new()).0
    }

    fn context(scale: f32) -> egui::Context {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        ctx.set_zoom_factor(scale);
        ctx
    }

    /// One frame of the toolbar: the texts it paints and what the clicks in `events` ask.
    fn frame(
        ctx: &egui::Context,
        width: f32,
        scale: f32,
        model: &Model,
        events: Vec<egui::Event>,
    ) -> (Vec<(String, Rect, Color32)>, Vec<Action>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600., 600.) * scale)),
            events,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let rect = Rect::from_min_size(Pos2::new(10., 10.), vec2(width, 90.));
                    let mut row = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    let mut time = 0.5;
                    actions.extend(toolbar(&mut row, model, &mut time, |ui, width| {
                        // The animation's selector as the editor draws it.
                        egui::ComboBox::from_id_salt("clip")
                            .width(widgets::combo_inner_width(ui, width))
                            .selected_text(RichText::new("Andar").font(theme::medium(13.)))
                            .truncate()
                            .show_ui(ui, |_| {});
                        icons::small(ui, Icon::Plus, "+ Nova animação", 26.);
                    }));
                });
        });
        let mut found = Vec::new();
        for shape in &output.shapes {
            texts(&shape.shape, &mut found);
        }
        (found, actions)
    }

    /// A click at `pos`, then frames for a menu to open or close: the texts left on screen and
    /// what the click asked.
    fn click(
        ctx: &egui::Context,
        width: f32,
        model: &Model,
        pos: Pos2,
    ) -> (Vec<(String, Rect, Color32)>, Vec<Action>) {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut actions = Vec::new();
        let mut shown = Vec::new();
        for events in [
            vec![egui::Event::PointerMoved(pos)],
            vec![button(true)],
            vec![button(false)],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ] {
            let (texts, asked) = frame(ctx, width, 1., model, events);
            shown = texts;
            actions.extend(asked);
        }
        (shown, actions)
    }

    #[test]
    fn the_row_folds_the_pose_into_the_menu_before_anything_is_lost() {
        assert_eq!(
            fit(ONE_ROW - 1.),
            Fit {
                two_rows: true,
                inline_pose: false
            }
        );
        assert_eq!(
            fit(ONE_ROW),
            Fit {
                two_rows: false,
                inline_pose: false
            }
        );
        assert!(fit(INLINE_POSE).inline_pose && !fit(INLINE_POSE).two_rows);
    }

    #[test]
    fn quadro_chave_and_the_cursor_stay_whole_at_every_width() {
        // 920 px at 160% leaves the timeline about 420 points; the widest windows, 1400.
        for (width, scale) in (300..=1400).step_by(20).map(|w| (w as f32, 1.)).chain([
            (420., 1.6),
            (575., 1.6),
            (440., 1.25),
        ]) {
            let texts = drawn(width, scale);
            for wanted in ["+ Quadro-chave", "Cursor"] {
                let (_, rect) = texts
                    .iter()
                    .find(|(text, _)| text == wanted)
                    .unwrap_or_else(|| panic!("{wanted} missing at {width} × {scale}"));
                assert!(
                    rect.left() >= 9. && rect.right() <= 10. + width + 1.,
                    "{wanted} outside the row at {width}: {rect:?}"
                );
                // Nothing else is painted over it.
                for (other, around) in &texts {
                    if other != wanted && !other.is_empty() {
                        assert!(
                            !rect.shrink(1.).intersects(around.shrink(1.)),
                            "{wanted} under {other} at {width} × {scale}"
                        );
                    }
                }
            }
            let inline = texts.iter().any(|(text, _)| text == record::LABEL);
            assert_eq!(inline, width >= INLINE_POSE, "Gravar ao mover at {width}");
        }
    }

    /// What a short row folds is in ⋯, first and in this order, and its clicks answer. Wide side
    /// panels leave the timeline this narrow even in Full HD, with the interface at 125%.
    #[test]
    fn the_folded_pose_comes_first_in_the_menu_and_answers_clicks() {
        let model = Model {
            duration: 1.,
            piece: true,
            copied_pose: true,
            ..Default::default()
        };
        for width in [ONE_ROW - 10., INLINE_POSE - 10.] {
            // ⋯ is the last control of the first row.
            let more = Pos2::new(
                10. + width - 12.,
                10. + (crate::studio::ROW_HEIGHT + 6.) / 2.,
            );
            let folded = [
                (record::LABEL, Action::ToggleRecord),
                (mirror_live::LABEL, Action::ToggleMirror),
                ("Copiar pose", Action::Op(KeyOp::CopyPose)),
                ("Colar pose", Action::Op(KeyOp::PastePose)),
            ];
            for (label, wanted) in &folded {
                let ctx = context(1.);
                let (closed, _) = frame(&ctx, width, 1., &model, Vec::new());
                assert!(!closed.iter().any(|(text, _, _)| text == label));
                let (open, asked) = click(&ctx, width, &model, more);
                assert_eq!(asked, [], "opening ⋯ only opens it");
                let place = |label: &str| {
                    open.iter()
                        .find(|(text, _, _)| text == label)
                        .unwrap_or_else(|| panic!("{label} missing from ⋯ at {width}"))
                        .1
                };
                let order: Vec<f32> = folded
                    .iter()
                    .map(|(label, _)| *label)
                    .chain(["Colar quadro"])
                    .map(|label| place(label).top())
                    .collect();
                assert!(order.is_sorted_by(|a, b| a < b), "{order:?} at {width}");
                let (_, asked) = click(&ctx, width, &model, place(label).center());
                assert_eq!(asked, std::slice::from_ref(wanted), "{label} at {width}");
            }
        }
    }

    /// Pose ▾ is lit while Espelhar ao vivo is on, so that it shows with the menu closed, and
    /// the row keeps its place: nothing new on it.
    #[test]
    fn pose_lights_up_while_espelhar_ao_vivo_is_on() {
        let off = Model {
            duration: 1.,
            piece: true,
            ..Default::default()
        };
        let on = Model {
            mirror: true,
            ..off
        };
        let pose = |model: &Model| {
            drawn_with(1000., 1., model)
                .into_iter()
                .find(|(text, _, _)| text == "Pose")
                .expect("Pose ▾ on the row")
        };
        let (_, rect_off, ink_off) = pose(&off);
        let (_, rect_on, ink_on) = pose(&on);
        assert_eq!(ink_on, LIT_TEXT);
        assert_eq!(ink_off, theme::TEXT);
        assert_eq!(rect_on, rect_off, "the row does not move");
        assert!(
            !drawn_with(1000., 1., &on)
                .iter()
                .any(|(text, _, _)| text == mirror_live::LABEL),
            "the switch lives in the menu, not on the row"
        );
    }
}
