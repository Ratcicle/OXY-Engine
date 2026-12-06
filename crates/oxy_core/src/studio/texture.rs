//! The texture a piece is painted on, as the Estúdio's Textura menu makes it, for the editor and
//! the agents alike: a new one, an independent copy of a shared one, how many pieces show one,
//! and a texture of another size (stretched, or on another canvas).
use crate::{
    document::{Asset, AssetKind, Entity, Id, Project, new_id},
    painting::{
        PaintImage,
        resize::{self, Anchor},
    },
    persistence,
    texture_cache::TextureCache,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The colour of the pixels of a new texture.
pub const BLANK: [u8; 4] = [235, 231, 218, 255];
/// The largest side of a texture made anew; a texture may grow beyond it, up to
/// [`resize::MAX_SIDE`], by a change of size or an atlas grown for new faces.
pub const MAX_NEW_SIDE: u32 = 4096;

/// Every object that shows a texture, in the scenes and in the models.
pub(super) fn showing(project: &Project) -> impl Iterator<Item = &Entity> {
    project.scenes.iter().flat_map(|s| &s.entities).chain(
        project
            .assets
            .iter()
            .filter_map(|a| a.model.as_ref())
            .flatten(),
    )
}

/// The texture `entity` shows: its material's, or its interface image's.
pub fn texture_of(entity: &Entity) -> Option<&Id> {
    entity
        .material
        .texture
        .as_ref()
        .or_else(|| entity.ui.as_ref().and_then(|u| u.texture.as_ref()))
}

/// How many pieces and images of the interface show the texture `id`, in the scenes and in the
/// models.
pub fn texture_uses(project: &Project, id: &str) -> usize {
    showing(project)
        .filter(|e| {
            e.material.texture.as_deref() == Some(id)
                || e.ui.as_ref().and_then(|u| u.texture.as_deref()) == Some(id)
        })
        .count()
}

/// The name and path a new image called `name` gets in `project`, saved in the folder `root`
/// (none: never saved), its file written at the next save (see
/// [`persistence::new_asset_file`]).
pub fn new_texture_file(
    project: &Project,
    root: Option<&Path>,
    id: &str,
    name: &str,
) -> (String, String) {
    persistence::new_asset_file(project, root, id, name, AssetKind::Texture)
}

/// Makes `entity` show the texture `id`: its interface image when it is one, its material
/// otherwise.
fn link(entity: &mut Entity, id: &Id) {
    if !entity.has_geometry()
        && let Some(element) = &mut entity.ui
    {
        element.texture = Some(id.clone());
    } else {
        entity.material.texture = Some(id.clone());
    }
}

/// Adds `image` to `project` and `images` as a new texture `id` named `name`, its file in the
/// folder `folder` of the tree layout ("" is the root).
fn adopt(
    project: &mut Project,
    images: &mut TextureCache,
    root: Option<&Path>,
    id: &Id,
    (name, folder): (&str, &str),
    image: PaintImage,
) {
    let (name, path) =
        persistence::new_asset_file_in(project, root, id, name, AssetKind::Texture, folder);
    project.assets.push(Asset {
        id: id.clone(),
        name,
        path,
        kind: AssetKind::Texture,
        model: None,
    });
    images.insert(id.clone(), image);
}

/// Criar textura: a new image of `size` in `color`, which `entity` of the scene `scene` shows
/// from now on under a white material, as the Textura menu makes it. Answers its ID; its file
/// is written at the next save, in the project's folder `root`.
pub fn create_texture(
    project: &mut Project,
    images: &mut TextureCache,
    root: Option<&Path>,
    scene: &str,
    entity: &str,
    size: [u32; 2],
    color: [u8; 4],
) -> Result<Id, String> {
    create_texture_as(
        project,
        images,
        root,
        scene,
        entity,
        &NewTexture {
            size,
            color,
            name: None,
            folder: "",
        },
    )
}

/// What a new texture is: its size and colour and, as an agent may give them, its name and the
/// folder of the tree layout its file goes in.
#[derive(Clone, Copy, Debug)]
pub struct NewTexture<'a> {
    pub size: [u32; 2],
    pub color: [u8; 4],
    /// None: "Pintura <side> · <piece>", numbered when taken.
    pub name: Option<&'a str>,
    /// A folder of the project in the disk's case, there already; "" is the root.
    pub folder: &'a str,
}

/// [`create_texture`] as `new` says. A name given is refused when it is no valid file name, when
/// another texture has it (in any case) or when its file is taken, with a free one suggested.
pub fn create_texture_as(
    project: &mut Project,
    images: &mut TextureCache,
    root: Option<&Path>,
    scene: &str,
    entity: &str,
    new: &NewTexture,
) -> Result<Id, String> {
    let NewTexture {
        size,
        color,
        name: given,
        folder,
    } = *new;
    if size.iter().any(|side| !(1..=MAX_NEW_SIDE).contains(side)) {
        return Err(format!(
            "Uma textura nova tem de 1 a {MAX_NEW_SIDE} pixels de largura e de altura; \
             recebeu {}×{}",
            size[0], size[1]
        ));
    }
    let piece = project
        .scene(scene)
        .and_then(|s| s.entity(entity))
        .ok_or("Peça não encontrada.")?;
    let id = new_id();
    let side = if size[0] == size[1] {
        size[0].to_string()
    } else {
        format!("{}×{}", size[0], size[1])
    };
    let name = match given {
        Some(given) => given_name(project, root, &id, given, folder)?,
        None => {
            let name = format!("Pintura {side} · {}", piece.name);
            // The name made here passes as a file's, but not always its whole path.
            if project.layout == crate::document::Layout::Tree {
                let (_, path) = persistence::new_asset_file_in(
                    project,
                    root,
                    &id,
                    &name,
                    AssetKind::Texture,
                    folder,
                );
                crate::names::check_path(&path).map_err(|why| {
                    format!(
                        "Não dá para criar a textura: {why}; um nome (name) ou uma pasta mais \
                         curtos cabem"
                    )
                })?;
            }
            name
        }
    };
    let image = PaintImage::new(size[0], size[1], color)?;
    adopt(project, images, root, &id, (&name, folder), image);
    let piece = project
        .scene_mut(scene)
        .and_then(|s| s.entity_mut(entity))
        .expect("found above");
    link(piece, &id);
    piece.material.color = [1.; 4];
    Ok(id)
}

/// Whether a texture of `project` is called `name`, in any case.
fn texture_named<'a>(project: &'a Project, name: &str) -> Option<&'a Asset> {
    project.assets.iter().find(|asset| {
        asset.kind == AssetKind::Texture && asset.name.trim().to_lowercase() == name.to_lowercase()
    })
}

/// The name `given` for the new texture `id` checked: a valid file name that no other texture
/// has and whose file in `folder` is free; else why not, with a free name suggested.
fn given_name(
    project: &Project,
    root: Option<&Path>,
    id: &str,
    given: &str,
    folder: &str,
) -> Result<String, String> {
    let invalid = |why: String| format!("Nome de textura inválido: {why}");
    let name = crate::names::check_name(given).map_err(invalid)?;
    let tree = project.layout == crate::document::Layout::Tree;
    if tree {
        // The file's name joins repeated or special spaces into one; the texture would be
        // called otherwise than the agent said, so the name is refused with the one it takes.
        let fitted = crate::names::fitted_name(&name, "Imagem");
        if fitted != name {
            // The joined name may be taken too: the one offered is the free one it numbers to,
            // a search that ends, since the joined name is one the file keeps as it is.
            let (free, _) = persistence::new_asset_file_in(
                project,
                root,
                id,
                &fitted,
                AssetKind::Texture,
                folder,
            );
            let offer = if free == fitted {
                format!("use \"{fitted}\"")
            } else {
                format!("\"{fitted}\" já está em uso; use \"{free}\", que está livre")
            };
            return Err(invalid(format!(
                "\"{name}\" tem espaços repetidos ou especiais, que o nome do arquivo junta num \
                 espaço comum só; {offer}"
            )));
        }
        let path = crate::journal::join(folder, &format!("{name}.png"));
        crate::names::check_path(&path).map_err(invalid)?;
    }
    // In the tree layout, the name the file takes, numbered while a texture has it or its file
    // is taken: free of both.
    let (free, _) =
        persistence::new_asset_file_in(project, root, id, &name, AssetKind::Texture, folder);
    let other = texture_named(project, &name);
    if other.is_none() && free == name {
        return Ok(name);
    }
    let suggested = if tree {
        free
    } else {
        // The old layout keeps the name apart from the file: only the other textures' names
        // count, and there are as many as the project has.
        (2..)
            .map(|n: usize| numbered(&name, n))
            .find(|candidate| texture_named(project, candidate).is_none())
            .expect("a free name")
    };
    Err(match other {
        Some(other) => format!(
            "Já existe uma textura chamada \"{}\"; escolha outro nome com name (\"{suggested}\" \
             está livre)",
            other.name
        ),
        None => format!(
            "Já existe o arquivo {}; a OXY não grava por cima: escolha outro nome com name \
             (\"{suggested}\" está livre)",
            crate::journal::join(folder, &format!("{name}.png"))
        ),
    })
}

/// `name` with the number `n` after it, cut before the number to stay a valid name.
fn numbered(name: &str, n: usize) -> String {
    let number = format!(" {n}");
    let kept: String = name
        .chars()
        .take(crate::names::MAX_NAME_CHARS - number.chars().count())
        .collect();
    format!("{}{number}", kept.trim_end_matches(['.', ' ']))
}

/// Criar cópia independente: `entity` of the scene `scene` shows from now on a copy of the
/// texture `texture`, whose pixels are read into `images` when they are not there. Answers the
/// copy's ID; its file is written at the next save.
pub fn copy_texture(
    project: &mut Project,
    images: &mut TextureCache,
    root: Option<&Path>,
    scene: &str,
    entity: &str,
    texture: &str,
) -> Result<Id, String> {
    let asset = project
        .asset(texture)
        .ok_or("A textura não existe mais no projeto.")?;
    let name = format!("{} (cópia)", asset.name);
    let image = read(images, texture, &asset.name)?.clone();
    project
        .scene(scene)
        .and_then(|s| s.entity(entity))
        .ok_or("Peça não encontrada.")?;
    let copy = new_id();
    adopt(project, images, root, &copy, (&name, ""), image);
    let piece = project
        .scene_mut(scene)
        .and_then(|s| s.entity_mut(entity))
        .expect("found above");
    link(piece, &copy);
    Ok(copy)
}

/// The pixels of the texture `id`, named `name`, read into `images` when they are not there.
pub fn read<'a>(
    images: &'a mut TextureCache,
    id: &str,
    name: &str,
) -> Result<&'a PaintImage, String> {
    let unavailable = || format!("Os pixels da textura {name} não estão disponíveis");
    // A cache that never knew the image would answer with its internal ID; a known one that
    // fails names the file and what went wrong.
    if !images.is_registered(id) {
        return Err(unavailable());
    }
    images
        .ensure(id)
        .map_err(|error| format!("{} ({error})", unavailable()))?;
    images.get(id).ok_or_else(unavailable)
}

/// What happens to the painting when the texture changes size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResizeMode {
    /// Esticar a pintura: the painting takes the new size, and every UV stays as it is.
    #[default]
    Stretch,
    /// Mudar a área: the painting keeps its pixels, and the area around it grows or is cut.
    Canvas,
}

/// The part of the picture a change of area keeps in place, as an agent names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorName {
    #[default]
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}
impl AnchorName {
    pub fn anchor(self) -> Anchor {
        match self {
            Self::TopLeft => Anchor::TopLeft,
            Self::Top => Anchor::Top,
            Self::TopRight => Anchor::TopRight,
            Self::Left => Anchor::Left,
            Self::Center => Anchor::Center,
            Self::Right => Anchor::Right,
            Self::BottomLeft => Anchor::BottomLeft,
            Self::Bottom => Anchor::Bottom,
            Self::BottomRight => Anchor::BottomRight,
        }
    }
}

/// The fields of a texture create, as the catalog lists them.
pub const CREATE_FIELDS: [&str; 4] = ["size", "color", "name", "folder"];

/// One change of a piece's texture, as the `texture` command takes it (`type` tells which).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum TextureEdit {
    /// Criar textura: a new image of `size` in `color` (#RRGGBB or #RRGGBBAA; the Estúdio's
    /// blank by default).
    Create {
        size: [u32; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        /// The texture's name (its file's too, in the tree layout); "Pintura <side> · <piece>"
        /// by default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// The folder of the project its file goes in, made when missing; the root by default.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::command::folder_or_root"
        )]
        folder: Option<String>,
    },
    /// Criar cópia independente: the piece shows a copy of its texture from now on.
    Copy,
    /// Tamanho da textura.
    Resize {
        size: [u32; 2],
        #[serde(default)]
        mode: ResizeMode,
        #[serde(default)]
        anchor: AnchorName,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        allow_loss: bool,
    },
}

/// A texture in its new size.
#[derive(Clone, Debug, PartialEq)]
pub struct Resized {
    pub image: PaintImage,
    /// The ready-made shapes that became editable meshes to take new UVs.
    pub converted: Vec<String>,
}

/// The texture `id` of `project`, whose pixels are `image`, in `size`: stretched, or on a
/// canvas of that size around `anchor`, which also gives the pieces that show it their new UVs,
/// in `project` (see [`resize::change_texture_canvas`]); `allow_loss` is the yes to a change
/// that alters what a piece shows.
pub fn resized(
    project: &mut Project,
    id: &str,
    image: &PaintImage,
    size: [u32; 2],
    mode: ResizeMode,
    anchor: Anchor,
    allow_loss: bool,
) -> Result<Resized, String> {
    match mode {
        ResizeMode::Stretch => image.scaled(size).map(|image| Resized {
            image,
            converted: Vec::new(),
        }),
        ResizeMode::Canvas => resize::change_texture_canvas(
            project, id, image, size, anchor, allow_loss,
        )
        .map(|change| Resized {
            image: change.image,
            converted: change.converted,
        }),
    }
}

/// What the Console tells of the shapes a change of area made into meshes.
pub fn converted_note(names: &[String]) -> Option<String> {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    match names.as_slice() {
        [] => None,
        [one] => Some(format!(
            "{one} virou malha editável para manter a pintura no lugar."
        )),
        [first @ .., last] => Some(format!(
            "{} e {last} viraram malha editável para manter a pintura no lugar.",
            first.join(", ")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Primitive, SceneKind};

    fn project() -> Project {
        let mut project = crate::editing::blank_project("Texturas", SceneKind::ThreeD).unwrap();
        let mut piece = Entity::new("Caixa", Some(Primitive::Cube));
        piece.id = "caixa".into();
        piece.material.color = [0.5, 0.2, 0.2, 1.];
        let mut other = Entity::new("Outra", Some(Primitive::Cube));
        other.id = "outra".into();
        project.scenes[0].entities.extend([piece, other]);
        project
    }

    #[test]
    fn a_new_texture_is_shown_under_a_white_material_and_a_copy_stands_alone() {
        let mut project = project();
        let scene = project.scenes[0].id.clone();
        let mut images = TextureCache::default();
        let id = create_texture(
            &mut project,
            &mut images,
            None,
            &scene,
            "caixa",
            [64, 32],
            BLANK,
        )
        .unwrap();
        let asset = project.asset(&id).unwrap();
        assert_eq!(asset.name, "Pintura 64×32 · Caixa");
        assert_eq!(asset.kind, AssetKind::Texture);
        let piece = project.scenes[0].entity("caixa").unwrap();
        assert_eq!(piece.material.texture.as_ref(), Some(&id));
        assert_eq!(piece.material.color, [1.; 4]);
        assert_eq!(images.get(&id).unwrap().pixel(3, 3), BLANK);
        assert!(images.is_dirty(&id));
        // Shared, then copied for one of them.
        project.scenes[0]
            .entity_mut("outra")
            .unwrap()
            .material
            .texture = Some(id.clone());
        assert_eq!(texture_uses(&project, &id), 2);
        let copy = copy_texture(&mut project, &mut images, None, &scene, "outra", &id).unwrap();
        assert_eq!(
            project.asset(&copy).unwrap().name,
            "Pintura 64×32 · Caixa (cópia)"
        );
        assert_eq!(texture_uses(&project, &id), 1);
        assert_eq!(texture_uses(&project, &copy), 1);
        assert_eq!(images.get(&copy), images.get(&id));
        // A texture larger than any atlas is refused.
        let refused = create_texture(
            &mut project,
            &mut images,
            None,
            &scene,
            "caixa",
            [8192, 8],
            BLANK,
        )
        .unwrap_err();
        assert!(refused.contains("de 1 a 4096 pixels"), "{refused}");
    }

    #[test]
    fn a_texture_without_pixels_is_named_not_shown_by_id() {
        let mut project = project();
        let scene = project.scenes[0].id.clone();
        project.assets.push(Asset {
            id: "pele".into(),
            name: "Pele".into(),
            path: "Pele.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        let refused = copy_texture(
            &mut project,
            &mut TextureCache::default(),
            None,
            &scene,
            "caixa",
            "pele",
        )
        .unwrap_err();
        assert_eq!(refused, "Os pixels da textura Pele não estão disponíveis");
    }

    #[test]
    fn the_shapes_a_change_of_area_converted_are_told_by_name() {
        assert_eq!(converted_note(&[]), None);
        assert_eq!(
            converted_note(&["Caixa".into(), "Bola".into(), "Tubo".into()]).unwrap(),
            "Caixa, Bola e Tubo viraram malha editável para manter a pintura no lugar."
        );
    }
}
