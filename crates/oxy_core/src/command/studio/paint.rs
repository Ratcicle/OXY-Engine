//! texture and paint: the Estúdio's Textura menu and Pintura tab on the objects of a batch. The
//! changes themselves are [`crate::studio::texture`] and [`crate::studio::paint::paint`]; here
//! they find their object, its texture and its faces (`{"from": N}` included).
use super::{Done, earlier, shared_note, texture_name};
use crate::{
    command::{
        Applied, CREATE_ONE, StudioCtx, entity_mut, find_texture, scene_id, scene_mut, tree,
    },
    document::{Id, Layout, Project},
    geometry::{ComponentId, EditableMesh, selection::Mode},
    painting::{PaintImage, palette},
    studio::{
        mesh as studio_mesh,
        paint::{
            self as studio_paint, BoxSpec, LIVE_MAX_WORK, MAX_STEPS, PaintStep, Reach, Surface,
            faces_mask,
        },
        select::{Context, Spec},
        shape,
        texture::{self as studio_texture, BLANK, NewTexture, TextureEdit, texture_of},
    },
    texture_cache::TextureCache,
};
use std::sync::Arc;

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

/// What a paint paints: the texture of `entity` or the texture `texture`, only the pixels the
/// faces `only_faces` show and those of the box `within`, when they are given.
pub(super) struct Target<'a> {
    pub(super) entity: Option<&'a Id>,
    pub(super) texture: Option<&'a str>,
    pub(super) only_faces: Option<&'a Spec>,
    pub(super) within: Option<&'a BoxSpec>,
}

/// The image a texture named `name` in a `source` stands for: another texture read before the
/// paint, or none for the painted one.
fn source_image<'t>(
    sources: &'t [(String, Option<Arc<PaintImage>>)],
    name: &str,
) -> Result<Option<&'t PaintImage>, String> {
    match sources.iter().find(|(given, _)| given == name) {
        Some((_, image)) => Ok(image.as_deref()),
        None => Err(format!("A textura {name} não foi lida antes da pintura")),
    }
}

/// paint: see [`crate::command::Command::Paint`].
#[allow(clippy::too_many_arguments)]
pub(super) fn paint(
    project: &mut Project,
    images: &mut TextureCache,
    ctx: &StudioCtx,
    default: &str,
    scene: &Option<Id>,
    target: Target,
    steps: &[PaintStep],
    applied: &[Applied],
) -> Result<Done, String> {
    let Target {
        entity,
        texture,
        only_faces,
        within,
    } = target;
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
            (find_texture(project, texture, "texture")?, None)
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
            let needs_mesh = only_faces.is_some()
                || within.is_some_and(BoxSpec::needs_mesh)
                || steps.iter().any(PaintStep::needs_mesh);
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
    // The painted image and every source are held as the cache's own `Arc`s for the length of
    // the paint: reading a source may evict a clean texture read before it when the cache is past
    // its budget, and the paint must still read it and write the painted one back.
    studio_texture::read(images, &texture, &name)?;
    let start = images
        .shared(&texture)
        .ok_or_else(|| format!("Os pixels da textura {name} não estão disponíveis"))?;
    let mut image = (*start).clone();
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
    // The box a `within` names, as a clip of the image.
    let mut clip = within
        .map(|area| {
            area.resolve("within", size, surface.as_ref())
                .and_then(|area| area.mask(size))
        })
        .transpose()?;
    // The textures a `source` names, read before painting: the painted one stands for itself.
    let mut sources: Vec<(String, Option<Arc<PaintImage>>)> = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let Some((given, field)) = step.texture() else {
            continue;
        };
        if sources.iter().any(|(known, _)| known == given) {
            continue;
        }
        let found = find_texture(project, given, field)
            .and_then(|found| {
                if found == texture {
                    return Ok(None);
                }
                let label = texture_name(project, &found);
                studio_texture::read(images, &found, &label)?;
                images
                    .shared(&found)
                    .map(Some)
                    .ok_or_else(|| format!("Os pixels da textura {label} não estão disponíveis"))
            })
            .map_err(|error| format!("Passo {index} ({}): {error}", step.name()))?;
        sources.push((given.to_owned(), found));
    }
    if ctx.live {
        let work = studio_paint::work(steps, size, surface.as_ref());
        let total = ctx.painted.get().saturating_add(work);
        if total > LIVE_MAX_WORK {
            return Err(format!(
                "No editor aberto, os comandos paint de um lote passam por até {} milhões de \
                 pixels (o pincel a cada carimbo, as formas, os gradientes e as cópias pela \
                 área), porque rodam onde o editor desenha: com este, seriam uns {} milhões. Use \
                 menos pontos ou passos, um pincel menor ou áreas menores, ou feche o projeto no \
                 editor para pintar pelos arquivos",
                LIVE_MAX_WORK / 1_000_000,
                total.div_ceil(1_000_000)
            ));
        }
        ctx.painted.set(total);
    }
    let textures = |given: &str| source_image(&sources, given);
    let painted = match (&piece, &surface) {
        (Some((owner, Some(mesh), nearest, world)), Some(surface)) => {
            let entity = entity.expect("a piece is named by entity");
            let context = Context::in_batch(owner, entity, *world, &earlier);
            if let Some(spec) = only_faces {
                let faces = faces_of(mesh, spec, &context, "only_faces")
                    .and_then(|faces| faces_mask(mesh, &faces, size, *nearest))?;
                match &mut clip {
                    Some(clip) => clip.intersect(&faces)?,
                    None => clip = Some(faces),
                }
            }
            let reach = Reach {
                faces: &|spec| faces_of(mesh, spec, &context, "select"),
                textures: &textures,
            };
            studio_paint::paint(&mut image, steps, Some(surface), clip.as_ref(), &reach)?
        }
        _ => {
            let reach = Reach {
                faces: &|_| Err("select escolhe faces de uma peça: use entity".into()),
                textures: &textures,
            };
            studio_paint::paint(&mut image, steps, None, clip.as_ref(), &reach)?
        }
    };
    let mut notes = Vec::new();
    if painted {
        // A clean painted texture that a source evicted comes back as it was read.
        if !images.contains_key(&texture) {
            images.set_shared(texture.clone(), start, false);
        }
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
