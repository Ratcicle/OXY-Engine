//! How an agent names the components of a mesh: one spec, read from JSON with errors in
//! Portuguese, for the commands that edit a mesh, the reads and the screenshot highlight.
//!
//! A spec has exactly one form, an optional `mode` ("face", "edge" or "vertex") and an
//! optional `through` (the selection reaches hidden components, as the editor's "selecionar
//! através"):
//!
//! - `{"mode":"face","ids":[3,7]}`: those components, in that order;
//! - `{"mode":"face","all":true}`: every component of the mode, in document order;
//! - `{"mode":"face","where":{"normal":[0,1,0],"within":15,"box":{"min":[..],"max":[..]},
//!   "space":"local"}}`: the components whose middle lies in `box` (a face's middle is the mean
//!   of its corners, an edge's its midpoint, a vertex is its own) and, with `normal`, that face
//!   it within `within` degrees (1° when left out): a face by its own normal, an edge or a
//!   vertex by lying on such a face; measured in the mesh (`local`, the default) or in the scene
//!   (`world`);
//! - `{"folded":true}`: the faces whose corners leave their plane, which the mesh bends along a
//!   diagonal, in document order;
//! - `{"loop":12}` and `{"ring":12}`: the edge loop and the edge ring through edge 12;
//! - `{"face_loop":{"face":4,"edge":9}}`: the strip of quads crossing side 9 of face 4;
//! - `{"mode":"face","linked":[4]}`: every component of the pieces those ones touch;
//! - `{"vertex_pairs":[[1,2],[2,3]]}`: the edges that join those vertices;
//! - `{"from":3}`: what command 3 of the same batch left selected, on the same object;
//! - `{"any":[spec, …]}`: the union of the specs, which share one mode, in order; its `mode`
//!   covers the specs that name none, and its specs number at most [`MAX_JOINED`], counted
//!   across every level.
//!
//! The loop, ring and pair forms are edges and `face_loop` and `folded` are faces, so those need
//! no mode.
use crate::geometry::{
    ComponentId, EditableMesh, pair,
    selection::{self, Mode, Selection},
};
use glam::{Mat3, Mat4, Vec3};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value as Json, json};
use std::collections::HashSet;

/// How far a face's normal may turn from `where.normal` when `within` is left out, in degrees.
pub const DEFAULT_WITHIN: f32 = 1.;
/// The fields a spec may have.
pub const KEYS: [&str; 13] = [
    "mode",
    "ids",
    "all",
    "where",
    "loop",
    "ring",
    "face_loop",
    "linked",
    "vertex_pairs",
    "folded",
    "from",
    "any",
    "through",
];
/// The forms; a spec has exactly one.
pub const FORMS: [&str; 11] = [
    "ids",
    "all",
    "where",
    "loop",
    "ring",
    "face_loop",
    "linked",
    "vertex_pairs",
    "folded",
    "from",
    "any",
];
/// The modes a spec names, as agents write them.
pub const MODES: [&str; 3] = ["face", "edge", "vertex"];
/// How far outside `where.box` a middle may lie and still count: the f32 noise of a value set by
/// hand on a box face.
const BOX_SLACK: f32 = 1e-5;
/// Slack on `within`, in degrees, for the noise of a normal computed from f32 positions.
const ANGLE_SLACK: f32 = 1e-3;
/// How deep `any` may nest.
const MAX_DEPTH: usize = 8;
/// How many specs the `any`s of one spec may join, counted across every level: each one costs
/// up to a pass over the mesh.
pub const MAX_JOINED: usize = 64;
const EXAMPLE: &str = r#"{"mode":"face","ids":[3,7]}"#;

/// Components of a mesh, as an agent names them.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    /// Never [`Mode::Object`]. None only where the form leaves it to what it reads (`from`, and
    /// `any` of `from`s).
    pub mode: Option<Mode>,
    pub form: Form,
    /// None takes what the form reads: `from` that command's, `any` true when one of its specs
    /// is; false otherwise.
    pub through: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    Ids(Vec<ComponentId>),
    All,
    Where(Filter),
    Loop(ComponentId),
    Ring(ComponentId),
    FaceLoop {
        face: ComponentId,
        edge: ComponentId,
    },
    Linked(Vec<ComponentId>),
    VertexPairs(Vec<[ComponentId; 2]>),
    /// The faces the mesh bends along a diagonal, their corners out of one plane.
    Folded,
    /// The index of an earlier command of the batch.
    From(usize),
    Any(Vec<Spec>),
}

/// The test of `where`; at least one of `normal` and `bounds`.
#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    /// One unit long.
    pub normal: Option<Vec3>,
    /// Degrees, 0 to 180.
    pub within: f32,
    /// Min and max corners, min ≤ max on every axis.
    pub bounds: Option<[Vec3; 2]>,
    pub space: Space,
}

/// Where `where` measures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Space {
    /// In the mesh, before the object's transform.
    #[default]
    Local,
    /// In the scene, through the object and its parents.
    World,
}

/// What resolving a spec needs besides the mesh.
#[derive(Clone, Copy, Debug)]
pub struct Context<'a> {
    /// The object the mesh belongs to, as errors name it.
    pub owner: &'a str,
    /// The object's world matrix, for `space: "world"`.
    pub world: Mat4,
    /// Inside a batch, the commands before this one; none outside a batch, where `from` is
    /// refused.
    pub batch: Option<Batch<'a>>,
}

/// The commands of a batch before the one resolving a spec.
#[derive(Clone, Copy, Debug)]
pub struct Batch<'a> {
    /// The id of the object the mesh belongs to: `from` only reads selections of this object.
    pub piece: &'a str,
    /// What each earlier command left selected, by index.
    pub earlier: &'a [Option<Earlier<'a>>],
}

/// What an earlier command of the batch left selected, and on which object.
#[derive(Clone, Copy, Debug)]
pub struct Earlier<'a> {
    /// The id of the object whose mesh the selection names (component ids are per mesh).
    pub piece: &'a str,
    /// That object's name, as errors give it.
    pub owner: &'a str,
    pub selection: &'a Selection,
}

impl<'a> Context<'a> {
    /// Outside a batch: a read or a screenshot.
    pub fn new(owner: &'a str, world: Mat4) -> Self {
        Self {
            owner,
            world,
            batch: None,
        }
    }
    /// Inside a batch, on the object `piece` (named `owner`), after the commands that left
    /// `earlier`.
    pub fn in_batch(
        owner: &'a str,
        piece: &'a str,
        world: Mat4,
        earlier: &'a [Option<Earlier<'a>>],
    ) -> Self {
        Self {
            owner,
            world,
            batch: Some(Batch { piece, earlier }),
        }
    }
}

impl Spec {
    /// Reads a spec as an agent writes it.
    pub fn parse(value: &Json) -> Result<Self, String> {
        parse(value, 0, None, &mut 0)
    }

    /// The spec as an agent writes it, each field in its own form: what [`Spec::parse`] reads
    /// back as this spec.
    pub fn to_json(&self) -> Json {
        let mut map = Map::new();
        if let Some(mode) = self.mode {
            map.insert("mode".into(), json!(mode_name(mode)));
        }
        let (key, value) = match &self.form {
            Form::Ids(ids) => ("ids", json!(ids)),
            Form::All => ("all", json!(true)),
            Form::Where(filter) => {
                let mut test = Map::new();
                if let Some(normal) = filter.normal {
                    test.insert("normal".into(), json!(normal.to_array()));
                    test.insert("within".into(), json!(filter.within));
                }
                if let Some([min, max]) = filter.bounds {
                    test.insert(
                        "box".into(),
                        json!({"min": min.to_array(), "max": max.to_array()}),
                    );
                }
                let space = match filter.space {
                    Space::Local => "local",
                    Space::World => "world",
                };
                test.insert("space".into(), json!(space));
                ("where", Json::Object(test))
            }
            Form::Loop(edge) => ("loop", json!(edge)),
            Form::Ring(edge) => ("ring", json!(edge)),
            Form::FaceLoop { face, edge } => ("face_loop", json!({"face": face, "edge": edge})),
            Form::Linked(ids) => ("linked", json!(ids)),
            Form::VertexPairs(pairs) => ("vertex_pairs", json!(pairs)),
            Form::Folded => ("folded", json!(true)),
            Form::From(index) => ("from", json!(index)),
            Form::Any(specs) => (
                "any",
                Json::Array(specs.iter().map(Self::to_json).collect()),
            ),
        };
        map.insert(key.into(), value);
        if let Some(through) = self.through {
            map.insert("through".into(), json!(through));
        }
        Json::Object(map)
    }

    /// The commands of the batch this spec reads, by index.
    pub fn reads(&self) -> Vec<usize> {
        match &self.form {
            Form::From(index) => vec![*index],
            Form::Any(specs) => specs.iter().flat_map(Self::reads).collect(),
            _ => vec![],
        }
    }

    /// The components of `mesh` the spec names: never empty, never repeated, each one in the
    /// mesh, in the order the form gives.
    pub fn resolve(&self, mesh: &EditableMesh, context: &Context) -> Result<Selection, String> {
        let selection = self.gather(mesh, context)?;
        if selection.ids.is_empty() && self.form == Form::Folded {
            return Err(format!(
                "A malha de {} não tem faces dobradas: todas têm os cantos num plano só",
                context.owner
            ));
        }
        if selection.ids.is_empty() {
            let (_, none, ..) = nouns(selection.mode);
            return Err(format!(
                "A seleção não pegou {none} da malha de {}",
                context.owner
            ));
        }
        Ok(selection)
    }

    /// [`Spec::resolve`], empty allowed, as `any` takes its specs.
    fn gather(&self, mesh: &EditableMesh, context: &Context) -> Result<Selection, String> {
        let owner = context.owner;
        let mode = self.mode.unwrap_or(Mode::Face);
        let (ids, inherited) = match &self.form {
            Form::Ids(ids) => {
                for &id in ids {
                    present(mesh, mode, id, owner)?;
                }
                (unique(ids.iter().copied()), false)
            }
            Form::All => (
                Selection {
                    mode,
                    ..Default::default()
                }
                .available(mesh),
                false,
            ),
            Form::Where(filter) => (matching(mesh, mode, filter, context.world), false),
            Form::Loop(edge) => {
                present(mesh, Mode::Edge, *edge, owner)?;
                (selection::edge_loop(mesh, *edge), false)
            }
            Form::Ring(edge) => {
                present(mesh, Mode::Edge, *edge, owner)?;
                (selection::edge_ring(mesh, *edge), false)
            }
            Form::FaceLoop { face, edge } => {
                present(mesh, Mode::Face, *face, owner)?;
                present(mesh, Mode::Edge, *edge, owner)?;
                if !is_side(mesh, *face, *edge) {
                    return Err(format!(
                        "A aresta {edge} não é um lado da face {face} na malha de {owner}"
                    ));
                }
                (selection::face_loop(mesh, *face, *edge), false)
            }
            Form::Linked(seeds) => {
                for &id in seeds {
                    present(mesh, mode, id, owner)?;
                }
                (selection::linked(mesh, mode, seeds), false)
            }
            Form::VertexPairs(pairs) => {
                let mut edges = Vec::with_capacity(pairs.len());
                for &[a, b] in pairs {
                    present(mesh, Mode::Vertex, a, owner)?;
                    present(mesh, Mode::Vertex, b, owner)?;
                    let Some(&index) = mesh.prepared().edge_pairs.get(&pair([a, b])) else {
                        return Err(format!(
                            "Os vértices {a} e {b} não formam uma aresta na malha de {owner}"
                        ));
                    };
                    edges.push(mesh.data().edges[index].id);
                }
                (unique(edges), false)
            }
            Form::Folded => (folded_faces(mesh), false),
            Form::From(index) => {
                let earlier = earlier(*index, context)?;
                if let Some(wanted) = self.mode
                    && wanted != earlier.mode
                {
                    return Err(format!(
                        "A seleção do comando {index} é de {}, não de {}",
                        nouns(earlier.mode).2,
                        nouns(wanted).2
                    ));
                }
                for &id in &earlier.ids {
                    if !exists(mesh, earlier.mode, id) {
                        let (article, _, _, participle) = nouns(earlier.mode);
                        return Err(format!(
                            "{article} {id}, que o comando {index} deixou {participle}, não existe \
                             mais na malha de {owner}"
                        ));
                    }
                }
                return Ok(Selection {
                    mode: earlier.mode,
                    ids: unique(earlier.ids.iter().copied()),
                    through: self.through.unwrap_or(earlier.through),
                });
            }
            Form::Any(specs) => {
                let mut joined: Option<Mode> = None;
                let mut ids = Vec::new();
                let mut seen = HashSet::new();
                let mut through = false;
                for spec in specs {
                    let part = spec.gather(mesh, context)?;
                    match joined {
                        None => joined = Some(part.mode),
                        Some(mode) if mode != part.mode => return Err(mixed(mode, part.mode)),
                        Some(_) => {}
                    }
                    ids.extend(part.ids.into_iter().filter(|id| seen.insert(*id)));
                    through |= part.through;
                }
                let joined = joined.ok_or("any precisa de ao menos uma seleção")?;
                if let Some(wanted) = self.mode
                    && wanted != joined
                {
                    return Err(mixed(wanted, joined));
                }
                return Ok(Selection {
                    mode: joined,
                    ids,
                    through: self.through.unwrap_or(through),
                });
            }
        };
        Ok(Selection {
            mode,
            ids,
            through: self.through.unwrap_or(inherited),
        })
    }
}

impl Serialize for Spec {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for Spec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Json::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}

/// Reads a spec `depth` levels of `any` deep. `inherited` is the mode an enclosing `any` gives
/// its specs that name none; `joined` counts the specs of every `any` read so far.
fn parse(
    value: &Json,
    depth: usize,
    inherited: Option<Mode>,
    joined: &mut usize,
) -> Result<Spec, String> {
    let Json::Object(map) = value else {
        return Err(format!(
            "A seleção precisa ser um objeto, como {EXAMPLE}; veio {}",
            short(value)
        ));
    };
    if let Some(key) = map.keys().find(|key| !KEYS.contains(&key.as_str())) {
        return Err(format!(
            "A seleção não conhece o campo \"{key}\"; os campos são {}",
            KEYS.join(", ")
        ));
    }
    let forms: Vec<&str> = FORMS
        .into_iter()
        .filter(|form| map.contains_key(*form))
        .collect();
    let key = match forms.as_slice() {
        [] => {
            return Err(format!(
                "A seleção precisa de uma destas formas: {}; por exemplo, {EXAMPLE}",
                FORMS.join(", ")
            ));
        }
        [one] => *one,
        [a, b, ..] => {
            return Err(format!(
                "A seleção tem mais de uma forma ({a} e {b}); para juntar seleções, use \
                 {{\"any\": [...]}}"
            ));
        }
    };
    let given = map.get("mode").map(parse_mode).transpose()?;
    let through = map
        .get("through")
        .map(|value| {
            value
                .as_bool()
                .ok_or_else(|| format!("through precisa ser true ou false; veio {}", short(value)))
        })
        .transpose()?;
    let item = &map[key];
    let form = match key {
        "ids" => Form::Ids(ids(item, "ids")?),
        "all" => match item {
            Json::Bool(true) => Form::All,
            _ => return Err(format!("all só aceita true; veio {}", short(item))),
        },
        "where" => Form::Where(filter(item)?),
        "loop" => Form::Loop(id(item, "loop")?),
        "ring" => Form::Ring(id(item, "ring")?),
        "face_loop" => {
            let Json::Object(fields) = item else {
                return Err(format!(
                    "face_loop precisa de {{\"face\": 4, \"edge\": 9}}; veio {}",
                    short(item)
                ));
            };
            if let Some(extra) = fields
                .keys()
                .find(|k| !["face", "edge"].contains(&k.as_str()))
            {
                return Err(format!(
                    "face_loop não conhece o campo \"{extra}\"; os campos são face e edge"
                ));
            }
            let field = |name: &str| {
                fields
                    .get(name)
                    .ok_or_else(|| format!("face_loop precisa de {name}"))
                    .and_then(|value| id(value, &format!("face_loop.{name}")))
            };
            Form::FaceLoop {
                face: field("face")?,
                edge: field("edge")?,
            }
        }
        "linked" => Form::Linked(ids(item, "linked")?),
        "vertex_pairs" => {
            let wrong = || {
                format!(
                    "vertex_pairs precisa de pares de vértices, como [[1, 2], [2, 3]]; veio {}",
                    short(item)
                )
            };
            let pairs = item.as_array().ok_or_else(wrong)?;
            let mut read = Vec::with_capacity(pairs.len());
            for pair in pairs {
                match pair.as_array().map(Vec::as_slice) {
                    Some([a, b]) => read.push([id(a, "vertex_pairs")?, id(b, "vertex_pairs")?]),
                    _ => return Err(wrong()),
                }
            }
            Form::VertexPairs(read)
        }
        "folded" => match item {
            Json::Bool(true) => Form::Folded,
            _ => return Err(format!("folded só aceita true; veio {}", short(item))),
        },
        "from" => Form::From(
            item.as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .ok_or_else(|| {
                    format!(
                        "from precisa do número de um comando anterior do lote, como 3; veio {}",
                        short(item)
                    )
                })?,
        ),
        "any" => {
            if depth >= MAX_DEPTH {
                return Err(format!(
                    "A seleção aninha any em mais de {MAX_DEPTH} níveis"
                ));
            }
            let specs = item.as_array().ok_or_else(|| {
                format!("any precisa de uma lista de seleções; veio {}", short(item))
            })?;
            if specs.is_empty() {
                return Err("any precisa de ao menos uma seleção".into());
            }
            // Each spec is resolved on its own, so the cap holds across every level.
            *joined += specs.len();
            if *joined > MAX_JOINED {
                return Err(format!("any junta no máximo {MAX_JOINED} seleções"));
            }
            Form::Any(
                specs
                    .iter()
                    .map(|spec| parse(spec, depth + 1, given.or(inherited), joined))
                    .collect::<Result<_, _>>()?,
            )
        }
        _ => unreachable!("every form is read"),
    };
    let implied = match &form {
        Form::Loop(_) | Form::Ring(_) | Form::VertexPairs(_) => Some(Mode::Edge),
        Form::FaceLoop { .. } | Form::Folded => Some(Mode::Face),
        Form::Any(specs) => {
            let mut known = specs.iter().filter_map(|spec| spec.mode);
            let first = known.next();
            if let Some(first) = first
                && let Some(other) = known.find(|mode| *mode != first)
            {
                return Err(mixed(first, other));
            }
            first
        }
        _ => None,
    };
    let mode = match (given, implied) {
        (Some(given), Some(implied)) if given != implied => {
            return Err(if let Form::Any(_) = form {
                mixed(given, implied)
            } else {
                format!(
                    "{key} escolhe {}, e a seleção pede mode \"{}\"",
                    nouns(implied).2,
                    mode_name(given)
                )
            });
        }
        (given, implied) => given.or(implied),
    };
    // A form that needs a mode takes the enclosing any's; the others keep theirs, so a mismatch
    // reads as specs of any that mix modes.
    let mode = match form {
        Form::Ids(_) | Form::All | Form::Where(_) | Form::Linked(_) => mode.or(inherited),
        _ => mode,
    };
    if mode.is_none()
        && matches!(
            form,
            Form::Ids(_) | Form::All | Form::Where(_) | Form::Linked(_)
        )
    {
        return Err(format!(
            "A seleção com {key} precisa de mode: \"face\", \"edge\" ou \"vertex\""
        ));
    }
    Ok(Spec {
        mode,
        form,
        through,
    })
}

fn filter(value: &Json) -> Result<Filter, String> {
    let Json::Object(fields) = value else {
        return Err(format!(
            "where precisa de um objeto, como {{\"normal\": [0, 1, 0], \"within\": 15}}; veio {}",
            short(value)
        ));
    };
    const FIELDS: [&str; 4] = ["normal", "within", "box", "space"];
    if let Some(extra) = fields.keys().find(|k| !FIELDS.contains(&k.as_str())) {
        return Err(format!(
            "where não conhece o campo \"{extra}\"; os campos são {}",
            FIELDS.join(", ")
        ));
    }
    let normal = fields
        .get("normal")
        .map(|value| {
            let normal = vector(value, "where.normal")?;
            normal
                .try_normalize()
                .ok_or_else(|| "where.normal precisa de uma direção, não [0, 0, 0]".to_string())
        })
        .transpose()?;
    let within = match fields.get("within") {
        None => DEFAULT_WITHIN,
        Some(_) if normal.is_none() => return Err("where.within só vale com where.normal".into()),
        Some(value) => match value.as_f64() {
            Some(degrees) if (0. ..=180.).contains(&degrees) => degrees as f32,
            _ => {
                return Err(format!(
                    "where.within precisa de um ângulo de 0 a 180 graus; veio {}",
                    short(value)
                ));
            }
        },
    };
    let bounds = fields
        .get("box")
        .map(|value| {
            let Json::Object(corners) = value else {
                return Err(format!(
                    "where.box precisa de {{\"min\": [x, y, z], \"max\": [x, y, z]}}; veio {}",
                    short(value)
                ));
            };
            if let Some(extra) = corners
                .keys()
                .find(|k| !["min", "max"].contains(&k.as_str()))
            {
                return Err(format!(
                    "where.box não conhece o campo \"{extra}\"; os campos são min e max"
                ));
            }
            let corner = |name: &str| {
                corners
                    .get(name)
                    .ok_or_else(|| format!("where.box precisa de {name}"))
                    .and_then(|value| vector(value, &format!("where.box.{name}")))
            };
            let (min, max) = (corner("min")?, corner("max")?);
            for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
                if min[axis] > max[axis] {
                    return Err(format!(
                        "where.box.min passa de where.box.max no eixo {name} ({} > {})",
                        min[axis], max[axis]
                    ));
                }
            }
            Ok([min, max])
        })
        .transpose()?;
    if normal.is_none() && bounds.is_none() {
        return Err("where precisa de normal, box ou os dois".into());
    }
    let space = match fields.get("space").map(|v| (v, v.as_str())) {
        None | Some((_, Some("local"))) => Space::Local,
        Some((_, Some("world"))) => Space::World,
        Some((value, _)) => {
            return Err(format!(
                "where.space precisa ser \"local\" ou \"world\"; veio {}",
                short(value)
            ));
        }
    };
    Ok(Filter {
        normal,
        within,
        bounds,
        space,
    })
}

fn parse_mode(value: &Json) -> Result<Mode, String> {
    match value.as_str() {
        Some("face") => Ok(Mode::Face),
        Some("edge") => Ok(Mode::Edge),
        Some("vertex") => Ok(Mode::Vertex),
        _ => Err(format!(
            "mode precisa ser \"face\", \"edge\" ou \"vertex\"; veio {}",
            short(value)
        )),
    }
}

/// How agents write `mode`: "face", "edge" or "vertex".
pub fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Face | Mode::Object => "face",
        Mode::Edge => "edge",
        Mode::Vertex => "vertex",
    }
}

/// How messages name one component of `mode` ("A face"), none of them ("nenhuma face") and
/// several ("faces"), and the participle that agrees with it ("selecionada").
fn nouns(mode: Mode) -> (&'static str, &'static str, &'static str, &'static str) {
    match mode {
        Mode::Face | Mode::Object => ("A face", "nenhuma face", "faces", "selecionada"),
        Mode::Edge => ("A aresta", "nenhuma aresta", "arestas", "selecionada"),
        Mode::Vertex => ("O vértice", "nenhum vértice", "vértices", "selecionado"),
    }
}

fn mixed(a: Mode, b: Mode) -> String {
    format!(
        "As seleções de any misturam {} e {}; todas precisam do mesmo mode",
        nouns(a).2,
        nouns(b).2
    )
}

fn id(value: &Json, field: &str) -> Result<ComponentId, String> {
    value
        .as_u64()
        .and_then(|id| ComponentId::try_from(id).ok())
        .ok_or_else(|| {
            format!(
                "{field} precisa do número de um componente da malha, como 12; veio {}",
                short(value)
            )
        })
}

fn ids(value: &Json, field: &str) -> Result<Vec<ComponentId>, String> {
    let items = value.as_array().ok_or_else(|| {
        format!(
            "{field} precisa de uma lista de números de componentes, como [3, 7]; veio {}",
            short(value)
        )
    })?;
    items.iter().map(|item| id(item, field)).collect()
}

fn vector(value: &Json, field: &str) -> Result<Vec3, String> {
    let read = value.as_array().and_then(|items| match items.as_slice() {
        [x, y, z] => Some(Vec3::new(
            x.as_f64()? as f32,
            y.as_f64()? as f32,
            z.as_f64()? as f32,
        )),
        _ => None,
    });
    read.filter(|v| v.is_finite()).ok_or_else(|| {
        format!(
            "{field} precisa de três números, como [0, 1, 0]; veio {}",
            short(value)
        )
    })
}

/// `value` as compact JSON, cut short for a message.
fn short(value: &Json) -> String {
    let text = value.to_string();
    if text.chars().count() <= 60 {
        text
    } else {
        text.chars().take(57).collect::<String>() + "..."
    }
}

fn exists(mesh: &EditableMesh, mode: Mode, id: ComponentId) -> bool {
    let prepared = mesh.prepared();
    match mode {
        Mode::Object => false,
        Mode::Face => prepared.faces.contains_key(&id),
        Mode::Edge => prepared.edges.contains_key(&id),
        Mode::Vertex => prepared.vertices.contains_key(&id),
    }
}

/// Refuses `id` unless the mesh of `owner` has that component, as the selection says it.
pub(crate) fn present(
    mesh: &EditableMesh,
    mode: Mode,
    id: ComponentId,
    owner: &str,
) -> Result<(), String> {
    if exists(mesh, mode, id) {
        Ok(())
    } else {
        Err(format!(
            "{} {id} não existe na malha de {owner}",
            nouns(mode).0
        ))
    }
}

fn is_side(mesh: &EditableMesh, face: ComponentId, edge: ComponentId) -> bool {
    let (Some(face), Some(edge)) = (mesh.face(face), mesh.edge(edge)) else {
        return false;
    };
    let ends = pair(edge.vertices);
    let corners = &face.corners;
    (0..corners.len())
        .any(|i| pair([corners[i].vertex, corners[(i + 1) % corners.len()].vertex]) == ends)
}

/// What command `index` of the batch left selected, refused unless it names this same mesh.
fn earlier<'a>(index: usize, context: &Context<'a>) -> Result<&'a Selection, String> {
    let Some(batch) = context.batch else {
        return Err(format!(
            "{{\"from\": {index}}} só vale entre os comandos de um lote do oxy_apply"
        ));
    };
    match batch.earlier.get(index) {
        None => Err(format!(
            "{{\"from\": {index}}} lê o que um comando anterior deixou selecionado, e o comando \
             {index} não vem antes deste"
        )),
        Some(None) => Err(format!(
            "O comando {index} não deixou uma seleção de componentes"
        )),
        // Component ids are counted per mesh, so another mesh may well have the same ones.
        Some(Some(earlier)) if earlier.piece != batch.piece => Err(format!(
            "A seleção do comando {index} é da malha de {}, não de {}",
            earlier.owner, context.owner
        )),
        Some(Some(earlier)) => Ok(earlier.selection),
    }
}

fn unique(ids: impl IntoIterator<Item = ComponentId>) -> Vec<ComponentId> {
    let mut seen = HashSet::new();
    ids.into_iter().filter(|id| seen.insert(*id)).collect()
}

/// The components of `mode` that pass `filter`, in document order.
fn matching(mesh: &EditableMesh, mode: Mode, filter: &Filter, world: Mat4) -> Vec<ComponentId> {
    let data = mesh.data();
    let prepared = mesh.prepared();
    let place = |point: Vec3| match filter.space {
        Space::Local => point,
        Space::World => world.transform_point3(point),
    };
    let inside = |point: Vec3| {
        filter.bounds.is_none_or(|[min, max]| {
            point.cmpge(min - BOX_SLACK).all() && point.cmple(max + BOX_SLACK).all()
        })
    };
    let position = |id: ComponentId| mesh.position(id).unwrap_or_default();
    // Which faces face `normal`, by index; all of them without one. Normals turn with the
    // inverse transpose, so a stretched piece keeps them square to its faces. The cofactor
    // matrix is that times the determinant: the same directions at any size, a tiny piece
    // included, with no inverse to fail. A mirrored piece has a negative determinant, which the
    // sign undoes so normals still point out; the faces a flattened piece squashes to nothing
    // have no normal and are left out.
    let facing: Vec<bool> = match filter.normal {
        None => vec![true; data.faces.len()],
        Some(wanted) => {
            let linear = Mat3::from_mat4(world);
            let [c0, c1, c2] = [linear.x_axis, linear.y_axis, linear.z_axis];
            let cofactor = Mat3::from_cols(c1.cross(c2), c2.cross(c0), c0.cross(c1));
            let turn = if linear.determinant() < 0. {
                -cofactor
            } else {
                cofactor
            };
            let cosine = (filter.within + ANGLE_SLACK).min(180.).to_radians().cos();
            prepared
                .face_normals
                .iter()
                .map(|&local| {
                    let normal = match filter.space {
                        Space::Local => local,
                        Space::World => turn * local,
                    };
                    normal
                        .try_normalize()
                        .is_some_and(|normal| normal.dot(wanted) >= cosine)
                })
                .collect()
        }
    };
    // With a normal, an edge or a vertex counts when it lies on a face that faces it: the
    // sides and the corners of those faces.
    let on_facing = |mode: Mode| -> Option<HashSet<ComponentId>> {
        filter.normal?;
        let mut found = HashSet::new();
        for (face, _) in data
            .faces
            .iter()
            .zip(&facing)
            .filter(|(_, facing)| **facing)
        {
            let corners = &face.corners;
            for (i, corner) in corners.iter().enumerate() {
                match mode {
                    Mode::Vertex => {
                        found.insert(corner.vertex);
                    }
                    _ => {
                        let next = corners[(i + 1) % corners.len()].vertex;
                        if let Some(&index) = prepared.edge_pairs.get(&pair([corner.vertex, next]))
                        {
                            found.insert(data.edges[index].id);
                        }
                    }
                }
            }
        }
        Some(found)
    };
    match mode {
        Mode::Object => vec![],
        Mode::Vertex => {
            let on = on_facing(Mode::Vertex);
            data.vertices
                .iter()
                .filter(|vertex| on.as_ref().is_none_or(|on| on.contains(&vertex.id)))
                .filter(|vertex| inside(place(Vec3::from(vertex.position))))
                .map(|vertex| vertex.id)
                .collect()
        }
        Mode::Edge => {
            let on = on_facing(Mode::Edge);
            data.edges
                .iter()
                .filter(|edge| on.as_ref().is_none_or(|on| on.contains(&edge.id)))
                .filter(|edge| {
                    let [a, b] = edge.vertices.map(position);
                    inside(place((a + b) / 2.))
                })
                .map(|edge| edge.id)
                .collect()
        }
        Mode::Face => data
            .faces
            .iter()
            .zip(&facing)
            .filter(|(face, facing)| {
                **facing && {
                    let sum: Vec3 = face.corners.iter().map(|c| position(c.vertex)).sum();
                    inside(place(sum / face.corners.len().max(1) as f32))
                }
            })
            .map(|(face, _)| face.id)
            .collect(),
    }
}

/// The faces `mesh` bends along a diagonal, their corners out of one plane, in document order.
pub fn folded_faces(mesh: &EditableMesh) -> Vec<ComponentId> {
    let folded = &mesh.prepared().folded;
    mesh.data()
        .faces
        .iter()
        .map(|face| face.id)
        .filter(|id| folded.contains(id))
        .collect()
}

#[cfg(test)]
mod tests;
