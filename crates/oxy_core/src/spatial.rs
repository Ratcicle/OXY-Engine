//! The physical AABB convention shared by simulation and authoring tools.
use crate::{
    collision::Aabb,
    document::*,
    physics3d::{Collider3d, CollisionShape, generate_collider},
    scene_view::SceneView,
};
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

pub fn invertible_world(scene: &Scene, id: &str) -> Result<Mat4, String> {
    let world = scene.world_matrix(id)?;
    if !world.is_finite() || world.determinant().abs() < 1e-8 {
        return Err(
            "A transformação não pode ser invertida. Ajuste as escalas da peça e dos pais.".into(),
        );
    }
    Ok(world)
}
pub fn physical_scale(world: Mat4) -> Vec3 {
    Vec3::new(
        world.x_axis.truncate().length(),
        world.y_axis.truncate().length(),
        world.z_axis.truncate().length(),
    )
}
/// Size stays axis aligned; only the center follows the complete hierarchy.
/// Visibility, enabled and is_trigger never change the geometric result.
pub fn collider_bounds(scene: &Scene, id: &str) -> Result<Aabb, String> {
    let collider = scene
        .entity(id)
        .and_then(|e| e.collider.as_ref())
        .ok_or("Objeto sem colisor")?;
    let world = scene.world_matrix(id)?;
    bounds_from_world(collider, world)
}
/// Central physical convention, also used with evaluated world transforms.
pub fn bounds_from_world(collider: &Collider, world: Mat4) -> Result<Aabb, String> {
    crate::metrics::count(|c| c.boxes += 1);
    if !world.is_finite() {
        return Err("Transformação inválida na caixa.".into());
    }
    let size = Vec3::from(collider.size);
    let offset = Vec3::from(collider.offset);
    if !size.is_finite() || size.min_element() <= 0. || !offset.is_finite() {
        return Err("Tamanho e deslocamento da caixa inválidos.".into());
    }
    Ok(Aabb::from_center_half(
        world.transform_point3(offset),
        size * physical_scale(world) * 0.5,
    ))
}

/// Converts a world-space physical box back to the existing collider parameters.
pub fn set_collider_bounds(scene: &mut Scene, id: &str, bounds: Aabb) -> Result<(), String> {
    let world = invertible_world(scene, id)?;
    let size = bounds.max - bounds.min;
    if !size.is_finite() || !bounds.min.is_finite() || size.min_element() < 0.0001 {
        return Err("A caixa precisa ter tamanho positivo em todos os eixos.".into());
    }
    let offset = world
        .inverse()
        .transform_point3((bounds.min + bounds.max) * 0.5);
    let size = size / physical_scale(world);
    if !size.is_finite() || !offset.is_finite() {
        return Err("Transformação da caixa inválida.".into());
    }
    let collider = scene
        .entity_mut(id)
        .and_then(|e| e.collider.as_mut())
        .ok_or("Objeto sem colisor")?;
    collider.size = size.to_array();
    collider.offset = offset.to_array();
    Ok(())
}

/// A signed edge mask: -1 moves the minimum, +1 the maximum, 0 keeps that axis.
pub fn resize_box(mut bounds: Aabb, edges: [i8; 3], delta: Vec3, snap: Option<f32>) -> Aabb {
    for axis in 0..3 {
        let round = |v: f32| snap.filter(|s| *s > 0.).map_or(v, |s| (v / s).round() * s);
        if edges[axis] < 0 {
            bounds.min[axis] = round(bounds.min[axis] + delta[axis]).min(bounds.max[axis] - 0.001);
        }
        if edges[axis] > 0 {
            bounds.max[axis] = round(bounds.max[axis] + delta[axis]).max(bounds.min[axis] + 0.001);
        }
    }
    bounds
}

pub fn visual_bounds(scene: &Scene, ids: &[Id]) -> Result<Aabb, String> {
    visual_bounds_in(&SceneView::new(scene), ids)
}
/// `visual_bounds` over an already evaluated hierarchy, for many boxes in one scene.
pub fn visual_bounds_in(view: &SceneView, ids: &[Id]) -> Result<Aabb, String> {
    visual_bounds_turned(view, ids, Quat::IDENTITY)
}
/// [`visual_bounds_in`] along the scene's axes turned by `turn`: the box, in those axes, of the
/// points `turn` brings back from the scene, as an object turned by `turn` sees them. Its
/// centre goes back to the scene through `turn`.
pub fn visual_bounds_turned(view: &SceneView, ids: &[Id], turn: Quat) -> Result<Aabb, String> {
    let back = Mat4::from_quat(turn.inverse());
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for id in ids {
        let e = view.entity(id).ok_or("Peça não encontrada")?;
        if !e.has_geometry() || e.camera.is_some() || e.ui.is_some() {
            continue;
        }
        let world = view.world_matrix(id)?;
        if !world.is_finite() || world.determinant().abs() < 1e-8 {
            return Err(
                "A transformação não pode ser invertida. Ajuste as escalas da peça e dos pais."
                    .into(),
            );
        }
        let seen = back * world;
        for point in shape_points(e) {
            let p = seen.transform_point3(point);
            min = min.min(p);
            max = max.max(p);
        }
    }
    if !min.is_finite() || !max.is_finite() {
        return Err(
            "Sem geometria própria. Use Ajustar ao grupo/filhos e escolha as peças.".into(),
        );
    }
    // Flat geometry still needs a positive depth for the existing 2D collider schema.
    Ok(Aabb::from_center_half(
        (min + max) * 0.5,
        ((max - min) * 0.5).max(Vec3::splat(0.0005)),
    ))
}

/// Points that bound an object's own shape in its local space: a mesh's vertices, or the
/// corners of its dimensions, flat shapes having no depth along their normal.
fn shape_points(e: &Entity) -> Vec<Vec3> {
    if let Some(mesh) = &e.mesh {
        return mesh
            .data()
            .vertices
            .iter()
            .map(|vertex| Vec3::from(vertex.position))
            .collect();
    }
    let mut half = Vec3::from(e.dimensions) * 0.5;
    match e.primitive {
        Some(Primitive::Plane | Primitive::Disc) => half.y = 0.,
        Some(Primitive::Rectangle | Primitive::Sprite | Primitive::Circle) => half.z = 0.,
        _ => {}
    }
    let mut corners = Vec::with_capacity(8);
    for x in [-1., 1.] {
        for y in [-1., 1.] {
            for z in [-1., 1.] {
                corners.push(half * Vec3::new(x, y, z));
            }
        }
    }
    corners
}

/// The size of the box that bounds `e`'s own shape in its local space (see `shape_points`);
/// 0 on every side without a shape.
pub fn shape_size(e: &Entity) -> [f32; 3] {
    let (min, max) = shape_points(e).into_iter().fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(min, max), p| (min.min(p), max.max(p)),
    );
    let side = max - min;
    if side.is_finite() {
        side.into()
    } else {
        [0.; 3]
    }
}

/// Smallest side of a fitted box, so a flat shape (a plane) still gets a valid collider.
pub(crate) const FIT_MIN_SIZE: f32 = 0.001;

/// Whether a box collider of `size`, in `e`'s axes under the world `scale`, wraps `e`'s own
/// shape as [`fit_collider`] does, or as a box the size of its dimensions does: each side the
/// shape's, plus the same metres on every side (the margin, 0 or more). Along a flat shape's
/// normal (a plane's height) the box may have any size, since the fit only keeps it valid.
pub fn fits_shape(e: &Entity, size: [f32; 3], scale: Vec3) -> bool {
    let (min, max) = shape_points(e).into_iter().fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(min, max), p| (min.min(p), max.max(p)),
    );
    let side = max - min;
    let mut margin = None;
    for axis in 0..3 {
        if !side[axis].is_finite() || side[axis] < FIT_MIN_SIZE {
            continue;
        }
        // Metres on each side, in the world.
        let room = (size[axis] - side[axis]) * scale[axis] * 0.5;
        let tolerance = 1e-4 * (1. + side[axis] * scale[axis]);
        match margin {
            _ if room < -tolerance => return false,
            None => margin = Some(room),
            Some(first) if (room - first).abs() > tolerance => return false,
            Some(_) => {}
        }
    }
    margin.is_some()
}

/// The shape [`fit_collider`] gives a 3D collider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitShape {
    /// A box in the object's axes; the only shape of a 2D collider.
    Box,
    /// A sphere at the center of the pieces, its radius their largest half side.
    Sphere,
    /// An upright capsule (Y axis), as wide as the larger horizontal side.
    Capsule,
    /// The convex hull of the object's own shape (Convexo da peça).
    Convex,
    /// The triangles of the object's own shape, openings kept (Malha estática da peça).
    Mesh,
    /// What suits the piece ([`auto_shape`]).
    Auto,
}

/// What [`FitShape::Auto`] gives: a box for cubes, planes and, with `children`, groups; a
/// sphere for spheres that stay round, with equal sides and a uniform world `scale`; the
/// convex hull for stretched spheres, cylinders, cones, pyramids, icospheres and beveled cubes;
/// the triangles for tubes, toruses, discs and editable meshes.
pub fn auto_shape(e: &Entity, children: bool, scale: Vec3) -> FitShape {
    if children {
        return FitShape::Box;
    }
    if e.mesh.is_some() {
        return FitShape::Mesh;
    }
    match e.primitive {
        Some(Primitive::Sphere) if uniform(Vec3::from(e.dimensions)) && uniform(scale) => {
            FitShape::Sphere
        }
        Some(
            Primitive::Sphere
            | Primitive::Cylinder
            | Primitive::Cone
            | Primitive::Pyramid
            | Primitive::Icosphere
            | Primitive::BeveledCube,
        ) => FitShape::Convex,
        // A hole through the middle, or no thickness for a hull to wrap.
        Some(Primitive::Tube | Primitive::Torus | Primitive::Disc) => FitShape::Mesh,
        _ => FitShape::Box,
    }
}

/// Whether the three axes are the same but for f32 rounding, as spheres and capsules need of
/// the world scale.
fn uniform(v: Vec3) -> bool {
    v.max_element() - v.min_element() <= 1e-5
}

/// Fits the collider of `id` to its shape or, with `children`, to its shape and every piece
/// under it, as the editor's Ajustar ao objeto and Ajustar ao grupo/filhos do (cameras and
/// interface elements left out), with `margin` metres more on every side. `shape` is what the
/// 3D collider becomes (by default, the shape it has); only the shape and center change, so a
/// sensor stays a sensor and the filter, surface and switch stay as they are:
/// - a box stays turned with the object and takes the box of the pieces in the object's own
///   axes, its size and center; the 2D box collider takes their world box;
/// - a sphere is centered on that box, its radius the box's largest half side, and a capsule
///   stands along the object's Y, as wide as the larger of X and Z and as tall as the box (at
///   least its width); both need a uniform scale;
/// - convex and mesh take the object's own shape, as the editor's Convexo da peça and Malha
///   estática da peça, with no margin and not the pieces under it.
///
/// The 3D character's body is refused. Answers a note for a sphere around a stretched shape,
/// which reaches past it along its shorter sides.
pub fn fit_collider(
    scene: &mut Scene,
    id: &str,
    children: bool,
    margin: f32,
    shape: Option<FitShape>,
) -> Result<Option<String>, String> {
    if !margin.is_finite() || margin < 0. {
        return Err("margin precisa ser um número finito de metros, 0 ou mais".into());
    }
    let e = scene
        .entity(id)
        .ok_or_else(|| format!("Objeto {id} não existe nesta cena"))?;
    let name = e.name.clone();
    if e.character3d.is_some() {
        return Err(format!(
            "{name} é um Personagem 3D: a colisão dele é o corpo (character3d.body), com altura \
             e raio próprios, que se mudam com update_entity"
        ));
    }
    let current = match e.physics3d.as_ref().map(|c| &c.shape) {
        Some(CollisionShape::Box { .. }) => Some(FitShape::Box),
        Some(CollisionShape::Sphere { .. }) => Some(FitShape::Sphere),
        Some(CollisionShape::Capsule { .. }) => Some(FitShape::Capsule),
        Some(CollisionShape::Convex { .. }) => Some(FitShape::Convex),
        Some(CollisionShape::TriMesh { .. }) => Some(FitShape::Mesh),
        None if e.collider.is_some() => None,
        None => {
            return Err(format!(
                "{name} não tem colisor: adicione um com add_component (collider3d ou sensor3d \
                 numa cena 3D, collider2d ou sensor2d numa cena 2D)"
            ));
        }
    };
    // None: the 2D box collider.
    let wanted = match (current, shape) {
        (None, None | Some(FitShape::Box | FitShape::Auto)) => None,
        (None, Some(_)) => {
            return Err(format!(
                "O colisor de {name} é 2D, sempre uma caixa: shape aceita box ou auto"
            ));
        }
        (Some(_), Some(FitShape::Auto)) => Some(auto_shape(
            e,
            children,
            physical_scale(invertible_world(scene, id)?),
        )),
        (Some(current), shape) => Some(shape.unwrap_or(current)),
    };
    if let Some(convex @ (FitShape::Convex | FitShape::Mesh)) = wanted {
        let label = if convex == FitShape::Convex {
            "convex"
        } else {
            "mesh"
        };
        if children {
            return Err(format!(
                "O colisor {label} usa a forma do próprio {name}, sem as peças dentro dele; para \
                 envolvê-las, use shape box, sphere ou capsule com children: true"
            ));
        }
        if margin > 0. {
            return Err(format!(
                "O colisor {label} segue a forma da peça e não leva margin; para uma folga, use \
                 shape box, sphere ou capsule"
            ));
        }
        if !e.has_geometry() {
            return Err(format!(
                "{name} não tem forma própria para o colisor {label}; com children: true, shape \
                 box, sphere ou capsule envolvem as peças dentro dele"
            ));
        }
        let generated = generate_collider(e, convex == FitShape::Convex)
            .map_err(|error| format!("{name}: {error}"))?;
        let collider = scene
            .entity_mut(id)
            .and_then(|e| e.physics3d.as_mut())
            .ok_or("Objeto sem colisor")?;
        collider.shape = generated.shape;
        collider.center = [0.; 3];
        return Ok(None);
    }
    let ids = if children {
        scene.descendants(id)
    } else {
        vec![id.to_owned()]
    };
    let pieces: Vec<Id> = ids
        .into_iter()
        .filter(|piece| {
            scene
                .entity(piece)
                .is_some_and(|e| e.has_geometry() && e.camera.is_none() && e.ui.is_none())
        })
        .collect();
    if pieces.is_empty() {
        return Err(if children {
            format!("Nem {name} nem as peças dentro dele têm forma para o colisor envolver")
        } else {
            format!(
                "{name} não tem forma própria; com children: true, o colisor envolve as peças \
                 dentro dele"
            )
        });
    }
    let Some(wanted) = wanted else {
        let mut bounds = visual_bounds(scene, &pieces)?;
        bounds.min -= Vec3::splat(margin);
        bounds.max += Vec3::splat(margin);
        return set_collider_bounds(scene, id, bounds).map(|()| None);
    };
    let world = invertible_world(scene, id)?;
    let scale = physical_scale(world);
    if wanted != FitShape::Box && !uniform(scale) {
        return Err(format!(
            "{name} tem escala não uniforme no mundo ({}, {}, {}), e esfera e cápsula exigem \
             escala uniforme; use box ou convex",
            scale.x, scale.y, scale.z
        ));
    }
    let inverse = world.inverse();
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for piece in &pieces {
        // The object's own shape is read as it is, without the rounding of the matrices.
        let into = if piece == id {
            Mat4::IDENTITY
        } else {
            inverse * invertible_world(scene, piece)?
        };
        for point in shape_points(scene.entity(piece).ok_or("Peça não encontrada")?) {
            let p = into.transform_point3(point);
            min = min.min(p);
            max = max.max(p);
        }
    }
    // The margin is in metres of the world; the shape is in the object's scaled axes.
    let room = Vec3::splat(margin) / scale;
    let size = (max - min).max(Vec3::splat(FIT_MIN_SIZE)) + room * 2.;
    let center = (min + max) * 0.5;
    if !size.is_finite() || !center.is_finite() {
        return Err("Não foi possível medir as peças para o colisor".into());
    }
    let half = size * 0.5;
    // A sphere around a stretched shape reaches past it along its shorter sides.
    let note =
        (wanted == FitShape::Sphere && half.min_element() < half.max_element() * 0.99).then(|| {
            let world = |v: f32| (v * scale.x * 1000.).round() / 1000.;
            format!(
                "{name}: a esfera tem raio igual à maior meia-medida da forma ({} m) e passa \
                 além dela nos lados menores (meias-medidas {} × {} × {} m); shape auto ou \
                 convex seguem a forma",
                world(half.max_element()),
                world(half.x),
                world(half.y),
                world(half.z)
            )
        });
    let shape = match wanted {
        FitShape::Sphere => CollisionShape::Sphere {
            radius: half.max_element(),
        },
        FitShape::Capsule => {
            let radius = half.x.max(half.z);
            CollisionShape::Capsule {
                height: size.y.max(radius * 2.),
                radius,
            }
        }
        _ => CollisionShape::Box {
            size: size.to_array(),
        },
    };
    let collider = scene
        .entity_mut(id)
        .and_then(|e| e.physics3d.as_mut())
        .ok_or("Objeto sem colisor")?;
    collider.shape = shape;
    collider.center = center.to_array();
    Ok(note)
}

/// World box of what `id` and its children show, hidden pieces included. Cameras, interface
/// elements and pieces squashed to nothing add nothing; None when nothing is left.
pub fn shown_bounds(view: &SceneView, id: &str) -> Option<Aabb> {
    let shown: Vec<Id> = view
        .descendants(id)
        .into_iter()
        .filter(|id| {
            view.entity(id)
                .is_some_and(|e| e.has_geometry() && e.camera.is_none() && e.ui.is_none())
                && view
                    .world_matrix(id)
                    .is_ok_and(|m| m.is_finite() && m.determinant().abs() >= 1e-8)
        })
        .collect();
    if shown.is_empty() {
        return None;
    }
    visual_bounds_in(view, &shown).ok()
}

/// World box of a 3D collider placed by `world`, and the world point of its center, as the
/// physics world places them: the center and the shape follow the whole matrix, and spheres
/// and capsules scale their radius by its (uniform) scale. Disabled colliders and sensors
/// have the same box.
pub fn collider3d_bounds(collider: &Collider3d, world: Mat4) -> Result<(Aabb, Vec3), String> {
    if !world.is_finite() {
        return Err("Transformação inválida no colisor.".into());
    }
    let center = Vec3::from(collider.center);
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let mut add = |point: Vec3, reach: f32| {
        min = min.min(point - reach);
        max = max.max(point + reach);
    };
    let radius = |r: f32| r * physical_scale(world).max_element();
    match &collider.shape {
        CollisionShape::Box { size } => {
            let half = Vec3::from(*size) * 0.5;
            for x in [-1., 1.] {
                for y in [-1., 1.] {
                    for z in [-1., 1.] {
                        add(
                            world.transform_point3(center + half * Vec3::new(x, y, z)),
                            0.,
                        );
                    }
                }
            }
        }
        CollisionShape::Sphere { radius: r } => add(world.transform_point3(center), radius(*r)),
        CollisionShape::Capsule { height, radius: r } => {
            let tip = Vec3::Y * (height * 0.5 - r).max(0.);
            for end in [center - tip, center + tip] {
                add(world.transform_point3(end), radius(*r));
            }
        }
        CollisionShape::Convex { geometry } | CollisionShape::TriMesh { geometry } => {
            for vertex in &geometry.vertices {
                add(world.transform_point3(center + Vec3::from(*vertex)), 0.);
            }
        }
    }
    if !min.is_finite() || !max.is_finite() {
        return Err("Colisor sem geometria.".into());
    }
    Ok((Aabb { min, max }, world.transform_point3(center)))
}

fn check_tracks(scene: &Scene, ids: &std::collections::HashSet<Id>) -> Result<(), String> {
    let affected: Vec<_> = scene
        .entities
        .iter()
        .flat_map(|e| e.clips.iter().map(move |c| (e, c)))
        .filter(|(_, c)| {
            c.tracks
                .iter()
                .any(|t| ids.contains(&t.target) && !t.keyframes.is_empty())
        })
        .map(|(e, c)| format!("{} / {}", e.name, c.name))
        .collect();
    if affected.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Alteração estrutural bloqueada: afetaria {}. A preservação de toda a interpolação ainda não é suportada. Faça uma cópia sem essas trilhas antes de reorganizar articulações.",
            affected.join(", ")
        ))
    }
}

pub fn check_reparent_animation(
    scene: &Scene,
    id: &str,
    parent: Option<&str>,
) -> Result<(), String> {
    if scene.entity(id).and_then(|e| e.parent.as_deref()) == parent {
        return Ok(());
    }
    let mut ids: std::collections::HashSet<_> = scene.descendants(id).into_iter().collect();
    for start in [scene.entity(id).and_then(|e| e.parent.as_deref()), parent] {
        let mut current = start;
        let mut visited = std::collections::HashSet::new();
        while let Some(p) = current {
            if !visited.insert(p) {
                return Err("Ciclo na hierarquia".into());
            }
            ids.insert(p.to_owned());
            current = scene.entity(p).and_then(|e| e.parent.as_deref());
        }
    }
    check_tracks(scene, &ids)
}

/// Structural edit: exactly preserves the local matrix, hence all descendant world matrices.
pub fn move_pivot(scene: &mut Scene, id: &str, pivot: Vec3) -> Result<(), String> {
    if !pivot.is_finite() {
        return Err("Pivô inválido.".into());
    }
    invertible_world(scene, id)?;
    check_tracks(scene, &std::collections::HashSet::from([id.to_owned()]))?;
    let transform = &mut scene.entity_mut(id).ok_or("Objeto ausente")?.transform;
    let old = transform.matrix();
    let delta = old.transform_vector3(pivot - Vec3::from(transform.pivot));
    let mut next = transform.clone();
    next.position = (Vec3::from(transform.position) + delta).to_array();
    next.pivot = pivot.to_array();
    if !next.finite() || !next.matrix().abs_diff_eq(old, 0.0001) {
        return Err("Não foi possível preservar a montagem com essa transformação.".into());
    }
    *transform = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collider_pivot_and_fit_commands_roundtrip_as_deltas() {
        use crate::{edit_history::CommandHistory, texture_cache::TextureCache};
        let (scene, id, _) = fixture();
        let mut project = Project::new("Histórico");
        project.start_scene = scene.id.clone();
        project.scenes = vec![scene];
        let base = project.clone();
        let mut h = CommandHistory::new();
        let mut images = TextureCache::default();
        h.begin("Ajuste e pivô", &project, &images);
        let b = visual_bounds(&project.scenes[0], &project.scenes[0].descendants(&id)).unwrap();
        set_collider_bounds(&mut project.scenes[0], &id, b).unwrap();
        move_pivot(&mut project.scenes[0], &id, Vec3::new(0., 1., 0.)).unwrap();
        h.commit(&project, &mut images).unwrap();
        let after = project.clone();
        assert_eq!(h.undo_len(), 1);
        h.undo(&mut project, &mut images).unwrap();
        assert_eq!(project, base);
        h.redo(&mut project, &mut images).unwrap();
        assert_eq!(project, after);
    }
    use crate::animation::{Clip, Interpolation, Keyframe, sample_clip};
    fn fixture() -> (Scene, Id, Id) {
        let mut s = Scene::new("Montagem", SceneKind::ThreeD);
        let mut p = Entity::new("Pai", None);
        p.transform.position = [2., -1., 3.];
        p.transform.scale = [-2., 3., 1.];
        p.transform.rotation = [0.2, 0.5, -0.3];
        let mut e = Entity::new("Braço", Some(Primitive::Cube));
        e.parent = Some(p.id.clone());
        e.transform.pivot = [0.2, 0.5, 0.];
        e.transform.rotation = [0., 0., 0.6];
        e.collider = Some(Collider::default());
        let mut child = Entity::new("Mão", Some(Primitive::Sphere));
        child.parent = Some(e.id.clone());
        child.transform.position = [0., -1.2, 0.];
        child.collider = Some(Collider::default());
        let ids = (e.id.clone(), child.id.clone());
        s.entities.extend([p, e, child]);
        (s, ids.0, ids.1)
    }
    #[test]
    fn resize_opposite_edge_and_move_center_preserve_entities_and_flags() {
        let (mut scene, id, child) = fixture();
        let before = scene.clone();
        let b = collider_bounds(&scene, &id).unwrap();
        let next = resize_box(b, [1, 0, 0], Vec3::new(1.7, 9., 9.), Some(0.25));
        assert_eq!(next.min, b.min);
        assert_eq!(next.max.y, b.max.y);
        set_collider_bounds(&mut scene, &id, next).unwrap();
        let actual = collider_bounds(&scene, &id).unwrap();
        assert!(
            actual.min.abs_diff_eq(next.min, 0.0001) && actual.max.abs_diff_eq(next.max, 0.0001)
        );
        let moved = actual.translated(Vec3::new(2., -3., 1.));
        set_collider_bounds(&mut scene, &id, moved).unwrap();
        assert_eq!(
            scene.entity(&id).unwrap().transform,
            before.entity(&id).unwrap().transform
        );
        assert_eq!(
            scene.world_matrix(&child).unwrap(),
            before.world_matrix(&child).unwrap()
        );
        assert!(
            collider_bounds(&scene, &id)
                .unwrap()
                .min
                .abs_diff_eq(moved.min, 0.0001)
        );
        assert_eq!(
            scene
                .entity(&id)
                .unwrap()
                .collider
                .as_ref()
                .unwrap()
                .enabled,
            before
                .entity(&id)
                .unwrap()
                .collider
                .as_ref()
                .unwrap()
                .enabled
        );
        assert_eq!(
            resize_box(b, [-1, 0, 0], Vec3::splat(1000.), None).max,
            b.max
        );
    }
    #[test]
    fn pivot_preserves_matrices_children_colliders_and_static_animation_intervals() {
        let (mut scene, id, child) = fixture();
        let original = scene.clone();
        // Only the child is animated: changing its static ancestor pivot is exactly safe.
        let mut clip = Clip::new("Mão");
        for time in [0., 1.] {
            let mut pose = scene.entity(&child).unwrap().transform.clone();
            pose.rotation[0] = time;
            clip.insert_key(
                &child,
                Keyframe {
                    time,
                    transform: pose,
                    interpolation: Interpolation::Linear,
                },
            );
        }
        move_pivot(&mut scene, &id, Vec3::new(-0.7, 1.3, 0.4)).unwrap();
        for target in [&id, &child] {
            assert!(
                scene
                    .world_matrix(target)
                    .unwrap()
                    .abs_diff_eq(original.world_matrix(target).unwrap(), 0.0001)
            );
            assert!(
                collider_bounds(&scene, target)
                    .unwrap()
                    .min
                    .abs_diff_eq(collider_bounds(&original, target).unwrap().min, 0.0001)
            );
        }
        for time in [0.13, 0.37, 0.81] {
            let mut a = original.clone();
            let mut b = scene.clone();
            sample_clip(&mut a, &clip, time);
            sample_clip(&mut b, &clip, time);
            assert!(
                a.world_matrix(&child)
                    .unwrap()
                    .abs_diff_eq(b.world_matrix(&child).unwrap(), 0.0001)
            );
        }
        let old_world = scene.world_matrix(&id).unwrap();
        scene.entity_mut(&id).unwrap().transform.rotation[2] += 0.4;
        assert!(
            !scene
                .world_matrix(&id)
                .unwrap()
                .abs_diff_eq(old_world, 0.001)
        );
    }
    #[test]
    fn animated_structural_edits_and_singular_transforms_are_atomic() {
        let (mut scene, id, _) = fixture();
        let mut clip = Clip::new("Ataque");
        clip.insert_key(
            &id,
            Keyframe {
                time: 0.,
                transform: Transform::default(),
                interpolation: Interpolation::Linear,
            },
        );
        scene.entities[0].clips.push(clip);
        let original = scene.clone();
        assert!(
            move_pivot(&mut scene, &id, Vec3::X)
                .unwrap_err()
                .contains("Ataque")
        );
        assert_eq!(scene, original);
        assert!(
            scene
                .reparent(&id, None, true)
                .unwrap_err()
                .contains("Ataque")
        );
        assert_eq!(scene, original);
        scene.entities[0].transform.scale = [0., 1., 1.];
        let original = scene.clone();
        assert!(move_pivot(&mut scene, &id, Vec3::Y).is_err());
        assert_eq!(scene, original);
    }
    #[test]
    fn fit_nested_geometry_uses_extents_and_can_exclude_weapon() {
        let (mut scene, id, child) = fixture();
        let b = visual_bounds(&scene, &[id.clone(), child]).unwrap();
        let own = visual_bounds(&scene, std::slice::from_ref(&id)).unwrap();
        assert!(b.min.cmple(own.min).all() && b.max.cmpge(own.max).all());
        let mut sword = Entity::new("Espada", Some(Primitive::Cube));
        sword.parent = Some(id.clone());
        sword.transform.position = [15., 0., 0.];
        sword.dimensions = [4., 1., 1.];
        scene.entities.push(sword);
        let all = visual_bounds(&scene, &scene.descendants(&id)).unwrap();
        assert!((all.max - all.min).length() > (b.max - b.min).length());
        set_collider_bounds(&mut scene, &id, b).unwrap();
        let actual = collider_bounds(&scene, &id).unwrap();
        assert!(actual.min.abs_diff_eq(b.min, 0.0001) && actual.max.abs_diff_eq(b.max, 0.0001));
    }
    /// The box of each 3D shape touches the shape the physics world builds: a ray through the
    /// center along each axis meets it on the box's face.
    #[test]
    fn collider3d_bounds_touch_the_shapes_the_physics_world_builds() {
        use crate::physics3d::{CollisionGeometry, PhysicsWorld, QueryOptions};
        use std::sync::Arc;
        let mut scene = Scene::new("Formas", SceneKind::ThreeD);
        let mut parent = Entity::new("Pai", None);
        parent.transform.position = [3., 1., -2.];
        parent.transform.rotation = [0., 30f32.to_radians(), 0.];
        parent.transform.scale = [2.; 3];
        let child = |name: &str, shape: CollisionShape, center: [f32; 3], rotation: [f32; 3]| {
            let mut e = Entity::new(name, None);
            e.parent = Some(parent.id.clone());
            e.transform.rotation = rotation;
            e.transform.position = [1., 0., 0.5];
            e.physics3d = Some(Collider3d {
                shape,
                center,
                ..Default::default()
            });
            e
        };
        // 30° + 15°: the square box's corners lie on the axes through its center.
        let cube = child(
            "Caixa",
            CollisionShape::Box {
                size: [1., 0.5, 1.],
            },
            [0., 0.25, 0.],
            [0., 15f32.to_radians(), 0.],
        );
        let ball = child(
            "Bola",
            CollisionShape::Sphere { radius: 0.5 },
            [0., 1., 0.],
            [0.; 3],
        );
        let mut capsule = Entity::new("Cápsula", None);
        capsule.transform.position = [-4., 2., 1.];
        capsule.transform.rotation = [0., 0., 90f32.to_radians()];
        capsule.transform.scale = [2.; 3];
        capsule.physics3d = Some(Collider3d {
            shape: CollisionShape::Capsule {
                height: 2.,
                radius: 0.5,
            },
            ..Default::default()
        });
        let ids = [cube.id.clone(), ball.id.clone(), capsule.id.clone()];
        scene.entities.extend([parent, cube, ball, capsule]);
        for id in &ids {
            let world = scene.world_matrix(id).unwrap();
            let entity = scene.entity(id).unwrap();
            let (bounds, center) =
                collider3d_bounds(entity.physics3d.as_ref().unwrap(), world).unwrap();
            let mut physics = PhysicsWorld::new();
            physics.sync_entity(entity, world, None).unwrap();
            physics.flush();
            for axis in 0..3 {
                for sign in [-1f32, 1.] {
                    let mut direction = Vec3::ZERO;
                    direction[axis] = sign;
                    let middle = (bounds.min + bounds.max) * 0.5;
                    let hit = physics
                        .ray(
                            middle + direction * 50.,
                            -direction,
                            100.,
                            &QueryOptions::default(),
                        )
                        .unwrap()
                        .unwrap_or_else(|| panic!("{} missed", entity.name));
                    let face = if sign > 0. { bounds.max } else { bounds.min };
                    assert!(
                        (hit.point[axis] - face[axis]).abs() < 1e-3,
                        "{} axis {axis} sign {sign}: {} vs {}",
                        entity.name,
                        hit.point[axis],
                        face[axis]
                    );
                }
            }
            assert!(center.abs_diff_eq((bounds.min + bounds.max) * 0.5, 1e-4));
        }
        // Capsule tips: 2 m tall doubled, lying along X; the radius doubled too.
        let capsule = scene.entity(&ids[2]).unwrap();
        let (bounds, _) = collider3d_bounds(
            capsule.physics3d.as_ref().unwrap(),
            scene.world_matrix(&ids[2]).unwrap(),
        )
        .unwrap();
        assert!(
            bounds.min.abs_diff_eq(Vec3::new(-6., 1., 0.), 1e-4),
            "{bounds:?}"
        );
        assert!(
            bounds.max.abs_diff_eq(Vec3::new(-2., 3., 2.), 1e-4),
            "{bounds:?}"
        );
        // Convex and triangle geometry: every vertex, moved by the center and the matrix.
        let geometry = Arc::new(CollisionGeometry {
            vertices: vec![[0., 0., 0.], [1., 0., 0.], [0., 2., 0.], [0., 0., 3.]],
            triangles: vec![[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]],
            source_fingerprint: None,
        });
        let world =
            Mat4::from_translation(Vec3::new(1., 1., 1.)) * Mat4::from_scale(Vec3::splat(2.));
        for shape in [
            CollisionShape::Convex {
                geometry: geometry.clone(),
            },
            CollisionShape::TriMesh {
                geometry: geometry.clone(),
            },
        ] {
            let collider = Collider3d {
                shape,
                center: [0.5, 0., 0.],
                ..Default::default()
            };
            let (bounds, center) = collider3d_bounds(&collider, world).unwrap();
            assert!(
                bounds.min.abs_diff_eq(Vec3::new(2., 1., 1.), 1e-5),
                "{bounds:?}"
            );
            assert!(
                bounds.max.abs_diff_eq(Vec3::new(4., 5., 7.), 1e-5),
                "{bounds:?}"
            );
            assert!(center.abs_diff_eq(Vec3::new(2., 1., 1.), 1e-5));
        }
        assert!(collider3d_bounds(&Collider3d::default(), Mat4::from_scale(Vec3::NAN)).is_err());
    }
    #[test]
    fn shown_bounds_cover_children_and_skip_cameras_and_flattened_pieces() {
        let mut scene = Scene::new("Grupo", SceneKind::ThreeD);
        let group = Entity::new("Grupo", None);
        let mut a = Entity::new("A", Some(Primitive::Cube));
        a.parent = Some(group.id.clone());
        a.transform.position = [-2., 0., 0.];
        let mut b = Entity::new("B", Some(Primitive::Cube));
        b.parent = Some(group.id.clone());
        b.transform.position = [3., 0., 0.];
        b.visible = false;
        let mut camera = Entity::new("Câmera", Some(Primitive::Cube));
        camera.parent = Some(group.id.clone());
        camera.transform.position = [50., 0., 0.];
        camera.camera = Some(Camera::default());
        let mut flat = Entity::new("Achatada", Some(Primitive::Cube));
        flat.parent = Some(group.id.clone());
        flat.transform.position = [-40., 0., 0.];
        flat.transform.scale = [0., 1., 1.];
        let empty = Entity::new("Vazio", None);
        let (group_id, a_id, empty_id) = (group.id.clone(), a.id.clone(), empty.id.clone());
        scene.entities.extend([group, a, b, camera, flat, empty]);
        let view = SceneView::new(&scene);
        let bounds = shown_bounds(&view, &group_id).unwrap();
        assert!(
            bounds.min.abs_diff_eq(Vec3::new(-2.5, -0.5, -0.5), 1e-5),
            "{bounds:?}"
        );
        assert!(
            bounds.max.abs_diff_eq(Vec3::new(3.5, 0.5, 0.5), 1e-5),
            "{bounds:?}"
        );
        let own = shown_bounds(&view, &a_id).unwrap();
        assert_eq!(
            own,
            visual_bounds(&scene, std::slice::from_ref(&a_id)).unwrap()
        );
        assert!(shown_bounds(&view, &empty_id).is_none());
        assert!(shown_bounds(&view, "fantasma").is_none());
    }
    #[test]
    fn empty_invisible_group_uses_runtime_box_including_pivot_and_mirror() {
        for kind in [SceneKind::TwoD, SceneKind::ThreeD] {
            let mut scene = Scene::new("Caixas", kind);
            let mut parent = Entity::new("Pai", None);
            parent.transform.position = [3., 2., -1.];
            parent.transform.scale = [-2., 3., 1.5];
            let mut body = Entity::new("Personagem", None);
            body.parent = Some(parent.id.clone());
            body.visible = false;
            body.transform.pivot = [0.7, -0.4, 0.2];
            body.transform.rotation = [0., 0., 0.3];
            body.collider = Some(Collider {
                size: [2., 4., 1.],
                offset: [0.2, 0.5, 0.],
                ..Default::default()
            });
            let id = body.id.clone();
            scene.entities.extend([parent, body]);
            let matrix = scene.world_matrix(&id).unwrap();
            let (scale, _, _) = matrix.to_scale_rotation_translation();
            let expected = Aabb::from_center_half(
                matrix.transform_point3(Vec3::new(0.2, 0.5, 0.)),
                Vec3::new(2., 4., 1.) * scale.abs() * 0.5,
            );
            assert_eq!(collider_bounds(&scene, &id).unwrap(), expected);
            assert_eq!(crate::runtime::collider_box(&scene, &id), Some(expected));
            scene
                .entity_mut(&id)
                .unwrap()
                .collider
                .as_mut()
                .unwrap()
                .enabled = false;
            assert_eq!(collider_bounds(&scene, &id).unwrap(), expected);
            assert!(crate::runtime::collider_box(&scene, &id).is_none());
        }
    }
}
