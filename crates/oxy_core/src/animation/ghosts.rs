//! What the viewport draws around the pose at the cursor: ghosts of the pose at nearby times
//! (onion skin) and the path a piece travels (motion trail). Reads only.
use super::keys::FRAME;
use super::pose::{clip_time, track_of};
use super::{Clip, SAME_INSTANT, Track, sample_track};
use crate::document::{Id, Scene};
use crate::scene_view::SceneIndex;
use glam::{Mat4, Vec3};

/// World matrices of the scene posed by a clip at any time, without copying the scene: one
/// index for the sampler and a walk up the parents for each piece.
pub struct PoseSampler<'a> {
    scene: &'a Scene,
    clip: &'a Clip,
    index: SceneIndex,
    /// Each entity's parent: None at the root, Err when the parent is not in the scene.
    parents: Vec<Result<Option<usize>, ()>>,
    /// The track that poses each entity, as `sample_clip` picks it (the last one).
    tracks: Vec<Option<&'a Track>>,
}

impl<'a> PoseSampler<'a> {
    pub fn new(scene: &'a Scene, clip: &'a Clip) -> Result<Self, String> {
        let index = SceneIndex::new(scene)?;
        let parents = scene
            .entities
            .iter()
            .map(|e| match &e.parent {
                None => Ok(None),
                Some(parent) => index.position(parent).map(Some).ok_or(()),
            })
            .collect();
        let mut tracks = vec![None; scene.entities.len()];
        for track in &clip.tracks {
            if let Some(i) = index.position(&track.target) {
                tracks[i] = Some(track);
            }
        }
        Ok(Self {
            scene,
            clip,
            index,
            parents,
            tracks,
        })
    }
    /// The time the clip shows at `time`, wrapped or held as `sample_clip` does.
    pub fn clip_time(&self, time: f32) -> f32 {
        clip_time(self.clip, time)
    }
    fn local(&self, entity: usize, time: f32) -> Mat4 {
        let rest = &self.scene.entities[entity].transform;
        self.tracks[entity]
            .and_then(|track| sample_track(track, time))
            .map(|mut pose| {
                pose.pivot = rest.pivot;
                pose.matrix()
            })
            .unwrap_or_else(|| rest.matrix())
    }
    /// The world matrix of `piece` with the clip posing it and its ancestors at `time`, as a
    /// scene sampled with `sample_clip` would give it. None when the piece is not in the scene
    /// or its parents are broken.
    pub fn world(&self, piece: &str, time: f32) -> Option<Mat4> {
        let time = self.clip_time(time);
        let mut current = self.index.position(piece)?;
        let mut world = self.local(current, time);
        for _ in 0..=self.scene.entities.len() {
            match self.parents[current] {
                Ok(None) => return Some(world),
                Ok(Some(parent)) => {
                    world = self.local(parent, time) * world;
                    current = parent;
                }
                Err(()) => return None,
            }
        }
        None
    }
    /// [`Self::world`] of each piece that has one.
    pub fn worlds(&self, pieces: &[Id], time: f32) -> Vec<(Id, Mat4)> {
        pieces
            .iter()
            .filter_map(|id| Some((id.clone(), self.world(id, time)?)))
            .collect()
    }
}

/// How the onion skin shows: how many ghosts before and after the cursor, how many frames
/// apart, and whether only for the selected pieces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GhostSettings {
    pub before: u8,
    pub after: u8,
    pub every_frames: u16,
    pub selected_only: bool,
}

impl Default for GhostSettings {
    /// One ghost each side, six frames apart: at 60 frames a second the next frame lies on the
    /// current one.
    fn default() -> Self {
        Self {
            before: 1,
            after: 1,
            every_frames: 6,
            selected_only: true,
        }
    }
}

impl GhostSettings {
    pub const MAX_GHOSTS: u8 = 5;
    pub const MAX_EVERY_FRAMES: u16 = 60;
    /// The settings within their bounds: 0 to 5 ghosts each side, 1 to 60 frames apart.
    pub fn clamped(self) -> Self {
        Self {
            before: self.before.min(Self::MAX_GHOSTS),
            after: self.after.min(Self::MAX_GHOSTS),
            every_frames: self.every_frames.clamp(1, Self::MAX_EVERY_FRAMES),
            selected_only: self.selected_only,
        }
    }
}

/// The ghosts to draw around `time`: (signed distance in ghosts, clip time), the ones before
/// from the farthest, then the ones after. A looping clip wraps; otherwise ghosts outside the
/// clip are left out. A ghost on the frame of the cursor or of a ghost already listed (a short
/// loop wrapping onto itself) is left out too.
pub fn ghost_times(clip: &Clip, time: f32, settings: GhostSettings) -> Vec<(i8, f32)> {
    let settings = settings.clamped();
    let step = f32::from(settings.every_frames) * FRAME;
    let current = clip_time(clip, time);
    let offsets = (1..=settings.before)
        .rev()
        .map(|i| -(i as i8))
        .chain((1..=settings.after).map(|i| i as i8));
    let mut ghosts: Vec<(i8, f32)> = Vec::new();
    for offset in offsets {
        let raw = current + f32::from(offset) * step;
        let at = if clip.looping && clip.duration > 0. {
            raw.rem_euclid(clip.duration)
        } else if raw < -SAME_INSTANT || raw > clip.duration + SAME_INSTANT {
            continue;
        } else {
            raw.clamp(0., clip.duration)
        };
        let taken = |t: f32| (t - at).abs() < FRAME / 2.;
        if !taken(current) && !ghosts.iter().any(|&(_, t)| taken(t)) {
            ghosts.push((offset, at));
        }
    }
    ghosts
}

/// The most points a trail holds; past that its step grows.
pub const MAX_TRAIL_SAMPLES: usize = 2400;

/// The world positions of `piece`'s pivot from `from` to `to`, one a frame (or evenly spread
/// over [`MAX_TRAIL_SAMPLES`] when that would be more), both ends included. Empty when the
/// piece is not in the scene or the range is empty.
pub fn trail(sampler: &PoseSampler, piece: &str, from: f32, to: f32) -> Vec<Vec3> {
    let Some(entity) = sampler.index.position(piece) else {
        return Vec::new();
    };
    if !from.is_finite() || !to.is_finite() || to < from {
        return Vec::new();
    }
    let pivot = Vec3::from(sampler.scene.entities[entity].transform.pivot);
    let frames = ((to - from) / FRAME + 1e-3).floor() as usize + 1;
    // When the range is not a whole number of frames, the last frame falls short of `to`,
    // which then gets a sample of its own.
    let short = from + (frames - 1) as f32 * FRAME < to - SAME_INSTANT;
    let times: Vec<f32> = if frames + usize::from(short) <= MAX_TRAIL_SAMPLES {
        (0..frames)
            .map(|i| (from + i as f32 * FRAME).min(to))
            .chain(short.then_some(to))
            .collect()
    } else {
        let step = (to - from) / (MAX_TRAIL_SAMPLES - 1) as f32;
        (0..MAX_TRAIL_SAMPLES)
            .map(|i| {
                if i + 1 == MAX_TRAIL_SAMPLES {
                    to
                } else {
                    from + i as f32 * step
                }
            })
            .collect()
    };
    times
        .into_iter()
        .filter_map(|time| {
            sampler
                .world(piece, time)
                .map(|world| world.transform_point3(pivot))
        })
        .collect()
}

/// The times of `piece`'s keys, drawn as the trail's big dots.
pub fn trail_keys(clip: &Clip, piece: &str) -> Vec<f32> {
    track_of(clip, piece)
        .map(|t| t.keyframes.iter().map(|k| k.time).collect())
        .unwrap_or_default()
}
