//! Ready-made shapes as an agent changes them: turned into an editable mesh, as the Estúdio's
//! "Converter em malha editável", or given another kind, other sides or other parameters, as
//! its "Ajustar forma" card, under the same rules.
use crate::{
    command::shape_label,
    document::{Entity, Primitive, SceneKind},
    geometry::primitives::{self, Parameters},
};
use serde::{Deserialize, Serialize};

/// The parameters of a ready-made shape as an agent gives them: each field left out keeps the
/// shape's own (or, for a shape of a new kind, that kind's default). The fields are those of
/// [`Parameters`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShapeParameters {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latitude: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_divisions: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane_divisions: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_fraction: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tube_segments: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subdivisions: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bevel: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bevel_segments: Option<u32>,
}
impl ShapeParameters {
    /// The fields given, by name, in the order of [`Parameters`].
    pub fn given(&self) -> Vec<&'static str> {
        [
            ("latitude", self.latitude.is_some()),
            ("height_divisions", self.height_divisions.is_some()),
            ("plane_divisions", self.plane_divisions.is_some()),
            ("wall_fraction", self.wall_fraction.is_some()),
            ("tube_segments", self.tube_segments.is_some()),
            ("subdivisions", self.subdivisions.is_some()),
            ("bevel", self.bevel.is_some()),
            ("bevel_segments", self.bevel_segments.is_some()),
        ]
        .into_iter()
        .filter_map(|(name, given)| given.then_some(name))
        .collect()
    }
    /// `base` with the fields given in place of its own.
    pub fn over(&self, base: Parameters) -> Parameters {
        Parameters {
            latitude: self.latitude.unwrap_or(base.latitude),
            height_divisions: self.height_divisions.unwrap_or(base.height_divisions),
            plane_divisions: self.plane_divisions.unwrap_or(base.plane_divisions),
            wall_fraction: self.wall_fraction.unwrap_or(base.wall_fraction),
            tube_segments: self.tube_segments.unwrap_or(base.tube_segments),
            subdivisions: self.subdivisions.unwrap_or(base.subdivisions),
            bevel: self.bevel.unwrap_or(base.bevel),
            bevel_segments: self.bevel_segments.unwrap_or(base.bevel_segments),
        }
    }
}

/// What a shape of `kind` is made from besides its dimensions: `segments` (its sides) and the
/// fields of [`Parameters`] it reads. Any other field changes nothing on it.
pub fn uses(kind: Primitive) -> &'static [&'static str] {
    match kind {
        Primitive::Rectangle | Primitive::Sprite | Primitive::Cube => &[],
        Primitive::Circle | Primitive::Disc | Primitive::Pyramid => &["segments"],
        Primitive::Sphere => &["segments", "latitude"],
        Primitive::Cylinder | Primitive::Cone => &["segments", "height_divisions"],
        Primitive::Tube => &["segments", "height_divisions", "wall_fraction"],
        Primitive::Torus => &["segments", "wall_fraction", "tube_segments"],
        Primitive::Plane => &["plane_divisions"],
        Primitive::Icosphere => &["subdivisions"],
        Primitive::BeveledCube => &["bevel", "bevel_segments"],
    }
}

/// Whether a shape of `kind` belongs to 2D scenes.
pub fn flat(kind: Primitive) -> bool {
    matches!(
        kind,
        Primitive::Rectangle | Primitive::Circle | Primitive::Sprite
    )
}

/// How messages name a shape of `kind`: "Toro (Torus)".
fn named(kind: Primitive) -> String {
    format!("{} ({kind:?})", shape_label(kind))
}

/// Refuses `entity` when it is still a 2D ready-made shape, drawn flat: only the 3D shapes
/// become editable meshes.
pub fn refuse_flat(entity: &Entity) -> Result<(), String> {
    match entity.primitive {
        Some(kind) if entity.mesh.is_none() && flat(kind) => Err(format!(
            "{} é uma forma 2D, {}: só as formas 3D viram malha editável",
            entity.name,
            named(kind)
        )),
        _ => Ok(()),
    }
}

/// Turns the ready-made shape of `entity` into an editable mesh of the same look (see
/// [`primitives::convert`]): its size goes into the mesh and its dimensions back to 1. Answers
/// false, changing nothing, when it is a mesh already. A 2D shape, drawn flat, has no mesh.
pub fn convert(entity: &mut Entity) -> Result<bool, String> {
    if entity.mesh.is_some() {
        return Ok(false);
    }
    if entity.primitive.is_none() {
        return Err(format!(
            "{} não tem forma própria para virar malha (é um grupo, uma câmera ou um elemento \
             de interface)",
            entity.name
        ));
    }
    refuse_flat(entity)?;
    primitives::convert(entity).map_err(|error| format!("{}: {error}", entity.name))?;
    Ok(true)
}

/// Changes the ready-made shape of `entity`, in a scene of `scene` kind: its kind (`shape`,
/// of the scene's kind), its sides (`segments`, 3 to 256) and its `parameters`; what is left out
/// stays, but for a new kind, which starts from its own sides and parameters. A field the shape
/// does not read is refused, naming those it reads. A Torus keeps its tube round: its height
/// (dimensions y) follows wall_fraction × width / 2 when its kind or wall_fraction changes, as the
/// Estúdio's card does, and a shape that becomes a torus takes its width as its depth. A shape
/// with no parameters of its own (latitude following its sides) keeps none unless they now
/// differ from what its sides give. Answers what the agent should know: the torus' new depth and
/// height, and that a painted shape whose topology changed may show its paint elsewhere (the PNG
/// keeps its pixels).
pub fn set_shape(
    entity: &mut Entity,
    scene: SceneKind,
    shape: Option<Primitive>,
    segments: Option<u32>,
    parameters: Option<&ShapeParameters>,
) -> Result<Vec<String>, String> {
    let name = entity.name.clone();
    if entity.mesh.is_some() {
        return Err(format!(
            "{name} já é uma malha editável: a forma pronta virou componentes, e não há mais \
             lados nem parâmetros para mudar"
        ));
    }
    let Some(current) = entity.primitive else {
        return Err(format!(
            "{name} não tem forma própria (é um grupo, uma câmera ou um elemento de interface)"
        ));
    };
    let fields = parameters.map(ShapeParameters::given).unwrap_or_default();
    if shape.is_none() && segments.is_none() && fields.is_empty() {
        return Err("Informe shape, segments ou parameters".into());
    }
    let kind = shape.unwrap_or(current);
    if flat(kind) != (scene == SceneKind::TwoD) {
        return Err(format!(
            "A forma {} não pertence a uma cena {}",
            named(kind),
            if scene == SceneKind::TwoD { "2D" } else { "3D" }
        ));
    }
    let read = uses(kind);
    let given = segments.is_some().then_some("segments").into_iter();
    if let Some(field) = given.chain(fields).find(|field| !read.contains(field)) {
        return Err(if read.is_empty() {
            format!(
                "{field} não vale para {}: essa forma não tem lados nem parâmetros, só as \
                 dimensões do objeto (update_entity)",
                named(kind)
            )
        } else {
            format!(
                "{field} não vale para {}, que usa só {}",
                named(kind),
                read.join(", ")
            )
        });
    }
    let renewed = kind != current;
    let sides = segments.unwrap_or(if renewed {
        primitives::default_segments(kind)
    } else {
        entity.segments
    });
    // A shape that never had parameters of its own (made by `Entity::new`, or by an older
    // project) derives its latitude from its sides, so its base follows the new sides.
    let derived = !renewed && entity.primitive_parameters.is_none();
    let base = if renewed {
        Parameters::for_primitive(kind)
    } else if derived {
        Parameters {
            latitude: (sides.clamp(3, 256) / 2).max(2),
            ..Parameters::for_entity(entity)
        }
    } else {
        Parameters::for_entity(entity)
    };
    let values = parameters.map_or(base, |given| given.over(base));
    primitives::generate(kind, sides, values).map_err(|error| format!("{name}: {error}"))?;
    let before = (
        current,
        entity.segments,
        Parameters::for_entity(entity).bits(),
    );
    let mut notes = Vec::new();
    if kind == Primitive::Torus
        && (renewed || parameters.is_some_and(|given| given.wall_fraction.is_some()))
    {
        // The ring is round only as deep as it is wide. A torus already keeps the depth the
        // person gave it; a shape that becomes one takes its width.
        if renewed && entity.dimensions[2] != entity.dimensions[0] {
            let depth = entity.dimensions[0];
            entity.dimensions[2] = depth;
            notes.push(format!(
                "A profundidade de {name} (dimensions z) passou a {depth}, igual à largura, \
                 para o anel do toro ficar redondo"
            ));
        }
        let height = values.wall_fraction * entity.dimensions[0] * 0.5;
        if height != entity.dimensions[1] {
            entity.dimensions[1] = height;
            notes.push(format!(
                "A altura de {name} (dimensions y) passou a {height}, para o tubo do toro \
                 continuar redondo"
            ));
        }
    }
    entity.primitive = Some(kind);
    entity.segments = sides;
    // Parameters that still follow the sides stay unset, as the Estúdio's card leaves them.
    if !derived || values != base {
        entity.primitive_parameters = Some(values);
    }
    let after = (kind, sides, values.bits());
    if before != after && entity.material.texture.is_some() {
        notes.push(format!(
            "A nova topologia de {name} pode mudar onde a pintura aparece; os pixels do PNG \
             ficaram como estavam"
        ));
    }
    Ok(notes)
}
