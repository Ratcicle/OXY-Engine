//! Gravar ao mover: with it on, a move of the gizmo or of the pose card writes a key at the
//! cursor, no provisional pose in between. The whole gesture is one step of the undo. With
//! Espelhar ao vivo on ([`super::mirror_live`]), the partner's key is written in the same
//! gesture, and without Gravar ao mover the partner gets a provisional pose too.
use super::mirror_live::{self, LiveMirror};
use crate::{app::Editor, graph_ui::text_input_active};
use oxy_core::{
    animation::{
        Clip, SAME_INSTANT,
        keys::KeySelection,
        pose::{PoseChange, record_change, record_key},
    },
    document::{Id, Scene, Transform},
};
use std::{collections::BTreeMap, f32::consts::TAU};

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
    /// The partners given the mirror of a posed piece (Espelhar ao vivo): the source's pose
    /// when the gesture began and now, each mirrored onto the partner. The partner's key is
    /// that start, wound to the partner's own track, plus the turn the gesture mirrored, so a
    /// turn past half a turn carries on and the first frame does not spin a whole turn. None
    /// where the mirror would shear: the partner keeps its pose.
    mirrored: BTreeMap<Id, Option<(Transform, Transform)>>,
    /// The pose each partner showed when the gesture first reached it: the key at 0 of a track
    /// the gesture creates, and the start of its own move if the gesture poses it later.
    held: BTreeMap<Id, Transform>,
}

/// What one frame of a recording gesture makes of the clip.
#[derive(Debug)]
pub(crate) enum Frame {
    /// Nothing is away from where it began: the clip as the gesture found it.
    Still(Clip),
    /// The clip with the gesture's keys, and those keys.
    Written(Clip, KeySelection),
    /// Why the move cannot be recorded; the clip keeps its last good frame.
    Refused(String),
}

impl RecordGesture {
    pub(crate) fn new(start: Clip, time: f32) -> Self {
        Self {
            start,
            time,
            before: BTreeMap::new(),
            after: BTreeMap::new(),
            mirrored: BTreeMap::new(),
            held: BTreeMap::new(),
        }
    }
    /// The changes of the gesture so far: the pieces posed, then the partners mirrored.
    fn changes(&self) -> Vec<PoseChange> {
        let mut changes: Vec<PoseChange> = self
            .after
            .iter()
            .filter_map(|(id, after)| {
                Some(PoseChange {
                    target: id.clone(),
                    before: self.before.get(id)?.clone(),
                    after: after.clone(),
                })
            })
            .collect();
        for (partner, mirror) in &self.mirrored {
            if let Some((before, after)) = mirror
                && !self.after.contains_key(partner)
            {
                changes.push(PoseChange {
                    target: partner.clone(),
                    before: before.clone(),
                    after: after.clone(),
                });
            }
        }
        changes
    }
    /// `id` posed at `transform` in this frame, and `partner` given its mirror. `shown` is the
    /// pose on screen of a piece the gesture reaches for the first time. Answers false when
    /// the mirror would shear the partner, which then keeps its pose.
    pub(crate) fn pose(
        &mut self,
        scene: &Scene,
        id: &str,
        transform: Transform,
        partner: Option<&str>,
        shown: &mut dyn FnMut(&str) -> Transform,
    ) -> bool {
        if !self.before.contains_key(id) {
            // A partner mirrored earlier in the gesture starts from what it showed before.
            let start = self.held.get(id).cloned().unwrap_or_else(|| shown(id));
            self.before.insert(id.to_owned(), start);
        }
        self.after.insert(id.to_owned(), transform.clone());
        // Posed itself, a piece is nobody's mirror any more.
        self.mirrored.remove(id);
        let Some(partner) = partner else {
            return true;
        };
        if !self.held.contains_key(partner) {
            let start = self
                .before
                .get(partner)
                .cloned()
                .unwrap_or_else(|| shown(partner));
            self.held.insert(partner.to_owned(), start);
        }
        let mirror = mirror_live::mirror_onto(scene, id, partner, &self.before[id])
            .zip(mirror_live::mirror_onto(scene, id, partner, &transform));
        let whole = mirror.is_some();
        self.mirrored.insert(partner.to_owned(), mirror);
        whole
    }
    /// The clip with the whole gesture written again from the clip it began with.
    pub(crate) fn frame(&self, scene: &Scene, owner: &str) -> Frame {
        let mut clip = self.start.clone();
        let changes = self.changes();
        if !moved(&changes) {
            return Frame::Still(clip);
        }
        match record_change(&mut clip, scene, owner, &changes, self.time) {
            Ok(written) => {
                // A partner's track the gesture creates starts, as the source's does, from the
                // pose the partner showed, not from the source's start mirrored.
                for (partner, mirror) in &self.mirrored {
                    let created = self
                        .start
                        .tracks
                        .iter()
                        .find(|t| t.target == *partner)
                        .is_none_or(|t| t.keyframes.is_empty());
                    let at = written
                        .keys()
                        .iter()
                        .find(|key| key.target == *partner)
                        .map(|key| key.time);
                    if mirror.is_some()
                        && created
                        && at.is_some_and(|at| at > SAME_INSTANT)
                        && let Some(held) = self.held.get(partner)
                    {
                        let mut held = held.clone();
                        if let Some(entity) = scene.entity(partner) {
                            held.pivot = entity.transform.pivot;
                        }
                        record_key(&mut clip, partner, 0., held);
                    }
                }
                Frame::Written(clip, written)
            }
            Err(why) => Frame::Refused(why),
        }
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
    /// cursor while recording, otherwise the provisional pose of always. With Espelhar ao vivo
    /// on, the piece's partner takes the same pose, mirrored, the same way.
    pub(crate) fn pose_animation_piece(&mut self, id: &str, transform: Transform) {
        let partner = self.live_partner(id);
        let whole = if self.recording() {
            self.record_pose(id, transform, partner.as_deref())
        } else {
            self.set_animation_draft_transform(id, transform.clone());
            match &partner {
                // Only once the piece's own provisional pose was taken.
                Some(partner) if self.studio.animation.drafts.get(id) == Some(&transform) => {
                    let mirrored = mirror_live::mirror_onto(self.scene(), id, partner, &transform);
                    let mut live = self.studio.animation.mirror.take();
                    let whole = live.as_mut().is_none_or(|live| {
                        live.mirror_draft(&mut self.studio.animation.drafts, partner, mirrored)
                    });
                    self.studio.animation.mirror = live;
                    whole
                }
                _ => true,
            }
        };
        if !whole
            && let Some(partner) = &partner
            && let Some(live) = &mut self.studio.animation.mirror
            && !live.warned
        {
            live.warned = true;
            let name = self
                .scene()
                .entity(partner)
                .map(|e| e.name.clone())
                .unwrap_or_default();
            self.studio.animation.message = mirror_live::sheared(&name);
            // Told again in a new gesture even when the last warning was the same.
            self.studio.animation_warning = None;
        }
    }
    /// Whether a pose typed in the card of the key at `time` goes through
    /// [`Self::pose_animation_key`]: while recording with Espelhar ao vivo on, so the partner
    /// follows there too.
    pub(crate) fn key_card_mirrors(&self, time: f32) -> bool {
        self.recording()
            && self.mirror_live()
            && (time - self.studio.animation.time).abs() < SAME_INSTANT
    }
    /// Poses `id` at `edited`, which is the pose `key` of its key at the cursor with a number
    /// changed. The angles of a key are wound to its track: the gesture gets its own angles, the
    /// ones on screen when it began, with what the number changed.
    pub(crate) fn pose_animation_key(&mut self, id: &str, key: &Transform, mut edited: Transform) {
        // The card shows the key, not the Pose-base: the gesture starts from the key's pose, so a
        // number equal to the one at rest is a move too.
        self.studio.animation.preview = true;
        let clip = self.chosen_animation().map(|clip| clip.id.clone());
        let gesture = self.studio.animation.record.as_ref();
        let posing = gesture
            .filter(|gesture| clip.as_ref() == Some(&gesture.start.id))
            .and_then(|gesture| gesture.after.get(id).cloned());
        let began = posing.is_some();
        if let Some(posed) = posing.or_else(|| self.animation_draft_transform(id)) {
            for (axis, angle) in edited.rotation.iter_mut().enumerate() {
                let mut turns = posed.rotation[axis] - key.rotation[axis];
                if !began {
                    // Rounding may leave the pose on screen a little away from the key: only the
                    // whole turns between them count.
                    turns = (turns / TAU).round() * TAU;
                }
                if turns.abs() > 1e-4 {
                    *angle += turns;
                }
            }
        }
        self.pose_animation_piece(id, edited);
    }
    /// The piece that takes `id`'s mirror in this gesture, with Espelhar ao vivo on; the
    /// gesture begins here, with the model's pairing worked out once.
    fn live_partner(&mut self, id: &str) -> Option<Id> {
        if !self.mirror_live() {
            self.studio.animation.mirror = None;
            return None;
        }
        let owner = self.studio.owner.clone()?;
        if self
            .studio
            .animation
            .mirror
            .as_ref()
            .is_none_or(|live| live.owner() != owner)
        {
            let mut cache = std::mem::take(&mut self.studio.animation.pairing);
            let pairing = cache.get(self.scene(), &owner).clone();
            self.studio.animation.pairing = cache;
            self.studio.animation.mirror = Some(LiveMirror::new(&owner, pairing));
        }
        let mut live = self.studio.animation.mirror.take()?;
        let partner = live.pose(self.scene(), id);
        self.studio.animation.mirror = Some(live);
        partner
    }
    /// What the status line tells of `id`'s other side, with Espelhar ao vivo on: the one the
    /// next move mirrors onto, named, or that it is selected too (the gizmo moves it itself),
    /// or that there is none.
    pub(crate) fn live_partner_seen(&self, id: &str) -> mirror_live::Partner<String> {
        use mirror_live::Partner;
        let Some((owner, pairing)) = self
            .studio
            .owner
            .as_deref()
            .filter(|_| self.mirror_live())
            .and_then(|owner| Some((owner, self.studio.animation.pairing.last(owner)?)))
        else {
            return Partner::Alone;
        };
        match mirror_live::seen_partner(pairing, owner, id, &self.selection.ids) {
            Partner::Alone => Partner::Alone,
            Partner::Selected => Partner::Selected,
            Partner::Side(partner) => match self.scene().entity(partner) {
                Some(e) => Partner::Side(e.name.clone()),
                None => Partner::Alone,
            },
        }
    }
    /// Keeps the pairing of the model being animated up to date for the status line, with
    /// Espelhar ao vivo on.
    pub(crate) fn refresh_live_pairing(&mut self) {
        let Some(owner) = self.studio.owner.clone().filter(|_| self.mirror_live()) else {
            return;
        };
        let mut cache = std::mem::take(&mut self.studio.animation.pairing);
        cache.get(self.scene(), &owner);
        self.studio.animation.pairing = cache;
    }
    /// Records `id`'s pose in the gesture, and its partner's; answers false when the mirror
    /// would shear the partner.
    fn record_pose(&mut self, id: &str, transform: Transform, partner: Option<&str>) -> bool {
        if !transform.finite() || self.scene().entity(id).is_none() {
            return true;
        }
        let (Some(owner), Some(clip)) = (self.studio.owner.clone(), self.chosen_animation()) else {
            return true;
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
            self.studio.animation.record =
                Some(RecordGesture::new(start, self.studio.animation.time));
        }
        let Some(mut gesture) = self.studio.animation.record.take() else {
            return true;
        };
        // The pose on screen when a piece first moves in the gesture.
        let whole = gesture.pose(self.scene(), id, transform, partner, &mut |piece| {
            self.animation_draft_transform(piece).unwrap_or_default()
        });
        let frame = gesture.frame(self.scene(), &owner);
        let posed: Vec<Id> = gesture.after.keys().cloned().collect();
        self.studio.animation.record = Some(gesture);
        match frame {
            // A handle only pressed, or a drag back to where it began: nothing to record, and
            // the key an earlier frame of the gesture wrote goes again.
            Frame::Still(clip) => self.store_animation(clip),
            Frame::Written(clip, written) => {
                self.store_animation(clip);
                let state = &mut self.studio.animation;
                // Only the keys of the pieces posed, not their partners': Propriedades goes on
                // showing the pose of the piece being moved.
                let mut keys = written.keys().to_vec();
                keys.retain(|key| posed.contains(&key.target));
                // The key went to the cursor's frame: the cursor goes there too, so the piece
                // follows the gizmo even from between two frames.
                if let Some(key) = keys.first().or_else(|| written.keys().first()) {
                    state.time = key.time;
                }
                state.selection = KeySelection::new(keys, Vec::new());
                state.preview = true;
                self.studio.playing = false;
            }
            // The clip keeps the last good frame; the same refusal again is not told again.
            Frame::Refused(why) => {
                if self.studio.animation.message != why {
                    self.studio.animation.message = why;
                }
            }
        }
        whole
    }
    /// Lets go of the gesture once nothing holds it: the button up and no field being typed.
    /// Espelhar ao vivo's gesture ends with it, recording or not.
    pub(crate) fn end_record_gesture(&mut self, ctx: &egui::Context) {
        let state = &self.studio.animation;
        if (state.record.is_some() || state.mirror.is_some())
            && !ctx.input(|i| i.pointer.any_down())
            && !text_input_active(ctx)
        {
            self.studio.animation.record = None;
            self.studio.animation.mirror = None;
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
            before: BTreeMap::from([("braço".to_owned(), Transform::default())]),
            ..RecordGesture::new(Clip::new("Acenar"), 0.5)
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
            before: BTreeMap::from([(arm_id.clone(), Transform::default())]),
            // Between two frames: the key goes to the nearest one.
            ..RecordGesture::new(clip, 0.504)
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
