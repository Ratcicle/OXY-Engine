//! Poses taken from a clip and written back into it: copying and pasting a pose, recording the
//! changes made with the gizmo or the pose card, and splitting turns of more than half a turn.
use super::keys::{FRAME, KeyRef, KeySelection, check_times, match_piece, piece_name, scope};
use super::{Clip, Interpolation, Keyframe, SAME_INSTANT, Track, sample_track, snap};
use crate::document::{Id, Scene, Transform};
use crate::editing::angles_near;
use glam::Vec3;
use std::collections::HashSet;
use std::f32::consts::{FRAC_PI_2, TAU};

/// The local transforms of some pieces at one instant.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub pieces: Vec<PosePiece>,
}

/// One piece of a [`Pose`]: its local transform, and its name to find the same piece in another
/// copy of the model.
#[derive(Clone, Debug, PartialEq)]
pub struct PosePiece {
    pub target: Id,
    pub name: String,
    pub transform: Transform,
}

/// The time `clip` shows at `time`: wrapped when it loops, otherwise held within it, as
/// [`super::sample_clip`] reads it.
pub fn clip_time(clip: &Clip, time: f32) -> f32 {
    if clip.looping && clip.duration > 0. {
        time.rem_euclid(clip.duration)
    } else {
        time.clamp(0., clip.duration.max(0.))
    }
}

/// The track `sample_clip` would pose `target` with: the last that animates it.
pub(super) fn track_of<'a>(clip: &'a Clip, target: &str) -> Option<&'a Track> {
    clip.tracks.iter().rev().find(|t| t.target == target)
}

/// Each of `pieces` as `clip` poses it at `time`, or at rest when the clip does not animate it,
/// around the piece's own pivot as the game poses it. Pieces the scene lacks are left out.
/// The editor lays its provisional pose over the result, so that what is copied is what the
/// screen shows.
pub fn pose_at(scene: &Scene, clip: &Clip, pieces: &[Id], time: f32) -> Pose {
    let time = clip_time(clip, time);
    let pieces = pieces
        .iter()
        .filter_map(|id| {
            let entity = scene.entity(id)?;
            let transform = track_of(clip, id)
                .and_then(|track| sample_track(track, time))
                .map(|mut pose| {
                    pose.pivot = entity.transform.pivot;
                    pose
                })
                .unwrap_or_else(|| entity.transform.clone());
            Some(PosePiece {
                target: id.clone(),
                name: entity.name.clone(),
                transform,
            })
        })
        .collect();
    Pose { pieces }
}

/// The instant a pose is written at: `time` on the grid, within the clip. Refused past its end.
fn write_time(clip: &Clip, time: f32) -> Result<f32, String> {
    if !time.is_finite() || time > clip.duration + SAME_INSTANT {
        return Err("O cursor está depois do fim da animação.".into());
    }
    Ok(snap(time).clamp(0., clip.duration))
}

/// How the angles of a written key are wound to follow its track. Poses sampled on a Linear
/// segment read their angles within ±180° (`interpolate` goes through Euler angles), so stored
/// as they come they can sit a whole turn away from their neighbours and read as a long turn
/// that was never there (see [`long_turns`]); on a Smooth segment, which follows the stored
/// angles, they would spin a whole turn.
#[derive(Clone, Copy)]
enum Winding<'a> {
    /// A pose: the rotation, at the angles nearest the track's.
    Pose,
    /// A change from `before`, the pose shown on screen: `before` wound to the track, plus
    /// the angles the gesture added, so a turn typed on purpose (0° to 360°) stays.
    Change(&'a Transform),
}

/// The angles `transform` is stored with next to `near`, the rotation of the key it replaces
/// or else of its neighbour in the track. Angles already wound to the track keep their exact
/// values.
fn wound(transform: &Transform, near: [f32; 3], winding: Winding) -> [f32; 3] {
    let angles = match winding {
        Winding::Pose => angles_near(transform.quaternion(), near),
        Winding::Change(before) => {
            let start = angles_near(before.quaternion(), near);
            std::array::from_fn(|i| start[i] + transform.rotation[i] - before.rotation[i])
        }
    };
    let same = angles
        .iter()
        .zip(transform.rotation)
        .all(|(a, b)| (a - b).abs() < 1e-4);
    if same { transform.rotation } else { angles }
}

/// Writes `transform` for `target` at `time`: over the key of its track at `cursor` (within
/// [`SAME_INSTANT`]), or else over the one within `within` of `time`, keeping that key's time
/// and interpolation; otherwise as a new key that interpolates as the key before it (Linear
/// when none). The angles are wound to the track as `winding` says, and the pivot becomes the
/// piece's own. Returns the key's time.
fn write_key(
    clip: &mut Clip,
    scene: &Scene,
    target: &str,
    (cursor, time): (f32, f32),
    transform: &Transform,
    within: f32,
    winding: Winding,
) -> f32 {
    let mut transform = transform.clone();
    if let Some(entity) = scene.entity(target) {
        transform.pivot = entity.transform.pivot;
    }
    let track = clip.tracks.iter_mut().find(|t| t.target == target);
    if let Some(track) = track {
        let nearest_to = |at: f32, within: f32| {
            track
                .keyframes
                .iter()
                .enumerate()
                .filter(|(_, k)| (k.time - at).abs() < within)
                .min_by(|a, b| (a.1.time - at).abs().total_cmp(&(b.1.time - at).abs()))
                .map(|(i, _)| i)
        };
        let replaced = nearest_to(cursor, SAME_INSTANT).or_else(|| nearest_to(time, within));
        if let Some(index) = replaced {
            let key = &mut track.keyframes[index];
            transform.rotation = wound(&transform, key.transform.rotation, winding);
            key.transform = transform;
            return key.time;
        }
        let neighbour = track
            .keyframes
            .iter()
            .rev()
            .find(|k| k.time < time)
            .or_else(|| track.keyframes.iter().find(|k| k.time > time));
        // Inside a Smooth segment the curve's own angles carry the track's winding, which the
        // key before cannot tell: halfway from 0° to 360° is 180°, as near 0° as −180° is.
        let near = neighbour.map(|n| match sample_track(track, time) {
            Some(curve) if n.interpolation == Interpolation::Smooth && n.time < time => {
                curve.rotation
            }
            _ => n.transform.rotation,
        });
        if let Some(near) = near {
            transform.rotation = wound(&transform, near, winding);
        }
    }
    let interpolation = clip
        .tracks
        .iter()
        .find(|t| t.target == target)
        .and_then(|t| t.keyframes.iter().rev().find(|k| k.time < time))
        .map_or(Interpolation::Linear, |k| k.interpolation);
    clip.insert_key(
        target,
        Keyframe {
            time,
            transform,
            interpolation,
        },
    );
    time
}

/// Writes `pose` into `clip` at `time` (on the grid), creating or replacing keys, and returns
/// the keys written. As recording does, a track's key at the cursor, or else within half a
/// frame of its grid time, is replaced (its time and interpolation stay), so a key off the
/// grid under the cursor gets no twin beside it. Each piece of the pose goes to the same piece
/// among those of `owner`, or else to the one piece there with its name; with `onto` given,
/// only pieces in it are written, and a pose of one piece pasted onto one other piece goes to
/// that piece. The angles are wound to each track. The editor moves its cursor to the time of
/// the returned keys.
pub fn paste_pose(
    clip: &mut Clip,
    scene: &Scene,
    owner: &str,
    pose: &Pose,
    onto: &[Id],
    time: f32,
) -> Result<KeySelection, String> {
    let cursor = time;
    let time = write_time(clip, time)?;
    let scope = scope(scene, owner);
    let mut targets: Vec<(Id, &Transform)> = Vec::new();
    let retarget = match (pose.pieces.as_slice(), onto) {
        ([piece], [one]) if scope.contains(one) => {
            let found = match_piece(scene, &scope, &piece.target, &piece.name);
            (found.as_deref() != Some(one.as_str())).then(|| (one.clone(), &piece.transform))
        }
        _ => None,
    };
    if let Some(target) = retarget {
        targets.push(target);
    } else {
        for piece in &pose.pieces {
            let Some(target) = match_piece(scene, &scope, &piece.target, &piece.name) else {
                continue;
            };
            if (onto.is_empty() || onto.contains(&target))
                && !targets.iter().any(|(t, _)| *t == target)
            {
                targets.push((target, &piece.transform));
            }
        }
    }
    if targets.is_empty() {
        return Err("A pose copiada não tem peças deste modelo.".into());
    }
    let mut next = clip.clone();
    let mut written = Vec::new();
    for (target, transform) in targets {
        let time = write_key(
            &mut next,
            scene,
            &target,
            (cursor, time),
            transform,
            FRAME / 2.,
            Winding::Pose,
        );
        written.push(KeyRef { target, time });
    }
    check_times(&next)?;
    *clip = next;
    Ok(KeySelection::new(written, Vec::new()))
}

/// Writes `transform` as `target`'s key at `time`, as the editor's + Quadro-chave records the
/// pose on screen: over the key already there (within [`SAME_INSTANT`]), whose time and
/// interpolation stay, or else as a new key that interpolates as the key before it (Linear when
/// none), so recording inside a Suave run keeps it Suave. The transform is stored as given,
/// angles included, so a turn typed on purpose stays. Returns the key's time.
pub fn record_key(clip: &mut Clip, target: &str, time: f32, transform: Transform) -> f32 {
    let mut interpolation = Interpolation::Linear;
    if let Some(track) = clip.tracks.iter_mut().find(|t| t.target == target) {
        if let Some(key) = track
            .keyframes
            .iter_mut()
            .find(|k| (k.time - time).abs() < SAME_INSTANT)
        {
            key.transform = transform;
            return key.time;
        }
        if let Some(before) = track
            .keyframes
            .iter()
            .filter(|k| k.time < time)
            .max_by(|a, b| a.time.total_cmp(&b.time))
        {
            interpolation = before.interpolation;
        }
    }
    clip.insert_key(
        target,
        Keyframe {
            time,
            transform,
            interpolation,
        },
    );
    time
}

/// A piece moved on screen while recording: `before` is the pose shown when the gesture began.
#[derive(Clone, Debug, PartialEq)]
pub struct PoseChange {
    pub target: Id,
    pub before: Transform,
    pub after: Transform,
}

/// Records `changes` into `clip` at `time` (on the grid), as recording on move does, and
/// returns the keys written at that time, which the editor selects. A track with a key within
/// half a frame of the time has that key's transform replaced (its time and interpolation
/// stay); otherwise a key is added that interpolates as the one before it. A track the
/// recording creates past the start (or finds without keys) also gets a key at 0 holding
/// `before`, so the start of the clip does not jump to the new pose. The angles follow the
/// track's winding plus what the gesture turned. Pieces outside `owner` are left out. The editor sets its
/// cursor to the returned time, so the piece follows the gizmo when the cursor was between
/// frames.
pub fn record_change(
    clip: &mut Clip,
    scene: &Scene,
    owner: &str,
    changes: &[PoseChange],
    time: f32,
) -> Result<KeySelection, String> {
    let cursor = time;
    let time = write_time(clip, time)?;
    let scope: HashSet<Id> = scope(scene, owner).into_iter().collect();
    let changes: Vec<&PoseChange> = changes
        .iter()
        .filter(|c| scope.contains(&c.target) && c.before != c.after && c.after.finite())
        .collect();
    if changes.is_empty() {
        return Err("Nenhuma peça deste modelo mudou.".into());
    }
    let mut next = clip.clone();
    let mut written = Vec::new();
    for change in changes {
        // A track left without keys starts over as a new one would.
        let created = next
            .tracks
            .iter()
            .find(|t| t.target == change.target)
            .is_none_or(|t| t.keyframes.is_empty());
        let at = write_key(
            &mut next,
            scene,
            &change.target,
            (cursor, time),
            &change.after,
            FRAME / 2.,
            Winding::Change(&change.before),
        );
        if created && at > SAME_INSTANT {
            write_key(
                &mut next,
                scene,
                &change.target,
                (0., 0.),
                &change.before,
                SAME_INSTANT,
                Winding::Pose,
            );
        }
        written.push(KeyRef {
            target: change.target.clone(),
            time: at,
        });
    }
    check_times(&next)?;
    *clip = next;
    Ok(KeySelection::new(written, Vec::new()))
}

/// Whether the Linear segment from `a` to `b` was meant to turn more than half a turn: `b`'s
/// stored angles are the angles of its rotation nearest `a`'s plus whole turns on some axis.
/// The game turns the short way between keys, so such a turn plays shorter than it reads. Two
/// sets of angles of one rotation, such as (0, 0, 0) and (180°, 180°, 180°), are no turn.
fn long_turn(a: &Transform, b: &Transform) -> bool {
    let near = angles_near(b.quaternion(), a.rotation);
    let mut turns = false;
    for (stored, near) in b.rotation.iter().zip(near) {
        let difference = stored - near;
        let whole = (difference / TAU).round();
        if (difference - whole * TAU).abs() > 1e-3 {
            return false;
        }
        turns |= whole != 0.;
    }
    turns
}

/// The (start, end) times of the Linear segments of `track` that turn more than half a turn
/// as stored but play the short way (see [`split_long_turns`]). A Smooth segment plays its
/// stored angles, winding included, so it plays as it reads and is never one.
pub fn long_turns(track: &Track) -> Vec<(f32, f32)> {
    track
        .keyframes
        .windows(2)
        .filter(|w| {
            w[0].interpolation == Interpolation::Linear
                && long_turn(&w[0].transform, &w[1].transform)
        })
        .map(|w| (w[0].time, w[1].time))
        .collect()
}

/// Adds keys inside each long turn of `target`'s track ([`long_turns`]) so that it plays the
/// way it reads: no step turns more than 90° on the axis whose angle changes the most (each
/// axis on its own, not the axes summed as the platform presets count). The new keys lerp
/// the stored angles; positions and scales are the straight line at their time, so their
/// paths do not change. They interpolate as the segment did (Linear). Returns how many keys
/// were added. Refused, with nothing changed, when a new key would land on a scale of zero
/// (a flip from 1 to −1 midway through the turn), which no key may hold.
pub fn split_long_turns(clip: &mut Clip, scene: &Scene, target: &str) -> Result<usize, String> {
    let Some(track) = clip.tracks.iter_mut().find(|t| t.target == target) else {
        return Ok(0);
    };
    let mut keys = Vec::with_capacity(track.keyframes.len());
    let mut added = 0;
    for (i, key) in track.keyframes.iter().enumerate() {
        keys.push(key.clone());
        let Some(b) = track.keyframes.get(i + 1) else {
            continue;
        };
        let a = key;
        if a.interpolation != Interpolation::Linear || !long_turn(&a.transform, &b.transform) {
            continue;
        }
        let change: [f32; 3] =
            std::array::from_fn(|i| b.transform.rotation[i] - a.transform.rotation[i]);
        let largest = change.iter().fold(0_f32, |m, c| m.max(c.abs()));
        let steps = (largest / FRAC_PI_2 - 1e-4).ceil().max(1.) as usize;
        if steps < 2 || (b.time - a.time) / (steps as f32) < 2. * SAME_INSTANT {
            continue;
        }
        for step in 1..steps {
            let part = step as f32 / steps as f32;
            let lerp = |from: [f32; 3], to: [f32; 3]| {
                Vec3::from(from).lerp(Vec3::from(to), part).to_array()
            };
            let transform = Transform {
                position: lerp(a.transform.position, b.transform.position),
                rotation: std::array::from_fn(|i| a.transform.rotation[i] + change[i] * part),
                scale: lerp(a.transform.scale, b.transform.scale),
                pivot: a.transform.pivot,
            };
            if !transform.finite() {
                return Err(format!(
                    "A volta de {} passa por escala zero; nada foi alterado.",
                    piece_name(scene, target)
                ));
            }
            keys.push(Keyframe {
                time: a.time + (b.time - a.time) * part,
                transform,
                interpolation: a.interpolation,
            });
            added += 1;
        }
    }
    track.keyframes = keys;
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::SceneKind;
    use std::f32::consts::PI;

    fn turned(rotation: [f32; 3]) -> Transform {
        Transform {
            rotation,
            ..Default::default()
        }
    }

    fn track(rotations: &[[f32; 3]]) -> Track {
        Track {
            target: "a".into(),
            keyframes: rotations
                .iter()
                .enumerate()
                .map(|(i, &r)| Keyframe {
                    time: i as f32,
                    transform: turned(r),
                    interpolation: Interpolation::Linear,
                })
                .collect(),
        }
    }

    #[test]
    fn recording_a_key_keeps_suave_on_the_key_replaced_and_after_a_suave_key() {
        let mut clip = Clip::new("onda");
        clip.duration = 1.;
        clip.tracks.push(track(&[[0.; 3], [0.; 3], [0.; 3]]));
        for (i, key) in clip.tracks[0].keyframes.iter_mut().enumerate() {
            key.time = i as f32 * 0.5;
            key.transform.position[0] = [0., 2., 0.][i];
            key.interpolation = Interpolation::Smooth;
        }
        // Recorded again at 0.5: the pose changes, the key stays Suave at its time.
        let mut pose = Transform::default();
        pose.position[0] = 3.;
        assert_eq!(record_key(&mut clip, "a", 0.5 + 4e-6, pose.clone()), 0.5);
        let keys = &clip.tracks[0].keyframes;
        assert_eq!(keys.len(), 3);
        assert_eq!(keys[1].transform.position[0], 3.);
        assert!(
            keys.iter()
                .all(|k| k.interpolation == Interpolation::Smooth)
        );
        // A new key inside the Suave run is Suave too, and the turn typed into it stays.
        let mut typed = Transform::default();
        typed.rotation[1] = TAU;
        assert_eq!(record_key(&mut clip, "a", 0.25, typed), 0.25);
        let keys = &clip.tracks[0].keyframes;
        assert_eq!(keys.len(), 4);
        assert_eq!(keys[1].time, 0.25);
        assert_eq!(keys[1].interpolation, Interpolation::Smooth);
        assert_eq!(keys[1].transform.rotation[1], TAU);
        // Before any key, or on a new track, it is Linear; a Manter key before it hands on Manter.
        clip.tracks[0].keyframes[0].time = 0.1;
        assert_eq!(record_key(&mut clip, "a", 0., pose.clone()), 0.);
        assert_eq!(
            clip.tracks[0].keyframes[0].interpolation,
            Interpolation::Linear
        );
        record_key(&mut clip, "b", 0.4, pose.clone());
        assert_eq!(
            clip.tracks[1].keyframes[0].interpolation,
            Interpolation::Linear
        );
        clip.tracks[1].keyframes[0].interpolation = Interpolation::Hold;
        record_key(&mut clip, "b", 0.8, pose);
        assert_eq!(
            clip.tracks[1].keyframes[1].interpolation,
            Interpolation::Hold
        );
    }

    #[test]
    fn the_other_angles_of_a_rotation_are_no_turn() {
        assert!(long_turns(&track(&[[0.; 3], [PI, PI, PI]])).is_empty());
        assert!(long_turns(&track(&[[0.; 3], [0., 1.2, 0.]])).is_empty());
        assert_eq!(
            long_turns(&track(&[[0.; 3], [0., TAU, 0.]])),
            vec![(0., 1.)]
        );
        assert_eq!(
            long_turns(&track(&[[0.; 3], [0., 0., 270_f32.to_radians()]])),
            vec![(0., 1.)]
        );
        let mut held = track(&[[0.; 3], [0., TAU, 0.]]);
        held.keyframes[0].interpolation = Interpolation::Hold;
        assert!(long_turns(&held).is_empty());
    }

    #[test]
    fn a_full_turn_splits_in_quarters() {
        let mut clip = Clip::new("giro");
        clip.duration = 1.;
        clip.tracks.push(track(&[[0.; 3], [0., TAU, 0.]]));
        clip.tracks[0].keyframes[1].time = 1.;
        let scene = Scene::new("Cena", SceneKind::ThreeD);
        assert_eq!(split_long_turns(&mut clip, &scene, "a"), Ok(3));
        let angles: Vec<f32> = clip.tracks[0]
            .keyframes
            .iter()
            .map(|k| k.transform.rotation[1].to_degrees().round())
            .collect();
        assert_eq!(angles, vec![0., 90., 180., 270., 360.]);
        assert!(long_turns(&clip.tracks[0]).is_empty());
        assert_eq!(split_long_turns(&mut clip, &scene, "a"), Ok(0));
    }

    #[test]
    fn smooth_segments_keep_their_turns() {
        let mut spin = track(&[[0.; 3], [0., TAU, 0.]]);
        spin.keyframes[0].interpolation = Interpolation::Smooth;
        assert!(long_turns(&spin).is_empty());
        let mut clip = Clip::new("giro");
        clip.tracks.push(spin);
        let before = clip.clone();
        let mut scene = Scene::new("Cena", SceneKind::ThreeD);
        assert_eq!(split_long_turns(&mut clip, &scene, "a"), Ok(0));
        assert_eq!(clip, before);

        // A key recorded inside a Smooth segment is Smooth too, wound to its track.
        let mut piece = crate::document::Entity::new("Roda", None);
        piece.id = "a".into();
        scene.entities.push(piece);
        clip.tracks[0].keyframes[1].interpolation = Interpolation::Smooth;
        let shown = sample_track(&clip.tracks[0], 0.5).unwrap();
        assert!((shown.rotation[1] - PI).abs() < 1e-5);
        let change = PoseChange {
            target: "a".into(),
            before: shown.clone(),
            after: Transform {
                position: [0., 1., 0.],
                ..shown
            },
        };
        record_change(&mut clip, &scene, "a", &[change], 0.5).unwrap();
        let keys = &clip.tracks[0].keyframes;
        assert_eq!(keys.len(), 3);
        assert_eq!(keys[1].interpolation, Interpolation::Smooth);
        assert!(
            (keys[1].transform.rotation[1] - PI).abs() < 1e-4,
            "{:?}",
            keys[1].transform
        );
    }

    #[test]
    fn a_turn_through_a_zero_scale_is_refused() {
        let mut clip = Clip::new("giro");
        clip.tracks.push(track(&[[0.; 3], [0., TAU, 0.]]));
        clip.tracks[0].keyframes[1].transform.scale = [-1., 1., 1.];
        let before = clip.clone();
        let scene = Scene::new("Cena", SceneKind::ThreeD);
        assert_eq!(
            split_long_turns(&mut clip, &scene, "a").unwrap_err(),
            "A volta de uma peça passa por escala zero; nada foi alterado."
        );
        assert_eq!(clip, before);
    }
}
