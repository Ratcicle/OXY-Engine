//! edit_keys: the Estúdio's timeline on the animations of a batch. The edits themselves are
//! [`crate::studio::keys::edit`]; here they find their object and its animation.
use super::Done;
use crate::{
    command::{entity_mut, find_clip, scene_id, scene_mut},
    document::{Id, Project},
    studio::keys::{self as studio_keys, KeyEdit, Keys},
};

/// edit_keys: see [`crate::command::Command::EditKeys`].
#[allow(clippy::too_many_arguments)]
pub(super) fn edit_keys(
    project: &mut Project,
    default: &str,
    scene: &Option<Id>,
    entity: &Id,
    clip: &str,
    keys: Option<&Keys>,
    edit: &KeyEdit,
    snap: bool,
) -> Result<Done, String> {
    let id = scene_id(project, scene, default)?;
    let level = scene_mut(project, &id);
    let owner = entity_mut(level, entity)?;
    let index = find_clip(owner, clip)?;
    let mut next = owner.clips[index].clone();
    let notes = studio_keys::edit(&mut next, level, entity, keys, edit, snap)?;
    entity_mut(level, entity)?.clips[index] = next;
    Ok(Done {
        notes,
        ..Done::default()
    })
}
