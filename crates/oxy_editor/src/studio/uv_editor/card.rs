//! The UV card of the Properties: where the selection is on the image and how large, in pixels,
//! and what typing a number there asks of it.
use super::select::UvMode;
use crate::{icons, theme, widgets};
use egui::{RichText, Ui, Vec2};

pub(crate) const TITLE: &str = "UV";
/// What the header says at the right with nothing selected.
pub(crate) const NOTHING: &str = "nada selecionado";

/// Width of the names of the rows and of the unit after the fields, the least a field takes
/// whatever its number, and the space between two fields.
const COLUMN: f32 = 64.;
const UNIT: f32 = 16.;
const FIELD: f32 = 44.;
const GAP: f32 = 4.;
/// What the header of the card takes besides what it says of the selection: its margins, the
/// chevron and the title.
const HEADER_ROOM: f32 = 80.;
/// The length, in pixels, under which a selection has none to scale.
const NO_LENGTH: f32 = 1e-4;

/// A number of the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    X,
    Y,
    Width,
    Height,
    Angle,
}
impl Field {
    /// The QA name of the field.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::X => "UV: posição X",
            Self::Y => "UV: posição Y",
            Self::Width => "UV: largura",
            Self::Height => "UV: altura",
            Self::Angle => "UV: girar",
        }
    }
    /// What the field shows before its number.
    fn prefix(self) -> &'static str {
        match self {
            Self::X => "X ",
            Self::Y => "Y ",
            Self::Width => "L ",
            Self::Height => "A ",
            Self::Angle => "",
        }
    }
    fn tip(self) -> &'static str {
        match self {
            Self::X | Self::Y => {
                "Onde começa a seleção na imagem, a partir do canto de cima à esquerda."
            }
            Self::Width | Self::Height => {
                "Largura e altura da seleção. O canto de cima à esquerda fica no lugar."
            }
            Self::Angle => "Gira a seleção em torno do meio dela, no sentido horário.",
        }
    }
}

/// What a number typed in the card asks of the selection, in pixels of the image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CardEdit {
    /// Move by this much.
    Move(Vec2),
    /// Stretch by these factors away from this point.
    Scale { factors: Vec2, pivot: Vec2 },
    /// Turn by this many degrees, clockwise, around the middle of the selection.
    Rotate(f32),
}

/// What `value` typed in `field` asks of a selection whose bounds start at `corner` and are
/// `size` wide and tall, in pixels. A position moves it; a size scales it away from the
/// top-left corner of its bounds; an angle turns it. Nothing when the value is the one already
/// there or is not a number, and for the size of a selection without length that way.
pub(crate) fn edit_for(field: Field, value: f32, corner: Vec2, size: Vec2) -> Option<CardEdit> {
    if !value.is_finite() {
        return None;
    }
    let scale = |old: f32, factors: fn(f32) -> Vec2| {
        (old > NO_LENGTH && value != old).then(|| CardEdit::Scale {
            factors: factors(value / old),
            pivot: corner,
        })
    };
    match field {
        Field::X => (value != corner.x).then(|| CardEdit::Move(Vec2::new(value - corner.x, 0.))),
        Field::Y => (value != corner.y).then(|| CardEdit::Move(Vec2::new(0., value - corner.y))),
        Field::Width => scale(size.x, |factor| Vec2::new(factor, 1.)),
        Field::Height => scale(size.y, |factor| Vec2::new(1., factor)),
        Field::Angle => (value != 0.).then_some(CardEdit::Rotate(value)),
    }
}

/// What the header of the card says of the selection: "2 ilhas · 5 faces" or "3 pontos".
pub(crate) fn summary(mode: UvMode, islands: usize, faces: usize, points: usize) -> String {
    let counted = |count: usize, one: &str, many: &str| {
        format!("{count} {}", if count == 1 { one } else { many })
    };
    match mode {
        UvMode::Point if points == 0 => NOTHING.to_owned(),
        UvMode::Point => counted(points, "ponto", "pontos"),
        _ if faces == 0 => NOTHING.to_owned(),
        _ => format!(
            "{} · {}",
            counted(islands, "ilha", "ilhas"),
            counted(faces, "face", "faces")
        ),
    }
}

/// What the card shows this frame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CardView {
    /// The selection, as [`summary`] says it.
    pub(crate) summary: String,
    /// The corner and the size of the bounds of the selection, in pixels; none with nothing
    /// selected.
    pub(crate) bounds: Option<(Vec2, Vec2)>,
    /// Why the numbers cannot be edited now; empty when they can.
    pub(crate) locked: &'static str,
}

/// A number being typed or dragged: it reaches the selection when the edit ends.
pub(crate) type Draft = Option<(Field, f32)>;

/// One field. Answers the number to apply, on the frame its edit ends.
fn number(
    ui: &mut Ui,
    field: Field,
    value: f32,
    width: f32,
    draft: &mut Draft,
    view: &CardView,
) -> Option<(Field, f32)> {
    let mut shown = match *draft {
        Some((edited, typed)) if edited == field => typed,
        _ => value,
    };
    let enabled = view.bounds.is_some() && view.locked.is_empty();
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            let mut drag = egui::DragValue::new(&mut shown)
                .speed(1.)
                .max_decimals(DECIMALS)
                .prefix(field.prefix());
            if field == Field::Angle {
                drag = drag.suffix("°");
            }
            ui.add_sized([width, theme::CONTROL_HEIGHT], drag)
        })
        .inner;
    icons::register_qa(ui, field.label(), response.rect);
    if response.changed() {
        *draft = Some((field, shown));
    }
    // Esc leaves the field without applying what was typed in it.
    if response.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Escape))
        && draft.is_some_and(|(edited, _)| edited == field)
    {
        *draft = None;
    }
    let editing = response.has_focus() || response.dragged();
    let ended = response.lost_focus() || response.drag_stopped() || !editing;
    let typed = draft.filter(|(edited, _)| *edited == field && ended);
    if typed.is_some() {
        *draft = None;
    }
    let tip = if view.locked.is_empty() {
        field.tip()
    } else {
        view.locked
    };
    response.on_hover_text(tip).on_disabled_hover_text(tip);
    typed
}

/// How many decimals a field shows at the most.
const DECIMALS: usize = 2;

/// How wide `field` is with `value` written in it: its letter, the number and the padding.
fn written_width(ui: &Ui, field: Field, value: f32) -> f32 {
    let number = egui::emath::format_with_decimals_in_range(f64::from(value), 0..=DECIMALS);
    let unit = if field == Field::Angle { "°" } else { "" };
    let text = ui.painter().layout_no_wrap(
        format!("{}{number}{unit}", field.prefix()),
        egui::TextStyle::Button.resolve(ui.style()),
        theme::TEXT,
    );
    (text.size().x + 2. * ui.spacing().button_padding.x).ceil()
}

/// How a row of the card lays out its fields, by the width the card has. A wider row would
/// grow the side panel, so a narrow card gives way instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowFit {
    /// The name, and the fields beside it.
    Beside,
    /// The name, and the fields side by side under it.
    Under,
    /// The name, and each field in a line of its own under it, without the unit.
    Stacked,
}

/// How a row whose fields take `needed` points side by side fits in `available` points, with
/// `spacing` points between its name and its fields.
fn row_fit(available: f32, spacing: f32, needed: f32) -> RowFit {
    if available >= COLUMN + spacing + needed {
        RowFit::Beside
    } else if available >= needed {
        RowFit::Under
    } else {
        RowFit::Stacked
    }
}

/// A row of the card: its name and its `fields`, with the unit after them when they have one.
/// Answers the number to apply, on the frame an edit ends.
fn row(
    ui: &mut Ui,
    name: &str,
    fields: &[(Field, f32)],
    unit: bool,
    draft: &mut Draft,
    view: &CardView,
) -> Option<(Field, f32)> {
    let count = fields.len() as f32;
    let after = if unit { UNIT + GAP } else { 0. };
    // Each field as wide as the longest number of the row asks for.
    let widest = fields
        .iter()
        .map(|(field, value)| written_width(ui, *field, *value))
        .fold(FIELD, f32::max);
    let needed = count * widest + (count - 1.) * GAP + after;
    let fit = row_fit(ui.available_width(), ui.spacing().item_spacing.x, needed);
    let mut typed = None;
    let mut side_by_side = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let width = ((ui.available_width() - after - (count - 1.) * GAP) / count).max(12.);
        for (field, value) in fields {
            typed = number(ui, *field, *value, width, draft, view).or(typed);
        }
        if unit {
            ui.add_sized(
                [UNIT, theme::CONTROL_HEIGHT],
                egui::Label::new(RichText::new("px").size(12.).color(theme::TEXT_MUTED)),
            );
        }
    };
    if fit == RowFit::Beside {
        widgets::property_row_with(ui, COLUMN, name, "", side_by_side);
        return typed;
    }
    ui.label(RichText::new(name).size(12.).color(theme::TEXT_MUTED));
    if fit == RowFit::Under {
        ui.horizontal(|ui| {
            ui.set_min_height(theme::CONTROL_HEIGHT);
            side_by_side(ui);
        });
        return typed;
    }
    for (field, value) in fields {
        let width = ui.available_width().max(12.);
        typed = number(ui, *field, *value, width, draft, view).or(typed);
    }
    typed
}

/// The card. Answers the field and the number to apply, on the frame an edit ends.
pub(crate) fn show(ui: &mut Ui, view: &CardView, draft: &mut Draft) -> Option<(Field, f32)> {
    // What is selected goes at the right of the header while it fits there beside the title,
    // and in a line of its own under it in a narrower card.
    let told = ui
        .painter()
        .layout_no_wrap(
            view.summary.clone(),
            egui::FontId::proportional(12.5),
            theme::TEXT_MUTED,
        )
        .size()
        .x;
    let beside = ui.available_width() >= HEADER_ROOM + told;
    let header = widgets::CardHeader {
        open: true,
        detail: if beside { &view.summary } else { "" },
        ..Default::default()
    };
    let (corner, size) = view.bounds.unwrap_or((Vec2::ZERO, Vec2::ZERO));
    widgets::header_card(ui, "uv_card", TITLE, header, |ui| {
        if !beside {
            widgets::hint(ui, &view.summary);
        }
        let position = [(Field::X, corner.x), (Field::Y, corner.y)];
        let position = row(ui, "Posição", &position, true, draft, view);
        let extent = [(Field::Width, size.x), (Field::Height, size.y)];
        let extent = row(ui, "Tamanho", &extent, true, draft, view);
        let angle = row(ui, "Girar", &[(Field::Angle, 0.)], false, draft, view);
        position.or(extent).or(angle)
    })
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn a_position_moves_the_selection_to_where_the_number_says() {
        let (corner, size) = (vec2(85., 0.), vec2(85., 128.));
        assert_eq!(
            edit_for(Field::X, 100., corner, size),
            Some(CardEdit::Move(vec2(15., 0.)))
        );
        assert_eq!(
            edit_for(Field::Y, 12.5, corner, size),
            Some(CardEdit::Move(vec2(0., 12.5)))
        );
        assert_eq!(
            edit_for(Field::X, 0., corner, size),
            Some(CardEdit::Move(vec2(-85., 0.)))
        );
        // The number already there, and what is not a number, ask nothing.
        assert_eq!(edit_for(Field::X, 85., corner, size), None);
        assert_eq!(edit_for(Field::Y, 0., corner, size), None);
        for field in [
            Field::X,
            Field::Y,
            Field::Width,
            Field::Height,
            Field::Angle,
        ] {
            assert_eq!(edit_for(field, f32::NAN, corner, size), None);
            assert_eq!(edit_for(field, f32::INFINITY, corner, size), None);
        }
    }

    #[test]
    fn a_size_scales_away_from_the_top_left_corner() {
        let (corner, size) = (vec2(85., 0.), vec2(85., 128.));
        assert_eq!(
            edit_for(Field::Width, 170., corner, size),
            Some(CardEdit::Scale {
                factors: vec2(2., 1.),
                pivot: corner
            })
        );
        assert_eq!(
            edit_for(Field::Height, 64., corner, size),
            Some(CardEdit::Scale {
                factors: vec2(1., 0.5),
                pivot: corner
            })
        );
        assert_eq!(edit_for(Field::Width, 85., corner, size), None);
        // A size of zero is passed on: the core says why it cannot flatten the faces.
        assert_eq!(
            edit_for(Field::Width, 0., corner, size),
            Some(CardEdit::Scale {
                factors: vec2(0., 1.),
                pivot: corner
            })
        );
        // Two points on one row have no height to scale.
        assert_eq!(edit_for(Field::Height, 40., corner, vec2(85., 0.)), None);
        assert!(edit_for(Field::Width, 40., corner, vec2(85., 0.)).is_some());
    }

    #[test]
    fn an_angle_turns_and_zero_does_nothing() {
        let (corner, size) = (vec2(85., 0.), vec2(85., 128.));
        assert_eq!(
            edit_for(Field::Angle, 90., corner, size),
            Some(CardEdit::Rotate(90.))
        );
        assert_eq!(
            edit_for(Field::Angle, -12.5, corner, size),
            Some(CardEdit::Rotate(-12.5))
        );
        assert_eq!(edit_for(Field::Angle, 0., corner, size), None);
    }

    #[test]
    fn the_header_counts_what_is_selected() {
        assert_eq!(summary(UvMode::Island, 1, 1, 0), "1 ilha · 1 face");
        assert_eq!(summary(UvMode::Island, 2, 5, 0), "2 ilhas · 5 faces");
        assert_eq!(summary(UvMode::Face, 1, 3, 9), "1 ilha · 3 faces");
        assert_eq!(summary(UvMode::Point, 1, 3, 1), "1 ponto");
        assert_eq!(summary(UvMode::Point, 1, 3, 4), "4 pontos");
        for mode in [UvMode::Island, UvMode::Face, UvMode::Point] {
            assert_eq!(summary(mode, 0, 0, 0), NOTHING);
        }
        let names: std::collections::HashSet<_> = [
            Field::X,
            Field::Y,
            Field::Width,
            Field::Height,
            Field::Angle,
        ]
        .map(Field::label)
        .into_iter()
        .collect();
        assert_eq!(names.len(), 5);
    }

    /// The width the card takes in a panel `width` points wide, and its texts.
    fn drawn(width: f32, view: &CardView) -> (f32, Vec<String>) {
        use egui::{Pos2, Rect, Shape};
        fn texts(shape: &Shape, found: &mut Vec<String>) {
            match shape {
                Shape::Text(text) => found.push(text.galley.text().to_owned()),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, found)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut used = 0.;
        let mut output = None;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
                ..Default::default()
            };
            output = Some(ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        ui.allocate_ui(vec2(width, 400.), |ui| {
                            ui.set_max_width(width);
                            let mut draft = None;
                            assert_eq!(show(ui, view, &mut draft), None);
                            assert_eq!(draft, None);
                            used = ui.min_rect().width();
                        });
                    });
            }));
        }
        let mut found = Vec::new();
        for shape in &output.unwrap().shapes {
            texts(&shape.shape, &mut found);
        }
        (used, found)
    }

    #[test]
    fn the_card_keeps_to_the_width_of_the_panel() {
        let view = CardView {
            summary: summary(UvMode::Island, 1, 1, 0),
            bounds: Some((vec2(85., 0.), vec2(85., 128.))),
            locked: "",
        };
        // From the narrowest Properties panel, less its margins, to the widest.
        for width in (112..=460).step_by(6).map(|width| width as f32) {
            let (used, texts) = drawn(width, &view);
            assert!(used <= width + 0.5, "{width}: took {used}");
            for text in [
                TITLE,
                "Posição",
                "Tamanho",
                "Girar",
                "X 85",
                "A 128",
                "0°",
                "1 ilha · 1 face",
            ] {
                assert!(
                    texts.iter().any(|found| found == text),
                    "{width}: {text} in {texts:?}"
                );
            }
        }
        // As the prototype shows it: the fields beside their names, with the unit after them.
        let (_, texts) = drawn(284., &view);
        for text in ["Y 0", "L 85", "px"] {
            assert!(texts.iter().any(|found| found == text), "{text}: {texts:?}");
        }
        // The longest numbers a texture gives, off the pixels: the fields still fit the card.
        let long = CardView {
            summary: summary(UvMode::Point, 0, 0, 128),
            bounds: Some((vec2(4095.25, 1024.75), vec2(2047.5, 8191.75))),
            locked: "Termine o gesto em curso.",
        };
        for width in (112..=460).step_by(6).map(|width| width as f32) {
            let (used, texts) = drawn(width, &long);
            assert!(used <= width + 0.5, "{width}: took {used}");
            for text in ["X 4095.25", "A 8191.75", "128 pontos"] {
                assert!(
                    texts.iter().any(|found| found == text),
                    "{width}: {text} in {texts:?}"
                );
            }
        }
    }

    #[test]
    fn a_narrow_card_puts_the_fields_under_their_name_and_then_one_per_line() {
        let needed = 124.;
        assert_eq!(row_fit(COLUMN + 6. + needed, 6., needed), RowFit::Beside);
        assert_eq!(row_fit(COLUMN + 5. + needed, 6., needed), RowFit::Under);
        assert_eq!(row_fit(needed, 6., needed), RowFit::Under);
        assert_eq!(row_fit(needed - 1., 6., needed), RowFit::Stacked);
        assert_eq!(row_fit(0., 6., needed), RowFit::Stacked);
    }

    #[test]
    fn with_nothing_selected_the_card_says_so_and_keeps_its_rows() {
        let view = CardView {
            summary: NOTHING.to_owned(),
            bounds: None,
            locked: "",
        };
        let (used, texts) = drawn(284., &view);
        assert!(used <= 284.5);
        for text in [TITLE, NOTHING, "Posição", "Tamanho", "Girar"] {
            assert!(texts.iter().any(|found| found == text), "{text}: {texts:?}");
        }
    }
}
