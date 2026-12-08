//! Shared layout pieces: panel headers, cards, aligned property rows and segmented choices.
//! Panels build on these so spacing, alignment and emphasis stay identical across the editor.
use crate::icons::{self, Icon};
use crate::theme;
use egui::{Align, Color32, Layout, Rect, Response, RichText, Sense, Stroke, Ui, Vec2};
use std::hash::Hash;

/// Fixed-height title bar of a panel; `actions` are laid out from the right edge.
pub fn panel_header(ui: &mut Ui, title: &str, actions: impl FnOnce(&mut Ui)) {
    let size = Vec2::new(ui.available_width(), theme::PANEL_HEADER_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(4., 0.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.label(
        RichText::new(title.to_uppercase())
            .font(theme::medium(11.))
            .color(theme::TEXT_MUTED),
    );
    row.with_layout(Layout::right_to_left(Align::Center), actions);
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1., theme::BORDER),
    );
}

/// One choice among a few, drawn as a joined row of buttons.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, items: &[(T, &str)]) -> bool {
    segmented_row(ui, current, items, false, None)
}

/// [`segmented`] that takes the compact look of [`segmented_named`] when the regular one is
/// wider than the room left in the row, since a wider row would grow the side panel; and a
/// drop-down with the same choices where even the compact one does not fit.
pub fn segmented_fit<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
) -> bool {
    let labels: Vec<&str> = items.iter().map(|(_, label)| *label).collect();
    let room = ui.available_width();
    if segmented_width(ui, &labels) <= room {
        return segmented_row(ui, current, items, false, None);
    }
    if segmented_named_width(ui, &labels, true) <= room {
        return segmented_row(ui, current, items, true, None);
    }
    // No choice shown chosen (mixed keys) reads as a dash.
    let selected = items
        .iter()
        .find(|(value, _)| *value == *current)
        .map_or("—", |(_, label)| *label);
    let mut changed = false;
    let id = ui.next_auto_id();
    combo(ui, id, selected, room, |ui| {
        for (value, label) in items {
            if ui.selectable_label(*current == *value, *label).clicked() {
                *current = *value;
                changed = true;
            }
        }
    });
    changed
}

/// Size of the labels of a compact [`segmented_named`], and the space at each side of them.
const COMPACT_SEGMENT_FONT: f32 = 12.;
const COMPACT_SEGMENT_PADDING: f32 = 3.;

/// [`segmented`] whose choices native QA finds by their labels, each with the one of `tips` at
/// its place as its hover text, when there is one. `compact` draws it with smaller labels
/// closer together, for a row that gives way before folding into a menu.
pub fn segmented_named<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
    tips: &[&str],
    compact: bool,
) -> bool {
    segmented_row(ui, current, items, compact, Some(tips))
}

/// Width of a [`segmented_named`] control.
pub fn segmented_named_width(ui: &Ui, labels: &[&str], compact: bool) -> f32 {
    if !compact {
        return segmented_width(ui, labels);
    }
    let items: f32 = labels
        .iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap(
                    (*label).into(),
                    egui::FontId::proportional(COMPACT_SEGMENT_FONT),
                    Color32::WHITE,
                )
                .size()
                .x
                + 2. * COMPACT_SEGMENT_PADDING
        })
        .sum();
    items + 2. * (labels.len().max(1) as f32 - 1.) + 6.
}

fn segmented_row<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
    compact: bool,
    named: Option<&[&str]>,
) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(theme::BG_BASE)
        .stroke(Stroke::new(1., theme::BORDER))
        .corner_radius(7)
        .inner_margin(2)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            if compact {
                ui.spacing_mut().button_padding.x = COMPACT_SEGMENT_PADDING;
            }
            ui.horizontal(|ui| {
                for (index, (value, label)) in items.iter().enumerate() {
                    let active = *current == *value;
                    let mut text = RichText::new(*label).color(if active {
                        Color32::WHITE
                    } else {
                        theme::TEXT_MUTED
                    });
                    if compact {
                        text = text.size(COMPACT_SEGMENT_FONT);
                    }
                    let response = ui.add(
                        egui::Button::new(text)
                            .fill(if active {
                                theme::BG_HEADER
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(Stroke::NONE)
                            .corner_radius(5)
                            .min_size(Vec2::new(0., theme::CONTROL_HEIGHT)),
                    );
                    let tip = named.and_then(|tips| tips.get(index));
                    if named.is_some() {
                        icons::register_qa(ui, label, response.rect);
                    }
                    let response = match tip {
                        Some(tip) => response.on_hover_text(*tip),
                        None => response,
                    };
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            ui.is_enabled(),
                            active,
                            *label,
                        )
                    });
                    if response.clicked() && !active {
                        *current = *value;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Margin of a [`segmented_columns`] track around its buttons, and the gap between them.
const COLUMN_INSET: f32 = 2.;

/// The `count` equal columns inside the track `rect`.
fn column_rects(rect: Rect, count: usize) -> Vec<Rect> {
    let inner = rect.shrink(COLUMN_INSET);
    let columns = count.max(1) as f32;
    let width = (inner.width() - COLUMN_INSET * (columns - 1.)) / columns;
    (0..count)
        .map(|i| {
            Rect::from_min_size(
                inner.min + Vec2::new(i as f32 * (width + COLUMN_INSET), 0.),
                Vec2::new(width, inner.height()),
            )
        })
        .collect()
}

/// [`segmented`] split into equal columns across `width`, with the labels centred.
pub fn segmented_columns<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
    width: f32,
) -> bool {
    segmented_columns_sized(ui, current, items, &[], width, theme::CONTROL_HEIGHT)
}

/// [`segmented_columns`] with buttons `height` tall, each with the one of `tips` at its place as
/// its hover text, when there is one.
pub fn segmented_columns_sized<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
    tips: &[&str],
    width: f32,
    height: f32,
) -> bool {
    segmented_cells(ui, current, items, tips, [width, height], false)
}

/// [`segmented_columns`] whose buttons share `width` by their labels: each takes its label's
/// width and an equal part of what is left, so a long label keeps as much room at its sides
/// as a short one beside it. A label that still does not fit is cut at its button's edge.
pub fn segmented_fitted<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
    width: f32,
) -> bool {
    let size = [width, theme::CONTROL_HEIGHT];
    segmented_cells(ui, current, items, &[], size, true)
}

/// The label font of [`segmented_columns`] and [`segmented_fitted`].
const COLUMN_FONT: f32 = 12.;

/// The buttons of a [`segmented_fitted`] track `rect`, each as wide as its label of `widths`
/// plus an equal share of the room left; shrunk alike where there is none.
fn fitted_rects(rect: Rect, widths: &[f32]) -> Vec<Rect> {
    let inner = rect.shrink(COLUMN_INSET);
    let count = widths.len().max(1) as f32;
    let room = inner.width() - COLUMN_INSET * (count - 1.);
    let labels: f32 = widths.iter().sum();
    let extra = (room - labels) / count;
    let scale = if extra < 0. && labels > 0. {
        room / labels
    } else {
        1.
    };
    let mut x = inner.left();
    widths
        .iter()
        .map(|w| {
            let width = if extra < 0. { w * scale } else { w + extra };
            let cell =
                Rect::from_min_size(egui::pos2(x, inner.top()), Vec2::new(width, inner.height()));
            x += width + COLUMN_INSET;
            cell
        })
        .collect()
}

fn segmented_cells<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
    tips: &[&str],
    [width, height]: [f32; 2],
    fitted: bool,
) -> bool {
    let size = Vec2::new(width, height + 2. * COLUMN_INSET);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 5., theme::VIEW_TRACK);
    let cells = if fitted {
        let widths: Vec<f32> = items
            .iter()
            .map(|(_, label)| {
                ui.painter()
                    .layout_no_wrap(
                        (*label).to_owned(),
                        egui::FontId::proportional(COLUMN_FONT),
                        Color32::WHITE,
                    )
                    .size()
                    .x
            })
            .collect();
        fitted_rects(rect, &widths)
    } else {
        column_rects(rect, items.len())
    };
    let mut changed = false;
    for (index, ((value, label), cell)) in items.iter().zip(cells).enumerate() {
        let id = ui.id().with(("segmented_columns", *label));
        let mut response = ui.interact(cell, id, Sense::click());
        if let Some(tip) = tips.get(index) {
            response = response.on_hover_text(*tip);
        }
        icons::register_qa(ui, label, cell);
        let active = *current == *value;
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                ui.is_enabled(),
                active,
                *label,
            )
        });
        if active {
            ui.painter().rect_filled(cell, 3., theme::BG_HEADER);
        } else if response.hovered() && ui.is_enabled() {
            ui.painter().rect_filled(cell, 3., theme::BG_RAISED);
        }
        // Cut at the button's edge, never over the next label.
        ui.painter_at(cell).text(
            cell.center(),
            egui::Align2::CENTER_CENTER,
            *label,
            egui::FontId::proportional(COLUMN_FONT),
            if active {
                Color32::WHITE
            } else {
                theme::VIEW_SHORTCUT
            },
        );
        if response.clicked() && !active {
            *current = *value;
            changed = true;
        }
    }
    changed
}

/// Whether text of a label is selected, as in a message of the Console: the copy is then its.
pub fn text_selected(ctx: &egui::Context) -> bool {
    ctx.with_plugin(|labels: &mut egui::text_selection::LabelSelectionState| labels.has_selection())
        .unwrap_or(false)
}

/// Lets go of the text selected in a label.
pub fn drop_text_selection(ctx: &egui::Context) {
    ctx.with_plugin(|labels: &mut egui::text_selection::LabelSelectionState| {
        labels.clear_selection();
    });
}

/// A plain click on a label selects none of its text, but egui keeps the place of the click as a
/// selection: [`text_selected`] would say yes, and a copy would take the whole label. This lets go
/// of it, once the labels of the frame are drawn. What a double or a triple click, a drag or
/// Shift+click selects stays.
pub fn drop_clicked_label(ctx: &egui::Context) {
    let primary = egui::PointerButton::Primary;
    let clicked = ctx.input(|i| {
        i.pointer.button_clicked(primary)
            && !i.pointer.button_double_clicked(primary)
            && !i.pointer.button_triple_clicked(primary)
            && !i.modifiers.shift
    });
    if clicked {
        drop_text_selection(ctx);
    }
}

/// A key that went down this frame, not the repeat of one held: for what toggles or applies at
/// once. `key_pressed` and `consume_key` also answer to the repeats.
pub fn pressed_once(input: &egui::InputState, key: egui::Key) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Key { key: down, pressed: true, repeat: false, .. } if *down == key
        )
    })
}

/// `[` (false) or `]` (true) pressed this frame: the radius keys of Pintura and Modelagem. They
/// repeat while held, and count with the AltGr some keyboards need to type them.
pub fn bracket_step(input: &egui::InputState) -> Option<bool> {
    let modifiers = input.modifiers;
    let alt_gr = modifiers.ctrl && modifiers.alt && !modifiers.shift;
    if !modifiers.is_none() && !alt_gr {
        return None;
    }
    [
        (egui::Key::OpenBracket, false),
        (egui::Key::CloseBracket, true),
    ]
    .into_iter()
    .find(|(key, _)| input.key_pressed(*key))
    .map(|(_, larger)| larger)
}

/// Which buttons of a segmented choice of icons show their name beside the icon.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Named {
    None,
    /// Only the chosen one.
    Active,
    All,
}

/// Segmented choice whose items carry an icon. Without `names` only icons are shown; the
/// label stays the accessible name and the tooltip carries the full description.
pub fn segmented_icons<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, Icon, &str, &str)],
    names: bool,
) -> bool {
    let named = if names { Named::All } else { Named::None };
    segmented_icons_in(ui, current, items, named, None, 2)
}

/// [`segmented_icons`] where only the chosen item shows its name: the others are their icons,
/// each still with its label as the accessible name.
pub fn segmented_icons_active<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, Icon, &str, &str)],
) -> bool {
    segmented_icons_in(ui, current, items, Named::Active, None, 2)
}

/// The most a [`segmented_icons_active`] control takes, whichever of its items is chosen.
pub fn segmented_icons_active_width(ui: &Ui, labels: &[&str]) -> f32 {
    let longest = labels
        .iter()
        .map(|label| icon_item_width(ui, label, true))
        .fold(0., f32::max);
    segmented_icons_width(ui, labels, false) + (longest - icon_item_width(ui, "", false)).max(0.)
}

/// Icon-only [`segmented_icons`] with 1 point of padding inside its border: two buttons make a
/// 58×28 control, which sits whole in a row 28 points tall (the Library's Lista / Ícones).
pub fn segmented_icons_tight<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, Icon, &str, &str)],
) -> bool {
    segmented_icons_in(ui, current, items, Named::None, None, 1)
}

/// The width of a [`segmented_icons_tight`] control of `count` buttons.
pub fn segmented_icons_tight_width(count: usize) -> f32 {
    count as f32 * (theme::CONTROL_HEIGHT + 2.) + 2. * (count.max(1) as f32 - 1.) + 4.
}

/// Icon-only [`segmented_icons`] whose glyphs are `glyph` big, each in a button `width` wide:
/// for icons that are small drawings, such as the shapes of a falloff curve.
pub fn segmented_glyphs<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, Icon, &str, &str)],
    width: f32,
    glyph: Vec2,
) -> bool {
    segmented_icons_in(ui, current, items, Named::None, Some((width, glyph)), 2)
}

/// The width of a [`segmented_glyphs`] control of `count` buttons `width` wide.
pub fn segmented_glyphs_width(count: usize, width: f32) -> f32 {
    count as f32 * width + 2. * (count.max(1) as f32 - 1.) + 6.
}

/// The width of one button of a segmented choice of icons: the icon alone, or with its name.
fn icon_item_width(ui: &Ui, label: &str, named: bool) -> f32 {
    if !named {
        return theme::CONTROL_HEIGHT + 2.;
    }
    let font = egui::FontId::proportional(theme::LABEL_SIZE);
    let text = ui
        .painter()
        .layout_no_wrap(label.into(), font, Color32::WHITE);
    8. + 14. + 6. + text.size().x + 10.
}

fn segmented_icons_in<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, Icon, &str, &str)],
    names: Named,
    glyphs: Option<(f32, Vec2)>,
    padding: i8,
) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(theme::BG_BASE)
        .stroke(Stroke::new(1., theme::BORDER))
        .corner_radius(7)
        .inner_margin(padding)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            ui.horizontal(|ui| {
                for (value, icon, label, tooltip) in items {
                    let active = *current == *value;
                    let named = names == Named::All || names == Named::Active && active;
                    let width = glyphs
                        .map_or_else(|| icon_item_width(ui, label, named), |(width, _)| width);
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(width, theme::CONTROL_HEIGHT),
                        Sense::click(),
                    );
                    icons::register_qa(ui, label, rect);
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            ui.is_enabled(),
                            active,
                            *label,
                        )
                    });
                    let color = if active {
                        Color32::WHITE
                    } else if response.hovered() && ui.is_enabled() {
                        theme::TEXT
                    } else {
                        theme::TEXT_MUTED
                    };
                    if active {
                        ui.painter().rect_filled(rect, 5., theme::BG_HEADER);
                    } else if response.hovered() && ui.is_enabled() {
                        ui.painter().rect_filled(rect, 5., theme::BG_RAISED);
                    }
                    let icon_center = if named {
                        egui::pos2(rect.left() + 15., rect.center().y)
                    } else {
                        rect.center()
                    };
                    let glyph = glyphs.map_or(Vec2::splat(14.), |(_, glyph)| glyph);
                    icons::paint(ui, Rect::from_center_size(icon_center, glyph), *icon, color);
                    if named {
                        ui.painter().text(
                            egui::pos2(rect.left() + 28., rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            *label,
                            egui::FontId::proportional(theme::LABEL_SIZE),
                            color,
                        );
                    }
                    if response.on_hover_text(*tooltip).clicked() && !active {
                        *current = *value;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Width of a `segmented_icons` control, to decide between names and icons before drawing.
pub fn segmented_icons_width(ui: &Ui, labels: &[&str], names: bool) -> f32 {
    let items: f32 = labels
        .iter()
        .map(|label| icon_item_width(ui, label, names))
        .sum();
    items + 2. * (labels.len().max(1) as f32 - 1.) + 6.
}

/// Width of a text `segmented` control.
pub fn segmented_width(ui: &Ui, labels: &[&str]) -> f32 {
    let padding = 2. * ui.spacing().button_padding.x;
    let items: f32 = labels
        .iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap(
                    (*label).into(),
                    egui::TextStyle::Button.resolve(ui.style()),
                    Color32::WHITE,
                )
                .size()
                .x
                + padding
        })
        .sum();
    items + 2. * (labels.len().max(1) as f32 - 1.) + 6.
}

/// Fixed-height toolbar row. Draw the right-aligned controls into the returned `Ui`
/// first, then call `toolbar_left` for the width that remains.
pub fn toolbar_right(ui: &mut Ui, height: f32) -> (Rect, Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let right = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    (rect, right)
}

/// Left part of a `toolbar_right` row, ending before the controls already on the right.
pub fn toolbar_left(ui: &mut Ui, rect: Rect, right: &Ui) -> Ui {
    let used = right.min_rect().width();
    let max_x = if used > 0. {
        rect.max.x - used - 8.
    } else {
        rect.max.x
    };
    ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.with_max_x(max_x.max(rect.min.x)))
            .layout(Layout::left_to_right(Align::Center)),
    )
}

/// Warning strip across a work area, with its actions at the right.
pub fn banner(ui: &mut Ui, text: &str, actions: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(Color32::from_rgb(46, 39, 24))
        .stroke(Stroke::new(1., Color32::from_rgb(74, 61, 34)))
        .inner_margin(egui::Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::containers::Sides::new()
                .height(theme::CONTROL_HEIGHT + 2.)
                .shrink_left()
                .truncate()
                .show(
                    ui,
                    |ui| {
                        let (icon, _) = ui.allocate_exact_size(Vec2::splat(16.), Sense::hover());
                        warning_icon(ui, icon, theme::WARNING);
                        ui.label(
                            RichText::new(text)
                                .size(12.5)
                                .color(Color32::from_rgb(232, 210, 160)),
                        );
                    },
                    actions,
                );
        });
}

/// Triangle with an exclamation mark, for warnings painted beside text.
pub fn warning_icon(ui: &Ui, rect: Rect, color: Color32) {
    let p = ui.painter();
    let at = |x: f32, y: f32| rect.min + Vec2::new(x, y) * rect.size();
    p.add(egui::Shape::closed_line(
        vec![at(0.5, 0.08), at(0.96, 0.9), at(0.04, 0.9)],
        Stroke::new(1.4, color),
    ));
    p.line_segment([at(0.5, 0.38), at(0.5, 0.62)], Stroke::new(1.5, color));
    p.circle_filled(at(0.5, 0.76), 1., color);
}

/// Centered card over an empty work area: what is missing and how to start.
pub fn empty_state(
    ui: &mut Ui,
    area: Rect,
    icon: Icon,
    title: &str,
    text: &str,
    actions: impl FnOnce(&mut Ui),
) {
    let width = (area.width() - 32.).min(360.);
    if width < 200. || area.height() < 160. {
        // Short areas get one centered line with the same title and actions.
        let mut row = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(area.shrink2(Vec2::new(12., 8.)))
                .layout(Layout::top_down(Align::Center)),
        );
        row.add_space(((area.height() - 70.) / 2.).max(0.));
        row.label(
            RichText::new(title)
                .font(theme::medium(13.))
                .color(theme::TEXT),
        );
        row.add_space(4.);
        actions(&mut row);
        return;
    }
    let rect = Rect::from_center_size(area.center(), Vec2::new(width, 10.));
    let mut card = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(
                rect.min - Vec2::new(0., 80.),
                Vec2::new(width, area.height()),
            ))
            .layout(Layout::top_down(Align::Center)),
    );
    egui::Frame::new()
        .fill(theme::BG_PANEL)
        .stroke(Stroke::new(1., theme::BORDER))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(20, 18))
        .shadow(egui::epaint::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(90),
        })
        .show(&mut card, |ui| {
            ui.set_width(width - 40.);
            ui.vertical_centered(|ui| {
                let (tile, _) = ui.allocate_exact_size(Vec2::splat(38.), Sense::hover());
                ui.painter().rect_filled(tile, 9., theme::ACCENT_SOFT);
                icons::paint(
                    ui,
                    Rect::from_center_size(tile.center(), Vec2::splat(20.)),
                    icon,
                    theme::ACCENT_BRIGHT,
                );
                ui.add_space(6.);
                ui.label(
                    RichText::new(title)
                        .font(theme::medium(14.))
                        .color(theme::TEXT),
                );
                ui.add_space(2.);
                ui.label(
                    RichText::new(text)
                        .size(12.5)
                        .color(Color32::from_rgb(168, 168, 174)),
                );
                ui.add_space(8.);
                actions(ui);
            });
        });
}

/// Thin vertical line between toolbar groups.
pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(9., 18.), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        Stroke::new(1., theme::BORDER),
    );
}

/// Uppercase caption that separates groups inside a menu.
pub fn menu_label(ui: &mut Ui, text: &str) {
    ui.add_space(2.);
    ui.label(
        RichText::new(text.to_uppercase())
            .font(theme::medium(10.5))
            .color(theme::TEXT_MUTED),
    );
}

/// Menu entry with its keyboard shortcut aligned to the right.
pub fn menu_item(ui: &mut Ui, label: &str, shortcut: &str) -> Response {
    ui.add(egui::Button::new(label).shortcut_text(shortcut))
}

/// What the status line of a viewport takes around its title, and leaves free in the view.
const CHIP_AROUND: f32 = 10. + 7. + 8. + 10.;
const CHIP_MARGIN: f32 = 24.;

/// How wide the status line is with a title and a hint this wide; a hint of no width is none.
fn chip_width(title: f32, hint: f32) -> f32 {
    let hint = if hint > 0. { 14. + hint } else { 0. };
    CHIP_AROUND + title + hint
}

/// Whether the status line over `area` has room for `title` and, unless it is empty, for `hint`
/// after it.
pub fn viewport_chip_fits(ui: &Ui, area: Rect, title: &str, hint: &str) -> bool {
    let [title, hint] = [title, hint].map(|text| {
        let font = egui::FontId::proportional(12.);
        let painter = ui.painter();
        let galley = painter.layout_no_wrap(text.to_owned(), font, theme::TEXT);
        galley.size().x
    });
    chip_width(title, hint) <= area.width() - CHIP_MARGIN
}

/// Status line over a viewport's lower-left corner: what is selected and the next step.
/// Painted only; it never takes input from the view below.
pub fn viewport_chip(ui: &Ui, area: Rect, dot: Color32, title: &str, hint: &str) {
    let painter = ui.painter_at(area);
    let font = egui::FontId::proportional(12.);
    let title = painter.layout_no_wrap(title.to_owned(), font.clone(), theme::TEXT);
    // Asked of the text: the layout of an empty one is not empty.
    let has_hint = !hint.is_empty();
    let hint = painter.layout_no_wrap(hint.to_owned(), font, theme::TEXT_MUTED);
    let room = area.width() - CHIP_MARGIN;
    let whole = chip_width(title.size().x, hint.size().x);
    let show_hint = has_hint && whole <= room;
    let width = if show_hint {
        whole
    } else {
        chip_width(title.size().x, 0.)
    };
    if width > room || area.height() < 60. {
        return;
    }
    let rect = Rect::from_min_size(
        egui::pos2(area.left() + 12., area.bottom() - 12. - 26.),
        Vec2::new(width, 26.),
    );
    painter.rect(
        rect,
        6.,
        theme::BG_PANEL.gamma_multiply(0.94),
        Stroke::new(1., theme::BORDER),
        egui::StrokeKind::Inside,
    );
    let y = rect.center().y;
    painter.circle_filled(egui::pos2(rect.left() + 13.5, y), 3.5, dot);
    let x = rect.left() + 25.;
    painter.galley(
        egui::pos2(x, y - title.size().y / 2.),
        title.clone(),
        theme::TEXT,
    );
    if show_hint {
        let x = x + title.size().x + 7.;
        painter.circle_filled(egui::pos2(x, y), 1.2, theme::TEXT_MUTED);
        painter.galley(
            egui::pos2(x + 7., y - hint.size().y / 2.),
            hint,
            theme::TEXT_MUTED,
        );
    }
}

/// Always-open block with an icon tile, a title and optional trailing text. `accent`
/// marks an operation in progress.
pub fn panel_card<R>(
    ui: &mut Ui,
    icon: Icon,
    title: impl Into<egui::WidgetText>,
    trailing: &str,
    accent: bool,
    body: impl FnOnce(&mut Ui) -> R,
) -> R {
    let stroke = if accent {
        Stroke::new(1., theme::ACCENT)
    } else {
        Stroke::new(1., theme::CARD_BORDER)
    };
    egui::Frame::new()
        .fill(theme::CARD_FILL)
        .stroke(stroke)
        .corner_radius(theme::CARD_RADIUS)
        .inner_margin(egui::Margin {
            left: 8,
            right: 8,
            top: 6,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_min_height(26.);
                let (tile, _) = ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
                let (fill, color) = if accent {
                    (theme::ACCENT_SOFT, theme::ACCENT_BRIGHT)
                } else {
                    (theme::BG_HEADER, theme::TEXT_MUTED)
                };
                ui.painter().rect_filled(tile, 5., fill);
                icons::paint(
                    ui,
                    Rect::from_center_size(tile.center(), Vec2::splat(13.)),
                    icon,
                    color,
                );
                // The trailing text keeps its room: a long title is cut short before it.
                let trailing_color = if accent {
                    theme::ACCENT_BRIGHT
                } else {
                    theme::TEXT_MUTED
                };
                let right = if trailing.is_empty() {
                    0.
                } else {
                    ui.painter()
                        .layout_no_wrap(
                            trailing.to_owned(),
                            egui::FontId::proportional(11.5),
                            trailing_color,
                        )
                        .size()
                        .x
                        + ui.spacing().item_spacing.x
                };
                let room = Vec2::new((ui.available_width() - right).max(24.), 26.);
                ui.allocate_ui_with_layout(room, Layout::left_to_right(Align::Center), |ui| {
                    ui.style_mut().override_font_id = Some(theme::medium(13.));
                    ui.add(egui::Label::new(title).truncate());
                });
                if !trailing.is_empty() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Cut short too where even a title cut to its least leaves it no room.
                        ui.add(
                            egui::Label::new(
                                RichText::new(trailing).size(11.5).color(trailing_color),
                            )
                            .truncate(),
                        );
                    });
                }
            });
            ui.add_space(2.);
            body(ui)
        })
        .inner
}

/// Label column wide enough for every label in a block, never narrower than the default.
pub fn label_column(ui: &Ui, labels: &[&str]) -> f32 {
    labels
        .iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap(
                    (*label).into(),
                    egui::FontId::proportional(12.),
                    Color32::WHITE,
                )
                .size()
                .x
                + 8.
        })
        .fold(theme::LABEL_COLUMN, f32::max)
}

/// Underlined tabs with an optional count badge. Returns the tab clicked this frame,
/// including the active one.
pub fn tabs<T: PartialEq + Copy>(
    ui: &mut Ui,
    active: Option<T>,
    items: &[(T, &str, Option<usize>)],
) -> Option<T> {
    let mut clicked = None;
    ui.spacing_mut().item_spacing.x = 0.;
    for (value, label, count) in items {
        let selected = active == Some(*value);
        let color = if selected {
            theme::TEXT
        } else {
            theme::TEXT_MUTED
        };
        let font = egui::TextStyle::Button.resolve(ui.style());
        let text_width = ui
            .painter()
            .layout_no_wrap((*label).into(), font.clone(), color)
            .size()
            .x;
        let badge = count.map(|n| n.to_string());
        let badge_width = badge.as_ref().map_or(0., |b| 10. + 7. * b.len() as f32);
        let size = Vec2::new(
            12. + text_width + badge_width + 12.,
            theme::PANEL_HEADER_HEIGHT,
        );
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, *label)
        });
        let color = if response.hovered() {
            theme::TEXT
        } else {
            color
        };
        let y = rect.center().y;
        ui.painter().text(
            egui::pos2(rect.left() + 12., y),
            egui::Align2::LEFT_CENTER,
            *label,
            font,
            color,
        );
        if let Some(badge) = badge {
            let badge_rect = Rect::from_min_size(
                egui::pos2(rect.left() + 18. + text_width, y - 8.),
                Vec2::new(badge_width - 4., 16.),
            );
            ui.painter().rect_filled(badge_rect, 8., theme::BG_HEADER);
            ui.painter().text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                badge,
                egui::FontId::proportional(11.),
                theme::TEXT_MUTED,
            );
        }
        if selected {
            ui.painter().hline(
                rect.x_range().shrink(6.),
                rect.bottom() - 1.,
                Stroke::new(2., theme::ACCENT),
            );
        }
        if response.clicked() {
            clicked = Some(*value);
        }
    }
    clicked
}

/// Button with an icon and a label. `primary` uses the accent fill; `compact` shows only
/// the icon, keeping the label as its accessible name and tooltip.
pub fn icon_text_button(
    ui: &mut Ui,
    icon: Icon,
    text: &str,
    primary: bool,
    compact: bool,
) -> Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let text_width = ui
        .painter()
        .layout_no_wrap(text.into(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let width = if compact { 30. } else { 34. + text_width + 12. };
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, theme::CONTROL_HEIGHT + 4.), Sense::click());
    icons::register_qa(ui, text, rect);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), text));
    let visuals = ui.style().interact(&response);
    let (fill, stroke, fg) = if primary {
        let fill = if response.hovered() {
            theme::ACCENT.lerp_to_gamma(Color32::WHITE, 0.12)
        } else {
            theme::ACCENT
        };
        (fill, Stroke::NONE, Color32::WHITE)
    } else {
        (
            visuals.weak_bg_fill,
            visuals.bg_stroke,
            visuals.fg_stroke.color,
        )
    };
    ui.painter()
        .rect(rect, 6., fill, stroke, egui::StrokeKind::Inside);
    let icon_center = if compact {
        rect.center()
    } else {
        egui::pos2(rect.left() + 17., rect.center().y)
    };
    icons::paint(
        ui,
        Rect::from_center_size(icon_center, Vec2::splat(13.)),
        icon,
        fg,
    );
    if !compact {
        ui.painter().text(
            egui::pos2(rect.left() + 30., rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            font,
            fg,
        );
        response
    } else {
        response
    }
}

/// Switch for on/off settings such as a component's "Ativo".
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let size = Vec2::new(30., 18.);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    icons::register_qa(ui, label, rect);
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, label)
    });
    let fill = if *on { theme::ACCENT } else { theme::BG_HEADER };
    ui.painter().rect_filled(rect, 9., fill);
    let x = if *on {
        rect.right() - 9.
    } else {
        rect.left() + 9.
    };
    ui.painter()
        .circle_filled(egui::pos2(x, rect.center().y), 6., Color32::WHITE);
    response.on_hover_text(label)
}

/// Collapsible inspector block, closed until opened. Open state is remembered per
/// `id_salt` for the session.
/// `enabled` adds a switch to the header; `menu` adds a "⋯" button with those actions.
pub fn card<R>(
    ui: &mut Ui,
    id_salt: impl Hash,
    title: &str,
    enabled: Option<&mut bool>,
    menu: Option<&mut dyn FnMut(&mut Ui)>,
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let (switch, more) = (format!("{title} ativo"), format!("Mais ações de {title}"));
    // A closure of this call, so that the header borrows nothing longer than it lasts.
    let (has_menu, mut menu) = (menu.is_some(), menu);
    let mut actions = |ui: &mut Ui| {
        if let Some(menu) = menu.as_mut() {
            menu(ui);
        }
    };
    let header = CardHeader {
        switch: enabled.map(|enabled| (enabled, switch.as_str())),
        menu: if has_menu {
            Some((more.as_str(), &mut actions))
        } else {
            None
        },
        ..Default::default()
    };
    header_card(ui, id_salt, title, header, body)
}

/// `card` that starts open the first time it is shown.
pub fn open_card<R>(
    ui: &mut Ui,
    id_salt: impl Hash,
    title: &str,
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let header = CardHeader {
        open: true,
        ..Default::default()
    };
    header_card(ui, id_salt, title, header, body)
}

/// Paints the mark of a card's header in the rectangle it is given.
pub type CardMark<'a> = &'a dyn Fn(&Ui, Rect);
/// Fills the menu of a card's "⋯" button.
pub type CardMenu<'a> = &'a mut dyn FnMut(&mut Ui);

/// What the header of a card shows besides its chevron and its title; a plain card has none
/// of it.
#[derive(Default)]
pub struct CardHeader<'a> {
    /// The card starts open the first time it is shown.
    pub open: bool,
    /// The card is always open and has no chevron.
    pub fixed: bool,
    /// A mark before the title, painted in the rectangle it is given.
    pub mark: Option<CardMark<'a>>,
    /// What pointing at the title tells.
    pub tip: &'a str,
    /// Muted text right after the title.
    pub note: &'a str,
    /// Muted text at the right, such as how many items the card holds, and what pointing at it
    /// tells.
    pub detail: &'a str,
    pub detail_tip: &'a str,
    /// A problem inside the card, told under the header whether the card is open or not, with
    /// the border in the same colour.
    pub problem: Option<(&'a str, Color32)>,
    /// What goes under the problem whether the card is open or not, such as the button that
    /// fixes it.
    pub below: Option<CardMenu<'a>>,
    /// A switch at the right, with its accessible name.
    pub switch: Option<(&'a mut bool, &'a str)>,
    /// A "⋯" button at the right, with its accessible name and the actions of its menu.
    pub menu: Option<(&'a str, CardMenu<'a>)>,
}

/// Opens the card titled `title` when it is next shown, e.g. a component just added.
/// A request that no card answers within two frames is dropped.
pub fn request_card_open(ctx: &egui::Context, title: &str) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(card_open_request(), (title.to_owned(), frame)));
}

fn card_open_request() -> egui::Id {
    egui::Id::new("card_open_request")
}

/// A card whose header shows what `header` asks for: `body` when it is open.
pub fn header_card<R>(
    ui: &mut Ui,
    id_salt: impl Hash,
    title: &str,
    mut header: CardHeader<'_>,
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let id = ui.make_persistent_id(id_salt);
    let mut state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, header.open);
    let request = ui
        .ctx()
        .data(|d| d.get_temp::<(String, u64)>(card_open_request()));
    if let Some((requested, frame)) = request {
        if ui.ctx().cumulative_frame_nr() > frame + 2 {
            ui.ctx()
                .data_mut(|d| d.remove::<(String, u64)>(card_open_request()));
        } else if requested == title {
            state.set_open(true);
            ui.ctx()
                .data_mut(|d| d.remove::<(String, u64)>(card_open_request()));
        }
    }
    let fixed = header.fixed;
    let mut output = None;
    card_frame(&header, 6).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let open = (!fixed).then(|| state.is_open());
        if header_row(ui, title, &mut header, open) {
            state.set_open(!state.is_open());
        }
        if fixed || state.is_open() {
            ui.add_space(2.);
            output = Some(body(ui));
        }
    });
    state.store(ui.ctx());
    output
}

/// A card that is its header alone, with nothing to open: one line of the inspector.
pub fn line_card(ui: &mut Ui, title: &str, mut header: CardHeader<'_>) {
    card_frame(&header, 2).show(ui, |ui| {
        ui.set_width(ui.available_width());
        header_row(ui, title, &mut header, None);
    });
}

/// The frame of a card, its border in the colour of the problem `header` tells.
fn card_frame(header: &CardHeader<'_>, bottom: i8) -> egui::Frame {
    let border = header
        .problem
        .map_or(theme::CARD_BORDER, |(_, border)| border);
    egui::Frame::new()
        .fill(theme::CARD_FILL)
        .stroke(Stroke::new(1., border))
        .corner_radius(theme::CARD_RADIUS)
        .inner_margin(egui::Margin {
            left: 6,
            right: 6,
            top: 2,
            bottom,
        })
}

/// The header of a card: the chevron of one that opens (`open` says how it is), the mark, the
/// title with its note, cut short where the panel is narrow, and at the right the detail, the
/// switch and the menu; under them, the problem. Answers whether the chevron or the title was
/// clicked.
fn header_row(ui: &mut Ui, title: &str, header: &mut CardHeader<'_>, open: Option<bool>) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.set_min_height(30.);
        match open {
            Some(open) => {
                let (chevron, label) = if open {
                    (Icon::ChevronDown, format!("Recolher {title}"))
                } else {
                    (Icon::ChevronRight, format!("Expandir {title}"))
                };
                clicked = icons::small(ui, chevron, &label, 20.).clicked();
            }
            None => ui.add_space(4.),
        }
        if let Some(mark) = header.mark {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(18., 20.), Sense::hover());
            mark(ui, rect);
        }
        // What the right side takes: a title wider than the rest is cut short, since a wider
        // row would grow the side panel.
        let gap = ui.spacing().item_spacing.x;
        let detail = (!header.detail.is_empty()).then(|| {
            ui.painter().layout_no_wrap(
                header.detail.to_owned(),
                egui::FontId::proportional(12.5),
                theme::TEXT_MUTED,
            )
        });
        let right = detail.as_ref().map_or(0., |d| d.size().x + gap)
            + header.switch.as_ref().map_or(0., |_| 30. + gap)
            + header.menu.as_ref().map_or(0., |_| 24. + gap);
        let note = (!header.note.is_empty()).then(|| {
            ui.painter().layout_no_wrap(
                header.note.to_owned(),
                egui::FontId::proportional(12.5),
                theme::TEXT_MUTED,
            )
        });
        let mut room = Vec2::new((ui.available_width() - right).max(24.), 20.);
        if note.is_some() {
            // The note may take 4 points of the gap before the switch.
            room.x += 4.;
        }
        ui.allocate_ui_with_layout(room, Layout::left_to_right(Align::Center), |ui| {
            // The note keeps 3 points from the title and is told whole: the title is cut short
            // first, and the note only where the panel leaves no room even for that.
            ui.spacing_mut().item_spacing.x = 3.;
            let note_width = note.as_ref().map_or(0., |note| note.size().x + 3.);
            let title_room = (ui.available_width() - note_width).max(24.);
            let mut name = egui::Label::new(
                RichText::new(title)
                    .font(theme::medium(13.))
                    .color(theme::TEXT),
            )
            .truncate()
            .selectable(false);
            if open.is_some() {
                name = name.sense(Sense::click());
            }
            let name = ui
                .scope(|ui| {
                    ui.set_max_width(title_room);
                    ui.add(name)
                })
                .inner;
            clicked |= open.is_some() && name.clicked();
            if !header.tip.is_empty() {
                name.on_hover_text(header.tip);
            }
            if note.is_some() {
                ui.add(
                    egui::Label::new(
                        RichText::new(header.note)
                            .size(12.5)
                            .color(theme::TEXT_MUTED),
                    )
                    .truncate()
                    .selectable(false),
                );
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some((name, menu)) = header.menu.as_mut() {
                let response = icons::small(ui, Icon::More, name, 24.);
                egui::Popup::menu(&response).show(|ui| {
                    ui.set_min_width(200.);
                    menu(ui)
                });
            }
            if let Some((on, name)) = header.switch.as_mut() {
                toggle(ui, on, name);
            }
            if detail.is_some() {
                let detail = ui.add(
                    egui::Label::new(
                        RichText::new(header.detail)
                            .size(12.5)
                            .color(theme::TEXT_MUTED),
                    )
                    .selectable(false),
                );
                if !header.detail_tip.is_empty() {
                    detail.on_hover_text(header.detail_tip);
                }
            }
        });
    });
    if let Some((problem, color)) = header.problem.filter(|(problem, _)| !problem.is_empty()) {
        ui.horizontal(|ui| {
            ui.add_space(4.);
            ui.add(egui::Label::new(RichText::new(problem).size(12.).color(color)).wrap());
        });
    }
    if let Some(below) = header.below.as_mut() {
        below(ui);
    }
    clicked
}

/// Lays out `add` in the room `ui` has across and takes no more than that room, even when
/// something inside asks for more: what sticks out is cut at the edge. A resizable side panel
/// keeps the width its content took, so a single row wider than the panel would otherwise widen
/// it for good, over the width the person chose.
pub fn keep_width<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let room = ui.available_rect_before_wrap();
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(*ui.layout()));
    let result = add(&mut inner);
    let used = inner.min_rect();
    ui.advance_cursor_after_rect(Rect::from_min_max(
        used.min,
        egui::pos2(used.max.x.min(room.max.x), used.max.y),
    ));
    result
}

/// The Properties panel at the right, the same one in Cena and the Estúdio: they share
/// the width the person gives it, so none of them may widen it. `add` is laid out through
/// [`keep_width`]; a scroll area inside should wrap its own content in it too, or its bar ends
/// up past the panel's edge.
pub fn properties_panel<R>(
    ctx: &egui::Context,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let width = ctx.content_rect().width();
    let default = (width * 0.23).clamp(140., 290.);
    let range = 130.0..=(width * 0.32).clamp(140., 460.);
    held_panel(ctx, "properties", default, range, false, |range| {
        egui::SidePanel::right("properties")
            .default_width(default)
            .width_range(range)
            .resizable(true)
            .show(ctx, |ui| keep_width(ui, add))
    })
}

/// What [`held_panel`] keeps of a side panel: the width it goes back to.
#[derive(Clone, Copy)]
struct HeldWidth(f32);

/// Shows the side panel `id` through `show`, which gives it the same `default` and `range`, at
/// the width the person gave it. egui keeps the width a small window forces on a panel, so the
/// panels would stay narrow once the window is large again: here that width goes with what
/// forced it. A panel never dragged keeps the width it opened with or, with `follows`, always
/// has its `default` of now.
pub fn held_panel<R>(
    ctx: &egui::Context,
    id: &str,
    default: f32,
    range: std::ops::RangeInclusive<f32>,
    follows: bool,
    show: impl FnOnce(std::ops::RangeInclusive<f32>) -> egui::InnerResponse<R>,
) -> egui::InnerResponse<R> {
    let id = egui::Id::new(id);
    let key = id.with("held_width");
    // As egui reads it: the panel follows the pointer from the frame the drag starts.
    let dragged = ctx
        .read_response(id.with("__resize"))
        .is_some_and(|response| response.dragged());
    if !dragged {
        let held = ctx.data(|data| data.get_temp::<HeldWidth>(key));
        let HeldWidth(wanted) = held.unwrap_or(HeldWidth(default));
        if held.is_none() && !follows {
            ctx.data_mut(|data| data.insert_temp(key, HeldWidth(wanted)));
        }
        let width = wanted.min(*range.end()).max(*range.start());
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 0.));
        let state = egui::containers::panel::PanelState { rect };
        ctx.data_mut(|data| data.insert_persisted(id, state));
    }
    let shown = show(range);
    if dragged {
        let width = shown.response.rect.width();
        ctx.data_mut(|data| data.insert_temp(key, HeldWidth(width)));
    }
    shown
}

/// Gives the number field added next to `ui`, inside a menu, the box it has everywhere else,
/// `size` points large: the look of a menu leaves a field without one.
pub fn field_look(ui: &mut Ui, size: Vec2) {
    let usual = ui.ctx().style();
    ui.visuals_mut().widgets = usual.visuals.widgets.clone();
    ui.spacing_mut().button_padding = usual.spacing.button_padding;
    ui.spacing_mut().interact_size = size;
}

/// A line of a menu as high as a control from the start, so that a label before a field is
/// centred with it.
pub fn menu_line<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let height = std::mem::replace(&mut ui.spacing_mut().interact_size.y, theme::CONTROL_HEIGHT);
    let inner = ui.horizontal(add).inner;
    ui.spacing_mut().interact_size.y = height;
    inner
}

/// How wide a button with `text` is.
pub fn button_width(ui: &Ui, text: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let text = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    text.size().x + 2. * ui.spacing().button_padding.x
}

/// Two buttons `height` points high across the room `ui` has: side by side, or one over the
/// other where one of them does not fit in half of it.
pub fn button_pair(ui: &mut Ui, labels: [&str; 2], height: f32) -> [Response; 2] {
    let room = ui.available_width();
    let half = (room - ui.spacing().item_spacing.x) / 2.;
    let beside = labels.iter().all(|label| button_width(ui, label) <= half);
    let pair = |ui: &mut Ui, width: f32| {
        labels.map(|label| ui.add_sized([width, height], egui::Button::new(label)))
    };
    if beside {
        ui.horizontal(|ui| pair(ui, half)).inner
    } else {
        pair(ui, room)
    }
}

/// Two-column row: a fixed label column and the field filling the rest.
pub fn property_row<R>(ui: &mut Ui, label: &str, hint: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    property_row_with(ui, theme::LABEL_COLUMN, label, hint, add)
}

/// `property_row` with a label column of `column` points, shared by every row of a block.
pub fn property_row_with<R>(
    ui: &mut Ui,
    column: f32,
    label: &str,
    hint: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(theme::CONTROL_HEIGHT);
        let label_size = Vec2::new(column, theme::CONTROL_HEIGHT);
        let response = ui
            .allocate_ui_with_layout(label_size, Layout::left_to_right(Align::Center), |ui| {
                ui.set_width(column);
                ui.add(
                    egui::Label::new(RichText::new(label).size(12.).color(theme::TEXT_MUTED))
                        .truncate(),
                )
            })
            .inner;
        if !hint.is_empty() {
            response.on_hover_text(hint);
        }
        add(ui)
    })
    .inner
}

/// The least room [`property_row_wrap`] leaves a field beside its label; with less, the label
/// takes a line of its own over the field.
const WRAP_FIELD: f32 = 120.;

/// [`property_row_with`] whose label takes a second line where it is longer than the column,
/// instead of being cut short: for a narrow card whose fields need the room. In a panel too
/// narrow for a field beside the column, the label goes over the field, which then takes the
/// whole width.
pub fn property_row_wrap<R>(
    ui: &mut Ui,
    column: f32,
    label: &str,
    hint: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    if ui.available_width() - column - ui.spacing().item_spacing.x < WRAP_FIELD {
        let response = ui
            .add(egui::Label::new(RichText::new(label).size(12.).color(theme::TEXT_MUTED)).wrap());
        if !hint.is_empty() {
            response.on_hover_text(hint);
        }
        return ui
            .horizontal(|ui| {
                ui.set_min_height(theme::CONTROL_HEIGHT);
                add(ui)
            })
            .inner;
    }
    ui.horizontal(|ui| {
        ui.set_min_height(theme::CONTROL_HEIGHT);
        let label_size = Vec2::new(column, theme::CONTROL_HEIGHT);
        let response = ui
            .allocate_ui_with_layout(label_size, Layout::left_to_right(Align::Center), |ui| {
                ui.set_width(column);
                ui.add(
                    egui::Label::new(RichText::new(label).size(12.).color(theme::TEXT_MUTED))
                        .wrap(),
                )
            })
            .inner;
        if !hint.is_empty() {
            response.on_hover_text(hint);
        }
        add(ui)
    })
    .inner
}

/// `property_row_with` while the label fits the column and `width` points of field fit beside
/// it; otherwise the label takes its own line over the field, since a wider row would grow the
/// side panel. Returns whether the field sits beside the label.
pub fn property_row_fit(
    ui: &mut Ui,
    column: f32,
    label: &str,
    hint: &str,
    width: f32,
    add: impl FnOnce(&mut Ui),
) -> bool {
    let beside = label_column(ui, &[label]) <= column
        && ui.available_width() >= column + ui.spacing().item_spacing.x + width;
    if beside {
        property_row_with(ui, column, label, hint, add);
    } else {
        let response = ui.label(RichText::new(label).size(12.).color(theme::TEXT_MUTED));
        if !hint.is_empty() {
            response.on_hover_text(hint);
        }
        ui.horizontal(|ui| {
            ui.set_min_height(theme::CONTROL_HEIGHT);
            add(ui)
        });
    }
    beside
}

/// The space at each side of the value in an X/Y/Z field, less than a button's.
const FIELD_PADDING: f32 = 3.;
/// The least space at each side of a value for it to read as whole.
const FIELD_MIN_PADDING: f32 = 1.;
/// What each X/Y/Z field must show whole for the three to stand beside their label; where
/// they cannot, they take a line of their own under it.
const FIELD_SAMPLE: &str = "X -0.80";
/// The decimals an X/Y/Z field shows at most.
const FIELD_DECIMALS: usize = 3;
/// The space between the X/Y/Z fields.
const FIELD_GAP: f32 = 4.;
/// The width of the axis colour before each field.
const AXIS_STRIP: f32 = 2.;
const AXIS_PREFIXES: [&str; 3] = ["X ", "Y ", "Z "];

/// The width `text` takes in an X/Y/Z field, with the least space at its sides.
fn field_text_width(ui: &Ui, text: &str) -> f32 {
    let font = ui.style().drag_value_text_style.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
        .size()
        .x
        + 2. * FIELD_MIN_PADDING
}

/// What a `DragValue` of `speed` shows for `value` with at most `decimals` decimals, the way
/// egui writes it.
fn drag_value_text(ui: &Ui, value: f32, speed: f64, decimals: usize) -> String {
    let aim = f64::from(ui.input(|i| i.aim_radius()));
    let auto = ((aim / speed.abs()).log10().ceil().clamp(0., 15.) as usize).min(decimals);
    ui.style()
        .number_formatter
        .format(f64::from(value), auto..=decimals)
}

/// The width of each of three X/Y/Z fields sharing `room` points.
fn field_share(room: f32) -> f32 {
    ((room - 2. * FIELD_GAP) / 3.).max(12.)
}

/// X/Y/Z fields in one row, each marked with its axis colour, beside their label while each
/// field can show `X -0.80` whole and on a line under it otherwise. A value too long for its
/// field shows fewer decimals, and the whole value on hover. Returns the field responses.
pub fn vec3_fields(
    ui: &mut Ui,
    label: &str,
    hint: &str,
    values: &mut [f32; 3],
    speed: f64,
    nonzero: bool,
) -> [Response; 3] {
    let readable = field_text_width(ui, FIELD_SAMPLE);
    let mut responses = None;
    property_row_fit(
        ui,
        theme::LABEL_COLUMN,
        label,
        hint,
        3. * readable + 2. * FIELD_GAP,
        |ui| responses = Some(vec3_cells(ui, values, speed, nonzero)),
    );
    responses.expect("property_row_fit lays out the fields")
}

/// The three fields of [`vec3_fields`], sharing the width `ui` has left.
fn vec3_cells(ui: &mut Ui, values: &mut [f32; 3], speed: f64, nonzero: bool) -> [Response; 3] {
    ui.spacing_mut().item_spacing.x = FIELD_GAP;
    // Never wider than the column: a wider row would grow the side panel. Rounded down, since
    // three widths rounded up to the pixel grid add up to more than the row.
    let width = field_share(ui.available_width()).floor();
    let mut field = |axis: usize, value: &mut f32| {
        // Each field takes exactly its share; a field that grew to fit its value would widen
        // the row, and the side panel keeps the width its content took.
        let (_, rect) = ui.allocate_space(Vec2::new(width, theme::CONTROL_HEIGHT));
        let mut cell = ui.new_child(
            egui::UiBuilder::new().max_rect(rect).layout(
                Layout::left_to_right(Align::Center)
                    .with_main_justify(true)
                    .with_cross_justify(true),
            ),
        );
        // Only a value too long even with no decimals is cut at the field's edge.
        cell.shrink_clip_rect(rect);
        let prefix = AXIS_PREFIXES[axis];
        let full = drag_value_text(&cell, *value, speed, FIELD_DECIMALS);
        // While typing, the field holds the whole value.
        let id = cell.next_auto_id();
        let editing = cell.memory(|m| m.has_focus(id));
        let decimals = if editing {
            FIELD_DECIMALS
        } else {
            (0..=FIELD_DECIMALS)
                .rev()
                .find(|d| {
                    let text = drag_value_text(&cell, *value, speed, *d);
                    field_text_width(&cell, &format!("{prefix}{text}")) <= width
                })
                .unwrap_or(0)
        };
        let shown = drag_value_text(&cell, *value, speed, decimals);
        let text = field_text_width(&cell, &format!("{prefix}{shown}")) - 2. * FIELD_MIN_PADDING;
        let spacing = cell.spacing_mut();
        spacing.button_padding.x = ((width - text) / 2.).clamp(0., FIELD_PADDING);
        spacing.interact_size.x = spacing.interact_size.x.min(width);
        let mut drag = egui::DragValue::new(value)
            .speed(speed)
            .prefix(prefix)
            .max_decimals(FIELD_DECIMALS);
        if decimals < FIELD_DECIMALS {
            let formatter = cell.style().number_formatter.clone();
            drag = drag.custom_formatter(move |v, range| {
                formatter.format(v, (*range.start()).min(decimals)..=decimals)
            });
        }
        let mut response = cell.add(drag);
        if shown != full {
            response = response.on_hover_text(format!("{prefix}{full}"));
        }
        // In the gap before the field, so a value that fills it never touches the strip.
        let corner = rect.left_top() - Vec2::new(AXIS_STRIP + 1., 0.);
        let strip = Rect::from_min_size(corner, Vec2::new(AXIS_STRIP, rect.height()));
        ui.painter().rect_filled(strip, 1., theme::AXES[axis]);
        if nonzero && value.abs() < 0.0001 {
            *value = 0.0001;
        }
        response
    };
    let [x, y, z] = values;
    [field(0, x), field(1, y), field(2, z)]
}

/// X/Y/Z fields in one row. Returns whether any value changed.
pub fn vec3_row(
    ui: &mut Ui,
    label: &str,
    hint: &str,
    values: &mut [f32; 3],
    speed: f64,
    nonzero: bool,
) -> bool {
    vec3_fields(ui, label, hint, values, speed, nonzero)
        .iter()
        .any(Response::changed)
}

/// Number field filling the field column, with the unit after the value.
pub fn number_row<N: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    hint: &str,
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
    speed: f64,
    unit: &str,
) -> Response {
    property_row(ui, label, hint, |ui| {
        ui.add_sized(
            [ui.available_width(), theme::CONTROL_HEIGHT],
            egui::DragValue::new(value)
                .range(range)
                .speed(speed)
                .suffix(unit),
        )
    })
}

/// On/off setting with its switch in the field column.
pub fn toggle_row(ui: &mut Ui, label: &str, hint: &str, value: &mut bool) -> Response {
    property_row(ui, label, hint, |ui| toggle(ui, value, label))
}

/// Drop-down filling the field column.
pub fn combo_row<R>(
    ui: &mut Ui,
    label: &str,
    hint: &str,
    id_salt: impl Hash,
    selected: &str,
    options: impl FnOnce(&mut Ui) -> R,
) {
    property_row(ui, label, hint, |ui| {
        combo(ui, id_salt, selected, ui.available_width(), options)
    });
}

/// Drop-down whose whole button, arrow included, is `width` wide.
pub fn combo<R>(
    ui: &mut Ui,
    id_salt: impl Hash,
    selected: &str,
    width: f32,
    options: impl FnOnce(&mut Ui) -> R,
) {
    egui::ComboBox::from_id_salt(id_salt)
        .width(combo_inner_width(ui, width))
        .selected_text(selected)
        .truncate()
        .show_ui(ui, options);
}

/// Inner width for a ComboBox whose button, arrow included, spans `outer` points.
pub fn combo_inner_width(ui: &Ui, outer: f32) -> f32 {
    let padding = 2. * ui.spacing().button_padding.x + ui.spacing().icon_width + 4.;
    (outer - padding).max(24.)
}

/// Collapsible group inside a card, closed until opened; remembered per `id_salt`.
pub fn sub_section(ui: &mut Ui, id_salt: impl Hash, title: &str, body: impl FnOnce(&mut Ui)) {
    let id = ui.make_persistent_id(id_salt);
    let mut state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    let open = state.is_open();
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, open, title)
    });
    let color = if response.hovered() {
        theme::TEXT
    } else {
        theme::TEXT_MUTED
    };
    icons::paint(
        ui,
        Rect::from_center_size(
            egui::pos2(rect.left() + 8., rect.center().y),
            Vec2::splat(12.),
        ),
        if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        },
        color,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 20., rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(12.5),
        color,
    );
    if response.clicked() {
        state.set_open(!open);
    }
    if state.is_open() {
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 8,
                right: 0,
                top: 0,
                bottom: 4,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                body(ui)
            });
    }
    state.store(ui.ctx());
}

/// Muted explanatory text for empty states and short hints.
pub fn hint(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(12.).color(theme::TEXT_MUTED)).wrap());
}

/// Title row of a dialog with its close button; true when the button was clicked. A title too
/// long for the room beside the button is cut short, and shows whole when pointed at.
pub fn dialog_header(ui: &mut Ui, title: &str) -> bool {
    let title = RichText::new(title)
        .font(theme::medium(15.))
        .color(theme::TEXT);
    let (_, close) = egui::containers::Sides::new()
        .height(26.)
        .shrink_left()
        .truncate()
        .show(
            ui,
            |ui| ui.with_layout(Layout::left_to_right(Align::Min), |ui| ui.label(title)),
            |ui| icons::small(ui, Icon::Close, "Fechar", 26.).clicked(),
        );
    ui.add_space(8.);
    close
}

/// Small muted caption above a dialog field.
pub fn field_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.).color(theme::TEXT_MUTED));
}

/// Bottom row of a dialog: `add` lays out the buttons from the right edge, so the main
/// action goes first.
pub fn dialog_footer<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(12.);
    let row = Vec2::new(ui.available_width(), 30.);
    ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), add)
        .inner
}

/// Accent button for the main action of a dialog or block.
pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).color(Color32::WHITE))
            .fill(theme::ACCENT)
            .min_size(Vec2::new(0., 28.)),
    )
}

/// Framed neutral button, such as Cancelar.
pub fn secondary_button(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> Response {
    ui.add(
        egui::Button::new(text)
            .fill(theme::BG_RAISED)
            .stroke(Stroke::new(1., theme::BORDER))
            .min_size(Vec2::new(0., 28.)),
    )
}

/// Destructive action. `filled` paints it red; otherwise only the text is red, for a
/// button that sits away from the main action.
pub fn danger_button(ui: &mut Ui, text: &str, filled: bool) -> Response {
    let button = if filled {
        egui::Button::new(RichText::new(text).color(Color32::WHITE))
            .fill(Color32::from_rgb(182, 75, 75))
    } else {
        egui::Button::new(RichText::new(text).color(theme::ERROR)).frame(false)
    };
    ui.add(button.min_size(Vec2::new(0., 28.)))
}

/// Tinted box with a short message inside a dialog or block.
pub fn callout(ui: &mut Ui, warning: bool, text: &str) {
    let (fill, stroke, color) = if warning {
        (
            Color32::from_rgb(46, 39, 24),
            Color32::from_rgb(74, 61, 34),
            Color32::from_rgb(232, 210, 160),
        )
    } else {
        (theme::BG_PANEL, theme::CARD_BORDER, theme::TEXT_MUTED)
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1., stroke))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).size(12.).color(color)).wrap());
        });
}

/// Aplicar and Cancelar of a card in preview, with their keys, at the right of a row that has
/// `extra`, `extra_width` points wide, at its left. Where they do not fit the keys go into the
/// hover texts, then `extra` takes a line over the buttons, and last each button takes a line of
/// its own. Answers the two buttons.
pub fn apply_cancel(
    ui: &mut Ui,
    can_apply: bool,
    extra_width: f32,
    extra: impl FnOnce(&mut Ui),
) -> [Response; 2] {
    let labels = [("Aplicar", "Enter"), ("Cancelar", "Esc")];
    let gap = ui.spacing().item_spacing.x;
    let keys: f32 = labels
        .iter()
        // The space egui leaves between the name and the key, at each side of what grows there.
        .map(|(label, key)| {
            button_width(ui, &format!("{label}{key}")) + 2. * ui.spacing().icon_spacing
        })
        .sum();
    let names: f32 = labels
        .iter()
        .map(|(label, _)| button_width(ui, label))
        .sum();
    let room = ui.available_width();
    let beside = if extra_width > 0. {
        extra_width + gap
    } else {
        0.
    };
    let shown = keys + gap + beside <= room;
    let mut extra = Some(extra);
    if names + gap + beside > room
        && let Some(extra) = extra.take()
    {
        ui.horizontal(extra);
    }
    let button = |index: usize| {
        let (label, key) = labels[index];
        let mut button = if index == 0 {
            egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(theme::ACCENT)
        } else {
            egui::Button::new(label)
        };
        if shown {
            let key = RichText::new(key);
            button = button.shortcut_text(if index == 0 {
                key.color(Color32::from_rgb(214, 228, 245))
            } else {
                key
            });
        }
        button
    };
    let row = Vec2::new(room, theme::CONTROL_HEIGHT + 4.);
    let pair = if names + gap <= room {
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            let pair = [
                ui.add_enabled(can_apply, button(0)),
                ui.add_enabled(true, button(1)),
            ];
            if let Some(extra) = extra {
                ui.with_layout(Layout::left_to_right(Align::Center), extra);
            }
            pair
        })
        .inner
    } else {
        [(0, can_apply), (1, true)].map(|(index, enabled)| {
            let size = Vec2::new(room, theme::CONTROL_HEIGHT);
            ui.add_enabled(enabled, button(index).min_size(size))
        })
    };
    if shown {
        return pair;
    }
    let [apply, cancel] = pair;
    [apply.on_hover_text("Enter"), cancel.on_hover_text("Esc")]
}

/// Cancelar/Aplicar row that closes a block with an operation in preview.
/// Returns Some(true) to apply and Some(false) to cancel.
pub fn preview_footer(
    ui: &mut Ui,
    can_apply: bool,
    disabled_hint: &str,
    extra_width: f32,
    extra: impl FnOnce(&mut Ui),
) -> Option<bool> {
    ui.add_space(4.);
    ui.separator();
    let [apply, cancel] = apply_cancel(ui, can_apply, extra_width, extra);
    if apply.on_disabled_hover_text(disabled_hint).clicked() {
        Some(true)
    } else {
        cancel.clicked().then_some(false)
    }
}

/// One place that still uses something being deleted: an icon, the object's name and,
/// at the right, where it is and how it uses it.
pub fn reference_row(ui: &mut Ui, icon: Icon, object: &str, detail: &str) {
    egui::Frame::new()
        .fill(theme::BG_PANEL)
        .corner_radius(5)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.), Sense::hover());
                icons::paint(ui, rect, icon, theme::ACCENT_BRIGHT);
                ui.label(RichText::new(object).size(12.5).color(theme::TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(detail).size(12.).color(theme::TEXT_MUTED))
                            .truncate(),
                    );
                });
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn the_columns_are_equal_and_fill_the_track() {
        let track = Rect::from_min_size(pos2(10., 20.), Vec2::new(254., 28.));
        let cells = column_rects(track, 2);
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[0].width(), cells[1].width());
        assert_eq!(cells[0].left(), track.left() + COLUMN_INSET);
        assert_eq!(cells[1].right(), track.right() - COLUMN_INSET);
        assert_eq!(cells[1].left() - cells[0].right(), COLUMN_INSET);
        assert!(cells.iter().all(|c| c.height() == theme::CONTROL_HEIGHT));
    }

    /// Runs `card` in the Properties panel of a fresh context, on a window `screen` points big
    /// (1000 points across is a 1600-pixel window at 160%), for a few frames. Answers the
    /// panel's width each frame and the text the last frame painted, with where.
    fn in_properties_panel(
        screen: Vec2,
        mut card: impl FnMut(&mut Ui),
    ) -> (Vec<f32>, Vec<(String, Rect)>) {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut widths = Vec::new();
        let mut texts = Vec::new();
        for _ in 0..12 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), screen)),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                let panel = properties_panel(ctx, |ui| {
                    panel_header(ui, "Propriedades", |_| {});
                    egui::ScrollArea::vertical().show(ui, |ui| keep_width(ui, &mut card));
                });
                widths.push(panel.response.rect.width());
            });
            texts = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.job.text.clone(),
                        text.galley.rect.translate(text.pos.to_vec2()),
                    )),
                    _ => None,
                })
                .collect();
        }
        (widths, texts)
    }

    /// The windows of the captures, fresh: 1600 and 920 pixels at 100%, 1600 at 160%, and
    /// narrower ones whose panel takes its least default width.
    const SCREENS: [Vec2; 5] = [
        Vec2::new(1600., 900.),
        Vec2::new(920., 600.),
        Vec2::new(1000., 562.5),
        Vec2::new(700., 500.),
        Vec2::new(560., 400.),
    ];

    #[test]
    fn xyz_values_fit_their_fields_at_every_panel_width() {
        let poses = [[-0.8, 1., 0.], [26.613, -12.345, 0.], [-10.25, 3.5, 100.]];
        for screen in SCREENS {
            for pose in poses {
                let mut fields = Vec::new();
                let (widths, _) = in_properties_panel(screen, |ui| {
                    panel_card(ui, Icon::Keyframe, "Quadro", "0.40 s", true, |ui| {
                        let edge = ui.max_rect().right();
                        let mut values = pose;
                        let responses = vec3_fields(ui, "Posição", "", &mut values, 0.01, false);
                        fields = responses.iter().map(|r| r.rect).collect::<Vec<_>>();
                        fields.push(Rect::from_min_max(pos2(edge, 0.), pos2(edge, 0.)));
                    });
                });
                assert!(
                    widths.iter().all(|w| (w - widths[0]).abs() < 0.01),
                    "{pose:?} at {screen:?}: {widths:?}"
                );
                // A field whose value is cut grows past its share, into the next one or past
                // the card's edge.
                for pair in fields.windows(2) {
                    assert!(
                        pair[0].right() <= pair[1].left() + 0.01,
                        "{pose:?} at {screen:?}: {fields:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_short_field_shows_fewer_decimals_and_the_whole_value_on_hover() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let whole = drag_value_text(ui, 26.613, 0.01, FIELD_DECIMALS);
                assert_eq!(whole, "26.613");
                assert_eq!(drag_value_text(ui, 26.613, 0.01, 2), "26.61");
                assert_eq!(drag_value_text(ui, -0.8, 0.01, FIELD_DECIMALS), "-0.80");
                // `X -0.80` fits the default panel's field column beside the label.
                let share = field_share(290. - 16. - 18. - theme::LABEL_COLUMN - 6.);
                assert!(field_text_width(ui, FIELD_SAMPLE) <= share);
            });
        });
    }

    #[test]
    fn a_wide_row_in_cena_or_logica_leaves_the_shared_panel_width_alone() {
        // The object header of an Interface do jogo in a 2D scene: wider than the default
        // panel of a 920-pixel window.
        let (widths, _) = in_properties_panel(Vec2::new(920., 600.), |ui| {
            ui.horizontal(|ui| {
                ui.add_space(34.);
                ui.label("Interface do jogo");
                ui.label("· Camada");
                ui.add(egui::DragValue::new(&mut 3));
            });
        });
        assert!((widths[0] - 920. * 0.23).abs() < 0.5, "{widths:?}");
        assert!(
            widths.iter().all(|w| (w - widths[0]).abs() < 0.01),
            "{widths:?}"
        );
    }

    #[test]
    fn interpolation_choices_never_stick_out_of_a_narrow_card() {
        const ITEMS: [(u8, &str); 3] = [(0, "Linear"), (1, "Manter"), (2, "Suave")];
        for screen in SCREENS {
            let mut inside = true;
            let _ = in_properties_panel(screen, |ui| {
                panel_card(ui, Icon::Keyframe, "Quadro", "", true, |ui| {
                    let edge = ui.max_rect().right();
                    let mut chosen = 2;
                    segmented_fit(ui, &mut chosen, &ITEMS);
                    inside &= ui.min_rect().right() <= edge + 0.01;
                });
            });
            assert!(inside, "at {screen:?}");
        }
    }

    #[test]
    fn a_card_title_is_cut_before_its_trailing_text() {
        for screen in SCREENS {
            for (title, trailing) in [
                ("Pose provisória", "0.25 s"),
                ("4 quadros", "0.50 – 1.00 s"),
            ] {
                let (_, texts) = in_properties_panel(screen, |ui| {
                    panel_card(ui, Icon::Keyframe, title, trailing, true, |_| {});
                });
                let at = |text: &str| {
                    texts
                        .iter()
                        .find(|(t, _)| t == text)
                        .map(|(_, rect)| *rect)
                        .unwrap_or_else(|| panic!("{text} not painted at {screen:?}"))
                };
                let (title_at, trailing_at) = (at(title), at(trailing));
                assert!(
                    title_at.right() <= trailing_at.left(),
                    "{title} over {trailing} at {screen:?}: {title_at:?} {trailing_at:?}"
                );
            }
        }
    }

    #[test]
    fn a_held_key_counts_once() {
        let ctx = egui::Context::default();
        // egui itself tells a repeat, by the key being down already.
        let frame = |key, pressed| {
            let event = egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            let input = egui::RawInput {
                events: vec![event],
                ..Default::default()
            };
            let mut once = false;
            let _ = ctx.run(input, |ctx| {
                once = ctx.input(|i| pressed_once(i, egui::Key::Space));
            });
            once
        };
        assert!(frame(egui::Key::Space, true));
        assert!(!frame(egui::Key::Space, true), "the repeat");
        assert!(!frame(egui::Key::Space, false), "the release");
        assert!(frame(egui::Key::Space, true), "pressed again");
        assert!(!frame(egui::Key::Enter, true), "another key");
    }

    /// In a narrow panel the buttons of a card in preview, and two buttons side by side, keep
    /// whole inside the card: their keys go, and then they take a line each.
    #[test]
    fn the_buttons_of_a_card_fit_every_panel_width() {
        let [mut keys, mut lines] = [0, 0];
        for screen in SCREENS.into_iter().chain([Vec2::new(400., 400.)]) {
            for extra in [0., 26.] {
                let mut inside = Rect::NOTHING;
                let (_, texts) = in_properties_panel(screen, |ui| {
                    panel_card(ui, Icon::Curve, "Desenhar curva", "", true, |ui| {
                        inside = ui.max_rect();
                        let frame = |ui: &mut Ui| {
                            if extra > 0. {
                                icons::small(ui, Icon::Frame, "Enquadrar curva", extra);
                            }
                        };
                        preview_footer(ui, true, "", extra, frame);
                        button_pair(ui, ["Exportar PNG", "Substituir…"], 26.);
                        let used = ui.min_rect().width();
                        assert!(
                            used <= inside.width() + 1.,
                            "{screen:?} {extra}: {used} {inside:?}"
                        );
                    });
                });
                let find = |wanted: &str| {
                    let mut texts = texts.iter();
                    let found = texts.find(|(text, _)| text.starts_with(wanted));
                    let (_, rect) = found.unwrap_or_else(|| panic!("{wanted} at {screen:?}"));
                    let across = inside.x_range();
                    let whole = across.contains(rect.left()) && across.contains(rect.right());
                    assert!(whole, "{wanted} at {screen:?}: {rect:?} {inside:?}");
                    *rect
                };
                let [apply, cancel] = ["Aplicar", "Cancelar"].map(find);
                let [export, replace] = ["Exportar PNG", "Substituir…"].map(find);
                assert!(!apply.intersects(cancel) && !export.intersects(replace));
                keys += usize::from(texts.iter().any(|(text, _)| text == "Enter"));
                lines += usize::from(apply.bottom() <= cancel.top());
                if screen.x == 1600. {
                    assert!(texts.iter().any(|(text, _)| text == "Esc"), "{texts:?}");
                    assert_eq!(export.top(), replace.top());
                }
            }
        }
        assert!(keys > 0 && lines > 0, "{keys} {lines}");
    }

    /// The colour of each axis stands before its field, clear of the longest values and inside
    /// the card.
    #[test]
    fn the_axis_colours_never_touch_the_values() {
        for screen in SCREENS {
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            let mut card = Rect::NOTHING;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), screen)),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                properties_panel(ctx, |ui| {
                    card = ui.max_rect();
                    panel_card(ui, Icon::Keyframe, "Quadro", "", true, |ui| {
                        let mut values = [53.23, -0.16, -43.3];
                        vec3_fields(ui, "Rotação", "", &mut values, 0.01, false);
                    });
                });
            });
            let shapes = output.shapes.iter().map(|clipped| &clipped.shape);
            let strips: Vec<Rect> = shapes
                .clone()
                .filter_map(|shape| match shape {
                    egui::Shape::Rect(rect) if theme::AXES.contains(&rect.fill) => Some(rect.rect),
                    _ => None,
                })
                .collect();
            assert_eq!(strips.len(), 3, "{screen:?}");
            for strip in strips {
                assert!(strip.left() > card.left(), "{screen:?} {strip:?}");
                for shape in shapes.clone() {
                    if let egui::Shape::Text(text) = shape {
                        let text = text.visual_bounding_rect();
                        assert!(!text.intersects(strip), "{screen:?} {text:?} {strip:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_status_line_has_a_dot_only_before_a_hint() {
        for (hint, dots) in [("", 1), ("Ctrl+Z desfaz", 2)] {
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let area = Rect::from_min_size(pos2(0., 0.), Vec2::new(600., 300.));
                    viewport_chip(ui, area, theme::SUCCESS, "Pronto.", hint);
                });
            });
            let circles = output
                .shapes
                .iter()
                .filter(|clipped| matches!(clipped.shape, egui::Shape::Circle(_)));
            assert_eq!(circles.count(), dots, "{hint:?}");
        }
    }
}
