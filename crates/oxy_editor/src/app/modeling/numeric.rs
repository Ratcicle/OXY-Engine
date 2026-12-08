//! Numeric drafts retain invalid intermediate text, but never silently accept the
//! last valid number when a user finishes an invalid field. Geometry rollback is caller-owned.
use std::{cell::Cell, ops::RangeInclusive};

#[derive(Clone, Default)]
struct Draft {
    valid: bool,
    editing: bool,
}

fn parse(text: &str, range: Option<(f64, f64)>, integer: bool) -> Option<f64> {
    let normalized: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '−' => '-',
            ',' => '.',
            _ => c,
        })
        .collect();
    let number = normalized.parse::<f64>().ok()?;
    if !number.is_finite()
        || !(number as f32).is_finite()
        || integer && number.fract() != 0.
        || range.is_some_and(|(min, max)| number < min || number > max)
    {
        None
    } else {
        Some(number)
    }
}

fn finish(response: &egui::Response, parsed: Option<bool>, invalid: &mut bool) {
    let key = response.id.with("oxy_numeric_draft");
    let mut draft = response
        .ctx
        .data_mut(|data| data.get_temp::<Draft>(key))
        .unwrap_or(Draft {
            valid: true,
            editing: false,
        });
    if response.gained_focus() {
        draft.valid = true;
    }
    if let Some(valid) = parsed {
        draft.valid = valid;
    }
    let escape = response.ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let enter = response.ctx.input(|i| i.key_pressed(egui::Key::Enter));
    let finished = response.lost_focus() || enter && (response.has_focus() || draft.editing);
    if !escape && finished && !draft.valid {
        *invalid = true;
    }
    draft.editing = response.has_focus();
    response.ctx.data_mut(|data| {
        if finished || escape || !draft.editing {
            data.remove::<Draft>(key);
        } else {
            data.insert_temp(key, draft);
        }
    });
}

/// A number as the person reads it, with the Brazilian decimal comma: the parser takes it back.
fn brazilian(number: f64, decimals: RangeInclusive<usize>) -> String {
    let text = egui::emath::format_with_decimals_in_range(number, decimals).replace('.', ",");
    // A tiny negative number rounded to zero is just zero. egui may write the sign as "−".
    match text.strip_prefix(['-', '−']) {
        Some(zero) if !zero.contains(|c: char| ('1'..='9').contains(&c)) => zero.to_owned(),
        _ => text,
    }
}

/// Mouse dragging respects `limits`; typed values are validated before egui can clamp them.
/// `invalid` becomes true only when a bad draft is completed, never for a transient "-".
pub(super) fn float(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    speed: f64,
    limits: Option<RangeInclusive<f32>>,
    invalid: &mut bool,
) -> egui::Response {
    float_with(ui, label, value, speed, limits, invalid, Shown::Free)
}

/// A length in metres: two decimals and the unit in the field, "0,40 m", as the ring and the
/// status line write it.
pub(super) fn metres(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    speed: f64,
    limits: RangeInclusive<f32>,
    invalid: &mut bool,
) -> egui::Response {
    float_with(
        ui,
        label,
        value,
        speed,
        Some(limits),
        invalid,
        Shown::Metres,
    )
}

/// The space between the three fields of [`axis_fields`], and at each side of their values.
const AXIS_GAP: f32 = 4.;
const AXIS_PADDING: f32 = 3.;
/// The size of their values, a little under the buttons' so two decimals fit a narrow card.
const AXIS_FONT: f32 = 12.;

/// The least room three [`axis_fields`] need for each to show a value such as "X -0,04" whole.
pub(super) fn axis_fields_width(ui: &egui::Ui) -> f32 {
    let sample = ui
        .painter()
        .layout_no_wrap(
            "X -0,04".to_owned(),
            egui::FontId::proportional(AXIS_FONT),
            egui::Color32::WHITE,
        )
        .size()
        .x;
    3. * (sample + 2. * AXIS_PADDING) + 2. * AXIS_GAP
}

/// X/Y/Z fields sharing the room `ui` has left, each exactly its share wide: a field that grew
/// to fit its value would widen the card past the side panel. A value shows at most `decimals`
/// decimals, fewer where they do not fit, and the whole value on hover; while it is typed in,
/// the field holds the decimals it always had.
pub(super) fn axis_fields(
    ui: &mut egui::Ui,
    values: &mut [f32; 3],
    speed: f64,
    decimals: usize,
    invalid: &mut bool,
) -> [egui::Response; 3] {
    ui.spacing_mut().item_spacing.x = AXIS_GAP;
    // Rounded down: three widths rounded up to the pixel grid add up to more than the row.
    let width = ((ui.available_width() - 2. * AXIS_GAP) / 3.)
        .floor()
        .max(12.);
    let font = egui::FontId::proportional(AXIS_FONT);
    let aim = f64::from(ui.input(|i| i.aim_radius()));
    let auto = (aim / speed.abs()).log10().ceil().clamp(0., 15.) as usize;
    let mut field = |axis: usize, value: &mut f32| {
        let label = ["X", "Y", "Z"][axis];
        let (_, rect) = ui.allocate_space(egui::vec2(width, crate::theme::CONTROL_HEIGHT));
        let mut cell = ui.new_child(
            egui::UiBuilder::new().max_rect(rect).layout(
                egui::Layout::left_to_right(egui::Align::Center)
                    .with_main_justify(true)
                    .with_cross_justify(true),
            ),
        );
        // Only a value too long even with no decimals is cut at the field's edge.
        cell.shrink_clip_rect(rect);
        cell.spacing_mut().button_padding.x = AXIS_PADDING;
        cell.spacing_mut().interact_size.x = width;
        let style = cell.style().drag_value_text_style.clone();
        cell.style_mut().text_styles.insert(style, font.clone());
        let editing_key = ui.id().with(("oxy_axis_field_editing", axis));
        let editing = ui
            .data(|data| data.get_temp::<bool>(editing_key))
            .unwrap_or(false);
        let text = |value: f32, d: usize| {
            format!("{label} {}", brazilian(f64::from(value), auto.min(d)..=d))
        };
        let before = *value;
        let fits = |d: usize| {
            cell.painter()
                .layout_no_wrap(text(before, d), font.clone(), egui::Color32::WHITE)
                .size()
                .x
                + 2. * AXIS_PADDING
                <= width
        };
        let shown = (!editing).then(|| (0..=decimals).rev().find(|d| fits(*d)).unwrap_or(0));
        let format = shown.map_or(Shown::Free, Shown::Decimals);
        let mut response = float_with(&mut cell, label, value, speed, None, invalid, format);
        // Asked outside `data_mut`: both lock the context.
        let focused = response.has_focus();
        ui.data_mut(|data| data.insert_temp(editing_key, focused));
        let full = text(*value, auto + 2);
        if shown.is_some_and(|d| text(*value, d) != full) {
            response = response.on_hover_text(full);
        }
        response
    };
    let [x, y, z] = values;
    [field(0, x), field(1, y), field(2, z)]
}

/// How a number field writes its value.
#[derive(Clone, Copy)]
enum Shown {
    /// As many decimals as the drag speed asks for.
    Free,
    /// Metres: two decimals and the unit.
    Metres,
    /// At most this many decimals.
    Decimals(usize),
}

fn float_with(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    speed: f64,
    limits: Option<RangeInclusive<f32>>,
    invalid: &mut bool,
    shown: Shown,
) -> egui::Response {
    let before = *value;
    let parsed = Cell::new(None);
    let bounds = limits
        .as_ref()
        .map(|r| (f64::from(*r.start()), f64::from(*r.end())));
    let mut response = ui
        .push_id(label, |ui| {
            let mut widget = egui::DragValue::new(value)
                .speed(speed)
                .custom_formatter(brazilian)
                .custom_parser(|text| {
                    let result = parse(text, bounds, false);
                    parsed.set(Some(result.is_some()));
                    result
                });
            if !label.is_empty() {
                widget = widget.prefix(format!("{label} "));
            }
            match shown {
                Shown::Free => {}
                Shown::Metres => widget = widget.suffix(" m").fixed_decimals(2),
                Shown::Decimals(decimals) => widget = widget.max_decimals(decimals),
            }
            if let Some(range) = limits {
                widget = widget.range(range);
            }
            ui.add(widget)
        })
        .inner;
    // DragValue embeds TextEdit, whose text can change without yielding a valid number.
    // Consumers begin geometry gestures only when the numeric value actually changes.
    response
        .flags
        .set(egui::response::Flags::CHANGED, *value != before);
    finish(&response, parsed.get(), invalid);
    response
}

/// An empty field for a number not known yet, with `hint` in it. A number typed and finished
/// (Enter or leaving the field) is answered; one outside `limits`, or no number, sets
/// `invalid`. Esc leaves it empty.
pub(super) fn blank(
    ui: &mut egui::Ui,
    salt: &str,
    hint: &str,
    limits: RangeInclusive<f32>,
    invalid: &mut bool,
) -> egui::InnerResponse<Option<f32>> {
    let id = ui.id().with(("oxy_blank_number", salt));
    let mut text = ui
        .data_mut(|data| data.get_temp::<String>(id))
        .unwrap_or_default();
    let response = ui.add(
        egui::TextEdit::singleline(&mut text)
            .id(id.with("field"))
            .hint_text(hint)
            .desired_width(ui.spacing().interact_size.x),
    );
    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let mut typed = None;
    if response.lost_focus() || escape {
        if !escape && !text.trim().is_empty() {
            let bounds = (f64::from(*limits.start()), f64::from(*limits.end()));
            match parse(&text, Some(bounds), false) {
                Some(number) => typed = Some(number as f32),
                None => *invalid = true,
            }
        }
        text.clear();
    }
    ui.data_mut(|data| {
        if text.is_empty() {
            data.remove::<String>(id);
        } else {
            data.insert_temp(id, text);
        }
    });
    egui::InnerResponse::new(typed, response)
}

pub(super) fn integer(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut u32,
    limits: RangeInclusive<u32>,
    invalid: &mut bool,
) -> egui::Response {
    let before = *value;
    let parsed = Cell::new(None);
    let bounds = Some((f64::from(*limits.start()), f64::from(*limits.end())));
    let mut response = ui
        .push_id(label, |ui| {
            let mut widget = egui::DragValue::new(value)
                .range(limits)
                .custom_parser(|text| {
                    let result = parse(text, bounds, true);
                    parsed.set(Some(result.is_some()));
                    result
                });
            if !label.is_empty() {
                widget = widget.prefix(format!("{label} "));
            }
            ui.add(widget)
        })
        .inner;
    response
        .flags
        .set(egui::response::Flags::CHANGED, *value != before);
    finish(&response, parsed.get(), invalid);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Field {
        ctx: egui::Context,
        value: f32,
        invalid: bool,
        rect: egui::Rect,
        time: f64,
    }
    impl Field {
        fn new() -> Self {
            let mut field = Self {
                ctx: egui::Context::default(),
                value: 70.,
                invalid: false,
                rect: egui::Rect::NOTHING,
                time: 0.,
            };
            field.frame(vec![]);
            field.frame(vec![]);
            field
        }
        fn frame(&mut self, events: Vec<egui::Event>) {
            self.time += 1. / 60.;
            self.invalid = false;
            let ctx = self.ctx.clone();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500., 300.),
                    )),
                    time: Some(self.time),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        self.rect = float(
                            ui,
                            "Tamanho",
                            &mut self.value,
                            0.5,
                            Some(0.01..=100.),
                            &mut self.invalid,
                        )
                        .rect;
                        let _ = ui
                            .button("Outro campo")
                            .on_hover_text("Alvo de perda de foco.");
                    });
                },
            );
        }
        fn click(&mut self, p: egui::Pos2) -> bool {
            self.frame(vec![
                egui::Event::PointerMoved(p),
                egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            let pressed_invalid = self.invalid;
            self.frame(vec![egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            pressed_invalid || self.invalid
        }
        fn edit(&mut self, text: &str) {
            self.click(self.rect.center());
            self.frame(vec![]);
            self.frame(vec![egui::Event::Text(text.into())]);
        }
        fn enter(&mut self) {
            self.frame(vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
    }

    #[test]
    fn parser_checks_original_text_before_clamp_and_supports_brazilian_decimal_comma() {
        for text in ["0", "101", "NaN", "inf", "-", "", "1e100"] {
            assert_eq!(parse(text, Some((0.01, 100.)), false), None, "{text}");
        }
        assert_eq!(parse("70", Some((0.01, 100.)), false), Some(70.));
        assert_eq!(parse("−0,25", None, false), Some(-0.25));
        assert_eq!(parse("1.5", Some((1., 16.)), true), None);
        assert_eq!(parse("16", Some((1., 16.)), true), Some(16.));
    }
    #[test]
    fn invalid_intermediate_text_only_reports_when_enter_finishes_the_field() {
        let mut field = Field::new();
        field.edit("-");
        assert!(!field.invalid);
        assert_eq!(field.value, 70.);
        field.enter();
        assert!(field.invalid);
        assert_eq!(field.value, 70.);
    }
    #[test]
    fn lost_focus_rejects_out_of_range_instead_of_clamping_or_using_previous_number() {
        let mut field = Field::new();
        field.edit("101");
        assert!(!field.invalid);
        assert_eq!(field.value, 70.);
        let p = egui::pos2(400., 250.);
        let clicked_invalid = field.click(p);
        // Focus changes can be observed one UI pass later; retain either observation.
        let first = field.invalid;
        field.frame(vec![]);
        assert!(clicked_invalid || first || field.invalid);
        assert_eq!(field.value, 70.);
    }
    #[test]
    fn corrected_draft_can_finish_without_stale_invalid_state() {
        let mut field = Field::new();
        field.edit("-");
        assert!(!field.invalid);
        field.frame(vec![
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    command: true,
                    ..egui::Modifiers::NONE
                },
            },
            egui::Event::Text("35,5".into()),
        ]);
        assert!(!field.invalid);
        assert_eq!(field.value, 35.5);
        field.enter();
        assert!(!field.invalid);
        assert_eq!(field.value, 35.5);
    }
    #[test]
    fn a_tiny_negative_number_shows_as_zero() {
        assert_eq!(super::brazilian(-0.000_01, 4..=4), "0,0000");
        assert_eq!(super::brazilian(-0.2, 0..=0), "0");
        assert_eq!(super::brazilian(0., 2..=2), "0,00");
        let text = super::brazilian(-0.05, 2..=2);
        assert!(text.ends_with("0,05") && text.len() > 4, "{text}");
    }
}
