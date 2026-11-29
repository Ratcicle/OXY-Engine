//! Painting as the Estúdio's Pintura tab does it, for the editor and the agents alike: the
//! pixels the selected faces may change (the lock to them), one click of Preencher, and the
//! steps an agent names as data ([`PaintStep`]), each one the core call a tool of the tab makes.
use crate::{
    geometry::{ComponentId, EditableMesh, uv::UvRect},
    painting::{
        self, Brush, BrushShape, PaintImage, PixelMask, StrokeMask,
        mask::{face_mask, padded_face_mask, piece_mask},
        palette,
    },
    studio::select::Spec,
};
use glam::Vec2;
use serde::{Deserialize, Serialize};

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

/// The fields of the steps that take whole pixels, for the catalog: a fraction is refused
/// there. A stroke's points in pixels take fractions, which fall between the pixels.
pub const WHOLE_PIXELS: [&str; 4] = ["line.from", "line.to", "fill.at", "pixels.at"];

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
        }
    }
    /// The selection the step reads of the piece, when it reads one.
    pub fn select(&self) -> Option<&Spec> {
        match self {
            Self::FillFaces { select, .. } => select.as_ref(),
            _ => None,
        }
    }
    /// Whether the step needs the piece's mesh.
    pub fn needs_mesh(&self) -> bool {
        matches!(
            self,
            Self::FillFaces { .. }
                | Self::Stroke {
                    space: PointSpace::Face,
                    ..
                }
        )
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

/// About how many pixels the brushes of `steps` walk on an image of `size`: each stamp walks
/// the box around the brush ([`painting::stamp_pixels`]), and a stroke stamps along every part
/// ([`painting::stroke_stamps`]). The fills walk the image once or so and are not counted, nor
/// is a step that is refused for what it gives.
pub fn work(steps: &[PaintStep], size: [u32; 2], surface: Option<&Surface>) -> u64 {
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
            _ => 0,
        })
        .fold(0, u64::saturating_add)
}

/// Paints `steps` on `image`, in order, only on the pixels of `clip` when there is one, through
/// `surface` when the steps name one; `faces` gives the faces a `select` names on its mesh.
/// Answers whether a pixel changed. A step that is refused says which.
pub fn paint(
    image: &mut PaintImage,
    steps: &[PaintStep],
    surface: Option<&Surface>,
    clip: Option<&PixelMask>,
    faces: &dyn Fn(&Spec) -> Result<Vec<ComponentId>, String>,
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
        changed |= paint_step(image, step, surface, clip, faces)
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

fn paint_step(
    image: &mut PaintImage,
    step: &PaintStep,
    surface: Option<&Surface>,
    clip: Option<&PixelMask>,
    faces: &dyn Fn(&Spec) -> Result<Vec<ComponentId>, String>,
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
        } => {
            check_points(points.len())?;
            let brush = brush.brush()?;
            let color = color_of(color.as_ref(), *erase)?;
            let at = stroke_centres(points, *space, *face, surface, size)?;
            let mut coats = StrokeMask::new(image);
            let mut changed = false;
            for (from, to) in stroke_parts(&at) {
                changed |= image.stroke_part_with(&mut coats, from, to, &brush, color, clip)?;
            }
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
                    let ids = faces(spec)?;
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
    use crate::{
        document::Primitive,
        geometry::primitives::{self, Parameters},
    };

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
        };
        let mut agent = image();
        assert_eq!(paint(&mut agent, &[step], None, None, &no_faces), Ok(true));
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
        };
        let mut erased = image();
        paint(&mut erased, &[erase], None, None, &no_faces).unwrap();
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
        let refused = paint(&mut image(), &[line], None, None, &no_faces).unwrap_err();
        assert!(
            refused.starts_with("Passo 0 (line): brush.radius vai de 0.5 a 2048"),
            "{refused}"
        );
        let pixels = PaintStep::Pixels {
            at: vec![[1, 1], [64, 2]],
            color: "#000000".into(),
        };
        let refused = paint(&mut image(), &[pixels], None, None, &no_faces).unwrap_err();
        assert_eq!(
            refused,
            "Passo 0 (pixels): o pixel [64, 2] fica fora da textura (64×64)"
        );
        let faces_step = PaintStep::FillFaces {
            select: None,
            piece: true,
            color: "#000000".into(),
        };
        let refused = paint(&mut image(), &[faces_step], None, None, &no_faces).unwrap_err();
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
        let refused = paint(&mut image(), &many, None, None, &no_faces).unwrap_err();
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
        };
        assert_eq!(
            paint(&mut image, &[step(ids[0])], Some(&surface), None, &no_faces),
            Ok(true)
        );
        assert!(painted(&image).iter().all(|[x, y]| shown.contains(*x, *y)));
        let missing = step(9999);
        let refused = paint(&mut image, &[missing], Some(&surface), None, &no_faces).unwrap_err();
        assert_eq!(
            refused,
            "Passo 0 (stroke): A face 9999 não existe na malha de Caixa"
        );
    }
}
