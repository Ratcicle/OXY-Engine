//! Separar em nova peça and Unir peças: geometry changing pieces inside a scene, with its
//! painting. Each one checks everything first and then changes the project at once, so a
//! refusal leaves nothing half done and the editor undoes either in one step.
use crate::{
    authoring::ComponentKind,
    document::{Asset, AssetKind, Entity, Id, Project, Scene, new_id},
    geometry::{
        ComponentId, EditableMesh, atlas,
        join::{self, UvPlace},
        primitives, separate,
    },
    painting::{PaintImage, tinted},
    persistence,
    texture_cache::TextureCache,
};
use glam::Vec2;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Arc,
};

/// The colour of a painting nobody painted yet, as the editor's Criar textura makes it.
pub const BLANK: [u8; 4] = [235, 231, 218, 255];
/// The side of the image a piece without a texture gets on a shared one: the smallest the
/// editor's Criar textura offers.
pub const PLAIN_SIDE: u32 = 256;

/// What [`separate`] made.
#[derive(Clone, Debug, PartialEq)]
pub struct Separated {
    /// The new piece, right after the original among its siblings.
    pub piece: Id,
    /// The copy of the original's image the new piece paints on, when one was made.
    pub texture: Option<Id>,
}

/// How many objects and interface elements of the project show the image `id`.
fn texture_uses(project: &Project, id: &str) -> usize {
    project
        .scenes
        .iter()
        .flat_map(|scene| &scene.entities)
        .chain(
            project
                .assets
                .iter()
                .filter_map(|asset| asset.model.as_ref())
                .flatten(),
        )
        .filter(|entity| {
            entity.material.texture.as_deref() == Some(id)
                || entity.ui.as_ref().and_then(|ui| ui.texture.as_deref()) == Some(id)
        })
        .count()
}

/// The editable mesh of a piece: its own, or the one its shape converts to.
fn mesh_of(entity: &Entity) -> Result<EditableMesh, String> {
    let mut copy = entity.clone();
    primitives::convert(&mut copy).map_err(|error| format!("{}: {error}", entity.name))?;
    copy.mesh
        .ok_or_else(|| format!("{} não tem malha própria.", entity.name))
}

/// Where the piece [`separate`] makes goes in the hierarchy. Either way it is right after the
/// original in the list and in the same place in the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Under the same parent as the original, with its transform.
    Beside,
    /// Under the original, for the root of a model open on its own: beside it, the new piece
    /// would be outside the model.
    Inside,
}

/// Separar em nova peça: `faces` leave the mesh of `piece` and become a piece of their own
/// at `place`, where they were in the world and showing what they showed. A shape becomes an
/// editable mesh on the way.
///
/// The new piece takes the place, the material, the visibility and the layer of the original,
/// and nothing else: scripts, logic, animations, components, attributes and children stay with
/// the original. An image only the original used is copied for the new piece, so each of the
/// two paints on its own; an image other pieces share stays shared, as it was.
pub fn separate(
    project: &mut Project,
    images: &mut TextureCache,
    root: Option<&Path>,
    scene: &str,
    piece: &str,
    faces: &[ComponentId],
    place: Place,
) -> Result<Separated, String> {
    let entities = &project.scene(scene).ok_or("Cena não encontrada.")?.entities;
    let index = entities
        .iter()
        .position(|entity| entity.id == piece)
        .ok_or("Peça não encontrada.")?;
    let original = &entities[index];
    if !original.has_geometry() {
        return Err(format!(
            "{} é um grupo, sem malha própria para separar.",
            original.name
        ));
    }
    let split = separate::split(&mesh_of(original)?, faces)?;
    let mut new = Entity::new(format!("{} (parte)", original.name), None);
    match place {
        Place::Beside => {
            new.parent = original.parent.clone();
            new.transform = original.transform.clone();
        }
        // A child without a transform of its own is exactly where its parent's mesh is.
        Place::Inside => new.parent = Some(original.id.clone()),
    }
    new.material = original.material.clone();
    new.visible = original.visible;
    new.layer = original.layer;
    new.model_source = original.model_source.clone();
    new.mesh = Some(split.taken);
    let mut copy = None;
    if let Some(texture) = &original.material.texture
        && texture_uses(project, texture) == 1
    {
        let source = project.asset(texture).ok_or(
            "A textura da peça não está mais no projeto; remova o vínculo e tente de novo.",
        )?;
        if !images.is_registered(texture) {
            // A cache that never knew the image: what it would answer names its internal ID.
            return Err(format!(
                "Os pixels da textura {} não estão disponíveis.",
                source.name
            ));
        }
        images
            .ensure(texture)
            .map_err(|error| format!("Não foi possível abrir a textura da peça: {error}"))?;
        let image = images
            .get(texture)
            .ok_or("Não foi possível abrir a textura da peça.")?
            .clone();
        let id = new_id();
        // Beside the original; its file is made at the next save.
        let folder = source
            .path
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder);
        let (name, path) = persistence::new_asset_file_in(
            project,
            root,
            &id,
            &format!("{} (cópia)", source.name),
            AssetKind::Texture,
            folder,
        );
        new.material.texture = Some(id.clone());
        copy = Some((
            Asset {
                id,
                name,
                path,
                kind: AssetKind::Texture,
                model: None,
            },
            image,
        ));
    }
    let created = Separated {
        piece: new.id.clone(),
        texture: copy.as_ref().map(|(asset, _)| asset.id.clone()),
    };
    let entities = &mut project
        .scene_mut(scene)
        .ok_or("Cena não encontrada.")?
        .entities;
    let original = &mut entities[index];
    original.mesh = Some(split.rest);
    original.primitive = None;
    original.primitive_parameters = None;
    original.dimensions = [1.; 3];
    entities.insert(index + 1, new);
    if let Some((asset, image)) = copy {
        images.insert(asset.id.clone(), image);
        project.assets.push(asset);
    }
    Ok(created)
}

/// What [`join`] made.
#[derive(Clone, Debug, PartialEq)]
pub struct Joined {
    /// The piece that took the others in: the first one given.
    pub piece: Id,
    /// The image made for the paintings to share, when they could not stay on the one the
    /// piece had.
    pub texture: Option<Id>,
    /// What changed that the person did not ask for by name, to be told.
    pub notes: Vec<String>,
}

/// "a, b e c".
fn listed(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{} e {last}", first.join(", ")),
    }
}

/// Why `piece` cannot go into the mesh of `target`: what it has that a mesh cannot carry, and
/// what to do about it. `leaving` are the pieces joined with it.
fn refusal(
    scene: &Scene,
    target: &Entity,
    piece: &Entity,
    leaving: &HashSet<&str>,
) -> Option<String> {
    let (name, keeps) = (&piece.name, &target.name);
    if let Some(child) = scene.entities.iter().find(|entity| {
        entity.parent.as_deref() == Some(piece.id.as_str()) && !leaving.contains(entity.id.as_str())
    }) {
        return Some(if child.id == target.id {
            format!(
                "{name} é o pai de {keeps}, a peça que fica. Selecione {name} primeiro, para ela \
                 ser a que fica, ou tire {keeps} de dentro dela antes de unir."
            )
        } else {
            format!(
                "{name} tem a peça filha {child}, que ficaria sem pai. Mova {child} para outra \
                 peça, ou selecione-a para unir também.",
                child = child.name
            )
        });
    }
    if piece.visible != target.visible {
        let (hidden, shown) = if piece.visible {
            (keeps, name)
        } else {
            (name, keeps)
        };
        return Some(format!(
            "{hidden} está oculta e {shown} não: unidas, as duas apareceriam ou sumiriam juntas. \
             Mostre {hidden}, ou tire-a da seleção."
        ));
    }
    if piece.layer != target.layer {
        return Some(format!(
            "{name} está na camada {} e {keeps} na camada {}; uma peça só tem uma camada. Ponha \
             as duas na mesma camada antes de unir.",
            piece.layer, target.layer
        ));
    }
    let mut carried: Vec<&str> = Vec::new();
    if !piece.scripts.is_empty() {
        carried.push("scripts anexados");
    }
    if !piece.graph.nodes.is_empty() {
        carried.push("nós de lógica");
    }
    if !piece.clips.is_empty() {
        carried.push("animações");
    }
    if !piece.attributes.is_empty() {
        carried.push("atributos");
    }
    carried.extend(
        ComponentKind::ALL
            .into_iter()
            .filter(|kind| kind.present(piece))
            .map(ComponentKind::label),
    );
    if piece.camera.is_some() {
        carried.push("Câmera");
    }
    if piece.ui.is_some() {
        carried.push("elemento de interface");
    }
    if !carried.is_empty() {
        return Some(format!(
            "{name} tem {}, que a malha de {keeps} não leva junto. Remova de {name}, ou passe \
             para {keeps}, antes de unir; ou selecione {name} primeiro, para ela ser a peça que \
             fica.",
            listed(&carried)
        ));
    }
    // Whoever points at the piece would be left pointing at nothing.
    for other in &scene.entities {
        if other.id == piece.id {
            continue;
        }
        let who = &other.name;
        let pointing = if let Some(clip) = other
            .clips
            .iter()
            .find(|clip| clip.tracks.iter().any(|track| track.target == piece.id))
        {
            Some(format!(
                "a animação {} de {who} move {name}; apague a trilha de {name} nessa animação",
                clip.name
            ))
        } else if let Some((key, _)) = other
            .attributes
            .iter()
            .find(|(_, value)| value.object() == Some(piece.id.as_str()))
        {
            Some(format!(
                "o atributo {key} de {who} aponta para {name}; aponte-o para outro objeto"
            ))
        } else if other.camera_rig.as_ref().is_some_and(|rig| {
            rig.target.as_ref() == Some(&piece.id) || rig.hidden.contains(&piece.id)
        }) {
            Some(format!(
                "o Controle da câmera de {who} usa {name}; escolha outro objeto nele"
            ))
        } else if other
            .ui
            .as_ref()
            .is_some_and(|ui| ui.binding_object.as_ref() == Some(&piece.id))
        {
            Some(format!(
                "o elemento de interface {who} mostra um atributo de {name}; ligue-o a outro objeto"
            ))
        } else if other.graph.nodes.iter().any(|node| {
            node.params
                .values()
                .any(|value| value.object() == Some(piece.id.as_str()))
        }) {
            Some(format!(
                "um nó da lógica de {who} aponta para {name}; aponte-o para outro objeto"
            ))
        } else {
            None
        };
        if let Some(pointing) = pointing {
            return Some(format!(
                "{name} não pode entrar na malha de {keeps}: {pointing} antes de unir."
            ));
        }
    }
    None
}

/// The image one or more pieces bring to the shared one.
struct Block {
    /// The image as the pieces have it, or none for a piece of one colour.
    image: Option<Id>,
    size: [u32; 2],
    color: [f32; 4],
    /// The pixels the pieces on it show, to tell whether another piece's would cross them.
    shown: Option<Vec<bool>>,
}

/// Unir peças: every piece of `ids` after the first enters the mesh of the first, each staying
/// where it is in the world, whatever the place, turn, scale or mirroring of either. Shapes
/// become editable meshes on the way. The first piece keeps its name, place, pivot and
/// everything else it has; the others leave the scene.
///
/// The joined piece has one material. When every piece has the same colour and no image, or
/// all of them already show the same image, nothing else changes. Otherwise a new image takes
/// the paintings side by side, each copied whole, and a square of plain colour for each piece
/// that had no image; the old images stay in the project. Pieces of different colours have
/// theirs painted into that image, under a white material. The filter of the first piece is
/// the one that stays, and a piece that had another is told in the notes.
///
/// A piece that has what a mesh cannot carry is refused, with what to do: see `refusal`.
pub fn join(
    project: &mut Project,
    images: &mut TextureCache,
    root: Option<&Path>,
    scene_id: &str,
    ids: &[Id],
) -> Result<Joined, String> {
    let scene = project.scene(scene_id).ok_or("Cena não encontrada.")?;
    let mut order: Vec<&Id> = Vec::new();
    for id in ids {
        if !order.contains(&id) {
            order.push(id);
        }
    }
    if order.len() < 2 {
        return Err(
            "Selecione duas ou mais peças para unir: as outras entram na malha da primeira \
             selecionada."
                .into(),
        );
    }
    let mut pieces = Vec::with_capacity(order.len());
    for id in &order {
        let piece = scene.entity(id).ok_or("Peça não encontrada.")?;
        if !piece.has_geometry() {
            return Err(format!(
                "{} não tem malha própria: é um grupo, uma câmera ou um elemento de interface. \
                 Tire-o da seleção para unir as peças.",
                piece.name
            ));
        }
        pieces.push(piece);
    }
    let target = pieces[0];
    let leaving: HashSet<&str> = order[1..].iter().map(|id| id.as_str()).collect();
    for piece in &pieces[1..] {
        if let Some(reason) = refusal(scene, target, piece, &leaving) {
            return Err(reason);
        }
    }
    let world = |piece: &Entity| {
        scene
            .world_matrix(&piece.id)
            .ok()
            .filter(|matrix| matrix.is_finite() && matrix.determinant().abs() > 1e-8)
    };
    let inverse = world(target)
        .ok_or_else(|| format!("A transformação de {} não pode ser invertida.", target.name))?
        .inverse();
    let mut meshes = Vec::with_capacity(pieces.len());
    let mut placements = Vec::with_capacity(pieces.len());
    for piece in &pieces {
        meshes.push(mesh_of(piece)?);
        let matrix = world(piece)
            .ok_or_else(|| format!("A transformação de {} não pode ser invertida.", piece.name))?;
        placements.push(inverse * matrix);
    }

    // The painting: which image each piece brings, and whether one new image has to take them.
    let one_color = pieces
        .iter()
        .all(|piece| piece.material.color == target.material.color);
    let any_image = pieces.iter().any(|piece| piece.material.texture.is_some());
    // Held here while the work goes on: opening one image may make room by letting go of another.
    let mut loaded: HashMap<&Id, Arc<PaintImage>> = HashMap::new();
    for (piece, mesh) in pieces.iter().zip(&meshes) {
        let Some(texture) = &piece.material.texture else {
            continue;
        };
        let unopened = |error: String| {
            format!(
                "Não foi possível abrir a textura de {}: {error}",
                piece.name
            )
        };
        if !images.is_registered(texture) {
            // A cache that never knew the image (as a batch planned without the project's
            // pixels): what the cache would answer names its internal ID.
            let name = project
                .asset(texture)
                .map_or("sem nome", |asset| asset.name.as_str());
            return Err(format!(
                "Os pixels da textura {name}, de {}, não estão disponíveis.",
                piece.name
            ));
        }
        images.ensure(texture).map_err(unopened)?;
        let image = images
            .shared(texture)
            .ok_or_else(|| unopened("ela não está carregada".into()))?;
        loaded.insert(texture, image);
        let outside = mesh
            .data()
            .faces
            .iter()
            .flat_map(|face| &face.corners)
            .any(|corner| corner.uv.iter().any(|v| !(-1e-6..=1. + 1e-6).contains(v)));
        if outside {
            return Err(format!(
                "A pintura de {} repete a textura fora da imagem, e assim não cabe numa textura \
                 só com as outras. Remova a textura dessa peça, ou una as outras sem ela.",
                piece.name
            ));
        }
    }
    let image_of = |id: &Id| {
        loaded
            .get(id)
            .map(Arc::as_ref)
            .ok_or("Textura não carregada.")
    };
    let mut blocks: Vec<Block> = Vec::new();
    let mut block_of = Vec::with_capacity(pieces.len());
    if any_image || !one_color {
        let plain = pieces
            .iter()
            .filter_map(|piece| piece.material.texture.as_ref())
            .filter_map(|id| loaded.get(id))
            .map(|image| image.width.max(image.height))
            .max()
            .map_or(PLAIN_SIDE, |side| side.clamp(16, PLAIN_SIDE));
        for (piece, mesh) in pieces.iter().zip(&meshes) {
            let color = piece.material.color;
            let Some(texture) = &piece.material.texture else {
                // A piece of one colour gets a square of its own, to be painted apart later.
                block_of.push(blocks.len());
                blocks.push(Block {
                    image: None,
                    size: [plain; 2],
                    color,
                    shown: None,
                });
                continue;
            };
            let image = image_of(texture)?;
            let size = [image.width, image.height];
            let shown = atlas::footprint(mesh, size);
            // Pieces that show the same image share its place: those already on one texture,
            // and those whose images are equal pixel by pixel and show parts of it that do not
            // cross, as the halves Separar makes do. Painting one never paints the other.
            let mut shared = None;
            for (index, block) in blocks.iter().enumerate() {
                let Some(other) = &block.image else { continue };
                if block.color != color || block.size != size {
                    continue;
                }
                let crossing = || {
                    block
                        .shown
                        .as_ref()
                        .is_some_and(|taken| taken.iter().zip(&shown).any(|(a, b)| *a && *b))
                };
                if other == texture || (image_of(other)? == image && !crossing()) {
                    shared = Some(index);
                    break;
                }
            }
            match shared {
                Some(index) => {
                    if let Some(taken) = &mut blocks[index].shown {
                        for (a, b) in taken.iter_mut().zip(&shown) {
                            *a |= *b;
                        }
                    }
                    block_of.push(index);
                }
                None => {
                    block_of.push(blocks.len());
                    blocks.push(Block {
                        image: Some(texture.clone()),
                        size,
                        color,
                        shown: Some(shown),
                    });
                }
            }
        }
    }
    // One image all the pieces already show is the one the first piece has: it stays.
    let kept = blocks.len() <= 1 && blocks.first().is_none_or(|block| block.image.is_some());
    let mut places = vec![UvPlace::SAME; pieces.len()];
    let mut sheet = None;
    if !kept {
        let sizes: Vec<[u32; 2]> = blocks.iter().map(|block| block.size).collect();
        let layout = atlas::sheet(&sizes)?;
        let mut image = PaintImage::new(layout.size[0], layout.size[1], BLANK)?;
        for (block, at) in blocks.iter().zip(&layout.places) {
            // With one colour for all, the material goes on tinting; otherwise each colour is
            // painted in and the material turns white.
            let tint = if one_color { [1.; 4] } else { block.color };
            match &block.image {
                Some(id) => image.place(image_of(id)?, *at, tint)?,
                None => {
                    let flat =
                        PaintImage::new(block.size[0], block.size[1], tinted([255; 4], tint))?;
                    image.place(&flat, *at, [1.; 4])?;
                }
            }
        }
        let whole = Vec2::new(layout.size[0] as f32, layout.size[1] as f32);
        for (place, &block) in places.iter_mut().zip(&block_of) {
            let at = layout.places[block];
            let size = blocks[block].size;
            *place = UvPlace {
                offset: Vec2::new(at[0] as f32, at[1] as f32) / whole,
                scale: Vec2::new(size[0] as f32, size[1] as f32) / whole,
                clamp: blocks[block].image.is_none(),
            };
        }
        let id = new_id();
        let (name, path) = persistence::new_asset_file(
            project,
            root,
            &id,
            &format!("Pintura unida · {}", target.name),
            AssetKind::Texture,
        );
        let color = if one_color {
            target.material.color
        } else {
            [1.; 4]
        };
        sheet = Some((
            Asset {
                id,
                name,
                path,
                kind: AssetKind::Texture,
                model: None,
            },
            image,
            color,
        ));
    }
    let mut notes = Vec::new();
    if let Some((asset, image, _)) = &sheet {
        notes.push(format!(
            "As pinturas foram para a textura nova {}, de {}×{} pixels; as texturas de antes \
             continuam na Biblioteca.",
            asset.name, image.width, image.height
        ));
    }
    let filter = |nearest: bool| if nearest { "pixelado" } else { "suave" };
    for piece in &pieces[1..] {
        if piece.material.texture.is_some() && piece.material.nearest != target.material.nearest {
            notes.push(format!(
                "{} usava o filtro {} e agora usa o de {}, {}.",
                piece.name,
                filter(piece.material.nearest),
                target.name,
                filter(target.material.nearest)
            ));
        }
    }

    let parts: Vec<join::Part> = (1..pieces.len())
        .map(|index| join::Part {
            mesh: &meshes[index],
            placement: placements[index],
            uv: places[index],
        })
        .collect();
    let mesh = join::apply(&meshes[0], places[0], &parts)
        .map_err(|error| format!("Não foi possível unir as peças: {error}"))?;
    drop(parts);

    let joined = Joined {
        piece: target.id.clone(),
        texture: sheet.as_ref().map(|(asset, ..)| asset.id.clone()),
        notes,
    };
    let leaving: HashSet<Id> = order[1..].iter().map(|id| (*id).clone()).collect();
    let scene = project.scene_mut(scene_id).ok_or("Cena não encontrada.")?;
    scene
        .entities
        .retain(|entity| !leaving.contains(&entity.id));
    let target = scene
        .entity_mut(&joined.piece)
        .ok_or("Peça não encontrada.")?;
    target.mesh = Some(mesh);
    target.primitive = None;
    target.primitive_parameters = None;
    target.dimensions = [1.; 3];
    if let Some((asset, image, color)) = sheet {
        target.material.texture = Some(asset.id.clone());
        target.material.color = color;
        images.insert(asset.id.clone(), image);
        project.assets.push(asset);
    }
    Ok(joined)
}
