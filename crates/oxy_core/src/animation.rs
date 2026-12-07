//! Shared keyframe sampling for editor previews and the standalone player.
use crate::document::{Id, Scene, Transform, new_id};
use glam::{EulerRot, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

// Editing tools over clips for the Studio's timeline. None of them is used while the game runs:
// sampling and the player below are what the game plays.
pub mod ghosts;
pub mod keys;
pub mod mirror;
pub mod pose;

/// The timeline grid: the frames of one second, as the game steps (`runtime::FIXED_DT`).
pub const FRAMES_PER_SECOND: f32 = 60.0;
/// Two keyframe times this close are the same instant, as [`Clip::insert_key`] matches them.
pub const SAME_INSTANT: f32 = 0.00001;

/// Whether edits in time land on the frame grid. `Free` is what holding Alt asks for, as Alt
/// turns snapping off in the viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    Frames,
    Free,
}
impl Snap {
    /// `time` on the grid for `Frames`, as it is for `Free`.
    pub fn apply(self, time: f32) -> f32 {
        match self {
            Self::Frames => snap(time),
            Self::Free => time,
        }
    }
}

/// `time` rounded to the nearest frame of the grid ([`FRAMES_PER_SECOND`]), as the timeline
/// reads a click.
pub fn snap(time: f32) -> f32 {
    (time * FRAMES_PER_SECOND).round() / FRAMES_PER_SECOND
}

/// How a keyframe goes on to the next one; the flag belongs to the segment's earlier key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Interpolation {
    /// Straight lines for position and scale, the short arc for rotation ([`interpolate`]).
    Linear,
    /// This keyframe's pose until the next one.
    Hold,
    /// A curve through the keys with no corner at them (see [`sample_track`]). Added after
    /// 0.7.0, which refuses a document holding it as an unknown variant.
    Smooth,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub time: f32,
    pub transform: Transform,
    pub interpolation: Interpolation,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub target: Id,
    pub keyframes: Vec<Keyframe>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimationEvent {
    pub time: f32,
    pub name: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: Id,
    pub name: String,
    pub duration: f32,
    pub looping: bool,
    /// Tocar ao iniciar: the object plays it from the scene's start, or from being copied into
    /// the scene, before any on_start. At most one clip of an object has it
    /// ([`play_only_on_start`]). Left out of the file when off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub play_on_start: bool,
    pub tracks: Vec<Track>,
    pub events: Vec<AnimationEvent>,
}
impl Clip {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            duration: 1.,
            looping: false,
            play_on_start: false,
            tracks: Vec::new(),
            events: Vec::new(),
        }
    }
    pub fn validate(&self, ids: &HashSet<&str>) -> Result<(), String> {
        if self.id.is_empty()
            || self.name.is_empty()
            || !self.duration.is_finite()
            || self.duration <= 0.
        {
            return Err("Clip deve ter ID, nome e duração positiva".into());
        }
        let mut targets = HashSet::new();
        for track in &self.tracks {
            if !ids.contains(track.target.as_str()) {
                return Err(format!(
                    "Peça ausente no clip {}: {}",
                    self.name, track.target
                ));
            }
            if !targets.insert(&track.target) {
                return Err(format!("Trilhas repetidas no clip {}", self.name));
            }
            let mut previous = -1.;
            for key in &track.keyframes {
                if !key.time.is_finite()
                    || key.time < 0.
                    || key.time > self.duration
                    || key.time <= previous
                    || !key.transform.finite()
                {
                    return Err(format!(
                        "Quadros-chave inválidos ou fora de ordem na animação {}",
                        self.name
                    ));
                }
                previous = key.time;
            }
        }
        for event in &self.events {
            if !event.time.is_finite()
                || event.time < 0.
                || event.time > self.duration
                || event.name.is_empty()
            {
                return Err(format!("Marcador inválido no clip {}", self.name));
            }
        }
        Ok(())
    }
    pub fn insert_key(&mut self, target: &str, key: Keyframe) {
        let index = if let Some(i) = self.tracks.iter().position(|t| t.target == target) {
            i
        } else {
            self.tracks.push(Track {
                target: target.into(),
                keyframes: Vec::new(),
            });
            self.tracks.len() - 1
        };
        let track = &mut self.tracks[index];
        if let Some(existing) = track
            .keyframes
            .iter_mut()
            .find(|k| (k.time - key.time).abs() < 0.00001)
        {
            *existing = key
        } else {
            track.keyframes.push(key)
        }
        track.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
    }
}
/// The clip `id` of an object's `clips` is the one that plays on start: the others stop doing
/// so, since an object plays one clip at a time.
pub fn play_only_on_start(clips: &mut [Clip], id: &str) {
    for clip in clips {
        clip.play_on_start = clip.id == id;
    }
}
pub fn interpolate(a: &Transform, b: &Transform, t: f32) -> Transform {
    let t = t.clamp(0., 1.);
    let rotation = a.quaternion().slerp(b.quaternion(), t);
    let (x, y, z) = rotation.to_euler(EulerRot::XYZ);
    Transform {
        position: Vec3::from(a.position)
            .lerp(Vec3::from(b.position), t)
            .to_array(),
        rotation: [x, y, z],
        scale: Vec3::from(a.scale).lerp(Vec3::from(b.scale), t).to_array(),
        pivot: a.pivot,
    }
}
/// The pose `track` holds at `time`, the first key's before it and the last key's after it.
/// Each segment goes as its earlier key's [`Interpolation`] says; a Smooth segment is the
/// curve that the private `smooth` below describes.
pub fn sample_track(track: &Track, time: f32) -> Option<Transform> {
    let first = track.keyframes.first()?;
    if time <= first.time {
        return Some(first.transform.clone());
    }
    for (i, keys) in track.keyframes.windows(2).enumerate() {
        let a = &keys[0];
        let b = &keys[1];
        if time < b.time {
            if a.interpolation == Interpolation::Smooth {
                return Some(smooth(&track.keyframes, i, time));
            }
            return Some(if a.interpolation == Interpolation::Hold {
                a.transform.clone()
            } else {
                interpolate(
                    &a.transform,
                    &b.transform,
                    (time - a.time) / (b.time - a.time),
                )
            });
        }
    }
    track.keyframes.last().map(|k| k.transform.clone())
}

/// The Smooth segment from `keys[i]` to `keys[i + 1]` at `time`: per channel (position, scale
/// and the stored Euler angles) a cubic Hermite curve whose slope at each key is the slope
/// between its neighbours, (p[i+1] − p[i−1]) / (t[i+1] − t[i−1]), or its one segment's at the
/// ends of the track. It passes through every key with no corner there, and two keys alone
/// make the straight line. Rotation follows the stored angles rather than the short arc, so a
/// segment from 0° to 360° makes a whole turn; on more than one axis Euler angles do not take
/// slerp's path (gimbal), so Smooth and Linear turn differently by design.
///
/// A track that closes on itself ([`closes`]) is taken as a loop as long as its last key's
/// time: its ends take their neighbours across the wrap, so a looping clip whose last key sits
/// at its duration repeats with no corner. Sampling sees the track and not the clip, so a clip
/// that does not loop gets the same ends.
fn smooth(keys: &[Keyframe], i: usize, time: f32) -> Transform {
    let (a, b) = (&keys[i], &keys[i + 1]);
    let span = b.time - a.time;
    let s = (time - a.time) / span;
    let (s2, s3) = (s * s, s * s * s);
    let closed = closes(keys);
    let channel = |of: fn(&Transform) -> [f32; 3]| -> [f32; 3] {
        let value = |j: usize| Vec3::from(of(&keys[j].transform));
        let tangent = |j: usize| slope(keys, j, closed, value);
        (value(i) * (2. * s3 - 3. * s2 + 1.)
            + tangent(i) * (span * (s3 - 2. * s2 + s))
            + value(i + 1) * (3. * s2 - 2. * s3)
            + tangent(i + 1) * (span * (s3 - s2)))
            .to_array()
    };
    Transform {
        position: channel(|t| t.position),
        rotation: channel(|t| t.rotation),
        scale: channel(|t| t.scale),
        pivot: a.transform.pivot,
    }
}

/// The slope of a channel (`value` of each key) at key `j` for [`smooth`]: between the key's
/// neighbours, or between the key and its one neighbour at an end of an open track. A closed
/// track reaches across the wrap, its far neighbour moved by the period and by the whole turns
/// its last key's angles add to the first's.
fn slope(keys: &[Keyframe], j: usize, closed: bool, value: impl Fn(usize) -> Vec3) -> Vec3 {
    let last = keys.len() - 1;
    let period = keys[last].time - keys[0].time;
    let turns = value(last) - value(0);
    let here = (keys[j].time, value(j));
    let before = if j > 0 {
        (keys[j - 1].time, value(j - 1))
    } else if closed {
        (keys[last - 1].time - period, value(last - 1) - turns)
    } else {
        here
    };
    let after = if j < last {
        (keys[j + 1].time, value(j + 1))
    } else if closed {
        (keys[1].time + period, value(1) + turns)
    } else {
        here
    };
    let elapsed = after.0 - before.0;
    if elapsed > 0. {
        (after.1 - before.1) / elapsed
    } else {
        Vec3::ZERO
    }
}

/// Whether `keys` close on themselves for [`smooth`]: three keys at least, the first at 0 and
/// the last on the same pose, its angles off by whole turns at most (a spin that ends where it
/// began).
fn closes(keys: &[Keyframe]) -> bool {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return false;
    };
    let (a, b) = (&first.transform, &last.transform);
    let near = |p: [f32; 3], q: [f32; 3]| p.iter().zip(q).all(|(p, q)| (p - q).abs() < 1e-4);
    let whole_turns = a.rotation.iter().zip(b.rotation).all(|(a, b)| {
        let difference = b - a;
        (difference - std::f32::consts::TAU * (difference / std::f32::consts::TAU).round()).abs()
            < 1e-4
    });
    keys.len() >= 3
        && first.time < SAME_INSTANT
        && near(a.position, b.position)
        && near(a.scale, b.scale)
        && whole_turns
}
/// Samples into a runtime/preview scene. Callers retain the immutable document pose.
pub fn sample_clip(scene: &mut Scene, clip: &Clip, time: f32) {
    let time = if clip.looping && clip.duration > 0. {
        time.rem_euclid(clip.duration)
    } else {
        time.clamp(0., clip.duration.max(0.))
    };
    let Ok(index) = crate::scene_view::SceneIndex::new(scene) else {
        return;
    };
    for track in &clip.tracks {
        if let (Some(entity), Some(mut pose)) = (
            index
                .position(&track.target)
                .and_then(|i| scene.entities.get_mut(i)),
            sample_track(track, time),
        ) {
            pose.pivot = entity.transform.pivot;
            entity.transform = pose;
        }
    }
}
/// Crosses the half-open interval (from,to]. Times are absolute, not wrapped.
/// Start with `from = -f64::EPSILON` to include markers at time zero.
pub fn advance_events(clip: &Clip, from: f64, to: f64) -> Vec<String> {
    if !from.is_finite() || !to.is_finite() || to <= from || clip.duration <= 0. {
        return Vec::new();
    }
    let duration = f64::from(clip.duration);
    let mut events = Vec::new();
    for event in &clip.events {
        let marker = f64::from(event.time);
        if clip.looping {
            let first = (((from - marker) / duration).floor() as i64 + 1).max(0);
            let last = ((to - marker) / duration).floor() as i64;
            for cycle in first..=last.min(first.saturating_add(4095)) {
                events.push((marker + cycle as f64 * duration, event.name.clone()));
            }
        } else if marker > from && marker <= to {
            events.push((marker, event.name.clone()));
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    events
        .into_iter()
        .take(4096)
        .map(|(_, name)| name)
        .collect()
}
#[derive(Clone, Debug)]
pub struct AnimationPlayer {
    pub clip_id: Id,
    pub time: f64,
    pub playing: bool,
    started: bool,
}
impl AnimationPlayer {
    pub fn new(clip_id: Id) -> Self {
        Self {
            clip_id,
            time: 0.,
            playing: true,
            started: false,
        }
    }
    pub fn restart(&mut self) {
        self.time = 0.;
        self.playing = true;
        self.started = false;
    }
    pub fn advance(&mut self, clip: &Clip, dt: f32) -> Vec<String> {
        if !self.playing || dt <= 0. || !dt.is_finite() {
            return Vec::new();
        }
        let from = if self.started {
            self.time
        } else {
            -f64::EPSILON
        };
        self.started = true;
        self.time += f64::from(dt);
        if !clip.looping {
            self.time = self.time.min(f64::from(clip.duration));
            if self.time >= f64::from(clip.duration) {
                self.playing = false
            }
        }
        advance_events(clip, from, self.time)
    }
    pub fn sample(&self, scene: &mut Scene, clip: &Clip) {
        sample_clip(scene, clip, self.time as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Entity, SceneKind};
    use std::f32::consts::{PI, TAU};
    #[test]
    fn rotation_uses_shortest_quaternion_arc() {
        let mut a = Transform::default();
        a.rotation[2] = 170_f32.to_radians();
        let mut b = a.clone();
        b.rotation[2] = -170_f32.to_radians();
        let mid = interpolate(&a, &b, 0.5);
        let up = mid.quaternion() * Vec3::X;
        assert!(up.x < -0.99);
    }
    #[test]
    fn hold_and_linear_sampling() {
        let a = Transform::default();
        let mut b = a.clone();
        b.position[0] = 10.;
        let mut t = Track {
            target: "x".into(),
            keyframes: vec![
                Keyframe {
                    time: 0.,
                    transform: a,
                    interpolation: Interpolation::Linear,
                },
                Keyframe {
                    time: 1.,
                    transform: b,
                    interpolation: Interpolation::Linear,
                },
            ],
        };
        assert_eq!(sample_track(&t, 0.5).unwrap().position[0], 5.);
        t.keyframes[0].interpolation = Interpolation::Hold;
        assert_eq!(sample_track(&t, 0.5).unwrap().position[0], 0.);
        assert_eq!(sample_track(&t, 1.).unwrap().position[0], 10.);
    }
    /// A Smooth track on "x" through `keys` (time, position, rotation), scale 1.
    fn smooth_track(keys: &[(f32, [f32; 3], [f32; 3])]) -> Track {
        Track {
            target: "x".into(),
            keyframes: keys
                .iter()
                .map(|&(time, position, rotation)| Keyframe {
                    time,
                    transform: Transform {
                        position,
                        rotation,
                        ..Default::default()
                    },
                    interpolation: Interpolation::Smooth,
                })
                .collect(),
        }
    }

    fn position(track: &Track, time: f32) -> Vec3 {
        Vec3::from(sample_track(track, time).unwrap().position)
    }

    /// The position's velocity just before and just after `time`, by one-sided finite
    /// differences of second order, which stay on one side of a key.
    fn velocities(track: &Track, time: f32) -> (Vec3, Vec3) {
        let h = 1e-3;
        let p = |t: f32| position(track, t);
        (
            (3. * p(time) - 4. * p(time - h) + p(time - 2. * h)) / (2. * h),
            (-3. * p(time) + 4. * p(time + h) - p(time + 2. * h)) / (2. * h),
        )
    }

    fn walk() -> Track {
        smooth_track(&[
            (0., [0., 0., 0.], [0., 0., 0.]),
            (0.4, [2., 1., -1.], [0.5, 0., 0.]),
            (1.1, [3., -2., 0.5], [0.5, 2., 0.]),
            (2., [-1., 0., 4.], [-1., 4., 0.3]),
        ])
    }

    #[test]
    fn smooth_passes_through_every_key() {
        let mut track = walk();
        track.keyframes[1].transform.scale = [2., 0.5, 1.];
        for key in &track.keyframes {
            let shown = sample_track(&track, key.time).unwrap();
            assert_eq!(
                (shown.position, shown.rotation, shown.scale),
                (
                    key.transform.position,
                    key.transform.rotation,
                    key.transform.scale
                ),
                "{}",
                key.time
            );
        }
    }

    #[test]
    fn smooth_has_no_corner_at_its_keys() {
        let track = walk();
        let keys = &track.keyframes;
        for i in 1..keys.len() - 1 {
            let (before, after) = velocities(&track, keys[i].time);
            let expected = (Vec3::from(keys[i + 1].transform.position)
                - Vec3::from(keys[i - 1].transform.position))
                / (keys[i + 1].time - keys[i - 1].time);
            assert!(before.abs_diff_eq(after, 0.01), "{i}: {before} {after}");
            assert!(
                before.abs_diff_eq(expected, 0.01),
                "{i}: {before} {expected}"
            );
        }
        // The same keys played Linear turn a corner at each key.
        let mut linear = track.clone();
        for key in &mut linear.keyframes {
            key.interpolation = Interpolation::Linear;
        }
        let (before, after) = velocities(&linear, keys[1].time);
        assert!(!before.abs_diff_eq(after, 0.5));
    }

    #[test]
    fn smooth_between_two_keys_is_the_straight_line() {
        let mut track = smooth_track(&[
            (0.5, [1., 2., 3.], [0., 0.2, 0.]),
            (1.5, [5., -2., 0.], [0., 1.4, 0.]),
        ]);
        track.keyframes[1].transform.scale = [3., 1., 0.5];
        let mut linear = track.clone();
        linear.keyframes[0].interpolation = Interpolation::Linear;
        for step in 0..=20 {
            let t = 0.5 + step as f32 / 20.;
            let (smooth, line) = (
                sample_track(&track, t).unwrap(),
                sample_track(&linear, t).unwrap(),
            );
            for (a, b) in [
                (smooth.position, line.position),
                (smooth.rotation, line.rotation),
                (smooth.scale, line.scale),
            ] {
                assert!(Vec3::from(a).abs_diff_eq(Vec3::from(b), 1e-5), "{t}");
            }
        }
    }

    #[test]
    fn a_closed_smooth_loop_repeats_with_no_corner() {
        let track = smooth_track(&[
            (0., [0., 0., 0.], [0.; 3]),
            (0.3, [2., 1., 0.], [0.; 3]),
            (0.7, [1., 3., -1.], [0.; 3]),
            (1., [0., 0., 0.], [0.; 3]),
        ]);
        let h = 1e-3;
        let (start, end) = (velocities(&track, 0.).1, velocities(&track, 1.).0);
        let wrapped = (Vec3::new(2., 1., 0.) - Vec3::new(1., 3., -1.)) / 0.6;
        assert!(start.abs_diff_eq(end, 0.01), "{start} {end}");
        assert!(start.abs_diff_eq(wrapped, 0.01), "{start} {wrapped}");
        let mut clip = Clip::new("volta");
        clip.looping = true;
        clip.tracks.push(track);
        let mut scene = Scene::new("s", SceneKind::ThreeD);
        let mut piece = Entity::new("x", None);
        piece.id = "x".into();
        scene.entities.push(piece);
        let at = |time: f32| {
            let mut posed = scene.clone();
            sample_clip(&mut posed, &clip, time);
            Vec3::from(posed.entities[0].transform.position)
        };
        // Played as a looping clip, it goes on across the wrap at the same speed.
        let across = (at(1. + h) - at(1. - h)) / (2. * h);
        assert!(across.abs_diff_eq(wrapped, 0.05), "{across} {wrapped}");

        // A spin that ends a whole turn on closes too, at the same angular speed.
        let spin = smooth_track(&[
            (0., [0.; 3], [0.; 3]),
            (0.25, [0.; 3], [0., 0.5, 0.]),
            (1., [0.; 3], [0., TAU, 0.]),
        ]);
        let angle = |time: f32| sample_track(&spin, time).unwrap().rotation[1];
        let start = (-3. * angle(0.) + 4. * angle(h) - angle(2. * h)) / (2. * h);
        let end = (3. * angle(1.) - 4. * angle(1. - h) + angle(1. - 2. * h)) / (2. * h);
        assert!((start - end).abs() < 0.01, "{start} {end}");
        // Across the wrap the neighbours are 0.5 rad and 0.5 rad plus a turn, a second apart;
        // open, the spin would leave at 2 rad/s and arrive at 7.71.
        assert!((start - TAU).abs() < 0.01, "{start}");
    }

    #[test]
    fn a_smooth_full_turn_turns_all_the_way() {
        let track = smooth_track(&[(0., [0.; 3], [0.; 3]), (1., [0.; 3], [0., TAU, 0.])]);
        let half = sample_track(&track, 0.5).unwrap();
        assert!((half.rotation[1] - PI).abs() < 1e-5, "{:?}", half.rotation);
        assert!((half.quaternion() * Vec3::X).abs_diff_eq(-Vec3::X, 1e-4));
        // Linear takes the short way: the same keys are no turn at all.
        let mut linear = track.clone();
        linear.keyframes[0].interpolation = Interpolation::Linear;
        let still = sample_track(&linear, 0.5).unwrap().quaternion() * Vec3::X;
        assert!(still.abs_diff_eq(Vec3::X, 1e-4));
    }

    #[test]
    fn smooth_is_stored_by_name() {
        let key = Keyframe {
            time: 0.5,
            transform: Transform::default(),
            interpolation: Interpolation::Smooth,
        };
        let json = serde_json::to_string(&key).unwrap();
        assert!(json.ends_with(r#""interpolation":"Smooth"}"#), "{json}");
        assert_eq!(serde_json::from_str::<Keyframe>(&json).unwrap(), key);
        assert!(serde_json::from_str::<Interpolation>(r#""Ease""#).is_err());
    }

    #[test]
    fn clips_without_smooth_are_stored_as_before() {
        // The 0.7.0 bytes of a clip with a Linear and a Hold key.
        let stored = r#"{"id":"c","name":"Abrir","duration":1.0,"looping":false,"tracks":[{"target":"x","keyframes":[{"time":0.0,"transform":{"position":[0.0,0.0,0.0],"rotation":[0.0,0.0,0.0],"scale":[1.0,1.0,1.0],"pivot":[0.0,0.0,0.0]},"interpolation":"Linear"},{"time":1.0,"transform":{"position":[1.0,0.0,0.0],"rotation":[0.0,0.0,0.0],"scale":[1.0,1.0,1.0],"pivot":[0.0,0.0,0.0]},"interpolation":"Hold"}]}],"events":[]}"#;
        let clip: Clip = serde_json::from_str(stored).unwrap();
        assert_eq!(serde_json::to_string(&clip).unwrap(), stored);
    }

    #[test]
    fn markers_cross_once_including_loops() {
        let mut c = Clip::new("hit");
        c.looping = true;
        c.events.push(AnimationEvent {
            time: 0.25,
            name: "Impacto".into(),
        });
        assert_eq!(advance_events(&c, 0., 0.3), vec!["Impacto"]);
        assert!(advance_events(&c, 0.3, 0.31).is_empty());
        assert_eq!(advance_events(&c, 0.3, 2.3).len(), 2);
        assert_eq!(advance_events(&c, 0.25, 1.25).len(), 1);
    }
    #[test]
    fn zero_marker_and_pause() {
        let mut c = Clip::new("zero");
        c.looping = true;
        c.events.push(AnimationEvent {
            time: 0.,
            name: "Passo".into(),
        });
        let mut p = AnimationPlayer::new(c.id.clone());
        assert_eq!(p.advance(&c, 0.1), vec!["Passo"]);
        p.playing = false;
        assert!(p.advance(&c, 1.).is_empty());
        p.playing = true;
        assert_eq!(p.advance(&c, 0.95), vec!["Passo"]);
    }
    #[test]
    fn preview_clone_does_not_write_base() {
        let mut s = Scene::new("s", SceneKind::ThreeD);
        let e = Entity::new("piece", None);
        let mut c = Clip::new("c");
        let mut pose = e.transform.clone();
        pose.position[0] = 5.;
        c.insert_key(
            &e.id,
            Keyframe {
                time: 0.,
                transform: pose,
                interpolation: Interpolation::Linear,
            },
        );
        s.entities.push(e);
        let mut preview = s.clone();
        sample_clip(&mut preview, &c, 0.);
        assert_eq!(s.entities[0].transform.position[0], 0.);
        assert_eq!(preview.entities[0].transform.position[0], 5.);
    }
}
