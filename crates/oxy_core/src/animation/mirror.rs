//! Mirroring poses and clips across the owner's plane: which piece is whose other side (by
//! name, then by position), and the mirrored local transform of each.
//!
//! Exact for symmetric rigs: a piece and its partner at rest mirror each other (pivots
//! included), and each parent is itself a pair or a centre piece. Other rigs mirror the motion
//! from each piece's rest instead, so an asymmetric piece stays on its own side.
use super::keys::{check_times, piece_name, scope};
use super::pose::{Pose, PosePiece};
use super::{Clip, Track};
use crate::document::{Entity, Id, Primitive, Scene, Transform};
use crate::editing::angles_near;
pub use crate::geometry::mirror::Axis;
use glam::{Mat4, Vec3};
use std::collections::{HashMap, HashSet};

/// A side word and its other side, in lower case. Words that change only the last letter
/// (esquerdo, esquerda...) are each listed, so the gender and number stay.
const SIDE_WORDS: [(&str, &str); 6] = [
    ("esquerdo", "direito"),
    ("esquerda", "direita"),
    ("esquerdos", "direitos"),
    ("esquerdas", "direitas"),
    ("esq", "dir"),
    ("left", "right"),
];
/// One-letter sides, which count only as the first or the last word of a name, so that
/// "Braço e mão" has no side.
const SIDE_LETTERS: [(&str, &str); 2] = [("e", "d"), ("l", "r")];

fn other_side(word: &str, letters: bool) -> Option<&'static str> {
    let lower = word.to_lowercase();
    let table: &[(&str, &str)] = if letters { &SIDE_LETTERS } else { &SIDE_WORDS };
    table.iter().find_map(|&(a, b)| {
        if lower == a {
            Some(b)
        } else if lower == b {
            Some(a)
        } else {
            None
        }
    })
}

/// `replacement` (lower case) written in the case of `original`: ESQ→DIR, Esq→Dir, esq→dir.
fn in_case_of(original: &str, replacement: &str) -> String {
    let has_lower = original.chars().any(char::is_lowercase);
    let first_upper = original.chars().next().is_some_and(char::is_uppercase);
    if !has_lower && first_upper {
        replacement.to_uppercase()
    } else if first_upper {
        let mut chars = replacement.chars();
        chars
            .next()
            .map(|c| c.to_uppercase().chain(chars).collect())
            .unwrap_or_default()
    } else {
        replacement.to_owned()
    }
}

/// The words of a name as byte ranges: split at anything that is not a letter or a digit, at
/// a lower-case letter followed by an upper-case one (BraçoE, ArmL) and between letters and
/// digits.
fn words(name: &str) -> Vec<(usize, usize)> {
    let mut words = Vec::new();
    let mut start: Option<usize> = None;
    let mut previous: Option<char> = None;
    for (i, c) in name.char_indices() {
        if !c.is_alphanumeric() {
            if let Some(s) = start.take() {
                words.push((s, i));
            }
            previous = None;
            continue;
        }
        if let (Some(s), Some(p)) = (start, previous)
            && ((p.is_lowercase() && c.is_uppercase()) || (p.is_numeric() != c.is_numeric()))
        {
            words.push((s, i));
            start = Some(i);
        }
        start.get_or_insert(i);
        previous = Some(c);
    }
    if let Some(s) = start {
        words.push((s, name.len()));
    }
    words
}

/// The other side's name, or None when the name has no side. Side words, in any case and in
/// both directions: esquerdo/direito (and esquerda, esquerdos, esquerdas), esq/dir and
/// left/right; e/d and l/r only as the first or the last word and never right after a digit
/// ("Montagem 3D" has no side). Only the last side word changes, keeping its case.
pub fn side_name(name: &str) -> Option<String> {
    let words = words(name);
    let count = words.len();
    for (index, &(start, end)) in words.iter().enumerate().rev() {
        let word = &name[start..end];
        let edge = index == 0 || index + 1 == count;
        let after_digit = name[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_numeric);
        let other = other_side(word, false).or_else(|| {
            (edge && !after_digit && word.chars().count() == 1)
                .then(|| other_side(word, true))
                .flatten()
        });
        if let Some(other) = other {
            return Some(format!(
                "{}{}{}",
                &name[..start],
                in_case_of(word, other),
                &name[end..]
            ));
        }
    }
    None
}

/// Which piece of a model is whose other side. It is symmetric, and a piece without a partner
/// (a centre piece, or one left alone) is its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pairing {
    partner: HashMap<Id, Id>,
    unpaired: Vec<Id>,
}

impl Pairing {
    /// The other side of `id`, or `id` itself.
    pub fn partner<'a>(&'a self, id: &'a str) -> &'a str {
        self.partner.get(id).map_or(id, |p| p.as_str())
    }
    /// The pieces off the plane that found no partner, which mirror onto themselves: the ones
    /// to tell about ("Sem par").
    pub fn unpaired_off_centre(&self) -> &[Id] {
        &self.unpaired
    }
    fn pair(&mut self, a: &str, b: &str) {
        self.partner.insert(a.into(), b.into());
        self.partner.insert(b.into(), a.into());
    }
}

/// The reflection across the plane where `axis` is zero.
fn reflection(axis: Axis) -> Mat4 {
    let mut scale = Vec3::ONE;
    scale[axis as usize] = -1.;
    Mat4::from_scale(scale)
}

fn reflected(mut point: Vec3, axis: Axis) -> Vec3 {
    point[axis as usize] = -point[axis as usize];
    point
}

/// What two pieces must share to be each other's mirror by position.
fn shape(entity: &Entity) -> (Option<Primitive>, Option<(usize, usize)>) {
    (
        entity.primitive,
        entity
            .mesh
            .as_ref()
            .map(|m| (m.data().vertices.len(), m.data().faces.len())),
    )
}

/// The one piece of `pieces` called `name`: exactly, or else in any case.
fn named<'a>(pieces: &[&'a Entity], name: &str) -> Option<&'a Entity> {
    let one = |found: Vec<&'a Entity>| (found.len() == 1).then(|| found[0]);
    one(pieces.iter().copied().filter(|e| e.name == name).collect()).or_else(|| {
        let lower = name.to_lowercase();
        one(pieces
            .iter()
            .copied()
            .filter(|e| e.name.to_lowercase() == lower)
            .collect())
    })
}

/// Pairs the pieces under `owner` across the plane of its local `axis` through its origin.
/// First by name: a piece pairs with the one piece its side name names ([`side_name`]) when
/// that one's side name names it back. Then by position, for the pieces left: each piece's
/// origin at rest, in the owner's space, within a tolerance of 1% of the box of those origins
/// (at least 1 mm). A piece on the plane is a centre piece; another pairs with the nearest
/// piece at its mirrored place that has the same shape and the same parent (or its parent's
/// partner), when each is the other's nearest. The rest pair with nobody. The owner is the
/// mirror's frame and always its own.
pub fn pair_pieces(scene: &Scene, owner: &str, axis: Axis) -> Pairing {
    let mut pairing = Pairing::default();
    let order = scope(scene, owner);
    let pieces: Vec<&Entity> = order
        .iter()
        .skip(1)
        .filter_map(|id| scene.entity(id))
        .collect();
    let to_owner = scene
        .world_matrix(owner)
        .map(|m| m.inverse())
        .unwrap_or(Mat4::IDENTITY);
    let origins: HashMap<&str, Vec3> = pieces
        .iter()
        .filter_map(|e| {
            let world = scene.world_matrix(&e.id).ok()?;
            Some((
                e.id.as_str(),
                (to_owner * world).transform_point3(Vec3::ZERO),
            ))
        })
        .collect();
    let (low, high) = origins.values().fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(low, high), p| (low.min(*p), high.max(*p)),
    );
    let diagonal = if origins.is_empty() {
        0.
    } else {
        (high - low).length()
    };
    let tolerance = (diagonal * 0.01).max(0.001);
    let mut done: HashSet<&str> = HashSet::new();

    for piece in &pieces {
        if done.contains(piece.id.as_str()) {
            continue;
        }
        let Some(other) = side_name(&piece.name).and_then(|n| named(&pieces, &n)) else {
            continue;
        };
        if other.id == piece.id || done.contains(other.id.as_str()) {
            continue;
        }
        let back = side_name(&other.name).and_then(|n| named(&pieces, &n));
        if back.is_some_and(|b| b.id == piece.id) {
            pairing.pair(&piece.id, &other.id);
            done.insert(&piece.id);
            done.insert(&other.id);
        }
    }

    let depth: HashMap<&str, usize> = {
        let mut depth = HashMap::from([(owner, 0)]);
        for piece in &pieces {
            let d = piece
                .parent
                .as_deref()
                .and_then(|p| depth.get(p))
                .map_or(1, |d| d + 1);
            depth.insert(piece.id.as_str(), d);
        }
        depth
    };
    let off_centre = |id: &str| {
        origins
            .get(id)
            .is_some_and(|p| p[axis as usize].abs() > tolerance)
    };
    let mut levels: Vec<usize> = depth.values().copied().collect();
    levels.sort();
    levels.dedup();
    for level in levels {
        loop {
            let left: Vec<&Entity> = pieces
                .iter()
                .copied()
                .filter(|e| {
                    !done.contains(e.id.as_str())
                        && depth.get(e.id.as_str()) == Some(&level)
                        && off_centre(&e.id)
                })
                .collect();
            let nearest = |p: &Entity| -> Option<&str> {
                let target = reflected(origins[p.id.as_str()], axis);
                let parent = p.parent.as_deref().unwrap_or_default();
                left.iter()
                    .filter(|q| {
                        q.id != p.id
                            && shape(q) == shape(p)
                            && (q.parent == p.parent
                                || q.parent.as_deref() == Some(pairing.partner(parent)))
                    })
                    .map(|q| (q.id.as_str(), origins[q.id.as_str()].distance(target)))
                    .filter(|(_, distance)| *distance <= tolerance)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(id, _)| id)
            };
            let mut found = Vec::new();
            for p in &left {
                if let Some(q) = nearest(p)
                    && p.id.as_str() < q
                    && scene.entity(q).and_then(&nearest) == Some(p.id.as_str())
                {
                    found.push((p.id.as_str(), q));
                }
            }
            if found.is_empty() {
                break;
            }
            for (p, q) in found {
                let (Some(p), Some(q)) = (
                    pieces.iter().find(|e| e.id == p),
                    pieces.iter().find(|e| e.id == q),
                ) else {
                    continue;
                };
                pairing.pair(&p.id, &q.id);
                done.insert(&p.id);
                done.insert(&q.id);
            }
        }
    }

    pairing.unpaired = pieces
        .iter()
        .filter(|e| !done.contains(e.id.as_str()) && off_centre(&e.id))
        .map(|e| e.id.clone())
        .collect();
    pairing
}

/// The stored angles mirrored across the plane of `axis`: that axis keeps its angle and the
/// other two change sign (with S the reflection, S·Rx(a)Ry(b)Rz(c)·S = Rx(a)Ry(−b)Rz(−c) for X).
fn flipped(rotation: [f32; 3], axis: Axis) -> [f32; 3] {
    std::array::from_fn(|i| {
        if i == axis as usize {
            rotation[i]
        } else {
            -rotation[i] + 0.
        }
    })
}

/// Whether `partner_rest` is `source_rest` mirrored, its pivot included.
fn symmetric(source_rest: &Transform, partner_rest: &Transform, axis: Axis) -> bool {
    let near = |a: Vec3, b: Vec3| a.abs_diff_eq(b, 1e-4);
    let s = reflection(axis);
    let rotation = |t: &Transform| glam::Mat3::from_quat(t.quaternion());
    near(
        reflected(source_rest.position.into(), axis),
        partner_rest.position.into(),
    ) && near(
        reflected(source_rest.pivot.into(), axis),
        partner_rest.pivot.into(),
    ) && near(source_rest.scale.into(), partner_rest.scale.into())
        && (glam::Mat3::from_mat4(s) * rotation(source_rest) * glam::Mat3::from_mat4(s))
            .abs_diff_eq(rotation(partner_rest), 1e-4)
}

/// `transform` with the piece's own `pivot`, the way the game poses it.
fn posed(transform: &Transform, pivot: [f32; 3]) -> Mat4 {
    Transform {
        pivot,
        ..transform.clone()
    }
    .matrix()
}

/// The local transform around `pivot` whose matrix is `matrix`, with angles read near `near`;
/// None when it would need shear.
fn decompose(matrix: Mat4, pivot: [f32; 3], near: [f32; 3]) -> Option<Transform> {
    let found = Transform::from_matrix(matrix, pivot);
    let transform = Transform {
        rotation: angles_near(found.quaternion(), near),
        ..found
    };
    let size = matrix
        .to_cols_array()
        .iter()
        .fold(1_f32, |m, v| m.max(v.abs()));
    (transform.finite() && transform.matrix().abs_diff_eq(matrix, 1e-4 * size)).then_some(transform)
}

/// The local transform that mirrors `source` (a key of a piece whose rest is `source_rest`)
/// onto the partner whose rest is `partner_rest`, across the plane of `axis` in the parent's
/// space. When the rests mirror each other, pivots included, it is exact on the stored angles,
/// keeping their winding (X: position (−x, y, z), rotation (rx, −ry, −rz)). Otherwise the
/// motion from the source's rest is mirrored onto the partner's rest, S·(L·R⁻¹)·S·R, each
/// piece posed around its own pivot (never the one a key stored). The pivot is the partner's.
/// None when the result would need shear.
pub fn mirror_transform(
    source: &Transform,
    source_rest: &Transform,
    partner_rest: &Transform,
    axis: Axis,
) -> Option<Transform> {
    if symmetric(source_rest, partner_rest, axis) {
        let mut mirrored = source.clone();
        mirrored.position = reflected(source.position.into(), axis).to_array();
        mirrored.position[axis as usize] += 0.;
        mirrored.rotation = flipped(source.rotation, axis);
        mirrored.pivot = partner_rest.pivot;
        return Some(mirrored);
    }
    let s = reflection(axis);
    let matrix = s
        * posed(source, source_rest.pivot)
        * source_rest.matrix().inverse()
        * s
        * partner_rest.matrix();
    let near = std::array::from_fn(|i| {
        flipped(source.rotation, axis)[i] - flipped(source_rest.rotation, axis)[i]
            + partner_rest.rotation[i]
    });
    decompose(matrix, partner_rest.pivot, near)
}

/// The owner's own key `source` mirrored across its rest plane: the owner's local transform
/// lives in its parent's space, so the reflection is taken in its rest frame, R·S·R⁻¹·L·S
/// with R its rest matrix. A step along its own X comes out along its own −X, however it is
/// turned at rest. None when the result would need shear.
pub fn mirror_in_own_frame(source: &Transform, rest: &Transform, axis: Axis) -> Option<Transform> {
    let s = reflection(axis);
    let r = rest.matrix();
    let matrix = r * s * r.inverse() * posed(source, rest.pivot) * s;
    let motion: [f32; 3] = std::array::from_fn(|i| source.rotation[i] - rest.rotation[i]);
    let near = std::array::from_fn(|i| rest.rotation[i] + flipped(motion, axis)[i]);
    decompose(matrix, rest.pivot, near)
}

/// One key of piece `source` mirrored onto `partner`.
fn mirrored_key(
    scene: &Scene,
    owner: &str,
    source: &Entity,
    partner: &Entity,
    key: &Transform,
    axis: Axis,
) -> Result<Transform, String> {
    if source.id == owner {
        mirror_in_own_frame(key, &source.transform, axis)
    } else {
        mirror_transform(key, &source.transform, &partner.transform, axis)
    }
    .ok_or_else(|| {
        format!(
            "A peça {} ficaria deformada ao espelhar.",
            piece_name(scene, &partner.id)
        )
    })
}

/// The mirror of every piece of `pose` (those of `owner`), each written onto its partner and
/// all computed from the pose as given: a pose holding both sides swaps them, a centre piece
/// flips in place. The editor writes the result with [`super::pose::paste_pose`].
pub fn mirror_pose(
    scene: &Scene,
    owner: &str,
    pose: &Pose,
    pairing: &Pairing,
    axis: Axis,
) -> Result<Pose, String> {
    let scope: HashSet<Id> = scope(scene, owner).into_iter().collect();
    let mut pieces = Vec::new();
    for piece in &pose.pieces {
        if !scope.contains(&piece.target) {
            continue;
        }
        let Some(source) = scene.entity(&piece.target) else {
            continue;
        };
        let partner = scene
            .entity(pairing.partner(&piece.target))
            .unwrap_or(source);
        pieces.push(PosePiece {
            target: partner.id.clone(),
            name: partner.name.clone(),
            transform: mirrored_key(scene, owner, source, partner, &piece.transform, axis)?,
        });
    }
    Ok(Pose { pieces })
}

/// What [`mirror_clip`] tells: the pieces off the plane with no partner, which mirrored onto
/// themselves ("Sem par"), and the pieces whose tracks it left as they were because they are
/// not under the owner. Both are names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MirrorReport {
    pub unpaired: Vec<String>,
    pub outside: Vec<String>,
}

/// Mirrors `clip` in place across the plane of `owner`'s `axis` ([`pair_pieces`]): each
/// piece's new track is the mirror of its partner's old one, so the two sides swap (a piece
/// whose partner had no track loses its own). Times, Hold flags and markers stay. Tracks of
/// pieces not under the owner are left as they were and named in the report.
pub fn mirror_clip(
    clip: &mut Clip,
    scene: &Scene,
    owner: &str,
    axis: Axis,
) -> Result<MirrorReport, String> {
    let scope: HashSet<Id> = scope(scene, owner).into_iter().collect();
    if !clip
        .tracks
        .iter()
        .any(|t| scope.contains(&t.target) && !t.keyframes.is_empty())
    {
        return Err("A animação não tem quadros para espelhar.".into());
    }
    let pairing = pair_pieces(scene, owner, axis);
    let mut report = MirrorReport::default();
    let mut next = clip.clone();
    for (index, track) in clip.tracks.iter().enumerate() {
        let source = scene.entity(&track.target);
        let Some(source) = source.filter(|_| scope.contains(&track.target)) else {
            report.outside.push(piece_name(scene, &track.target));
            continue;
        };
        let partner = scene
            .entity(pairing.partner(&track.target))
            .unwrap_or(source);
        let mut keyframes = Vec::with_capacity(track.keyframes.len());
        for key in &track.keyframes {
            let mut key = key.clone();
            key.transform = mirrored_key(scene, owner, source, partner, &key.transform, axis)?;
            keyframes.push(key);
        }
        next.tracks[index] = Track {
            target: partner.id.clone(),
            keyframes,
        };
    }
    let mut targets = HashSet::new();
    if !next
        .tracks
        .iter()
        .all(|t| targets.insert(t.target.as_str()))
    {
        return Err(
            "Duas peças ficariam com a mesma trilha ao espelhar; nada foi alterado.".into(),
        );
    }
    report.unpaired = pairing
        .unpaired_off_centre()
        .iter()
        .filter(|id| clip.tracks.iter().any(|t| t.target == **id))
        .map(|id| piece_name(scene, id))
        .collect();
    check_times(&next)?;
    *clip = next;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_names() {
        let cases = [
            ("Braço Esquerdo", Some("Braço Direito")),
            ("Braço Esq", Some("Braço Dir")),
            ("BraçoE", Some("BraçoD")),
            ("Perna_D", Some("Perna_E")),
            ("arm.L", Some("arm.R")),
            ("LeftHand", Some("RightHand")),
            ("Hand_Right", Some("Hand_Left")),
            ("Montagem 3D", None),
            ("Braço e mão", None),
            ("ESQ", Some("DIR")),
            ("pé esquerda", Some("pé direita")),
            ("Mão", None),
        ];
        for (name, other) in cases {
            assert_eq!(side_name(name).as_deref(), other, "{name}");
        }
    }

    #[test]
    fn the_exact_mirror_flips_signs_and_keeps_the_winding() {
        let rest = Transform {
            position: [-0.5, 1., 0.],
            pivot: [0.1, 0.2, 0.],
            ..Default::default()
        };
        let partner = Transform {
            position: [0.5, 1., 0.],
            pivot: [-0.1, 0.2, 0.],
            ..Default::default()
        };
        let key = Transform {
            position: [-0.7, 1.2, 0.3],
            rotation: [0.3, 7.0, -0.2],
            ..rest.clone()
        };
        let mirrored = mirror_transform(&key, &rest, &partner, Axis::X).unwrap();
        assert_eq!(mirrored.position, [0.7, 1.2, 0.3]);
        assert_eq!(mirrored.rotation, [0.3, -7.0, 0.2]);
        assert_eq!(mirrored.pivot, partner.pivot);
        assert_eq!(
            mirror_transform(&mirrored, &partner, &rest, Axis::X).unwrap(),
            key
        );
    }

    #[test]
    fn a_centre_piece_with_its_pivot_off_the_plane_stays_at_rest() {
        let rest = Transform {
            position: [0.2, 0.8, 0.],
            pivot: [0.2, 0., 0.],
            ..Default::default()
        };
        let mirrored = mirror_transform(&rest, &rest, &rest, Axis::X).unwrap();
        assert!(Vec3::from(mirrored.position).abs_diff_eq(rest.position.into(), 1e-5));
        assert!(mirrored.matrix().abs_diff_eq(rest.matrix(), 1e-5));
    }
}
