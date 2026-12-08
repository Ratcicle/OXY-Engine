//! The two colours of the brush and the project's palette: the button of the options row and
//! the popup it opens.
use super::paint_swatch;
use crate::app::Editor;
use crate::{icons, theme, widgets};
use egui::{Color32, Pos2, Rect, RichText, Sense, Ui, Vec2};
use oxy_core::{
    command::{self, Command},
    painting::palette,
};

/// The QA name of the button that opens the popup, kept from the single colour it once showed.
pub(crate) const BUTTON: &str = "Cor do pincel";
pub(crate) const TRANSPARENT: &str = "Transparente";
pub(crate) const ADD: &str = "+ Cor atual";
pub(crate) const GENERATE: &str = "Gerar da textura";
pub(crate) const SWAP: &str = "Trocar";
pub(crate) const EMPTY: &str = "Sem cores ainda.";
pub(crate) const HINT: &str =
    "Clique escolhe a cor, clique direito a segunda. Arraste para fora para tirar da paleta.";

/// How many colours Gerar da textura proposes: four rows of the palette.
pub(crate) const GENERATED: usize = 32;
/// Swatches in a row of the palette, their side and the space between them.
const COLUMNS: usize = 8;
const SWATCH: f32 = 31.;
const SWATCH_GAP: f32 = 5.;
/// Width of what the popup shows: a row of the palette, which is also what the number fields of
/// the picker ask for with the longest values.
const WIDTH: f32 = COLUMNS as f32 * SWATCH + (COLUMNS as f32 - 1.) * SWATCH_GAP;
/// Rows of the palette shown before it scrolls.
const ROWS: f32 = 5.;

/// A colour as the interface writes it.
pub(crate) fn name(color: [u8; 4]) -> String {
    if color[3] == 0 {
        TRANSPARENT.to_owned()
    } else {
        palette::to_hex(color)
    }
}

/// What the popup asks of the project's palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaletteEdit {
    /// The current colour goes to the end.
    Add([u8; 4]),
    /// The colour at this place leaves.
    Remove(usize),
    /// The most used colours of the texture take the place of the palette.
    Generate,
}

/// Why `color` cannot go into `palette`, when it cannot.
pub(crate) fn why_not_add(palette: &[[u8; 4]], color: [u8; 4]) -> Option<&'static str> {
    if color[3] == 0 {
        Some("A cor transparente não entra na paleta: ela já tem o quadro Transparente.")
    } else if palette.contains(&color) {
        Some("Esta cor já está na paleta.")
    } else if palette.len() >= palette::MAX_COLORS {
        Some("A paleta está cheia: tire uma cor antes de guardar outra.")
    } else {
        None
    }
}

/// The palette after `edit`; `generated` gives the colours of the texture for
/// [`PaletteEdit::Generate`].
pub(crate) fn edited(
    palette: &[[u8; 4]],
    edit: PaletteEdit,
    generated: impl FnOnce() -> Result<Vec<[u8; 4]>, String>,
) -> Result<Vec<[u8; 4]>, String> {
    let mut colors = palette.to_vec();
    match edit {
        PaletteEdit::Add(color) => {
            if let Some(why) = why_not_add(palette, color) {
                return Err(why.into());
            }
            colors.push(color);
        }
        PaletteEdit::Remove(index) => {
            if index >= colors.len() {
                return Err("Esta cor já saiu da paleta.".into());
            }
            colors.remove(index);
        }
        PaletteEdit::Generate => colors = generated()?,
    }
    Ok(colors)
}

/// The project command that leaves the palette as `colors`.
pub(crate) fn set_palette(colors: &[[u8; 4]]) -> Command {
    Command::SetPalette {
        colors: colors.iter().map(|color| palette::to_hex(*color)).collect(),
    }
}

/// Two overlapping squares in `area`: the colour over the second one.
fn squares(ui: &Ui, area: Rect, color: [u8; 4], second: [u8; 4]) {
    let side = (area.height() * 0.72).round();
    let back = Rect::from_min_size(area.max - Vec2::splat(side), Vec2::splat(side));
    let front = Rect::from_min_size(area.min, Vec2::splat(side));
    let painter = ui.painter();
    paint_swatch(painter, back, second, false);
    // A dark edge keeps the two apart when their colours are close.
    painter.rect_filled(front.expand(1.), 5., theme::BG_PANEL);
    paint_swatch(painter, front, color, false);
    painter.rect_stroke(
        front,
        4.,
        egui::Stroke::new(1., theme::TEXT),
        egui::StrokeKind::Inside,
    );
}

/// The button of the options row: the two colours and, with `named`, the colour's name. As
/// wide as [`button_width`] says.
pub(crate) fn button(ui: &mut Ui, color: [u8; 4], second: [u8; 4], named: bool) -> egui::Response {
    let text = name(color);
    let font = egui::FontId::monospace(12.);
    let size = Vec2::new(button_width(ui, color, named), theme::CONTROL_HEIGHT + 2.);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    icons::register_qa(ui, BUTTON, rect);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), BUTTON)
    });
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    if response.hovered() || open {
        ui.painter()
            .rect_filled(rect, 5., ui.style().interact(&response).weak_bg_fill);
    }
    let area = Rect::from_min_size(
        egui::pos2(rect.left() + 6., rect.center().y - 11.),
        Vec2::new(26., 22.),
    );
    squares(ui, area, color, second);
    if named {
        ui.painter().text(
            egui::pos2(area.right() + 8., rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            font,
            theme::TEXT,
        );
    }
    response.on_hover_text("Cor e segunda cor do pincel, com a paleta do projeto. X troca as duas.")
}

/// How wide [`button`] is for `color`, with its name or as the two squares alone.
pub(crate) fn button_width(ui: &Ui, color: [u8; 4], named: bool) -> f32 {
    if !named {
        return 6. + 26. + 6.;
    }
    let text = ui
        .painter()
        .layout_no_wrap(name(color), egui::FontId::monospace(12.), Color32::WHITE)
        .size()
        .x;
    6. + 26. + 8. + text + 6.
}

/// What the popup changed besides the two colours it was given.
#[derive(Default)]
pub(crate) struct PopupOutput {
    pub(crate) edit: Option<PaletteEdit>,
}

/// The popup of the two colours: the squares and their names, Trocar, the picker of the current
/// colour and the project's palette.
pub(crate) fn popup(
    ui: &mut Ui,
    color: &mut [u8; 4],
    second: &mut [u8; 4],
    palette: &[[u8; 4]],
    texture: bool,
) -> PopupOutput {
    let mut output = PopupOutput::default();
    ui.set_width(WIDTH);
    ui.horizontal(|ui| {
        let (area, _) = ui.allocate_exact_size(Vec2::new(44., 36.), Sense::hover());
        squares(ui, area, *color, *second);
        let shown = [("Cor", *color), ("Segunda", *second)];
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let swap = ui.add(
                egui::Button::new(SWAP)
                    .shortcut_text(RichText::new("X").color(theme::TEXT_MUTED))
                    .fill(theme::BG_HEADER),
            );
            icons::register_qa(ui, SWAP, swap.rect);
            if swap
                .on_hover_text("Troca a cor com a segunda cor (X).")
                .clicked()
            {
                std::mem::swap(color, second);
            }
            // The names take what is left between the squares and the button, cut short when
            // it is not enough.
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                ui.add_space(2.);
                for (label, value) in shown {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(label).size(12.5).color(theme::TEXT_MUTED));
                        ui.add(
                            egui::Label::new(
                                RichText::new(name(value))
                                    .font(egui::FontId::monospace(12.))
                                    .color(theme::TEXT),
                            )
                            .truncate(),
                        );
                    });
                }
            });
        });
    });
    ui.add_space(4.);
    let [r, g, b, a] = *color;
    let mut picked = Color32::from_rgba_unmultiplied(r, g, b, a);
    if egui::color_picker::color_picker_color32(
        ui,
        &mut picked,
        egui::color_picker::Alpha::OnlyBlend,
    ) {
        *color = picked.to_srgba_unmultiplied();
    }
    ui.add_space(6.);
    ui.horizontal(|ui| {
        widgets::menu_label(ui, "Paleta do projeto");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let small = |text: &str| egui::Button::new(RichText::new(text).size(12.));
            let generate = ui
                .add_enabled(texture, small(GENERATE))
                .on_hover_text(
                    "Troca a paleta pelas cores opacas mais usadas da textura. Ctrl+Z desfaz.",
                )
                .on_disabled_hover_text("Aplique ou crie uma textura primeiro.");
            icons::register_qa(ui, GENERATE, generate.rect);
            if generate.clicked() {
                output.edit = Some(PaletteEdit::Generate);
            }
            let refused = why_not_add(palette, *color);
            let add = ui
                .add_enabled(refused.is_none(), small(ADD))
                .on_hover_text("Guarda a cor atual na paleta do projeto.")
                .on_disabled_hover_text(refused.unwrap_or_default());
            icons::register_qa(ui, ADD, add.rect);
            if add.clicked() {
                output.edit = Some(PaletteEdit::Add(*color));
            }
        });
    });
    ui.add_space(2.);
    let mut dropped = None;
    // As wide as the popup whatever it holds: a colour let go beside the last one of a short row
    // is still in the palette.
    let grid = egui::ScrollArea::vertical()
        .id_salt("paint_palette")
        .auto_shrink([false, true])
        .max_height(ROWS * (SWATCH + SWATCH_GAP))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(SWATCH_GAP);
            // The fixed square for erasing comes last, after the colours the project keeps.
            let squares = palette.len() + 1;
            for row in 0..squares.div_ceil(COLUMNS) {
                ui.horizontal(|ui| {
                    for index in row * COLUMNS..squares.min((row + 1) * COLUMNS) {
                        let kept = palette.get(index).copied();
                        let shown = kept.unwrap_or([0; 4]);
                        let label = name(shown);
                        let sense = if kept.is_some() {
                            Sense::click_and_drag()
                        } else {
                            Sense::click()
                        };
                        let (rect, response) = ui.allocate_exact_size(Vec2::splat(SWATCH), sense);
                        icons::register_qa(ui, &label, rect);
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                ui.is_enabled(),
                                &label,
                            )
                        });
                        let dragged = response.dragged();
                        if dragged {
                            // The colour follows the pointer, and its place shows it left.
                            ui.painter().rect_stroke(
                                rect,
                                4.,
                                egui::Stroke::new(1., theme::BORDER),
                                egui::StrokeKind::Inside,
                            );
                            if let Some(pointer) = response.interact_pointer_pos() {
                                let layer = egui::LayerId::new(
                                    egui::Order::Tooltip,
                                    ui.id().with("palette_drag"),
                                );
                                paint_swatch(
                                    &ui.ctx().layer_painter(layer),
                                    Rect::from_center_size(pointer, rect.size()),
                                    shown,
                                    true,
                                );
                            }
                        } else {
                            paint_swatch(
                                ui.painter(),
                                rect,
                                shown,
                                response.hovered() || *color == shown,
                            );
                        }
                        if response.drag_stopped()
                            && let Some(at) = ui.input(|i| i.pointer.interact_pos())
                        {
                            dropped = Some((index, at));
                        }
                        if response.clicked() {
                            *color = shown;
                        }
                        if response.secondary_clicked() {
                            *second = shown;
                        }
                        if !dragged {
                            response.on_hover_text(label);
                        }
                    }
                });
            }
        });
    if palette.is_empty() {
        widgets::hint(ui, EMPTY);
    }
    ui.add_space(2.);
    ui.add(egui::Label::new(RichText::new(HINT).size(12.).color(theme::PALETTE_NOTE)).wrap());
    if let Some((index, at)) = dropped
        && dropped_out(grid.inner_rect, at)
    {
        output.edit = Some(PaletteEdit::Remove(index));
    }
    output
}

/// Whether a colour let go at `at` left a palette drawn in `grid`: outside it and the little
/// around it that keeps a colour through a short slip.
fn dropped_out(grid: Rect, at: Pos2) -> bool {
    !grid.expand(SWATCH_GAP).contains(at)
}

impl Editor {
    /// The button of the two colours on the options row, and its popup.
    pub(super) fn paint_colors(&mut self, ui: &mut Ui, named: bool) {
        let response = button(ui, self.studio.color, self.studio.second, named);
        let texture = self.texture_id().is_some();
        let below = ui.ctx().content_rect().bottom() - response.rect.bottom() - 28.;
        let mut edit = None;
        egui::Popup::from_toggle_button_response(&response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                // The popup remembers its height, and the scroll area keeps to what it is
                // given: a line more than before would be cut.
                let height = below.max(160.);
                ui.set_max_height(height);
                egui::ScrollArea::vertical()
                    .id_salt("paint_colors")
                    .max_height(height)
                    .show(ui, |ui| {
                        edit = popup(
                            ui,
                            &mut self.studio.color,
                            &mut self.studio.second,
                            &self.state.project.palette,
                            texture,
                        )
                        .edit;
                    });
            });
        if let Some(edit) = edit {
            self.edit_palette(edit);
        }
    }
    /// Changes the project's palette by its command, as one step of the undo. A change that is
    /// refused says why and leaves the palette as it was.
    pub(crate) fn edit_palette(&mut self, edit: PaletteEdit) -> bool {
        let generated = || {
            let id = self
                .texture_id()
                .ok_or("Aplique ou crie uma textura primeiro.")?;
            let image = self
                .shown_image(&id)
                .ok_or("Não foi possível ler os pixels desta textura.")?;
            palette::from_image(image, GENERATED)
        };
        let colors = match edited(&self.state.project.palette, edit, generated) {
            Ok(colors) => colors,
            Err(error) => {
                self.warn(error);
                return false;
            }
        };
        let command = set_palette(&colors);
        let applied = self.own_step(command.label(), |editor| {
            command::apply(
                &mut editor.state.project,
                &editor.scene_id,
                std::slice::from_ref(&command),
            )
            .map(|_| ())
            .map_err(|error| format!("{}.", error.message.trim_end().trim_end_matches('.')))
        });
        if let Err(error) = &applied {
            self.warn(error.clone());
        }
        applied.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::{document::Project, painting::PaintImage};

    const RED: [u8; 4] = [198, 82, 63, 255];
    const CREAM: [u8; 4] = [233, 228, 212, 255];
    const GLASS: [u8; 4] = [0, 128, 255, 128];

    #[test]
    fn a_colour_is_written_as_hex_and_the_empty_one_by_name() {
        assert_eq!(name(RED), "#C6523F");
        assert_eq!(name(GLASS), "#0080FF80");
        assert_eq!(name([0; 4]), "Transparente");
        // Only the alpha says a colour is empty.
        assert_eq!(name([9, 9, 9, 0]), "Transparente");
    }

    #[test]
    fn the_palette_takes_each_colour_once_and_never_the_empty_one() {
        let none = || -> Result<Vec<[u8; 4]>, String> { panic!("not asked for") };
        let palette = edited(&[], PaletteEdit::Add(RED), none).unwrap();
        let palette = edited(&palette, PaletteEdit::Add(GLASS), none).unwrap();
        assert_eq!(palette, [RED, GLASS]);
        assert_eq!(why_not_add(&palette, CREAM), None);
        let again = edited(&palette, PaletteEdit::Add(RED), none).unwrap_err();
        assert!(again.contains("já está na paleta"), "{again}");
        let empty = edited(&palette, PaletteEdit::Add([0; 4]), none).unwrap_err();
        assert!(empty.contains("transparente"), "{empty}");
        let full: Vec<[u8; 4]> = (0..palette::MAX_COLORS)
            .map(|i| [i as u8, 1, 2, 255])
            .collect();
        let over = edited(&full, PaletteEdit::Add(RED), none).unwrap_err();
        assert!(over.contains("cheia"), "{over}");
        // A colour leaves by its place, and one that is no longer there says so.
        assert_eq!(
            edited(&palette, PaletteEdit::Remove(0), none),
            Ok(vec![GLASS])
        );
        assert!(edited(&palette, PaletteEdit::Remove(2), none).is_err());
    }

    #[test]
    fn generating_takes_the_place_of_the_palette() {
        let mut image = PaintImage::new(8, 8, CREAM).unwrap();
        for x in 0..3 {
            image.set_pixel(x, 0, RED);
        }
        image.set_pixel(7, 7, GLASS);
        let generated = || palette::from_image(&image, GENERATED);
        // The most used first; a translucent pixel is not a colour of the palette.
        assert_eq!(
            edited(&[GLASS, RED], PaletteEdit::Generate, generated),
            Ok(vec![CREAM, RED])
        );
        let empty = PaintImage::new(4, 4, [0; 4]).unwrap();
        let error = edited(&[RED], PaletteEdit::Generate, || {
            palette::from_image(&empty, GENERATED)
        })
        .unwrap_err();
        assert!(error.contains("pixels opacos"), "{error}");
    }

    #[test]
    fn palette_edits_go_through_the_project_command() {
        let mut project = Project::new("Paleta");
        let scene = project.start_scene.clone();
        let apply = |project: &mut Project, colors: &[[u8; 4]]| {
            command::apply(project, &scene, &[set_palette(colors)]).map(|_| ())
        };
        assert_eq!(set_palette(&[RED]).label(), "Mudar paleta de cores");
        apply(&mut project, &[RED, GLASS]).unwrap();
        assert_eq!(project.palette, [RED, GLASS]);
        let none = || -> Result<Vec<[u8; 4]>, String> { panic!("not asked for") };
        let next = edited(&project.palette, PaletteEdit::Add(CREAM), none).unwrap();
        apply(&mut project, &next).unwrap();
        let next = edited(&project.palette, PaletteEdit::Remove(1), none).unwrap();
        apply(&mut project, &next).unwrap();
        assert_eq!(project.palette, [RED, CREAM]);
        // What the popup never asks for is still refused by the command, in its words.
        let before = project.clone();
        let error = apply(&mut project, &[RED, [1, 2, 3, 0]]).unwrap_err();
        assert!(error.message.contains("totalmente transparente"), "{error}");
        assert_eq!(project, before);
        apply(&mut project, &[]).unwrap();
        assert!(project.palette.is_empty());
    }

    #[test]
    fn a_colour_dropped_beside_the_palette_stays_and_one_dropped_away_leaves() {
        let grid = Rect::from_min_size(Pos2::new(100., 200.), Vec2::new(WIDTH, 2. * SWATCH));
        assert!(!dropped_out(grid, grid.center()));
        assert!(!dropped_out(grid, grid.left_top() - Vec2::splat(3.)));
        assert!(dropped_out(grid, grid.left_top() - Vec2::splat(12.)));
        assert!(dropped_out(grid, grid.right_bottom() + Vec2::new(40., 0.)));
    }

    /// The texts and the width of the popup drawn with `palette`, for the usual two colours.
    fn drawn(palette: &[[u8; 4]]) -> (f32, Vec<String>) {
        drawn_with(palette, RED, CREAM)
    }

    /// The texts and the width of the popup drawn with `palette` and these two colours.
    fn drawn_with(palette: &[[u8; 4]], first: [u8; 4], other: [u8; 4]) -> (f32, Vec<String>) {
        use egui::{Shape, vec2};
        fn texts(shape: &Shape, found: &mut Vec<String>) {
            match shape {
                Shape::Text(text) => found.push(text.galley.text().to_owned()),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, found)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let (mut color, mut second) = (first, other);
        let mut width = 0.;
        let mut output = None;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 800.))),
                ..Default::default()
            };
            output = Some(ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.allocate_ui(vec2(WIDTH, 700.), |ui| {
                        let output = popup(ui, &mut color, &mut second, palette, true);
                        assert_eq!(output.edit, None);
                        width = ui.min_rect().width();
                    });
                });
            }));
        }
        assert_eq!((color, second), (first, other), "drawing changes no colour");
        let mut found = Vec::new();
        for shape in &output.unwrap().shapes {
            texts(&shape.shape, &mut found);
        }
        (width, found)
    }

    #[test]
    fn the_popup_shows_the_two_colours_the_palette_and_one_hint() {
        let (width, texts) = drawn(&[RED, CREAM, GLASS]);
        assert!(width <= WIDTH + 0.5, "{width}");
        for text in [
            "Cor",
            "#C6523F",
            "Segunda",
            "#E9E4D4",
            SWAP,
            "PALETA DO PROJETO",
            ADD,
            GENERATE,
            HINT,
        ] {
            assert!(texts.iter().any(|found| found == text), "{text}: {texts:?}");
        }
        assert!(!texts.iter().any(|found| found == EMPTY));
        // An empty palette says so in one short line, and keeps to the same width.
        let (width, texts) = drawn(&[]);
        assert!(width <= WIDTH + 0.5, "{width}");
        assert!(texts.iter().any(|found| found == EMPTY));
        // A full one scrolls inside the popup.
        let full: Vec<[u8; 4]> = (0..palette::MAX_COLORS)
            .map(|i| [i as u8, 1, 2, 255])
            .collect();
        let (width, _) = drawn(&full);
        assert!(width <= WIDTH + 0.5, "{width}");
        // The longest names, a translucent colour and the empty one, do not widen it.
        let (width, texts) = drawn_with(&[RED], GLASS, [0; 4]);
        assert!(width <= WIDTH + 0.5, "{width}");
        assert!(texts.iter().any(|found| found == "#0080FF80"), "{texts:?}");
        // Nor do the longest values in the number fields of the picker.
        for wide in [[255; 4], [248, 208, 188, 200], [100, 100, 100, 100]] {
            let (width, _) = drawn_with(&[RED], wide, wide);
            assert!(width <= WIDTH + 0.5, "{wide:?}: {width}");
        }
    }
}
