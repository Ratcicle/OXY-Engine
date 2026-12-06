//! Painting as the Estúdio's Pintura tab does it, for the editor and the agents alike: the
//! pixels the selected faces may change (the lock to them), one click of Preencher, and the
//! steps an agent names as data ([`PaintStep`]), each one the core call a tool of the tab makes.
use crate::{
    document::Project,
    geometry::{ComponentId, EditableMesh, primitives::Parameters, uv::UvRect},
    painting::{
        self, Brush, BrushShape, Flip, Gradient, PaintImage, PasteMode, PixelBox, PixelMask,
        PixelPiece, Shape, ShapeKind, StrokeMask, StrokeSource,
        gradient::MAX_BANDS,
        mask::{face_mask, padded_face_mask, piece_mask},
        palette,
    },
    studio::select::Spec,
};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// How many steps one `paint` takes.
pub const MAX_STEPS: usize = 64;
/// How many points one stroke, or one `pixels` step, takes.
pub const MAX_POINTS: usize = 4096;
/// The radius of a brush an agent gives, in pixels of the texture.
pub const RADIUS: std::ops::RangeInclusive<f32> = 0.5..=2048.;
/// How many pixels the brushes of one batch's paint commands may walk in the editor, where
/// they run as it draws (about a second): the limits above hold one by one, but together a
/// batch could take minutes there. See [`work`].
pub const LIVE_MAX_WORK: u64 = 500_000_000;

/// The pixels `faces` show on an image of `size` under a material of this filter: with a smooth
/// filter, also the ones around them that it blends into their edges and no other face shows.
pub fn faces_mask(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    size: [u32; 2],
    nearest: bool,
) -> Result<PixelMask, String> {
    if nearest {
        face_mask(mesh, faces, size)
    } else {
        padded_face_mask(mesh, faces, size)
    }
}

/// Takes from `mask`, what [`faces_mask`] gave `faces` of `mesh` under a smooth filter, the
/// pixels of the border around them that another piece of `project` shows of the texture
/// `texture`. What the faces themselves show stays, shown by others or not.
pub fn spare_other_pieces(
    mask: &mut PixelMask,
    mesh: &EditableMesh,
    faces: &[ComponentId],
    project: &Project,
    texture: &str,
) -> Result<(), String> {
    let size = mask.size();
    let shown = face_mask(mesh, faces, size)?;
    let mut border: Vec<[u32; 2]> = mask
        .pixels()
        .filter(|[x, y]| !shown.contains(*x, *y))
        .collect();
    if border.is_empty() {
        return Ok(());
    }
    for other in other_meshes(mesh, project, texture) {
        let other = piece_mask(&other, size)?;
        border.retain(|[x, y]| {
            let taken = other.contains(*x, *y);
            if taken {
                mask.remove(*x, *y);
            }
            !taken
        });
        if border.is_empty() {
            break;
        }
    }
    Ok(())
}

/// The meshes other than `mesh` that show the texture `texture` in `project`, each once. Copies
/// are found by what they hold: once the project is opened again, each one has a mesh of its
/// own. A copy of `mesh` shows what `mesh` does.
fn other_meshes(mesh: &EditableMesh, project: &Project, texture: &str) -> Vec<EditableMesh> {
    let mut shapes = Vec::new();
    let mut meshes = Vec::new();
    for piece in super::texture::showing(project)
        .filter(|piece| piece.material.texture.as_deref() == Some(texture))
    {
        if piece.mesh.is_none() {
            // A ready-made shape is made only once.
            let parameters = Parameters::for_entity(piece).bits();
            let shape = (piece.primitive, piece.segments, parameters);
            if shapes.contains(&shape) {
                continue;
            }
            shapes.push(shape);
        }
        // An object with no mesh shows no part of the image by its faces.
        if let Ok(other) = super::mesh::source(piece)
            && other != *mesh
            && !meshes.contains(&other)
        {
            meshes.push(other);
        }
    }
    meshes
}

/// What Preencher changes with a click.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FillMode {
    /// The pixels joined to the clicked one that have its colour.
    #[default]
    Connected,
    /// The face under the click.
    Face,
    /// Everything the piece shows of the image.
    Piece,
    /// Every pixel of the image with the clicked colour.
    Color,
}
impl FillMode {
    /// The modes in the order of the menu, with their entry there.
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::Connected, "Pixels vizinhos da mesma cor"),
        (Self::Face, "Face"),
        (Self::Piece, "Peça inteira"),
        (Self::Color, "Toda a cor clicada"),
    ];
    /// The mode on the button of the row and on the status line.
    pub fn short(self) -> &'static str {
        match self {
            Self::Connected => "vizinhos",
            Self::Face => "face",
            Self::Piece => "peça",
            Self::Color => "cor",
        }
    }
    /// Whether the mode compares colours, so the tolerance counts.
    pub fn compares_colors(self) -> bool {
        matches!(self, Self::Connected | Self::Color)
    }
    /// What the status line asks for.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Connected => "clique numa área de pixels conectados",
            Self::Face => "clique numa face, na peça ou na textura",
            Self::Piece => "clique na peça ou numa ilha dela",
            Self::Color => "clique na cor a trocar na imagem inteira",
        }
    }
}

/// One click of Preencher.
pub struct Fill<'a> {
    pub mode: FillMode,
    /// The clicked pixel.
    pub at: [u32; 2],
    /// The face under the click, when there is one.
    pub face: Option<ComponentId>,
    pub color: [u8; 4],
    pub tolerance: u8,
    /// The filter of the piece's material.
    pub nearest: bool,
    /// The piece, for the modes that fill by its faces.
    pub mesh: Option<&'a EditableMesh>,
    /// The pixels painting is locked to, when it is.
    pub lock: Option<&'a PixelMask>,
}
impl Fill<'_> {
    /// Fills `image`; true when a pixel changed. A click that names no face, in the modes that
    /// need one, fills nothing.
    pub fn apply(&self, image: &mut PaintImage) -> Result<bool, String> {
        let size = [image.width, image.height];
        let mut mask = match (self.mode, self.mesh) {
            (FillMode::Connected, _) => {
                return image.fill_connected(self.at, self.color, self.tolerance, self.lock);
            }
            (FillMode::Color, _) => {
                return image.fill_color(self.at, self.color, self.tolerance, self.lock);
            }
            (FillMode::Face, Some(mesh)) => match self.face {
                Some(face) => faces_mask(mesh, &[face], size, self.nearest)?,
                None => return Ok(false),
            },
            (FillMode::Piece, Some(mesh)) => piece_mask(mesh, size)?,
            (FillMode::Face | FillMode::Piece, None) => return Ok(false),
        };
        if let Some(lock) = self.lock {
            mask.intersect(lock)?;
        }
        image.fill_mask(&mask, self.color)
    }
}

// ---------------------------------------------------------------------------------------------
// The steps as an agent names them.

/// The outline of an agent's brush.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeName {
    #[default]
    Round,
    Square,
}

fn whole() -> f32 {
    1.
}

/// The brush of a stroke or a line, as an agent gives it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrushSpec {
    /// Half the brush's width, in pixels of the texture.
    pub radius: f32,
    #[serde(default)]
    pub shape: ShapeName,
    #[serde(default = "whole")]
    pub opacity: f32,
    #[serde(default)]
    pub softness: f32,
}
impl BrushSpec {
    /// The core's brush, or why this one is refused.
    pub fn brush(&self) -> Result<Brush, String> {
        if !RADIUS.contains(&self.radius) {
            return Err(format!(
                "brush.radius vai de {} a {} pixels da textura; recebeu {}",
                RADIUS.start(),
                RADIUS.end(),
                self.radius
            ));
        }
        let brush = Brush {
            radius: self.radius,
            shape: match self.shape {
                ShapeName::Round => BrushShape::Round,
                ShapeName::Square => BrushShape::Square,
            },
            opacity: self.opacity,
            softness: self.softness,
        };
        brush.validate()?;
        Ok(brush)
    }
}

/// Where the points of a stroke are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointSpace {
    /// `[x, y]` is the pixel x, y of the texture (its centre); fractions fall between pixels.
    #[default]
    Pixels,
    /// UV, (0, 0) at the top-left corner of the texture and (1, 1) at the bottom-right.
    Uv,
    /// 0 to 1 across the rectangle the face `face` takes on the texture.
    Face,
}

/// What a fill compares colours with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillName {
    #[default]
    Connected,
    Color,
}

/// The fields of the steps (and the command's `within`) that take whole pixels, for the
/// catalog: a fraction is refused there (see the convention in `painting/pixel_box.rs`). A
/// stroke's points in pixels take fractions, which fall between the pixels.
pub const WHOLE_PIXELS: [&str; 16] = [
    "line.from",
    "line.to",
    "fill.at",
    "pixels.at",
    "rect.from",
    "rect.to",
    "ellipse.from",
    "ellipse.to",
    "gradient.from",
    "gradient.to",
    "copy.from.min",
    "copy.from.max",
    "copy.to",
    "stroke.source.at",
    "within.min",
    "within.max",
];

/// A box of whole pixels as an agent names it (see the convention in `painting/pixel_box.rs`):
/// `min` and `max`, two corner pixels, both included, in any order; or `face`, the pixel box of
/// that face of the piece (with `entity`). The `within` of a paint and the `from` of a copy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<ComponentId>,
}
impl BoxSpec {
    /// Whether it names a face, so the piece's mesh.
    pub fn needs_mesh(&self) -> bool {
        self.face.is_some()
    }
    /// The box on an image of `size`, through `surface` for a face; `field` names it in a
    /// refusal (`within`, `from`).
    pub fn resolve(
        &self,
        field: &str,
        size: [u32; 2],
        surface: Option<&Surface>,
    ) -> Result<PixelBox, String> {
        corners(
            Corners {
                field,
                names: ["min", "max"],
                ends: [self.min, self.max],
                face: self.face,
                image: "textura",
            },
            size,
            surface,
        )
    }
}

/// A rectangle or an ellipse as an agent names it: the box from the corner pixel `from` to
/// `to` (both included, any order) or the pixel box of the face `face`; filled, or only an
/// `outline` that many pixels thick inward.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShapeStep {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<ComponentId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub erase: bool,
    #[serde(default = "whole")]
    pub opacity: f32,
}

/// Which way a gradient without `from` and `to` runs across the box of the pixels it paints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// From the top row to the bottom one.
    #[default]
    Down,
    Up,
    /// From the left column to the right one.
    Right,
    Left,
}
impl Direction {
    /// The pixels at the two ends across `area`, centre to centre.
    fn ends(self, area: PixelBox) -> ([u32; 2], [u32; 2]) {
        let ([left, top], [right, bottom]) = (area.min(), area.max());
        match self {
            Self::Down => ([left, top], [left, bottom]),
            Self::Up => ([left, bottom], [left, top]),
            Self::Right => ([left, top], [right, top]),
            Self::Left => ([right, top], [left, top]),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
            Self::Right => "right",
            Self::Left => "left",
        }
    }
}

/// Which way a copied piece is mirrored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlipName {
    /// Left to right.
    #[serde(rename = "h")]
    Horizontal,
    /// Top to bottom.
    #[serde(rename = "v")]
    Vertical,
}

/// How a copied piece goes onto the image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyMode {
    /// In place of what is there, alpha too: the copy is the pixels as they were.
    #[default]
    Replace,
    /// Over what is there, by the piece's own alpha.
    Over,
}

/// Where a cloning stroke takes its colours: the pixel `at` is the one its first point copies,
/// and every other point the pixel as far from `at` (the Carimbo, aligned), on the painted
/// texture as it was when the stroke began or on the texture `texture`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloneSpec {
    pub at: [u32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// One step of a `paint` (`type` tells which).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum PaintStep {
    /// Pincel (Borracha with `erase`): one stroke through `points`, one coat however the brush
    /// overlaps itself.
    Stroke {
        points: Vec<[f32; 2]>,
        #[serde(default)]
        space: PointSpace,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<ComponentId>,
        brush: BrushSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        erase: bool,
        /// Instead of a colour, the colours of a source (the Carimbo).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<CloneSpec>,
    },
    /// Shift+click: a straight stroke from the pixel `from` to the pixel `to`.
    Line {
        from: [u32; 2],
        to: [u32; 2],
        brush: BrushSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        erase: bool,
    },
    /// Preencher by colour at the pixel `at`: the joined pixels of its colour, or every one.
    Fill {
        #[serde(default)]
        mode: FillName,
        at: [u32; 2],
        #[serde(default)]
        tolerance: u32,
        color: String,
    },
    /// Preencher by faces: those `select` names, or the whole piece.
    FillFaces {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        select: Option<Spec>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        piece: bool,
        color: String,
    },
    /// The pixels `at` take `color` as it is, alpha included.
    Pixels { at: Vec<[u32; 2]>, color: String },
    /// Formas, Retângulo: the box filled, or its outline.
    Rect(ShapeStep),
    /// Formas, Elipse: the ellipse inscribed in the box, filled, or its outline.
    Ellipse(ShapeStep),
    /// Gradiente: `colors[0]` at the pixel `from` to `colors[1]` at the pixel `to` (or across the
    /// box of the pixels it paints, in `direction`), laid over what is there; a transparent end
    /// leaves what is there. It paints the face `face`, the faces `select` names, the whole
    /// piece, or, with none of them, the whole image, always inside the command's clip.
    Gradient {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<[u32; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<[u32; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        direction: Option<Direction>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<ComponentId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        select: Option<Spec>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        piece: bool,
        colors: Vec<String>,
        #[serde(default = "whole")]
        opacity: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bands: Option<u32>,
    },
    /// Selecionar área, copy and paste: the pixels of the box `from` (of the texture `source`,
    /// or of the painted one) pasted with their top-left pixel at `to`, mirrored by `flip` and
    /// then turned `turns` quarters clockwise; `cut` leaves their place transparent.
    Copy {
        from: BoxSpec,
        to: [u32; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cut: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flip: Option<FlipName>,
        #[serde(default, skip_serializing_if = "is_zero")]
        turns: u32,
        #[serde(default)]
        mode: CopyMode,
    },
}
impl PaintStep {
    /// The `type` as written in JSON.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Stroke { .. } => "stroke",
            Self::Line { .. } => "line",
            Self::Fill { .. } => "fill",
            Self::FillFaces { .. } => "fill_faces",
            Self::Pixels { .. } => "pixels",
            Self::Rect(_) => "rect",
            Self::Ellipse(_) => "ellipse",
            Self::Gradient { .. } => "gradient",
            Self::Copy { .. } => "copy",
        }
    }
    /// The selection the step reads of the piece, when it reads one.
    pub fn select(&self) -> Option<&Spec> {
        match self {
            Self::FillFaces { select, .. } | Self::Gradient { select, .. } => select.as_ref(),
            _ => None,
        }
    }
    /// Whether the step needs the piece's mesh.
    pub fn needs_mesh(&self) -> bool {
        match self {
            Self::FillFaces { .. }
            | Self::Stroke {
                space: PointSpace::Face,
                ..
            } => true,
            Self::Rect(shape) | Self::Ellipse(shape) => shape.face.is_some(),
            Self::Gradient {
                face,
                select,
                piece,
                ..
            } => face.is_some() || select.is_some() || *piece,
            Self::Copy { from, .. } => from.needs_mesh(),
            _ => false,
        }
    }
    /// The other texture the step reads, when it names one, with the field that names it.
    pub fn texture(&self) -> Option<(&str, &'static str)> {
        match self {
            Self::Copy {
                source: Some(name), ..
            } => Some((name, "source")),
            Self::Stroke {
                source:
                    Some(CloneSpec {
                        texture: Some(name),
                        ..
                    }),
                ..
            } => Some((name, "source.texture")),
            _ => None,
        }
    }
}

/// The piece a `paint` paints through, when it names one.
#[derive(Clone, Copy, Debug)]
pub struct Surface<'a> {
    /// Its name, as errors give it.
    pub owner: &'a str,
    pub mesh: &'a EditableMesh,
    /// The filter of its material.
    pub nearest: bool,
}

/// The colour of a step: `color`, or transparent to erase.
fn color_of(color: Option<&String>, erase: bool) -> Result<[u8; 4], String> {
    match (color, erase) {
        (Some(_), true) => Err("erase apaga: tire color, ou tire erase para pintar".into()),
        (None, true) => Ok([0; 4]),
        (Some(color), false) => palette::from_hex(color),
        (None, false) => Err("falta color, a cor (#RRGGBB ou #RRGGBBAA), ou erase: true".into()),
    }
}

/// The rectangle the face `id` takes on the image, for points given in it.
fn face_box(surface: &Surface, id: ComponentId) -> Result<UvRect, String> {
    let face = surface
        .mesh
        .face(id)
        .ok_or_else(|| format!("A face {id} não existe na malha de {}", surface.owner))?;
    let rect = UvRect::around(face.corners.iter().map(|corner| Vec2::from(corner.uv)))
        .filter(|rect| rect.size().min_element() > 0.)
        .ok_or_else(|| format!("A face {id} de {} não tem área na textura", surface.owner))?;
    Ok(rect)
}

/// The piece of a step that paints through one, or why the step needs one.
fn on_piece<'s, 'a>(surface: Option<&'s Surface<'a>>) -> Result<&'s Surface<'a>, String> {
    surface.ok_or_else(|| {
        "este passo pinta pelas faces de uma peça: use entity em vez de texture".to_owned()
    })
}

/// The piece of a field that names its faces, or why it needs one.
fn piece_for<'s, 'a>(
    surface: Option<&'s Surface<'a>>,
    field: &str,
) -> Result<&'s Surface<'a>, String> {
    surface.ok_or_else(|| format!("{field} diz faces de uma peça: use entity em vez de texture"))
}

/// Refuses a face the piece's mesh does not have, naming `field`.
fn has_face(surface: &Surface, field: &str, face: ComponentId) -> Result<(), String> {
    match surface.mesh.face(face) {
        Some(_) => Ok(()),
        None => Err(format!(
            "{field}: a face {face} não existe na malha de {}",
            surface.owner
        )),
    }
}

/// Refuses a pixel off an image of `size`, naming `field` and the image (`textura`, or
/// `textura de origem`).
fn inside(field: &str, [x, y]: [u32; 2], size: [u32; 2], image: &str) -> Result<(), String> {
    if x < size[0] && y < size[1] {
        return Ok(());
    }
    Err(format!(
        "{field} [{x}, {y}] fica fora da {image} ({}×{}): os pixels vão de [0, 0] a [{}, {}]",
        size[0],
        size[1],
        size[0].saturating_sub(1),
        size[1].saturating_sub(1)
    ))
}

/// Refuses an opacity outside 0 to 1.
fn check_opacity(opacity: f32) -> Result<(), String> {
    if (0.0..=1.0).contains(&opacity) {
        Ok(())
    } else {
        Err(format!("opacity vai de 0 a 1; recebeu {opacity}"))
    }
}

/// A box as a step gives it: two corner pixels or a face.
struct Corners<'f> {
    /// The field holding them (`within`, `from`), or empty when they are the step's own.
    field: &'f str,
    /// The names of the two corners.
    names: [&'static str; 2],
    ends: [Option<[u32; 2]>; 2],
    face: Option<ComponentId>,
    /// The image they are on, for a refusal.
    image: &'static str,
}

/// The pixel box `given` names on an image of `size`; a corner off the image, a corner missing,
/// or corners and a face together are refused with the field.
fn corners(given: Corners, size: [u32; 2], surface: Option<&Surface>) -> Result<PixelBox, String> {
    let named = |name: &str| match given.field {
        "" => name.to_owned(),
        field => format!("{field}.{name}"),
    };
    let [a, b] = given.names.map(named);
    let face = named("face");
    match (given.ends, given.face) {
        ([Some(first), Some(second)], None) => {
            inside(&a, first, size, given.image)?;
            inside(&b, second, size, given.image)?;
            Ok(PixelBox::new(first, second))
        }
        ([None, None], Some(id)) => {
            let surface = piece_for(surface, &face)?;
            has_face(surface, &face, id)?;
            PixelBox::of_face(surface.mesh, id, size).map_err(|error| format!("{face}: {error}"))
        }
        (_, Some(_)) => Err(format!("dê {a} e {b} ou {face}, não os dois")),
        _ => Err(format!(
            "faltam os cantos da caixa: {a} e {b}, os dois pixels incluídos (em qualquer ordem), \
             ou {face}, a caixa de uma face (com entity)"
        )),
    }
}

/// Where the points of a stroke fall on an image of `size`, in pixels (a pixel's centre at its
/// index + 0.5).
fn stroke_centres(
    points: &[[f32; 2]],
    space: PointSpace,
    face: Option<ComponentId>,
    surface: Option<&Surface>,
    size: [u32; 2],
) -> Result<Vec<[f32; 2]>, String> {
    let scale = Vec2::new(size[0] as f32, size[1] as f32);
    let rect = match (space, face) {
        (PointSpace::Face, Some(face)) => Some(face_box(on_piece(surface)?, face)?),
        (PointSpace::Face, None) => {
            return Err("space \"face\" precisa de face: a face dos pontos".into());
        }
        (_, Some(_)) => {
            return Err("face só vale com space \"face\"".into());
        }
        _ => None,
    };
    Ok(points
        .iter()
        .map(|&[x, y]| match space {
            PointSpace::Pixels => [x + 0.5, y + 0.5],
            PointSpace::Uv => [x * scale.x, y * scale.y],
            PointSpace::Face => {
                let rect = rect.expect("checked above");
                let uv = rect.min + Vec2::new(x, y) * rect.size();
                [uv.x * scale.x, uv.y * scale.y]
            }
        })
        .collect())
}

/// The parts of a stroke through `at`: one dab where there is a single point.
fn stroke_parts(at: &[[f32; 2]]) -> Vec<([f32; 2], [f32; 2])> {
    if at.len() == 1 {
        vec![(at[0], at[0])]
    } else {
        at.windows(2).map(|pair| (pair[0], pair[1])).collect()
    }
}

/// About how many pixels `steps` walk on an image of `size`: each stamp of a brush walks the
/// box around it ([`painting::stamp_pixels`]), and a stroke (a cloning one too) stamps along
/// every part ([`painting::stroke_stamps`]); a shape walks its box cut to the image, a gradient
/// the image, and a copy its box twice (taken, then pasted), three times with `cut`, at most the
/// image each time (the box may be on a source texture, and a piece that does not fit is refused
/// before it is taken). The
/// fills walk the image once or so and are not counted, nor is a step that is refused for what
/// it gives.
pub fn work(steps: &[PaintStep], size: [u32; 2], surface: Option<&Surface>) -> u64 {
    let image = u64::from(size[0]) * u64::from(size[1]);
    let cut = |area: PixelBox| area.cut(size).map_or(0, |area| area.area());
    // A face's box when the piece is at hand; the image otherwise.
    let face_box = |face: ComponentId| {
        surface
            .and_then(|surface| PixelBox::of_face(surface.mesh, face, size).ok())
            .map_or(image, cut)
    };
    let parts = |at: &[[f32; 2]], radius: f32| -> u64 {
        let stamp = painting::stamp_pixels(radius, size);
        stroke_parts(at)
            .into_iter()
            .map(|(from, to)| {
                (painting::stroke_stamps(from, to, radius) as u64).saturating_mul(stamp)
            })
            .fold(0, u64::saturating_add)
    };
    steps
        .iter()
        .map(|step| match step {
            PaintStep::Stroke {
                points,
                space,
                face,
                brush,
                ..
            } if !points.is_empty()
                && points.len() <= MAX_POINTS
                && RADIUS.contains(&brush.radius) =>
            {
                stroke_centres(points, *space, *face, surface, size)
                    .map_or(0, |at| parts(&at, brush.radius))
            }
            PaintStep::Line {
                from, to, brush, ..
            } if RADIUS.contains(&brush.radius) => {
                let centre = |[x, y]: [u32; 2]| [x as f32 + 0.5, y as f32 + 0.5];
                parts(&[centre(*from), centre(*to)], brush.radius)
            }
            PaintStep::Rect(shape) | PaintStep::Ellipse(shape) => {
                match (shape.from, shape.to, shape.face) {
                    (Some(from), Some(to), _) => cut(PixelBox::new(from, to)),
                    (_, _, Some(face)) => face_box(face),
                    _ => 0,
                }
            }
            PaintStep::Gradient { .. } => image,
            PaintStep::Copy {
                from, cut: hole, ..
            } => {
                // The box may be on another texture (a source): what is taken and pasted is at
                // most the painted image, since a piece that does not fit is refused first.
                let area = match (from.min, from.max, from.face) {
                    (Some(min), Some(max), _) => PixelBox::new(min, max).area().min(image),
                    (_, _, Some(face)) => face_box(face),
                    _ => 0,
                };
                area.saturating_mul(if *hole { 3 } else { 2 })
            }
            _ => 0,
        })
        .fold(0, u64::saturating_add)
}

/// What a step reads besides the painted image.
pub struct Reach<'r, 't> {
    /// The faces a `select` names on the piece's mesh.
    pub faces: &'r dyn Fn(&Spec) -> Result<Vec<ComponentId>, String>,
    /// The texture a `source` names: another one, or none for the painted texture itself.
    pub textures: &'r dyn Fn(&str) -> Result<Option<&'t PaintImage>, String>,
}

/// Paints `steps` on `image`, in order, only on the pixels of `clip` when there is one (every
/// pixel a step writes, a cut's hole too), through `surface` when the steps name one; `reach`
/// gives the faces a `select` names and the textures a `source` names. Answers whether a pixel
/// changed. A step that is refused says which.
pub fn paint(
    image: &mut PaintImage,
    steps: &[PaintStep],
    surface: Option<&Surface>,
    clip: Option<&PixelMask>,
    reach: &Reach,
) -> Result<bool, String> {
    if steps.is_empty() {
        return Err("paint precisa de steps: os passos da pintura".into());
    }
    if steps.len() > MAX_STEPS {
        return Err(format!(
            "paint pinta até {MAX_STEPS} passos de uma vez; recebeu {}. Divida em mais comandos",
            steps.len()
        ));
    }
    let mut changed = false;
    for (index, step) in steps.iter().enumerate() {
        changed |= paint_step(image, step, surface, clip, reach)
            .map_err(|error| format!("Passo {index} ({}): {error}", step.name()))?;
    }
    Ok(changed)
}

/// Refuses more points than a step takes.
fn check_points(count: usize) -> Result<(), String> {
    match count {
        0 => Err("precisa de ao menos um ponto".into()),
        count if count > MAX_POINTS => Err(format!(
            "até {MAX_POINTS} pontos por passo; recebeu {count}"
        )),
        _ => Ok(()),
    }
}

/// The source of a cloning stroke whose first point falls at `first` (in pixels, a centre at
/// the index + 0.5) on an image of `size`: every point copies the pixel as far from it as `at`
/// is from the pixel under the first point.
fn stroke_source<'t>(
    clone: &CloneSpec,
    first: [f32; 2],
    size: [u32; 2],
    reach: &Reach<'_, 't>,
) -> Result<StrokeSource<'t>, String> {
    let other = match &clone.texture {
        Some(name) => (reach.textures)(name)?,
        None => None,
    };
    let (read, image) = match other {
        Some(other) => (other.size(), "textura de origem"),
        None => (size, "textura"),
    };
    inside("source.at", clone.at, read, image)?;
    let under = first.map(|at| at.floor() as i64);
    Ok(StrokeSource {
        offset: [
            i64::from(clone.at[0]) - under[0],
            i64::from(clone.at[1]) - under[1],
        ],
        image: other,
    })
}

fn paint_step(
    image: &mut PaintImage,
    step: &PaintStep,
    surface: Option<&Surface>,
    clip: Option<&PixelMask>,
    reach: &Reach,
) -> Result<bool, String> {
    let size = [image.width, image.height];
    match step {
        PaintStep::Stroke {
            points,
            space,
            face,
            brush,
            color,
            erase,
            source,
        } => {
            check_points(points.len())?;
            let brush = brush.brush()?;
            // A clone takes its colours from the source, never a colour of its own.
            let color = match source {
                Some(_) if color.is_some() || *erase => {
                    return Err(
                        "source copia as cores da origem: tire color e erase, ou tire source"
                            .into(),
                    );
                }
                Some(_) => None,
                None => Some(color_of(color.as_ref(), *erase)?),
            };
            let at = stroke_centres(points, *space, *face, surface, size)?;
            let source = match source {
                Some(clone) => Some(stroke_source(clone, at[0], size, reach)?),
                None => None,
            };
            let mut coats = StrokeMask::new(image);
            let mut changed = false;
            for (from, to) in stroke_parts(&at) {
                changed |= match (source, color) {
                    (Some(source), _) => {
                        image.stroke_part_from(&mut coats, from, to, &brush, source, clip)?
                    }
                    (None, Some(color)) => {
                        image.stroke_part_with(&mut coats, from, to, &brush, color, clip)?
                    }
                    (None, None) => unreachable!("a stroke has a colour or a source"),
                };
            }
            Ok(changed)
        }
        PaintStep::Rect(shape) | PaintStep::Ellipse(shape) => {
            let kind = match step {
                PaintStep::Rect(_) => ShapeKind::Rect,
                _ => ShapeKind::Ellipse,
            };
            let area = corners(
                Corners {
                    field: "",
                    names: ["from", "to"],
                    ends: [shape.from, shape.to],
                    face: shape.face,
                    image: "textura",
                },
                size,
                surface,
            )?;
            if shape.outline == Some(0) {
                return Err(
                    "outline é a espessura do contorno, de 1 pixel para cima; recebeu 0 (sem \
                     outline, a forma é cheia)"
                        .into(),
                );
            }
            check_opacity(shape.opacity)?;
            let color = color_of(shape.color.as_ref(), shape.erase)?;
            let laid = Shape {
                kind,
                area,
                outline: shape.outline,
            };
            image.shape(&laid, color, shape.opacity, clip)
        }
        PaintStep::Gradient {
            from,
            to,
            direction,
            face,
            select,
            piece,
            colors,
            opacity,
            bands,
        } => {
            let colors = match colors.as_slice() {
                [first, second] => [palette::from_hex(first)?, palette::from_hex(second)?],
                other => {
                    return Err(format!(
                        "colors tem as duas cores das pontas, a de from e a de to (uma pode ser \
                         transparente, como #RRGGBB00); recebeu {}",
                        other.len()
                    ));
                }
            };
            check_opacity(*opacity)?;
            if let Some(bands) = bands.filter(|bands| !(2..=MAX_BANDS).contains(bands)) {
                return Err(format!(
                    "bands vai de 2 a {MAX_BANDS} faixas; recebeu {bands} (sem bands, a mistura é lisa)"
                ));
            }
            // The pixels it paints: what face, select or piece names, inside the clip.
            let area = match (face, select, piece) {
                (None, None, false) => None,
                (Some(id), None, false) => {
                    let surface = piece_for(surface, "face")?;
                    has_face(surface, "face", *id)?;
                    Some(faces_mask(surface.mesh, &[*id], size, surface.nearest)?)
                }
                (None, Some(spec), false) => {
                    let surface = piece_for(surface, "select")?;
                    let ids = (reach.faces)(spec)?;
                    Some(faces_mask(surface.mesh, &ids, size, surface.nearest)?)
                }
                (None, None, true) => Some(piece_mask(piece_for(surface, "piece")?.mesh, size)?),
                _ => {
                    return Err(
                        "diga onde o gradiente pinta com um só de face, select e piece: true"
                            .into(),
                    );
                }
            };
            let mask = match (area, clip) {
                (Some(mut area), Some(clip)) => {
                    area.intersect(clip)?;
                    Some(Cow::Owned(area))
                }
                (Some(area), None) => Some(Cow::Owned(area)),
                (None, clip) => clip.map(Cow::Borrowed),
            };
            let (from, to) = match (from, to, direction) {
                (Some(from), Some(to), None) => {
                    inside("from", *from, size, "textura")?;
                    inside("to", *to, size, "textura")?;
                    if from == to {
                        return Err(format!(
                            "from e to são o mesmo pixel [{}, {}]: o gradiente vai do centro de \
                             um pixel ao de outro",
                            from[0], from[1]
                        ));
                    }
                    (*from, *to)
                }
                (None, None, direction) => {
                    let area = match mask.as_deref() {
                        Some(mask) => match mask.bounds() {
                            Some([left, top, right, bottom]) => {
                                PixelBox::new([left, top], [right, bottom])
                            }
                            None => return Ok(false),
                        },
                        None => PixelBox::image(size),
                    };
                    let direction = direction.unwrap_or_default();
                    let ends = direction.ends(area);
                    if ends.0 == ends.1 {
                        return Err(format!(
                            "a área que o gradiente pinta tem {}×{} pixels: não há para onde ir \
                             em direction \"{}\"; dê from e to, ou outra direction",
                            area.width(),
                            area.height(),
                            direction.name()
                        ));
                    }
                    ends
                }
                (Some(_), Some(_), Some(_)) => {
                    return Err(
                        "direction vale só sem from e to: com eles, o gradiente vai de from a to"
                            .into(),
                    );
                }
                _ => {
                    return Err(
                        "dê from e to, os pixels das duas pontas, ou nenhum dos dois (o gradiente \
                         atravessa a área que pinta, em direction)"
                            .into(),
                    );
                }
            };
            let pixel = |[x, y]: [u32; 2]| [i64::from(x), i64::from(y)];
            let gradient = Gradient {
                from: pixel(from),
                to: pixel(to),
                colors,
                opacity: *opacity,
                bands: *bands,
            };
            image.gradient(&gradient, mask.as_deref())
        }
        PaintStep::Copy {
            from,
            to,
            source,
            cut,
            flip,
            turns,
            mode,
        } => {
            if *turns > 3 {
                return Err(format!(
                    "turns vai de 0 a 3 quartos de volta no sentido horário; recebeu {turns}"
                ));
            }
            let other = match source {
                Some(name) => (reach.textures)(name)?,
                None => None,
            };
            if *cut && other.is_some() {
                return Err(
                    "cut deixaria transparente a textura de origem, e o paint muda só a textura \
                     que pinta: tire cut, ou copie dentro da mesma textura"
                        .into(),
                );
            }
            let read = other.unwrap_or(&*image);
            let area = corners(
                Corners {
                    field: "from",
                    names: ["min", "max"],
                    ends: [from.min, from.max],
                    face: from.face,
                    image: if other.is_some() {
                        "textura de origem"
                    } else {
                        "textura"
                    },
                },
                read.size(),
                surface,
            )?;
            // The piece's size after its turns, checked against to before anything is taken: a
            // box of a large source that does not fit is refused without copying it.
            let area = area
                .cut(read.size())
                .ok_or_else(|| "A caixa a copiar fica fora da imagem.".to_string())?;
            let [width, height] = if turns % 2 == 1 {
                [area.height(), area.width()]
            } else {
                [area.width(), area.height()]
            };
            inside("to", *to, size, "textura")?;
            let room = [size[0] - to[0], size[1] - to[1]];
            if width > room[0] || height > room[1] {
                return Err(format!(
                    "o pedaço de {width}×{height} pixels com o canto de cima à esquerda em to \
                     [{}, {}] passa da borda da textura ({}×{}); {}",
                    to[0],
                    to[1],
                    size[0],
                    size[1],
                    if width > size[0] || height > size[1] {
                        "ele não cabe nela".to_owned()
                    } else {
                        format!("to vai até [{}, {}]", size[0] - width, size[1] - height)
                    }
                ));
            }
            let mut piece = PixelPiece::take(read, area, None)?;
            match flip {
                Some(FlipName::Horizontal) => piece.flip(Flip::Horizontal),
                Some(FlipName::Vertical) => piece.flip(Flip::Vertical),
                None => {}
            }
            piece.turn(*turns);
            debug_assert_eq!(piece.size(), [width, height]);
            let mut changed = false;
            if *cut {
                changed |= piece.clear_origin(image, clip)?;
            }
            let mode = match mode {
                CopyMode::Replace => PasteMode::Replace,
                CopyMode::Over => PasteMode::Over,
            };
            let at = [i64::from(to[0]), i64::from(to[1])];
            changed |= piece.paste(image, at, mode, clip)?;
            Ok(changed)
        }
        PaintStep::Line {
            from,
            to,
            brush,
            color,
            erase,
        } => {
            let brush = brush.brush()?;
            let color = color_of(color.as_ref(), *erase)?;
            image.line(*from, *to, &brush, color, clip)
        }
        PaintStep::Fill {
            mode,
            at,
            tolerance,
            color,
        } => {
            let tolerance = u8::try_from(*tolerance).map_err(|_| {
                format!("tolerance vai de 0 a 255 em cada canal; recebeu {tolerance}")
            })?;
            Fill {
                mode: match mode {
                    FillName::Connected => FillMode::Connected,
                    FillName::Color => FillMode::Color,
                },
                at: *at,
                face: None,
                color: palette::from_hex(color)?,
                tolerance,
                nearest: true,
                mesh: None,
                lock: clip,
            }
            .apply(image)
        }
        PaintStep::FillFaces {
            select,
            piece: whole,
            color,
        } => {
            let surface = on_piece(surface)?;
            let color = palette::from_hex(color)?;
            let mut mask = match (select, whole) {
                (Some(_), true) => {
                    return Err("use select ou piece: true, não os dois".into());
                }
                (None, false) => {
                    return Err(
                        "diga as faces em select, ou piece: true para a peça inteira".into(),
                    );
                }
                (None, true) => piece_mask(surface.mesh, size)?,
                (Some(spec), false) => {
                    let ids = (reach.faces)(spec)?;
                    faces_mask(surface.mesh, &ids, size, surface.nearest)?
                }
            };
            if let Some(clip) = clip {
                mask.intersect(clip)?;
            }
            image.fill_mask(&mask, color)
        }
        PaintStep::Pixels { at, color } => {
            check_points(at.len())?;
            let color = palette::from_hex(color)?;
            if let Some([x, y]) = at
                .iter()
                .find(|[x, y]| *x >= image.width || *y >= image.height)
            {
                return Err(format!(
                    "o pixel [{x}, {y}] fica fora da textura ({}×{})",
                    image.width, image.height
                ));
            }
            let mut changed = false;
            for &[x, y] in at {
                if clip.is_none_or(|clip| clip.contains(x, y)) {
                    changed |= image.set_pixel(x, y, color);
                }
            }
            Ok(changed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document::Primitive, geometry::primitives};

    const BASE: [u8; 4] = [235, 231, 218, 255];
    const RED: [u8; 4] = [198, 82, 63, 255];
    const SIZE: [u32; 2] = [64, 64];

    fn cube() -> EditableMesh {
        primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap()
    }
    fn faces(mesh: &EditableMesh) -> Vec<ComponentId> {
        mesh.data().faces.iter().map(|face| face.id).collect()
    }
    fn image() -> PaintImage {
        PaintImage::new(SIZE[0], SIZE[1], BASE).unwrap()
    }
    /// The pixels of `image` that are not the base colour.
    fn painted(image: &PaintImage) -> Vec<[u32; 2]> {
        (0..image.height)
            .flat_map(|y| (0..image.width).map(move |x| [x, y]))
            .filter(|[x, y]| image.pixel(*x, *y) != BASE)
            .collect()
    }
    /// A pixel well inside `mask`.
    fn inside(mask: &PixelMask) -> [u32; 2] {
        let [left, top, right, bottom] = mask.bounds().unwrap();
        [(left + right) / 2, (top + bottom) / 2]
    }
    fn fill<'a>(mode: FillMode, at: [u32; 2], mesh: &'a EditableMesh) -> Fill<'a> {
        Fill {
            mode,
            at,
            face: None,
            color: RED,
            tolerance: 0,
            nearest: true,
            mesh: Some(mesh),
            lock: None,
        }
    }

    #[test]
    fn the_border_of_a_smooth_filter_spares_the_other_pieces() {
        use crate::document::{Entity, Scene, SceneKind};
        // Two squares side by side on the image, with no room between them.
        let square = |left: f32, right: f32| {
            let mut data = primitives::generate(Primitive::Plane, 8, Parameters::default())
                .unwrap()
                .data()
                .clone();
            for corner in data.faces.iter_mut().flat_map(|face| &mut face.corners) {
                corner.uv[0] = if corner.uv[0] < 0.5 { left } else { right };
                corner.uv[1] = if corner.uv[1] < 0.5 { 0.25 } else { 0.5 };
            }
            let mut piece = Entity::new("Peça", None);
            piece.mesh = Some(EditableMesh::new(data).unwrap());
            piece.material.texture = Some("atlas".into());
            piece
        };
        let (one, two) = (square(0.25, 0.5), square(0.5, 0.75));
        let mesh = one.mesh.clone().unwrap();
        let ids = faces(&mesh);
        let padded = faces_mask(&mesh, &ids, SIZE, false).unwrap();
        // From the pixel 16, 16 to 31, 31, and a pixel more around it.
        assert_eq!(padded.bounds(), Some([15, 15, 32, 32]));
        let mut project = Project::new("Borda");
        let mut scene = Scene::new("Cena", SceneKind::ThreeD);
        // A copy of the piece shows what it shows; only its neighbour holds the border.
        scene.entities = vec![one.clone(), one];
        project.scenes.push(scene);
        let mut mask = padded.clone();
        spare_other_pieces(&mut mask, &mesh, &ids, &project, "atlas").unwrap();
        assert_eq!(mask, padded);
        project.scenes[0].entities.push(two);
        spare_other_pieces(&mut mask, &mesh, &ids, &project, "outra").unwrap();
        assert_eq!(mask, padded);
        spare_other_pieces(&mut mask, &mesh, &ids, &project, "atlas").unwrap();
        // The neighbour shows the column 32 from the row 16 to the 31; the corners are nobody's.
        let mut expected = padded.clone();
        for y in 16..32 {
            assert!(expected.remove(32, y));
        }
        assert_eq!(mask, expected);

        // Opened again, every copy has a mesh of its own, and still counts once.
        let neighbour = project.scenes[0].entities.last().unwrap().clone();
        project.scenes[0].entities.extend(vec![neighbour; 5]);
        let saved = serde_json::to_string(&project).unwrap();
        let opened: Project = serde_json::from_str(&saved).unwrap();
        let mesh = opened.scenes[1].entities[0].mesh.clone().unwrap();
        let pieces = opened.scenes.iter().flat_map(|scene| &scene.entities);
        let meshes = pieces.filter_map(|piece| piece.mesh.as_ref());
        let revisions: std::collections::HashSet<_> = meshes.map(EditableMesh::revision).collect();
        assert_eq!(revisions.len(), 8);
        assert_eq!(other_meshes(&mesh, &opened, "atlas").len(), 1);
        let mut mask = padded;
        spare_other_pieces(&mut mask, &mesh, &ids, &opened, "atlas").unwrap();
        assert_eq!(mask, expected);
    }

    #[test]
    fn a_fill_by_face_takes_the_face_under_the_click_and_no_other() {
        let mesh = cube();
        let ids = faces(&mesh);
        let face = face_mask(&mesh, &ids[2..3], SIZE).unwrap();
        let mut image = image();
        let click = Fill {
            face: Some(ids[2]),
            ..fill(FillMode::Face, inside(&face), &mesh)
        };
        assert_eq!(click.apply(&mut image), Ok(true));
        assert_eq!(painted(&image), face.pixels().collect::<Vec<_>>());
        // The same click again changes nothing, and a click off every face fills nothing.
        assert_eq!(click.apply(&mut image), Ok(false));
        let mut untouched = self::image();
        let miss = fill(FillMode::Face, [0, 0], &mesh);
        assert_eq!(miss.apply(&mut untouched), Ok(false));
        assert!(painted(&untouched).is_empty());
    }

    #[test]
    fn a_fill_of_the_piece_takes_everything_it_shows() {
        let mesh = cube();
        let whole = piece_mask(&mesh, SIZE).unwrap();
        let mut image = image();
        assert_eq!(
            fill(FillMode::Piece, [3, 3], &mesh).apply(&mut image),
            Ok(true)
        );
        assert_eq!(painted(&image).len(), whole.count());
        // Without a piece, the modes that go by faces have nothing to fill.
        let mut plain = self::image();
        for mode in [FillMode::Face, FillMode::Piece] {
            let no_piece = Fill {
                mesh: None,
                face: Some(1),
                ..fill(mode, [3, 3], &mesh)
            };
            assert_eq!(no_piece.apply(&mut plain), Ok(false));
        }
        assert!(painted(&plain).is_empty());
    }

    #[test]
    fn the_modes_by_colour_fill_as_the_core_does() {
        let mesh = cube();
        let mut image = image();
        // An island of another colour, apart from the rest.
        for (x, y) in [(10, 10), (11, 10), (40, 40)] {
            image.set_pixel(x, y, [10, 10, 10, 255]);
        }
        let mut near = image.clone();
        assert_eq!(
            fill(FillMode::Connected, [10, 10], &mesh).apply(&mut near),
            Ok(true)
        );
        assert_eq!(near.pixel(11, 10), RED);
        assert_eq!(near.pixel(40, 40), [10, 10, 10, 255]);
        let mut all = image.clone();
        assert_eq!(
            fill(FillMode::Color, [10, 10], &mesh).apply(&mut all),
            Ok(true)
        );
        assert_eq!(all.pixel(40, 40), RED);
        assert_eq!(all.pixel(0, 0), BASE);
        // The tolerance takes the colours near the clicked one.
        image.set_pixel(12, 10, [14, 10, 10, 255]);
        let mut loose = image.clone();
        let click = Fill {
            tolerance: 4,
            ..fill(FillMode::Connected, [10, 10], &mesh)
        };
        assert_eq!(click.apply(&mut loose), Ok(true));
        assert_eq!(loose.pixel(12, 10), RED);
    }

    #[test]
    fn with_the_lock_every_fill_stays_inside_the_selected_faces() {
        let mesh = cube();
        let ids = faces(&mesh);
        let lock = face_mask(&mesh, &ids[..1], SIZE).unwrap();
        let at = inside(&lock);
        for mode in [
            FillMode::Connected,
            FillMode::Face,
            FillMode::Piece,
            FillMode::Color,
        ] {
            let mut image = image();
            let click = Fill {
                face: Some(ids[0]),
                lock: Some(&lock),
                ..fill(mode, at, &mesh)
            };
            assert_eq!(click.apply(&mut image), Ok(true), "{mode:?}");
            assert_eq!(
                painted(&image),
                lock.pixels().collect::<Vec<_>>(),
                "{mode:?}"
            );
            // The face of another click is outside the lock: nothing of it is filled.
            let mut other = self::image();
            let outside = Fill {
                face: Some(ids[3]),
                lock: Some(&lock),
                ..fill(
                    FillMode::Face,
                    inside(&face_mask(&mesh, &ids[3..4], SIZE).unwrap()),
                    &mesh,
                )
            };
            assert_eq!(outside.apply(&mut other), Ok(false));
        }
        // A lock made for an image of another size is refused, as the core says.
        let small = PixelMask::new([32, 32]).unwrap();
        let mut image = image();
        let click = Fill {
            lock: Some(&small),
            ..fill(FillMode::Piece, at, &mesh)
        };
        assert!(click.apply(&mut image).unwrap_err().contains("tamanhos"));
    }

    #[test]
    fn a_smooth_material_fills_the_pixels_it_blends_into_the_edges() {
        let mesh = cube();
        let ids = faces(&mesh);
        let sharp = faces_mask(&mesh, &ids[..1], SIZE, true).unwrap();
        let smooth = faces_mask(&mesh, &ids[..1], SIZE, false).unwrap();
        assert_eq!(sharp, face_mask(&mesh, &ids[..1], SIZE).unwrap());
        assert_eq!(smooth, padded_face_mask(&mesh, &ids[..1], SIZE).unwrap());
        assert!(sharp.pixels().all(|[x, y]| smooth.contains(x, y)));
    }

    fn no_faces(_: &Spec) -> Result<Vec<ComponentId>, String> {
        Err("sem peça".into())
    }
    fn no_textures(name: &str) -> Result<Option<&'static PaintImage>, String> {
        Err(format!("sem a textura {name}"))
    }
    fn reach() -> Reach<'static, 'static> {
        Reach {
            faces: &no_faces,
            textures: &no_textures,
        }
    }

    #[test]
    fn a_stroke_in_pixels_is_the_stroke_of_the_brush_through_the_pixel_centres() {
        let brush = BrushSpec {
            radius: 2.,
            shape: ShapeName::Round,
            opacity: 0.5,
            softness: 0.25,
        };
        let step = PaintStep::Stroke {
            points: vec![[4., 4.], [20., 9.], [30., 30.]],
            space: PointSpace::Pixels,
            face: None,
            brush,
            color: Some("#C6523F".into()),
            erase: false,
            source: None,
        };
        let mut agent = image();
        assert_eq!(paint(&mut agent, &[step], None, None, &reach()), Ok(true));
        let mut by_hand = image();
        let mut coats = StrokeMask::new(&by_hand);
        let core = brush.brush().unwrap();
        for (from, to) in [([4.5, 4.5], [20.5, 9.5]), ([20.5, 9.5], [30.5, 30.5])] {
            by_hand
                .stroke_part_with(&mut coats, from, to, &core, RED, None)
                .unwrap();
        }
        assert_eq!(agent, by_hand);
        // Erasing takes the pixels' alpha away, as the eraser does.
        let erase = PaintStep::Stroke {
            points: vec![[0.25, 0.25]],
            space: PointSpace::Uv,
            face: None,
            brush: BrushSpec {
                radius: 3.,
                ..brush
            },
            color: None,
            erase: true,
            source: None,
        };
        let mut erased = image();
        paint(&mut erased, &[erase], None, None, &reach()).unwrap();
        assert!(erased.pixel(16, 16)[3] < 255);
    }

    #[test]
    fn steps_are_refused_by_what_is_wrong_with_them() {
        let brush = BrushSpec {
            radius: 4000.,
            shape: ShapeName::Square,
            opacity: 1.,
            softness: 0.,
        };
        let line = PaintStep::Line {
            from: [0, 0],
            to: [3, 3],
            brush,
            color: Some("#FFFFFF".into()),
            erase: false,
        };
        let refused = paint(&mut image(), &[line], None, None, &reach()).unwrap_err();
        assert!(
            refused.starts_with("Passo 0 (line): brush.radius vai de 0.5 a 2048"),
            "{refused}"
        );
        let pixels = PaintStep::Pixels {
            at: vec![[1, 1], [64, 2]],
            color: "#000000".into(),
        };
        let refused = paint(&mut image(), &[pixels], None, None, &reach()).unwrap_err();
        assert_eq!(
            refused,
            "Passo 0 (pixels): o pixel [64, 2] fica fora da textura (64×64)"
        );
        let faces_step = PaintStep::FillFaces {
            select: None,
            piece: true,
            color: "#000000".into(),
        };
        let refused = paint(&mut image(), &[faces_step], None, None, &reach()).unwrap_err();
        assert!(
            refused.contains("use entity em vez de texture"),
            "{refused}"
        );
        let many = vec![
            PaintStep::Pixels {
                at: vec![[0, 0]],
                color: "#000000".into(),
            };
            MAX_STEPS + 1
        ];
        let refused = paint(&mut image(), &many, None, None, &reach()).unwrap_err();
        assert!(refused.contains("até 64 passos"), "{refused}");
    }

    #[test]
    fn a_stroke_on_a_face_runs_across_the_rectangle_it_takes_on_the_texture() {
        let mesh = cube();
        let ids = faces(&mesh);
        let surface = Surface {
            owner: "Caixa",
            mesh: &mesh,
            nearest: true,
        };
        let shown = face_mask(&mesh, &ids[..1], SIZE).unwrap();
        let mut image = image();
        let step = |face: ComponentId| PaintStep::Stroke {
            points: vec![[0.5, 0.5]],
            space: PointSpace::Face,
            face: Some(face),
            brush: BrushSpec {
                radius: 1.,
                shape: ShapeName::Square,
                opacity: 1.,
                softness: 0.,
            },
            color: Some("#C6523F".into()),
            erase: false,
            source: None,
        };
        assert_eq!(
            paint(&mut image, &[step(ids[0])], Some(&surface), None, &reach()),
            Ok(true)
        );
        assert!(painted(&image).iter().all(|[x, y]| shown.contains(*x, *y)));
        let missing = step(9999);
        let refused = paint(&mut image, &[missing], Some(&surface), None, &reach()).unwrap_err();
        assert_eq!(
            refused,
            "Passo 0 (stroke): A face 9999 não existe na malha de Caixa"
        );
    }
}
