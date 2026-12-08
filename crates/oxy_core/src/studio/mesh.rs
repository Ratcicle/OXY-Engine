//! Editable meshes as the Estúdio changes them, for the editor and the agents alike: the mesh a
//! piece is edited from, the atlas room its new faces get (and the texture twice as large when
//! they do not fit), the mesh put back on the piece, and the edits an agent names as data
//! ([`MeshEdit`]), each one the very core call the Estúdio makes.
use crate::{
    document::{Asset, AssetKind, Entity, Id, Project, new_id},
    geometry::{
        ComponentId, EditableMesh, Shading, atlas, bevel,
        cuts::{self, Point, Segment},
        dissolve, duplicate, edit as edits, inset,
        merge::{self, Target},
        mirror::{self, Axis},
        operations::{self, Output},
        primitives,
        proportional::{self, Falloff, Field, Motion, Reach},
        selection::{Mode, Selection},
        solidify,
    },
    painting::PaintImage,
    persistence,
    texture_cache::TextureCache,
};
use glam::{Mat4, Vec3};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value as Json, json};
use std::{collections::HashMap, path::Path, time::Duration};

/// The atlas a piece without a texture lays its new faces out on, as if it had one this size.
pub const PLAIN_ATLAS: [u32; 2] = [512, 512];
/// The colour of the pixels a grown atlas adds, as the Estúdio's Criar textura paints.
const GROWN_BLANK: [u8; 4] = [235, 231, 218, 255];
/// The largest side a texture may have before growing: twice it is [`atlas::MAX_SIDE`].
const MAX_GROWN_FROM: u32 = atlas::MAX_SIDE / 2;
/// What the name of a grown copy of a texture ends with.
pub const GROWN_SUFFIX: &str = "— atlas ampliado";
/// How long an agent's bevel may run before it is refused: it runs where the editor draws.
pub const BEVEL_LIMIT: Duration = Duration::from_secs(2);
/// How many knife segments one edit takes.
pub const MAX_KNIFE_SEGMENTS: usize = 256;

/// The editable mesh `entity` is edited from: its own, or the one its ready-made shape converts
/// to (see [`primitives::convert`]); the entity is left as it is.
pub fn source(entity: &Entity) -> Result<EditableMesh, String> {
    if let Some(mesh) = &entity.mesh {
        return Ok(mesh.clone());
    }
    let mut candidate = entity.clone();
    primitives::convert(&mut candidate)?;
    candidate
        .mesh
        .ok_or_else(|| format!("{} não tem malha própria.", entity.name))
}

/// Puts `mesh` on `entity`, which shows `texture`: a ready-made shape becomes an editable mesh,
/// its size being in the mesh.
pub fn set_piece_mesh(entity: &mut Entity, mesh: EditableMesh, texture: Option<Id>) {
    entity.mesh = Some(mesh);
    entity.primitive = None;
    entity.primitive_parameters = None;
    entity.dimensions = [1.; 3];
    entity.material.texture = texture;
}

/// A mesh whose new faces have their room in the atlas.
#[derive(Clone, Debug)]
pub struct Fitted {
    pub mesh: EditableMesh,
    /// Whether the room is on a texture twice as large in each direction: the old UVs were
    /// halved, and the pixels go to (0, 0) of an image made with [`expand_image`].
    pub grown: bool,
}

/// Why new faces got no room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FitError {
    /// They fit only on the piece's texture grown to twice its size, which was not allowed.
    NeedsGrowth(String),
    /// They fit on neither.
    Refused(String),
}
impl FitError {
    pub fn message(&self) -> &str {
        match self {
            Self::NeedsGrowth(message) | Self::Refused(message) => message,
        }
    }
}

/// Gives the new faces of `output` their room in the atlas of a piece painted on a texture of
/// `texture` pixels (none: no texture, laid out as on [`PLAIN_ATLAS`]): on the image as it is
/// when they fit, else on one twice as large, which a piece without a texture always may use
/// and a painted one only when `grow` allows (the caller makes that image, [`expand_image`]).
pub fn fit_new_faces(
    output: &Output,
    texture: Option<[u32; 2]>,
    grow: bool,
) -> Result<Fitted, FitError> {
    let size = texture.unwrap_or(PLAIN_ATLAS);
    let at = |expansion| atlas::allocate(&output.mesh, &output.new_faces, size, expansion);
    let tight = match at(1) {
        Ok(allocation) => {
            return Ok(Fitted {
                mesh: allocation.mesh,
                grown: false,
            });
        }
        Err(error) => error,
    };
    if output.new_faces.is_empty() {
        return Err(FitError::Refused(tight));
    }
    match at(2) {
        Ok(allocation) if texture.is_none() => Ok(Fitted {
            mesh: allocation.mesh,
            grown: false,
        }),
        Ok(allocation) if grow => Ok(Fitted {
            mesh: allocation.mesh,
            grown: true,
        }),
        Ok(_) => Err(FitError::NeedsGrowth(tight)),
        Err(error) => Err(FitError::Refused(error)),
    }
}

/// `source` twice as large in each direction, its pixels at (0, 0) as they were and the last
/// row and column repeated once beyond them, so the halved UVs sample what they sampled.
pub fn expand_image(source: &PaintImage) -> Result<PaintImage, String> {
    if source.width > MAX_GROWN_FROM || source.height > MAX_GROWN_FROM {
        return Err(format!(
            "A ampliação excederia o limite de {} pixels.",
            atlas::MAX_SIDE
        ));
    }
    let mut image = PaintImage::new(source.width * 2, source.height * 2, GROWN_BLANK)?;
    let stride = source.width as usize * 4;
    for y in 0..source.height as usize {
        image.pixels[y * stride * 2..y * stride * 2 + stride]
            .copy_from_slice(&source.pixels[y * stride..y * stride + stride]);
        let last = source.pixel(source.width - 1, y as u32);
        image.set_pixel(source.width, y as u32, last);
    }
    for x in 0..=source.width {
        image.set_pixel(
            x,
            source.height,
            source.pixel(x.min(source.width - 1), source.height - 1),
        );
    }
    Ok(image)
}

/// Adds `image`, the grown copy of the texture `original`, to the project as a new texture
/// named after it ("Pele — atlas ampliado") and to `images`, under `reuse` when given (the
/// editor's preview keeps one ID while it is shown), else a new ID. Its file is made at the
/// next save, in the project's folder `root`.
pub fn adopt_texture(
    project: &mut Project,
    images: &mut TextureCache,
    root: Option<&Path>,
    original: &str,
    image: PaintImage,
    reuse: Option<Id>,
) -> Id {
    let id = reuse.unwrap_or_else(new_id);
    let base = project
        .asset(original)
        .map_or("Pintura", |a| a.name.as_str());
    let (name, path) = persistence::new_asset_file(
        project,
        root,
        &id,
        &format!("{base} {GROWN_SUFFIX}"),
        AssetKind::Texture,
    );
    project.assets.push(Asset {
        id: id.clone(),
        name,
        path,
        kind: AssetKind::Texture,
        model: None,
    });
    images.insert(id.clone(), image);
    id
}

/// The mirror of the core, which is across the plane through the local origin, across the plane
/// through `pivot` on that axis: the pivot is the point of the piece the person sees and moves.
pub fn mirror_about(
    mesh: &EditableMesh,
    axis: Axis,
    weld: bool,
    pivot: f32,
) -> Result<Output, String> {
    if pivot == 0. {
        return mirror::apply(mesh, axis, weld);
    }
    let i = axis as usize;
    let shifted = shifted(mesh, axis, pivot)?;
    let mut output = mirror::apply(&shifted, axis, weld)?;
    let mut data = output.mesh.data().clone();
    for vertex in &mut data.vertices {
        match (shifted.position(vertex.id), mesh.position(vertex.id)) {
            // A vertex the mirror left alone goes back to the very number it had.
            (Some(before), Some(original)) if before[i] == vertex.position[i] => {
                vertex.position[i] = original[i];
            }
            _ => vertex.position[i] += pivot,
        }
    }
    output.mesh = EditableMesh::new(data)?;
    Ok(output)
}

/// `mesh` with the plane through `pivot` on `axis` brought to the origin, where the core mirrors.
fn shifted(mesh: &EditableMesh, axis: Axis, pivot: f32) -> Result<EditableMesh, String> {
    let mut shifted = mesh.data().clone();
    for vertex in &mut shifted.vertices {
        vertex.position[axis as usize] -= pivot;
    }
    EditableMesh::new(shifted)
}

/// Whether `mesh` crosses the plane through `pivot` on `axis`, as [`mirror_about`] sees it: a
/// weld there is refused (see [`mirror::crosses`]). The Estúdio's card and an agent's `mirror`
/// without `weld` start with the weld off on such a piece, since a new shape is centred on its
/// pivot.
pub fn mirror_crosses(mesh: &EditableMesh, axis: Axis, pivot: f32) -> bool {
    if pivot == 0. {
        return mirror::crosses(mesh, axis);
    }
    shifted(mesh, axis, pivot).is_ok_and(|shifted| mirror::crosses(&shifted, axis))
}

/// Why a weld is refused when the plane given by the origin or by a coordinate (`about`) crosses
/// the piece; through the pivot it is [`mirror::CROSSES`], which tells to move the pivot.
pub const MIRROR_CROSSES_ABOUT: &str = "Com a solda ligada, a peça precisa ficar de um lado só do \
    plano do espelho, e o plano nessa posição a atravessa: há vértices dos dois lados. Escolha em \
    `about` a coordenada da borda onde as metades se encontram, corte a peça no plano e apague um \
    dos lados, ou desligue a solda.";

/// What a mirror asked for without `weld` tells when it left the weld off.
pub const MIRROR_NOT_WELDED: &str = "A peça atravessa o plano do espelho: a cópia saiu sem solda, \
    como uma casca separada";

/// What the vertices welded by a merge come to: "8 vértices mesclados em 5".
pub fn merge_summary(total: usize, removed: usize) -> String {
    if removed == 0 {
        "Nenhum vértice mais perto de outro que a distância; nada mudou".to_owned()
    } else {
        format!(
            "{total} vértices mesclados em {}",
            total.saturating_sub(removed)
        )
    }
}

/// A bevel's refusal as an agent reads it: the editor's message, then the selected edge or
/// vertex that stopped it, by number, with the vertex it would reach and the width that keeps
/// clear of that one. The Estúdio's card shows the message alone.
pub fn located_bevel(refusal: bevel::Refusal, mode: Mode) -> String {
    let Some(component) = refusal.component else {
        return refusal.message;
    };
    let mut text = format!(
        "{} Quem bloqueia é {} {component} da seleção",
        refusal.message,
        if mode == Mode::Vertex {
            "o vértice"
        } else {
            "a aresta"
        }
    );
    let named = |ids: &[ComponentId]| {
        ids.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let kind = if mode == Mode::Vertex {
        ("do vértice", "dos vértices")
    } else {
        ("da aresta", "das arestas")
    };
    // The clip's widest width is 45 % of the shortest edge at the corners it rounds.
    if let Some((edge, length)) = refusal.shortest {
        let length = significant(length).replace('.', ",");
        if mode == Mode::Edge && edge == component {
            text.push_str(&format!(
                ", que mede {length} unidade(s) e é a mais curta junto dela: a largura vai até \
                 45% dela"
            ));
        } else {
            let (limited, of) = if mode == Mode::Vertex {
                ("limitado", "dele")
            } else {
                ("limitada", "dela")
            };
            text.push_str(&format!(
                ", {limited} pela aresta {edge}, a mais curta junto {of}, que mede {length} \
                 unidade(s): a largura vai até 45% dela"
            ));
        }
    }
    match (refusal.reached, refusal.reached_from.as_slice()) {
        (Some(vertex), _) => text.push_str(&format!(", que alcançaria o vértice {vertex}")),
        (None, []) => {}
        (None, [one]) => text.push_str(&format!(
            ", que alcançaria um vértice que o arredondamento {} {one} cria",
            kind.0
        )),
        (None, many) => text.push_str(&format!(
            ", que alcançaria um vértice que o arredondamento {} {} cria",
            kind.1,
            named(many)
        )),
    }
    // A width the bevel checked to pass needs no warning; the clip's is an estimate.
    // `clears` is written by `bevel::below`; the person reads the decimal comma.
    match (
        refusal.clears.as_deref().map(|w| w.replace('.', ",")),
        refusal.fits,
    ) {
        (Some(width), Some(_)) => text.push_str(&format!(
            "; para não alcançá-lo, a largura vai até cerca de {width}."
        )),
        (Some(width), None) => text.push_str(&format!(
            "; para não alcançá-lo, a largura vai até cerca de {width} (outras quinas ainda podem \
             limitar)."
        )),
        (None, _) => text.push('.'),
    }
    text
}

/// A length with four decimals, or more below a thousandth, so that four digits show.
fn significant(length: f32) -> String {
    let decimals = if length > 0. && length < 1e-3 {
        (3. - length.log10().floor()) as usize
    } else {
        4
    };
    format!("{length:.decimals$}")
}

/// How many cuts of a loop cut its note gives one by one; more are told by the first, the last
/// and the step between them.
const LISTED_CUTS: u32 = 8;

/// Where the cuts of a loop cut from `edge` of `mesh` cross it, as an agent reads it: a part of
/// the edge from its first vertex to its second (as oxy_studio lists them), by
/// [`cuts::loop_cut_factor`]. None when the edge is not there.
pub fn loop_cut_note(
    mesh: &EditableMesh,
    edge: ComponentId,
    count: u32,
    slide: f32,
) -> Option<String> {
    let [from, to] = mesh.edge(edge)?.vertices;
    let percent = |part: f32| {
        let text = format!("{:.2}", part * 100.);
        let text = text.trim_end_matches('0').trim_end_matches('.');
        format!("{}%", text.replace('.', ","))
    };
    let at = |i: u32| percent(cuts::loop_cut_factor(i, count, slide));
    let path = format!("do caminho do vértice {from} ao vértice {to}");
    Some(match count {
        1 => format!("O corte cruza a aresta {edge} a {} {path}", at(0)),
        _ if count <= LISTED_CUTS => {
            let all: Vec<String> = (0..count).map(at).collect();
            let (last, first) = all.split_last().expect("two cuts or more");
            format!(
                "Os {count} cortes cruzam a aresta {edge} a {} e {last} {path}",
                first.join(", ")
            )
        }
        _ => format!(
            "Os {count} cortes cruzam a aresta {edge} de {} a {} {path}, um a cada {}",
            at(0),
            at(count - 1),
            percent(1. / (count + 1) as f32)
        ),
    })
}

/// The note an agent reads for a rounded edge that ends in a step, from
/// [`bevel::apply_with_steps`] (the same steps as [`bevel::plan`]): which
/// edge, at which vertex, why, and what makes the rounding go on.
pub fn step_note(step: &bevel::Step) -> String {
    let why = match step.why {
        bevel::StepWhy::NearlyStraight => "a vizinha segue quase reta".to_owned(),
        bevel::StepWhy::TurnsIn => "a vizinha volta para dentro".to_owned(),
        bevel::StepWhy::SlideTooLong(edge) => format!("o deslize não cabe na aresta {edge}"),
    };
    format!(
        "A aresta {} termina em degrau no vértice {}, porque {why}; para um arredondamento \
         contínuo, selecione também as arestas seguintes da curva.",
        step.edge, step.vertex
    )
}

// ---------------------------------------------------------------------------------------------
// The edits as an agent names them.

/// Where an edit measures: in the mesh, before the object's transform, or in the scene.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Space {
    #[default]
    Local,
    World,
}

/// An axis as an agent writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisName {
    X,
    Y,
    Z,
}
impl AxisName {
    pub fn axis(self) -> Axis {
        match self {
            Self::X => Axis::X,
            Self::Y => Axis::Y,
            Self::Z => Axis::Z,
        }
    }
    fn unit(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Y => Vec3::Y,
            Self::Z => Vec3::Z,
        }
    }
}

/// Where an extrusion goes: along the faces' normal, along an axis or along a vector.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Direction {
    #[default]
    Normal,
    Axis(AxisName),
    /// Normalized when used: `distance` is the length.
    Vector([f32; 3]),
}
impl Serialize for Direction {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Normal => json!("normal"),
            Self::Axis(axis) => json!(axis),
            Self::Vector(vector) => json!(vector),
        }
        .serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for Direction {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Json::deserialize(deserializer)?;
        let refused = || {
            serde::de::Error::custom(format!(
                "direction é \"normal\", \"x\", \"y\", \"z\" ou [x, y, z]; veio {value}"
            ))
        };
        match &value {
            Json::String(text) => match text.as_str() {
                "normal" => Ok(Self::Normal),
                "x" => Ok(Self::Axis(AxisName::X)),
                "y" => Ok(Self::Axis(AxisName::Y)),
                "z" => Ok(Self::Axis(AxisName::Z)),
                _ => Err(refused()),
            },
            Json::Array(_) => vector(&value).map(Self::Vector).ok_or_else(refused),
            _ => Err(refused()),
        }
    }
}

/// Three finite numbers.
fn vector(value: &Json) -> Option<[f32; 3]> {
    let items = value.as_array().filter(|items| items.len() == 3)?;
    let mut out = [0.; 3];
    for (slot, item) in out.iter_mut().zip(items) {
        *slot = item.as_f64().filter(|n| n.is_finite())? as f32;
    }
    Some(out)
}

/// The point a transform turns and scales about.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum About {
    /// The middle of the selected vertices (the mean of their positions), as the gizmo.
    #[default]
    Selection,
    /// The object's pivot.
    Pivot,
    /// The origin of the transform's space.
    Origin,
    /// A point, in the transform's space.
    Point([f32; 3]),
}
impl Serialize for About {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Selection => json!("selection"),
            Self::Pivot => json!("pivot"),
            Self::Origin => json!("origin"),
            Self::Point(point) => json!(point),
        }
        .serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for About {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Json::deserialize(deserializer)?;
        let refused = || {
            serde::de::Error::custom(format!(
                "about é \"selection\", \"pivot\", \"origin\" ou [x, y, z]; veio {value}"
            ))
        };
        match &value {
            Json::String(text) => match text.as_str() {
                "selection" => Ok(Self::Selection),
                "pivot" => Ok(Self::Pivot),
                "origin" => Ok(Self::Origin),
                _ => Err(refused()),
            },
            Json::Array(_) => vector(&value).map(Self::Point).ok_or_else(refused),
            _ => Err(refused()),
        }
    }
}

/// Where the plane of a mirror goes through, on its axis, in the mesh.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MirrorAbout {
    /// The object's pivot, as the Estúdio's Espelhar geometria.
    #[default]
    Pivot,
    /// The mesh's origin.
    Origin,
    /// That coordinate.
    At(f32),
}
impl Serialize for MirrorAbout {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Pivot => json!("pivot"),
            Self::Origin => json!("origin"),
            Self::At(at) => json!(at),
        }
        .serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for MirrorAbout {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Json::deserialize(deserializer)?;
        match &value {
            Json::String(text) if text == "pivot" => Ok(Self::Pivot),
            Json::String(text) if text == "origin" => Ok(Self::Origin),
            Json::Number(n) if n.as_f64().is_some_and(f64::is_finite) => {
                Ok(Self::At(n.as_f64().unwrap_or_default() as f32))
            }
            _ => Err(serde::de::Error::custom(format!(
                "about é \"pivot\", \"origin\" ou um número; veio {value}"
            ))),
        }
    }
}

/// Where a merge welds the vertices to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeAt {
    #[default]
    Center,
    First,
    Last,
}

/// How the share of a proportional motion falls off, as an agent writes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FalloffName {
    #[default]
    Smooth,
    Round,
    Sharp,
}
impl FalloffName {
    pub fn falloff(self) -> Falloff {
        match self {
            Self::Smooth => Falloff::Smooth,
            Self::Round => Falloff::Round,
            Self::Sharp => Falloff::Sharp,
        }
    }
}

/// The edição proporcional of a transform.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProportionalSpec {
    /// World metres, [`proportional::MIN_RADIUS`] to [`proportional::MAX_RADIUS`].
    pub radius: f32,
    #[serde(default)]
    pub falloff: FalloffName,
    #[serde(default)]
    pub connected: bool,
}

/// One end of a knife segment: `factor` of the way along `edge`, from its first vertex.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnifePoint {
    pub edge: ComponentId,
    pub factor: f32,
}

/// A knife segment across `face`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnifeSegment {
    pub face: ComponentId,
    pub from: KnifePoint,
    pub to: KnifePoint,
}

/// Where the piece `separate_piece` makes goes in the hierarchy (see
/// [`crate::pieces::Place`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PiecePlace {
    /// Beside the original, under the same parent.
    #[default]
    Loose,
    /// Under the original, as the Estúdio does for the root of a model open on its own.
    Inside,
}
impl PiecePlace {
    pub fn place(self) -> crate::pieces::Place {
        match self {
            Self::Loose => crate::pieces::Place::Beside,
            Self::Inside => crate::pieces::Place::Inside,
        }
    }
}

/// Lighting of a mesh, as an agent writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShadingName {
    Flat,
    Smooth,
}

fn yes() -> bool {
    true
}
fn one() -> u32 {
    1
}

/// One edit of a mesh, as `mesh_edit` takes it (`type` tells which). Each one is the core call
/// the Estúdio's tool of that name makes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum MeshEdit {
    /// Extrudir: faces, edges or vertices pulled `distance` along `direction`; faces each along
    /// their own normal with `per_face`.
    Extrude {
        distance: f32,
        #[serde(default)]
        direction: Direction,
        #[serde(default)]
        space: Space,
        #[serde(default)]
        per_face: bool,
    },
    /// Borda interna: a frame inside the faces, the inner part `size` percent of them, pushed
    /// `depth` along the normal (each face along its own with `individual`).
    Inset {
        size: f32,
        #[serde(default)]
        depth: f32,
        #[serde(default)]
        individual: bool,
    },
    /// Arredondar: edges or vertices, `segments` 1 to 16.
    Bevel {
        width: f32,
        #[serde(default = "one")]
        segments: u32,
    },
    /// Corte em loop: `count` cuts across the strip of quads through `edge`, slid by `slide`
    /// (-1 to 1).
    LoopCut {
        edge: ComponentId,
        #[serde(default = "one")]
        count: u32,
        #[serde(default)]
        slide: f32,
    },
    /// Bisturi.
    Knife {
        segments: Vec<KnifeSegment>,
    },
    /// Mesclar vértices.
    Merge {
        #[serde(default)]
        at: MergeAt,
    },
    /// Mesclar por distância: of the selection, or of the whole mesh without one.
    MergeByDistance {
        distance: f32,
    },
    Dissolve,
    /// Duplicar faces.
    Duplicate,
    /// Excluir; faces keep their edges unless `keep_edges` is false.
    Delete {
        #[serde(default = "yes")]
        keep_edges: bool,
    },
    /// Inverter orientação.
    Flip,
    /// Criar face/aresta.
    Create,
    Triangulate,
    SwapDiagonal,
    /// Espelhar geometria: the whole mesh, across the plane through `about` on `axis`. Without
    /// `weld`, the halves are welded only when the mesh does not cross the plane; asked for on
    /// one that does, the weld is refused.
    Mirror {
        axis: AxisName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weld: Option<bool>,
        #[serde(default)]
        about: MirrorAbout,
    },
    /// Dar espessura: of the selected faces, or of the whole mesh without a selection.
    Solidify {
        thickness: f32,
    },
    /// Mover, Girar and Escalar componentes, in that order: scale, rotate (Euler XYZ degrees),
    /// then move, about `about`, in `space`; with `proportional`, the vertices around go along.
    Transform {
        #[serde(default, rename = "move", skip_serializing_if = "Option::is_none")]
        offset: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotate: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<[f32; 3]>,
        #[serde(default)]
        about: About,
        #[serde(default)]
        space: Space,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proportional: Option<ProportionalSpec>,
    },
    /// Sombreamento: of the whole mesh.
    SetShading {
        shading: ShadingName,
    },
}

/// Whether an edit reads a selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    /// It needs one.
    Selection,
    /// Without one it takes the whole mesh.
    Optional,
    /// It names its components itself, or takes the whole mesh.
    Nothing,
}

impl MeshEdit {
    /// The `type` as written in JSON.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Extrude { .. } => "extrude",
            Self::Inset { .. } => "inset",
            Self::Bevel { .. } => "bevel",
            Self::LoopCut { .. } => "loop_cut",
            Self::Knife { .. } => "knife",
            Self::Merge { .. } => "merge",
            Self::MergeByDistance { .. } => "merge_by_distance",
            Self::Dissolve => "dissolve",
            Self::Duplicate => "duplicate",
            Self::Delete { .. } => "delete",
            Self::Flip => "flip",
            Self::Create => "create",
            Self::Triangulate => "triangulate",
            Self::SwapDiagonal => "swap_diagonal",
            Self::Mirror { .. } => "mirror",
            Self::Solidify { .. } => "solidify",
            Self::Transform { .. } => "transform",
            Self::SetShading { .. } => "set_shading",
        }
    }
    /// Refuses a selection the edit does not read, or none for one that needs it.
    pub fn check_select(&self, given: bool) -> Result<(), String> {
        let kind = self.name();
        match (self.reads(), given) {
            (Reads::Selection, false) => Err(format!(
                "mesh_edit {kind} precisa de select: os componentes que vai mudar"
            )),
            (Reads::Nothing, true) => Err(format!(
                "mesh_edit {kind} não usa select: {}",
                match self {
                    Self::LoopCut { .. } => "a aresta vem em edit.edge",
                    Self::Knife { .. } => "as faces e arestas vêm em edit.segments",
                    _ => "vale para a malha inteira",
                }
            )),
            _ => Ok(()),
        }
    }
    pub fn reads(&self) -> Reads {
        match self {
            Self::MergeByDistance { .. } | Self::Solidify { .. } => Reads::Optional,
            Self::LoopCut { .. } | Self::Knife { .. } | Self::Mirror { .. } => Reads::Nothing,
            Self::SetShading { .. } => Reads::Nothing,
            _ => Reads::Selection,
        }
    }
}

/// The piece an edit works on, besides its mesh.
#[derive(Clone, Copy, Debug)]
pub struct Piece<'a> {
    /// As messages name it.
    pub name: &'a str,
    /// Its world matrix, for `space: "world"`.
    pub world: Mat4,
    /// Its pivot, in the mesh.
    pub pivot: Vec3,
}

/// What an edit made.
pub struct Edited {
    /// The mesh, its selection (Object mode for none) and the faces that need atlas room.
    pub output: Output,
    pub notes: Vec<String>,
}

/// The middle of the vertices of `selection`, as the gizmo places itself.
pub fn selection_center(mesh: &EditableMesh, selection: &Selection) -> Vec3 {
    let vertices = selection.vertices(mesh);
    vertices
        .iter()
        .filter_map(|id| mesh.position(*id))
        .sum::<Vec3>()
        / vertices.len().max(1) as f32
}

/// The whole mesh, as Object mode gives it to the core.
fn whole() -> Selection {
    Selection {
        mode: Mode::Object,
        ids: Vec::new(),
        through: false,
    }
}

/// The world matrix of `piece`, when it can be inverted.
fn invertible(piece: &Piece) -> Result<Mat4, String> {
    let world = piece.world;
    if world.is_finite() && world.determinant().abs() > 1e-8 {
        Ok(world)
    } else {
        Err(format!(
            "A transformação de {} não pode ser invertida: use space \"local\"",
            piece.name
        ))
    }
}

/// The normal of the selected faces together (their normals summed), or of one face.
fn faces_normal(mesh: &EditableMesh, faces: &[ComponentId]) -> Vec3 {
    let prepared = mesh.prepared();
    let n = faces
        .iter()
        .filter_map(|id| prepared.faces.get(id))
        .map(|&i| prepared.face_normals[i])
        .sum::<Vec3>();
    if n.length_squared() > 1e-10 {
        n.normalize()
    } else {
        Vec3::Y
    }
}

/// The local displacement of an extrusion of `distance` along `direction` in `space`, for
/// `faces` (their normal), as the Estúdio's card computes it.
fn displacement(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    distance: f32,
    direction: Direction,
    space: Space,
    piece: &Piece,
) -> Result<Vec3, String> {
    if !distance.is_finite() {
        return Err("distance precisa ser um número".into());
    }
    match direction {
        Direction::Normal => inset::normal_delta(
            faces_normal(mesh, faces),
            if space == Space::World {
                invertible(piece)?
            } else {
                piece.world
            },
            distance,
            space == Space::World,
        ),
        Direction::Axis(_) | Direction::Vector(_) => {
            let axis = match direction {
                Direction::Axis(axis) => axis.unit(),
                Direction::Vector(v) => Vec3::from(v)
                    .try_normalize()
                    .ok_or("direction [x, y, z] precisa de um vetor diferente de zero")?,
                Direction::Normal => unreachable!(),
            };
            Ok(match space {
                Space::Local => axis * distance,
                Space::World => invertible(piece)?
                    .inverse()
                    .transform_vector3(axis * distance),
            })
        }
    }
}

/// Applies `edit` to `mesh`, the mesh of `piece`, on `selection` (see [`MeshEdit::reads`]):
/// each edit is the core call the Estúdio makes, with the values its card would hold.
pub fn edit(
    mesh: &EditableMesh,
    selection: Option<&Selection>,
    edit: &MeshEdit,
    piece: &Piece,
) -> Result<Edited, String> {
    edit.check_select(selection.is_some())?;
    let selection = selection.cloned().unwrap_or_else(whole);
    let faces_only = |what: &str| {
        if selection.mode == Mode::Face {
            Ok(())
        } else {
            Err(format!("{what} pede faces: use select com mode \"face\""))
        }
    };
    let mut notes = Vec::new();
    // Edits that answer a mesh alone keep what is left of the selection.
    let kept = |mesh: EditableMesh, selection: &Selection| {
        let mut left = selection.clone();
        left.sanitize(&mesh);
        Output {
            mesh,
            selection: left,
            new_faces: Vec::new(),
        }
    };
    let output = match edit {
        MeshEdit::Extrude {
            distance,
            direction,
            space,
            per_face,
        } => {
            if selection.mode != Mode::Face {
                if *per_face {
                    return Err("per_face vale só para faces".into());
                }
                if *direction == Direction::Normal {
                    return Err(
                        "Extrudir arestas ou vértices pede direction \"x\", \"y\", \"z\" ou \
                         [x, y, z]: só as faces têm normal"
                            .into(),
                    );
                }
                let delta = displacement(mesh, &[], *distance, *direction, *space, piece)?;
                operations::extrude(mesh, &selection, delta, false)?
            } else if *per_face {
                let mut directions = HashMap::new();
                for &face in &selection.ids {
                    let delta = displacement(mesh, &[face], *distance, *direction, *space, piece)?;
                    directions.insert(face, delta);
                }
                inset::apply_directions(mesh, &selection, 100., &directions, true)?
            } else {
                let delta =
                    displacement(mesh, &selection.ids, *distance, *direction, *space, piece)?;
                inset::apply(mesh, &selection, 100., delta, false)?
            }
        }
        MeshEdit::Inset {
            size,
            depth,
            individual,
        } => {
            faces_only("inset")?;
            if !depth.is_finite() {
                return Err("depth precisa ser um número".into());
            }
            if *individual {
                let mut directions = HashMap::new();
                for &face in &selection.ids {
                    let delta = if *depth == 0. {
                        Vec3::ZERO
                    } else {
                        displacement(
                            mesh,
                            &[face],
                            *depth,
                            Direction::Normal,
                            Space::Local,
                            piece,
                        )?
                    };
                    directions.insert(face, delta);
                }
                inset::apply_directions(mesh, &selection, *size, &directions, true)?
            } else {
                let delta = if *depth == 0. {
                    Vec3::ZERO
                } else {
                    displacement(
                        mesh,
                        &selection.ids,
                        *depth,
                        Direction::Normal,
                        Space::Local,
                        piece,
                    )?
                };
                inset::apply(mesh, &selection, *size, delta, false)?
            }
        }
        MeshEdit::Bevel { width, segments } => {
            // The steps come from the bevel's own analysis: the notes never search for the
            // widest width, so BEVEL_LIMIT bounds the whole edit.
            let (output, steps) =
                bevel::apply_with_steps(mesh, &selection, *width, *segments, Some(BEVEL_LIMIT))
                    .map_err(|refusal| located_bevel(refusal, selection.mode))?;
            notes.extend(steps.iter().map(step_note));
            output
        }
        MeshEdit::LoopCut { edge, count, slide } => {
            // The Estúdio's message asks to point at an edge; an agent named one by number.
            super::select::present(mesh, Mode::Edge, *edge, piece.name)?;
            let cut = cuts::loop_cut(mesh, *edge, *count, *slide)?;
            notes = cut.notes;
            notes.extend(loop_cut_note(mesh, *edge, *count, *slide));
            cut.output
        }
        MeshEdit::Knife { segments } => {
            if segments.is_empty() {
                return Err("knife precisa de pelo menos um segmento".into());
            }
            if segments.len() > MAX_KNIFE_SEGMENTS {
                return Err(format!(
                    "knife aceita até {MAX_KNIFE_SEGMENTS} segmentos por edição"
                ));
            }
            for (i, s) in segments.iter().enumerate() {
                let named = [
                    (Mode::Face, s.face),
                    (Mode::Edge, s.from.edge),
                    (Mode::Edge, s.to.edge),
                ];
                for (mode, id) in named {
                    super::select::present(mesh, mode, id, piece.name)
                        .map_err(|e| format!("{e} (segmento {i} do knife)"))?;
                }
            }
            let segments: Vec<Segment> = segments
                .iter()
                .map(|s| Segment {
                    face: s.face,
                    from: Point {
                        edge: s.from.edge,
                        factor: s.from.factor,
                    },
                    to: Point {
                        edge: s.to.edge,
                        factor: s.to.factor,
                    },
                })
                .collect();
            let cut = cuts::knife(mesh, &segments)?;
            notes = cut.notes;
            cut.output
        }
        MeshEdit::Merge { at } => {
            let total = selection.vertices(mesh).len();
            let target = match at {
                MergeAt::Center => Target::Center,
                MergeAt::First => Target::First,
                MergeAt::Last => Target::Last,
            };
            let welded = merge::apply(mesh, &selection, target)?;
            notes.push(merge_summary(total, welded.removed));
            welded.output
        }
        MeshEdit::MergeByDistance { distance } => {
            let total = if selection.mode == Mode::Object {
                mesh.data().vertices.len()
            } else {
                selection.vertices(mesh).len()
            };
            let welded = merge::by_distance(mesh, &selection, *distance)?;
            notes.push(merge_summary(total, welded.removed));
            welded.output
        }
        MeshEdit::Dissolve => dissolve::apply(mesh, &selection)?,
        MeshEdit::Duplicate => duplicate::apply(mesh, &selection)?,
        MeshEdit::Delete { keep_edges } => Output {
            mesh: edits::delete(mesh, &selection, *keep_edges)?,
            selection: whole(),
            new_faces: Vec::new(),
        },
        MeshEdit::Flip => operations::flip(mesh, &selection)?,
        MeshEdit::Create => operations::create(mesh, &selection)?,
        MeshEdit::Triangulate => kept(edits::triangulate(mesh, &selection)?, &selection),
        MeshEdit::SwapDiagonal => kept(edits::swap_diagonal(mesh, &selection)?, &selection),
        MeshEdit::Mirror { axis, weld, about } => {
            let at = match about {
                MirrorAbout::Pivot => piece.pivot[axis.axis() as usize],
                MirrorAbout::Origin => 0.,
                MirrorAbout::At(at) => *at,
            };
            // Not asked for, the weld is for the piece that stays on one side of the plane: a
            // new shape is centred on its pivot, and the weld across the plane is refused.
            let weld = weld.unwrap_or_else(|| {
                let crosses = mirror_crosses(mesh, axis.axis(), at);
                if crosses {
                    notes.push(MIRROR_NOT_WELDED.to_owned());
                }
                !crosses
            });
            // Moving the pivot does nothing to a plane given by the origin or a number: the
            // refusal names `about` instead (the same check the core's refusal makes).
            if weld && *about != MirrorAbout::Pivot && mirror_crosses(mesh, axis.axis(), at) {
                return Err(MIRROR_CROSSES_ABOUT.to_owned());
            }
            mirror_about(mesh, axis.axis(), weld, at)?
        }
        MeshEdit::Solidify { thickness } => solidify::apply(mesh, &selection, *thickness)?,
        MeshEdit::Transform {
            offset,
            rotate,
            scale,
            about,
            space,
            proportional,
        } => {
            let (moved, taken) = transform(
                mesh,
                &selection,
                [*scale, *rotate, *offset],
                *about,
                *space,
                proportional.as_ref(),
                piece,
            )?;
            if let Some(taken) = taken {
                notes.push(match taken {
                    0 => "A edição proporcional não alcançou nenhum vértice além dos \
                          selecionados"
                        .to_owned(),
                    1 => "A edição proporcional levou junto 1 vértice além dos selecionados"
                        .to_owned(),
                    n => format!(
                        "A edição proporcional levou junto {n} vértices além dos selecionados"
                    ),
                });
            }
            kept(moved, &selection)
        }
        MeshEdit::SetShading { shading } => {
            let shading = match shading {
                ShadingName::Flat => Shading::Flat,
                ShadingName::Smooth => Shading::Smooth,
            };
            Output {
                mesh: mesh.with_shading(shading)?,
                selection: whole(),
                new_faces: Vec::new(),
            }
        }
    };
    Ok(Edited { output, notes })
}

/// Scales, then rotates, then moves the selection, each motion as one gesture of the gizmo
/// (with the edição proporcional, the weights measured again on the mesh the last one left).
/// Answers the mesh and, with the edição proporcional, the most vertices one motion took along
/// besides the selection.
fn transform(
    mesh: &EditableMesh,
    selection: &Selection,
    [scale, rotate, offset]: [Option<[f32; 3]>; 3],
    about: About,
    space: Space,
    reach: Option<&ProportionalSpec>,
    piece: &Piece,
) -> Result<(EditableMesh, Option<usize>), String> {
    if scale.is_none() && rotate.is_none() && offset.is_none() {
        return Err("transform precisa de move, rotate ou scale".into());
    }
    for (name, value) in [("move", offset), ("rotate", rotate), ("scale", scale)] {
        if value.is_some_and(|v| v.iter().any(|n| !n.is_finite())) {
            return Err(format!("{name} precisa de três números"));
        }
    }
    let world = match space {
        Space::Local => Mat4::IDENTITY,
        Space::World => invertible(piece)?,
    };
    let local = match about {
        About::Selection => selection_center(mesh, selection),
        About::Pivot => piece.pivot,
        About::Origin | About::Point(_) => Vec3::ZERO,
    };
    let center = match (about, space) {
        (About::Point(point), _) => Vec3::from(point),
        (About::Origin, _) => Vec3::ZERO,
        (_, Space::Local) => local,
        (_, Space::World) => world.transform_point3(local),
    };
    let reach = match reach {
        Some(spec) => {
            let reach = Reach {
                radius: spec.radius,
                falloff: spec.falloff.falloff(),
                connected: spec.connected,
            };
            reach.validate()?;
            Some(reach)
        }
        None => None,
    };
    let motions = [
        scale.map(|factor| Motion::Scale {
            center,
            factor: Vec3::from(factor),
        }),
        rotate.map(|degrees| Motion::Rotate {
            center,
            degrees: Vec3::from(degrees),
        }),
        offset.map(|offset| Motion::Move(Vec3::from(offset))),
    ];
    let mut current = mesh.clone();
    let mut taken = reach.map(|_| 0);
    for motion in motions.into_iter().flatten() {
        current = match reach {
            Some(reach) => {
                let field = Field::new(&current, piece.world);
                let weights = proportional::weights(&current, &field, selection, reach, None)?;
                taken = taken.map(|most: usize| most.max(weights.affected()));
                proportional::transform(&current, &weights, motion, world)?
            }
            None => {
                let delta = motion.at(1.);
                let delta = if space == Space::World {
                    world.inverse() * delta * world
                } else {
                    delta
                };
                edits::transform(&current, selection, delta)?
            }
        };
    }
    Ok((current, taken))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Primitive;

    fn cube() -> EditableMesh {
        primitives::generate(Primitive::Cube, 8, Default::default()).unwrap()
    }

    #[test]
    fn expanded_atlas_keeps_pixel_centers_and_clamped_edges() {
        let mut image = PaintImage::new(32, 32, [0, 0, 0, 255]).unwrap();
        for y in 0..32 {
            for x in 0..32 {
                image.set_pixel(x, y, [x as u8, y as u8, 100, 255]);
            }
        }
        let expanded = expand_image(&image).unwrap();
        for y in 0..=32 {
            for x in 0..=32 {
                let uv = [x as f32 / 32., y as f32 / 32.];
                assert_eq!(image.sample_uv(uv), expanded.sample_uv(uv.map(|v| v * 0.5)));
            }
        }
        assert_eq!(
            PaintImage::from_png(&expanded.to_png().unwrap()).unwrap(),
            expanded
        );
    }

    #[test]
    fn the_mirror_plane_goes_through_the_pivot() {
        let mesh = cube();
        let position = |mesh: &EditableMesh, id: u32| mesh.position(id).unwrap();
        // The pivot at the origin is the mirror of the core.
        let plain = mirror_about(&mesh, Axis::X, false, 0.).unwrap();
        assert_eq!(plain.mesh.data().vertices.len(), 16);
        // Away from the piece the copy lands on the other side of the pivot.
        let away = mirror_about(&mesh, Axis::X, false, 2.).unwrap();
        for vertex in &away.mesh.data().vertices {
            let x = vertex.position[0];
            match mesh.position(vertex.id) {
                // The piece itself does not move by a rounding.
                Some(original) => assert_eq!(Vec3::from(vertex.position), original),
                None => assert!((3.5..=4.5).contains(&x), "{x}"),
            }
        }
        // On the +X side of the cube the weld makes one closed box, twice as long.
        let welded = mirror_about(&mesh, Axis::X, true, 0.5).unwrap();
        let data = welded.mesh.data();
        assert_eq!((data.vertices.len(), data.faces.len()), (12, 10));
        for vertex in &mesh.data().vertices {
            assert_eq!(
                position(&welded.mesh, vertex.id),
                position(&mesh, vertex.id)
            );
        }
        let (min, max) = welded.mesh.prepared().bounds.unwrap();
        assert_eq!((min.x, max.x), (-0.5, 1.5));
        assert_eq!((min.y, max.y, min.z, max.z), (-0.5, 0.5, -0.5, 0.5));
        // Whether the piece crosses the plane is asked of the same plane: through the pivot of a
        // new shape it does, and there the weld is refused; on its border or away it does not.
        for (pivot, crosses) in [
            (0., true),
            (0.25, true),
            (0.5, false),
            (-0.5, false),
            (2., false),
        ] {
            assert_eq!(mirror_crosses(&mesh, Axis::X, pivot), crosses, "{pivot}");
            assert_eq!(
                mirror_about(&mesh, Axis::X, true, pivot).err().as_deref(),
                crosses.then_some(mirror::CROSSES),
                "{pivot}"
            );
        }
        // A plane lying on the mirror has no other side to go to; off the pivot it has.
        let plane = primitives::generate(Primitive::Plane, 8, Default::default()).unwrap();
        let refused = mirror_about(&plane, Axis::Y, true, 0.).err().unwrap();
        assert!(refused.contains("solda"), "{refused}");
        let lifted = mirror_about(&plane, Axis::Y, true, 0.25).unwrap();
        assert_eq!(lifted.mesh.data().faces.len(), plane.data().faces.len() * 2);
        assert_eq!(lifted.mesh.prepared().bounds.unwrap().1.y, 0.5);
    }

    #[test]
    fn new_faces_grow_the_atlas_only_when_they_must_and_may() {
        let mesh = cube();
        let prepared = mesh.prepared();
        let face = mesh.data().faces[prepared
            .face_normals
            .iter()
            .position(|n| n.y > 0.9)
            .unwrap()]
        .id;
        let selection = Selection {
            mode: Mode::Face,
            ids: vec![face],
            through: false,
        };
        let output = inset::apply(&mesh, &selection, 70., Vec3::Y * 0.2, false).unwrap();
        assert!(!output.new_faces.is_empty());
        // A texture the cube's own UVs fill, but twice as large has room: it grows only when
        // allowed, and a piece without a texture always may.
        let at = |side: u32, expansion| {
            atlas::allocate(&output.mesh, &output.new_faces, [side; 2], expansion)
        };
        let side = [16, 32, 64, 128, 256, 512]
            .into_iter()
            .find(|&side| at(side, 1).is_err() && at(side, 2).is_ok())
            .expect("a texture that has to grow");
        let refused = fit_new_faces(&output, Some([side; 2]), false).unwrap_err();
        assert!(matches!(refused, FitError::NeedsGrowth(_)), "{refused:?}");
        let grown = fit_new_faces(&output, Some([side; 2]), true).unwrap();
        assert!(grown.grown);
        assert_eq!(grown.mesh.data(), at(side, 2).unwrap().mesh.data());
        assert!(!fit_new_faces(&output, None, false).unwrap().grown);
        // Too full even twice as large: refused either way.
        if let Some(small) = [8, 16].into_iter().find(|&side| at(side, 2).is_err()) {
            let refused = fit_new_faces(&output, Some([small; 2]), true).unwrap_err();
            assert!(matches!(refused, FitError::Refused(_)), "{refused:?}");
        }
        // Nothing new: the mesh as it is.
        let plain = operations::flip(&mesh, &selection).unwrap();
        let fitted = fit_new_faces(&plain, Some([16, 16]), false).unwrap();
        assert!(!fitted.grown);
        assert_eq!(fitted.mesh.data(), plain.mesh.data());
    }
}
