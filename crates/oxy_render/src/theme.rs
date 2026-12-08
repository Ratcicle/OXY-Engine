//! Editor and player appearance: neutral greys, one desaturated blue accent and compact controls.
//! UI code uses these semantic tokens instead of literal colours. Viewport overlays keep
//! pure white/black where they only need contrast against an arbitrary scene.
use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Vec2};
use std::sync::Arc;

// Surfaces, from the deepest (inputs, canvases) to the most raised (menus, notices).
pub const BG_BASE: Color32 = Color32::from_rgb(24, 24, 26);
pub const BG_PANEL: Color32 = Color32::from_rgb(36, 36, 38);
pub const BG_WINDOW: Color32 = Color32::from_rgb(42, 42, 45);
pub const BG_RAISED: Color32 = Color32::from_rgb(47, 47, 51);
pub const BG_HEADER: Color32 = Color32::from_rgb(58, 58, 63);
pub const BORDER: Color32 = Color32::from_rgb(62, 62, 67);
pub const GRID: Color32 = Color32::from_rgb(44, 44, 47);

pub const TEXT: Color32 = Color32::from_rgb(222, 222, 224);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(150, 150, 156);

/// The single accent: selection, focus, primary action and editing overlays.
pub const ACCENT: Color32 = Color32::from_rgb(86, 140, 205);
/// Lighter accent for thin strokes and overlays drawn over the 3D scene.
pub const ACCENT_BRIGHT: Color32 = Color32::from_rgb(132, 178, 236);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(48, 74, 108);
/// Text over [`ACCENT_SOFT`]: the name of a lit button, the notes of a selected row.
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(185, 211, 243);
pub const ACCENT_FILL: Color32 = Color32::from_rgba_unmultiplied_const(86, 140, 205, 28);

pub const WARNING: Color32 = Color32::from_rgb(224, 184, 104);
pub const ERROR: Color32 = Color32::from_rgb(232, 112, 112);
pub const SUCCESS: Color32 = Color32::from_rgb(122, 196, 140);
/// Hovered or active handle, marker or edge. Distinct from selection.
pub const HIGHLIGHT: Color32 = Color32::from_rgb(240, 196, 92);
/// Dashed fold of a selected face, a shade lighter so it reads over the selection tint.
pub const FOLD_LINE: Color32 = Color32::from_rgb(255, 210, 122);

// Spatial axes: X red, Y green, Z blue.
pub const AXIS_X: Color32 = Color32::from_rgb(232, 104, 108);
pub const AXIS_Y: Color32 = Color32::from_rgb(124, 206, 144);
pub const AXIS_Z: Color32 = Color32::from_rgb(110, 156, 236);
pub const AXES: [Color32; 3] = [AXIS_X, AXIS_Y, AXIS_Z];

/// The Studio's neutral stage and its grid.
pub const STUDIO_STAGE: Color32 = Color32::from_rgb(46, 46, 50);
pub const STUDIO_GRID: Color32 = Color32::from_rgb(68, 68, 74);
/// Grid of the Studio over the scene's own background, which may be bright: see-through.
pub const STUDIO_SKY_GRID: Color32 = Color32::from_rgba_unmultiplied_const(30, 30, 40, 140);
/// Every piece in the Studio's Sólido, before the usual shading: the form without the painting.
pub const STUDIO_SOLID: Color32 = Color32::from_rgb(194, 199, 196);
/// Edges drawn over the pieces in the Studio: dark, to read on a painting and on Sólido.
pub const STUDIO_EDGE: Color32 = Color32::from_rgb(42, 45, 43);
/// Edges of the Studio's Aramado, alone on the stage.
pub const STUDIO_WIRE: Color32 = Color32::from_rgb(230, 230, 234);
/// Orientation disc in the corner of the Studio's view.
pub const ORIENTATION_DISC: Color32 = Color32::from_rgba_unmultiplied_const(20, 20, 22, 140);
pub const ORIENTATION_X: Color32 = Color32::from_rgb(224, 102, 102);
pub const ORIENTATION_Y: Color32 = Color32::from_rgb(124, 192, 124);
pub const ORIENTATION_Z: Color32 = Color32::from_rgb(111, 159, 224);
pub const ORIENTATION_INK: Color32 = Color32::from_rgb(20, 20, 22);
/// The ready-made view the camera is in, in the view menu.
pub const VIEW_ACTIVE: Color32 = Color32::from_rgb(47, 91, 140);
/// Track behind the two-way choices of the view menu.
pub const VIEW_TRACK: Color32 = Color32::from_rgb(30, 30, 32);
pub const VIEW_SHORTCUT: Color32 = Color32::from_rgb(180, 180, 186);
/// Note under the paint palette: it warns of a consequence, so it reads above the muted hints.
pub const PALETTE_NOTE: Color32 = Color32::from_rgb(196, 196, 202);
/// The Animação tab's onion skin: warm before the cursor, blue after it.
pub const GHOST_BEFORE: Color32 = Color32::from_rgb(224, 112, 90);
pub const GHOST_AFTER: Color32 = Color32::from_rgb(111, 160, 224);
/// The path a piece travels (Rastro) and its dots.
pub const TRAIL: Color32 = Color32::from_rgb(242, 210, 122);
/// Desenhar curva: the drawn line, its points and samples.
pub const CURVE: Color32 = Color32::from_rgb(242, 210, 122);
/// The middle of a clicked point, inside its ring.
pub const CURVE_POINT: Color32 = Color32::from_rgb(20, 20, 22);
/// The middle line or the axis of a curve, and the tab it is moved by.
pub const CURVE_LINE: Color32 = Color32::from_rgb(185, 198, 216);
pub const CURVE_TAB: Color32 = Color32::from_rgb(58, 74, 96);
/// What the curve cannot be built with: spans that cross, samples past the axis.
pub const CURVE_ERROR: Color32 = Color32::from_rgb(229, 83, 75);
/// Gravar ao mover while it is on: its button and the dot of the status line.
pub const RECORD: Color32 = Color32::from_rgb(224, 112, 90);
pub const RECORD_FILL: Color32 = Color32::from_rgb(74, 42, 38);
pub const RECORD_BORDER: Color32 = Color32::from_rgb(140, 74, 62);
/// The span of the selected keys on the ruler, with a handle at each end.
pub const KEY_SPAN: Color32 = Color32::from_rgb(224, 184, 104);

/// Collapsible blocks in the inspector.
pub const CARD_FILL: Color32 = Color32::from_rgb(42, 42, 45);
pub const CARD_BORDER: Color32 = Color32::from_rgb(56, 56, 61);
pub const CARD_RADIUS: u8 = 6;
/// Shell bars, in points before interface scale. Sizes follow a 4-point grid.
pub const TOPBAR_HEIGHT: f32 = 48.;
pub const STATUS_HEIGHT: f32 = 26.;
pub const PANEL_HEADER_HEIGHT: f32 = 36.;
/// Width of the label column in property rows.
pub const LABEL_COLUMN: f32 = 96.;

/// Height of toolbar rows and icon buttons, in points before interface scale.
pub const CONTROL_HEIGHT: f32 = 24.;
pub const ICON_SIZE: f32 = 16.;
pub const LABEL_SIZE: f32 = 12.5;

/// Font family of the Medium weight, for titles, active choices and primary actions.
pub const MEDIUM: &str = "medium";

/// IBM Plex Sans at `size` in the Medium weight.
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}

/// IBM Plex Sans for the interface and IBM Plex Mono for code and logs (SIL OFL 1.1, see
/// `licenses/`). egui's bundled fonts stay behind them for symbols and emoji.
fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        (
            "IBMPlexSans-Regular",
            &include_bytes!("../fonts/IBMPlexSans-Regular.ttf")[..],
        ),
        (
            "IBMPlexSans-Medium",
            &include_bytes!("../fonts/IBMPlexSans-Medium.ttf")[..],
        ),
        (
            "IBMPlexMono-Regular",
            &include_bytes!("../fonts/IBMPlexMono-Regular.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    }
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, font) in [
        (FontFamily::Proportional, "IBMPlexSans-Regular"),
        (FontFamily::Monospace, "IBMPlexMono-Regular"),
    ] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, font.into());
    }
    let medium = std::iter::once("IBMPlexSans-Medium".to_owned())
        .chain(std::iter::once("IBMPlexSans-Regular".to_owned()))
        .chain(fallback)
        .collect();
    fonts
        .families
        .insert(FontFamily::Name(MEDIUM.into()), medium);
    fonts
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    let mut style = (*ctx.style()).clone();
    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BG_PANEL;
    v.window_fill = BG_WINDOW;
    v.extreme_bg_color = BG_BASE;
    v.faint_bg_color = Color32::from_rgb(40, 40, 43);
    v.code_bg_color = BG_BASE;
    v.window_stroke = Stroke::new(1., BORDER);
    v.window_corner_radius = CornerRadius::same(4);
    v.menu_corner_radius = CornerRadius::same(4);
    v.hyperlink_color = ACCENT_BRIGHT;
    v.warn_fg_color = WARNING;
    v.error_fg_color = ERROR;
    v.selection.bg_fill = ACCENT_SOFT;
    v.selection.stroke = Stroke::new(1., ACCENT_BRIGHT);
    let radius = CornerRadius::same(3);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = BG_PANEL;
    w.noninteractive.weak_bg_fill = BG_PANEL;
    w.noninteractive.bg_stroke = Stroke::new(1., BORDER);
    w.noninteractive.fg_stroke = Stroke::new(1., TEXT_MUTED);
    w.inactive.bg_fill = Color32::from_rgb(52, 52, 56);
    w.inactive.weak_bg_fill = Color32::from_rgb(48, 48, 52);
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1., TEXT);
    w.hovered.bg_fill = Color32::from_rgb(64, 64, 69);
    w.hovered.weak_bg_fill = Color32::from_rgb(60, 60, 65);
    w.hovered.bg_stroke = Stroke::new(1., Color32::from_rgb(84, 84, 90));
    w.hovered.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    w.active.bg_fill = Color32::from_rgb(72, 72, 78);
    w.active.weak_bg_fill = Color32::from_rgb(72, 72, 78);
    w.active.bg_stroke = Stroke::new(1., ACCENT);
    w.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    w.open.bg_fill = BG_RAISED;
    w.open.weak_bg_fill = BG_RAISED;
    w.open.bg_stroke = Stroke::new(1., BORDER);
    w.open.fg_stroke = Stroke::new(1., TEXT);
    for widget in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        widget.corner_radius = radius;
        widget.expansion = 0.;
    }
    style.spacing.item_spacing = Vec2::new(6., 4.);
    style.spacing.button_padding = Vec2::new(6., 3.);
    style.spacing.interact_size.y = 20.;
    style.spacing.menu_margin = egui::Margin::same(4);
    style.spacing.window_margin = egui::Margin::same(8);
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(13.));
    style.text_styles.insert(TextStyle::Heading, medium(16.));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(11.));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(12.));
    ctx.set_style(style);
}
