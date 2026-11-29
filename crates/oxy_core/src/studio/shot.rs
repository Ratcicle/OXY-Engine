//! What an agent's screenshots of the Estúdio's work ask of the document: the components a
//! capture highlights and the picture of a piece's UVs (`view: "uv"`), which the editor (live)
//! and the MCP server (on files) draw with this one function.
use crate::{
    document::{Id, Project, Scene},
    encoding,
    geometry::{
        EditableMesh,
        selection::{Mode, Selection},
    },
    painting::uv_sheet::{self, SHOWS, SheetOptions, Show},
    studio::{
        read::{piece_mesh, pixels, texture_name, uv_size, who},
        select::{Context, Spec},
        texture::texture_of,
    },
    texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};

/// The options of `view: "uv"` besides the scene.
pub const UV_OPTIONS: [&str; 5] = ["entity", "highlight", "show", "wire", "scale"];

/// Components a capture highlights: `{entity?, select, through?}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Highlight {
    /// By ID, name or `"$N"` from setup; the view's own object when left out (`view: "uv"`).
    pub entity: Option<String>,
    pub select: Spec,
    /// Shows the hidden components too, whatever the spec says.
    pub through: Option<bool>,
}

impl Highlight {
    /// Reads `{entity?, select, through?}`; null is no highlight.
    pub fn parse(value: &Json) -> Result<Option<Self>, String> {
        let map = match value {
            Json::Null => return Ok(None),
            Json::Object(map) => map,
            _ => return Err("highlight precisa ser {entity, select, through?}".into()),
        };
        if let Some(key) = map
            .keys()
            .find(|key| !["entity", "select", "through"].contains(&key.as_str()))
        {
            return Err(format!(
                "highlight não conhece {key}; use entity, select e through"
            ));
        }
        let entity = match map.get("entity") {
            None | Some(Json::Null) => None,
            Some(Json::String(text)) => Some(text.clone()),
            Some(_) => {
                return Err("highlight.entity precisa ser o ID ou o nome de um objeto".into());
            }
        };
        let select = match map.get("select") {
            None | Some(Json::Null) => {
                return Err("highlight precisa de select, as componentes a destacar".into());
            }
            Some(value) => {
                Spec::parse(value).map_err(|error| format!("highlight.select: {error}"))?
            }
        };
        if !select.reads().is_empty() {
            return Err("highlight.select não lê comandos de um lote (from)".into());
        }
        let through = match map.get("through") {
            None | Some(Json::Null) => None,
            Some(Json::Bool(through)) => Some(*through),
            Some(_) => return Err("highlight.through precisa ser true ou false".into()),
        };
        Ok(Some(Self {
            entity,
            select,
            through,
        }))
    }

    /// The object `id` of `scene` (its ID already found), its mesh as the Estúdio edits it and
    /// the components the spec names on it.
    pub fn resolve(&self, scene: &Scene, id: &str) -> Result<Highlighted, String> {
        let entity = scene
            .entity(id)
            .ok_or_else(|| format!("highlight: o objeto {id} não está na cena {}", scene.name))?;
        let (mesh, _) = piece_mesh(entity).map_err(|error| format!("highlight: {error}"))?;
        let world = scene.world_matrix(&entity.id)?;
        let mut selection = self
            .select
            .resolve(&mesh, &Context::new(&entity.name, world))
            .map_err(|error| format!("highlight: {error}"))?;
        if let Some(through) = self.through {
            selection.through = through;
        }
        Ok(Highlighted {
            entity: entity.id.clone(),
            mesh,
            selection,
        })
    }
}

/// A highlight found on its object.
#[derive(Clone, Debug)]
pub struct Highlighted {
    pub entity: Id,
    pub mesh: EditableMesh,
    pub selection: Selection,
}

/// How many bytes of raw pixels the textures of a live document carry at most (see
/// [`dirty_textures`]).
pub const MAX_TEXTURE_BYTES: usize = 64 * 1024 * 1024;

/// The textures of `images` painted and not saved yet that `scene` shows, on its pieces or on
/// those of a model it may spawn (not on interface images, which show as saved), in the order of their IDs: those that fit
/// [`MAX_TEXTURE_BYTES`] of raw pixels together, then the names of those left out.
pub fn dirty_textures<'a>(
    project: &'a Project,
    images: &'a TextureCache,
    scene: &'a Scene,
) -> (Vec<(&'a Id, &'a crate::painting::PaintImage)>, Vec<String>) {
    let shown: std::collections::HashSet<&Id> = scene
        .entities
        .iter()
        .chain(
            project
                .assets
                .iter()
                .filter_map(|asset| asset.model.as_ref())
                .flatten(),
        )
        // A piece's material only: interface images are drawn from their saved files.
        .filter_map(|entity| entity.material.texture.as_ref())
        .collect();
    let mut dirty: Vec<_> = images
        .dirty_images()
        .filter(|(id, _)| shown.contains(id))
        .collect();
    dirty.sort_by(|a, b| a.0.cmp(b.0));
    let (mut kept, mut omitted, mut bytes) = (Vec::new(), Vec::new(), 0usize);
    for (id, image) in dirty {
        let size = image.pixels.len();
        if bytes + size <= MAX_TEXTURE_BYTES {
            bytes += size;
            kept.push((id, image));
        } else {
            omitted.push(texture_name(project, id));
        }
    }
    (kept, omitted)
}

/// [`dirty_textures`] of the scene `scene` names (an ID or a name; the start scene when none)
/// as a live document carries them: `{textures: {id: {width, height, png_base64}},
/// textures_omitted: [name…]}`.
pub fn textures_json(
    project: &Project,
    images: &TextureCache,
    scene: Option<&str>,
) -> Result<Json, String> {
    let scene = project.find_scene(scene.unwrap_or(&project.start_scene), "scene")?;
    let (kept, omitted) = dirty_textures(project, images, scene);
    let mut textures = serde_json::Map::new();
    for (id, image) in kept {
        textures.insert(
            id.clone(),
            json!({"width": image.width, "height": image.height,
                   "png_base64": encoding::base64(&image.to_png()?)}),
        );
    }
    Ok(json!({"textures": textures, "textures_omitted": omitted}))
}

/// The textures a live document carries (see [`textures_json`]), decoded; none when it carries
/// none.
pub fn read_textures(answer: &Json) -> Result<Vec<(Id, crate::painting::PaintImage)>, String> {
    let Some(textures) = answer["textures"].as_object() else {
        return Ok(Vec::new());
    };
    textures
        .iter()
        .map(|(id, texture)| {
            let png = encoding::decode_base64(texture["png_base64"].as_str().unwrap_or_default())?;
            let image = crate::painting::PaintImage::from_png(&png)?;
            if [Some(u64::from(image.width)), Some(u64::from(image.height))]
                != [texture["width"].as_u64(), texture["height"].as_u64()]
            {
                return Err("Uma textura do editor chegou com outro tamanho".into());
            }
            Ok((id.clone(), image))
        })
        .collect()
}

/// `view: "uv"`: the picture of the UVs of `args.entity` on its texture (see
/// [`uv_sheet::draw`]), as PNG in base64, with its size, scale and what it shows. `scene` (an
/// ID or a name) is the scene read when `args` names none; `images` holds or can read the
/// texture's pixels, unsaved ones included.
pub fn uv_answer(
    project: &Project,
    images: &TextureCache,
    scene: &str,
    args: &Json,
) -> Result<Json, String> {
    let scene = project.find_scene(args["scene"].as_str().unwrap_or(scene), "scene")?;
    let entity = match &args["entity"] {
        Json::String(text) => scene.find_entity(text, "entity")?,
        Json::Null => return Err("view=uv precisa de entity, a peça cujas UVs mostrar".into()),
        _ => return Err("entity precisa ser o ID ou o nome de um objeto".into()),
    };
    let show = match &args["show"] {
        Json::Null => Show::Texture,
        Json::String(name) => Show::from_name(name)
            .ok_or_else(|| format!("show não conhece {name}; use {}", SHOWS.join(", ")))?,
        _ => return Err(format!("show precisa ser um destes: {}", SHOWS.join(", "))),
    };
    let wire = match &args["wire"] {
        Json::Null => true,
        Json::Bool(wire) => *wire,
        _ => return Err("wire precisa ser true ou false".into()),
    };
    let scale = match &args["scale"] {
        Json::Null => None,
        value => Some(
            value
                .as_u64()
                .and_then(|scale| u32::try_from(scale).ok())
                .ok_or("scale precisa ser um inteiro de 1 em diante")?,
        ),
    };
    let (mesh, shape) = piece_mesh(entity)?;
    let highlight = match Highlight::parse(&args["highlight"])? {
        None => Vec::new(),
        Some(highlight) => {
            if let Some(other) = &highlight.entity
                && scene.find_entity(other, "highlight.entity")?.id != entity.id
            {
                return Err(
                    "Na vista uv, highlight destaca faces da própria peça (entity); deixe \
                     highlight.entity de fora"
                        .into(),
                );
            }
            let world = scene.world_matrix(&entity.id)?;
            let selection = highlight
                .select
                .resolve(&mesh, &Context::new(&entity.name, world))
                .map_err(|error| format!("highlight: {error}"))?;
            if selection.mode != Mode::Face {
                return Err("Na vista uv, highlight.select precisa ser de faces".into());
            }
            selection.ids
        }
    };
    let (size, texture) = uv_size(project, images, entity)?;
    let image = match texture_of(entity) {
        Some(id) => Some(pixels(images, id, &texture_name(project, id))?),
        None => None,
    };
    let sheet = uv_sheet::draw(
        &mesh,
        image.as_deref(),
        &SheetOptions {
            size,
            show,
            wire,
            scale,
            highlight,
        },
    )?;
    let png = sheet.image.to_png()?;
    let mut answer = json!({
        "entity": who(entity),
        "texture": texture,
        "size": sheet.texture_size,
        "width": sheet.image.width,
        "height": sheet.image.height,
        "scale": sheet.scale,
        "show": SHOWS[show as usize],
        "islands": sheet.islands,
        "overlaps": sheet.overlaps,
        "overlapping_faces": sheet.overlapping_faces,
        "highlighted": sheet.highlighted,
        "png_base64": encoding::base64(&png),
    });
    if let Some(shape) = shape {
        answer["from_shape"] = shape;
    }
    Ok(answer)
}
