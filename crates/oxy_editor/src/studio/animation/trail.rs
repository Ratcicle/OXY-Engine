//! Rastro: the path the first selected piece travels, a dot a frame and a bigger one at each
//! key, drawn over the view. A click on a key's dot goes to that key.
use crate::{app::Editor, icons, theme};
use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use glam::Vec3;
use oxy_core::{
    animation::{
        Clip,
        ghosts::{PoseSampler, trail, trail_keys},
        keys::KeySelection,
    },
    document::{Id, Scene},
};

/// A clip longer than this shows only the part of its trail around the cursor.
const WHOLE: f32 = 20.;
/// How far the trail of a long clip reaches on each side of the cursor.
const AROUND: f32 = 10.;
/// Past this many points the frame dots are left out: the line alone reads.
const DOTS: usize = 600;

/// The path of one piece and where it is at each key.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Trail {
    pub piece: Id,
    pub points: Vec<Vec3>,
    pub keys: Vec<(f32, Vec3)>,
}

/// Whether the trail of a clip of `duration` changes with the cursor.
pub(crate) fn follows_cursor(duration: f32) -> bool {
    duration > WHOLE
}

/// The part of the clip the trail covers: all of it, or ten seconds each side of the cursor.
pub(crate) fn range(duration: f32, time: f32) -> (f32, f32) {
    if follows_cursor(duration) {
        ((time - AROUND).max(0.), (time + AROUND).min(duration))
    } else {
        (0., duration)
    }
}

/// The trail of `piece` for the cursor at `time`.
pub(crate) fn compute(scene: &Scene, clip: &Clip, piece: &str, time: f32) -> Option<Trail> {
    let sampler = PoseSampler::new(scene, clip).ok()?;
    let (from, to) = range(clip.duration, time);
    let points = trail(&sampler, piece, from, to);
    if points.len() < 2 {
        return None;
    }
    let pivot = Vec3::from(scene.entity(piece)?.transform.pivot);
    let keys = trail_keys(clip, piece)
        .into_iter()
        .filter(|t| (from..=to).contains(t))
        .filter_map(|t| Some((t, sampler.world(piece, t)?.transform_point3(pivot))))
        .collect();
    Some(Trail {
        piece: piece.to_owned(),
        points,
        keys,
    })
}

/// The stretches of the trail that land on screen, in order: a point that does not (behind
/// the eye, out of the depth range) ends one, so no line bridges the gap.
fn runs(projected: &[Option<Pos2>]) -> Vec<Vec<Pos2>> {
    projected
        .split(Option::is_none)
        .map(|run| run.iter().flatten().copied().collect::<Vec<_>>())
        .filter(|run| run.len() >= 2)
        .collect()
}

/// The frame dots: every point on screen but the trail's two ends, none past [`DOTS`].
fn frame_dots(projected: &[Option<Pos2>]) -> Vec<Pos2> {
    let inner = projected
        .get(1..projected.len().saturating_sub(1))
        .unwrap_or_default();
    let dots: Vec<Pos2> = inner.iter().flatten().copied().collect();
    if dots.len() + 2 > DOTS {
        Vec::new()
    } else {
        dots
    }
}

/// The QA name of the dot of the key at `time`.
pub(crate) fn dot_label(time: f32) -> String {
    format!("Rastro em {time:.2} s")
}

impl Editor {
    /// Draws the trail over the view `rect` of `size` pixels, and answers a click on a key's dot.
    pub(crate) fn draw_animation_trail(&mut self, ui: &mut Ui, rect: Rect, size: [u32; 2]) {
        let Some(trail) = self.animation_trail() else {
            return;
        };
        let to_screen = |p: Vec3| {
            self.camera
                .world_to_screen(p, size)
                .map(|[x, y]| rect.min + Vec2::new(x, y))
        };
        let painter = ui.painter_at(rect);
        let projected: Vec<Option<Pos2>> = trail.points.iter().map(|p| to_screen(*p)).collect();
        for run in runs(&projected) {
            painter.add(egui::Shape::line(run, Stroke::new(1.5, theme::TRAIL)));
        }
        for point in frame_dots(&projected) {
            painter.circle_filled(point, 2., theme::TRAIL);
        }
        let free = self.studio.animation.drafts.is_empty();
        let mut chosen = None;
        for (time, world) in &trail.keys {
            let Some(at) = to_screen(*world) else {
                continue;
            };
            painter.circle(
                at,
                4.5,
                Color32::from_rgb(20, 20, 22),
                Stroke::new(2., theme::TRAIL),
            );
            let reach = Rect::from_center_size(at, Vec2::splat(14.));
            if !rect.contains(at) {
                continue;
            }
            icons::register_qa(ui, &dot_label(*time), reach);
            let response = ui
                .interact(
                    reach,
                    ui.id().with(("trail_key", time.to_bits())),
                    if free { Sense::click() } else { Sense::hover() },
                )
                .on_hover_text(format!("Quadro-chave em {time:.2} s"));
            if response.clicked() {
                chosen = Some(*time);
            }
        }
        if let Some(time) = chosen {
            let state = &mut self.studio.animation;
            state.selection = KeySelection::key(&trail.piece, time);
            state.time = time;
            state.preview = true;
            self.studio.playing = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::{
        animation::{Interpolation, Keyframe},
        document::{Entity, Primitive, SceneKind, Transform},
    };

    #[test]
    fn the_trail_of_a_short_clip_covers_it_and_a_long_one_follows_the_cursor() {
        assert_eq!(range(2., 1.), (0., 2.));
        assert_eq!(range(60., 30.), (20., 40.));
        assert_eq!(range(60., 3.), (0., 13.));
        assert!(!follows_cursor(20.) && follows_cursor(20.5));
    }

    #[test]
    fn a_trail_partly_or_wholly_off_screen_draws_without_bridging_gaps() {
        let p = |x: f32| Some(Pos2::new(x, 0.));
        // Nothing or one point on screen: no line, no dot, no panic.
        assert!(runs(&[]).is_empty() && frame_dots(&[]).is_empty());
        assert!(runs(&[None, None]).is_empty() && frame_dots(&[None, None]).is_empty());
        assert!(runs(&[p(1.), None]).is_empty());
        assert!(frame_dots(&[p(1.)]).is_empty());
        assert!(frame_dots(&[p(1.), p(2.)]).is_empty());
        // A point behind the eye splits the line in two, and a lone point draws no line.
        let projected = [p(0.), p(1.), None, p(3.), p(4.), p(5.), None, p(7.)];
        let lines = runs(&projected);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], vec![Pos2::new(0., 0.), Pos2::new(1., 0.)]);
        assert_eq!(lines[1].len(), 3);
        // The ends of the trail get no dot; the points between that land on screen do.
        let dots = frame_dots(&projected);
        assert_eq!(dots.len(), 4);
        assert_eq!(dots[0], Pos2::new(1., 0.));
        assert_eq!(dots[3], Pos2::new(5., 0.));
        // A very long trail is the line alone.
        assert!(frame_dots(&[p(0.); DOTS + 1]).is_empty());
        assert_eq!(frame_dots(&[p(0.); DOTS]).len(), DOTS - 2);
    }

    #[test]
    fn the_trail_goes_through_the_keys_one_point_a_frame() {
        let mut scene = Scene::new("Oficina", SceneKind::ThreeD);
        let mut hand = Entity::new("Mão", Some(Primitive::Cube));
        hand.transform.pivot = [0., 0.5, 0.];
        let id = hand.id.clone();
        scene.entities = vec![hand];
        let mut clip = Clip::new("Acenar");
        for (time, x) in [(0., 0.), (0.5, 1.), (1., 0.)] {
            let mut transform = Transform::default();
            transform.position[0] = x;
            transform.pivot = [0., 0.5, 0.];
            clip.insert_key(
                &id,
                Keyframe {
                    time,
                    transform,
                    interpolation: Interpolation::Linear,
                },
            );
        }
        let trail = compute(&scene, &clip, &id, 0.).unwrap();
        assert_eq!(trail.points.len(), 61);
        assert_eq!(trail.keys.len(), 3);
        // The pivot's world point: the key at 0.5 is one metre along X.
        let (time, at) = trail.keys[1];
        assert_eq!(time, 0.5);
        assert!(at.abs_diff_eq(Vec3::new(1., 0., 0.), 1e-5), "{at}");
        assert!(trail.points[30].abs_diff_eq(at, 1e-4));
        assert_eq!(dot_label(0.5), "Rastro em 0.50 s");
        assert!(compute(&scene, &clip, "ausente", 0.).is_none());
    }
}
