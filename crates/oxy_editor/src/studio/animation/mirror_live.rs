//! Espelhar ao vivo: with it on, a move of a piece that has a partner (its other side, paired
//! as Espelhar pose pairs them) gives the partner the same pose, mirrored, in the same gesture:
//! a key beside the source's while recording on move, otherwise a provisional pose beside its
//! own. The partner's pose at that instant is replaced, not added to.
use oxy_core::{
    animation::mirror::{Axis, Pairing, mirror_transform, pair_pieces},
    document::{Id, Primitive, Scene, Transform},
};
use std::collections::{BTreeMap, BTreeSet};

/// The switch's name, in the Pose menu and in ⋯.
pub(crate) const LABEL: &str = "Espelhar ao vivo";
pub(crate) const HINT: &str = "Espelhar ao vivo: mover ou girar uma peça que tem par (esquerda e \
                               direita) põe a mesma pose, espelhada, na outra. A pose que o par \
                               tinha nesse instante é trocada.";
/// The plane the editor mirrors across, as Espelhar pose and Espelhar animação do.
const AXIS: Axis = Axis::X;

/// What a piece's pairing depends on: the names, parents, rests and shapes of the model's
/// pieces. When it is the same, so is the pairing.
#[derive(Clone, Debug, PartialEq)]
struct PairKey {
    owner: Id,
    pieces: Vec<PieceKey>,
}

type PieceKey = (
    Id,
    String,
    Option<Id>,
    Transform,
    Option<Primitive>,
    Option<(usize, usize)>,
);

impl PairKey {
    fn new(scene: &Scene, owner: &str) -> Self {
        let pieces = scene
            .descendants(owner)
            .iter()
            .filter_map(|id| scene.entity(id))
            .map(|e| {
                (
                    e.id.clone(),
                    e.name.clone(),
                    e.parent.clone(),
                    e.transform.clone(),
                    e.primitive,
                    e.mesh
                        .as_ref()
                        .map(|m| (m.data().vertices.len(), m.data().faces.len())),
                )
            })
            .collect();
        Self {
            owner: owner.to_owned(),
            pieces,
        }
    }
}

/// The pairing of the model being animated, worked out again only when the model changed.
#[derive(Default)]
pub(crate) struct PairingCache {
    shown: Option<(PairKey, Pairing)>,
    /// How many times the pairing was worked out, for the tests.
    pub(crate) computed: usize,
}

impl PairingCache {
    /// The pairing of `owner`'s pieces as `scene` has them.
    pub(crate) fn get(&mut self, scene: &Scene, owner: &str) -> &Pairing {
        let key = PairKey::new(scene, owner);
        if self.shown.as_ref().is_none_or(|(shown, _)| *shown != key) {
            self.computed += 1;
            let pairing = pair_pieces(scene, owner, AXIS);
            self.shown = Some((key, pairing));
        }
        &self.shown.as_ref().expect("just worked out").1
    }
    /// The pairing last worked out for `owner`, as the frame began.
    pub(crate) fn last(&self, owner: &str) -> Option<&Pairing> {
        self.shown
            .as_ref()
            .filter(|(key, _)| key.owner == owner)
            .map(|(_, pairing)| pairing)
    }
}

/// The partner that takes `id`'s mirror: none for the owner and for a piece that is its own
/// partner (a centre piece, one left alone, or one outside the model).
pub(crate) fn partner_of<'a>(pairing: &'a Pairing, owner: &str, id: &'a str) -> Option<&'a str> {
    let partner = pairing.partner(id);
    (id != owner && partner != id && partner != owner).then_some(partner)
}

/// What the status line knows of a piece's other side with Espelhar ao vivo on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Partner<T> {
    /// It has none: the owner, a centre piece, one left alone.
    Alone,
    /// Its other side is selected too: the gizmo moves it itself, and the line says what it
    /// says without the switch.
    Selected,
    /// Its other side, which the next move mirrors onto.
    Side(T),
}

impl Partner<String> {
    pub(crate) fn as_deref(&self) -> Partner<&str> {
        match self {
            Self::Alone => Partner::Alone,
            Self::Selected => Partner::Selected,
            Self::Side(name) => Partner::Side(name),
        }
    }
}

/// The other side of `id` as the status line tells it, with `selected` the pieces selected.
pub(crate) fn seen_partner<'a>(
    pairing: &'a Pairing,
    owner: &str,
    id: &'a str,
    selected: &[Id],
) -> Partner<&'a str> {
    match partner_of(pairing, owner, id) {
        None => Partner::Alone,
        Some(partner) if selected.iter().any(|s| s == partner) => Partner::Selected,
        Some(partner) => Partner::Side(partner),
    }
}

/// The pose `transform` of `source` mirrored onto `partner`, as Espelhar pose mirrors it; None
/// when it would need shear.
pub(crate) fn mirror_onto(
    scene: &Scene,
    source: &str,
    partner: &str,
    transform: &Transform,
) -> Option<Transform> {
    mirror_transform(
        transform,
        &scene.entity(source)?.transform,
        &scene.entity(partner)?.transform,
        AXIS,
    )
}

/// One gesture of the gizmo or of the pose card with Espelhar ao vivo on: the pairing, worked
/// out once as it began, and the pieces it posed.
#[derive(Clone, Debug)]
pub(crate) struct LiveMirror {
    owner: Id,
    pairing: Pairing,
    posed: BTreeSet<Id>,
    /// Each partner's provisional pose when the gesture first reached it.
    start_drafts: BTreeMap<Id, Option<Transform>>,
    /// A partner the mirror would shear was already told about.
    pub(crate) warned: bool,
}

impl LiveMirror {
    pub(crate) fn new(owner: &str, pairing: Pairing) -> Self {
        Self {
            owner: owner.to_owned(),
            pairing,
            posed: BTreeSet::new(),
            start_drafts: BTreeMap::new(),
            warned: false,
        }
    }
    pub(crate) fn owner(&self) -> &str {
        &self.owner
    }
    /// Notes that `id` was posed by the gizmo or the card in this gesture, and answers the
    /// piece that takes its mirror: none when `id` has no partner, and none when the partner is
    /// posed in the same gesture too (the gizmo moves every selected root at once, so the two
    /// sides each keep their own move).
    pub(crate) fn pose(&mut self, scene: &Scene, id: &str) -> Option<Id> {
        self.posed.insert(id.to_owned());
        let partner = partner_of(&self.pairing, &self.owner, id)?;
        (!self.posed.contains(partner) && scene.entity(partner).is_some())
            .then(|| partner.to_owned())
    }
    /// Gives `partner` the provisional pose `mirrored`; with none (the mirror would shear),
    /// the partner goes back to the provisional pose it had when the gesture began. Answers
    /// whether it was mirrored.
    pub(crate) fn mirror_draft(
        &mut self,
        drafts: &mut BTreeMap<Id, Transform>,
        partner: &str,
        mirrored: Option<Transform>,
    ) -> bool {
        let start = self
            .start_drafts
            .entry(partner.to_owned())
            .or_insert_with(|| drafts.get(partner).cloned())
            .clone();
        match (mirrored, start) {
            (Some(pose), _) => {
                drafts.insert(partner.to_owned(), pose);
                true
            }
            (None, Some(pose)) => {
                drafts.insert(partner.to_owned(), pose);
                false
            }
            (None, None) => {
                drafts.remove(partner);
                false
            }
        }
    }
}

/// What the status line says of `piece` with Espelhar ao vivo on, by what it knows of its
/// other side. None where it says what it says without the switch: with its other side selected
/// too, and while not recording a piece with no other side.
pub(crate) fn status(
    recording: bool,
    piece: &str,
    partner: Partner<&str>,
) -> Option<(String, String)> {
    match (recording, partner) {
        (_, Partner::Selected) => None,
        (true, Partner::Side(partner)) => Some((
            format!("Gravando ao mover · {piece} e {partner}"),
            "o par recebe a pose espelhada no cursor".into(),
        )),
        (true, Partner::Alone) => Some((
            format!("Gravando ao mover · {piece}"),
            "sem par para espelhar; o quadro vai para o cursor".into(),
        )),
        (false, Partner::Side(partner)) => Some((
            format!("Peças {piece} e {partner} prontas para posar"),
            "mover uma cria a pose provisória das duas".into(),
        )),
        (false, Partner::Alone) => None,
    }
}

/// The warning, once a gesture, for a partner the mirror would shear.
pub(crate) fn sheared(partner: &str) -> String {
    format!("A peça {partner} ficou como estava: ficaria deformada ao espelhar.")
}

#[cfg(test)]
mod tests {
    use super::super::{AnimationState, record::Frame, record::RecordGesture, record_drafts};
    use super::*;
    use oxy_core::{
        animation::{Clip, Interpolation, Keyframe, sample_clip},
        document::{Entity, Project},
        edit_history::CommandHistory,
        texture_cache::TextureCache,
    };
    use std::f32::consts::TAU;

    /// A body and two arms, one on each side, mirroring each other at rest.
    struct Rig {
        project: Project,
        owner: Id,
        body: Id,
        left: Id,
        right: Id,
    }

    fn rig() -> Rig {
        let mut project = Project::new("Espelhar ao vivo");
        let owner = Entity::new("Boneco", None);
        let mut body = Entity::new("Corpo", Some(Primitive::Cube));
        body.parent = Some(owner.id.clone());
        body.transform.position = [0., 1., 0.];
        let mut left = Entity::new("Braço Esq", Some(Primitive::Cube));
        left.parent = Some(owner.id.clone());
        left.transform.position = [-0.8, 1., 0.];
        left.transform.scale = [0.3, 0.9, 0.3];
        let mut right = Entity::new("Braço Dir", Some(Primitive::Cube));
        right.parent = Some(owner.id.clone());
        right.transform.position = [0.8, 1., 0.];
        right.transform.scale = [0.3, 0.9, 0.3];
        let ids = (
            owner.id.clone(),
            body.id.clone(),
            left.id.clone(),
            right.id.clone(),
        );
        project.scenes[0]
            .entities
            .extend([owner, body, left, right]);
        Rig {
            project,
            owner: ids.0,
            body: ids.1,
            left: ids.2,
            right: ids.3,
        }
    }

    impl Rig {
        fn scene(&self) -> &Scene {
            &self.project.scenes[0]
        }
        fn pairing(&self) -> Pairing {
            pair_pieces(self.scene(), &self.owner, AXIS)
        }
        fn rest(&self, piece: &str) -> Transform {
            self.scene().entity(piece).unwrap().transform.clone()
        }
        fn clip(&self) -> &Clip {
            &self.project.scenes[0].entities[0].clips[0]
        }
        fn set_clip(&mut self, clip: Clip) {
            self.project.scenes[0].entities[0].clips[0] = clip;
        }
        /// `piece`'s keys, as (time, rotation about Z).
        fn keys(&self, piece: &str) -> Vec<(f32, f32)> {
            self.clip()
                .tracks
                .iter()
                .find(|t| t.target == piece)
                .map(|t| {
                    t.keyframes
                        .iter()
                        .map(|k| (k.time, k.transform.rotation[2]))
                        .collect()
                })
                .unwrap_or_default()
        }
    }

    fn turned(rest: &Transform, z: f32) -> Transform {
        let mut transform = rest.clone();
        transform.rotation[2] = z;
        transform
    }

    fn key(clip: &mut Clip, target: &str, time: f32, transform: Transform) {
        clip.insert_key(
            target,
            Keyframe {
                time,
                transform,
                interpolation: Interpolation::Linear,
            },
        );
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    /// A gesture as the editor runs it while recording on move: the gesture's step, then each
    /// frame every piece posed (each with its partner, as the gesture allows) and the clip of
    /// the frame stored. Answers the history and the last frame.
    fn record(
        rig: &mut Rig,
        time: f32,
        frames: &[&[(&str, f32)]],
    ) -> ((CommandHistory, TextureCache), Option<Frame>) {
        let mut history = CommandHistory::new();
        let mut images = TextureCache::default();
        history.begin("Gravar ao mover", &rig.project, &images);
        let mut live = LiveMirror::new(&rig.owner, rig.pairing());
        let mut gesture = RecordGesture::new(rig.clip().clone(), time);
        let mut last = None;
        for frame in frames {
            for &(piece, z) in *frame {
                let partner = live.pose(rig.scene(), piece);
                let scene = rig.scene().clone();
                let clip = rig.clip().clone();
                gesture.pose(
                    &scene,
                    piece,
                    turned(&rig.rest(piece), z),
                    partner.as_deref(),
                    &mut |shown| {
                        let mut preview = scene.clone();
                        sample_clip(&mut preview, &clip, time);
                        preview.entity(shown).unwrap().transform.clone()
                    },
                );
                let frame = gesture.frame(&scene, &rig.owner);
                match &frame {
                    Frame::Still(clip) | Frame::Written(clip, _) => rig.set_clip(clip.clone()),
                    Frame::Refused(why) => panic!("{why}"),
                }
                last = Some(frame);
            }
        }
        history.commit(&rig.project, &mut images).unwrap();
        ((history, images), last)
    }

    #[test]
    fn the_partner_takes_the_mirror_unless_it_is_the_piece_the_owner_or_posed_too() {
        let rig = rig();
        let scene = rig.scene();
        let mut live = LiveMirror::new(&rig.owner, rig.pairing());
        assert_eq!(live.pose(scene, &rig.left), Some(rig.right.clone()));
        assert_eq!(live.pose(scene, &rig.left), Some(rig.right.clone()));
        // The body is on the plane: its own partner.
        assert_eq!(live.pose(scene, &rig.body), None);
        // The owner is the mirror's frame.
        assert_eq!(live.pose(scene, &rig.owner), None);
        // A piece outside the model has no partner here.
        assert_eq!(live.pose(scene, "outra"), None);
        // The gizmo moves both arms at once: the first one still reached the other in the
        // first frame, but from then on each keeps its own move.
        let mut live = LiveMirror::new(&rig.owner, rig.pairing());
        assert_eq!(live.pose(scene, &rig.left), Some(rig.right.clone()));
        assert_eq!(live.pose(scene, &rig.right), None);
        assert_eq!(live.pose(scene, &rig.left), None);
        let pairing = rig.pairing();
        assert_eq!(
            partner_of(&pairing, &rig.owner, &rig.left),
            Some(rig.right.as_str())
        );
        assert_eq!(partner_of(&pairing, &rig.owner, &rig.body), None);
        assert_eq!(partner_of(&pairing, &rig.owner, &rig.owner), None);
    }

    #[test]
    fn one_gesture_writes_both_tracks_in_one_step_and_a_new_track_starts_at_0() {
        let mut rig = rig();
        let (left, right) = (rig.left.clone(), rig.right.clone());
        let mut clip = Clip::new("Acenar");
        key(&mut clip, &left, 0., turned(&rig.rest(&left), 0.));
        key(&mut clip, &left, 1., turned(&rig.rest(&left), 0.));
        rig.project.scenes[0].entities[0].clips.push(clip);
        let base = rig.project.clone();
        let ((mut history, mut images), last) =
            record(&mut rig, 0.5, &[&[(&left, 0.1)], &[(&left, 0.4)]]);
        assert_eq!(
            history.undo_len(),
            1,
            "one step of the undo for the whole gesture"
        );
        let Some(Frame::Written(_, written)) = last else {
            panic!("the gesture wrote nothing");
        };
        assert_eq!(written.key_count(), 2, "both keys selected: {written:?}");
        assert!(written.contains(&left, 0.5) && written.contains(&right, 0.5));
        assert_eq!(rig.keys(&left), vec![(0., 0.), (0.5, 0.4), (1., 0.)]);
        // The partner's new track: its own pose at 0, as the source's would be, and the
        // mirror at the cursor.
        let keys = rig.keys(&right);
        assert_eq!(keys.len(), 2, "{keys:?}");
        assert!(near(keys[0].0, 0.) && near(keys[0].1, 0.), "{keys:?}");
        assert!(near(keys[1].0, 0.5) && near(keys[1].1, -0.4), "{keys:?}");
        let track = rig
            .clip()
            .tracks
            .iter()
            .find(|t| t.target == right)
            .unwrap();
        assert_eq!(track.keyframes[0].transform.position, [0.8, 1., 0.]);
        assert_eq!(track.keyframes[1].transform.position, [0.8, 1., 0.]);
        assert_eq!(track.keyframes[1].transform.scale, [0.3, 0.9, 0.3]);
        assert_eq!(rig.clip().tracks.len(), 2);
        // Undone, both tracks go back at once.
        history.undo(&mut rig.project, &mut images).unwrap();
        assert_eq!(rig.project, base);
    }

    /// The partner's new track keeps at 0 s the pose it showed, even when that is not the
    /// mirror of where the source started: the clip does not jump at its start.
    #[test]
    fn a_new_track_of_the_partner_keeps_its_own_pose_at_0() {
        let mut rig = rig();
        let (left, right) = (rig.left.clone(), rig.right.clone());
        let mut clip = Clip::new("Acenar");
        // The left arm holds 0.3 rad the whole clip; the right one has no track, at rest.
        key(&mut clip, &left, 0., turned(&rig.rest(&left), 0.3));
        key(&mut clip, &left, 1., turned(&rig.rest(&left), 0.3));
        rig.project.scenes[0].entities[0].clips.push(clip);
        let _ = record(&mut rig, 0.5, &[&[(&left, 0.4)], &[(&left, 0.5)]]);
        assert_eq!(rig.keys(&left), vec![(0., 0.3), (0.5, 0.5), (1., 0.3)]);
        let keys = rig.keys(&right);
        assert_eq!(keys.len(), 2, "{keys:?}");
        // Its own rest at 0, not the mirror of the left arm's start (-0.3).
        assert!(near(keys[0].0, 0.) && near(keys[0].1, 0.), "{keys:?}");
        assert!(near(keys[1].0, 0.5) && near(keys[1].1, -0.5), "{keys:?}");
    }

    #[test]
    fn the_partner_turns_on_past_half_a_turn_and_keeps_its_own_winding() {
        let mut rig = rig();
        let (left, right) = (rig.left.clone(), rig.right.clone());
        let mut clip = Clip::new("Girar");
        key(&mut clip, &left, 0., turned(&rig.rest(&left), 0.));
        key(&mut clip, &right, 0., turned(&rig.rest(&right), 0.));
        rig.project.scenes[0].entities[0].clips.push(clip);
        // One drag past 180°: the partner follows the other way round, never back the short
        // way.
        let frames: Vec<[(&str, f32); 1]> = [0.1, 1.5, 2.5, 3.0, 3.3, 3.6]
            .map(|z| [(left.as_str(), z)])
            .to_vec();
        let frames: Vec<&[(&str, f32)]> = frames.iter().map(|f| f.as_slice()).collect();
        record(&mut rig, 0.5, &frames);
        assert!(near(rig.keys(&left)[1].1, 3.6), "{:?}", rig.keys(&left));
        assert!(near(rig.keys(&right)[1].1, -3.6), "{:?}", rig.keys(&right));

        // The source's track went a whole turn earlier and the partner's did not: a nudge
        // gives the partner the nudge mirrored, not a whole turn of its own.
        let mut rig = self::rig();
        let (left, right) = (rig.left.clone(), rig.right.clone());
        let mut clip = Clip::new("Volta");
        key(&mut clip, &left, 0., turned(&rig.rest(&left), 0.));
        key(&mut clip, &left, 1., turned(&rig.rest(&left), TAU));
        key(&mut clip, &right, 0., turned(&rig.rest(&right), 0.));
        key(&mut clip, &right, 1., turned(&rig.rest(&right), 0.));
        rig.project.scenes[0].entities[0].clips.push(clip);
        let mut preview = rig.scene().clone();
        sample_clip(&mut preview, rig.clip(), 1.);
        let shown = preview.entity(&left).unwrap().transform.rotation[2];
        record(&mut rig, 1., &[&[(&left, shown + 0.1)]]);
        assert!(
            near(rig.keys(&left)[1].1, TAU + 0.1),
            "{:?}",
            rig.keys(&left)
        );
        assert!(near(rig.keys(&right)[1].1, -0.1), "{:?}", rig.keys(&right));
    }

    #[test]
    fn two_sides_posed_together_each_keep_their_own_move() {
        let mut rig = rig();
        let (left, right) = (rig.left.clone(), rig.right.clone());
        let mut clip = Clip::new("Juntos");
        key(&mut clip, &left, 0., turned(&rig.rest(&left), 0.));
        rig.project.scenes[0].entities[0].clips.push(clip);
        record(
            &mut rig,
            0.5,
            &[
                &[(&left, 0.2), (&right, 0.3)],
                &[(&left, 0.4), (&right, 0.5)],
            ],
        );
        assert!(near(rig.keys(&left)[1].1, 0.4), "{:?}", rig.keys(&left));
        let right_keys = rig.keys(&right);
        assert!(
            right_keys
                .iter()
                .any(|(t, z)| near(*t, 0.5) && near(*z, 0.5)),
            "the right arm keeps its own move: {right_keys:?}"
        );
        // Its track starts from its own pose at rest, as the gesture found it.
        assert!(near(right_keys[0].0, 0.) && near(right_keys[0].1, 0.));
    }

    #[test]
    fn without_recording_the_partner_gets_a_draft_and_gravar_writes_both_in_one_step() {
        let mut rig = rig();
        let (left, right) = (rig.left.clone(), rig.right.clone());
        rig.project.scenes[0].entities[0]
            .clips
            .push(Clip::new("Pose"));
        let base = rig.project.clone();
        let mut state = AnimationState {
            time: 0.5,
            draft_time: Some(0.5),
            ..Default::default()
        };
        let mut live = LiveMirror::new(&rig.owner, rig.pairing());
        for z in [0.2, 0.7] {
            let pose = turned(&rig.rest(&left), z);
            state.drafts.insert(left.clone(), pose.clone());
            let partner = live.pose(rig.scene(), &left).unwrap();
            let mirrored = mirror_onto(rig.scene(), &left, &partner, &pose);
            assert!(live.mirror_draft(&mut state.drafts, &partner, mirrored));
        }
        assert_eq!(state.drafts.len(), 2);
        assert!(near(state.drafts[&right].rotation[2], -0.7));
        assert_eq!(state.drafts[&right].position, [0.8, 1., 0.]);
        // Gravar poses alteradas: both, in one step.
        let mut history = CommandHistory::new();
        let mut images = TextureCache::default();
        history.begin("Gravar poses", &rig.project, &images);
        let mut clip = rig.clip().clone();
        let scope = rig.scene().descendants(&rig.owner);
        assert_eq!(record_drafts(&mut state, &mut clip, &scope).unwrap(), 2);
        assert!(state.drafts.is_empty());
        rig.set_clip(clip);
        history.commit(&rig.project, &mut images).unwrap();
        assert_eq!(history.undo_len(), 1);
        assert_eq!(rig.keys(&left), vec![(0.5, 0.7)]);
        assert_eq!(rig.keys(&right), vec![(0.5, -0.7)]);
        history.undo(&mut rig.project, &mut images).unwrap();
        assert_eq!(rig.project, base);
    }

    #[test]
    fn a_mirror_that_would_shear_leaves_the_partner_as_it_was() {
        let mut rig = rig();
        let (left, right) = (rig.left.clone(), rig.right.clone());
        // The rests no longer mirror each other: the left arm leans at rest. Stretched and
        // turned, its pose mirrored onto the right arm would need shear.
        rig.project.scenes[0]
            .entity_mut(&left)
            .unwrap()
            .transform
            .rotation[2] = 0.3;
        let rest_left = rig.rest(&left);
        let mut pose = turned(&rest_left, 0.9);
        pose.scale = [0.3, 2.5, 0.3];
        assert_eq!(mirror_onto(rig.scene(), &left, &right, &pose), None);
        // Drafts: the partner goes back to what it had when the gesture began.
        let mut drafts = BTreeMap::new();
        let mut live = LiveMirror::new(&rig.owner, rig.pairing());
        assert_eq!(live.pose(rig.scene(), &left), Some(right.clone()));
        let fine = mirror_onto(rig.scene(), &left, &right, &turned(&rest_left, 0.5));
        assert!(fine.is_some());
        assert!(live.mirror_draft(&mut drafts, &right, fine));
        assert!(!live.mirror_draft(&mut drafts, &right, None));
        assert!(
            !drafts.contains_key(&right),
            "no provisional pose of its own"
        );
        let mut own = BTreeMap::from([(right.clone(), turned(&rig.rest(&right), 0.1))]);
        let mut live = LiveMirror::new(&rig.owner, rig.pairing());
        live.pose(rig.scene(), &left);
        assert!(!live.mirror_draft(&mut own, &right, None));
        assert!(near(own[&right].rotation[2], 0.1));
        // Recording: only the piece itself is written.
        let mut clip = Clip::new("Torto");
        key(&mut clip, &left, 0., rest_left.clone());
        rig.project.scenes[0].entities[0].clips.push(clip.clone());
        let mut gesture = RecordGesture::new(clip, 0.5);
        let scene = rig.scene().clone();
        let mut shown = |piece: &str| scene.entity(piece).unwrap().transform.clone();
        assert!(!gesture.pose(&scene, &left, pose, Some(&right), &mut shown));
        let Frame::Written(clip, written) = gesture.frame(&scene, &rig.owner) else {
            panic!("the piece itself is recorded");
        };
        assert_eq!(written.key_count(), 1);
        assert!(clip.tracks.iter().all(|t| t.target != right));
        assert_eq!(
            sheared("Braço Dir"),
            "A peça Braço Dir ficou como estava: ficaria deformada ao espelhar."
        );
    }

    #[test]
    fn the_pairing_is_worked_out_again_only_when_the_model_changes() {
        let mut rig = rig();
        let mut cache = PairingCache::default();
        for _ in 0..5 {
            assert_eq!(
                cache.get(rig.scene(), &rig.owner).partner(&rig.left),
                rig.right
            );
        }
        assert_eq!(cache.computed, 1, "the same model five frames");
        assert!(cache.last(&rig.owner).is_some() && cache.last(&rig.left).is_none());
        // Renamed and moved off the mirrored place, the arm has no partner any more.
        let arm = rig.project.scenes[0].entity_mut(&rig.left).unwrap();
        arm.name = "Braço".into();
        arm.transform.position = [-0.5, 1., 0.];
        assert_eq!(
            cache.get(rig.scene(), &rig.owner).partner(&rig.left),
            rig.left
        );
        assert_eq!(cache.computed, 2);
    }

    #[test]
    fn the_status_line_names_the_pieces_a_move_writes() {
        assert_eq!(
            status(true, "Braço Esq", Partner::Side("Braço Dir")),
            Some((
                "Gravando ao mover · Braço Esq e Braço Dir".into(),
                "o par recebe a pose espelhada no cursor".into()
            ))
        );
        assert_eq!(
            status(true, "Corpo", Partner::Alone),
            Some((
                "Gravando ao mover · Corpo".into(),
                "sem par para espelhar; o quadro vai para o cursor".into()
            ))
        );
        assert_eq!(
            status(false, "Braço Esq", Partner::Side("Braço Dir")),
            Some((
                "Peças Braço Esq e Braço Dir prontas para posar".into(),
                "mover uma cria a pose provisória das duas".into()
            ))
        );
        assert_eq!(
            status(false, "Corpo", Partner::Alone),
            None,
            "as without the switch"
        );
        // Both arms selected: the line says what it says without the switch, recording or
        // not, and never that the arm has no other side.
        let rig = rig();
        let pairing = rig.pairing();
        let both = [rig.left.clone(), rig.right.clone()];
        let seen = seen_partner(&pairing, &rig.owner, &rig.left, &both);
        assert_eq!(seen, Partner::Selected);
        assert_eq!(status(true, "Braço Esq", seen), None);
        assert_eq!(status(false, "Braço Esq", seen), None);
        assert_eq!(
            seen_partner(&pairing, &rig.owner, &rig.left, &both[..1]),
            Partner::Side(rig.right.as_str())
        );
        assert_eq!(
            seen_partner(&pairing, &rig.owner, &rig.body, &both),
            Partner::Alone
        );
    }
}
