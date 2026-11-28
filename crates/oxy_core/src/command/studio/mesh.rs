//! mesh_edit, separate_piece and join_pieces: the Estúdio's mesh tools on the objects of a
//! batch. The edits themselves are [`crate::studio::mesh::edit`]; here they find their object,
//! its selection (`{"from": N}` included), the atlas room of their new faces and their texture.
use super::Done;
use crate::{
    command::{
        Applied, Check, LeftSelection, StudioCtx, absent, entity_mut, scene_id, scene_mut,
        stale_geometry,
    },
    document::{Id, Project},
    geometry::selection::{Mode, Selection},
    pieces,
    studio::{
        mesh::{self as studio_mesh, FitError, MeshEdit, Piece, PiecePlace},
        select::{Context, Earlier, Spec},
        shape,
    },
    texture_cache::TextureCache,
};
use glam::Vec3;

/// What each earlier command of the batch left selected, as `{"from": N}` reads it.
fn earlier(applied: &[Applied]) -> Vec<Option<Earlier<'_>>> {
    applied
        .iter()
        .map(|done| {
            done.selection.as_ref().map(|left| Earlier {
                piece: &left.piece,
                owner: &left.owner,
                selection: &left.selection,
            })
        })
        .collect()
}

/// What a command leaves selected on `piece`: nothing for the whole mesh or no component.
fn left(piece: &str, owner: &str, selection: Selection) -> Option<LeftSelection> {
    (selection.mode != Mode::Object && !selection.ids.is_empty()).then(|| LeftSelection {
        piece: piece.to_owned(),
        owner: owner.to_owned(),
        selection,
    })
}

/// The size of the texture `id`, its pixels read into `images`.
fn texture_size(
    project: &Project,
    images: &mut TextureCache,
    id: &str,
) -> Result<[u32; 2], String> {
    let name = project.asset(id).map_or(id, |asset| asset.name.as_str());
    images
        .ensure(id)
        .map_err(|error| format!("Os pixels da textura {name} não estão disponíveis ({error})"))?;
    let image = images
        .get(id)
        .ok_or_else(|| format!("Os pixels da textura {name} não estão disponíveis"))?;
    Ok([image.width, image.height])
}

/// The name of the texture `id`, as messages give it.
fn texture_name(project: &Project, id: &str) -> String {
    project
        .asset(id)
        .map_or_else(|| id.to_owned(), |asset| asset.name.clone())
}

/// mesh_edit: see [`crate::command::Command::MeshEdit`].
#[allow(clippy::too_many_arguments)]
pub(super) fn mesh_edit(
    project: &mut Project,
    images: &mut TextureCache,
    ctx: &StudioCtx,
    default: &str,
    scene: &Option<Id>,
    entity: &Id,
    select: Option<&Spec>,
    edit: &MeshEdit,
    grow: bool,
    applied: &[Applied],
    checks: &mut Vec<Check>,
) -> Result<Done, String> {
    edit.check_select(select.is_some())?;
    let id = scene_id(project, scene, default)?;
    let level = scene_mut(project, &id);
    entity_mut(level, entity)?;
    let world = level.world_matrix(entity)?;
    let e = entity_mut(level, entity)?;
    let matched = stale_geometry(e) == Some(false);
    // A ready-made shape becomes an editable mesh first, as the Estúdio converts it.
    shape::convert(e)?;
    let mesh = e.mesh.clone().expect("converted above");
    let owner = e.name.clone();
    let pivot = Vec3::from(e.transform.pivot);
    let texture = e.material.texture.clone();
    let earlier = earlier(applied);
    let selection = select
        .map(|spec| spec.resolve(&mesh, &Context::in_batch(&owner, entity, world, &earlier)))
        .transpose()?;
    let piece = Piece {
        name: &owner,
        world,
        pivot,
    };
    let edited = studio_mesh::edit(&mesh, selection.as_ref(), edit, &piece)?;
    let mut notes = edited.notes;
    let mut created = Vec::new();
    let output = edited.output;
    let (fitted, linked) = if output.new_faces.is_empty() {
        (output.mesh.clone(), texture)
    } else {
        let size = match &texture {
            Some(texture) => Some(texture_size(project, images, texture)?),
            None => None,
        };
        match studio_mesh::fit_new_faces(&output, size, grow) {
            Ok(fitted) if fitted.grown => {
                let original = texture.expect("only a texture grows");
                let source = images
                    .get(&original)
                    .ok_or("Os pixels da textura não estão disponíveis")?;
                let image = studio_mesh::expand_image(source)?;
                let [width, height] = [image.width, image.height];
                let grown =
                    studio_mesh::adopt_texture(project, images, ctx.root, &original, image, None);
                notes.push(format!(
                    "{owner} passou a usar a textura {} ({width}×{height}), uma cópia de {} com o \
                     dobro do tamanho, para as faces novas terem espaço; a original ficou como \
                     estava",
                    texture_name(project, &grown),
                    texture_name(project, &original),
                ));
                created.push(grown.clone());
                (fitted.mesh, Some(grown))
            }
            Ok(fitted) => (fitted.mesh, texture),
            Err(FitError::NeedsGrowth(_)) => {
                let original = texture.as_deref().unwrap_or_default();
                let [width, height] = size.unwrap_or_default();
                return Err(format!(
                    "As faces novas de {owner} não cabem na textura {} ({width}×{height}): use \
                     grow_texture: true para a peça passar a uma cópia dela com o dobro do \
                     tamanho ({}×{}), \"{} {}\"",
                    texture_name(project, original),
                    width * 2,
                    height * 2,
                    texture_name(project, original),
                    studio_mesh::GROWN_SUFFIX,
                ));
            }
            Err(FitError::Refused(error)) => return Err(error),
        }
    };
    let e = entity_mut(scene_mut(project, &id), entity)?;
    studio_mesh::set_piece_mesh(e, fitted, linked);
    if matched && stale_geometry(e) == Some(true) {
        checks.push(Check::StaleGeneratedCollider {
            scene: id,
            entity: entity.clone(),
        });
    }
    Ok(Done {
        created,
        selection: left(entity, &owner, output.selection),
        notes,
    })
}

/// separate_piece: see [`crate::command::Command::SeparatePiece`].
#[allow(clippy::too_many_arguments)]
pub(super) fn separate_piece(
    project: &mut Project,
    images: &mut TextureCache,
    ctx: &StudioCtx,
    default: &str,
    scene: &Option<Id>,
    entity: &Id,
    select: &Spec,
    place: PiecePlace,
    applied: &[Applied],
    checks: &mut Vec<Check>,
) -> Result<Done, String> {
    let id = scene_id(project, scene, default)?;
    let level = scene_mut(project, &id);
    let e = entity_mut(level, entity)?;
    let owner = e.name.clone();
    if !e.has_geometry() {
        return Err(format!(
            "{owner} é um grupo, sem malha própria para separar"
        ));
    }
    let matched = stale_geometry(e) == Some(false);
    let mesh = studio_mesh::source(e).map_err(|error| format!("{owner}: {error}"))?;
    let world = level.world_matrix(entity)?;
    let earlier = earlier(applied);
    let selection = select.resolve(&mesh, &Context::in_batch(&owner, entity, world, &earlier))?;
    if selection.mode != Mode::Face {
        return Err("separate_piece separa faces: use select com mode \"face\"".into());
    }
    let made = pieces::separate(
        project,
        images,
        ctx.root,
        &id,
        entity,
        &selection.ids,
        place.place(),
    )?;
    let level = scene_mut(project, &id);
    let name = level
        .entity(&made.piece)
        .map(|piece| piece.name.clone())
        .unwrap_or_default();
    let faces = selection.ids.len();
    let mut notes = vec![if faces == 1 {
        format!("1 face de {owner} virou a peça {name}")
    } else {
        format!("{faces} faces de {owner} viraram a peça {name}")
    }];
    let mut created = vec![made.piece];
    if let Some(texture) = made.texture {
        notes.push(format!(
            "{name} pinta na textura {}, uma cópia da de {owner}, que só {owner} usava",
            texture_name(project, &texture)
        ));
        created.push(texture);
    }
    if matched
        && scene_mut(project, &id)
            .entity(entity)
            .and_then(stale_geometry)
            == Some(true)
    {
        checks.push(Check::StaleGeneratedCollider {
            scene: id,
            entity: entity.clone(),
        });
    }
    Ok(Done {
        created,
        selection: None,
        notes,
    })
}

/// join_pieces: see [`crate::command::Command::JoinPieces`].
pub(super) fn join_pieces(
    project: &mut Project,
    images: &mut TextureCache,
    ctx: &StudioCtx,
    default: &str,
    scene: &Option<Id>,
    ids: &[Id],
    checks: &mut Vec<Check>,
) -> Result<Done, String> {
    let id = scene_id(project, scene, default)?;
    let level = scene_mut(project, &id);
    for piece in ids {
        if level.entity(piece).is_none() {
            return Err(absent(piece));
        }
    }
    let matched = ids
        .first()
        .and_then(|first| level.entity(first))
        .and_then(stale_geometry)
        == Some(false);
    let joined = pieces::join(project, images, ctx.root, &id, ids)?;
    let level = scene_mut(project, &id);
    let target = level.entity(&joined.piece);
    let name = target.map(|e| e.name.clone()).unwrap_or_default();
    let count = ids.iter().collect::<std::collections::HashSet<_>>().len();
    let stale = target.and_then(stale_geometry) == Some(true);
    let mut notes = vec![format!("{count} peças unidas em {name}")];
    notes.extend(joined.notes);
    let mut created = Vec::new();
    if let Some(texture) = joined.texture {
        notes.push(format!(
            "As pinturas de {name} foram para a textura nova {}; as antigas continuam no projeto",
            texture_name(project, &texture)
        ));
        created.push(texture);
    }
    if matched && stale {
        checks.push(Check::StaleGeneratedCollider {
            scene: id,
            entity: joined.piece,
        });
    }
    Ok(Done {
        created,
        selection: None,
        notes,
    })
}
