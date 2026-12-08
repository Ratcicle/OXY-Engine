//! The lock to the selected faces: the pixels painting may change, kept from frame to frame.
//! Preencher and the mask of the faces are the core's ([`oxy_core::studio::paint`]).
pub(crate) use oxy_core::studio::paint::{Fill, faces_mask, spare_other_pieces};
use oxy_core::{
    document::{Entity, Id, Primitive},
    geometry::{ComponentId, EditableMesh, primitives::Parameters},
    painting::PixelMask,
};
use std::sync::Arc;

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
    use oxy_core::{geometry::primitives, painting::mask::face_mask};

    const SIZE: [u32; 2] = [64, 64];

    fn faces(mesh: &EditableMesh) -> Vec<ComponentId> {
        mesh.data().faces.iter().map(|face| face.id).collect()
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
