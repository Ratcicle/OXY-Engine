//! The commands of the Estúdio: what the person does there with the mouse, an agent does with
//! these, through [`crate::studio`] under the same rules. They are planned with the project's
//! images as well as the project (see `plan`): a copy of each, so a batch that fails leaves the
//! pixels as they were too.
use super::{
    Applied, Check, Command, LeftSelection, box_fit, entity_mut, scene_id, scene_mut,
    stale_geometry,
};
use crate::{
    document::{Id, Project},
    geometry::selection::{Mode, Selection},
    studio::{select::Earlier, shape},
    texture_cache::TextureCache,
};
use std::path::Path;

mod curve;
mod keys;
mod mesh;
mod paint;
mod uv;

/// Where the commands of the Estúdio run.
#[derive(Clone, Debug, Default)]
pub struct StudioCtx<'a> {
    /// The project's folder, where a new image gets a free file name; None for a project never
    /// saved.
    pub root: Option<&'a Path>,
    /// In the editor, where a command runs where the editor draws: what may take seconds on a
    /// large texture is refused there (see [`crate::studio::uv::LIVE_MAX_SIDE`]), and so are
    /// paints that walk too many pixels (see [`crate::studio::paint::LIVE_MAX_WORK`]).
    pub live: bool,
    /// How many pixels the batch's paints walked so far, against
    /// [`crate::studio::paint::LIVE_MAX_WORK`] in the editor; each batch starts at zero.
    pub(crate) painted: std::cell::Cell<u64>,
}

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

/// How messages name a texture the project no longer has: never by its internal ID.
const UNNAMED: &str = "sem nome";

/// The size of the texture `id`, its pixels read into `images`.
fn texture_size(
    project: &Project,
    images: &mut TextureCache,
    id: &str,
) -> Result<[u32; 2], String> {
    let image = crate::studio::texture::read(images, id, &texture_name(project, id))?;
    Ok([image.width, image.height])
}

/// The name of the texture `id`, as messages give it.
fn texture_name(project: &Project, id: &str) -> String {
    project
        .asset(id)
        .map_or_else(|| UNNAMED.to_owned(), |asset| asset.name.clone())
}

/// What a command that changes the pixels of the texture `id` tells when other pieces show
/// them too: the Estúdio asks first, an agent is told.
fn shared_note(project: &Project, id: &str) -> Option<String> {
    let uses = crate::studio::texture::texture_uses(project, id);
    (uses > 1).then(|| {
        format!(
            "A textura {} é usada por {uses} peças ou imagens: todas mostram a mudança (texture \
             com edit copy dá a uma peça uma cópia só dela)",
            texture_name(project, id)
        )
    })
}

/// What a command of the Estúdio did.
#[derive(Debug, Default)]
pub(super) struct Done {
    /// The IDs it created, in order, as `created` answers them.
    pub(super) created: Vec<Id>,
    /// What it left selected, for `{"from": N}` of a later command.
    pub(super) selection: Option<LeftSelection>,
    /// What it tells as it is.
    pub(super) notes: Vec<String>,
}

/// Whether `command` is one of the Estúdio's.
pub(super) fn handles(command: &Command) -> bool {
    matches!(
        command,
        Command::ConvertToMesh { .. }
            | Command::SetShape { .. }
            | Command::MeshEdit { .. }
            | Command::SeparatePiece { .. }
            | Command::JoinPieces { .. }
            | Command::CreateCurve { .. }
            | Command::UvEdit { .. }
            | Command::Texture { .. }
            | Command::Paint { .. }
            | Command::EditKeys { .. }
    )
}

/// Whether `command` reads or changes pixels. Converting a shape, changing one and drawing a
/// curve touch meshes alone; a mesh edit reads the size of the texture its new faces get room
/// on (and may grow it), separating and joining pieces copy their paintings, a UV edit measures
/// in pixels (and moves them with the faces), and the texture and paint commands change them.
/// Keys are time and transforms alone.
pub(super) fn needs_images(command: &Command) -> bool {
    handles(command)
        && !matches!(
            command,
            Command::ConvertToMesh { .. }
                | Command::SetShape { .. }
                | Command::CreateCurve { .. }
                | Command::EditKeys { .. }
        )
}

/// Applies `command`, one of the Estúdio's ([`handles`]), to `project` and its `images`, after
/// the commands of the batch that left `applied` (whose selections `{"from": N}` reads); what
/// the batch checks once it ends goes to `checks`.
pub(super) fn apply(
    project: &mut Project,
    images: &mut TextureCache,
    ctx: &StudioCtx,
    default: &str,
    command: &Command,
    applied: &[Applied],
    checks: &mut Vec<Check>,
) -> Result<Done, String> {
    match command {
        Command::MeshEdit {
            scene,
            entity,
            select,
            edit,
            grow_texture,
        } => mesh::mesh_edit(
            project,
            images,
            ctx,
            default,
            scene,
            entity,
            select.as_ref(),
            edit,
            *grow_texture,
            applied,
            checks,
        ),
        Command::SeparatePiece {
            scene,
            entity,
            select,
            place,
        } => mesh::separate_piece(
            project, images, ctx, default, scene, entity, select, *place, applied, checks,
        ),
        Command::JoinPieces { scene, ids } => {
            mesh::join_pieces(project, images, ctx, default, scene, ids, checks)
        }
        Command::CreateCurve {
            scene,
            parent,
            loose,
            name,
            plane,
            points,
            closed,
            segments,
            mirror,
            shape,
        } => curve::create_curve(
            project,
            default,
            scene,
            parent.as_ref(),
            *loose,
            name.as_deref(),
            crate::studio::curve::Request {
                plane,
                points,
                closed: *closed,
                segments: *segments,
                mirror: *mirror,
                shape,
            },
        ),
        Command::UvEdit {
            scene,
            entity,
            select,
            islands,
            edit,
            carry_paint,
        } => uv::uv_edit(
            project,
            images,
            ctx,
            default,
            scene,
            entity,
            select.as_ref(),
            *islands,
            edit,
            *carry_paint,
            applied,
        ),
        Command::Texture {
            scene,
            entity,
            edit,
        } => paint::texture(project, images, ctx, default, scene, entity, edit),
        Command::Paint {
            scene,
            entity,
            texture,
            only_faces,
            within,
            steps,
        } => paint::paint(
            project,
            images,
            ctx,
            default,
            scene,
            paint::Target {
                entity: entity.as_ref(),
                texture: texture.as_deref(),
                only_faces: only_faces.as_ref(),
                within: within.as_ref(),
            },
            steps,
            applied,
        ),
        Command::EditKeys {
            scene,
            entity,
            clip,
            keys,
            edit,
            snap,
        } => keys::edit_keys(
            project,
            default,
            scene,
            entity,
            clip,
            keys.as_ref(),
            edit,
            *snap,
        ),
        Command::ConvertToMesh { scene, entity } => {
            let id = scene_id(project, scene, default)?;
            let e = entity_mut(scene_mut(project, &id), entity)?;
            let matched = stale_geometry(e) == Some(false);
            let notes = if shape::convert(e)? {
                Vec::new()
            } else {
                vec![format!("{} já era uma malha editável; nada mudou", e.name)]
            };
            if matched && stale_geometry(e) == Some(true) {
                checks.push(Check::StaleGeneratedCollider {
                    scene: id,
                    entity: entity.clone(),
                });
            }
            Ok(Done {
                notes,
                ..Done::default()
            })
        }
        Command::SetShape {
            scene,
            entity,
            shape: kind,
            segments,
            parameters,
        } => {
            let id = scene_id(project, scene, default)?;
            let level = scene_mut(project, &id);
            let scene_kind = level.kind;
            // A box collider that wrapped the shape, or a collider made from it, may be left
            // behind by the new one, as update_entity tells.
            let fitted = box_fit(level, entity);
            let e = entity_mut(level, entity)?;
            let matched = stale_geometry(e) == Some(false);
            let notes = shape::set_shape(e, scene_kind, *kind, *segments, parameters.as_ref())?;
            if matched && stale_geometry(e) == Some(true) {
                checks.push(Check::StaleGeneratedCollider {
                    scene: id.clone(),
                    entity: entity.clone(),
                });
            }
            if let Some((size, true)) = fitted
                && box_fit(level, entity) == Some((size, false))
            {
                checks.push(Check::StaleCollider {
                    scene: id,
                    entity: entity.clone(),
                    size,
                });
            }
            Ok(Done {
                notes,
                ..Done::default()
            })
        }
        _ => Err(format!("{} não é um comando do Estúdio", command.op())),
    }
}
