//! texture and paint: the Estúdio's Textura menu and Pintura tab on the objects of a batch. The
//! changes themselves are [`crate::studio::texture`] and [`crate::studio::paint::paint`]; here
//! they find their object, its texture and its faces (`{"from": N}` included).
use super::{Done, earlier, shared_note, texture_name};
use crate::{
    command::{Applied, StudioCtx, entity_mut, find_asset, scene_id, scene_mut, tree},
    document::{AssetKind, Id, Layout, Project},
    geometry::{ComponentId, EditableMesh, selection::Mode},
    painting::palette,
    studio::{
        mesh as studio_mesh,
        paint::{self as studio_paint, LIVE_MAX_WORK, MAX_STEPS, PaintStep, Surface, faces_mask},
        select::{Context, Spec},
        shape,
        texture::{self as studio_texture, BLANK, NewTexture, TextureEdit, texture_of},
    },
    texture_cache::TextureCache,
};

/// What tells an agent how to give a piece a texture.
const CREATE_ONE: &str = "crie uma com {\"op\": \"texture\", \"edit\": {\"type\": \"create\", \
    \"size\": [256, 256]}}";

/// texture: see [`crate::command::Command::Texture`].
pub(super) fn texture(
    project: &mut Project,
    images: &mut TextureCache,
    ctx: &StudioCtx,
    default: &str,
    scene: &Option<Id>,
    entity: &Id,
    edit: &TextureEdit,
) -> Result<Done, String> {
    let id = scene_id(project, scene, default)?;
    let e = entity_mut(scene_mut(project, &id), entity)?;
    let owner = e.name.clone();
    if !e.has_geometry() && e.ui.is_none() {
        return Err(format!("{owner} é um grupo, que não mostra textura"));
    }
    let current = texture_of(e).cloned();
    let mut notes = Vec::new();
    let mut created = Vec::new();
    match edit {
        TextureEdit::Create {
            size,
            color,
            name,
            folder,
        } => {
            let color = color
                .as_deref()
                .map(palette::from_hex)
                .transpose()?
                .unwrap_or(BLANK);
            // A folder is found (or made) on the project's tree before; without the tree, the
            // old layout has none.
            if folder.is_some() && project.layout == Layout::Legacy {
                return Err(tree::LEGACY.into());
            }
            let made = studio_texture::create_texture_as(
                project,
                images,
                ctx.root,
                &id,
                entity,
                &NewTexture {
                    size: *size,
                    color,
                    name: name.as_deref(),
                    folder: folder.as_deref().unwrap_or_default(),
                },
            )?;
            let file = match project.asset(&made) {
                Some(asset) if project.layout == Layout::Tree => {
                    format!(", no arquivo {}", asset.path)
                }
                _ => String::new(),
            };
            notes.push(format!(
                "{owner} passou a mostrar a textura nova {} ({}×{}{file}), sob o material branco",
                texture_name(project, &made),
                size[0],
                size[1]
            ));
            if let Some(old) = current {
                notes.push(format!(
                    "A textura {} que {owner} mostrava continua no projeto",
                    texture_name(project, &old)
                ));
            }
            created.push(made);
        }
        TextureEdit::Copy => {
            let current = current
                .ok_or_else(|| format!("{owner} não tem textura para copiar; {CREATE_ONE}"))?;
            let copy =
                studio_texture::copy_texture(project, images, ctx.root, &id, entity, &current)?;
            notes.push(format!(
                "{owner} passou a mostrar {}, uma cópia só dela de {}",
                texture_name(project, &copy),
                texture_name(project, &current)
            ));
            created.push(copy);
        }
        TextureEdit::Resize {
            size,
            mode,
            anchor,
            allow_loss,
        } => {
            let current =
                current.ok_or_else(|| format!("{owner} não tem textura; {CREATE_ONE}"))?;
            let name = texture_name(project, &current);
            let image = studio_texture::read(images, &current, &name)?.clone();
            if [image.width, image.height] == *size {
                notes.push(format!(
                    "A textura {name} já tem {}×{}; nada mudou",
                    size[0], size[1]
                ));
            } else {
                let resized = studio_texture::resized(
                    project,
                    &current,
                    &image,
                    *size,
                    *mode,
                    anchor.anchor(),
                    *allow_loss,
                )?;
                *images.get_mut(&current).ok_or_else(|| {
                    format!("Os pixels da textura {name} não estão disponíveis")
                })? = resized.image;
                notes.push(format!(
                    "A textura {name} passou de {}×{} para {}×{}",
                    image.width, image.height, size[0], size[1]
                ));
                notes.extend(studio_texture::converted_note(&resized.converted));
            }
        }
    }
    Ok(Done {
        created,
        selection: None,
        notes,
    })
}

/// The faces `spec` names on `mesh`, which must be faces.
fn faces_of(
    mesh: &EditableMesh,
    spec: &Spec,
    context: &Context,
    field: &str,
) -> Result<Vec<ComponentId>, String> {
    let selection = spec.resolve(mesh, context)?;
    if selection.mode != Mode::Face {
        return Err(format!(
            "{field} escolhe as faces a pintar: use mode \"face\""
        ));
    }
    Ok(selection.ids)
}

/// paint: see [`crate::command::Command::Paint`].
#[allow(clippy::too_many_arguments)]
pub(super) fn paint(
    project: &mut Project,
    images: &mut TextureCache,
    ctx: &StudioCtx,
    default: &str,
    scene: &Option<Id>,
    entity: Option<&Id>,
    texture: Option<&str>,
    only_faces: Option<&Spec>,
    steps: &[PaintStep],
    applied: &[Applied],
) -> Result<Done, String> {
    if steps.len() > MAX_STEPS {
        return Err(format!(
            "paint pinta até {MAX_STEPS} passos de uma vez; recebeu {}. Divida em mais comandos",
            steps.len()
        ));
    }
    let id = scene_id(project, scene, default)?;
    // The piece painted through, when the paint names one: its name, mesh, filter and world
    // matrix.
    let (texture, piece) = match (entity, texture) {
        (Some(_), Some(_)) => {
            return Err(
                "paint pinta a textura de entity ou a textura texture: dê só um dos dois".into(),
            );
        }
        (None, None) => {
            return Err("paint precisa de entity (a peça) ou de texture (a textura)".into());
        }
        (None, Some(texture)) => {
            if only_faces.is_some() {
                return Err("only_faces escolhe faces de uma peça: use entity".into());
            }
            (
                find_asset(project, texture, Some(AssetKind::Texture))?,
                None,
            )
        }
        (Some(entity), None) => {
            let level = scene_mut(project, &id);
            entity_mut(level, entity)?;
            let world = level.world_matrix(entity)?;
            let e = entity_mut(level, entity)?;
            let owner = e.name.clone();
            let texture = texture_of(e)
                .cloned()
                .ok_or_else(|| format!("{owner} não tem textura para pintar; {CREATE_ONE}"))?;
            let needs_mesh = only_faces.is_some() || steps.iter().any(PaintStep::needs_mesh);
            let mesh = if needs_mesh {
                if !e.has_geometry() {
                    return Err(format!(
                        "{owner} não tem faces: pinte pelos pixels ou pela UV da imagem"
                    ));
                }
                shape::refuse_flat(e)?;
                Some(studio_mesh::source(e).map_err(|error| format!("{owner}: {error}"))?)
            } else {
                None
            };
            let nearest = e.material.nearest;
            (texture, Some((owner, mesh, nearest, world)))
        }
    };
    let name = texture_name(project, &texture);
    let mut image = studio_texture::read(images, &texture, &name)?.clone();
    let size = [image.width, image.height];
    let earlier = earlier(applied);
    let surface = match &piece {
        Some((owner, Some(mesh), nearest, _)) => Some(Surface {
            owner,
            mesh,
            nearest: *nearest,
        }),
        _ => None,
    };
    if ctx.live {
        let work = studio_paint::work(steps, size, surface.as_ref());
        let total = ctx.painted.get().saturating_add(work);
        if total > LIVE_MAX_WORK {
            return Err(format!(
                "No editor aberto, os comandos paint de um lote passam o pincel por até {} \
                 milhões de pixels, porque rodam onde o editor desenha: com este, seriam uns {} \
                 milhões. Use menos pontos ou um pincel menor, ou feche o projeto no editor para \
                 pintar pelos arquivos",
                LIVE_MAX_WORK / 1_000_000,
                total.div_ceil(1_000_000)
            ));
        }
        ctx.painted.set(total);
    }
    let painted = match (&piece, &surface) {
        (Some((owner, Some(mesh), nearest, world)), Some(surface)) => {
            let entity = entity.expect("a piece is named by entity");
            let context = Context::in_batch(owner, entity, *world, &earlier);
            let clip = only_faces
                .map(|spec| {
                    faces_of(mesh, spec, &context, "only_faces")
                        .and_then(|faces| faces_mask(mesh, &faces, size, *nearest))
                })
                .transpose()?;
            studio_paint::paint(&mut image, steps, Some(surface), clip.as_ref(), &|spec| {
                faces_of(mesh, spec, &context, "select")
            })?
        }
        _ => studio_paint::paint(&mut image, steps, None, None, &|_| {
            Err("select escolhe faces de uma peça: use entity".into())
        })?,
    };
    let mut notes = Vec::new();
    if painted {
        *images
            .get_mut(&texture)
            .ok_or_else(|| format!("Os pixels da textura {name} não estão disponíveis"))? = image;
        notes.extend(shared_note(project, &texture));
    } else {
        notes.push(format!("Nenhum pixel da textura {name} mudou"));
    }
    Ok(Done {
        created: Vec::new(),
        selection: None,
        notes,
    })
}
