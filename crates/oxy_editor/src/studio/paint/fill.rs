//! Preencher and the lock to the selected faces: the pixels each of them may change.
use super::options::FillMode;
use oxy_core::{
    document::{Entity, Id, Primitive},
    geometry::{ComponentId, EditableMesh, primitives::Parameters},
    painting::{
        PaintImage, PixelMask,
        mask::{face_mask, padded_face_mask, piece_mask},
    },
};
use std::sync::Arc;

/// The pixels `faces` show on an image of `size` under a material of this filter: with a smooth
/// filter, also the ones around them that it blends into their edges and no other face shows.
pub(crate) fn faces_mask(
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

/// One click of Preencher.
pub(crate) struct Fill<'a> {
    pub(crate) mode: FillMode,
    /// The clicked pixel.
    pub(crate) at: [u32; 2],
    /// The face under the click, when there is one.
    pub(crate) face: Option<ComponentId>,
    pub(crate) color: [u8; 4],
    pub(crate) tolerance: u8,
    /// The filter of the piece's material.
    pub(crate) nearest: bool,
    /// The piece, for the modes that fill by its faces.
    pub(crate) mesh: Option<&'a EditableMesh>,
    /// The pixels painting is locked to, when it is.
    pub(crate) lock: Option<&'a PixelMask>,
}
impl Fill<'_> {
    /// Fills `image`; true when a pixel changed. A click that names no face, in the modes that
    /// need one, fills nothing.
    pub(crate) fn apply(&self, image: &mut PaintImage) -> Result<bool, String> {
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

/// What a mask of the selected faces was made from: while it is the same, the mask is too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LockKey {
    texture: Id,
    size: [u32; 2],
    piece: Id,
    /// The revision of the piece's mesh, or what a ready-made shape is generated from.
    revision: u64,
    shape: Option<(Primitive, u32, [u32; 11])>,
    faces: Vec<ComponentId>,
    nearest: bool,
}
impl LockKey {
    pub(crate) fn new(
        texture: &str,
        size: [u32; 2],
        piece: &Entity,
        faces: &[ComponentId],
    ) -> Self {
        let mut faces = faces.to_vec();
        faces.sort_unstable();
        faces.dedup();
        Self {
            texture: texture.to_owned(),
            size,
            piece: piece.id.clone(),
            revision: piece.mesh.as_ref().map_or(0, EditableMesh::revision),
            shape: piece
                .primitive
                .filter(|_| piece.mesh.is_none())
                .map(|primitive| {
                    (
                        primitive,
                        piece.segments,
                        Parameters::for_entity(piece).bits(),
                    )
                }),
            faces,
            nearest: piece.material.nearest,
        }
    }
}

/// The pixels of the selected faces, kept from frame to frame: made again only when the
/// texture, the piece or the selection changes.
#[derive(Default)]
pub(crate) struct FaceLock {
    cached: Option<(LockKey, Option<Arc<PixelMask>>)>,
    /// How many masks were made.
    #[cfg(test)]
    pub(crate) builds: u64,
}
impl FaceLock {
    /// Whether the mask kept was made for `key`.
    pub(crate) fn holds(&self, key: &LockKey) -> bool {
        self.cached.as_ref().is_some_and(|(old, _)| old == key)
    }
    /// Keeps the mask of `key`, made by `build` when the last one was of another key. Answers
    /// why it could not be made, once: there is then no mask, and nothing to paint inside.
    pub(crate) fn refresh(
        &mut self,
        key: LockKey,
        build: impl FnOnce() -> Result<PixelMask, String>,
    ) -> Option<String> {
        if self.holds(&key) {
            return None;
        }
        #[cfg(test)]
        {
            self.builds += 1;
        }
        let (mask, error) = match build() {
            Ok(mask) => (Some(Arc::new(mask)), None),
            Err(error) => (None, Some(error)),
        };
        self.cached = Some((key, mask));
        error
    }
    /// Painting is not locked: the mask goes.
    pub(crate) fn clear(&mut self) {
        self.cached = None;
    }
    /// The pixels painting is locked to, when it is.
    pub(crate) fn mask(&self) -> Option<Arc<PixelMask>> {
        self.cached.as_ref().and_then(|(_, mask)| mask.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::geometry::primitives;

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

    fn piece() -> Entity {
        let mut piece = Entity::new("Peça", Some(Primitive::Cube));
        primitives::convert(&mut piece).unwrap();
        piece
    }

    #[test]
    fn the_mask_of_the_lock_is_made_once_for_the_same_selection() {
        let piece = piece();
        let mesh = piece.mesh.clone().unwrap();
        let ids = faces(&mesh);
        let mut lock = FaceLock::default();
        assert!(lock.mask().is_none());
        let build = |faces: &[ComponentId]| face_mask(&mesh, faces, SIZE);
        for _ in 0..3 {
            let key = LockKey::new("atlas", SIZE, &piece, &ids[..2]);
            assert_eq!(lock.refresh(key, || build(&ids[..2])), None);
        }
        assert_eq!(lock.builds, 1);
        assert_eq!(*lock.mask().unwrap(), build(&ids[..2]).unwrap());
        // The order of the selection is not another selection.
        let key = LockKey::new("atlas", SIZE, &piece, &[ids[1], ids[0], ids[1]]);
        assert_eq!(lock.refresh(key, || panic!("the same faces")), None);
        assert_eq!(lock.builds, 1);
    }

    #[test]
    fn the_mask_of_the_lock_follows_the_texture_the_piece_and_the_selection() {
        let piece = piece();
        let mesh = piece.mesh.clone().unwrap();
        let ids = faces(&mesh);
        let base = LockKey::new("atlas", SIZE, &piece, &ids[..2]);
        // Another selection, another texture and another size of the same texture.
        assert_ne!(base, LockKey::new("atlas", SIZE, &piece, &ids[..3]));
        assert_ne!(base, LockKey::new("outra", SIZE, &piece, &ids[..2]));
        assert_ne!(base, LockKey::new("atlas", [128, 64], &piece, &ids[..2]));
        // The same piece edited: its mesh is another revision.
        let mut edited = piece.clone();
        edited.mesh = Some(EditableMesh::new(mesh.data().clone()).unwrap());
        assert_ne!(base, LockKey::new("atlas", SIZE, &edited, &ids[..2]));
        // Another piece, and the same piece under the other filter.
        let mut other = piece.clone();
        other.id = "outra peça".into();
        assert_ne!(base, LockKey::new("atlas", SIZE, &other, &ids[..2]));
        let mut smooth = piece.clone();
        smooth.material.nearest = false;
        assert_ne!(base, LockKey::new("atlas", SIZE, &smooth, &ids[..2]));
        // A ready-made shape is told by what generates it.
        let shape = Entity::new("Forma", Some(Primitive::Cylinder));
        let mut more = shape.clone();
        more.segments += 4;
        assert_ne!(
            LockKey::new("atlas", SIZE, &shape, &[1]),
            LockKey::new("atlas", SIZE, &more, &[1])
        );
        assert_eq!(
            LockKey::new("atlas", SIZE, &shape, &[1]),
            LockKey::new("atlas", SIZE, &shape.clone(), &[1])
        );

        let mut lock = FaceLock::default();
        lock.refresh(base.clone(), || face_mask(&mesh, &ids[..2], SIZE));
        let changed = LockKey::new("atlas", SIZE, &piece, &ids[..3]);
        lock.refresh(changed.clone(), || face_mask(&mesh, &ids[..3], SIZE));
        assert_eq!(lock.builds, 2);
        assert_eq!(
            *lock.mask().unwrap(),
            face_mask(&mesh, &ids[..3], SIZE).unwrap()
        );
        // A mask that cannot be made says why once, and leaves no pixel to paint.
        let gone = LockKey::new("atlas", SIZE, &piece, &[9999]);
        let error = lock.refresh(gone.clone(), || face_mask(&mesh, &[9999], SIZE));
        assert!(error.unwrap().contains("não existe mais"));
        assert!(lock.mask().is_none());
        assert_eq!(lock.refresh(gone, || panic!("asked already")), None);
        assert_eq!(lock.builds, 3);
        lock.clear();
        lock.refresh(changed, || face_mask(&mesh, &ids[..3], SIZE));
        assert_eq!(lock.builds, 4);
    }
}
