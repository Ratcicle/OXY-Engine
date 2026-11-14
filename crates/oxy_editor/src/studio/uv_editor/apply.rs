//! An edit of the UVs put into the document: the piece takes its new UVs and, when the paint
//! goes along, the pixels of its texture move with the faces, in the same step of the undo.
use oxy_core::{
    document::Scene,
    geometry::{EditableMesh, primitives, uv},
    painting::uv_move::move_pixels,
    texture_cache::TextureCache,
};

const NO_PIXELS: &str = "Não foi possível ler os pixels desta textura.";

/// Gives the piece `piece` of `scene` the mesh `mesh`. A ready-made shape becomes an editable
/// mesh first, as with the first geometry operation in Modelagem.
pub(crate) fn set_mesh(scene: &mut Scene, piece: &str, mesh: EditableMesh) -> Result<(), String> {
    let entity = scene.entity_mut(piece).ok_or("Peça não encontrada.")?;
    primitives::convert(entity)?;
    entity.mesh = Some(mesh);
    Ok(())
}

/// Gives the piece `piece` of `scene` the UVs of `after`, an edit of `before`. With a texture
/// to `carry`, the painting of the faces that moved goes with them on its image, in `images`
/// ([`move_pixels`]); when that is refused nothing changes, neither pixels nor UVs.
pub(crate) fn apply(
    scene: &mut Scene,
    images: &mut TextureCache,
    piece: &str,
    before: &EditableMesh,
    after: EditableMesh,
    carry: Option<&str>,
) -> Result<(), String> {
    let moved = match carry {
        Some(texture) => {
            let faces = uv::changed_faces(before, &after);
            let image = images.get(texture).ok_or(NO_PIXELS)?;
            (!faces.is_empty())
                .then(|| move_pixels(image, before, &after, &faces))
                .transpose()?
                .map(|image| (texture, image))
        }
        None => None,
    };
    set_mesh(scene, piece, after)?;
    if let Some((texture, image)) = moved {
        *images.get_mut(texture).ok_or(NO_PIXELS)? = image;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::{
        document::{Asset, AssetKind, Entity, Primitive, Project, SceneKind},
        edit_history::CommandHistory,
        geometry::uv::UvSelection,
        painting::PaintImage,
    };

    const SIZE: [u32; 2] = [96, 64];
    const BASE: [u8; 4] = [235, 231, 218, 255];
    const RED: [u8; 4] = [198, 82, 63, 255];

    /// A project with a cube that shows the texture "atlas", and the pixels of that texture:
    /// plain, with the face the tests move painted red.
    fn painted() -> (Project, TextureCache, EditableMesh, UvSelection) {
        let mut project = oxy_core::editing::blank_project("UV", SceneKind::ThreeD).unwrap();
        project.assets.push(Asset {
            id: "atlas".into(),
            name: "Atlas".into(),
            path: "Atlas.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        let mut piece = Entity::new("Caixa", Some(Primitive::Cube));
        piece.id = "caixa".into();
        piece.material.texture = Some("atlas".into());
        let mut converted = piece.clone();
        primitives::convert(&mut converted).unwrap();
        let mesh = converted.mesh.unwrap();
        project.scenes[0].entities.push(piece);
        // A face alone on the image, with room beside it once it moves up half a cell.
        let island = uv::islands(&mesh)
            .into_iter()
            .find(|island| island.faces.len() == 1)
            .unwrap();
        let selection = UvSelection::from_faces(&mesh, &island.faces);
        let mut image = PaintImage::new(SIZE[0], SIZE[1], BASE).unwrap();
        image.fill_faces(&mesh, &island.faces, RED).unwrap();
        let mut images = TextureCache::default();
        images.insert("atlas".into(), image);
        (project, images, mesh, selection)
    }
    fn reds(image: &PaintImage) -> Vec<[u32; 2]> {
        (0..image.height)
            .flat_map(|y| (0..image.width).map(move |x| [x, y]))
            .filter(|[x, y]| image.pixel(*x, *y) == RED)
            .collect()
    }

    #[test]
    fn the_uvs_and_the_pixels_change_together_and_undo_together() {
        let (mut project, mut images, before, selection) = painted();
        let start = (project.clone(), images.get("atlas").unwrap().clone());
        let was = uv::bounds(&before, &selection).unwrap();
        let red_before = reds(&start.1);
        assert_eq!(red_before.len(), 32 * 32);
        // The face turns a quarter where it is: every pixel of it moves, none leaves its cell.
        let after = uv::rotate_quarter(&before, &selection, 1, SIZE).unwrap();
        // A corner of the face painted another colour tells where the painting went.
        let corner = red_before[0];
        images
            .get_mut("atlas")
            .unwrap()
            .set_pixel(corner[0], corner[1], [0, 0, 255, 255]);
        let marked = images.get("atlas").unwrap().clone();

        let mut history = CommandHistory::new();
        history.begin("Girar UV 90°", &project, &images);
        apply(
            &mut project.scenes[0],
            &mut images,
            "caixa",
            &before,
            after.clone(),
            Some("atlas"),
        )
        .unwrap();
        assert_eq!(history.commit(&project, &mut images), Ok(true));
        assert_eq!(history.undo_len(), 1, "one step for the UVs and the pixels");

        // The shape became a mesh with the new UVs, and the painting turned with the face.
        let piece = &project.scenes[0].entities[0];
        assert!(piece.primitive.is_none());
        assert_eq!(piece.mesh.as_ref(), Some(&after));
        let is = uv::bounds(&after, &selection).unwrap();
        assert!(is.min.abs_diff_eq(was.min, 1e-6) && is.max.abs_diff_eq(was.max, 1e-6));
        let now = images.get("atlas").unwrap();
        assert_eq!(
            now,
            &move_pixels(&marked, &before, &after, &selection.faces(&before)).unwrap()
        );
        let blue = |image: &PaintImage| {
            (0..image.height)
                .flat_map(|y| (0..image.width).map(move |x| [x, y]))
                .find(|[x, y]| image.pixel(*x, *y) == [0, 0, 255, 255])
                .unwrap()
        };
        assert_ne!(
            blue(now),
            blue(&marked),
            "the marked pixel moved with the face"
        );
        // The top-left pixel of the cell goes to its top-right one in a quarter turn.
        assert_eq!(blue(now), [corner[0] + 31, corner[1]]);

        // Ctrl+Z brings the two back in one step, and Ctrl+Y redoes the two.
        history.undo(&mut project, &mut images).unwrap();
        assert_eq!(project.scenes[0].entities[0], start.0.scenes[0].entities[0]);
        assert_eq!(images.get("atlas").unwrap(), &marked);
        history.redo(&mut project, &mut images).unwrap();
        assert_eq!(project.scenes[0].entities[0].mesh.as_ref(), Some(&after));
        assert_eq!(
            blue(images.get("atlas").unwrap()),
            [corner[0] + 31, corner[1]]
        );
    }

    #[test]
    fn without_the_paint_only_the_uvs_change() {
        let (mut project, mut images, before, selection) = painted();
        let pixels = images.get("atlas").unwrap().clone();
        let after = uv::rotate_quarter(&before, &selection, 1, SIZE).unwrap();
        apply(
            &mut project.scenes[0],
            &mut images,
            "caixa",
            &before,
            after.clone(),
            None,
        )
        .unwrap();
        assert_eq!(project.scenes[0].entities[0].mesh.as_ref(), Some(&after));
        assert_eq!(images.get("atlas").unwrap(), &pixels);
        // An edit that moved no face leaves the pixels alone too, with the paint going along.
        apply(
            &mut project.scenes[0],
            &mut images,
            "caixa",
            &after,
            after.clone(),
            Some("atlas"),
        )
        .unwrap();
        assert_eq!(images.get("atlas").unwrap(), &pixels);
    }

    #[test]
    fn a_refused_carry_changes_neither_the_pixels_nor_the_uvs() {
        let (mut project, mut images, before, selection) = painted();
        let start = project.clone();
        let pixels = images.get("atlas").unwrap().clone();
        let after = uv::rotate_quarter(&before, &selection, 1, SIZE).unwrap();
        // The texture is not there to be read.
        let refused = apply(
            &mut project.scenes[0],
            &mut images,
            "caixa",
            &before,
            after.clone(),
            Some("outra"),
        )
        .unwrap_err();
        assert_eq!(refused, NO_PIXELS);
        assert_eq!(project, start);
        // The piece is not in the scene.
        let refused = apply(
            &mut project.scenes[0],
            &mut images,
            "ausente",
            &before,
            after,
            Some("atlas"),
        )
        .unwrap_err();
        assert_eq!(refused, "Peça não encontrada.");
        assert_eq!(project, start);
        assert_eq!(images.get("atlas").unwrap(), &pixels);
    }
}
