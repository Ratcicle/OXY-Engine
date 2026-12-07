//! Small vector pictograms: no platform glyphs, emoji or texture assets.
use crate::theme;
use egui::{Color32, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
#[cfg(test)]
static QA_CONTROLS_ENABLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[derive(Clone, Copy)]
pub enum Icon {
    Object,
    Face,
    Edge,
    Vertex,
    Move,
    Rotate,
    Scale,
    Extrude,
    Create,
    Flip,
    Snap,
    Loop,
    Knife,
    Bevel,
    Collider,
    Pivot,
    Inset,
    View,
    Frame,
    More,
    Help,
    Brush,
    Eraser,
    /// A rubber stamp over the line it prints on: the Carimbo tool.
    Stamp,
    Fill,
    /// A frame filled at one side and fading to the other: the Gradiente tool.
    Gradient,
    /// A square and a circle over its corner: the Formas tool.
    Shapes,
    Sample,
    PaintSelect,
    /// A dashed rectangle: the Selecionar área tool.
    PaintArea,
    TextureNew,
    Import,
    Export,
    // Object kinds shown in the hierarchy and the inspector header.
    Person,
    Camera,
    Group,
    Cube,
    /// A cube with one face filled: what Gradiente paints.
    CubeFace,
    Sphere,
    Plane,
    Sprite,
    Interface,
    Sound,
    // Shell controls.
    Play,
    Pause,
    Stop,
    Undo,
    Redo,
    Eye,
    EyeOff,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    Plus,
    // Animation.
    SkipStart,
    Keyframe,
    Flag,
    Clip,
    ZoomIn,
    ZoomOut,
    FitWidth,
    Ghost,
    Trail,
    // Logic: node categories and the Lógica toolbar.
    Bolt,
    Data,
    Branch,
    Action,
    Flow,
    Game,
    Keyboard,
    Variables,
    Book,
    Check,
    Minus,
    Logic,
    Close,
    Trash,
    // Home screen.
    Folder,
    Search,
    Examples,
    /// Three lines, each with a dot: the Library shown as a list.
    List,
    Track,
    Console,
    // The test an agent plays.
    Agent,
    // Where a text of the game interface sits.
    AlignLeft,
    AlignCenter,
    AlignRight,
    // Edição proporcional: the switch, and the three ways the motion falls off.
    Proportional,
    FalloffSmooth,
    FalloffRound,
    FalloffSharp,
    /// Desenhar curva: a line through clicked points.
    Curve,
}
pub fn width(ui: &mut Ui, label: &str, names: bool) -> f32 {
    if names {
        34. + ui
            .fonts_mut(|f| {
                f.layout_no_wrap(
                    label.into(),
                    egui::FontId::proportional(theme::LABEL_SIZE),
                    Color32::WHITE,
                )
            })
            .size()
            .x
    } else {
        theme::CONTROL_HEIGHT + 2.
    }
}
pub fn menu_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    tooltip: &str,
    names: bool,
    contents: impl FnOnce(&mut Ui),
) {
    menu_button_in(ui, icon, label, tooltip, names, false, contents);
}
/// [`menu_button`] lit while its menu is open. The menu stays open under clicks on what is in
/// it, such as a box to tick and the field beside it, until one of them closes it.
pub fn lit_menu_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    tooltip: &str,
    names: bool,
    contents: impl FnOnce(&mut Ui),
) {
    menu_button_in(ui, icon, label, tooltip, names, true, contents);
}
fn menu_button_in(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    tooltip: &str,
    names: bool,
    lit: bool,
    contents: impl FnOnce(&mut Ui),
) {
    if egui::containers::menu::is_in_menu(ui) {
        // A nested root popup would close its parent. Use egui's real submenu state.
        let response = button(ui, icon, label, tooltip, false, true);
        egui::containers::menu::SubMenu::default().show(ui, &response, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("tool_menu", label))
                .max_height((ui.ctx().content_rect().height() - 40.).max(120.))
                .show(ui, contents);
        });
        return;
    }
    let open = |response: &Response| {
        let popup = egui::Popup::default_response_id(response);
        lit && egui::Popup::is_id_open(&response.ctx, popup)
    };
    let response = button_in(ui, icon, label, tooltip, names, lit, open);
    // A fixed side keeps the menu from jumping between alignments near the window edge:
    // buttons on the right half open towards the left.
    let align = if response.rect.center().x > ui.ctx().content_rect().center().x {
        egui::RectAlign::BOTTOM_END
    } else {
        egui::RectAlign::BOTTOM_START
    };
    // The menu scrolls within the space below its button, above the status bar, so it never
    // has to be pushed back inside the window and stays where it first opened.
    let below =
        ui.ctx().content_rect().bottom() - response.rect.bottom() - theme::STATUS_HEIGHT - 16.;
    let close = if lit {
        egui::PopupCloseBehavior::CloseOnClickOutside
    } else {
        egui::PopupCloseBehavior::CloseOnClick
    };
    egui::Popup::menu(&response)
        .close_behavior(close)
        .align(align)
        .align_alternatives(&[])
        .show(|ui| {
            ui.set_max_width(330.);
            // An area starts at egui's default 400 points, which would cap the scroll area.
            ui.set_max_height(below.max(120.));
            // A menu cut by a short window shows its bar, not only under the pointer: the
            // last line cut at the bottom then reads as more below.
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            egui::ScrollArea::vertical()
                .id_salt(("tool_menu", label))
                .max_height(below.max(120.))
                .show(ui, contents);
        });
}
pub fn button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    tooltip: &str,
    selected: bool,
    names: bool,
) -> Response {
    button_in(ui, icon, label, tooltip, names, false, |_| selected)
}
/// [`button`] that tells whether it is `selected` from its own response. The name of a `menu`
/// button is lighter than its icon while it is.
fn button_in(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    tooltip: &str,
    names: bool,
    menu: bool,
    selected: impl FnOnce(&Response) -> bool,
) -> Response {
    let width = width(ui, label, names);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, theme::CONTROL_HEIGHT), Sense::click());
    let selected = selected(&response);
    register_qa(ui, label, rect);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    let visuals = ui.style().interact_selectable(&response, selected);
    ui.painter().rect(
        rect,
        3.,
        visuals.bg_fill,
        visuals.bg_stroke,
        egui::StrokeKind::Inside,
    );
    let r = Rect::from_center_size(
        Pos2::new(rect.left() + 13., rect.center().y),
        Vec2::splat(theme::ICON_SIZE),
    );
    draw(ui, r, icon, visuals.fg_stroke.color);
    if names {
        ui.painter().text(
            Pos2::new(rect.left() + 26., rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(theme::LABEL_SIZE),
            if menu && selected {
                theme::ACCENT_TEXT
            } else {
                visuals.fg_stroke.color
            },
        );
    }
    response.on_hover_text(tooltip)
}
/// The width of the arrow half of a [`split_button`].
const SPLIT_ARROW: f32 = 20.;
/// The arrow half of a [`split_button`] while its popover is open: lighter than the lit switch.
const SPLIT_OPEN: Color32 = Color32::from_rgb(61, 95, 140);
/// A toggle with an options arrow joined to it: one control of two halves, lit together while
/// `selected`, with no gap between them.
pub struct Split<'a> {
    pub icon: Icon,
    pub label: &'a str,
    pub tooltip: &'a str,
    /// The accessible name and the tooltip of the arrow.
    pub arrow: &'a str,
    pub selected: bool,
    pub names: bool,
    /// Drawn with muted ink while it does not apply here, though it still works.
    pub muted: bool,
}
pub fn split_width(ui: &mut Ui, label: &str, names: bool) -> f32 {
    width(ui, label, names) + SPLIT_ARROW
}
/// Draws a [`Split`]; answers the toggle's response and the arrow's.
pub fn split_button(ui: &mut Ui, split: Split) -> (Response, Response) {
    let Split {
        icon,
        label,
        tooltip,
        arrow,
        selected,
        names,
        muted,
    } = split;
    let main_width = width(ui, label, names);
    let (whole, _) = ui.allocate_exact_size(
        Vec2::new(main_width + SPLIT_ARROW, theme::CONTROL_HEIGHT),
        Sense::hover(),
    );
    let (left, right) = whole.split_left_right_at_x(whole.left() + main_width);
    let main = ui.interact(left, ui.id().with(("split", label)), Sense::click());
    let more = ui.interact(right, ui.id().with(("split_arrow", label)), Sense::click());
    register_qa(ui, label, left);
    register_qa(ui, arrow, right);
    main.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    more.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), arrow)
    });
    // While the arrow's popover is open, its half is a lighter blue than the switch's.
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&more));
    let half = |response: &Response, corners: egui::CornerRadius, opened: bool| {
        let visuals = ui.style().interact_selectable(response, selected || opened);
        let fill = if opened { SPLIT_OPEN } else { visuals.bg_fill };
        ui.painter().rect(
            response.rect,
            corners,
            fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
        let quiet = muted && !response.hovered() && !response.has_focus();
        if quiet {
            theme::TEXT_MUTED
        } else if selected || opened {
            // White on the lit blue: the accent's own light blue would barely read on it.
            Color32::WHITE
        } else {
            visuals.fg_stroke.color
        }
    };
    let ink = half(
        &main,
        egui::CornerRadius {
            nw: 3,
            sw: 3,
            ne: 0,
            se: 0,
        },
        false,
    );
    let r = Rect::from_center_size(
        Pos2::new(left.left() + 13., left.center().y),
        Vec2::splat(theme::ICON_SIZE),
    );
    draw(ui, r, icon, ink);
    if names {
        ui.painter().text(
            Pos2::new(left.left() + 26., left.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(theme::LABEL_SIZE),
            ink,
        );
    }
    let arrow_ink = half(
        &more,
        egui::CornerRadius {
            nw: 0,
            sw: 0,
            ne: 3,
            se: 3,
        },
        open,
    );
    draw(
        ui,
        Rect::from_center_size(right.center(), Vec2::splat(10.)),
        Icon::ChevronDown,
        arrow_ink,
    );
    (main.on_hover_text(tooltip), more.on_hover_text(arrow))
}
/// How wide a [`text_split_button`] is: the text button `label` would be, and the arrow.
pub fn text_split_width(ui: &Ui, label: &str) -> f32 {
    text_button_width(ui, label) + SPLIT_ARROW
}
/// How wide a button with only the text `label` is on a row of them.
pub fn text_button_width(ui: &Ui, label: &str) -> f32 {
    let font = egui::FontId::proportional(theme::LABEL_SIZE);
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::WHITE);
    (text.size().x + 2. * ui.spacing().button_padding.x).ceil()
}
/// A button with only its name and an arrow joined to it, with no gap, on the background of the
/// text buttons beside it: the name acts and the arrow opens a menu. Answers the response of
/// each half, for the caller to tell what it does; `arrow` is the accessible name of the arrow.
pub fn text_split_button(ui: &mut Ui, label: &str, arrow: &str) -> (Response, Response) {
    let main_width = text_button_width(ui, label);
    let (whole, _) = ui.allocate_exact_size(
        Vec2::new(main_width + SPLIT_ARROW, theme::CONTROL_HEIGHT),
        Sense::hover(),
    );
    let (left, right) = whole.split_left_right_at_x(whole.left() + main_width);
    let main = ui.interact(left, ui.id().with(("split", label)), Sense::click());
    let more = ui.interact(right, ui.id().with(("split_arrow", label)), Sense::click());
    for (response, name) in [(&main, label), (&more, arrow)] {
        register_qa(ui, name, response.rect);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name)
        });
    }
    let half = |response: &Response, left: bool, open: bool| {
        let visuals = ui.style().interact(response);
        let (west, east) = if left { (3, 0) } else { (0, 3) };
        let corners = egui::CornerRadius {
            nw: west,
            sw: west,
            ne: east,
            se: east,
        };
        let fill = if open {
            SPLIT_OPEN
        } else {
            visuals.weak_bg_fill
        };
        ui.painter().rect(
            response.rect,
            corners,
            fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
        if open {
            Color32::WHITE
        } else {
            visuals.text_color()
        }
    };
    let ink = half(&main, true, false);
    ui.painter().text(
        left.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(theme::LABEL_SIZE),
        ink,
    );
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&more));
    let ink = half(&more, false, open);
    let chevron = Rect::from_center_size(right.center(), Vec2::splat(10.));
    draw(ui, chevron, Icon::ChevronDown, ink);
    (main, more)
}
/// Records an unlabeled control under its accessible name, so native QA can click it
/// by the same text a labelled button would show.
pub(crate) fn register_qa(ui: &Ui, label: &str, rect: Rect) {
    register_qa_at(ui.ctx(), label, rect);
}
/// [`register_qa`] for an area that no `Ui` draws, such as a whole panel.
pub(crate) fn register_qa_at(ctx: &egui::Context, label: &str, rect: Rect) {
    #[cfg(test)]
    if QA_CONTROLS_ENABLED.load(std::sync::atomic::Ordering::Relaxed) {
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|data| {
            let controls = data.get_temp_mut_or_default::<(u64, Vec<(String, Rect)>)>(
                egui::Id::new("oxy_native_icon_controls"),
            );
            if controls.0 != frame {
                controls.0 = frame;
                controls.1.clear();
            }
            controls.1.push((label.to_owned(), rect));
        });
    }
    #[cfg(not(test))]
    let _ = (ctx, label, rect);
}
/// Paints `icon` without interaction, for rows and headers that own their own response.
pub fn paint(ui: &Ui, rect: Rect, icon: Icon, color: Color32) {
    draw(ui, rect, icon, color);
}
/// The "{ }" of a script, drawn as lines: two braces around the center of `rect`.
pub fn braces(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.3, color);
    for side in [-1., 1.] {
        let column = c.x + side * 3.6;
        let end = column - side * 1.8;
        let tip = column + side * 1.6;
        let points = vec![
            egui::pos2(end, c.y - 5.5),
            egui::pos2(column, c.y - 4.6),
            egui::pos2(column, c.y - 1.2),
            egui::pos2(tip, c.y),
            egui::pos2(column, c.y + 1.2),
            egui::pos2(column, c.y + 4.6),
            egui::pos2(end, c.y + 5.5),
        ];
        painter.add(egui::Shape::line(points, stroke));
    }
}
/// What [`paint_scaled`] draws: an icon, or the braces of a script.
#[derive(Clone, Copy)]
pub enum Glyph {
    Icon(Icon),
    Braces,
}
/// Paints `glyph` `side` points wide around `center`, as its 14-point drawing grown: the lines
/// grow with it, but thinner than a plain scale would make them (one point of the 14-point
/// drawing for each 1.3 of its usual line), so a big icon keeps the weight of a small one.
pub fn paint_scaled(ui: &Ui, center: Pos2, side: f32, glyph: Glyph, color: Color32) {
    let layer = ui.layer_id();
    let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    let rect = Rect::from_center_size(center, Vec2::splat(14.));
    match glyph {
        Glyph::Icon(icon) => draw(ui, rect, icon, color),
        Glyph::Braces => braces(ui.painter(), rect, color),
    }
    let end = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    let scale = side / 14.;
    // About the center; each shape keeps the clip of the Ui that drew it.
    let transform = egui::emath::TSTransform::new(center.to_vec2() * (1. - scale), scale);
    let thin = 1. / 1.3;
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for index in start.0..end.0 {
            list.mutate_shape(egui::layers::ShapeIdx(index), |clipped| {
                clipped.shape.transform(transform);
                thin_lines(&mut clipped.shape, thin);
            });
        }
    });
}
/// Every line of `shape` `factor` times as wide.
fn thin_lines(shape: &mut egui::Shape, factor: f32) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter_mut().for_each(|s| thin_lines(s, factor)),
        egui::Shape::Circle(circle) => circle.stroke.width *= factor,
        egui::Shape::Ellipse(ellipse) => ellipse.stroke.width *= factor,
        egui::Shape::LineSegment { stroke, .. } => stroke.width *= factor,
        egui::Shape::Path(path) => path.stroke.width *= factor,
        egui::Shape::Rect(rect) => rect.stroke.width *= factor,
        egui::Shape::QuadraticBezier(bezier) => bezier.stroke.width *= factor,
        egui::Shape::CubicBezier(bezier) => bezier.stroke.width *= factor,
        _ => {}
    }
}
/// Icon-only button of `size` points with an accessible name and tooltip.
pub fn small(ui: &mut Ui, icon: Icon, label: &str, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    register_qa(ui, label, rect);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 4., visuals.weak_bg_fill);
    }
    let inner = Rect::from_center_size(rect.center(), Vec2::splat((size - 8.).max(10.)));
    draw(ui, inner, icon, visuals.fg_stroke.color);
    response.on_hover_text(label)
}
/// Native QA uses the real response allocation, including unlabeled accessible icons.
#[cfg(test)]
pub(crate) fn qa_control_rect(ctx: &egui::Context, label: &str) -> Option<Rect> {
    qa_controls(ctx)
        .into_iter()
        .rev()
        .find(|(name, _)| name == label)
        .map(|(_, rect)| rect)
}
/// Every control the frame being drawn registered so far, in the order they were drawn.
#[cfg(test)]
pub(crate) fn qa_controls(ctx: &egui::Context) -> Vec<(String, Rect)> {
    // Benchmarks use a different host and never enable the semantic QA registry.
    QA_CONTROLS_ENABLED.store(true, std::sync::atomic::Ordering::Relaxed);
    ctx.data(|data| {
        data.get_temp::<(u64, Vec<(String, Rect)>)>(egui::Id::new("oxy_native_icon_controls"))
    })
    .filter(|(frame, _)| *frame == ctx.cumulative_frame_nr())
    .map_or_else(Vec::new, |(_, controls)| controls)
}
fn draw(ui: &Ui, r: Rect, icon: Icon, color: Color32) {
    let p = ui.painter();
    let at = |x: f32, y: f32| r.min + Vec2::new(x, y) * r.size();
    let line = |a, b| {
        p.line_segment([a, b], Stroke::new(1.3, color));
    };
    match icon {
        Icon::Inset => {
            for inset in [0.08, 0.31] {
                p.rect_stroke(
                    Rect::from_min_max(at(inset, inset), at(1. - inset, 1. - inset)),
                    0.,
                    Stroke::new(1.4, color),
                    egui::StrokeKind::Inside,
                );
            }
            for (x, y) in [(0.08, 0.08), (0.92, 0.08), (0.92, 0.92), (0.08, 0.92)] {
                line(
                    at(x, y),
                    at(
                        if x < 0.5 { 0.31 } else { 0.69 },
                        if y < 0.5 { 0.31 } else { 0.69 },
                    ),
                );
            }
        }
        Icon::View => {
            p.add(egui::Shape::line(
                vec![
                    at(0.02, 0.5),
                    at(0.26, 0.25),
                    at(0.5, 0.15),
                    at(0.74, 0.25),
                    at(0.98, 0.5),
                    at(0.74, 0.75),
                    at(0.5, 0.85),
                    at(0.26, 0.75),
                    at(0.02, 0.5),
                ],
                Stroke::new(1.3, color),
            ));
            p.circle_stroke(r.center(), 3.2, Stroke::new(1.5, color));
        }
        Icon::Frame => {
            for (x, y, sx, sy) in [
                (0.1, 0.1, 1., 1.),
                (0.9, 0.1, -1., 1.),
                (0.1, 0.9, 1., -1.),
                (0.9, 0.9, -1., -1.),
            ] {
                line(at(x, y), at(x + sx * 0.25, y));
                line(at(x, y), at(x, y + sy * 0.25));
            }
            p.circle_stroke(r.center(), 3., Stroke::new(1.2, color));
        }
        Icon::More => {
            for x in [0.2, 0.5, 0.8] {
                p.circle_filled(at(x, 0.5), 1.8, color);
            }
        }
        Icon::Help => {
            p.circle_stroke(r.center(), 8., Stroke::new(1.4, color));
            p.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                "?",
                egui::FontId::proportional(15.),
                color,
            );
        }
        Icon::Brush => {
            line(at(0.35, 0.67), at(0.8, 0.08));
            line(at(0.49, 0.77), at(0.94, 0.2));
            line(at(0.8, 0.08), at(0.94, 0.2));
            p.add(egui::Shape::convex_polygon(
                vec![
                    at(0.35, 0.62),
                    at(0.57, 0.79),
                    at(0.36, 0.94),
                    at(0.04, 0.96),
                    at(0.2, 0.83),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Eraser => {
            // The slanted block with its band, over the clean line it leaves; 16-unit grid.
            let unit = |x: f32, y: f32| at(x / 16., y / 16.);
            p.add(egui::Shape::closed_line(
                vec![
                    unit(3.5, 9.5),
                    unit(8.5, 3.),
                    unit(13., 6.5),
                    unit(8., 13.),
                    unit(5.5, 13.),
                ],
                Stroke::new(1.4, color),
            ));
            line(unit(6., 6.5), unit(10.5, 10.));
            line(unit(6., 13.), unit(13., 13.));
        }
        Icon::Stamp => {
            // A 14-unit grid, as the other tools.
            let unit = |x: f32, y: f32| at(x / 14., y / 14.);
            let ink = Stroke::new(1.3, color);
            p.circle_stroke(unit(7., 3.3), 2.1 / 14. * r.width(), ink);
            p.line_segment([unit(6., 5.3), unit(5.4, 8.2)], ink);
            p.line_segment([unit(8., 5.3), unit(8.6, 8.2)], ink);
            p.rect_stroke(
                Rect::from_min_max(unit(2.2, 8.2), unit(11.8, 10.8)),
                0.8,
                ink,
                egui::StrokeKind::Middle,
            );
            p.line_segment([unit(2.6, 12.8), unit(11.4, 12.8)], ink);
        }
        Icon::Fill => {
            p.add(egui::Shape::closed_line(
                vec![
                    at(0.12, 0.48),
                    at(0.46, 0.14),
                    at(0.81, 0.48),
                    at(0.46, 0.84),
                ],
                Stroke::new(1.4, color),
            ));
            line(at(0.19, 0.5), at(0.74, 0.5));
            line(at(0.34, 0.26), at(0.2, 0.08));
            p.add(egui::Shape::convex_polygon(
                vec![at(0.88, 0.53), at(0.76, 0.85), at(0.88, 0.96), at(1., 0.85)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Gradient => {
            // A 14-unit grid, as the other tools.
            let unit = |x: f32, y: f32| at(x / 14., y / 14.);
            p.rect_stroke(
                Rect::from_min_max(unit(1.2, 2.2), unit(12.8, 11.8)),
                1.,
                Stroke::new(1.3, color),
                egui::StrokeKind::Middle,
            );
            let filled = Rect::from_min_max(unit(1.2, 2.2), unit(5.2, 11.8));
            p.rect_filled(filled, 0., color);
            for (x, width) in [(7.4, 1.7), (10.2, 0.8)] {
                p.line_segment([unit(x, 2.8), unit(x, 11.2)], Stroke::new(width, color));
            }
        }
        Icon::CubeFace => {
            let unit = |x: f32, y: f32| at(x / 14., y / 14.);
            let outline = [
                unit(7., 0.8),
                unit(12.9, 3.9),
                unit(12.9, 10.1),
                unit(7., 13.2),
                unit(1.1, 10.1),
                unit(1.1, 3.9),
            ];
            let middle = unit(7., 7.);
            p.add(egui::Shape::convex_polygon(
                vec![middle, outline[1], outline[2], outline[3]],
                color,
                Stroke::NONE,
            ));
            p.add(egui::Shape::closed_line(
                outline.to_vec(),
                Stroke::new(1.3, color),
            ));
            p.line_segment([middle, outline[5]], Stroke::new(1.3, color));
        }
        Icon::Shapes => {
            // A 14-unit grid, as the other tools.
            let unit = |x: f32, y: f32| at(x / 14., y / 14.);
            p.rect_stroke(
                Rect::from_min_max(unit(1.2, 1.2), unit(8.8, 8.8)),
                0.8,
                Stroke::new(1.3, color),
                egui::StrokeKind::Middle,
            );
            p.circle_stroke(
                unit(9.4, 9.4),
                3.6 / 14. * r.width(),
                Stroke::new(1.3, color),
            );
        }
        Icon::Sample => {
            p.add(egui::Shape::closed_line(
                vec![
                    at(0.13, 0.83),
                    at(0.63, 0.27),
                    at(0.77, 0.4),
                    at(0.25, 0.95),
                    at(0.05, 0.97),
                ],
                Stroke::new(1.4, color),
            ));
            line(at(0.54, 0.22), at(0.84, 0.49));
            p.circle_filled(at(0.84, 0.16), 3.3, color);
        }
        Icon::PaintSelect => {
            p.rect_stroke(
                Rect::from_min_max(at(0.08, 0.1), at(0.78, 0.76)),
                0.,
                Stroke::new(1.2, color),
                egui::StrokeKind::Inside,
            );
            p.add(egui::Shape::convex_polygon(
                vec![
                    at(0.44, 0.43),
                    at(0.62, 0.96),
                    at(0.73, 0.76),
                    at(0.98, 0.72),
                ],
                color,
                Stroke::new(1., color),
            ));
        }
        Icon::PaintArea => {
            // A 14-unit grid, as the other tools. Ten dashes go around it exactly.
            let unit = |x: f32, y: f32| at(x / 14., y / 14.);
            let around = [
                unit(1.7, 2.7),
                unit(12.3, 2.7),
                unit(12.3, 11.3),
                unit(1.7, 11.3),
                unit(1.7, 2.7),
            ];
            let [dash, gap] = [2.2, 1.64].map(|long| long / 14. * r.width());
            p.extend(egui::Shape::dashed_line(
                &around,
                Stroke::new(1.3, color),
                dash,
                gap,
            ));
        }
        Icon::TextureNew => {
            p.rect_stroke(
                Rect::from_min_max(at(0.08, 0.08), at(0.76, 0.78)),
                0.,
                Stroke::new(1.3, color),
                egui::StrokeKind::Inside,
            );
            for (x, y) in [(0.13, 0.13), (0.43, 0.43)] {
                p.rect_filled(
                    Rect::from_min_size(at(x, y), r.size() * 0.27),
                    0.,
                    color.gamma_multiply(0.5),
                );
            }
            line(at(0.68, 0.82), at(1., 0.82));
            line(at(0.84, 0.66), at(0.84, 0.98));
        }
        Icon::Import | Icon::Export => {
            p.add(egui::Shape::line(
                vec![at(0.1, 0.62), at(0.1, 0.91), at(0.9, 0.91), at(0.9, 0.62)],
                Stroke::new(1.4, color),
            ));
            let (a, b) = if matches!(icon, Icon::Import) {
                (at(0.5, 0.04), at(0.5, 0.71))
            } else {
                (at(0.5, 0.71), at(0.5, 0.04))
            };
            p.arrow(a, b - a, Stroke::new(1.6, color));
        }
        Icon::Collider => {
            let box_rect = Rect::from_min_max(at(0.1, 0.15), at(0.9, 0.85));
            p.rect_stroke(
                box_rect,
                0.,
                Stroke::new(1.5, color),
                egui::StrokeKind::Inside,
            );
            for q in [
                box_rect.left_top(),
                box_rect.left_bottom(),
                box_rect.right_top(),
                box_rect.right_bottom(),
            ] {
                p.rect_filled(Rect::from_center_size(q, Vec2::splat(4.)), 0., color);
            }
            line(at(0.36, 0.5), at(0.64, 0.5));
            line(at(0.5, 0.36), at(0.5, 0.64));
        }
        Icon::Pivot => {
            p.circle_stroke(r.center(), 5., Stroke::new(1.4, color));
            p.circle_filled(r.center(), 2., color);
            p.arrow(
                at(0.5, 0.9),
                at(0.5, 0.04) - at(0.5, 0.9),
                Stroke::new(1.3, color),
            );
            p.arrow(
                at(0.1, 0.5),
                at(0.96, 0.5) - at(0.1, 0.5),
                Stroke::new(1.3, color),
            );
        }
        Icon::Loop => {
            for x in [0.1, 0.9] {
                line(at(x, 0.1), at(x, 0.9));
            }
            for y in [0.1, 0.9] {
                line(at(0.1, y), at(0.9, y));
            }
            p.line_segment([at(0., 0.5), at(1., 0.5)], Stroke::new(2., color));
        }
        Icon::Knife => {
            p.add(egui::Shape::convex_polygon(
                vec![at(0.1, 0.95), at(0.38, 0.25), at(0.62, 0.5)],
                color.gamma_multiply(0.6),
                Stroke::new(1., color),
            ));
            line(at(0.5, 0.35), at(0.86, 0.05));
            line(at(0.58, 0.43), at(0.96, 0.1));
        }
        Icon::Bevel => {
            line(at(0.1, 0.95), at(0.1, 0.1));
            line(at(0.1, 0.1), at(0.95, 0.1));
            let points = (0..=12)
                .map(|i| {
                    let a = i as f32 / 12. * std::f32::consts::FRAC_PI_2;
                    at(0.6 - 0.5 * a.cos(), 0.6 - 0.5 * a.sin())
                })
                .collect();
            p.add(egui::Shape::line(points, Stroke::new(2., color)));
        }
        Icon::Extrude => {
            for y in [0.45, 0.9] {
                p.rect_stroke(
                    Rect::from_min_max(at(0.1, y - 0.3), at(0.7, y)),
                    0.,
                    Stroke::new(1.3, color),
                    egui::StrokeKind::Inside,
                );
            }
            line(at(0.1, 0.45), at(0.1, 0.9));
            line(at(0.7, 0.45), at(0.7, 0.9));
            p.arrow(
                at(0.9, 0.85),
                at(0.9, 0.05) - at(0.9, 0.85),
                Stroke::new(1.5, color),
            );
        }
        Icon::Create => {
            let v = [at(0.1, 0.85), at(0.8, 0.85), at(0.7, 0.1)];
            for i in 0..3 {
                line(v[i], v[(i + 1) % 3]);
                p.circle_filled(v[i], 2., color);
            }
            line(at(0.1, 0.2), at(0.4, 0.2));
            line(at(0.25, 0.05), at(0.25, 0.35));
        }
        Icon::Flip => {
            line(at(0.5, 0.15), at(0.5, 0.85));
            for (a, b) in [(at(0.1, 0.3), at(0.9, 0.3)), (at(0.9, 0.7), at(0.1, 0.7))] {
                p.arrow(a, b - a, Stroke::new(1.4, color));
            }
        }
        Icon::Snap => {
            p.circle_stroke(at(0.15, 0.75), 3., Stroke::new(1.4, color));
            p.circle_filled(at(0.8, 0.25), 3., color);
            p.arrow(
                at(0.3, 0.65),
                at(0.7, 0.35) - at(0.3, 0.65),
                Stroke::new(1.4, color),
            );
        }
        Icon::Object | Icon::Face | Icon::Edge | Icon::Vertex => {
            let points = [
                at(0.05, 0.25),
                at(0.65, 0.4),
                at(0.65, 0.95),
                at(0.05, 0.8),
                at(0.38, 0.02),
                at(0.98, 0.18),
                at(0.98, 0.72),
            ];
            if matches!(icon, Icon::Face) {
                p.add(egui::Shape::convex_polygon(
                    vec![points[0], points[1], points[2], points[3]],
                    color.gamma_multiply(0.65),
                    Stroke::NONE,
                ));
            }
            for [a, b] in [
                [0, 1],
                [1, 2],
                [2, 3],
                [3, 0],
                [0, 4],
                [4, 5],
                [5, 6],
                [6, 2],
                [5, 1],
            ] {
                line(points[a], points[b]);
            }
            if matches!(icon, Icon::Edge) {
                p.line_segment([points[1], points[2]], Stroke::new(2.5, theme::HIGHLIGHT));
            }
            if matches!(icon, Icon::Vertex) {
                p.circle_filled(points[1], 2.6, theme::HIGHLIGHT);
            }
        }
        Icon::Person => {
            p.circle_stroke(at(0.5, 0.28), r.width() * 0.19, Stroke::new(1.3, color));
            p.add(egui::Shape::line(
                (0..=12)
                    .map(|i| {
                        let a = std::f32::consts::PI * (1. + i as f32 / 12.);
                        at(0.5 + 0.34 * a.cos(), 0.94 + 0.4 * a.sin())
                    })
                    .collect(),
                Stroke::new(1.3, color),
            ));
        }
        Icon::Camera => {
            p.rect_stroke(
                Rect::from_min_max(at(0.06, 0.3), at(0.66, 0.78)),
                1.5,
                Stroke::new(1.3, color),
                egui::StrokeKind::Inside,
            );
            p.add(egui::Shape::closed_line(
                vec![
                    at(0.68, 0.46),
                    at(0.94, 0.3),
                    at(0.94, 0.78),
                    at(0.68, 0.62),
                ],
                Stroke::new(1.3, color),
            ));
        }
        Icon::Group => {
            p.add(egui::Shape::closed_line(
                vec![
                    at(0.06, 0.24),
                    at(0.4, 0.24),
                    at(0.5, 0.36),
                    at(0.94, 0.36),
                    at(0.94, 0.84),
                    at(0.06, 0.84),
                ],
                Stroke::new(1.3, color),
            ));
        }
        Icon::Cube => {
            let v = [
                at(0.5, 0.06),
                at(0.92, 0.28),
                at(0.92, 0.72),
                at(0.5, 0.94),
                at(0.08, 0.72),
                at(0.08, 0.28),
                at(0.5, 0.5),
            ];
            p.add(egui::Shape::closed_line(
                v[..6].to_vec(),
                Stroke::new(1.3, color),
            ));
            for i in [5, 1, 3] {
                line(v[6], v[i]);
            }
        }
        Icon::Sphere => {
            p.circle_stroke(r.center(), r.width() * 0.42, Stroke::new(1.3, color));
            p.add(egui::Shape::line(
                (0..=12)
                    .map(|i| {
                        let a = std::f32::consts::PI * i as f32 / 12.;
                        at(0.5 - 0.42 * a.cos(), 0.5 + 0.14 * a.sin())
                    })
                    .collect(),
                Stroke::new(1.1, color),
            ));
        }
        Icon::Plane => {
            p.add(egui::Shape::closed_line(
                vec![at(0.04, 0.72), at(0.3, 0.32), at(0.96, 0.32), at(0.7, 0.72)],
                Stroke::new(1.3, color),
            ));
        }
        Icon::Sprite => {
            p.rect_stroke(
                Rect::from_min_max(at(0.08, 0.12), at(0.92, 0.88)),
                1.5,
                Stroke::new(1.3, color),
                egui::StrokeKind::Inside,
            );
            p.circle_filled(at(0.34, 0.38), r.width() * 0.08, color);
            p.add(egui::Shape::line(
                vec![at(0.12, 0.8), at(0.42, 0.56), at(0.62, 0.7), at(0.88, 0.48)],
                Stroke::new(1.2, color),
            ));
        }
        Icon::Interface => {
            p.rect_stroke(
                Rect::from_min_max(at(0.06, 0.16), at(0.94, 0.84)),
                1.5,
                Stroke::new(1.3, color),
                egui::StrokeKind::Inside,
            );
            p.rect_filled(Rect::from_min_max(at(0.2, 0.42), at(0.62, 0.58)), 1., color);
        }
        Icon::Sound => {
            for (x, h) in [
                (0.12, 0.16),
                (0.32, 0.42),
                (0.52, 0.7),
                (0.72, 0.36),
                (0.9, 0.14),
            ] {
                line(at(x, 0.5 - h / 2.), at(x, 0.5 + h / 2.));
            }
        }
        Icon::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![at(0.22, 0.1), at(0.9, 0.5), at(0.22, 0.9)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            for x in [0.22, 0.6] {
                p.rect_filled(
                    Rect::from_min_max(at(x, 0.12), at(x + 0.18, 0.88)),
                    1.,
                    color,
                );
            }
        }
        Icon::Stop => {
            p.rect_filled(
                Rect::from_min_max(at(0.16, 0.16), at(0.84, 0.84)),
                1.5,
                color,
            );
        }
        Icon::Undo | Icon::Redo => {
            let undo = matches!(icon, Icon::Undo);
            let flip = |x: f32| if undo { x } else { 1. - x };
            let arc: Vec<_> = (0..=12)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 12.;
                    at(flip(0.55 + 0.32 * a.cos()), 0.62 + 0.28 * a.sin())
                })
                .collect();
            p.add(egui::Shape::line(arc, Stroke::new(1.4, color)));
            line(at(flip(0.55), 0.34), at(flip(0.1), 0.34));
            line(at(flip(0.1), 0.34), at(flip(0.3), 0.14));
            line(at(flip(0.1), 0.34), at(flip(0.3), 0.54));
            line(at(flip(0.55), 0.9), at(flip(0.3), 0.9));
        }
        Icon::Eye | Icon::EyeOff => {
            let upper: Vec<_> = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.;
                    at(
                        0.04 + 0.92 * t,
                        0.5 - 0.3 * (std::f32::consts::PI * t).sin(),
                    )
                })
                .collect();
            let lower: Vec<_> = upper
                .iter()
                .map(|q| Pos2::new(q.x, 2. * r.center().y - q.y))
                .collect();
            p.add(egui::Shape::line(upper, Stroke::new(1.3, color)));
            p.add(egui::Shape::line(lower, Stroke::new(1.3, color)));
            p.circle_stroke(r.center(), r.width() * 0.13, Stroke::new(1.3, color));
            if matches!(icon, Icon::EyeOff) {
                p.line_segment([at(0.12, 0.88), at(0.88, 0.12)], Stroke::new(1.5, color));
            }
        }
        Icon::ChevronRight => {
            p.add(egui::Shape::line(
                vec![at(0.36, 0.2), at(0.66, 0.5), at(0.36, 0.8)],
                Stroke::new(1.5, color),
            ));
        }
        Icon::ChevronDown => {
            p.add(egui::Shape::line(
                vec![at(0.2, 0.36), at(0.5, 0.66), at(0.8, 0.36)],
                Stroke::new(1.5, color),
            ));
        }
        Icon::ChevronUp => {
            p.add(egui::Shape::line(
                vec![at(0.2, 0.64), at(0.5, 0.34), at(0.8, 0.64)],
                Stroke::new(1.5, color),
            ));
        }
        Icon::SkipStart => {
            p.line_segment([at(0.2, 0.15), at(0.2, 0.85)], Stroke::new(1.6, color));
            p.add(egui::Shape::convex_polygon(
                vec![at(0.86, 0.15), at(0.86, 0.85), at(0.3, 0.5)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Keyframe => {
            p.add(egui::Shape::convex_polygon(
                vec![at(0.5, 0.1), at(0.9, 0.5), at(0.5, 0.9), at(0.1, 0.5)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Flag => {
            p.line_segment([at(0.22, 0.08), at(0.22, 0.95)], Stroke::new(1.4, color));
            p.add(egui::Shape::convex_polygon(
                vec![at(0.22, 0.1), at(0.88, 0.32), at(0.22, 0.54)],
                color.gamma_multiply(0.45),
                Stroke::new(1.2, color),
            ));
        }
        Icon::Clip => {
            p.rect_stroke(
                Rect::from_min_max(at(0.06, 0.18), at(0.94, 0.82)),
                2.,
                Stroke::new(1.3, color),
                egui::StrokeKind::Inside,
            );
            p.add(egui::Shape::convex_polygon(
                vec![at(0.4, 0.34), at(0.66, 0.5), at(0.4, 0.66)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Plus => {
            p.line_segment([at(0.5, 0.14), at(0.5, 0.86)], Stroke::new(1.5, color));
            p.line_segment([at(0.14, 0.5), at(0.86, 0.5)], Stroke::new(1.5, color));
        }
        Icon::Minus => {
            p.line_segment([at(0.14, 0.5), at(0.86, 0.5)], Stroke::new(1.5, color));
        }
        Icon::Close => {
            p.line_segment([at(0.2, 0.2), at(0.8, 0.8)], Stroke::new(1.5, color));
            p.line_segment([at(0.8, 0.2), at(0.2, 0.8)], Stroke::new(1.5, color));
        }
        Icon::Check => {
            p.add(egui::Shape::line(
                vec![at(0.12, 0.52), at(0.4, 0.8), at(0.9, 0.2)],
                Stroke::new(1.6, color),
            ));
        }
        Icon::Bolt => {
            p.add(egui::Shape::closed_line(
                vec![
                    at(0.6, 0.04),
                    at(0.16, 0.56),
                    at(0.46, 0.56),
                    at(0.38, 0.96),
                    at(0.84, 0.42),
                    at(0.54, 0.42),
                ],
                Stroke::new(1.3, color),
            ));
        }
        Icon::Data => {
            use std::f32::consts::{PI, TAU};
            let ellipse = |y: f32, from: f32, to: f32| -> Vec<Pos2> {
                (0..=16)
                    .map(|i| {
                        let a = from + (to - from) * i as f32 / 16.;
                        at(0.5 + 0.38 * a.cos(), y + 0.13 * a.sin())
                    })
                    .collect()
            };
            p.add(egui::Shape::closed_line(
                ellipse(0.22, 0., TAU),
                Stroke::new(1.3, color),
            ));
            for y in [0.5, 0.78] {
                p.add(egui::Shape::line(
                    ellipse(y, 0., PI),
                    Stroke::new(1.3, color),
                ));
            }
            line(at(0.12, 0.22), at(0.12, 0.78));
            line(at(0.88, 0.22), at(0.88, 0.78));
        }
        Icon::Branch => {
            line(at(0.5, 0.95), at(0.5, 0.55));
            for x in [0.14, 0.86] {
                p.arrow(
                    at(0.5, 0.55),
                    at(x, 0.1) - at(0.5, 0.55),
                    Stroke::new(1.3, color),
                );
            }
        }
        Icon::Action => {
            p.rect_stroke(
                Rect::from_min_max(at(0.08, 0.08), at(0.92, 0.92)),
                3.,
                Stroke::new(1.3, color),
                egui::StrokeKind::Inside,
            );
            p.add(egui::Shape::closed_line(
                vec![at(0.4, 0.3), at(0.7, 0.5), at(0.4, 0.7)],
                Stroke::new(1.3, color),
            ));
        }
        Icon::Flow => {
            line(at(0.14, 0.1), at(0.14, 0.9));
            for y in [0.2, 0.5, 0.8] {
                p.arrow(
                    at(0.14, y),
                    at(0.92, y) - at(0.14, y),
                    Stroke::new(1.3, color),
                );
            }
        }
        Icon::Game => {
            // A gamepad drawn on a 14-unit grid: body and grips, a cross and a button.
            let unit = |x: f32, y: f32| at(x / 14., y / 14.);
            let arc = |cx: f32, cy: f32, radius: f32, from: f32, to: f32| -> Vec<Pos2> {
                (0..=6)
                    .map(|i| {
                        let a = (from + (to - from) * i as f32 / 6.).to_radians();
                        unit(cx + radius * a.cos(), cy + radius * a.sin())
                    })
                    .collect()
            };
            let mut body = arc(10., 7.5, 3., -90., 0.);
            body.extend(arc(11.2, 8.67, 1.8, 0., 141.));
            body.extend([unit(8.8, 8.5), unit(5.2, 8.5)]);
            body.extend(arc(2.8, 8.67, 1.8, 39., 180.));
            body.extend(arc(4., 7.5, 3., 180., 270.));
            p.add(egui::Shape::closed_line(body, Stroke::new(1.3, color)));
            line(unit(4.3, 6.), unit(4.3, 7.8));
            line(unit(3.4, 6.9), unit(5.2, 6.9));
            p.circle_filled(unit(9.8, 6.8), r.width() * 0.08, color);
        }
        Icon::Keyboard => {
            p.rect_stroke(
                Rect::from_min_max(at(0.04, 0.22), at(0.96, 0.8)),
                2.,
                Stroke::new(1.3, color),
                egui::StrokeKind::Inside,
            );
            for x in [0.24, 0.41, 0.58, 0.75] {
                p.circle_filled(at(x, 0.42), 0.9, color);
            }
            line(at(0.3, 0.62), at(0.7, 0.62));
        }
        Icon::Variables => {
            // Curly braces on a 16-unit grid; the right one mirrors the left.
            let left = [
                (5.5, 2.5),
                (4.3, 2.8),
                (3.7, 3.5),
                (3.5, 4.5),
                (3.5, 6.1),
                (3.1, 7.3),
                (2.1, 8.),
                (3.1, 8.7),
                (3.5, 9.9),
                (3.5, 11.5),
                (3.7, 12.5),
                (4.3, 13.2),
                (5.5, 13.5),
            ];
            for mirrored in [false, true] {
                let points = left
                    .iter()
                    .map(|&(x, y)| at(if mirrored { 16. - x } else { x } / 16., y / 16.))
                    .collect();
                p.add(egui::Shape::line(points, Stroke::new(1.3, color)));
            }
        }
        Icon::Book => {
            p.add(egui::Shape::closed_line(
                vec![at(0.5, 0.22), at(0.5, 0.9), at(0.06, 0.8), at(0.06, 0.12)],
                Stroke::new(1.3, color),
            ));
            p.add(egui::Shape::closed_line(
                vec![at(0.5, 0.22), at(0.94, 0.12), at(0.94, 0.8), at(0.5, 0.9)],
                Stroke::new(1.3, color),
            ));
        }
        Icon::Logic => {
            for rect in [
                Rect::from_min_max(at(0.04, 0.12), at(0.4, 0.42)),
                Rect::from_min_max(at(0.6, 0.58), at(0.96, 0.88)),
            ] {
                p.rect_stroke(rect, 1.5, Stroke::new(1.3, color), egui::StrokeKind::Inside);
            }
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [at(0.4, 0.27), at(0.62, 0.27), at(0.38, 0.73), at(0.6, 0.73)],
                false,
                Color32::TRANSPARENT,
                Stroke::new(1.3, color),
            ));
        }
        Icon::Trash => {
            line(at(0.1, 0.22), at(0.9, 0.22));
            p.add(egui::Shape::line(
                vec![at(0.36, 0.22), at(0.4, 0.08), at(0.6, 0.08), at(0.64, 0.22)],
                Stroke::new(1.3, color),
            ));
            p.add(egui::Shape::line(
                vec![at(0.2, 0.22), at(0.26, 0.94), at(0.74, 0.94), at(0.8, 0.22)],
                Stroke::new(1.3, color),
            ));
            line(at(0.42, 0.4), at(0.42, 0.78));
            line(at(0.58, 0.4), at(0.58, 0.78));
        }
        Icon::Folder => {
            p.add(egui::Shape::closed_line(
                vec![
                    at(0.06, 0.2),
                    at(0.38, 0.2),
                    at(0.48, 0.32),
                    at(0.94, 0.32),
                    at(0.94, 0.86),
                    at(0.06, 0.86),
                ],
                Stroke::new(1.3, color),
            ));
        }
        Icon::Search => {
            p.circle_stroke(at(0.42, 0.42), r.width() * 0.3, Stroke::new(1.4, color));
            p.line_segment([at(0.64, 0.64), at(0.92, 0.92)], Stroke::new(1.6, color));
        }
        Icon::Examples => {
            for (x, y) in [(0.08, 0.08), (0.56, 0.08), (0.08, 0.56), (0.56, 0.56)] {
                p.rect_stroke(
                    Rect::from_min_max(at(x, y), at(x + 0.36, y + 0.36)),
                    1.,
                    Stroke::new(1.3, color),
                    egui::StrokeKind::Inside,
                );
            }
        }
        Icon::List => {
            for y in [3.5, 7., 10.5] {
                p.circle_filled(at(2. / 14., y / 14.), r.width() * 0.9 / 14., color);
                line(at(5. / 14., y / 14.), at(12.5 / 14., y / 14.));
            }
        }
        Icon::Track => {
            p.add(egui::Shape::line(
                vec![
                    at(0.06, 0.8),
                    at(0.28, 0.8),
                    at(0.5, 0.46),
                    at(0.7, 0.46),
                    at(0.94, 0.16),
                ],
                Stroke::new(1.3, color),
            ));
            p.circle_stroke(at(0.3, 0.58), r.width() * 0.09, Stroke::new(1.3, color));
            line(at(0.66, 0.8), at(0.94, 0.8));
        }
        Icon::Console => {
            p.rect_stroke(
                Rect::from_min_max(at(0.06, 0.14), at(0.94, 0.86)),
                1.5,
                Stroke::new(1.3, color),
                egui::StrokeKind::Inside,
            );
            p.add(egui::Shape::line(
                vec![at(0.24, 0.36), at(0.4, 0.5), at(0.24, 0.64)],
                Stroke::new(1.3, color),
            ));
            line(at(0.5, 0.66), at(0.74, 0.66));
        }
        Icon::AlignLeft | Icon::AlignCenter | Icon::AlignRight => {
            // Four lines on a 14-unit grid; the short ones lean to the side the text sits.
            let unit = |x: f32, y: f32| at(x / 14., y / 14.);
            let start = match icon {
                Icon::AlignLeft => 2.,
                Icon::AlignCenter => 4.,
                _ => 6.,
            };
            for y in [3., 9.] {
                line(unit(2., y), unit(12., y));
            }
            for y in [6., 12.] {
                line(unit(start, y), unit(start + 6., y));
            }
        }
        Icon::Agent => {
            // A robot head on a 14-unit grid: the face, an antenna and two eyes.
            let unit = |x: f32, y: f32| at(x / 14., y / 14.);
            p.rect_stroke(
                Rect::from_min_max(unit(2.5, 4.), unit(11.5, 11.)),
                2.,
                Stroke::new(1.3, color),
                egui::StrokeKind::Middle,
            );
            line(unit(7., 1.8), unit(7., 4.));
            for x in [5., 9.] {
                p.circle_filled(unit(x, 7.2), r.width() * 0.07, color);
            }
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            // A magnifier on a 16-unit grid, with a minus, and a plus to zoom in.
            let unit = |x: f32, y: f32| at(x / 16., y / 16.);
            p.circle_stroke(unit(7., 7.), r.width() * 0.28, Stroke::new(1.4, color));
            p.line_segment(
                [unit(10.5, 10.5), unit(14.5, 14.5)],
                Stroke::new(1.6, color),
            );
            line(unit(5., 7.), unit(9., 7.));
            if matches!(icon, Icon::ZoomIn) {
                line(unit(7., 5.), unit(7., 9.));
            }
        }
        Icon::FitWidth => {
            // Four corners pulled out to the edges: the whole length in view.
            let unit = |x: f32, y: f32| at(x / 16., y / 16.);
            for (corner, across, down) in [
                ((2., 2.), (6., 2.), (2., 6.)),
                ((14., 2.), (10., 2.), (14., 6.)),
                ((2., 14.), (6., 14.), (2., 10.)),
                ((14., 14.), (10., 14.), (14., 10.)),
            ] {
                line(unit(corner.0, corner.1), unit(across.0, across.1));
                line(unit(corner.0, corner.1), unit(down.0, down.1));
            }
        }
        Icon::Ghost => {
            // Two outlined figures, one behind the other: a pose and its ghost.
            for (dx, alpha) in [(0.18, 0.45), (0., 1.)] {
                let ink = color.gamma_multiply(alpha);
                p.circle_stroke(at(0.42 + dx, 0.22), r.width() * 0.13, Stroke::new(1.2, ink));
                p.rect_stroke(
                    Rect::from_min_max(at(0.26 + dx, 0.42), at(0.58 + dx, 0.92)),
                    2.,
                    Stroke::new(1.2, ink),
                    egui::StrokeKind::Middle,
                );
            }
        }
        Icon::Trail => {
            // A curve through small dots, with a big dot at each end.
            let points: Vec<_> = (0..=8)
                .map(|i| {
                    let t = i as f32 / 8.;
                    at(0.1 + 0.8 * t, 0.85 - 0.7 * t * t)
                })
                .collect();
            p.add(egui::Shape::line(points.clone(), Stroke::new(1.2, color)));
            for point in &points[2..7] {
                p.circle_filled(*point, 1., color);
            }
            for point in [points[0], points[8]] {
                p.circle_stroke(point, r.width() * 0.1, Stroke::new(1.3, color));
            }
        }
        Icon::Curve => {
            // An S through three clicked points: round ones at the ends, a square in the middle.
            let points: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.;
                    let wave = (t * std::f32::consts::TAU).sin();
                    at(0.12 + 0.76 * t, 0.5 - 0.3 * wave)
                })
                .collect();
            p.add(egui::Shape::line(points.clone(), Stroke::new(1.3, color)));
            for point in [points[0], points[16]] {
                p.circle_filled(point, r.width() * 0.09, color);
            }
            p.rect_filled(
                Rect::from_center_size(points[8], Vec2::splat(r.width() * 0.17)),
                0.,
                color,
            );
        }
        Icon::Proportional => {
            // A point with the arcs of its reach around it, the outer one fainter; 16-unit grid.
            let unit = r.width() / 16.;
            let arc = |center: Pos2, radius: f32, from: f32, to: f32, ink: Color32| {
                let points: Vec<Pos2> = (0..=12)
                    .map(|i| {
                        let angle = (from + (to - from) * i as f32 / 12.).to_radians();
                        center + Vec2::angled(angle) * radius * unit
                    })
                    .collect();
                p.add(egui::Shape::line(points, Stroke::new(1.3, ink)));
            };
            p.circle_filled(r.center(), 1.6 * unit, color);
            arc(r.center(), 5.4, -135., -45., color);
            arc(r.center(), 5.4, 45., 135., color);
            arc(
                at(0.5, 0.53),
                8.4,
                -135.6,
                -44.4,
                color.gamma_multiply(0.55),
            );
        }
        Icon::FalloffSmooth | Icon::FalloffRound | Icon::FalloffSharp => {
            use oxy_core::geometry::proportional::Falloff;
            let falloff = match icon {
                Icon::FalloffSmooth => Falloff::Smooth,
                Icon::FalloffRound => Falloff::Round,
                _ => Falloff::Sharp,
            };
            // The shape itself, from the selection (top left) to the edge of the radius.
            let points: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.;
                    at(0.04 + 0.92 * t, 0.14 + 0.72 * (1. - falloff.weight(t)))
                })
                .collect();
            p.add(egui::Shape::line(points, Stroke::new(1.4, color)));
        }
        Icon::Move => {
            for end in [at(0.5, 0.), at(1., 0.5), at(0.5, 1.), at(0., 0.5)] {
                p.arrow(r.center(), end - r.center(), Stroke::new(1.5, color));
            }
        }
        Icon::Rotate => {
            let points: Vec<_> = (0..=18)
                .map(|i| {
                    let a = i as f32 / 18. * 5.3;
                    r.center() + Vec2::angled(a) * 8.
                })
                .collect();
            p.add(egui::Shape::line(points.clone(), Stroke::new(1.5, color)));
            p.arrow(points[17], points[18] - points[17], Stroke::new(1.5, color));
        }
        Icon::Scale => {
            p.rect_stroke(
                Rect::from_min_max(at(0.03, 0.55), at(0.45, 0.97)),
                0.,
                Stroke::new(1.3, color),
                egui::StrokeKind::Inside,
            );
            p.arrow(
                at(0.4, 0.6),
                at(0.93, 0.07) - at(0.4, 0.6),
                Stroke::new(1.5, color),
            );
        }
    }
}
