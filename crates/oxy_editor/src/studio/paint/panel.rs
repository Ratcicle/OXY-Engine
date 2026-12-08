//! The texture panel of the Pintura tab: its header, the image under zoom and pan, and what the
//! pointer paints on it.
use super::drag::{box_on_screen, pressed_pixel};
use super::zoom::{self, HeaderFit, TextureView};
use super::{FloatingPiece, RING, RING_SHADOW, ants};
use crate::app::Editor;
use crate::studio::PaintTool;
use crate::{icons, theme};
use egui::{Color32, Pos2, Rect, RichText, Sense, Ui, Vec2};
use oxy_core::{document::Id, geometry::EditableMesh, painting::BrushShape};

/// The QA name of the area the image is drawn in.
pub(crate) const CANVAS: &str = "Imagem da textura";
pub(crate) const FIT: &str = "Ajustar";
pub(crate) const ZOOM_OUT: &str = "Diminuir o zoom";
pub(crate) const ZOOM_IN: &str = "Aumentar o zoom";
pub(crate) const ISLANDS: &str = "Ilhas UV";
/// How much one point of the wheel zooms: a notch of fifty points is a quarter more.
const WHEEL: f32 = 1.0045;
/// Side of a square of the checkerboard behind the image.
const CHECK: f32 = 16.;
/// The least the header keeps for the name of the texture before the zoom takes its own row.
const NAME_ROOM: f32 = 90.;

/// What a click on the header asks of the zoom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ZoomAction {
    /// The − and + buttons.
    Step {
        larger: bool,
    },
    Fit,
}

/// − 100% +: the percentage alone when `steps` is off, and then a click on it fits the image.
fn zoom_control(ui: &mut Ui, percent: u32, fit: HeaderFit) -> Option<ZoomAction> {
    let mut action = None;
    let height = 22.;
    let steps = if fit.steps { zoom::STEP_WIDTH } else { 0. };
    let size = Vec2::new(2. * steps + zoom::PERCENT_WIDTH, height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 5., theme::BG_BASE);
    let part = |ui: &mut Ui, rect: Rect, label: &str, icon: Option<icons::Icon>| {
        let response = ui.interact(rect, ui.id().with(label), Sense::click());
        icons::register_qa(ui, label, rect);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        let lit = response.hovered();
        if lit {
            ui.painter().rect_filled(rect, 5., theme::BG_RAISED);
        }
        if let Some(icon) = icon {
            let color = if lit { Color32::WHITE } else { theme::TEXT };
            icons::paint(
                ui,
                Rect::from_center_size(rect.center(), Vec2::splat(11.)),
                icon,
                color,
            );
        }
        response.on_hover_text(label).clicked()
    };
    let middle = Rect::from_min_size(
        rect.min + Vec2::new(steps, 0.),
        Vec2::new(zoom::PERCENT_WIDTH, height),
    );
    if fit.steps {
        let left = Rect::from_min_size(rect.min, Vec2::new(steps, height));
        let right = Rect::from_min_size(middle.right_top(), Vec2::new(steps, height));
        if part(ui, left, ZOOM_OUT, Some(icons::Icon::Minus)) {
            action = Some(ZoomAction::Step { larger: false });
        }
        if part(ui, right, ZOOM_IN, Some(icons::Icon::Plus)) {
            action = Some(ZoomAction::Step { larger: true });
        }
    }
    // Without the Ajustar button, the percentage does its job.
    if !fit.fit && part(ui, middle, "Ajustar o zoom", None) {
        action = Some(ZoomAction::Fit);
    }
    ui.painter().text(
        middle.center(),
        egui::Align2::CENTER_CENTER,
        format!("{percent}%"),
        egui::FontId::monospace(12.),
        theme::TEXT,
    );
    action
}

/// The Ajustar button, off while the image is fitted already.
fn fit_button(ui: &mut Ui, fitted: bool) -> bool {
    let response = ui.add_enabled(
        !fitted,
        egui::Button::new(RichText::new(FIT).size(12.5)).min_size(Vec2::new(zoom::FIT_WIDTH, 22.)),
    );
    icons::register_qa(ui, FIT, response.rect);
    response
        .on_hover_text("Volta a 100%: a imagem inteira no painel.")
        .on_disabled_hover_text("A imagem já está ajustada ao painel.")
        .clicked()
}

/// The switch of the UV islands and its name, in a right-to-left row.
fn islands(ui: &mut Ui, show_uv: &mut bool) {
    crate::widgets::toggle(ui, show_uv, ISLANDS);
    ui.label(RichText::new(ISLANDS).size(12.).color(theme::TEXT_MUTED));
}

/// How wide the Ilhas UV switch and its name are.
fn islands_width(ui: &Ui) -> f32 {
    let name = ui
        .painter()
        .layout_no_wrap(
            ISLANDS.to_owned(),
            egui::FontId::proportional(12.),
            Color32::WHITE,
        )
        .size()
        .x;
    30. + ui.spacing().item_spacing.x + name
}

/// The header of the texture panel: the name and the size of the texture, the Ilhas UV switch
/// where there is one (the UV tab always shows the islands) and the zoom. In a narrow panel the
/// zoom takes a row of its own, and then loses its parts.
pub(crate) fn header(
    ui: &mut Ui,
    name: &str,
    size: &str,
    show_uv: Option<&mut bool>,
    view: &TextureView,
) -> Option<ZoomAction> {
    let gap = ui.spacing().item_spacing.x;
    // Without the switch, neither its width nor the gap before it is asked for.
    let switch = if show_uv.is_some() {
        islands_width(ui)
    } else {
        -gap
    };
    let fit = zoom::header_fit(ui.available_width(), NAME_ROOM, switch, gap);
    let size_width = ui
        .painter()
        .layout_no_wrap(
            size.to_owned(),
            egui::FontId::proportional(12.),
            Color32::WHITE,
        )
        .size()
        .x;
    let mut action = None;
    egui::containers::Sides::new()
        .height(theme::CONTROL_HEIGHT + 4.)
        .shrink_left()
        .truncate()
        .show(
            ui,
            |ui| {
                ui.label(RichText::new(name).font(theme::medium(12.5)));
                // Only where it fits whole after the name: cut short, it would say nothing.
                if ui.available_width() >= size_width {
                    ui.label(RichText::new(size).size(12.).color(theme::TEXT_MUTED));
                }
            },
            |ui| {
                if fit.one_row {
                    if fit_button(ui, view.fitted()) {
                        action = Some(ZoomAction::Fit);
                    }
                    action = zoom_control(ui, view.percent(), fit).or(action);
                }
                if let Some(show_uv) = show_uv {
                    islands(ui, show_uv);
                }
            },
        );
    if !fit.one_row {
        ui.horizontal(|ui| {
            ui.set_height(theme::CONTROL_HEIGHT + 2.);
            action = zoom_control(ui, view.percent(), fit);
            if fit.fit && fit_button(ui, view.fitted()) {
                action = Some(ZoomAction::Fit);
            }
        });
    }
    action
}

/// The checkerboard behind the image, only where it shows: `shown` is what the panel shows of
/// the image, which is drawn from `origin`.
fn checkerboard(painter: &egui::Painter, shown: Rect, origin: Pos2) {
    if !shown.is_positive() {
        return;
    }
    let first = ((shown.min - origin) / CHECK).floor();
    let last = ((shown.max - origin) / CHECK).ceil();
    for y in first.y as i64..last.y as i64 {
        for x in first.x as i64..last.x as i64 {
            let square = Rect::from_min_size(
                origin + Vec2::new(x as f32, y as f32) * CHECK,
                Vec2::splat(CHECK),
            )
            .intersect(shown);
            let color = if (x + y).rem_euclid(2) == 0 {
                Color32::from_gray(62)
            } else {
                Color32::from_gray(90)
            };
            painter.rect_filled(square, 0., color);
        }
    }
}

/// The outline of the brush around `center`, `radius` points from it.
fn brush_outline(painter: &egui::Painter, center: Pos2, radius: f32, shape: BrushShape) {
    for stroke in [RING_SHADOW, RING] {
        outline(painter, center, radius, shape, stroke);
    }
}

/// One line around a brush at `center`, `radius` points from it.
pub(super) fn outline(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    shape: BrushShape,
    stroke: egui::Stroke,
) {
    match shape {
        BrushShape::Round => {
            super::ring(painter, center, radius, stroke);
        }
        BrushShape::Square => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::splat(2. * radius)),
                0.,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
    }
}

/// The image of a texture in its panel, as this frame draws it: what the Pintura and the UV
/// tabs draw over and take the pointer from.
pub(crate) struct Canvas {
    /// The part of the panel the image may show in.
    pub(crate) area: Rect,
    /// Where the whole image is drawn, under the zoom and the pan.
    pub(crate) rect: Rect,
    /// The size of the image in pixels.
    pub(crate) size: [u32; 2],
    pub(crate) response: egui::Response,
    /// The pointer, while it is over the area.
    pub(crate) pointer: Option<Pos2>,
}

/// Where the primary button went down this frame with the pointer on the panel: on the image
/// itself with `on_image`, anywhere in its area without. Menus may overlap the image, and a
/// click on one of them is not a press on what is under it.
pub(crate) fn primary_press(ui: &Ui, canvas: &Canvas, on_image: bool) -> Option<Pos2> {
    canvas
        .response
        .hovered()
        .then(|| {
            ui.input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        ..
                    } if canvas.area.contains(*pos)
                        && (!on_image || canvas.rect.contains(*pos)) =>
                    {
                        Some(*pos)
                    }
                    _ => None,
                })
            })
        })
        .flatten()
}

/// Where the primary button went down in this frame, and the keys held then. A slow frame may
/// hold the button and the key going up too, when egui no longer tells where the press was.
pub(crate) fn press_event(ui: &Ui) -> Option<(Pos2, egui::Modifiers)> {
    ui.input(|i| {
        i.events.iter().find_map(|event| match event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers,
            } => Some((*pos, *modifiers)),
            _ => None,
        })
    })
}

impl Editor {
    /// The header of the texture panel and the image of the texture `id` under it, with the
    /// zoom and the pan of the wheel, the middle button and the header: what the Pintura and
    /// the UV tabs share. `key` tells when the pixels changed and go to the GPU again;
    /// `islands_switch` puts the Ilhas UV switch in the header. Nothing when the pixels could
    /// not be read, which the panel then says.
    pub(in crate::studio) fn texture_canvas(
        &mut self,
        ui: &mut Ui,
        id: &Id,
        name: &str,
        key: Option<(Id, usize)>,
        islands_switch: bool,
    ) -> Option<Canvas> {
        let Some(image) =
            FloatingPiece::shown(self.studio.floating.as_ref(), &self.state.images, id)
        else {
            ui.colored_label(
                theme::ERROR,
                "Não foi possível carregar os pixels desta textura.",
            );
            return None;
        };
        let size = [image.width, image.height];
        if self.studio.texture_key != key || self.studio.texture.is_none() {
            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                [image.width as usize, image.height as usize],
                &image.pixels,
            );
            if let Some(handle) = &mut self.studio.texture {
                handle.set(pixels, egui::TextureOptions::NEAREST);
            } else {
                self.studio.texture = Some(ui.ctx().load_texture(
                    "oxy_paint",
                    pixels,
                    egui::TextureOptions::NEAREST,
                ));
            }
            self.studio.texture_key = key;
            self.studio.canvas_uploads += 1;
        }
        let size_text = format!("{} × {} · RGBA", size[0], size[1]);
        let studio = &mut self.studio;
        let show_uv = islands_switch.then_some(&mut studio.show_uv);
        let zoom = header(ui, name, &size_text, show_uv, &studio.view);
        let (area, response) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.)),
            Sense::click_and_drag(),
        );
        icons::register_qa(ui, CANVAS, area);
        self.studio.canvas_area = Some(area);
        let view = &mut self.studio.view;
        match zoom {
            Some(ZoomAction::Step { larger }) => view.step(area, size, larger),
            Some(ZoomAction::Fit) => view.fit(),
            None => {}
        }
        let pointer = response.hover_pos().filter(|at| area.contains(*at));
        if let Some(pointer) = pointer {
            let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = WHEEL.powf(wheel) * pinch;
            if factor != 1. {
                view.zoom_about(area, size, pointer, factor);
            }
        }
        if response.dragged_by(egui::PointerButton::Middle) {
            view.pan(area, size, response.drag_delta());
        }
        view.keep_in(area, size);
        let rect = view.image_rect(area, size);

        let painter = ui.painter_at(area);
        checkerboard(&painter, rect.intersect(area), rect.min);
        if let Some(texture) = &self.studio.texture {
            painter.image(
                texture.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                Color32::WHITE,
            );
        }
        Some(Canvas {
            area,
            rect,
            size,
            response,
            pointer,
        })
    }
    /// The texture `id` in its panel, with `mesh` for its UV islands. `key` tells when its
    /// pixels changed and go to the GPU again.
    pub(super) fn texture_panel(
        &mut self,
        ui: &mut Ui,
        id: &Id,
        name: &str,
        mesh: Option<&EditableMesh>,
        key: Option<(Id, usize)>,
    ) {
        let Some(canvas) = self.texture_canvas(ui, id, name, key, true) else {
            return;
        };
        let Canvas {
            area,
            rect,
            size,
            ref response,
            pointer,
        } = canvas;
        let painter = ui.painter_at(area);
        if self.studio.show_uv
            && let Some(mesh) = mesh
        {
            self.draw_uv_islands(ui, rect, area, mesh);
        }
        self.draw_panel_brush(ui, &painter, id, rect, size, pointer);

        // Before a press of the same frame, which begins another.
        self.move_paint_drag(ui, &canvas);
        // Only a press on the image itself starts a stroke, so a click on a popup, or on the
        // empty part of the panel, leaves no hidden brush origin. Beside the image is outside
        // the area too, so there Selecionar área takes the press.
        let marking = self.studio.tool == PaintTool::Area && !ui.input(|i| i.modifiers.alt);
        let press = primary_press(ui, &canvas, !marking);
        if let Some(at) = press {
            // A press that closes an open menu must not paint under it.
            self.studio.stroke_blocked = egui::Popup::is_any_open(ui.ctx());
            let modifiers = press_event(ui).map_or_else(Default::default, |(_, keys)| keys);
            self.studio.begin_gesture(modifiers, true);
            if !self.studio.stroke_blocked && self.studio.marks_origin(modifiers) {
                // The button still held paints nothing, whatever the keys do.
                self.studio.stroke_blocked = true;
                let pixel = pressed_pixel(rect, size, at);
                self.mark_stamp_origin(pixel.map(|at| at.max(0) as u32));
                // The marker of this frame is already drawn.
                ui.ctx().request_repaint();
            }
            if !self.studio.stroke_blocked && !self.studio.tool.drags() {
                let [u, v] = zoom::uv_at(rect, at);
                self.studio.last_pixel = Some([u * size[0] as f32, v * size[1] as f32]);
                self.arm_line();
            }
        }
        // With Alt the press picks a colour, as with any tool.
        if self.studio.tool.drags() && !self.studio.gesture.sample {
            if let Some(at) = press.filter(|_| !self.studio.stroke_blocked) {
                self.press_paint_drag(ui, &canvas, at);
            }
            return;
        }
        if (response.dragged_by(egui::PointerButton::Primary)
            || response.clicked()
            || press.is_some())
            && self.studio.gesture.on_panel
            && !self.studio.stroke_blocked
            && let Some(at) = response.interact_pointer_pos()
        {
            let uv = zoom::uv_at(rect, at);
            if self.paint_selecting() {
                if response.clicked() {
                    self.select_paint_face(None, uv, ui.input(|i| i.modifiers.ctrl));
                }
            } else {
                self.paint_at_uv(uv);
            }
        }
    }
    /// The ants around the area, with any tool, and over them the outline of the brush on the
    /// image: under the pointer, and where the pointer is on the piece. With Shift held, also
    /// the line a click would draw. Where the Carimbo copies from. The guide line of a shape or
    /// a gradient being dragged, with the pixels the last frame drew of it.
    fn draw_panel_brush(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        id: &str,
        rect: Rect,
        size: [u32; 2],
        pointer: Option<Pos2>,
    ) {
        let modifiers = ui.input(|i| i.modifiers);
        // With Alt, and with Ctrl and the Carimbo, the brush covers nothing.
        let picks = self.studio.click_picks(modifiers);
        let strokes = self.studio.tool.strokes() && !picks;
        let mut on_image = pointer.map(|at| zoom::uv_at(rect, at));
        if let Some(area) = self.shown_paint_area() {
            ants::draw(ui, painter, box_on_screen(rect, area, size));
        }
        if let Some(drag) = &self.studio.drag {
            drag.draw_guide(painter, rect);
        }
        self.draw_stamp(ui, painter, rect, size);
        // A tool that drags shows the pixel it starts from with the cross of the pointer, and
        // Selecionar área the pixels it would move with the one that moves.
        if self.studio.tool.drags() && !picks {
            let area = self.studio.tool == PaintTool::Area;
            let over = pointer.filter(|at| area || rect.contains(*at));
            let moves = match &self.studio.drag {
                Some(drag) => drag.moves(),
                None => over.is_some_and(|at| {
                    let pixel = pressed_pixel(rect, size, at);
                    area && self.grab_paint_area(pixel).is_some() && !self.shared_texture_waits(id)
                }),
            };
            if moves {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
            } else if over.is_some() || self.studio.drag.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            on_image = None;
        }
        for uv in self.studio.hover_uv.into_iter().chain(on_image) {
            if strokes {
                // The stamp is centred on the pixel under the pointer.
                let center = zoom::position_of(rect, zoom::pixel_center(uv, size));
                let radius = self.studio.options.radius * rect.width() / size[0].max(1) as f32;
                brush_outline(painter, center, radius.max(2.), self.studio.options.shape);
            } else {
                brush_outline(painter, zoom::position_of(rect, uv), 5., BrushShape::Round);
            }
        }
        // Without an origin the Carimbo draws no line.
        let lines = self.studio.tool != PaintTool::Stamp || self.stamp_origin().is_some();
        if strokes
            && lines
            && modifiers.shift
            && let Some(uv) = on_image
            && let Some(from) = self.studio.line_from(id, size)
        {
            let to = zoom::position_of(rect, zoom::pixel_center(uv, size));
            let from =
                zoom::position_of(rect, [from[0] / size[0] as f32, from[1] / size[1] as f32]);
            painter.line_segment([from, to], RING_SHADOW);
            painter.line_segment([from, to], RING);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    /// The width the header takes in a panel `width` points wide, its height and its texts.
    fn drawn(width: f32, view: &TextureView) -> (f32, f32, Vec<String>) {
        drawn_with(width, view, true)
    }

    /// [`drawn`], with the Ilhas UV switch or, as the UV tab shows the header, without it.
    fn drawn_with(width: f32, view: &TextureView, switch: bool) -> (f32, f32, Vec<String>) {
        fn texts(shape: &egui::Shape, found: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => found.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, found)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut used = Vec2::ZERO;
        let mut show_uv = true;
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
                        ui.allocate_ui(vec2(width, 200.), |ui| {
                            ui.set_max_width(width);
                            let show_uv = switch.then_some(&mut show_uv);
                            let action =
                                header(ui, "Atlas da peça", "256 × 256 · RGBA", show_uv, view);
                            assert_eq!(action, None);
                            used = ui.min_rect().size();
                        });
                    });
            }));
        }
        let mut found = Vec::new();
        for shape in &output.unwrap().shapes {
            texts(&shape.shape, &mut found);
        }
        (used.x, used.y, found)
    }

    #[test]
    fn the_header_keeps_to_the_width_of_the_panel() {
        let view = TextureView::default();
        for width in (84..=520).step_by(4).map(|width| width as f32) {
            let (used, _, texts) = drawn(width, &view);
            assert!(used <= width + 0.5, "{width}: took {used}");
            // The zoom is always told, whatever else gives way.
            assert!(
                texts.iter().any(|text| text == "100%"),
                "{width}: {texts:?}"
            );
            assert!(texts.iter().any(|text| text == ISLANDS), "{width}");
        }
    }

    #[test]
    fn without_the_switch_the_header_keeps_to_its_width_and_shows_no_islands() {
        let view = TextureView::default();
        for width in (84..=520).step_by(4).map(|width| width as f32) {
            let (used, _, texts) = drawn_with(width, &view, false);
            assert!(used <= width + 0.5, "{width}: took {used}");
            assert!(
                texts.iter().any(|text| text == "100%"),
                "{width}: {texts:?}"
            );
            assert!(!texts.iter().any(|text| text == ISLANDS), "{width}");
        }
        // With no switch to make room for, the zoom stays beside the name in a narrower panel.
        let (_, with, _) = drawn_with(330., &view, true);
        let (_, without, texts) = drawn_with(330., &view, false);
        assert!(without + 10. < with, "{without} against {with}");
        assert!(texts.iter().any(|text| text == FIT), "{texts:?}");
    }

    #[test]
    fn a_wide_header_is_one_row_and_a_narrow_one_gives_the_zoom_its_own() {
        let view = TextureView::default();
        let (_, wide, texts) = drawn(418., &view);
        assert!(texts.iter().any(|text| text == FIT), "{texts:?}");
        assert!(texts.iter().any(|text| text == "Atlas da peça"));
        let (_, narrow, texts) = drawn(220., &view);
        assert!(narrow > wide + 10., "{narrow} against {wide}");
        assert!(texts.iter().any(|text| text == FIT));
        // The narrowest panel keeps the percentage, without the button beside it.
        let (_, _, texts) = drawn(84., &view);
        assert!(!texts.iter().any(|text| text == FIT));
        assert!(texts.iter().any(|text| text == "100%"));
    }

    #[test]
    fn the_checkerboard_covers_only_what_the_panel_shows() {
        let ctx = egui::Context::default();
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    // An image enlarged far past the panel: only the part in view is drawn.
                    let shown = Rect::from_min_size(Pos2::new(50., 60.), vec2(160., 96.));
                    let origin = Pos2::new(-40_000., -30_000.);
                    checkerboard(ui.painter(), shown, origin);
                    checkerboard(ui.painter(), Rect::NOTHING, origin);
                });
        });
        let squares: Vec<Rect> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if [62, 90].map(Color32::from_gray).contains(&rect.fill) =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .filter(|rect| rect.is_positive())
            .collect();
        // Ten by six whole squares, and a row and a column more where they do not line up
        // with the edge; none of them outside what shows.
        let shown = Rect::from_min_size(Pos2::new(50., 60.), vec2(160., 96.));
        assert!((60..=77).contains(&squares.len()), "{}", squares.len());
        assert!(squares.iter().all(|square| shown.contains_rect(*square)));
        let covered: f32 = squares.iter().map(|square| square.area()).sum();
        assert!((covered - shown.area()).abs() < 1., "{covered}");
    }

    /// The size of the texture shows whole or not at all.
    #[test]
    fn a_narrow_header_leaves_the_size_out() {
        let view = TextureView::default();
        let size = "256 × 256 · RGBA";
        let (_, _, texts) = drawn(115., &view);
        assert!(!texts.iter().any(|text| text == size), "{texts:?}");
        assert!(texts.iter().any(|text| text == "Atlas da peça"));
        let (_, _, texts) = drawn(577., &view);
        assert!(texts.iter().any(|text| text == size), "{texts:?}");
    }
}
