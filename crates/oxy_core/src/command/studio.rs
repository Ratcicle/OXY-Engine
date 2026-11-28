//! The commands of the Estúdio: what the person does there with the mouse, an agent does with
//! these, through [`crate::studio`] under the same rules. They are planned with the project's
//! images as well as the project (see `plan`): a copy of each, so a batch that fails leaves the
//! pixels as they were too.
use super::{
    Check, Command, LeftSelection, box_fit, entity_mut, scene_id, scene_mut, stale_geometry,
};
use crate::{
    document::{Id, Project},
    studio::shape,
    texture_cache::TextureCache,
};
use std::path::Path;

/// Where the commands of the Estúdio run.
#[derive(Clone, Copy, Debug, Default)]
pub struct StudioCtx<'a> {
    /// The project's folder, where a new image gets a free file name; None for a project never
    /// saved.
    pub root: Option<&'a Path>,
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
        Command::ConvertToMesh { .. } | Command::SetShape { .. }
    )
}

/// Whether `command` reads or changes pixels. Converting a shape and changing one touch the
/// mesh alone; the commands that paint, carry paint with the UVs or grow a texture will.
pub(super) fn needs_images(command: &Command) -> bool {
    handles(command)
        && !matches!(
            command,
            Command::ConvertToMesh { .. } | Command::SetShape { .. }
        )
}

/// Applies `command`, one of the Estúdio's ([`handles`]), to `project` and its `images`; what
/// the batch checks once it ends goes to `checks`.
pub(super) fn apply(
    project: &mut Project,
    _images: &mut TextureCache,
    _ctx: &StudioCtx,
    default: &str,
    command: &Command,
    checks: &mut Vec<Check>,
) -> Result<Done, String> {
    match command {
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
