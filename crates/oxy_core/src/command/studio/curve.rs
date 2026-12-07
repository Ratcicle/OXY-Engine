//! create_curve: the Estúdio's Desenhar curva for an agent. The points come as data instead of
//! clicks, and [`crate::studio::curve`] turns them into the very piece the tool's Aplicar makes.
use super::Done;
use crate::{
    command::{absent, scene_id, scene_mut},
    document::{Id, Project, SceneKind},
    studio::curve::{self as studio_curve, FLAT_DESTINATION, PlaneSpace, Request},
};

/// How far the destination may be turned, in radians, before the answer tells that a plane of
/// the world lies tilted in it.
const TURNED: f32 = 1e-4;

/// Whether `matrix` turns what it carries: its axes, the scale taken out, leave the world's. A
/// mirror alone (a negative scale on one axis or more) only reverses some of them and turns
/// nothing, on whichever axes it is: glam's decomposition would read a mirror on Y or Z as a
/// half turn and one on X as none. A flat matrix turns nothing here; the drawing refuses it.
fn turns(matrix: &glam::Mat4) -> bool {
    let mirrored = matrix.determinant() < 0.;
    [matrix.x_axis, matrix.y_axis, matrix.z_axis]
        .into_iter()
        .zip([glam::Vec3::X, glam::Vec3::Y, glam::Vec3::Z])
        .any(|(axis, world)| {
            let axis = axis.truncate().normalize_or_zero();
            if axis == glam::Vec3::ZERO {
                return false;
            }
            // The sine of the angle between them, exact for the small ones.
            let apart = axis.cross(world).length() > TURNED;
            apart || (!mirrored && axis.dot(world) < 0.)
        })
}

/// create_curve: see [`crate::command::Command::CreateCurve`].
#[allow(clippy::too_many_arguments)]
pub(super) fn create_curve(
    project: &mut Project,
    default: &str,
    scene: &Option<Id>,
    parent: Option<&Id>,
    loose: bool,
    name: Option<&str>,
    request: Request,
) -> Result<Done, String> {
    let id = scene_id(project, scene, default)?;
    let level = scene_mut(project, &id);
    if level.kind == SceneKind::TwoD {
        return Err("Desenhar curva é uma ferramenta do Estúdio, só nas cenas 3D".into());
    }
    let mut drawn = studio_curve::drawn(&request)?;
    let (target, world) = match parent {
        Some(open) => {
            let piece = level.entity(open).ok_or_else(|| absent(open))?;
            let owner = piece.name.clone();
            let target =
                studio_curve::destination(level, open, loose).ok_or_else(|| absent(open))?;
            let world =
                studio_curve::destination_world(level, open, loose).ok_or_else(|| absent(open))?;
            // Which destinations can measure the piece: the refusal points only to one that
            // works. An ancestor with no inverse flattens both, since `open`'s world matrix is
            // its parent's times its own.
            let works = |beside: bool| {
                studio_curve::destination_world(level, open, beside)
                    .is_some_and(studio_curve::measurable)
            };
            let flat = match (loose, works(false), works(true)) {
                (true, true, _) => format!(
                    "O objeto em que {owner} está tem escala zero; desenhe dentro de {owner} (sem \
                     loose) ou com outro parent"
                ),
                (false, _, true) => {
                    format!("{owner} tem escala zero; use loose: true ou outro parent")
                }
                _ => format!(
                    "{owner} e o objeto em que ele está têm escala zero no mundo; desenhe com \
                     outro parent ou sem parent"
                ),
            };
            (target, Some((world, flat)))
        }
        None if loose => {
            return Err(
                "loose põe a peça nova ao lado do parent, sob o pai dele: diga o parent".into(),
            );
        }
        None => (None, None),
    };
    // The plane in the destination's space, or what drawing on the world's means under a turned
    // one: the piece has no rotation of its own to take away.
    let mut told = Vec::new();
    if let (Some((matrix, _)), Some(into)) = (&world, &target) {
        let into = level
            .entity(into)
            .map_or_else(String::new, |e| e.name.clone());
        match request.plane.space {
            PlaneSpace::Parent => drawn.frame = drawn.frame.within(*matrix),
            PlaneSpace::World => {
                if turns(matrix) {
                    told.push(format!(
                        "{into} está girado, e o plano foi o da cena: dentro de {into}, a peça \
                         fica inclinada como foi desenhada, sem rotação própria que um \
                         set_transform desfaça; com plane.space: \"parent\", o plano, a origin e \
                         os pontos ficam no espaço de {into}"
                    ));
                }
            }
        }
    }
    let placed = match world {
        Some((world, flat)) => studio_curve::make(&drawn, world).map_err(|error| {
            if error == FLAT_DESTINATION {
                flat
            } else {
                error
            }
        })?,
        None => studio_curve::make(&drawn, glam::Mat4::IDENTITY)?,
    };
    let name = name.map(str::trim).filter(|n| !n.is_empty());
    let entity = studio_curve::piece(name.unwrap_or(drawn.name), target, &placed);
    let created = entity.id.clone();
    let faces = placed.built.mesh.data().faces.len();
    let level = scene_mut(project, &id);
    level.entities.push(entity);
    studio_curve::adopt_parent_source(level, &created);
    let size = placed.built.size;
    // Thousandths for a small piece and for a thin side: no side above zero reads as zero.
    let small = size.max_element() < 0.1;
    let metres = |v: f32| {
        match v {
            v if v > 0. && v < 0.0005 => "menos de 0.001".to_owned(),
            v if small || v > 0. && v < 0.01 => format!("{v:.3}"),
            v => format!("{v:.2}"),
        }
        .replace('.', ",")
    };
    let mut notes = vec![format!(
        "{} com {faces} faces, {} × {} × {} m (largura e altura no plano, e a profundidade)",
        name.unwrap_or(drawn.name),
        metres(size.x),
        metres(size.y),
        metres(size.z)
    )];
    notes.extend(told);
    Ok(Done {
        created: vec![created],
        selection: None,
        notes,
    })
}
