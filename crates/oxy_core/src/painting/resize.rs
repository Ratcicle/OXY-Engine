//! A texture of another size: the picture stretched, or the canvas around it grown or cut.
//!
//! Stretching keeps every UV valid. Changing the canvas moves the picture on the image, so the
//! pieces that use it get new UVs ([`canvas_uvs`]) and go on showing the same pixels.
use super::{PaintImage, mask::piece_mask};
use crate::{
    document::{Entity, Primitive, Project},
    geometry::{EditableMesh, primitives},
};

/// The largest side of a texture, the one an atlas grows to.
pub const MAX_SIDE: u32 = crate::geometry::atlas::MAX_SIDE;

/// How far past the border, in pixels, a UV still counts as on the image.
const EDGE: f64 = 1. / 256.;

/// The part of the picture that stays where it is when the canvas changes size; the space
/// comes and goes on the other sides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
    #[default]
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}
impl Anchor {
    /// How much of the room an axis gains goes before the picture, in halves: across and down.
    fn halves(self) -> [i64; 2] {
        match self {
            Self::TopLeft => [0, 0],
            Self::Top => [1, 0],
            Self::TopRight => [2, 0],
            Self::Left => [0, 1],
            Self::Center => [1, 1],
            Self::Right => [2, 1],
            Self::BottomLeft => [0, 2],
            Self::Bottom => [1, 2],
            Self::BottomRight => [2, 2],
        }
    }
}

/// Refuses a size a texture cannot have: each side from 1 to [`MAX_SIDE`] pixels, a power of
/// two or not.
pub fn check_size(size: [u32; 2]) -> Result<(), String> {
    if size.iter().any(|side| !(1..=MAX_SIDE).contains(side)) {
        return Err(format!(
            "Uma textura tem de 1 a {MAX_SIDE} pixels de largura e de altura; recebeu {}×{}. \
             Escolha um tamanho nessa faixa.",
            size[0], size[1]
        ));
    }
    Ok(())
}

/// Where the corner of the picture of an image of `old` size lands on a canvas of `new` size
/// around `anchor`: negative where the canvas cuts it. An odd pixel of a centred change comes
/// and goes at the far side (right, bottom), so growing and cutting back gives the same picture.
pub fn canvas_offset(old: [u32; 2], new: [u32; 2], anchor: Anchor) -> [i64; 2] {
    let halves = anchor.halves();
    [0, 1].map(|axis| (i64::from(new[axis]) - i64::from(old[axis])) * halves[axis] / 2)
}

impl PaintImage {
    /// The picture stretched to `size`, each pixel taking the nearest one of the original. The
    /// UVs of the pieces that use it stay as they are.
    pub fn scaled(&self, size: [u32; 2]) -> Result<Self, String> {
        check_size(size)?;
        self.validate()?;
        let [width, height] = size;
        // The pixel under the centre of each new one.
        let nearest = |at: u32, new: u32, old: u32| {
            ((2 * u64::from(at) + 1) * u64::from(old) / (2 * u64::from(new))) as u32
        };
        let columns: Vec<u32> = (0..width).map(|x| nearest(x, width, self.width)).collect();
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            let row = nearest(y, height, self.height);
            for column in &columns {
                pixels.extend_from_slice(&self.pixel(*column, row));
            }
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }
    /// The picture on a canvas of `size`, unscaled and held by `anchor`: what no longer fits is
    /// cut and the new room is transparent. The pieces that use it need [`canvas_uvs`];
    /// [`change_canvas`] does both and checks what they would lose.
    pub fn with_canvas(&self, size: [u32; 2], anchor: Anchor) -> Result<Self, String> {
        check_size(size)?;
        self.validate()?;
        let [width, height] = size;
        let [across, down] = canvas_offset([self.width, self.height], size, anchor);
        let mut canvas = Self::new(width, height, [0; 4])?;
        // The columns of the picture that stay, and where they go.
        let first = (-across).max(0);
        let last = i64::from(self.width).min(i64::from(width) - across);
        if first >= last {
            return Ok(canvas);
        }
        let bytes = (last - first) as usize * 4;
        for y in 0..i64::from(self.height) {
            let to = y + down;
            if !(0..i64::from(height)).contains(&to) {
                continue;
            }
            let from = (y * i64::from(self.width) + first) as usize * 4;
            let into = (to * i64::from(width) + first + across) as usize * 4;
            canvas.pixels[into..into + bytes].copy_from_slice(&self.pixels[from..from + bytes]);
        }
        Ok(canvas)
    }
}

/// `mesh` with the UVs that show, on a canvas of `new` size around `anchor`, the pixels its
/// faces showed on the image of `old` size. A UV past the border goes on pointing past it,
/// where the image repeats its last row of pixels: [`check_canvas`] tells when that changes
/// what a face shows.
pub fn canvas_uvs(
    mesh: &EditableMesh,
    old: [u32; 2],
    new: [u32; 2],
    anchor: Anchor,
) -> Result<EditableMesh, String> {
    if old.contains(&0) {
        return Err("A textura atual não tem pixels.".into());
    }
    check_size(new)?;
    let offset = canvas_offset(old, new, anchor);
    let mut data = mesh.data().clone();
    for corner in data.faces.iter_mut().flat_map(|face| &mut face.corners) {
        for axis in 0..2 {
            corner.uv[axis] = ((f64::from(corner.uv[axis]) * f64::from(old[axis])
                + offset[axis] as f64)
                / f64::from(new[axis])) as f32;
        }
    }
    EditableMesh::new(data)
}

/// Refuses a change of canvas, from `old` to `new` size around `anchor`, that changes what
/// `mesh` shows: one that cuts pixels a face shows, or that moves a border a face points past.
pub fn check_canvas(
    mesh: &EditableMesh,
    old: [u32; 2],
    new: [u32; 2],
    anchor: Anchor,
) -> Result<(), String> {
    check_size(new)?;
    // The mask refuses an image that has no pixels.
    let shown = piece_mask(mesh, old)?.bounds();
    let offset = canvas_offset(old, new, anchor);
    // The pixels of the old image that stay: from `kept[axis][0]` to before `kept[axis][1]`.
    let kept = [0, 1].map(|axis| {
        [
            (-offset[axis]).max(0),
            i64::from(old[axis]).min(i64::from(new[axis]) - offset[axis]),
        ]
    });
    if let Some([left, top, right, bottom]) = shown {
        let stays = |axis: usize, first: u32, last: u32| {
            i64::from(first) >= kept[axis][0] && i64::from(last) < kept[axis][1]
        };
        if !stays(0, left, right) || !stays(1, top, bottom) {
            return Err(
                "O novo tamanho cortaria pixels que a peça mostra. Escolha um tamanho maior ou \
                 outra âncora, ou confirme o corte para perder esses pixels."
                    .into(),
            );
        }
    }
    // Past a border the image repeats its last row of pixels: that row has to stay the last.
    let moved = [0, 1].map(|axis| {
        [
            offset[axis] != 0,
            offset[axis] + i64::from(old[axis]) != i64::from(new[axis]),
        ]
    });
    let past_moved_border = mesh
        .data()
        .faces
        .iter()
        .flat_map(|face| &face.corners)
        .any(|corner| {
            (0..2).any(|axis| {
                let at = f64::from(corner.uv[axis]) * f64::from(old[axis]);
                (at < -EDGE && moved[axis][0])
                    || (at > f64::from(old[axis]) + EDGE && moved[axis][1])
            })
        });
    if past_moved_border {
        return Err(
            "A peça usa a imagem além da borda, onde a última fileira de pixels se repete, e \
             mexer nesse lado da tela mudaria o que ela mostra. Escolha uma âncora que mantenha \
             esse lado no lugar, ou confirme a mudança."
                .into(),
        );
    }
    Ok(())
}

/// A texture on its new canvas and the pieces that use it, in the order they were given, with
/// their new UVs.
#[derive(Clone, Debug, PartialEq)]
pub struct CanvasChange {
    pub image: PaintImage,
    pub meshes: Vec<EditableMesh>,
}

/// Changes the canvas of `image` to `size` around `anchor` and gives every one of `meshes`, the
/// pieces that use it, the UVs that keep the picture in the same place on each face. A change
/// that would alter what a piece shows ([`check_canvas`]) is refused unless `allow_loss`.
pub fn change_canvas(
    image: &PaintImage,
    meshes: &[&EditableMesh],
    size: [u32; 2],
    anchor: Anchor,
    allow_loss: bool,
) -> Result<CanvasChange, String> {
    let old = [image.width, image.height];
    check_size(size)?;
    image.validate()?;
    if !allow_loss {
        for mesh in meshes {
            check_canvas(mesh, old, size, anchor)?;
        }
    }
    Ok(CanvasChange {
        image: image.with_canvas(size, anchor)?,
        meshes: meshes
            .iter()
            .map(|mesh| canvas_uvs(mesh, old, size, anchor))
            .collect::<Result<_, _>>()?,
    })
}

/// A texture of a project on its new canvas, after [`change_texture_canvas`] gave the pieces
/// that show it their new UVs.
#[derive(Clone, Debug, PartialEq)]
pub struct TextureCanvas {
    pub image: PaintImage,
    /// The names of the ready-made shapes that became editable meshes: only a mesh keeps UVs
    /// of its own.
    pub converted: Vec<String>,
}

/// Whether `entity` is a 3D piece that shows the texture `id` through its own UVs. A 2D shape
/// and an image of the interface show the whole image, whatever its size.
fn shows_by_uv(entity: &Entity, id: &str) -> bool {
    entity.material.texture.as_deref() == Some(id)
        && (entity.mesh.is_some()
            || entity.primitive.is_some_and(|primitive| {
                !matches!(
                    primitive,
                    Primitive::Rectangle | Primitive::Circle | Primitive::Sprite
                )
            }))
}

/// Changes the canvas of the texture `id` of `project`, whose pixels are `image`, to `size`
/// around `anchor`: every 3D piece that shows it, in the scenes and in the models, gets the UVs
/// that keep the picture in the same place on each face ([`change_canvas`], with the same
/// `allow_loss`). A ready-made shape among them becomes an editable mesh, as its first edit
/// would make it. Answers the new image, for the caller to put in place of the old one; a
/// change that is refused leaves the project as it was.
pub fn change_texture_canvas(
    project: &mut Project,
    id: &str,
    image: &PaintImage,
    size: [u32; 2],
    anchor: Anchor,
    allow_loss: bool,
) -> Result<TextureCanvas, String> {
    // Each piece as an editable mesh, in the order the project is walked below.
    let mut pieces: Vec<Entity> = Vec::new();
    let mut converted = Vec::new();
    for entity in project
        .scenes
        .iter()
        .flat_map(|scene| &scene.entities)
        .chain(
            project
                .assets
                .iter()
                .filter_map(|asset| asset.model.as_ref())
                .flatten(),
        )
        .filter(|entity| shows_by_uv(entity, id))
    {
        let mut piece = entity.clone();
        if piece.mesh.is_none() {
            primitives::convert(&mut piece)?;
            converted.push(piece.name.clone());
        }
        pieces.push(piece);
    }
    let meshes: Vec<&EditableMesh> = pieces
        .iter()
        .map(|piece| piece.mesh.as_ref().expect("Converted above"))
        .collect();
    let change = change_canvas(image, &meshes, size, anchor, allow_loss)?;
    let Project { scenes, assets, .. } = project;
    let entities = scenes
        .iter_mut()
        .flat_map(|scene| &mut scene.entities)
        .chain(
            assets
                .iter_mut()
                .filter_map(|asset| asset.model.as_mut())
                .flatten(),
        )
        .filter(|entity| shows_by_uv(entity, id));
    for ((entity, mut piece), mesh) in entities.zip(pieces).zip(change.meshes) {
        piece.mesh = Some(mesh);
        *entity = piece;
    }
    Ok(TextureCanvas {
        image: change.image,
        converted,
    })
}
