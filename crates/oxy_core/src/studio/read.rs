//! What an agent reads of the Estúdio's work, exactly: a mesh and its components (or its whole
//! stored data), its UV islands, the pixels of a texture and the keys and poses of an animation.
//! The editor (live) and the MCP server (on files) answer with this one function, and both
//! write every float as the f32 it is, so a read value can be written back unchanged.
//!
//! `what` picks the read: `mesh`, `components`, `uv`, `texture` or `clip`; each takes its own
//! options ([`OPTIONS`]) and refuses the others.
use crate::{
    animation::{
        Clip, Interpolation,
        keys::seconds_text,
        pose::{self, pose_at},
        sample_clip,
    },
    command::{find_clip, find_texture},
    document::{Entity, Id, Project, Scene},
    geometry::{
        ComponentId, EditableMesh, Shading, pair,
        selection::{Mode, Selection},
        uv,
    },
    painting::{PaintImage, mask, palette},
    studio::{
        keys as studio_keys,
        mesh::{PLAIN_ATLAS, source},
        select::{Context, Spec, mode_name},
        texture::texture_of,
    },
    texture_cache::TextureCache,
};
use glam::{Mat3, Mat4, Vec3};
use serde_json::{Map, Value as Json, json};
use std::{
    collections::{HashMap, HashSet},
    ops::Deref,
    sync::Arc,
};

/// The reads, as `what` names them.
pub const WHATS: [&str; 5] = ["mesh", "components", "uv", "texture", "clip"];
/// The options every read takes: where it reads and what.
pub const COMMON: [&str; 4] = ["project", "scene", "what", "entity"];
/// The options of each read besides [`COMMON`].
pub const OPTIONS: [(&str, &[&str]); 5] = [
    ("mesh", &[]),
    (
        "components",
        &["select", "space", "data", "offset", "limit"],
    ),
    ("uv", &["select", "seams", "offset", "limit"]),
    (
        "texture",
        &[
            "texture", "at", "box", "top", "palette", "faces", "select", "offset", "limit",
        ],
    ),
    (
        "clip",
        &["clip", "times", "targets", "world", "offset", "limit"],
    ),
];
/// How many entries a page holds when `limit` is left out.
pub const PAGE: usize = 100;
/// How many pixels one read samples with `at`.
pub const MAX_SAMPLES: usize = 256;
/// How many instants one read poses with `times`.
pub const MAX_TIMES: usize = 32;
/// How many colours a box or a face lists by default, and at most.
pub const TOP: usize = 8;
pub const MAX_TOP: usize = 64;
/// How many overlapping pairs of faces a UV read lists; `overlaps_total` counts them all.
pub const MAX_OVERLAPS: usize = 256;
/// How many folded faces the mesh read lists by id; `counts.folded_faces` counts them all, and
/// the selection `{"folded": true}` takes them all.
pub const MAX_FOLDED_LISTED: usize = 64;

/// Which read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Mesh,
    Components,
    Uv,
    Texture,
    Clip,
}

/// Where component positions are given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Space {
    #[default]
    Local,
    World,
}

/// A read as an agent asks for it, checked before any project is opened.
#[derive(Clone, Debug)]
pub struct Query {
    pub what: What,
    pub entity: Option<String>,
    pub texture: Option<String>,
    pub select: Option<Spec>,
    pub space: Space,
    pub data: bool,
    pub offset: usize,
    pub limit: usize,
    pub at: Vec<[u32; 2]>,
    /// Inclusive pixel corners.
    pub region: Option<[[u32; 2]; 2]>,
    pub top: usize,
    pub palette: Option<usize>,
    pub faces: bool,
    /// uv: the seams listed, paged, in place of the islands or the corners.
    pub seams: bool,
    pub clip: Option<String>,
    pub times: Vec<f32>,
    pub targets: Vec<String>,
    pub world: bool,
}

/// An optional argument: absent and null give None.
fn arg<T: serde::de::DeserializeOwned>(args: &Json, key: &str) -> Result<Option<T>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(value) => serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|e| format!("{key} inválido: {e}")),
    }
}

impl Query {
    /// Reads the tool's arguments, refusing an option no read knows and one that belongs to
    /// another read; a null option counts as left out.
    pub fn parse(args: &Json) -> Result<Self, String> {
        let what = match args["what"].as_str() {
            Some("mesh") => What::Mesh,
            Some("components") => What::Components,
            Some("uv") => What::Uv,
            Some("texture") => What::Texture,
            Some("clip") => What::Clip,
            Some(other) => {
                return Err(format!(
                    "what inválido: `{other}`; use {}",
                    WHATS.join(", ")
                ));
            }
            None => return Err(format!("Informe what: {}", WHATS.join(", "))),
        };
        let name = WHATS[what as usize];
        let own = OPTIONS[what as usize].1;
        if let Some(map) = args.as_object() {
            // A null option is an absent one, as every parser below reads it: clients send the
            // options they leave unset as null.
            for (key, value) in map {
                let key = key.as_str();
                if value.is_null() || COMMON.contains(&key) || own.contains(&key) {
                    continue;
                }
                let takers: Vec<&str> = OPTIONS
                    .iter()
                    .filter(|(_, options)| options.contains(&key))
                    .map(|(what, _)| *what)
                    .collect();
                if !takers.is_empty() {
                    return Err(format!(
                        "{key} só vale com what {}; what {name} não o usa",
                        takers.join(" ou ")
                    ));
                }
                let known = COMMON.iter().chain(own).copied();
                let hint = crate::script::closest(key, known)
                    .map_or_else(String::new, |near| format!("; quis dizer {near}?"));
                return Err(format!(
                    "{key}: opção desconhecida do oxy_studio com what {name}{hint}"
                ));
            }
        }
        let text = |key: &str| -> Result<Option<String>, String> {
            match &args[key] {
                Json::Null => Ok(None),
                Json::String(text) if !text.trim().is_empty() => Ok(Some(text.clone())),
                _ => Err(format!("{key} precisa ser um texto: um ID ou um nome")),
            }
        };
        let select = match &args["select"] {
            Json::Null => None,
            value => Some(Spec::parse(value).map_err(|e| format!("select: {e}"))?),
        };
        if select.as_ref().is_some_and(|s| !s.reads().is_empty()) {
            return Err(
                "select: from só vale dentro de um lote do oxy_apply; aqui, diga os componentes \
                 de outra forma"
                    .into(),
            );
        }
        let space = match args["space"].as_str() {
            None if args["space"].is_null() => Space::Local,
            Some("local") => Space::Local,
            Some("world") => Space::World,
            _ => return Err("space inválido: use local ou world".into()),
        };
        let region = match &args["box"] {
            Json::Null => None,
            value => {
                let wrong = || {
                    "box precisa de {min: [x, y], max: [x, y]}, pixels inteiros, min até max \
                     incluídos"
                        .to_owned()
                };
                let corner = |key: &str| -> Result<[u32; 2], String> {
                    serde_json::from_value(value.get(key).cloned().unwrap_or(Json::Null))
                        .map_err(|_| wrong())
                };
                if value
                    .as_object()
                    .is_none_or(|map| map.keys().any(|key| key != "min" && key != "max"))
                {
                    return Err(wrong());
                }
                let (min, max) = (corner("min")?, corner("max")?);
                if min[0] > max[0] || min[1] > max[1] {
                    return Err(format!(
                        "box: min {min:?} passa de max {max:?}; min é o canto de cima à esquerda"
                    ));
                }
                Some([min, max])
            }
        };
        let at: Vec<[u32; 2]> = arg(args, "at")?.unwrap_or_default();
        if at.len() > MAX_SAMPLES {
            return Err(format!(
                "at lê até {MAX_SAMPLES} pixels por vez; recebeu {}",
                at.len()
            ));
        }
        let top: usize = arg(args, "top")?.unwrap_or(TOP);
        if !(1..=MAX_TOP).contains(&top) {
            return Err(format!("top vai de 1 a {MAX_TOP}; recebeu {top}"));
        }
        let palette: Option<usize> = arg(args, "palette")?;
        if let Some(count) = palette
            && !(1..=palette::MAX_COLORS).contains(&count)
        {
            return Err(format!(
                "palette vai de 1 a {} cores; recebeu {count}",
                palette::MAX_COLORS
            ));
        }
        let times: Vec<f32> = arg(args, "times")?.unwrap_or_default();
        if times.len() > MAX_TIMES {
            return Err(format!(
                "times pede até {MAX_TIMES} instantes por vez; recebeu {}",
                times.len()
            ));
        }
        if times.iter().any(|t| !t.is_finite()) {
            return Err("times precisa de números".into());
        }
        let query = Self {
            what,
            entity: text("entity")?,
            texture: text("texture")?,
            select,
            space,
            data: arg(args, "data")?.unwrap_or(false),
            offset: arg(args, "offset")?.unwrap_or(0),
            limit: arg(args, "limit")?.unwrap_or(PAGE),
            at,
            region,
            top,
            palette,
            faces: arg(args, "faces")?.unwrap_or(false),
            seams: arg(args, "seams")?.unwrap_or(false),
            clip: text("clip")?,
            times,
            targets: arg(args, "targets")?.unwrap_or_default(),
            world: arg(args, "world")?.unwrap_or(false),
        };
        match (what, &query.entity, &query.texture) {
            (What::Texture, Some(_), Some(_)) => {
                return Err("Informe entity ou texture, não os dois".into());
            }
            (What::Texture, None, None) => {
                return Err(
                    "Informe entity (o objeto cuja textura ler) ou texture (a textura, pelo ID \
                     ou pelo nome)"
                        .into(),
                );
            }
            (What::Texture, _, _) => {}
            (_, None, _) => {
                return Err(format!(
                    "Informe entity: o objeto, pelo ID ou pelo nome, cuja {} ler",
                    match what {
                        What::Clip => "animação",
                        _ => "malha",
                    }
                ));
            }
            _ => {}
        }
        if what == What::Texture {
            if query.faces && query.entity.is_none() {
                return Err(
                    "faces precisa de entity: as faces são de uma peça que mostra a textura".into(),
                );
            }
            if query.select.is_some() && !query.faces {
                return Err("select do texture só vale com faces: true".into());
            }
        }
        if what == What::Components && query.data && query.select.is_some() {
            return Err("data lê a malha inteira, como ela é guardada; tire select".into());
        }
        if what == What::Clip && query.clip.is_none() {
            return Err("Informe clip: a animação do objeto, pelo ID ou pelo nome".into());
        }
        Ok(query)
    }
}

/// Answers the read `args` asks for (see [`Query`]) of `project`, whose pixels `images` holds or
/// can read; `scene` (an ID or a name) is the scene read when `args` names none. `images` is left
/// as it is: an image it has not read yet is read into a copy of it.
pub fn answer(
    project: &Project,
    images: &TextureCache,
    scene: &str,
    args: &Json,
) -> Result<Json, String> {
    let query = Query::parse(args)?;
    let scene = project.find_scene(args["scene"].as_str().unwrap_or(scene), "scene")?;
    let entity = query
        .entity
        .as_deref()
        .map(|text| scene.find_entity(text, "entity"))
        .transpose()?;
    match (query.what, entity) {
        (What::Texture, _) => texture(project, images, scene, entity, &query),
        (_, None) => unreachable!("checked by Query::parse"),
        (What::Mesh, Some(e)) => mesh(project, images, scene, e),
        (What::Components, Some(e)) => components(scene, e, &query),
        (What::Uv, Some(e)) => uv_read(project, images, scene, e, &query),
        (What::Clip, Some(e)) => clip(scene, e, &query),
    }
}

/// The page `offset..offset + limit` of `items`, with `total` and, when more follow,
/// `next_offset` added to `into`. `limit: 0` reads the count alone: there is no next page.
fn page<T>(items: Vec<T>, query: &Query, into: &mut Map<String, Json>) -> Vec<T> {
    let total = items.len();
    let kept: Vec<T> = items
        .into_iter()
        .skip(query.offset)
        .take(query.limit)
        .collect();
    into.insert("total".into(), json!(total));
    let next = query.offset.saturating_add(kept.len());
    if next < total && query.limit > 0 {
        into.insert("next_offset".into(), json!(next));
    }
    kept
}

pub(crate) fn who(entity: &Entity) -> Json {
    json!({"id": entity.id, "name": entity.name})
}

/// The mesh of `entity` and, while it is still a ready-made shape, that shape's name: the mesh
/// is then the one converting it gives, with the component numbers a mesh_edit or a
/// convert_to_mesh will use.
/// It refuses what the edit commands refuse: an object with no shape of its own and a 2D shape.
pub(crate) fn piece_mesh(entity: &Entity) -> Result<(EditableMesh, Option<Json>), String> {
    if !entity.has_geometry() {
        return Err(format!(
            "{} não tem forma própria para ler a malha (é um grupo, uma câmera ou um elemento \
             de interface)",
            entity.name
        ));
    }
    crate::studio::shape::refuse_flat(entity)?;
    let mesh = source(entity).map_err(|error| format!("{}: {error}", entity.name))?;
    let shape = match (&entity.mesh, entity.primitive) {
        (None, Some(primitive)) => Some(serde_json::to_value(primitive).unwrap_or(Json::Null)),
        _ => None,
    };
    Ok((mesh, shape))
}

/// The start of an answer about `entity`'s mesh: who, and the shape it still is.
fn about(entity: &Entity, shape: Option<Json>) -> Map<String, Json> {
    let mut map = Map::new();
    map.insert("entity".into(), who(entity));
    if let Some(shape) = shape {
        map.insert("from_shape".into(), shape);
    }
    map
}

/// The pixels of an image: those `images` holds, or a copy read for this answer.
pub(crate) enum Pixels<'a> {
    Held(&'a PaintImage),
    Read(Arc<PaintImage>),
}
impl Deref for Pixels<'_> {
    type Target = PaintImage;
    fn deref(&self) -> &PaintImage {
        match self {
            Self::Held(image) => image,
            Self::Read(image) => image,
        }
    }
}

/// The pixels of the texture `id`, named `name`.
pub(crate) fn pixels<'a>(
    images: &'a TextureCache,
    id: &str,
    name: &str,
) -> Result<Pixels<'a>, String> {
    if let Some(image) = images.get(id) {
        return Ok(Pixels::Held(image));
    }
    let mut copy = images.clone();
    crate::studio::texture::read(&mut copy, id, name)?;
    copy.remove(id)
        .map(Pixels::Read)
        .ok_or_else(|| format!("Os pixels da textura {name} não estão disponíveis"))
}

pub(crate) fn texture_name(project: &Project, id: &str) -> String {
    project
        .asset(id)
        .map_or_else(|| "sem nome".to_owned(), |asset| asset.name.clone())
}

/// The texture `id` as answers name it, with its size, or why its pixels cannot be read.
fn texture_json(project: &Project, images: &TextureCache, id: &str) -> Json {
    let name = texture_name(project, id);
    let mut about = json!({"id": id, "name": name});
    if let Some(asset) = project.asset(id) {
        about["path"] = json!(asset.path);
    }
    match pixels(images, id, &name) {
        Ok(image) => about["size"] = json!([image.width, image.height]),
        Err(error) => about["error"] = json!(error),
    }
    about
}

fn shading_name(shading: Shading) -> &'static str {
    match shading {
        Shading::Flat => "flat",
        Shading::Smooth => "smooth",
    }
}

/// `what: "mesh"`: counts, boxes, shading and texture.
fn mesh(
    project: &Project,
    images: &TextureCache,
    scene: &Scene,
    entity: &Entity,
) -> Result<Json, String> {
    let (mesh, shape) = piece_mesh(entity)?;
    let data = mesh.data();
    let prepared = mesh.prepared();
    let mut answer = about(entity, shape);
    answer.insert(
        "counts".into(),
        json!({
            "vertices": data.vertices.len(),
            "edges": data.edges.len(),
            "faces": data.faces.len(),
            "corners": data.faces.iter().map(|f| f.corners.len()).sum::<usize>(),
            "triangles": prepared.triangles.len(),
            "folded_faces": prepared.folded.len(),
            "islands": uv::islands(&mesh).len(),
        }),
    );
    let folded = crate::studio::select::folded_faces(&mesh);
    if !folded.is_empty() {
        answer.insert(
            "folded_faces".into(),
            json!(&folded[..folded.len().min(MAX_FOLDED_LISTED)]),
        );
    }
    answer.insert("next_id".into(), json!(data.next_id));
    answer.insert("shading".into(), json!(shading_name(data.shading)));
    if let Some((min, max)) = prepared.bounds {
        answer.insert(
            "bounds".into(),
            json!({"min": min.to_array(), "max": max.to_array()}),
        );
    }
    let world = scene.world_matrix(&entity.id)?;
    let corners = data
        .vertices
        .iter()
        .map(|v| world.transform_point3(Vec3::from(v.position)));
    if let Some((min, max)) = corners.fold(None, |found: Option<(Vec3, Vec3)>, point| {
        Some(found.map_or((point, point), |(min, max)| {
            (min.min(point), max.max(point))
        }))
    }) {
        answer.insert(
            "world_bounds".into(),
            json!({"min": min.to_array(), "max": max.to_array()}),
        );
    }
    answer.insert(
        "texture".into(),
        texture_of(entity).map_or(Json::Null, |id| texture_json(project, images, id)),
    );
    Ok(Json::Object(answer))
}

/// How normals turn into the world with `world`: the cofactor matrix, as selections measure
/// them (see [`crate::studio::select`]).
fn normal_turn(world: Mat4) -> Mat3 {
    let linear = Mat3::from_mat4(world);
    let [c0, c1, c2] = [linear.x_axis, linear.y_axis, linear.z_axis];
    let cofactor = Mat3::from_cols(c1.cross(c2), c2.cross(c0), c0.cross(c1));
    if linear.determinant() < 0. {
        -cofactor
    } else {
        cofactor
    }
}

/// The area of each face of `mesh`, in the order of the piece, with its corners placed by
/// `place`.
fn face_areas(mesh: &EditableMesh, place: impl Fn(Vec3) -> Vec3) -> Vec<f32> {
    let prepared = mesh.prepared();
    let mut areas = vec![0f64; mesh.data().faces.len()];
    for triangle in &prepared.triangles {
        let [a, b, c] = mesh
            .triangle_points(triangle)
            .map(|point| place(point).as_dvec3());
        areas[prepared.faces[&triangle.face]] += (b - a).cross(c - a).length() * 0.5;
    }
    areas.into_iter().map(|area| area as f32).collect()
}

/// `what: "components"`: the components `select` names (every face by default), or with
/// `data` the mesh as it is stored, page by page.
fn components(scene: &Scene, entity: &Entity, query: &Query) -> Result<Json, String> {
    let (mesh, shape) = piece_mesh(entity)?;
    let mut answer = about(entity, shape);
    let data = mesh.data();
    if query.data {
        let mut lists = Map::new();
        let mut more = false;
        let mut totals = Map::new();
        for (key, items) in [
            ("vertices", json_list(&data.vertices)),
            ("edges", json_list(&data.edges)),
            ("faces", json_list(&data.faces)),
        ] {
            let mut about = Map::new();
            let kept = page(items, query, &mut about);
            more |= about.contains_key("next_offset");
            totals.insert(key.into(), about["total"].clone());
            lists.insert(key.into(), Json::Array(kept));
        }
        lists.insert("next_id".into(), json!(data.next_id));
        lists.insert("shading".into(), json!(data.shading));
        answer.insert("data".into(), Json::Object(lists));
        answer.insert("totals".into(), Json::Object(totals));
        if more {
            answer.insert(
                "next_offset".into(),
                json!(query.offset.saturating_add(query.limit)),
            );
        }
        return Ok(Json::Object(answer));
    }
    let world = scene.world_matrix(&entity.id)?;
    let selection = match &query.select {
        Some(spec) => spec.resolve(&mesh, &Context::new(&entity.name, world))?,
        None => Selection {
            mode: Mode::Face,
            ids: mesh.data().faces.iter().map(|f| f.id).collect(),
            through: false,
        },
    };
    let space = query.space;
    let place = |point: Vec3| match space {
        Space::Local => point,
        Space::World => world.transform_point3(point),
    };
    let turn = normal_turn(world);
    let prepared = mesh.prepared();
    let position = |id: ComponentId| mesh.position(id).unwrap_or_default();
    answer.insert("mode".into(), json!(mode_name(selection.mode)));
    answer.insert(
        "space".into(),
        json!(match space {
            Space::Local => "local",
            Space::World => "world",
        }),
    );
    let ids = page(selection.ids, query, &mut answer);
    let items: Vec<Json> = match selection.mode {
        Mode::Face => {
            let areas = face_areas(&mesh, place);
            ids.iter()
                .map(|&id| {
                    let index = prepared.faces[&id];
                    let face = &data.faces[index];
                    let vertices: Vec<ComponentId> =
                        face.corners.iter().map(|c| c.vertex).collect();
                    let edges: Vec<ComponentId> = (0..vertices.len())
                        .filter_map(|i| {
                            let ends = pair([vertices[i], vertices[(i + 1) % vertices.len()]]);
                            prepared.edge_pairs.get(&ends).map(|&e| data.edges[e].id)
                        })
                        .collect();
                    let local = prepared.face_normals[index];
                    let normal = match space {
                        Space::Local => local,
                        Space::World => (turn * local).try_normalize().unwrap_or(Vec3::ZERO),
                    };
                    let sum: Vec3 = vertices.iter().map(|&v| position(v)).sum();
                    let center = place(sum / vertices.len().max(1) as f32);
                    json!({
                        "id": id,
                        "vertices": vertices,
                        "edges": edges,
                        "normal": normal.to_array(),
                        "center": center.to_array(),
                        "area": areas[index],
                    })
                })
                .collect()
        }
        Mode::Edge => ids
            .iter()
            .map(|&id| {
                let index = prepared.edges[&id];
                let edge = &data.edges[index];
                let faces: Vec<ComponentId> = prepared.incident_faces[index]
                    .iter()
                    .map(|&(face, _)| data.faces[face].id)
                    .collect();
                let [a, b] = edge.vertices.map(|v| place(position(v)));
                json!({
                    "id": id,
                    "vertices": edge.vertices,
                    "faces": faces,
                    "length": a.distance(b),
                })
            })
            .collect(),
        _ => ids
            .iter()
            .map(|&id| json!({"id": id, "position": place(position(id)).to_array()}))
            .collect(),
    };
    let key = match selection.mode {
        Mode::Face => "faces",
        Mode::Edge => "edges",
        _ => "vertices",
    };
    answer.insert(key.into(), Json::Array(items));
    Ok(Json::Object(answer))
}

fn json_list<T: serde::Serialize>(items: &[T]) -> Vec<Json> {
    items
        .iter()
        .map(|item| serde_json::to_value(item).unwrap_or(Json::Null))
        .collect()
}

/// The size of the image the UVs of `entity` measure against: its texture's, or the atlas a
/// piece without one lays its faces out on.
pub(crate) fn uv_size(
    project: &Project,
    images: &TextureCache,
    entity: &Entity,
) -> Result<([u32; 2], Json), String> {
    match texture_of(entity) {
        Some(id) => {
            let image = pixels(images, id, &texture_name(project, id))?;
            Ok((
                [image.width, image.height],
                texture_json(project, images, id),
            ))
        }
        None => Ok((PLAIN_ATLAS, Json::Null)),
    }
}

/// The area each face of `mesh` takes on an image of `size`, in square pixels, in the order of
/// the piece.
fn image_areas(mesh: &EditableMesh, size: [u32; 2]) -> Vec<f64> {
    let prepared = mesh.prepared();
    let data = mesh.data();
    let scale = [f64::from(size[0]), f64::from(size[1])];
    let mut areas = vec![0f64; data.faces.len()];
    for triangle in &prepared.triangles {
        let index = prepared.faces[&triangle.face];
        let corners = &data.faces[index].corners;
        let [a, b, c] = triangle.corners.map(|i| {
            let uv = corners[i].uv;
            [f64::from(uv[0]) * scale[0], f64::from(uv[1]) * scale[1]]
        });
        let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        areas[index] += cross.abs() * 0.5;
    }
    areas
}

/// `what: "uv"`: the islands (or, with `select`, the corners of those faces), the faces that
/// lie on one another and the texel density, in pixels of the texture. `seams_total` counts the
/// edges two of those faces (every face without `select`) share where their UVs part; with
/// `seams`, they are what the page lists, in place of the islands or the corners.
fn uv_read(
    project: &Project,
    images: &TextureCache,
    scene: &Scene,
    entity: &Entity,
    query: &Query,
) -> Result<Json, String> {
    let (mesh, shape) = piece_mesh(entity)?;
    let world = scene.world_matrix(&entity.id)?;
    let (size, texture) = uv_size(project, images, entity)?;
    let mut answer = about(entity, shape);
    answer.insert("texture".into(), texture);
    answer.insert("size".into(), json!(size));
    let islands = uv::islands(&mesh);
    let all: Vec<ComponentId> = mesh.data().faces.iter().map(|f| f.id).collect();
    answer.insert(
        "texel_density".into(),
        json!(uv::texel_density(&mesh, &all, size)),
    );
    let overlaps = uv::overlapping_faces(&mesh, size)?;
    let mut overlapping: Vec<ComponentId> = Vec::new();
    let mut seen = HashSet::new();
    for overlap in &overlaps {
        overlapping.extend(overlap.faces.iter().copied().filter(|f| seen.insert(*f)));
    }
    let order: HashMap<ComponentId, usize> = all.iter().enumerate().map(|(i, &f)| (f, i)).collect();
    overlapping.sort_by_key(|face| order[face]);
    answer.insert("overlaps_total".into(), json!(overlaps.len()));
    answer.insert(
        "overlaps".into(),
        Json::Array(
            overlaps
                .iter()
                .take(MAX_OVERLAPS)
                .map(|o| json!({"faces": o.faces, "pixels": o.pixels}))
                .collect(),
        ),
    );
    answer.insert("overlapping_faces_total".into(), json!(overlapping.len()));
    overlapping.truncate(MAX_OVERLAPS);
    answer.insert("overlapping_faces".into(), json!(overlapping));
    answer.insert("islands_total".into(), json!(islands.len()));
    let selection = match &query.select {
        Some(spec) => {
            let selection = spec.resolve(&mesh, &Context::new(&entity.name, world))?;
            if selection.mode != Mode::Face {
                return Err(format!(
                    "select do uv precisa ser de faces; veio de {}",
                    match selection.mode {
                        Mode::Edge => "arestas",
                        _ => "vértices",
                    }
                ));
            }
            Some(selection)
        }
        None => None,
    };
    // The seams: edges two of the faces read share, where their UVs part.
    let seams = uv::seams(
        &mesh,
        selection.as_ref().map_or(&all, |selection| &selection.ids),
    );
    answer.insert("seams_total".into(), json!(seams.len()));
    if query.seams {
        let prepared = mesh.prepared();
        let data = mesh.data();
        let kept = page(seams, query, &mut answer);
        let items: Vec<Json> = kept
            .iter()
            .map(|edge| {
                let place = prepared.edges[edge];
                let faces: Vec<ComponentId> = prepared.incident_faces[place]
                    .iter()
                    .map(|(face, _)| data.faces[*face].id)
                    .collect();
                json!({"edge": edge, "vertices": data.edges[place].vertices, "faces": faces})
            })
            .collect();
        answer.insert("seams".into(), Json::Array(items));
        return Ok(Json::Object(answer));
    }
    let scale = |point: glam::Vec2| [point.x * size[0] as f32, point.y * size[1] as f32];
    let Some(selection) = selection else {
        let areas = image_areas(&mesh, size);
        let mut listed = Map::new();
        let kept = page(islands, query, &mut listed);
        let items: Vec<Json> = kept
            .iter()
            .map(|island| {
                let area: f64 = island.faces.iter().map(|f| areas[order[f]]).sum();
                json!({
                    "faces": island.faces,
                    "bounds_px": {"min": scale(island.bounds.min), "max": scale(island.bounds.max)},
                    "area": area as f32,
                    "texel_density": uv::texel_density(&mesh, &island.faces, size),
                })
            })
            .collect();
        answer.remove("islands_total");
        answer.extend(listed);
        answer.insert("islands".into(), Json::Array(items));
        return Ok(Json::Object(answer));
    };
    let island_of: HashMap<ComponentId, usize> = islands
        .iter()
        .enumerate()
        .flat_map(|(index, island)| island.faces.iter().map(move |&f| (f, index)))
        .collect();
    let ids = page(selection.ids, query, &mut answer);
    let items: Vec<Json> = ids
        .iter()
        .map(|&id| {
            let face = mesh.face(id).expect("resolved by the spec");
            let corners: Vec<Json> = face
                .corners
                .iter()
                .map(|c| {
                    json!({
                        "vertex": c.vertex,
                        "uv": c.uv,
                        "px": [c.uv[0] * size[0] as f32, c.uv[1] * size[1] as f32],
                    })
                })
                .collect();
            json!({"face": id, "island": island_of[&id], "corners": corners})
        })
        .collect();
    answer.insert("faces".into(), Json::Array(items));
    Ok(Json::Object(answer))
}

/// What a set of pixels holds: how many, their mean colour and their most used colours, the
/// most used first and, between two used as much, the lower in RGBA order.
fn stats(colors: impl Iterator<Item = [u8; 4]>, top: usize) -> Json {
    let mut uses: HashMap<[u8; 4], u64> = HashMap::new();
    let mut sum = [0u64; 4];
    let mut count = 0u64;
    for color in colors {
        *uses.entry(color).or_default() += 1;
        for (total, channel) in sum.iter_mut().zip(color) {
            *total += u64::from(channel);
        }
        count += 1;
    }
    if count == 0 {
        return json!({"pixels": 0});
    }
    let mean = sum.map(|total| ((total as f64 / count as f64).round()) as u8);
    let mut listed: Vec<([u8; 4], u64)> = uses.into_iter().collect();
    listed.sort_unstable_by(|(a, used_a), (b, used_b)| used_b.cmp(used_a).then(a.cmp(b)));
    let distinct = listed.len();
    let colors: Vec<Json> = listed
        .into_iter()
        .take(top)
        .map(|(color, used)| {
            json!({
                "color": palette::to_hex(color),
                "pixels": used,
                "coverage": (used as f64 / count as f64) as f32,
            })
        })
        .collect();
    json!({
        "pixels": count,
        "mean": palette::to_hex(mean),
        "distinct": distinct,
        "colors": colors,
    })
}

/// `what: "texture"`: the size of a texture and, as asked, pixels sampled, what a box of it
/// holds, a palette taken from it and the colour each face of a piece shows most; the whole
/// image's colours when nothing else is asked.
fn texture(
    project: &Project,
    images: &TextureCache,
    scene: &Scene,
    entity: Option<&Entity>,
    query: &Query,
) -> Result<Json, String> {
    let id: Id = match (entity, &query.texture) {
        (Some(entity), _) => texture_of(entity).cloned().ok_or_else(|| {
            format!(
                "{} não tem textura (o texture do oxy_apply com edit create dá uma a ela)",
                entity.name
            )
        })?,
        (None, Some(text)) => find_texture(project, text, "texture")?,
        (None, None) => unreachable!("checked by Query::parse"),
    };
    let name = texture_name(project, &id);
    let image = pixels(images, &id, &name)?;
    let [width, height] = [image.width, image.height];
    let mut answer = Map::new();
    if let Some(entity) = entity {
        answer.insert("entity".into(), who(entity));
    }
    answer.insert("texture".into(), texture_json(project, images, &id));
    answer.insert("size".into(), json!([width, height]));
    let inside = |[x, y]: [u32; 2], what: &str| {
        if x >= width || y >= height {
            Err(format!(
                "{what}: o pixel [{x}, {y}] fica fora da textura ({width}×{height})"
            ))
        } else {
            Ok(())
        }
    };
    let mut asked = false;
    if !query.at.is_empty() {
        asked = true;
        let mut samples = Vec::with_capacity(query.at.len());
        for &[x, y] in &query.at {
            inside([x, y], "at")?;
            samples.push(json!({"at": [x, y], "color": palette::to_hex(image.pixel(x, y))}));
        }
        answer.insert("samples".into(), Json::Array(samples));
    }
    if let Some([min, max]) = query.region {
        asked = true;
        inside(min, "box")?;
        inside(max, "box")?;
        let image = &image;
        let colors =
            (min[1]..=max[1]).flat_map(move |y| (min[0]..=max[0]).map(move |x| image.pixel(x, y)));
        let mut found = stats(colors, query.top);
        found["min"] = json!(min);
        found["max"] = json!(max);
        answer.insert("box".into(), found);
    }
    if let Some(count) = query.palette {
        asked = true;
        let colors = palette::from_image(&image, count)?;
        answer.insert(
            "palette".into(),
            json!(colors.into_iter().map(palette::to_hex).collect::<Vec<_>>()),
        );
    }
    if query.faces {
        asked = true;
        let entity = entity.expect("checked by Query::parse");
        let (mesh, shape) = piece_mesh(entity)?;
        if let Some(shape) = shape {
            answer.insert("from_shape".into(), shape);
        }
        let ids = match &query.select {
            Some(spec) => {
                let world = scene.world_matrix(&entity.id)?;
                let selection = spec.resolve(&mesh, &Context::new(&entity.name, world))?;
                if selection.mode != Mode::Face {
                    return Err("select do texture precisa ser de faces".into());
                }
                selection.ids
            }
            None => mesh.data().faces.iter().map(|f| f.id).collect(),
        };
        let mut listed = Map::new();
        let ids = page(ids, query, &mut listed);
        let wanted: HashSet<ComponentId> = ids.iter().copied().collect();
        let runs: HashMap<ComponentId, Vec<mask::Run>> = mask::face_runs(&mesh, [width, height])?
            .into_iter()
            .filter(|(face, _)| wanted.contains(face))
            .collect();
        let image = &image;
        let items: Vec<Json> = ids
            .iter()
            .map(|id| {
                let colors = runs.get(id).into_iter().flatten().flat_map(move |run| {
                    (run.first..=run.last).map(move |x| image.pixel(x, run.y))
                });
                let mut found = stats(colors, query.top);
                found["face"] = json!(id);
                if let Some(first) = found["colors"].get(0).cloned() {
                    found["color"] = first["color"].clone();
                    found["coverage"] = first["coverage"].clone();
                }
                found
            })
            .collect();
        listed.insert("items".into(), Json::Array(items));
        answer.insert("faces".into(), Json::Object(listed));
    }
    if !asked {
        let colors = image
            .pixels
            .chunks_exact(4)
            .map(|p| [p[0], p[1], p[2], p[3]]);
        answer.insert("image".into(), stats(colors, query.top));
    }
    Ok(Json::Object(answer))
}

fn interpolation_name(interpolation: Interpolation) -> &'static str {
    match interpolation {
        Interpolation::Linear => "linear",
        Interpolation::Hold => "hold",
        Interpolation::Smooth => "smooth",
    }
}

fn transform_json(transform: &crate::document::Transform) -> Map<String, Json> {
    let mut map = Map::new();
    map.insert("position".into(), json!(transform.position));
    map.insert("rotation".into(), json!(transform.rotation));
    map.insert(
        "rotation_degrees".into(),
        json!(transform.rotation.map(f32::to_degrees)),
    );
    map.insert("scale".into(), json!(transform.scale));
    map
}

/// `what: "clip"`: an animation of `owner`: its keys as stored, the poses it gives at `times`
/// and the turns that play the short way.
fn clip(scene: &Scene, owner: &Entity, query: &Query) -> Result<Json, String> {
    let index = find_clip(
        owner,
        query.clip.as_deref().expect("checked by Query::parse"),
    )?;
    let clip: &Clip = &owner.clips[index];
    let mut answer = Map::new();
    answer.insert("entity".into(), who(owner));
    answer.insert(
        "clip".into(),
        json!({"id": clip.id, "name": clip.name, "duration": clip.duration,
               "looping": clip.looping, "play_on_start": clip.play_on_start}),
    );
    let name = |id: &str| scene.entity(id).map(|e| e.name.clone());
    let keys: Vec<Json> = clip
        .tracks
        .iter()
        .flat_map(|track| {
            track.keyframes.iter().map(move |key| {
                let mut entry = Map::new();
                entry.insert("target".into(), json!(track.target));
                entry.insert("name".into(), json!(name(&track.target)));
                entry.insert("time".into(), json!(key.time));
                entry.insert(
                    "interpolation".into(),
                    json!(interpolation_name(key.interpolation)),
                );
                entry.extend(transform_json(&key.transform));
                Json::Object(entry)
            })
        })
        .collect();
    let mut listed = Map::new();
    let keys = page(keys, query, &mut listed);
    listed.insert("items".into(), Json::Array(keys));
    answer.insert("keys".into(), Json::Object(listed));
    answer.insert(
        "events".into(),
        Json::Array(
            clip.events
                .iter()
                .map(|e| json!({"time": e.time, "name": e.name}))
                .collect(),
        ),
    );
    let scope = scene.descendants(&owner.id);
    let turns: Vec<Json> = clip
        .tracks
        .iter()
        .filter(|track| scope.contains(&track.target))
        .filter_map(|track| {
            let turns = pose::long_turns(track);
            (!turns.is_empty()).then(|| {
                json!({"target": track.target, "name": name(&track.target),
                       "turns": turns.into_iter().map(|(a, b)| [a, b]).collect::<Vec<_>>()})
            })
        })
        .collect();
    answer.insert("long_turns".into(), Json::Array(turns));
    if !query.times.is_empty() {
        let pieces: Vec<Id> = if query.targets.is_empty() {
            studio_keys::pose_pieces(scene, clip, &owner.id, &[])
        } else {
            query
                .targets
                .iter()
                .map(|given| studio_keys::piece(scene, &owner.id, given))
                .collect::<Result<_, _>>()?
        };
        let mut poses = Vec::with_capacity(query.times.len());
        for &time in &query.times {
            if !(0.0..=clip.duration).contains(&time) {
                return Err(format!(
                    "times: {} s fica fora da animação {} (de 0 a {} s)",
                    seconds_text(time),
                    clip.name,
                    seconds_text(clip.duration)
                ));
            }
            let pose = pose_at(scene, clip, &pieces, time);
            let posed = query.world.then(|| {
                let mut posed = scene.clone();
                sample_clip(&mut posed, clip, time);
                posed
            });
            let mut items = Vec::with_capacity(pose.pieces.len());
            for piece in pose.pieces {
                let mut entry = Map::new();
                entry.insert("target".into(), json!(piece.target));
                entry.insert("name".into(), json!(piece.name));
                entry.extend(transform_json(&piece.transform));
                if let Some(posed) = &posed {
                    let pivot = posed
                        .entity(&piece.target)
                        .map_or(Vec3::ZERO, |e| Vec3::from(e.transform.pivot));
                    let world = posed.world_matrix(&piece.target)?;
                    entry.insert(
                        "world_position".into(),
                        json!(world.transform_point3(pivot).to_array()),
                    );
                }
                items.push(Json::Object(entry));
            }
            poses.push(json!({"time": time, "pieces": items}));
        }
        answer.insert("poses".into(), Json::Array(poses));
    }
    Ok(Json::Object(answer))
}
