//! The options of the paint tools: what each tool takes, what the row shows of it and what goes
//! into the Opções menu when the row is short.
use crate::studio::PaintTool;
use crate::{icons, theme, widgets};
use egui::{Color32, Rect, RichText, Sense, Ui, Vec2};
use oxy_core::painting::{Brush, BrushShape, Flip, PixelBox, ShapeKind, gradient::MAX_BANDS};

/// The radius of the brush the interface gives, in pixels of the texture.
pub(crate) const RADIUS: std::ops::RangeInclusive<f32> = 0.5..=64.;
/// The thickness of the outline of a shape the interface gives, in pixels of the texture.
pub(crate) const THICKNESS: std::ops::RangeInclusive<u32> = 1..=64;
/// How many bands a gradient in bands has.
pub(crate) const BANDS: std::ops::RangeInclusive<u32> = 2..=MAX_BANDS;
/// Width of the field of the radius, and of a field that shows a percentage.
/// Each as wide as its longest text asks for: "12.5 px" and "100%".
const FIELD: f32 = 58.;
const PERCENT_FIELD: f32 = 48.;
/// Space between two controls of the row: the name of an option and its field.
pub(crate) const SPACING: f32 = 4.;
/// Space between two options of the row, on top of the spacing between two controls.
const GROUP_GAP: f32 = 6.;
/// The same between two buttons of Selecionar área, which stand closer.
const BUTTON_GAP: f32 = 2.;
/// The line between two groups of those buttons, with what it keeps at each side of it on top of
/// the space between two buttons, and its height.
const DIVIDER: Vec2 = Vec2::new(9., 18.);
/// Side of the box of a check, and the space before its label.
const CHECK: f32 = 14.;
const CHECK_GAP: f32 = 6.;

pub(crate) const FACE_LOCK: &str = "Só nas faces selecionadas";
const FACE_LOCK_TIP: &str = "Com faces selecionadas, o pincel, a borracha, o carimbo, a \
                             linha, o preencher, o gradiente e as formas só mudam os pixels \
                             dessas faces.";
const RADIUS_TIP: &str = "Raio em pixels da textura, independente do zoom ([ e ]).";
const OPACITY_TIP: &str = "Força da tinta: uma só demão por traço, forma ou gradiente, por \
                           cima da transparência da cor.";
const THICKNESS_TIP: &str = "Espessura do contorno em pixels da textura, para dentro da forma.";
const FILLED_TIP: &str = "Vale com Contorno.";
const END_TIP: &str = "Até onde o gradiente vai: até a segunda cor, ou até sumir.";
const BANDS_TIP: &str = "Faixas de cor lisa, de 2 a 256, em vez da passagem contínua.";
const NO_BANDS_TIP: &str = "Vale com Faixas.";
const WHERE_TIP: &str = "O que o gradiente pinta: a face onde o arraste começa ou a peça inteira. \
                         Com Só nas faces selecionadas, pinta as faces selecionadas.";
const STAMP_TIPS: [&str; 2] = [
    "A origem anda junto com o traço.",
    "Cada traço começa de novo no ponto marcado.",
];
const SOFTNESS_TIP: &str = "Quanto do pincel desbota até a borda: 0% é inteiro, 100% desbota \
                            desde o centro.";

/// The buttons of Selecionar área.
pub(crate) const COPY: &str = "Copiar";
pub(crate) const CUT: &str = "Cortar";
pub(crate) const PASTE: &str = "Colar";
pub(crate) const ERASE: &str = "Apagar";
pub(crate) const TURN: &str = "Girar 90°";
pub(crate) const FLIP_ACROSS: &str = "Espelhar ↔";
pub(crate) const FLIP_DOWN: &str = "Espelhar ↕";
pub(crate) const LAND: &str = "Pousar";
pub(crate) const GIVE_UP: &str = "Desistir";
pub(crate) const NO_AREA_TIP: &str = "Marque uma área primeiro.";
pub(crate) const NO_COPY_TIP: &str = "Copie ou corte uma área primeiro.";
/// Desistir with a pasted piece, which came from nowhere of the image.
pub(crate) const DISCARD_TIP: &str = "Descarta o pedaço colado (Esc).";

pub(crate) use oxy_core::studio::paint::FillMode;

/// What the editor's preferences keep of the options between sessions (never the project).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeptOptions {
    /// What Formas draws, filled or only its outline, and how thick the outline is in pixels
    /// of the texture.
    pub(crate) shape: ShapeKind,
    pub(crate) outline: bool,
    pub(crate) thickness: u32,
    /// Gradiente goes to transparent, or to the second colour.
    pub(crate) fade: bool,
    /// Gradiente in flat bands, and how many.
    pub(crate) banded: bool,
    pub(crate) bands: u32,
    /// Gradiente paints the whole piece, or only the face where the drag starts.
    pub(crate) whole_piece: bool,
    /// Carimbo in Fixo, where every stroke starts at the marked pixel, or in Alinhado.
    pub(crate) stamp_fixed: bool,
}
impl Default for KeptOptions {
    fn default() -> Self {
        Self {
            shape: ShapeKind::Rect,
            outline: false,
            thickness: 2,
            fade: false,
            banded: false,
            bands: 4,
            whole_piece: false,
            stamp_fixed: false,
        }
    }
}

/// How the tools paint, besides the two colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PaintOptions {
    /// Half the width of the brush, in pixels of the texture.
    pub(crate) radius: f32,
    /// From 0.01 to 1.
    pub(crate) opacity: f32,
    /// From 0 to 1.
    pub(crate) softness: f32,
    pub(crate) shape: BrushShape,
    /// Painting stays inside the selected faces, while there are any.
    pub(crate) face_lock: bool,
    pub(crate) fill: FillMode,
    /// How far from the clicked colour, per channel, a fill still takes a pixel.
    pub(crate) tolerance: u8,
    pub(crate) kept: KeptOptions,
}
impl Default for PaintOptions {
    fn default() -> Self {
        Self {
            radius: 7.,
            opacity: 1.,
            softness: 0.,
            shape: BrushShape::Round,
            face_lock: false,
            fill: FillMode::Connected,
            tolerance: 0,
            kept: KeptOptions::default(),
        }
    }
}
impl PaintOptions {
    /// The brush the core lays a stroke with.
    pub(crate) fn brush(&self) -> Brush {
        Brush {
            radius: self.radius,
            shape: self.shape,
            opacity: self.opacity.clamp(0., 1.),
            softness: self.softness.clamp(0., 1.),
        }
    }
    /// `[` and `]`: the next smaller or larger radius, by whole pixels, in larger steps for
    /// larger brushes.
    pub(crate) fn step_radius(&mut self, larger: bool) {
        let radius = self.radius;
        // The step of the stretch the radius moves into, so that going up and coming back
        // stop at the same sizes.
        let step = |from: f32| {
            if from < 10. {
                1.
            } else if from < 32. {
                2.
            } else {
                4.
            }
        };
        let next = if larger {
            if radius < 1. {
                1.
            } else {
                radius.floor() + step(radius.floor())
            }
        } else if radius <= 1. {
            *RADIUS.start()
        } else {
            let from = radius.ceil();
            (from - step(from - 1.)).max(1.)
        };
        self.radius = next.clamp(*RADIUS.start(), *RADIUS.end());
    }
}

/// One option of the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Radius,
    Opacity,
    Softness,
    Shape,
    FillMode,
    /// Formas: Retângulo or Elipse, Cheia or Contorno, and the thickness of the outline.
    ShapeKind,
    ShapeOutline,
    Thickness,
    /// Gradiente: Segunda cor or Transparente, the bands, and what it paints.
    GradientEnd,
    Bands,
    Where,
    /// Carimbo: Alinhado or Fixo.
    StampMode,
    FaceLock,
    /// Selecionar área: a button, and the line between two groups of them.
    Area(AreaAction),
    Divider,
}

/// What a button of the row asks of the area and of the piece that floats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AreaAction {
    Copy,
    Cut,
    Paste,
    Erase,
    Turn,
    Flip(Flip),
    Land,
    GiveUp,
}
impl AreaAction {
    /// The text of its button, and the hover text.
    fn texts(self) -> [&'static str; 2] {
        match self {
            Self::Copy => [COPY, "Copia os pixels da área (Ctrl+C)."],
            Self::Cut => [
                CUT,
                "Copia os pixels da área e deixa o lugar transparente (Ctrl+X).",
            ],
            Self::Paste => [
                PASTE,
                "Põe o pedaço copiado sobre a textura, solto, para você levar ao lugar (Ctrl+V). \
                 Se o Ctrl+V não responder, use este botão.",
            ],
            Self::Erase => [ERASE, "Deixa transparentes os pixels da área (Delete)."],
            Self::Turn => [TURN, "Girar 90° (R). Gira o pedaço um quarto de volta."],
            Self::Flip(Flip::Horizontal) => [
                FLIP_ACROSS,
                "Espelhar ↔ (H). Troca a esquerda e a direita do pedaço.",
            ],
            Self::Flip(Flip::Vertical) => [
                FLIP_DOWN,
                "Espelhar ↕ (V). Troca o de cima e o de baixo do pedaço.",
            ],
            Self::Land => [LAND, "Cola o pedaço onde ele está (Enter)."],
            Self::GiveUp => [GIVE_UP, "Devolve o pedaço ao lugar de onde saiu (Esc)."],
        }
    }
    /// Whether its button works.
    fn works(self, area: AreaState) -> bool {
        match self {
            Self::Land | Self::GiveUp => area.lifted.is_some(),
            Self::Paste => area.copied,
            _ => area.marked,
        }
    }
    /// The hover text of its button.
    fn tip(self, area: AreaState) -> &'static str {
        match self {
            Self::Paste if !area.copied => NO_COPY_TIP,
            Self::Paste => self.texts()[1],
            _ if !area.marked => NO_AREA_TIP,
            Self::GiveUp if area.lifted == Some(false) => DISCARD_TIP,
            _ => self.texts()[1],
        }
    }
}

/// What the buttons of Selecionar área have to work on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct AreaState {
    /// There is an area; around the piece, when one floats.
    pub(crate) marked: bool,
    /// Whether the piece that floats was lifted, or else pasted; none when nothing floats.
    pub(crate) lifted: Option<bool>,
    /// There is something to paste.
    pub(crate) copied: bool,
}

/// The options `tool` takes, in the order of the row. The two colours are always there.
pub(crate) fn items(tool: PaintTool) -> &'static [Item] {
    match tool {
        PaintTool::Brush | PaintTool::Eraser => &[
            Item::Radius,
            Item::Opacity,
            Item::Softness,
            Item::Shape,
            Item::FaceLock,
        ],
        PaintTool::Stamp => &[
            Item::Radius,
            Item::Opacity,
            Item::Softness,
            Item::Shape,
            Item::StampMode,
            Item::FaceLock,
        ],
        // The core's fills put the colour in place of what was there: they have no opacity.
        PaintTool::Fill => &[Item::FillMode, Item::FaceLock],
        PaintTool::Gradient => &[
            Item::GradientEnd,
            Item::Bands,
            Item::Where,
            Item::Opacity,
            Item::FaceLock,
        ],
        PaintTool::Shapes => &[
            Item::ShapeKind,
            Item::ShapeOutline,
            Item::Thickness,
            Item::Opacity,
            Item::FaceLock,
        ],
        PaintTool::Sample => &[],
        // The faces it selects are the ones the lock holds painting to.
        PaintTool::Select => &[Item::FaceLock],
        PaintTool::Area => &[
            Item::Area(AreaAction::Copy),
            Item::Area(AreaAction::Cut),
            Item::Area(AreaAction::Paste),
            Item::Area(AreaAction::Erase),
            Item::Divider,
            Item::Area(AreaAction::Turn),
            Item::Area(AreaAction::Flip(Flip::Horizontal)),
            Item::Area(AreaAction::Flip(Flip::Vertical)),
            Item::Divider,
            Item::Area(AreaAction::Land),
            Item::Area(AreaAction::GiveUp),
        ],
    }
}

/// The space before each option of `tool`, on top of the spacing between two controls. Every row
/// starts at the same place: the first option has [`GROUP_GAP`].
fn gap(tool: PaintTool) -> f32 {
    if tool == PaintTool::Area {
        BUTTON_GAP
    } else {
        GROUP_GAP
    }
}

/// A whole number of pixels without decimals, any other with one.
pub(crate) fn pixels(radius: f32) -> String {
    if (radius - radius.round()).abs() < 0.05 {
        format!("{radius:.0}")
    } else {
        format!("{radius:.1}")
    }
}

/// The title of the status line for a tool that paints: the tool and what it paints with.
/// `origin` when the Carimbo has where to copy from, and `locked` when the lock is on and there
/// are faces selected.
pub(crate) fn status(
    tool: PaintTool,
    options: &PaintOptions,
    origin: bool,
    locked: bool,
) -> String {
    let mut text = match tool {
        PaintTool::Stamp if !origin => NO_ORIGIN.to_owned() + &opacity_note(options),
        PaintTool::Brush | PaintTool::Eraser | PaintTool::Stamp => {
            let name = match tool {
                PaintTool::Brush => "Pincel",
                PaintTool::Eraser => "Borracha",
                _ => "Carimbo",
            };
            let mut text = format!("{name} · raio {} px", pixels(options.radius));
            text.push_str(&opacity_note(options));
            text
        }
        PaintTool::Fill => format!("Preencher · {}", options.fill.short()),
        PaintTool::Gradient | PaintTool::Shapes => {
            drag_name(tool, &options.kept) + &opacity_note(options)
        }
        PaintTool::Sample => "Conta-gotas ativo".to_owned(),
        PaintTool::Select => "Seleção de faces".to_owned(),
        PaintTool::Area => area_status(None),
    };
    // The dropper and the selection change no pixel: the lock says nothing of them.
    if locked && tool.paints() {
        text.push_str(IN_FACES);
    }
    text
}

/// The Carimbo with nowhere to copy from.
const NO_ORIGIN: &str = "Carimbo · sem origem";
/// What the title of the status line says of each of the two things that hold the painting.
const IN_FACES: &str = " · nas faces selecionadas";
const IN_AREA: &str = " · na área";

/// The first of `titles` with room in the status line, or else the last, the shortest.
fn first_fitting<const N: usize>(titles: [String; N], fits: impl Fn(&str) -> bool) -> String {
    let last = titles.last().cloned().unwrap_or_default();
    titles.into_iter().find(|title| fits(title)).unwrap_or(last)
}

/// The parts of [`status`] a short line keeps: the title without the opacity, and the name of
/// the tool alone. That the Carimbo has no origin is always told.
fn short_status(
    tool: PaintTool,
    options: &PaintOptions,
    origin: bool,
    locked: bool,
) -> [String; 2] {
    let opaque = PaintOptions {
        opacity: 1.,
        ..*options
    };
    let plain = status(tool, &opaque, origin, locked);
    let name = if tool == PaintTool::Stamp && !origin {
        NO_ORIGIN
    } else {
        plain.split(" · ").next().unwrap_or_default()
    };
    let name = name.to_owned();
    [plain, name]
}

/// [`status`] in a line that may be too short for it. The title then gives way in turn: the
/// opacity, the bands of a gradient, the radius or the mode (all of them are on the options row),
/// and last the note of the faces.
pub(crate) fn status_in(
    tool: PaintTool,
    options: &PaintOptions,
    origin: bool,
    locked: bool,
    fits: impl Fn(&str) -> bool,
) -> String {
    let whole = status(tool, options, origin, locked);
    if !tool.paints() {
        return whole;
    }
    let [plain, name] = short_status(tool, options, origin, locked);
    let mut unbanded = *options;
    unbanded.kept.banded = false;
    let [unbanded, _] = short_status(tool, &unbanded, origin, locked);
    let faces = if locked { IN_FACES } else { "" };
    let in_faces = format!("{name}{faces}");
    first_fitting([whole, plain, unbanded, in_faces, name], fits)
}

/// [`status_in`] with an area marked on the texture. In a short line the title gives way in
/// turn: the opacity, then the radius or the mode, and last the note of the area, so a line with
/// room for [`status_in`] always shows a title.
pub(crate) fn status_in_area(
    tool: PaintTool,
    options: &PaintOptions,
    origin: bool,
    locked: bool,
    fits: impl Fn(&str) -> bool,
) -> String {
    let whole = status(tool, options, origin, locked);
    if !tool.paints() {
        return whole;
    }
    let [plain, name] = short_status(tool, options, origin, locked);
    let faces = if locked { IN_FACES } else { "" };
    [
        format!("{whole}{IN_AREA}"),
        format!("{plain}{IN_AREA}"),
        format!("{name}{faces}{IN_AREA}"),
    ]
    .into_iter()
    .find(|title| fits(title))
    .unwrap_or_else(|| status_in(tool, options, origin, locked, &fits))
}

/// The title of Formas and Gradiente with the pointer on the piece, where they draw nothing.
/// Short, so that where to draw, the `hint`, fits after it: the area is told only when both fit.
/// `fits` answers for a title and what comes after it.
pub(crate) fn status_on_piece(
    tool: PaintTool,
    kept: &KeptOptions,
    in_area: bool,
    hint: &str,
    fits: impl Fn(&str, &str) -> bool,
) -> String {
    let name = drag_name(tool, kept);
    let with_area = format!("{name}{IN_AREA}");
    if in_area && fits(&with_area, hint) {
        return with_area;
    }
    let plain = KeptOptions {
        banded: false,
        outline: false,
        ..*kept
    };
    let titles = [name, drag_name(tool, &plain), tool_name(tool).to_owned()];
    first_fitting(titles, |title| fits(title, ""))
}

/// The title of the status line while a gradient, or a shape `size` pixels across and down, is
/// dragged. Short, so that what to do next fits after it; shorter in a line without room for it.
pub(crate) fn dragging_status(
    tool: PaintTool,
    options: &PaintOptions,
    size: [u32; 2],
    fits: impl Fn(&str) -> bool,
) -> String {
    let name = tool_name(tool).to_owned();
    if tool == PaintTool::Gradient {
        let plain = KeptOptions {
            banded: false,
            ..options.kept
        };
        let titles = [gradient_name(&options.kept), gradient_name(&plain), name];
        return first_fitting(titles, fits);
    }
    let [width, height] = size;
    let shape = shape_name(options.kept.shape);
    let titles = [
        format!("{name} · {shape} · {width} × {height} px"),
        format!("{name} · {width} × {height} px"),
        name,
    ];
    first_fitting(titles, fits)
}

/// What the status line calls the two tools that drag on the texture.
fn tool_name(tool: PaintTool) -> &'static str {
    if tool == PaintTool::Gradient {
        "Gradiente"
    } else {
        "Formas"
    }
}

/// What the status line calls what Formas or Gradiente draws.
pub(crate) fn drag_name(tool: PaintTool, kept: &KeptOptions) -> String {
    if tool == PaintTool::Gradient {
        return gradient_name(kept);
    }
    let name = shape_name(kept.shape);
    if kept.outline {
        format!("Formas · {name} · contorno {} px", kept.thickness)
    } else {
        format!("Formas · {name}")
    }
}

/// What the status line calls the gradient: where it goes, and its bands.
fn gradient_name(kept: &KeptOptions) -> String {
    let end = if kept.fade {
        "transparente"
    } else {
        "a segunda cor"
    };
    if kept.banded {
        format!("Gradiente · até {end} · {} faixas", kept.bands)
    } else {
        format!("Gradiente · até {end}")
    }
}

/// The title of the status line with Selecionar área: the size in pixels of `area`, the one
/// marked or the one being drawn.
pub(crate) fn area_status(area: Option<PixelBox>) -> String {
    match area {
        Some(area) => format!("Seleção de área · {} × {} px", area.width(), area.height()),
        None => "Seleção de área".to_owned(),
    }
}

/// The title of the status line with a piece that floats, lifted off the area or pasted.
pub(crate) fn piece_status([width, height]: [u32; 2], lifted: bool) -> String {
    let name = if lifted { "flutuando" } else { "colado" };
    format!("Pedaço {name} · {width} × {height} px")
}

/// What the status line says of the opacity: nothing when it is whole.
fn opacity_note(options: &PaintOptions) -> String {
    let percent = (options.opacity * 100.).round() as u32;
    if percent < 100 {
        format!(" · {percent}%")
    } else {
        String::new()
    }
}

fn shape_name(kind: ShapeKind) -> &'static str {
    match kind {
        ShapeKind::Rect => "retângulo",
        ShapeKind::Ellipse => "elipse",
    }
}

/// What of a row fits: how many options stay on it, from the left, and whether the others go
/// into a menu, shown with its name or as an icon alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Fold {
    pub(crate) inline: usize,
    /// None when every option is on the row, or when not even the icon of the menu fits.
    pub(crate) menu: Option<bool>,
}

/// Lays options of these `widths` on a row with `room` points for them, each taking `gap`
/// points more than its width. The ones that do not fit go into a menu whose button is `named`
/// points wide with its name and `icon` points wide without it.
pub(crate) fn fold(widths: &[f32], gap: f32, room: f32, named: f32, icon: f32) -> Fold {
    let whole: f32 = widths.iter().map(|width| width + gap).sum();
    if whole <= room {
        return Fold {
            inline: widths.len(),
            menu: None,
        };
    }
    let with = |menu: f32| {
        let mut used = menu + gap;
        widths
            .iter()
            .take_while(|width| {
                used += **width + gap;
                used <= room
            })
            .count()
    };
    if named + gap <= room {
        Fold {
            inline: with(named),
            menu: Some(true),
        }
    } else if icon + gap <= room {
        Fold {
            inline: with(icon),
            menu: Some(false),
        }
    } else {
        Fold {
            inline: 0,
            menu: None,
        }
    }
}

fn text_width(ui: &Ui, text: &str, font: egui::FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
        .size()
        .x
}

fn caption_font() -> egui::FontId {
    egui::FontId::proportional(theme::LABEL_SIZE)
}

/// The name of an option before its field.
fn caption(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(caption_font())
            .color(theme::TEXT_MUTED),
    );
}

/// The label of the button that chooses how Preencher fills.
pub(crate) fn fill_label(mode: FillMode) -> String {
    format!("Preencher: {}", mode.short())
}

/// The label of the button that chooses what Gradiente paints.
fn where_label(whole_piece: bool) -> &'static str {
    if whole_piece {
        "Onde: peça"
    } else {
        "Onde: face"
    }
}

/// How wide `item` is on the row.
fn width(ui: &mut Ui, item: Item, options: &PaintOptions) -> f32 {
    let field =
        |ui: &Ui, name: &str, field: f32| text_width(ui, name, caption_font()) + SPACING + field;
    match item {
        Item::Radius => field(ui, "Raio", FIELD),
        Item::Opacity => field(ui, "Opacidade", PERCENT_FIELD),
        Item::Softness => field(ui, "Suavidade", PERCENT_FIELD),
        Item::Shape => widgets::segmented_width(ui, &BRUSH_SHAPES.map(|(_, name)| name)),
        Item::FillMode => icons::width(ui, &fill_label(options.fill), true),
        Item::ShapeKind => widgets::segmented_width(ui, &SHAPE_KINDS.map(|(_, name)| name)),
        Item::ShapeOutline => widgets::segmented_width(ui, &OUTLINES.map(|(_, name)| name)),
        Item::Thickness => field(ui, "Espessura", FIELD),
        Item::GradientEnd => widgets::segmented_width(ui, &GRADIENT_ENDS.map(|(_, name)| name)),
        Item::Bands => check_width(ui, "Faixas") + SPACING + PERCENT_FIELD,
        Item::Where => icons::width(ui, where_label(options.kept.whole_piece), true),
        Item::StampMode => widgets::segmented_width(ui, &STAMP_MODES.map(|(_, name)| name)),
        Item::FaceLock => check_width(ui, FACE_LOCK),
        Item::Area(action) => button_width(ui, action.texts()[0]),
        Item::Divider => DIVIDER.x,
    }
}

/// How wide a button that shows only `label` is.
fn button_width(ui: &Ui, label: &str) -> f32 {
    (text_width(ui, label, caption_font()) + 2. * ui.spacing().button_padding.x).ceil()
}

/// How wide [`check`] is with `label`.
pub(crate) fn check_width(ui: &Ui, label: &str) -> f32 {
    CHECK + CHECK_GAP + text_width(ui, label, caption_font())
}

/// How wide the options of `tool` are with every one of them on the row, counted from the end
/// of the control before them.
pub(crate) fn needed(ui: &mut Ui, tool: PaintTool, options: &PaintOptions) -> f32 {
    let options = items(tool)
        .iter()
        .map(|item| gap(tool) + width(ui, *item, options) + SPACING);
    GROUP_GAP - gap(tool) + options.sum::<f32>()
}

/// A box to tick with its label, exactly as wide as [`check_width`] says.
pub(crate) fn check(ui: &mut Ui, on: &mut bool, label: &str) -> egui::Response {
    let size = Vec2::new(check_width(ui, label), theme::CONTROL_HEIGHT);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    icons::register_qa(ui, label, rect);
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, label)
    });
    let mark = Rect::from_center_size(
        egui::pos2(rect.left() + CHECK * 0.5, rect.center().y),
        Vec2::splat(CHECK),
    );
    let lit = response.hovered() && ui.is_enabled();
    if *on {
        ui.painter().rect_filled(mark, 3., theme::ACCENT);
        icons::paint(ui, mark.shrink(2.), icons::Icon::Check, Color32::WHITE);
    } else {
        let edge = if lit { theme::TEXT } else { theme::TEXT_MUTED };
        ui.painter().rect_stroke(
            mark,
            3.,
            egui::Stroke::new(1., edge),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        egui::pos2(mark.right() + CHECK_GAP, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        caption_font(),
        if lit { Color32::WHITE } else { theme::TEXT },
    );
    response
}

/// A number field `width` points wide, with the same box on the row and, with `menu`, in a menu.
fn field(ui: &mut Ui, menu: bool, width: f32, value: egui::DragValue) -> egui::Response {
    let size = Vec2::new(width, theme::CONTROL_HEIGHT);
    if !menu {
        return ui.add_sized(size, value);
    }
    // Only the field: what else the line has keeps the look of the menu.
    ui.scope(|ui| {
        widgets::field_look(ui, size);
        ui.add_sized(size, value)
    })
    .inner
}

/// A number field showing a part of one as a percentage.
fn percent(ui: &mut Ui, menu: bool, value: &mut f32, least: u32, tip: &str) {
    let mut shown = (*value * 100.).round().clamp(least as f32, 100.);
    let number = egui::DragValue::new(&mut shown)
        .range(least as f32..=100.)
        .speed(1.)
        .max_decimals(0)
        .suffix("%");
    let changed = field(ui, menu, PERCENT_FIELD, number)
        .on_hover_text(tip)
        .changed();
    if changed {
        *value = shown / 100.;
    }
}

/// The entries of the menu of Preencher: the modes, then the tolerance.
fn fill_menu(ui: &mut Ui, options: &mut PaintOptions) {
    ui.set_min_width(230.);
    for (mode, name) in FillMode::ALL {
        let response = ui.selectable_label(options.fill == mode, name);
        icons::register_qa(ui, name, response.rect);
        if response.clicked() {
            options.fill = mode;
            ui.close();
        }
    }
    ui.separator();
    widgets::menu_line(ui, |ui| {
        caption(ui, "Tolerância");
        ui.add_enabled_ui(options.fill.compares_colors(), |ui| {
            let number = egui::DragValue::new(&mut options.tolerance)
                .range(0..=255)
                .speed(1.);
            field(ui, true, FIELD, number)
                .on_hover_text(
                    "Quanto a cor de um pixel pode diferir da cor clicada, por canal, de 0 a 255.",
                )
                .on_disabled_hover_text("Vale para os modos que comparam cores.");
        });
    });
}

/// The choice of the brush.
const BRUSH_SHAPES: [(BrushShape, &str); 2] = [
    (BrushShape::Round, "Redondo"),
    (BrushShape::Square, "Quadrado"),
];
/// The choices of Formas.
const SHAPE_KINDS: [(ShapeKind, &str); 2] = [
    (ShapeKind::Rect, "Retângulo"),
    (ShapeKind::Ellipse, "Elipse"),
];
const OUTLINES: [(bool, &str); 2] = [(false, "Cheia"), (true, "Contorno")];
/// The choices of Gradiente.
const GRADIENT_ENDS: [(bool, &str); 2] = [(false, "Segunda cor"), (true, "Transparente")];
const WHERE: [(bool, &str); 2] = [(false, "Face"), (true, "Peça inteira")];
/// The choice of the Carimbo.
const STAMP_MODES: [(bool, &str); 2] = [(false, "Alinhado"), (true, "Fixo")];

/// The width of the lines of the Opções menu, 250 points with its margin and border.
const MENU_WIDTH: f32 = 240.;

/// A box to tick: [`check`] on the row, and as the other menus draw it in the Opções menu.
fn tick(ui: &mut Ui, menu: bool, on: &mut bool, label: &str) -> egui::Response {
    if !menu {
        return check(ui, on, label);
    }
    let response = ui.add(egui::Checkbox::new(on, label));
    icons::register_qa(ui, label, response.rect);
    response
}

/// A choice of Formas, Gradiente or Carimbo: side by side on the row, or in equal columns across
/// the menu. Each has its hover text when there are `tips`.
fn choice<T: PartialEq + Copy>(
    ui: &mut Ui,
    menu: bool,
    current: &mut T,
    items: &[(T, &str)],
    tips: &[&str],
) {
    if menu {
        let height = theme::CONTROL_HEIGHT - 4.;
        widgets::segmented_columns_sized(ui, current, items, tips, MENU_WIDTH, height);
    } else {
        in_row(ui, |ui| {
            widgets::segmented_named(ui, current, items, tips, false);
        });
    }
}

/// Draws `add`, a segmented control, on the row without making the row taller: the control is 30
/// points high and hangs two below the row, which would put whatever comes after it lower.
fn in_row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let room = ui.available_rect_before_wrap();
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(*ui.layout()));
    add(&mut inner);
    let size = Vec2::new(inner.min_rect().width(), theme::CONTROL_HEIGHT);
    ui.allocate_exact_size(size, Sense::hover());
}

/// One option, on the row or in a line of the Opções menu. `area` is what the buttons of
/// Selecionar área have to work on. Answers what a click on it asks of the area.
fn item(
    ui: &mut Ui,
    item: Item,
    options: &mut PaintOptions,
    area: AreaState,
    menu: bool,
) -> Option<AreaAction> {
    match item {
        Item::Radius => {
            caption(ui, "Raio");
            let number = egui::DragValue::new(&mut options.radius)
                .range(RADIUS)
                .speed(0.25)
                .max_decimals(1)
                .suffix(" px");
            field(ui, menu, FIELD, number).on_hover_text(RADIUS_TIP);
        }
        Item::Opacity => {
            caption(ui, "Opacidade");
            percent(ui, menu, &mut options.opacity, 1, OPACITY_TIP);
        }
        Item::Softness => {
            caption(ui, "Suavidade");
            percent(ui, menu, &mut options.softness, 0, SOFTNESS_TIP);
        }
        Item::Shape => {
            let shape = &mut options.shape;
            let mut segmented = |ui: &mut Ui| {
                widgets::segmented(ui, shape, &BRUSH_SHAPES);
            };
            if menu {
                segmented(ui);
            } else {
                in_row(ui, segmented);
            }
        }
        Item::FillMode => {
            icons::menu_button(
                ui,
                icons::Icon::Fill,
                &fill_label(options.fill),
                "O que um clique do Preencher muda, e a tolerância de cor.",
                true,
                |ui| fill_menu(ui, options),
            );
        }
        Item::ShapeKind => choice(ui, menu, &mut options.kept.shape, &SHAPE_KINDS, &[]),
        Item::ShapeOutline => choice(ui, menu, &mut options.kept.outline, &OUTLINES, &[]),
        Item::Thickness => {
            ui.add_enabled_ui(options.kept.outline, |ui| {
                caption(ui, "Espessura");
                let number = egui::DragValue::new(&mut options.kept.thickness)
                    .range(THICKNESS)
                    .speed(0.1)
                    .suffix(" px");
                field(ui, menu, FIELD, number)
                    .on_hover_text(THICKNESS_TIP)
                    .on_disabled_hover_text(FILLED_TIP);
            });
        }
        Item::GradientEnd => {
            let fade = &mut options.kept.fade;
            choice(ui, menu, fade, &GRADIENT_ENDS, &[END_TIP; 2]);
        }
        Item::Bands => {
            tick(ui, menu, &mut options.kept.banded, "Faixas").on_hover_text(BANDS_TIP);
            ui.add_enabled_ui(options.kept.banded, |ui| {
                let number = egui::DragValue::new(&mut options.kept.bands)
                    .range(BANDS)
                    .speed(0.1);
                field(ui, menu, PERCENT_FIELD, number)
                    .on_hover_text(BANDS_TIP)
                    .on_disabled_hover_text(NO_BANDS_TIP);
            });
        }
        Item::Where => {
            let whole_piece = &mut options.kept.whole_piece;
            let label = where_label(*whole_piece);
            icons::menu_button(ui, icons::Icon::CubeFace, label, WHERE_TIP, true, |ui| {
                ui.set_min_width(140.);
                for (whole, name) in WHERE {
                    let response = ui.selectable_label(*whole_piece == whole, name);
                    icons::register_qa(ui, name, response.rect);
                    if response.clicked() {
                        *whole_piece = whole;
                        ui.close();
                    }
                }
            });
        }
        Item::StampMode => {
            let fixed = &mut options.kept.stamp_fixed;
            choice(ui, menu, fixed, &STAMP_MODES, &STAMP_TIPS);
        }
        Item::FaceLock => {
            tick(ui, menu, &mut options.face_lock, FACE_LOCK).on_hover_text(FACE_LOCK_TIP);
        }
        Item::Area(action) => {
            let (label, tip) = (action.texts()[0], action.tip(area));
            let size = Vec2::new(button_width(ui, label), theme::CONTROL_HEIGHT);
            let mut text = RichText::new(label).font(caption_font());
            let main = action == AreaAction::Land && area.lifted.is_some();
            if main {
                text = text.color(Color32::WHITE);
            }
            let mut button = egui::Button::new(text).min_size(size);
            if main {
                button = button.fill(theme::ACCENT);
            }
            let response = ui.add_enabled(action.works(area), button);
            icons::register_qa(ui, label, response.rect);
            let clicked = response
                .on_hover_text(tip)
                .on_disabled_hover_text(tip)
                .clicked();
            if clicked {
                if menu {
                    ui.close();
                }
                return Some(action);
            }
        }
        // The menu has its own line.
        Item::Divider => {
            let (rect, _) = ui.allocate_exact_size(DIVIDER, Sense::hover());
            let line = egui::Stroke::new(1., theme::BORDER);
            ui.painter().vline(rect.center().x, rect.y_range(), line);
        }
    }
    None
}

/// The options of `tool` on what is left of the row in `ui`, a left-to-right layout: as many
/// as fit, and the others in the Opções menu. `area` is what the buttons of Selecionar área have
/// to work on. Answers what a click on them asks of it.
pub(crate) fn row(
    ui: &mut Ui,
    tool: PaintTool,
    options: &mut PaintOptions,
    area: AreaState,
) -> Option<AreaAction> {
    let items = items(tool);
    if items.is_empty() {
        return None;
    }
    let mut asked = None;
    let gap = gap(tool);
    ui.spacing_mut().item_spacing.x = SPACING;
    let widths: Vec<f32> = items.iter().map(|item| width(ui, *item, options)).collect();
    let named = icons::width(ui, "Opções", true);
    let icon = icons::width(ui, "Opções", false);
    // The row's spacing after its last control is not needed.
    let room = ui.available_width() + SPACING - (GROUP_GAP - gap);
    let mut laid = fold(&widths, gap + SPACING, room, named, icon);
    // Copiar, Cortar, Colar and Apagar stay on the row before the name of the menu does.
    let first = items.iter().position(|item| *item == Item::Divider);
    if let Some(first) = first
        && laid.menu == Some(true)
        && laid.inline < first
    {
        let unnamed = fold(&widths, gap + SPACING, room, icon, icon);
        if unnamed.inline >= first {
            laid = Fold {
                menu: Some(false),
                ..unnamed
            };
        }
    }
    let (mut inline, mut folded) = items.split_at(laid.inline);
    // A line between the buttons and the menu, or before the first entry of it, divides nothing.
    if laid.menu.is_some() {
        inline = inline.strip_suffix(&[Item::Divider]).unwrap_or(inline);
        folded = folded.strip_prefix(&[Item::Divider]).unwrap_or(folded);
    }
    if !inline.is_empty() || laid.menu.is_some() {
        ui.add_space(GROUP_GAP - gap);
    }
    for option in inline {
        ui.add_space(gap);
        asked = item(ui, *option, options, area, false).or(asked);
    }
    if let Some(names) = laid.menu {
        ui.add_space(gap);
        icons::lit_menu_button(
            ui,
            icons::Icon::More,
            "Opções",
            "As opções da ferramenta que não cabem na linha.",
            names,
            |ui| {
                ui.set_min_width(MENU_WIDTH);
                for option in folded {
                    if *option == Item::Divider {
                        ui.separator();
                        continue;
                    }
                    let line = widgets::menu_line(ui, |ui| item(ui, *option, options, area, true));
                    asked = line.or(asked);
                }
            },
        );
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOATING: AreaState = AreaState {
        marked: true,
        lifted: Some(true),
        copied: true,
    };

    const TOOLS: [PaintTool; 9] = [
        PaintTool::Brush,
        PaintTool::Eraser,
        PaintTool::Stamp,
        PaintTool::Fill,
        PaintTool::Gradient,
        PaintTool::Shapes,
        PaintTool::Sample,
        PaintTool::Select,
        PaintTool::Area,
    ];

    #[test]
    fn each_tool_shows_only_the_options_it_takes() {
        use Item::*;
        let brush = [Radius, Opacity, Softness, Shape, FaceLock];
        assert_eq!(items(PaintTool::Brush), brush);
        assert_eq!(items(PaintTool::Eraser), brush);
        // The Carimbo is a brush with its mode.
        assert_eq!(
            items(PaintTool::Stamp),
            [Radius, Opacity, Softness, Shape, StampMode, FaceLock]
        );
        // The fill mode takes the place of the brush's own options.
        assert_eq!(items(PaintTool::Fill), [FillMode, FaceLock]);
        assert_eq!(
            items(PaintTool::Gradient),
            [GradientEnd, Bands, Where, Opacity, FaceLock]
        );
        assert_eq!(
            items(PaintTool::Shapes),
            [ShapeKind, ShapeOutline, Thickness, Opacity, FaceLock]
        );
        assert!(items(PaintTool::Sample).is_empty());
        assert_eq!(items(PaintTool::Select), [FaceLock]);
        // It paints nothing, so the lock has nothing to hold.
        let buttons: Vec<_> = items(PaintTool::Area)
            .iter()
            .map(|item| match item {
                Area(action) => action.texts()[0],
                _ => "|",
            })
            .collect();
        assert_eq!(
            buttons,
            [
                "Copiar",
                "Cortar",
                "Colar",
                "Apagar",
                "|",
                "Girar 90°",
                "Espelhar ↔",
                "Espelhar ↕",
                "|",
                "Pousar",
                "Desistir"
            ]
        );
    }

    #[test]
    fn the_options_become_the_brush_of_the_core() {
        let mut options = PaintOptions::default();
        assert_eq!(options.brush(), Brush::new(7.));
        options.opacity = 0.6;
        options.softness = 0.25;
        options.shape = BrushShape::Square;
        options.radius = 12.5;
        let brush = options.brush();
        assert_eq!(
            (brush.radius, brush.opacity, brush.softness, brush.shape),
            (12.5, 0.6, 0.25, BrushShape::Square)
        );
        brush.validate().unwrap();
        // Out of range by a stray value, the brush still paints.
        options.opacity = 1.5;
        options.softness = -1.;
        options.brush().validate().unwrap();
    }

    #[test]
    fn the_brackets_walk_the_radius_by_whole_pixels() {
        let mut options = PaintOptions::default();
        let walk = |options: &mut PaintOptions, larger: bool, times: usize| {
            (0..times)
                .map(|_| {
                    options.step_radius(larger);
                    options.radius
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(walk(&mut options, true, 5), [8., 9., 10., 12., 14.]);
        assert_eq!(walk(&mut options, false, 4), [12., 10., 9., 8.]);
        options.radius = 2.4;
        assert_eq!(walk(&mut options, false, 4), [2., 1., 0.5, 0.5]);
        assert_eq!(walk(&mut options, true, 2), [1., 2.]);
        options.radius = 2.4;
        assert_eq!(walk(&mut options, true, 1), [3.]);
        options.radius = 58.;
        assert_eq!(walk(&mut options, true, 3), [62., 64., 64.]);
        assert_eq!(walk(&mut options, false, 2), [60., 56.]);
    }

    #[test]
    fn the_status_line_tells_the_tool_and_what_it_paints_with() {
        let mut options = PaintOptions::default();
        assert_eq!(
            status(PaintTool::Brush, &options, true, false),
            "Pincel · raio 7 px"
        );
        assert_eq!(
            status(PaintTool::Eraser, &options, true, false),
            "Borracha · raio 7 px"
        );
        options.opacity = 0.6;
        options.radius = 2.5;
        assert_eq!(
            status(PaintTool::Brush, &options, true, false),
            "Pincel · raio 2.5 px · 60%"
        );
        assert_eq!(
            status(PaintTool::Eraser, &options, true, true),
            "Borracha · raio 2.5 px · 60% · nas faces selecionadas"
        );
        // The Carimbo is told as the brush, or that it has nowhere to copy from.
        for (origin, start) in [
            (true, "Carimbo · raio 2.5 px"),
            (false, "Carimbo · sem origem"),
        ] {
            let stamp =
                |options: &PaintOptions, locked| status(PaintTool::Stamp, options, origin, locked);
            assert_eq!(stamp(&options, false), format!("{start} · 60%"));
            assert_eq!(
                stamp(&options, true),
                format!("{start} · 60% · nas faces selecionadas")
            );
            let opaque = PaintOptions {
                opacity: 1.,
                ..options
            };
            assert_eq!(stamp(&opaque, false), start);
        }
        assert_eq!(
            status(PaintTool::Fill, &options, true, false),
            "Preencher · vizinhos"
        );
        options.fill = FillMode::Face;
        assert_eq!(
            status(PaintTool::Fill, &options, true, true),
            "Preencher · face · nas faces selecionadas"
        );
        // Formas tells its shape, its outline and, as the brush, an opacity that is not whole.
        assert_eq!(
            status(PaintTool::Shapes, &PaintOptions::default(), true, false),
            "Formas · retângulo"
        );
        options.kept = KeptOptions {
            shape: ShapeKind::Ellipse,
            outline: true,
            thickness: 2,
            ..Default::default()
        };
        assert_eq!(
            status(PaintTool::Shapes, &options, true, true),
            "Formas · elipse · contorno 2 px · 60% · nas faces selecionadas"
        );
        assert_eq!(
            dragging_status(PaintTool::Shapes, &options, [64, 40], |_| true),
            "Formas · elipse · 64 × 40 px"
        );
        // Gradiente tells where it goes and its bands.
        assert_eq!(
            status(PaintTool::Gradient, &PaintOptions::default(), true, false),
            "Gradiente · até a segunda cor"
        );
        options.kept.fade = true;
        options.kept.banded = true;
        assert_eq!(
            status(PaintTool::Gradient, &options, true, true),
            "Gradiente · até transparente · 4 faixas · 60% · nas faces selecionadas"
        );
        assert_eq!(
            dragging_status(PaintTool::Gradient, &options, [64, 40], |_| true),
            "Gradiente · até transparente · 4 faixas"
        );
        // The dropper and the selection change no pixel, so the lock says nothing of them.
        assert_eq!(
            status(PaintTool::Sample, &options, true, true),
            "Conta-gotas ativo"
        );
        assert_eq!(
            status(PaintTool::Select, &options, true, true),
            "Seleção de faces"
        );
        assert_eq!(
            status(PaintTool::Area, &options, true, true),
            "Seleção de área"
        );
        assert_eq!(
            area_status(Some(PixelBox::new([120, 140], [167, 171]))),
            "Seleção de área · 48 × 32 px"
        );
        assert_eq!(
            piece_status([48, 32], true),
            "Pedaço flutuando · 48 × 32 px"
        );
        assert_eq!(piece_status([48, 32], false), "Pedaço colado · 48 × 32 px");
        assert_eq!(pixels(64.), "64");
        assert_eq!(pixels(0.5), "0.5");
    }

    #[test]
    fn the_fill_modes_are_the_four_of_the_menu() {
        assert_eq!(
            FillMode::ALL.map(|(_, name)| name),
            [
                "Pixels vizinhos da mesma cor",
                "Face",
                "Peça inteira",
                "Toda a cor clicada"
            ]
        );
        assert_eq!(FillMode::default(), FillMode::Connected);
        assert_eq!(fill_label(FillMode::Face), "Preencher: face");
        let comparing: Vec<_> = FillMode::ALL
            .into_iter()
            .filter(|(mode, _)| mode.compares_colors())
            .map(|(mode, _)| mode)
            .collect();
        assert_eq!(comparing, [FillMode::Connected, FillMode::Color]);
    }

    #[test]
    fn what_does_not_fit_the_row_goes_into_the_menu() {
        let widths = [100., 120., 120., 150., 180.];
        let (gap, named, icon) = (12., 80., 26.);
        let whole: f32 = widths.iter().map(|width| width + gap).sum();
        let all = Fold {
            inline: 5,
            menu: None,
        };
        assert_eq!(fold(&widths, gap, whole, named, icon), all);
        assert_eq!(fold(&widths, gap, 4000., named, icon), all);
        // One point short: the last option gives way to the menu, and the one before it too
        // when the menu needs its place.
        assert_eq!(
            fold(&widths, gap, whole - 1., named, icon),
            Fold {
                inline: 4,
                menu: Some(true)
            }
        );
        assert_eq!(
            fold(&widths, gap, 92. + 112. + 132. + 131., named, icon),
            Fold {
                inline: 2,
                menu: Some(true)
            }
        );
        // No room for an option: the menu alone, then its icon, then nothing.
        assert_eq!(
            fold(&widths, gap, 100., named, icon),
            Fold {
                inline: 0,
                menu: Some(true)
            }
        );
        assert_eq!(
            fold(&widths, gap, 60., named, icon),
            Fold {
                inline: 0,
                menu: Some(false)
            }
        );
        assert_eq!(
            fold(&widths, gap, 30., named, icon),
            Fold {
                inline: 0,
                menu: None
            }
        );
        // What is on the row and the menu never take more than the room.
        for room in (0..900).map(|room| room as f32) {
            let fold = fold(&widths, gap, room, named, icon);
            let menu = match fold.menu {
                Some(true) => named + gap,
                Some(false) => icon + gap,
                None => 0.,
            };
            let used: f32 = widths[..fold.inline].iter().map(|w| w + gap).sum::<f32>() + menu;
            assert!(used <= room.max(0.), "{room}: {fold:?}");
            assert!(fold.inline == widths.len() || fold.menu.is_some() || room < icon + gap);
        }
    }

    /// The right edge of everything `row` draws in a row `width` points wide, and the texts.
    fn drawn(tool: PaintTool, options: &mut PaintOptions, width: f32) -> (f32, Vec<String>) {
        use egui::Shape;
        fn texts(shape: &Shape, found: &mut Vec<String>) {
            match shape {
                Shape::Text(text) => found.push(text.galley.text().to_owned()),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, found)),
                _ => {}
            }
        }
        let (right, shapes) = drawn_shapes(tool, options, width);
        let mut found = Vec::new();
        for shape in &shapes {
            texts(&shape.shape, &mut found);
        }
        (right, found)
    }

    /// [`drawn`] with everything that was drawn.
    fn drawn_shapes(
        tool: PaintTool,
        options: &mut PaintOptions,
        width: f32,
    ) -> (f32, Vec<egui::epaint::ClippedShape>) {
        use egui::{Pos2, vec2};
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut right = 0.;
        let mut output = None;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600., 600.))),
                ..Default::default()
            };
            output = Some(ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let rect = Rect::from_min_size(Pos2::new(10., 10.), vec2(width, 30.));
                        let mut left = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        row(&mut left, tool, options, FLOATING);
                        right = left.min_rect().right() - rect.left();
                    });
            }));
        }
        (right, output.unwrap().shapes)
    }

    /// The width `needed` asks for the options of `tool`, without the spacing after the last.
    fn asked(tool: PaintTool, options: &PaintOptions) -> f32 {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut asked = 0.;
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                asked = needed(ui, tool, options) - SPACING;
            });
        });
        asked
    }

    #[test]
    fn the_row_takes_exactly_the_width_it_asks_for() {
        for tool in [
            PaintTool::Brush,
            PaintTool::Stamp,
            PaintTool::Fill,
            PaintTool::Gradient,
            PaintTool::Shapes,
            PaintTool::Select,
            PaintTool::Area,
        ] {
            let mut options = PaintOptions::default();
            let asked = asked(tool, &options);
            let (right, texts) = drawn(tool, &mut options, asked.ceil());
            assert!(!texts.iter().any(|text| text == "Opções"), "{tool:?}");
            assert!((right - asked).abs() < 1., "{tool:?}: {right} of {asked}");
            // A point less, and the last option gives way to the menu.
            let (_, texts) = drawn(tool, &mut options, asked.floor() - 1.);
            assert!(texts.iter().any(|text| text == "Opções"), "{tool:?}");
        }
        // The whole row of the brush fits what the Pintura tab has for it in a window of 1440
        // points with its panels as they open, as the prototype shows it: 868 points, less the
        // Textura menu (90) and the two colours with the name of the colour (100).
        let brush = asked(PaintTool::Brush, &PaintOptions::default());
        assert!(brush <= 868. - 90. - 100., "{brush}");
    }

    #[test]
    fn the_row_never_runs_past_its_room() {
        for tool in TOOLS {
            let mut options = PaintOptions::default();
            for width in (0..=900).step_by(7).map(|width| width as f32) {
                let (right, _) = drawn(tool, &mut options, width);
                assert!(
                    right <= width + 0.5,
                    "{tool:?} at {width}: drew up to {right}"
                );
            }
        }
    }

    #[test]
    fn the_widest_values_keep_to_the_width_of_their_fields() {
        // The longest texts the fields show: a radius with a decimal, 100% and each fill mode.
        for (radius, percent) in [(0.5, 0.01), (12.5, 1.), (64., 1.), (38.5, 0.37)] {
            let mut options = PaintOptions {
                radius,
                opacity: percent,
                softness: percent,
                tolerance: 255,
                kept: KeptOptions {
                    outline: true,
                    thickness: *THICKNESS.end(),
                    banded: true,
                    bands: *BANDS.end(),
                    whole_piece: percent < 1.,
                    ..Default::default()
                },
                ..Default::default()
            };
            for (mode, _) in FillMode::ALL {
                options.fill = mode;
                for tool in [
                    PaintTool::Brush,
                    PaintTool::Stamp,
                    PaintTool::Fill,
                    PaintTool::Gradient,
                    PaintTool::Shapes,
                ] {
                    let asked = asked(tool, &options);
                    let (right, texts) = drawn(tool, &mut options, asked.ceil());
                    assert!(!texts.iter().any(|text| text == "Opções"), "{tool:?}");
                    assert!(
                        (right - asked).abs() < 1.,
                        "{tool:?} with {options:?}: {right} of {asked}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_wide_row_shows_every_option_and_a_narrow_one_the_menu() {
        let mut options = PaintOptions::default();
        let (_, wide) = drawn(PaintTool::Brush, &mut options, 900.);
        for text in [
            "Raio",
            "Opacidade",
            "Suavidade",
            "Redondo",
            "Quadrado",
            FACE_LOCK,
        ] {
            assert!(wide.iter().any(|found| found == text), "{text}: {wide:?}");
        }
        assert!(!wide.iter().any(|found| found == "Opções"));
        let (_, narrow) = drawn(PaintTool::Brush, &mut options, 300.);
        assert!(narrow.iter().any(|found| found == "Raio"));
        assert!(narrow.iter().any(|found| found == "Opções"));
        assert!(!narrow.iter().any(|found| found == FACE_LOCK));
        // The Carimbo adds its mode. In a window of 920 points, whose row has 314 for the
        // options, Raio and Opacidade stay.
        let (_, wide) = drawn(PaintTool::Stamp, &mut options, 900.);
        let (_, narrow) = drawn(PaintTool::Stamp, &mut options, 314.);
        for text in ["Raio", "Opacidade"] {
            assert!(wide.iter().any(|found| found == text), "{text}: {wide:?}");
            assert!(narrow.iter().any(|found| found == text), "{text}");
        }
        for text in ["Suavidade", "Redondo", "Alinhado", "Fixo", FACE_LOCK] {
            assert!(wide.iter().any(|found| found == text), "{text}: {wide:?}");
            assert!(!narrow.iter().any(|found| found == text), "{text}");
        }
        assert!(narrow.iter().any(|found| found == "Opções"));
        // Preencher shows its mode where the brush shows its shape.
        let (_, fill) = drawn(PaintTool::Fill, &mut options, 900.);
        assert!(fill.iter().any(|found| found == "Preencher: vizinhos"));
        assert!(!fill.iter().any(|found| found == "Raio"));
        // Formas keeps Retângulo / Elipse in a window of 920 points, whose row has 314 for the
        // options, and puts the rest in the menu.
        let (_, wide) = drawn(PaintTool::Shapes, &mut options, 900.);
        let (_, narrow) = drawn(PaintTool::Shapes, &mut options, 314.);
        for text in ["Retângulo", "Elipse"] {
            assert!(
                wide.iter()
                    .chain(&narrow)
                    .filter(|found| *found == text)
                    .count()
                    == 2
            );
        }
        for text in [
            "Cheia",
            "Contorno",
            "Espessura",
            "2 px",
            "Opacidade",
            FACE_LOCK,
        ] {
            assert!(wide.iter().any(|found| found == text), "{text}: {wide:?}");
            assert!(!narrow.iter().any(|found| found == text), "{text}");
        }
        assert!(narrow.iter().any(|found| found == "Opções"));
        // Gradiente keeps Segunda cor / Transparente there.
        let (_, wide) = drawn(PaintTool::Gradient, &mut options, 900.);
        let (_, narrow) = drawn(PaintTool::Gradient, &mut options, 314.);
        for text in ["Segunda cor", "Transparente"] {
            assert!(wide.iter().any(|found| found == text), "{text}: {wide:?}");
            assert!(narrow.iter().any(|found| found == text), "{text}");
        }
        for text in ["Faixas", "4", "Onde: face", "Opacidade", FACE_LOCK] {
            assert!(wide.iter().any(|found| found == text), "{text}: {wide:?}");
            assert!(!narrow.iter().any(|found| found == text), "{text}");
        }
        assert!(narrow.iter().any(|found| found == "Opções"));
        // Selecionar área keeps the first four buttons there.
        let (_, wide) = drawn(PaintTool::Area, &mut options, 900.);
        let (_, narrow) = drawn(PaintTool::Area, &mut options, 314.);
        let buttons = [
            COPY,
            CUT,
            PASTE,
            ERASE,
            TURN,
            FLIP_ACROSS,
            FLIP_DOWN,
            LAND,
            GIVE_UP,
        ];
        assert_eq!(wide, buttons);
        assert_eq!(narrow, [COPY, CUT, PASTE, ERASE, "Opções"]);
        let (right, none) = drawn(PaintTool::Sample, &mut options, 900.);
        assert!(none.is_empty() && right <= 0.5, "{none:?}");
    }

    /// Every segmented control of the row is at one height, and so is all the rest, whatever
    /// comes before it.
    #[test]
    fn the_controls_of_the_row_line_up() {
        for tool in [
            PaintTool::Brush,
            PaintTool::Stamp,
            PaintTool::Gradient,
            PaintTool::Shapes,
        ] {
            for on in [false, true] {
                let mut options = PaintOptions::default();
                (options.kept.banded, options.kept.outline) = (on, on);
                let shapes = drawn_shapes(tool, &mut options, 900.).1;
                let (mut tracks, mut fields, mut names) = (Vec::new(), Vec::new(), Vec::new());
                for shape in &shapes {
                    match &shape.shape {
                        egui::Shape::Rect(shape) if shape.fill == theme::BG_BASE => {
                            tracks.push(shape.rect.y_range());
                        }
                        egui::Shape::Rect(shape) if shape.fill == Color32::from_rgb(48, 48, 52) => {
                            fields.push(shape.rect.y_range());
                        }
                        egui::Shape::Text(text)
                            if ["Raio", "Opacidade", "Suavidade", "Espessura", FACE_LOCK]
                                .contains(&text.galley.text()) =>
                        {
                            names.push(text.pos.y + text.galley.rect.center().y);
                        }
                        _ => {}
                    }
                }
                let what = format!("{tool:?} {on}: {tracks:?} {fields:?} {names:?}");
                let choices = match tool {
                    PaintTool::Stamp | PaintTool::Shapes => 2,
                    _ => 1,
                };
                assert_eq!(tracks.len(), choices, "{what}");
                assert!(tracks.iter().all(|track| *track == tracks[0]), "{what}");
                // A row 30 points high at 10. The boards have the choices at 12, two points
                // below the rest.
                assert!((tracks[0].min - 12.).abs() <= 0.5, "{what}");
                assert!(!fields.is_empty() && names.len() > 1, "{what}");
                let level = |middle: f32| (middle - 25.).abs() <= 1.;
                assert!(fields.iter().all(|field| level(field.center())), "{what}");
                assert!(names.iter().all(|name| level(*name)), "{what}");
            }
        }
    }
}
