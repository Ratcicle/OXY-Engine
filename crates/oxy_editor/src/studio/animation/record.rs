//! Gravar ao mover: with it on, a move of the gizmo or of the pose card writes a key at the
//! cursor, no provisional pose in between. The whole gesture is one step of the undo.
use crate::{app::Editor, graph_ui::text_input_active};
use oxy_core::{
    animation::{
        Clip,
        pose::{PoseChange, record_change},
    },
    document::{Id, Transform},
};
use std::collections::BTreeMap;

/// The name of the step of the undo of one gesture.
pub(crate) const STEP: &str = "Gravar ao mover";
/// The switch's name, and its reason to be off.
pub(crate) const LABEL: &str = "Gravar ao mover";

/// A gesture recording while it lasts: the clip as it was when it began and the pose of each
/// piece then, so that every frame writes the whole move again from the start.
#[derive(Clone, Debug)]
pub(crate) struct RecordGesture {
    start: Clip,
    time: f32,
    before: BTreeMap<Id, Transform>,
    after: BTreeMap<Id, Transform>,
}

impl RecordGesture {
    /// The changes of the gesture so far.
    fn changes(&self) -> Vec<PoseChange> {
        self.after
            .iter()
            .filter_map(|(id, after)| {
                Some(PoseChange {
                    target: id.clone(),
                    before: self.before.get(id)?.clone(),
                    after: after.clone(),
                })
            })
            .collect()
    }
}

/// Whether any piece of the gesture is away from where it began: a gesture that moved nothing
/// (yet, or any more) records nothing, and that is no refusal.
fn moved(changes: &[PoseChange]) -> bool {
    changes.iter().any(|change| change.before != change.after)
}

impl Editor {
    /// Whether a move of a piece writes a key now: Gravar ao mover on, an animation chosen and
    /// no provisional pose (it cannot be turned on while one waits).
    pub(crate) fn recording(&self) -> bool {
        self.record_on_move()
            && self.studio.animation.drafts.is_empty()
            && self.chosen_animation().is_some()
    }
    /// Where a pose from the gizmo or the pose card goes in the Animação tab: a key at the
    /// cursor while recording, otherwise the provisional pose of always.
    pub(crate) fn pose_animation_piece(&mut self, id: &str, transform: Transform) {
        if self.recording() {
            self.record_pose(id, transform);
        } else {
            self.set_animation_draft_transform(id, transform);
        }
    }
    fn record_pose(&mut self, id: &str, transform: Transform) {
        if !transform.finite() || self.scene().entity(id).is_none() {
            return;
        }
        let (Some(owner), Some(clip)) = (self.studio.owner.clone(), self.chosen_animation()) else {
            return;
        };
        let clip_id = clip.id.clone();
        if self
            .studio
            .animation
            .record
            .as_ref()
            .is_none_or(|gesture| gesture.start.id != clip_id)
        {
            let start = clip.clone();
            self.begin_gesture_step(STEP);
            // A refusal warns once per gesture, even one an earlier gesture already told.
            self.studio.animation.message.clear();
            self.studio.animation_warning = None;
            self.studio.animation.record = Some(RecordGesture {
                start,
                time: self.studio.animation.time,
                before: BTreeMap::new(),
                after: BTreeMap::new(),
            });
        }
        if !self
            .studio
            .animation
            .record
            .as_ref()
            .is_some_and(|g| g.before.contains_key(id))
        {
            // The pose on screen when this piece first moved in the gesture.
            let shown = self.animation_draft_transform(id).unwrap_or_default();
            if let Some(gesture) = &mut self.studio.animation.record {
                gesture.before.insert(id.to_owned(), shown);
            }
        }
        let Some(gesture) = &mut self.studio.animation.record else {
            return;
        };
        gesture.after.insert(id.to_owned(), transform);
        let mut clip = gesture.start.clone();
        let (changes, time) = (gesture.changes(), gesture.time);
        if !moved(&changes) {
            // A handle only pressed, or a drag back to where it began: nothing to record, and
            // the key an earlier frame of the gesture wrote goes again.
            self.store_animation(clip);
            return;
        }
        match record_change(&mut clip, self.scene(), &owner, &changes, time) {
            Ok(written) => {
                self.store_animation(clip);
                let state = &mut self.studio.animation;
                // The key went to the cursor's frame: the cursor goes there too, so the piece
                // follows the gizmo even from between two frames.
                if let Some(key) = written.keys().first() {
                    state.time = key.time;
                }
                state.selection = written;
                state.preview = true;
                self.studio.playing = false;
            }
            // The clip keeps the last good frame; the same refusal again is not told again.
            Err(why) => {
                if self.studio.animation.message != why {
                    self.studio.animation.message = why;
                }
            }
        }
    }
    /// Lets go of the gesture once nothing holds it: the button up and no field being typed.
    pub(crate) fn end_record_gesture(&mut self, ctx: &egui::Context) {
        if self.studio.animation.record.is_some()
            && !ctx.input(|i| i.pointer.any_down())
            && !text_input_active(ctx)
        {
            self.studio.animation.record = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::{
        animation::{Interpolation, Keyframe},
        document::{Entity, Primitive, Project},
        edit_history::CommandHistory,
        texture_cache::TextureCache,
    };

    /// A handle pressed without a move, or dragged back where it began, moved nothing: the
    /// gesture writes the clip it began with, with no refusal to warn about.
    #[test]
    fn a_gesture_back_where_it_began_records_nothing_and_is_no_refusal() {
        let mut turned = Transform::default();
        turned.rotation[2] = 0.4;
        let mut gesture = RecordGesture {
            start: Clip::new("Acenar"),
            time: 0.5,
            before: BTreeMap::from([("braço".to_owned(), Transform::default())]),
            after: BTreeMap::new(),
        };
        // The press frame: the pose shown, as it was.
        gesture
            .after
            .insert("braço".to_owned(), Transform::default());
        assert!(!moved(&gesture.changes()));
        // One cell away, then back.
        gesture.after.insert("braço".to_owned(), turned);
        assert!(moved(&gesture.changes()));
        gesture
            .after
            .insert("braço".to_owned(), Transform::default());
        assert!(!moved(&gesture.changes()));
        assert!(
            gesture.start.tracks.is_empty(),
            "the clip goes back as it began"
        );
    }

    /// What a gesture does to the document, as the editor runs it: the gesture's step, then
    /// each frame the whole move again from the clip it began with.
    #[test]
    fn a_recorded_gesture_writes_one_key_at_the_cursor_in_one_step() {
        let mut project = Project::new("Gravar ao mover");
        let root = Entity::new("Boneco", None);
        let mut arm = Entity::new("Braço", Some(Primitive::Cube));
        arm.parent = Some(root.id.clone());
        let (root_id, arm_id) = (root.id.clone(), arm.id.clone());
        let mut clip = Clip::new("Acenar");
        clip.insert_key(
            &arm_id,
            Keyframe {
                time: 0.,
                transform: Transform::default(),
                interpolation: Interpolation::Linear,
            },
        );
        project.scenes[0].entities.extend([root, arm]);
        project.scenes[0].entities[0].clips.push(clip.clone());
        let base = project.clone();
        let mut gesture = RecordGesture {
            start: clip,
            // Between two frames: the key goes to the nearest one.
            time: 0.504,
            before: BTreeMap::from([(arm_id.clone(), Transform::default())]),
            after: BTreeMap::new(),
        };
        let mut history = CommandHistory::new();
        let mut images = TextureCache::default();
        history.begin(STEP, &project, &images);
        let mut written = None;
        for turn in [0.1, 0.4, 0.8] {
            let mut after = Transform::default();
            after.rotation[2] = turn;
            gesture.after.insert(arm_id.clone(), after);
            let mut clip = gesture.start.clone();
            let keys = record_change(
                &mut clip,
                &project.scenes[0].clone(),
                &root_id,
                &gesture.changes(),
                gesture.time,
            )
            .unwrap();
            project.scenes[0].entities[0].clips[0] = clip;
            written = Some(keys);
        }
        history.commit(&project, &mut images).unwrap();
        assert_eq!(history.undo_len(), 1, "one step for the whole gesture");
        let keys = written.unwrap();
        assert_eq!(keys.key_count(), 1);
        assert!(
            (keys.keys()[0].time - 0.5).abs() < 1e-6,
            "on the frame grid"
        );
        let track = &project.scenes[0].entities[0].clips[0].tracks[0];
        assert_eq!(track.keyframes.len(), 2, "not one key a frame");
        assert!((track.keyframes[1].transform.rotation[2] - 0.8).abs() < 1e-6);
        history.undo(&mut project, &mut images).unwrap();
        assert_eq!(project, base);
    }
}
