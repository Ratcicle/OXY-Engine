//! uv_edit: the Estúdio's UV tab on the objects of a batch. The edits themselves are
//! [`crate::studio::uv::edit`]; here they find their object, its faces (`{"from": N}`
//! included), the size of its texture and, when the paint goes along, its pixels.
use super::{Done, earlier, left, shared_note, texture_size};
use crate::{
    command::{Applied, StudioCtx, entity_mut, scene_id, scene_mut},
    document::{Id, Project, SceneKind},
    geometry::selection::{Mode, Selection},
    studio::{
        mesh::{self as studio_mesh, PLAIN_ATLAS},
        select::{Context, Spec},
        shape,
        uv::{self as studio_uv, LIVE_MAX_SIDE, UvEdit},
    },
    texture_cache::TextureCache,
};

/// uv_edit: see [`crate::command::Command::UvEdit`].
#[allow(clippy::too_many_arguments)]
pub(super) fn uv_edit(
    project: &mut Project,
    images: &mut TextureCache,
    ctx: &StudioCtx,
    default: &str,
    scene: &Option<Id>,
    entity: &Id,
    select: Option<&Spec>,
    islands: bool,
    edit: &UvEdit,
    carry: bool,
    applied: &[Applied],
) -> Result<Done, String> {
    let id = scene_id(project, scene, default)?;
    let level = scene_mut(project, &id);
    if level.kind == SceneKind::TwoD {
        return Err(
            "As UVs são do Estúdio, só nas cenas 3D: uma forma 2D mostra a imagem inteira".into(),
        );
    }
    entity_mut(level, entity)?;
    let world = level.world_matrix(entity)?;
    let e = entity_mut(level, entity)?;
    let owner = e.name.clone();
    if !e.has_geometry() {
        return Err(format!("{owner} é um grupo, sem malha própria para mapear"));
    }
    shape::refuse_flat(e)?;
    let mesh = studio_mesh::source(e).map_err(|error| format!("{owner}: {error}"))?;
    let texture = e.material.texture.clone();
    if select.is_some() && matches!(edit, UvEdit::SeparateOverlaps) {
        return Err("uv_edit separate_overlaps vale para a peça inteira: tire o select".into());
    }
    let earlier = earlier(applied);
    let selection = match select {
        Some(spec) => {
            let selection =
                spec.resolve(&mesh, &Context::in_batch(&owner, entity, world, &earlier))?;
            if selection.mode != Mode::Face {
                return Err("uv_edit muda as UVs de faces: use select com mode \"face\"".into());
            }
            if selection.ids.is_empty() {
                return Err(format!(
                    "O select de uv_edit não escolheu nenhuma face de {owner}"
                ));
            }
            Some(selection)
        }
        None => None,
    };
    // The seams of an unwrap: an edge select on the same piece, `{"from": N}` included.
    let seams = match edit {
        UvEdit::Unwrap {
            seams: Some(spec), ..
        } => {
            let chosen = spec
                .resolve(&mesh, &Context::in_batch(&owner, entity, world, &earlier))
                .map_err(|error| format!("uv_edit unwrap: seams: {error}"))?;
            if chosen.mode != Mode::Edge {
                return Err(format!(
                    "uv_edit unwrap: seams são arestas, e esta seleção é de {}: use mode \
                     \"edge\" (ou loop, ring, vertex_pairs, ou from de um comando que deixou \
                     arestas)",
                    match chosen.mode {
                        Mode::Face => "faces",
                        _ => "vértices",
                    }
                ));
            }
            chosen.ids
        }
        _ => Vec::new(),
    };
    let faces: Vec<_> = match &selection {
        Some(selection) => selection.ids.clone(),
        None => mesh.data().faces.iter().map(|face| face.id).collect(),
    };
    let size = match &texture {
        Some(texture) => texture_size(project, images, texture)?,
        None => PLAIN_ATLAS,
    };
    if ctx.live && edit.lays_out() && size.iter().any(|side| *side > LIVE_MAX_SIDE) {
        return Err(format!(
            "No editor aberto, uv_edit {} refaz as ilhas só em texturas de até {LIVE_MAX_SIDE} \
             pixels de lado, porque roda onde o editor desenha: a de {owner} tem {}×{}. Feche o \
             projeto no editor para fazer pelos arquivos, ou diminua a textura",
            edit.name(),
            size[0],
            size[1]
        ));
    }
    let edited = studio_uv::edit(&mesh, &faces, islands, edit, size, world, &seams)?;
    let mut notes = edited.notes;
    let moved = !crate::geometry::uv::changed_faces(&mesh, &edited.mesh).is_empty();
    // An edit that moved no UV leaves the piece as it was, as the editor does: applying it
    // would still turn a ready-made shape into a mesh, for nothing.
    if moved {
        let carried = texture.filter(|_| carry);
        if let Some(texture) = &carried
            && let Some(note) = shared_note(project, texture)
        {
            notes.push(note);
        }
        let level = scene_mut(project, &id);
        studio_uv::apply(
            level,
            images,
            entity,
            &mesh,
            edited.mesh,
            carried.as_deref(),
        )?;
    }
    // What the edit took, for `{"from": N}` of a later command: every face without a select.
    let faces = match &selection {
        Some(_) if islands => {
            crate::geometry::uv::UvSelection::from_islands(&mesh, &faces).faces(&mesh)
        }
        _ => faces,
    };
    Ok(Done {
        created: Vec::new(),
        selection: left(
            entity,
            &owner,
            Selection {
                mode: Mode::Face,
                ids: faces,
                through: selection.is_some_and(|selection| selection.through),
            },
        ),
        notes,
    })
}
