//! The timeline's editing tools on real models: selection within the model, moving,
//! stretching and speed, reversing, copying and pasting keys and poses, mirroring, recording
//! on move, long turns, and the ghosts and trail the viewport draws.
use glam::{Mat4, Vec3};
use oxy_core::animation::{
    AnimationEvent, Clip, Interpolation, Keyframe, Snap, Track,
    ghosts::{GhostSettings, MAX_TRAIL_SAMPLES, PoseSampler, ghost_times, trail, trail_keys},
    keys::{
        CopiedKeys, CopiedTrack, EventRef, FRAME, KeyRef, KeySelection, change_speed, copy_keys,
        delete_keys, duplicate_keys, move_keys, paste_keys, reverse_clip, reverse_keys, scale_keys,
        select_after, select_all, select_before, select_box, select_column,
    },
    mirror::{Axis, mirror_clip, mirror_pose, pair_pieces, side_name},
    pose::{
        Pose, PoseChange, PosePiece, long_turns, paste_pose, pose_at, record_change,
        split_long_turns,
    },
    sample_clip, sample_track,
};
use oxy_core::document::{Entity, Id, Primitive, Scene, SceneKind, Transform};
use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};

use Interpolation::{Hold, Linear};

struct Rig {
    scene: Scene,
    ids: HashMap<String, Id>,
}

impl Rig {
    fn id(&self, name: &str) -> Id {
        self.ids[name].clone()
    }
    fn rest(&self, name: &str) -> Transform {
        self.scene
            .entity(&self.ids[name])
            .unwrap()
            .transform
            .clone()
    }
    fn valid(&self, clip: &Clip) {
        let ids: HashSet<&str> = self.scene.entities.iter().map(|e| e.id.as_str()).collect();
        clip.validate(&ids).unwrap();
    }
    fn add(
        &mut self,
        name: &str,
        parent: Option<&str>,
        primitive: Option<Primitive>,
        position: [f32; 3],
        pivot: [f32; 3],
    ) {
        let mut entity = Entity::new(name, primitive);
        entity.parent = parent.map(|p| self.ids[p].clone());
        entity.transform.position = position;
        entity.transform.pivot = pivot;
        self.ids.insert(name.into(), entity.id.clone());
        self.scene.entities.push(entity);
    }
    /// The world matrix of `name` in `owner`'s space, with `pose` applied.
    fn posed_world(&self, pose: &Pose, owner: &str, piece: &str) -> Mat4 {
        let mut scene = self.scene.clone();
        for piece in &pose.pieces {
            let entity = scene.entity_mut(&piece.target).unwrap();
            let pivot = entity.transform.pivot;
            entity.transform = Transform {
                pivot,
                ..piece.transform.clone()
            };
        }
        scene.world_matrix(&self.id(owner)).unwrap().inverse()
            * scene.world_matrix(&self.id(piece)).unwrap()
    }
}

const ROBOT_TURN: f32 = PI / 3.;

/// Two models and a loose box. "Boneco" is symmetric, its sides named in Portuguese and in
/// English, its head centred with the pivot off the plane. "Robô" is turned at rest and its
/// sides carry no names, only mirrored places; two of its pieces have no other side.
fn rig() -> Rig {
    use Primitive::*;
    let mut rig = Rig {
        scene: Scene::new("Cena", SceneKind::ThreeD),
        ids: HashMap::new(),
    };
    rig.add("Boneco", None, None, [0.; 3], [0.; 3]);
    rig.add("Tronco", Some("Boneco"), Some(Cube), [0., 1., 0.], [0.; 3]);
    rig.add(
        "Cabeça",
        Some("Tronco"),
        Some(Cube),
        [0.2, 0.8, 0.],
        [0.2, 0., 0.],
    );
    rig.add(
        "Braço Esquerdo",
        Some("Tronco"),
        Some(Cube),
        [-0.6, 0.3, 0.],
        [0.1, 0.4, 0.],
    );
    rig.add(
        "Braço Direito",
        Some("Tronco"),
        Some(Cube),
        [0.6, 0.3, 0.],
        [-0.1, 0.4, 0.],
    );
    rig.add(
        "LeftHand",
        Some("Braço Esquerdo"),
        Some(Sphere),
        [-0.05, -0.5, 0.],
        [0.; 3],
    );
    rig.add(
        "RightHand",
        Some("Braço Direito"),
        Some(Sphere),
        [0.05, -0.5, 0.],
        [0.; 3],
    );
    rig.add(
        "Perna_E",
        Some("Tronco"),
        Some(Cylinder),
        [-0.2, -0.6, 0.],
        [0.; 3],
    );
    rig.add(
        "Perna_D",
        Some("Tronco"),
        Some(Cylinder),
        [0.2, -0.6, 0.],
        [0.; 3],
    );
    rig.add(
        "Pé Esq",
        Some("Perna_E"),
        Some(Cube),
        [0., -0.5, 0.1],
        [0.; 3],
    );
    rig.add(
        "Pé Dir",
        Some("Perna_D"),
        Some(Cube),
        [0., -0.5, 0.1],
        [0.; 3],
    );
    rig.add("Robô", None, None, [5., 0., 0.], [0.; 3]);
    let robot = rig.id("Robô");
    rig.scene.entity_mut(&robot).unwrap().transform.rotation = [0., ROBOT_TURN, 0.];
    rig.add("Corpo", Some("Robô"), Some(Cube), [0., 0.5, 0.], [0.; 3]);
    rig.add(
        "Garra 1",
        Some("Corpo"),
        Some(Cube),
        [-0.5, 0., 0.],
        [0.; 3],
    );
    rig.add("Garra 2", Some("Corpo"), Some(Cube), [0.5, 0., 0.], [0.; 3]);
    rig.add("Antena", Some("Corpo"), Some(Cone), [0., 0.6, 0.], [0.; 3]);
    rig.add(
        "Espada",
        Some("Corpo"),
        Some(Cylinder),
        [0.8, 0., 0.3],
        [0.; 3],
    );
    rig.add(
        "Cauda",
        Some("Corpo"),
        Some(Pyramid),
        [-0.3, -0.2, -0.5],
        [0.; 3],
    );
    rig.add("Caixa", None, Some(Cube), [3., 0., 0.], [0.; 3]);
    rig
}

fn key(time: f32, transform: Transform, interpolation: Interpolation) -> Keyframe {
    Keyframe {
        time,
        transform,
        interpolation,
    }
}

fn posed(rig: &Rig, name: &str, change: impl Fn(&mut Transform)) -> Transform {
    let mut transform = rig.rest(name);
    change(&mut transform);
    transform
}

/// A walk on "Boneco": the left arm swings and holds, the left leg steps, the head turns, the
/// torso rises, two "Passo" markers, and a track on the loose box, which is not in the model.
fn walk(rig: &Rig) -> Clip {
    let mut clip = Clip::new("Andar");
    clip.looping = true;
    let mut add = |name: &str, keys: Vec<Keyframe>| {
        for k in keys {
            clip.insert_key(&rig.id(name), k);
        }
    };
    add(
        "Braço Esquerdo",
        vec![
            key(0., rig.rest("Braço Esquerdo"), Linear),
            key(
                0.5,
                posed(rig, "Braço Esquerdo", |t| t.rotation = [0.8, 0., -0.3]),
                Hold,
            ),
            key(1., rig.rest("Braço Esquerdo"), Linear),
        ],
    );
    add(
        "Perna_E",
        [0., 0.25, 0.5, 0.75]
            .into_iter()
            .zip([0., 0.5, 0., -0.5])
            .map(|(t, x)| key(t, posed(rig, "Perna_E", |p| p.rotation[0] = x), Linear))
            .collect(),
    );
    add(
        "Cabeça",
        vec![
            key(0., rig.rest("Cabeça"), Linear),
            key(
                0.5,
                posed(rig, "Cabeça", |t| {
                    t.rotation[1] = 0.4;
                    t.position[1] = 0.85;
                }),
                Linear,
            ),
        ],
    );
    add(
        "Tronco",
        vec![
            key(0., rig.rest("Tronco"), Linear),
            key(1., posed(rig, "Tronco", |t| t.position[1] = 1.1), Linear),
        ],
    );
    add(
        "Caixa",
        vec![
            key(0., rig.rest("Caixa"), Linear),
            key(0.5, posed(rig, "Caixa", |t| t.position[0] = 4.), Linear),
        ],
    );
    for time in [0.25, 0.75] {
        clip.events.push(AnimationEvent {
            time,
            name: "Passo".into(),
        });
    }
    clip
}

fn track<'a>(clip: &'a Clip, rig: &Rig, name: &str) -> Option<&'a Track> {
    clip.tracks.iter().find(|t| t.target == rig.id(name))
}

fn times(clip: &Clip, rig: &Rig, name: &str) -> Vec<f32> {
    track(clip, rig, name)
        .map(|t| t.keyframes.iter().map(|k| k.time).collect())
        .unwrap_or_default()
}

fn on_grid(time: f32) -> bool {
    let frames = time * 60.;
    (frames - frames.round()).abs() < 1e-3
}

fn close(a: &Transform, b: &Transform) -> bool {
    let near = |a: [f32; 3], b: [f32; 3]| Vec3::from(a).abs_diff_eq(Vec3::from(b), 1e-4);
    near(a.position, b.position)
        && near(a.rotation, b.rotation)
        && near(a.scale, b.scale)
        && near(a.pivot, b.pivot)
}

/// Same tracks in the same order, same times and flags, transforms within rounding.
fn same_clip(a: &Clip, b: &Clip) -> bool {
    a.duration == b.duration
        && a.events.len() == b.events.len()
        && a.events
            .iter()
            .zip(&b.events)
            .all(|(x, y)| x.name == y.name && (x.time - y.time).abs() < 1e-5)
        && a.tracks.len() == b.tracks.len()
        && a.tracks.iter().zip(&b.tracks).all(|(x, y)| {
            x.target == y.target
                && x.keyframes.len() == y.keyframes.len()
                && x.keyframes.iter().zip(&y.keyframes).all(|(p, q)| {
                    (p.time - q.time).abs() < 1e-5
                        && p.interpolation == q.interpolation
                        && close(&p.transform, &q.transform)
                })
        })
}

fn refused<T: std::fmt::Debug>(
    clip: &Clip,
    message: &str,
    edit: impl FnOnce(&mut Clip) -> Result<T, String>,
) {
    let mut edited = clip.clone();
    assert_eq!(edit(&mut edited).unwrap_err(), message);
    assert_eq!(&edited, clip, "a refused edit changed the clip: {message}");
}

fn accepted<T>(
    rig: &Rig,
    clip: &Clip,
    edit: impl FnOnce(&mut Clip) -> Result<T, String>,
) -> (Clip, T) {
    let mut edited = clip.clone();
    let out = edit(&mut edited).unwrap();
    rig.valid(&edited);
    (edited, out)
}

fn keys_of(rig: &Rig, picks: &[(&str, f32)]) -> KeySelection {
    KeySelection::new(
        picks
            .iter()
            .map(|&(name, time)| KeyRef {
                target: rig.id(name),
                time,
            })
            .collect(),
        Vec::new(),
    )
}

#[test]
fn selection_stays_within_the_model() {
    let rig = rig();
    let clip = walk(&rig);
    rig.valid(&clip);
    let (scene, owner) = (&rig.scene, rig.id("Boneco"));
    let caixa = rig.id("Caixa");
    let perna = rig.id("Perna_E");

    let all = select_all(&clip, scene, &owner);
    assert_eq!(all.key_count(), 11);
    assert!(all.keys().iter().all(|k| k.target != caixa));
    assert_eq!(all.events().len(), 2);

    let boxed = select_box(
        &clip,
        scene,
        &owner,
        &[caixa.clone(), perna.clone()],
        false,
        0.6,
        0.2,
    );
    assert_eq!(boxed, keys_of(&rig, &[("Perna_E", 0.25), ("Perna_E", 0.5)]));
    let with_events = select_box(
        &clip,
        scene,
        &owner,
        std::slice::from_ref(&perna),
        true,
        0.2,
        0.3,
    );
    assert_eq!(with_events.key_count(), 1);
    assert_eq!(with_events.events().len(), 1);

    let column = select_column(&clip, scene, &owner, 0.5);
    assert_eq!(column.key_count(), 3);
    assert!(
        column
            .keys()
            .iter()
            .all(|k| k.target != caixa && k.time == 0.5)
    );

    let before = select_before(&clip, scene, &owner, 0.5);
    assert_eq!((before.key_count(), before.events().len()), (8, 1));
    let after = select_after(&clip, scene, &owner, 0.5);
    assert_eq!((after.key_count(), after.events().len()), (6, 1));
    assert!(before.contains(&perna, 0.5) && after.contains(&perna, 0.5));

    // The robot's timeline has no tracks of this clip, only its markers.
    let robot = select_all(&clip, scene, &rig.id("Robô"));
    assert_eq!(robot.key_count(), 0);

    // Picking a piece in the hierarchy keeps only its keys.
    let mut kept = all.clone();
    kept.retain_piece(&perna);
    assert_eq!(kept.key_count(), 4);
    assert!(kept.events().is_empty());

    // After the keys go, the selection lets go of them.
    let mut edited = clip.clone();
    delete_keys(&mut edited, &boxed).unwrap();
    let mut pruned = all.clone();
    pruned.prune(&edited);
    assert_eq!(pruned.key_count(), 9);
}

#[test]
fn refused_edits_leave_the_clip_as_it_was() {
    let rig = rig();
    let clip = walk(&rig);
    let (scene, owner) = (&rig.scene, rig.id("Boneco"));
    let empty = KeySelection::default();
    let one = keys_of(&rig, &[("Perna_E", 0.25)]);
    let column = select_column(&clip, scene, &owner, 0.5);
    let steps = keys_of(
        &rig,
        &[("Perna_E", 0.25), ("Perna_E", 0.5), ("Perna_E", 0.75)],
    );

    refused(&clip, "Selecione quadros-chave para mover.", |c| {
        move_keys(c, scene, &empty, 0., 0.1, Snap::Frames)
    });
    refused(
        &clip,
        "Já existe um quadro de Perna_E em 0,5 s; nenhum quadro foi movido.",
        |c| move_keys(c, scene, &one, 0.25, 0.25, Snap::Frames),
    );
    refused(&clip, "Selecione quadros-chave para esticar.", |c| {
        scale_keys(c, scene, &empty, 0., 2., Snap::Frames)
    });
    refused(
        &clip,
        "Selecione quadros em instantes diferentes para esticar.",
        |c| scale_keys(c, scene, &column, 0.5, 2., Snap::Frames),
    );
    for factor in [0., -1., f32::NAN, 101.] {
        refused(&clip, "O fator precisa ser maior que 0.", |c| {
            scale_keys(c, scene, &steps, 0.25, factor, Snap::Frames)
        });
    }
    refused(
        &clip,
        "Os quadros sairiam da animação, que dura 1 s.",
        |c| scale_keys(c, scene, &steps, 0.25, 3., Snap::Frames),
    );
    let two_steps = keys_of(&rig, &[("Perna_E", 0.25), ("Perna_E", 0.5)]);
    refused(
        &clip,
        "Dois quadros de Perna_E cairiam no mesmo instante; nenhum foi alterado.",
        |c| scale_keys(c, scene, &two_steps, 0.25, 2., Snap::Frames),
    );
    for speed in [0.05, 11., f32::NAN] {
        refused(&clip, "A velocidade vai de 10% a 1000%.", |c| {
            change_speed(c, scene, speed, Snap::Frames)
        });
    }
    let mut short = clip.clone();
    short.duration = 0.5;
    short
        .tracks
        .retain(|t| t.keyframes.iter().all(|k| k.time <= 0.5));
    short.events.retain(|e| e.time <= 0.5);
    rig.valid(&short);
    refused(&short, "A animação ficaria com menos de 0,1 s.", |c| {
        change_speed(c, scene, 10., Snap::Frames)
    });
    let mut long = clip.clone();
    long.duration = 1000.;
    refused(&long, "A animação passaria de 3600 s.", |c| {
        change_speed(c, scene, 0.25, Snap::Frames)
    });
    let mut tight = Clip::new("Apertada");
    for frame in 0..3 {
        tight.insert_key(
            &rig.id("Perna_E"),
            key(frame as f32 * FRAME, rig.rest("Perna_E"), Linear),
        );
    }
    refused(
        &tight,
        "Dois quadros de Perna_E cairiam no mesmo quadro; use uma velocidade menor.",
        |c| change_speed(c, scene, 2., Snap::Frames),
    );
    refused(&clip, "Nada selecionado para excluir.", |c| {
        delete_keys(c, &empty)
    });
    refused(&clip, "Selecione quadros-chave para duplicar.", |c| {
        duplicate_keys(c, scene, &owner, &empty)
    });
    let arm_end = keys_of(&rig, &[("Braço Esquerdo", 0.5), ("Braço Esquerdo", 1.)]);
    refused(
        &clip,
        "Os quadros colados passariam do fim da animação (1 s).",
        |c| duplicate_keys(c, scene, &owner, &arm_end),
    );
    refused(&clip, "Selecione quadros-chave para inverter.", |c| {
        reverse_keys(c, scene, &empty)
    });
    for same_instant in [&one, &column] {
        refused(
            &clip,
            "Selecione quadros em instantes diferentes para inverter.",
            |c| reverse_keys(c, scene, same_instant),
        );
    }
    let gapped = keys_of(&rig, &[("Perna_E", 0.25), ("Perna_E", 0.75)]);
    refused(
        &clip,
        "Em Perna_E há quadros fora da seleção no meio; selecione um trecho seguido.",
        |c| reverse_keys(c, scene, &gapped),
    );
    // Turned around the shared span [0, 0.5], the leg's 0.25 and 0.5 would land on its 0.
    let onto_rest = keys_of(&rig, &[("Perna_E", 0.25), ("Perna_E", 0.5), ("Cabeça", 0.)]);
    refused(
        &clip,
        "Em Perna_E a inversão cairia sobre quadros fora da seleção.",
        |c| reverse_keys(c, scene, &onto_rest),
    );
    // Turned around [0, 1], the leg's 0 and 0.25 would pass over its 0.5 and 0.75.
    let past = keys_of(&rig, &[("Perna_E", 0.), ("Perna_E", 0.25), ("Tronco", 1.)]);
    refused(
        &clip,
        "Em Perna_E a inversão cairia sobre quadros fora da seleção.",
        |c| reverse_keys(c, scene, &past),
    );
    refused(
        &Clip::new("Vazia"),
        "A animação não tem quadros para inverter.",
        reverse_clip,
    );
    let nothing = CopiedKeys {
        tracks: Vec::new(),
        events: Vec::new(),
    };
    refused(&clip, "Nada copiado.", |c| {
        paste_keys(c, scene, &owner, &nothing, 0., None)
    });
    let stranger = CopiedKeys {
        tracks: vec![CopiedTrack {
            target: "outra".into(),
            name: "Rabo".into(),
            keys: vec![key(0., Transform::default(), Linear)],
        }],
        events: Vec::new(),
    };
    refused(
        &clip,
        "Nenhuma das peças copiadas existe em Boneco.",
        |c| paste_keys(c, scene, &owner, &stranger, 0., None),
    );
    let swing = copy_keys(&clip, scene, &arm_end).unwrap();
    refused(
        &clip,
        "Os quadros colados passariam do fim da animação (1 s).",
        |c| paste_keys(c, scene, &owner, &swing, 0.6, None),
    );
    let pose = pose_at(scene, &clip, &[rig.id("Perna_E")], 0.25);
    refused(&clip, "O cursor está depois do fim da animação.", |c| {
        paste_pose(c, scene, &owner, &pose, &[], 1.5)
    });
    let strange_pose = Pose {
        pieces: vec![PosePiece {
            target: "outra".into(),
            name: "Rabo".into(),
            transform: Transform::default(),
        }],
    };
    refused(&clip, "A pose copiada não tem peças deste modelo.", |c| {
        paste_pose(c, scene, &owner, &strange_pose, &[], 0.5)
    });
    let moved_box = PoseChange {
        target: rig.id("Caixa"),
        before: rig.rest("Caixa"),
        after: posed(&rig, "Caixa", |t| t.position[1] = 2.),
    };
    refused(&clip, "Nenhuma peça deste modelo mudou.", |c| {
        record_change(c, scene, &owner, std::slice::from_ref(&moved_box), 0.5)
    });
    let still = PoseChange {
        target: rig.id("Perna_D"),
        before: rig.rest("Perna_D"),
        after: rig.rest("Perna_D"),
    };
    refused(&clip, "Nenhuma peça deste modelo mudou.", |c| {
        record_change(c, scene, &owner, &[still], 0.5)
    });
    refused(&clip, "O cursor está depois do fim da animação.", |c| {
        record_change(c, scene, &owner, std::slice::from_ref(&moved_box), 2.)
    });
    let mut only_box = clip.clone();
    only_box.tracks.retain(|t| t.target == rig.id("Caixa"));
    refused(
        &only_box,
        "A animação não tem quadros para espelhar.",
        |c| mirror_clip(c, scene, &owner, Axis::X),
    );

    // And every edit that succeeds leaves a clip that loads.
    let all = select_all(&clip, scene, &owner);
    accepted(&rig, &clip, |c| {
        move_keys(c, scene, &steps, 0.25, -0.1, Snap::Frames)
    });
    accepted(&rig, &clip, |c| {
        scale_keys(c, scene, &steps, 0.25, 0.5, Snap::Frames)
    });
    accepted(&rig, &clip, |c| change_speed(c, scene, 1.5, Snap::Frames));
    accepted(&rig, &clip, |c| delete_keys(c, &all));
    accepted(&rig, &clip, |c| {
        duplicate_keys(c, scene, &owner, &two_steps)
    });
    accepted(&rig, &clip, |c| reverse_keys(c, scene, &all));
    accepted(&rig, &clip, reverse_clip);
    accepted(&rig, &clip, |c| {
        paste_keys(c, scene, &owner, &swing, 0., None)
    });
    accepted(&rig, &clip, |c| {
        paste_pose(c, scene, &owner, &pose, &[], 0.5)
    });
    let moved_leg = PoseChange {
        target: rig.id("Perna_D"),
        before: rig.rest("Perna_D"),
        after: posed(&rig, "Perna_D", |t| t.rotation[0] = 0.3),
    };
    accepted(&rig, &clip, |c| {
        record_change(c, scene, &owner, &[moved_box, moved_leg], 0.5)
    });
    accepted(&rig, &clip, |c| mirror_clip(c, scene, &owner, Axis::X));
    accepted(&rig, &clip, |c| {
        split_long_turns(c, scene, &rig.id("Perna_E"))
    });
}

#[test]
fn moving_snaps_the_grabbed_key_and_keeps_the_spacing() {
    let rig = rig();
    let scene = &rig.scene;
    let leg = rig.id("Perna_E");
    let mut clip = Clip::new("Solta");
    for time in [0.1234, 0.3, 0.5] {
        clip.insert_key(&leg, key(time, rig.rest("Perna_E"), Linear));
    }
    clip.events.push(AnimationEvent {
        time: 0.3,
        name: "Golpe".into(),
    });
    let mut picked = keys_of(&rig, &[("Perna_E", 0.1234), ("Perna_E", 0.3)]);
    picked.add(&KeySelection::event(0.3, "Golpe"));

    // The grabbed key lands on the grid and the others follow it by the same amount.
    let (moved, selection) = accepted(&rig, &clip, |c| {
        move_keys(c, scene, &picked, 0.1234, 0.05, Snap::Frames)
    });
    let after = times(&moved, &rig, "Perna_E");
    assert!(on_grid(after[0]), "{after:?}");
    assert!(((after[1] - after[0]) - (0.3 - 0.1234)).abs() < 1e-5);
    assert_eq!(after[2], 0.5);
    assert!((moved.events[0].time - after[1]).abs() < 1e-6);
    assert!(selection.contains(&leg, after[0]) && selection.contains(&leg, after[1]));
    assert!(selection.contains_event(after[1], "Golpe"));

    // Without snapping the shift is the pointer's.
    let (free, _) = accepted(&rig, &clip, |c| {
        move_keys(c, scene, &picked, 0.1234, 0.05, Snap::Free)
    });
    assert!((times(&free, &rig, "Perna_E")[0] - 0.1734).abs() < 1e-6);

    // A one-frame nudge from an off-grid key lands on the next frame.
    let first = keys_of(&rig, &[("Perna_E", 0.1234)]);
    let (nudged, _) = accepted(&rig, &clip, |c| {
        move_keys(c, scene, &first, 0.1234, FRAME, Snap::Frames)
    });
    assert!((times(&nudged, &rig, "Perna_E")[0] - 8. / 60.).abs() < 1e-6);

    // A drag past either end is held at it, keeping the spacing.
    let all = keys_of(
        &rig,
        &[("Perna_E", 0.1234), ("Perna_E", 0.3), ("Perna_E", 0.5)],
    );
    let (late, _) = accepted(&rig, &clip, |c| {
        move_keys(c, scene, &all, 0.3, 5., Snap::Frames)
    });
    let late = times(&late, &rig, "Perna_E");
    assert_eq!(late[2], 1.);
    assert!(((late[2] - late[0]) - (0.5 - 0.1234)).abs() < 1e-5);
    let (early, _) = accepted(&rig, &clip, |c| {
        move_keys(c, scene, &all, 0.3, -5., Snap::Frames)
    });
    assert_eq!(times(&early, &rig, "Perna_E")[0], 0.);

    // Keys may pass over a key that is not selected, never land on it.
    let last = keys_of(&rig, &[("Perna_E", 0.5)]);
    let (passed, _) = accepted(&rig, &clip, |c| {
        move_keys(c, scene, &last, 0.5, -0.4, Snap::Frames)
    });
    assert_eq!(times(&passed, &rig, "Perna_E").len(), 3);
    assert!(times(&passed, &rig, "Perna_E")[0] < 0.1234);
}

#[test]
fn stretching_and_speed_keep_the_loop_closed() {
    let rig = rig();
    let scene = &rig.scene;
    let clip = walk(&rig);
    let leg = keys_of(
        &rig,
        &[("Perna_E", 0.25), ("Perna_E", 0.5), ("Perna_E", 0.75)],
    );

    let (half, selection) = accepted(&rig, &clip, |c| {
        scale_keys(c, scene, &leg, 0.25, 0.5, Snap::Frames)
    });
    let stretched = times(&half, &rig, "Perna_E");
    assert_eq!(stretched[0], 0.);
    assert!((stretched[1] - 0.25).abs() < 1e-6);
    assert!((stretched[2] - snap_time(0.375)).abs() < 1e-6);
    assert!((stretched[3] - 0.5).abs() < 1e-6);
    assert_eq!(half.duration, clip.duration);
    assert_eq!(selection.key_count(), 3);

    let (fast, factor) = accepted(&rig, &clip, |c| change_speed(c, scene, 2., Snap::Frames));
    assert_eq!(fast.duration, 0.5);
    assert_eq!(factor, 0.5);
    assert_eq!(times(&fast, &rig, "Braço Esquerdo").last(), Some(&0.5));
    assert!(times(&fast, &rig, "Perna_E").into_iter().all(on_grid));
    let (back, factor) = accepted(&rig, &fast, |c| change_speed(c, scene, 0.5, Snap::Frames));
    assert_eq!(factor, 2.);
    assert_eq!(back.duration, clip.duration);
    for (a, b) in clip.tracks.iter().zip(&back.tracks) {
        for (x, y) in a.keyframes.iter().zip(&b.keyframes) {
            assert!(
                (x.time - y.time).abs() <= FRAME + 1e-5,
                "{} {}",
                x.time,
                y.time
            );
        }
    }
    for (a, b) in clip.events.iter().zip(&back.events) {
        assert!((a.time - b.time).abs() <= FRAME + 1e-5);
    }

    let (free, _) = accepted(&rig, &clip, |c| change_speed(c, scene, 0.8, Snap::Free));
    assert!((free.duration - 1.25).abs() < 1e-6);
    assert!((times(&free, &rig, "Perna_E")[1] - 0.3125).abs() < 1e-6);
}

fn snap_time(time: f32) -> f32 {
    oxy_core::animation::snap(time)
}

#[test]
fn reversing_twice_gives_back_the_clip() {
    let rig = rig();
    let scene = &rig.scene;
    let owner = rig.id("Boneco");
    let arm = rig.id("Braço Esquerdo");
    let leg = rig.id("Perna_E");

    // The selection turns as one block around its span [0, 1], so the arm's run 0.2–0.5 goes
    // to 0.5–0.8, in step with the leg, and stops short of the arm's 0.95, left out.
    let mut clip = Clip::new("Giro");
    let lifted = |x: f32| posed(&rig, "Braço Esquerdo", |t| t.rotation[0] = x);
    // Held between two equal keys, which jump nowhere.
    clip.insert_key(&arm, key(0.2, lifted(0.2), Hold));
    clip.insert_key(&arm, key(0.5, lifted(0.2), Linear));
    clip.insert_key(&arm, key(0.95, lifted(0.8), Linear));
    for (t, x) in [(0., 0.1), (0.5, 0.5), (1., 0.9)] {
        clip.insert_key(
            &leg,
            key(t, posed(&rig, "Perna_E", |p| p.rotation[0] = x), Linear),
        );
    }
    clip.events.push(AnimationEvent {
        time: 0.3,
        name: "Passo".into(),
    });
    let mut picked = keys_of(
        &rig,
        &[
            ("Braço Esquerdo", 0.2),
            ("Braço Esquerdo", 0.5),
            ("Perna_E", 0.),
            ("Perna_E", 0.5),
            ("Perna_E", 1.),
        ],
    );
    picked.add(&KeySelection::event(0.3, "Passo"));
    let (turned, selection) = accepted(&rig, &clip, |c| reverse_keys(c, scene, &picked));
    let arm_keys = &track(&turned, &rig, "Braço Esquerdo").unwrap().keyframes;
    let arm_times: Vec<f32> = arm_keys.iter().map(|k| k.time).collect();
    assert_eq!(arm_times.len(), 3);
    assert!((arm_times[0] - 0.5).abs() < 1e-6 && (arm_times[1] - 0.8).abs() < 1e-6);
    assert_eq!(arm_times[2], 0.95);
    // The held segment stays held, and the one after the run keeps its flag.
    assert_eq!(arm_keys[0].interpolation, Hold);
    assert_eq!(arm_keys[1].interpolation, Linear);
    let leg_keys = &track(&turned, &rig, "Perna_E").unwrap().keyframes;
    assert_eq!(leg_keys[0].transform.rotation[0], 0.9);
    assert_eq!(leg_keys[2].transform.rotation[0], 0.1);
    // The footstep follows the foot.
    assert!((turned.events[0].time - 0.7).abs() < 1e-6);
    assert_eq!((selection.key_count(), selection.events().len()), (5, 1));
    let (again, _) = accepted(&rig, &turned, |c| reverse_keys(c, scene, &selection));
    assert!(same_clip(&again, &clip));

    // One key of each of two pieces, at different times, trade places.
    let walk = walk(&rig);
    let pair = keys_of(&rig, &[("Cabeça", 0.5), ("Tronco", 1.)]);
    let (swapped, _) = accepted(&rig, &walk, |c| reverse_keys(c, scene, &pair));
    assert_eq!(times(&swapped, &rig, "Cabeça"), vec![0., 1.]);
    assert_eq!(times(&swapped, &rig, "Tronco"), vec![0., 0.5]);

    // Everything selected turns as the whole clip does, markers included.
    let all = select_all(&walk, scene, &owner);
    let (once, _) = accepted(&rig, &walk, |c| reverse_keys(c, scene, &all));
    let (whole, _) = accepted(&rig, &walk, reverse_clip);
    let without_box = |clip: &Clip| {
        let mut clip = clip.clone();
        clip.tracks.retain(|t| t.target != rig.id("Caixa"));
        clip
    };
    assert!(same_clip(&without_box(&once), &without_box(&whole)));
    assert_eq!(track(&once, &rig, "Caixa"), track(&walk, &rig, "Caixa"));

    // A clip without held jumps turns twice back into itself.
    let mut smooth = walk.clone();
    for track in &mut smooth.tracks {
        for key in &mut track.keyframes {
            key.interpolation = Linear;
        }
    }
    let (once, _) = accepted(&rig, &smooth, reverse_clip);
    assert_ne!(once, smooth);
    let (twice, _) = accepted(&rig, &once, reverse_clip);
    assert!(same_clip(&twice, &smooth));
}

/// Whether `pose` and `other` place a piece alike, rotations compared as rotations.
fn same_pose(pose: &Transform, other: &Transform) -> bool {
    Vec3::from(pose.position).abs_diff_eq(other.position.into(), 1e-4)
        && Vec3::from(pose.scale).abs_diff_eq(other.scale.into(), 1e-4)
        && pose.quaternion().dot(other.quaternion()).abs() > 1. - 1e-5
}

/// Whether `turned` plays `track` backwards over [from, to]: at each time t it shows what
/// `track` shows at from + to − t. Sampled between frames, and away from the frame after each
/// key of `turned`, where a held jump turned around is drawn as a one-frame blend.
fn plays_backwards(track: &Track, turned: &Track, from: f32, to: f32) {
    for step in 0..400 {
        let t = from + (to - from) * (step as f32 + 0.5) / 400.;
        if turned
            .keyframes
            .iter()
            .any(|k| t > k.time - 1e-4 && t < k.time + FRAME + 1e-4)
        {
            continue;
        }
        let shown = sample_track(turned, t).unwrap();
        let expected = sample_track(track, from + to - t).unwrap();
        assert!(
            same_pose(&shown, &expected),
            "at {t}: {shown:?} {expected:?}"
        );
    }
}

#[test]
fn reversing_plays_the_clip_backwards() {
    let rig = rig();
    let scene = &rig.scene;
    let head = rig.id("Cabeça");
    // A blink: open, closed for a tenth of a second, open again.
    let mut blink = Clip::new("Piscar");
    let closed = posed(&rig, "Cabeça", |t| t.scale[1] = 0.1);
    blink.insert_key(&head, key(0., rig.rest("Cabeça"), Hold));
    blink.insert_key(&head, key(0.1, closed.clone(), Hold));
    blink.insert_key(&head, key(0.2, rig.rest("Cabeça"), Linear));
    let (turned, _) = accepted(&rig, &blink, reverse_clip);
    let original = track(&blink, &rig, "Cabeça").unwrap();
    let backwards = track(&turned, &rig, "Cabeça").unwrap();
    plays_backwards(original, backwards, 0., 1.);
    // Closed from 0.8 to 0.9 and open after it, as the blink played backwards.
    assert!(same_pose(&sample_track(backwards, 0.85).unwrap(), &closed));
    assert!(same_pose(
        &sample_track(backwards, 0.95).unwrap(),
        &rig.rest("Cabeça")
    ));
    // On the frame grid it shows exactly what the blink showed.
    for frame in 0..=60 {
        let t = frame as f32 * FRAME;
        if [0.8, 0.9].iter().any(|jump| (t - jump).abs() < 1e-4) {
            continue;
        }
        assert!(
            same_pose(
                &sample_track(backwards, t).unwrap(),
                &sample_track(original, 1. - t).unwrap()
            ),
            "frame {frame}"
        );
    }

    // The same blink selected turns around its own span.
    let all = select_all(&blink, scene, &rig.id("Boneco"));
    let (turned, selection) = accepted(&rig, &blink, |c| reverse_keys(c, scene, &all));
    assert_eq!(selection.key_count(), 5);
    plays_backwards(original, track(&turned, &rig, "Cabeça").unwrap(), 0., 0.2);

    // Every track of the walk, its held arm included.
    let walk = walk(&rig);
    let (turned, _) = accepted(&rig, &walk, reverse_clip);
    for (before, after) in walk.tracks.iter().zip(&turned.tracks) {
        plays_backwards(before, after, 0., walk.duration);
    }
}

#[test]
fn copying_and_pasting_keys() {
    let rig = rig();
    let scene = &rig.scene;
    let owner = rig.id("Boneco");
    let clip = walk(&rig);
    let mut swing = keys_of(&rig, &[("Braço Esquerdo", 0.), ("Braço Esquerdo", 0.5)]);
    swing.add(&KeySelection::new(
        Vec::new(),
        vec![EventRef {
            time: 0.25,
            name: "Passo".into(),
        }],
    ));
    let copied = copy_keys(&clip, scene, &swing).unwrap();
    assert_eq!(copied.tracks.len(), 1);
    assert_eq!(copied.tracks[0].name, "Braço Esquerdo");
    assert_eq!(
        copied.tracks[0]
            .keys
            .iter()
            .map(|k| k.time)
            .collect::<Vec<_>>(),
        vec![0., 0.5]
    );
    assert_eq!(copied.events[0].time, 0.25);
    assert!(copy_keys(&clip, scene, &KeySelection::default()).is_none());

    // At the cursor, keeping the offsets; a new key between keeps its own flag.
    let (pasted, selection) = accepted(&rig, &clip, |c| {
        paste_keys(c, scene, &owner, &copied, 0.25, None)
    });
    assert_eq!(
        times(&pasted, &rig, "Braço Esquerdo"),
        vec![0., 0.25, 0.5, 0.75, 1.]
    );
    assert_eq!(pasted.events.len(), 3);
    assert_eq!(pasted.events[1].time, 0.5);
    assert_eq!((selection.key_count(), selection.events().len()), (2, 1));
    assert!(selection.contains(&rig.id("Braço Esquerdo"), 0.75));

    // Onto a key it replaces it.
    let step = copy_keys(&clip, scene, &keys_of(&rig, &[("Perna_E", 0.25)])).unwrap();
    let (replaced, _) = accepted(&rig, &clip, |c| {
        paste_keys(c, scene, &owner, &step, 0.5, None)
    });
    let leg = &track(&replaced, &rig, "Perna_E").unwrap().keyframes;
    assert_eq!(leg.len(), 4);
    assert_eq!(leg[2].transform, step.tracks[0].keys[0].transform);

    // One piece's keys go to the piece chosen, with that piece's pivot.
    let (onto, _) = accepted(&rig, &clip, |c| {
        paste_keys(
            c,
            scene,
            &owner,
            &copied,
            0.,
            Some(&rig.id("Braço Direito")),
        )
    });
    let right = &track(&onto, &rig, "Braço Direito").unwrap().keyframes;
    assert_eq!(right.len(), 2);
    assert!(
        right
            .iter()
            .all(|k| k.transform.pivot == rig.rest("Braço Direito").pivot)
    );

    // From another copy of the model, by name.
    let other = CopiedKeys {
        tracks: vec![CopiedTrack {
            target: "outra-perna".into(),
            name: "perna_d".into(),
            keys: vec![key(
                0.,
                Transform {
                    pivot: [9.; 3],
                    ..Transform::default()
                },
                Hold,
            )],
        }],
        events: Vec::new(),
    };
    let (named, _) = accepted(&rig, &clip, |c| {
        paste_keys(c, scene, &owner, &other, 0.5, None)
    });
    let found = &track(&named, &rig, "Perna_D").unwrap().keyframes;
    assert_eq!(found[0].time, 0.5);
    assert_eq!(found[0].interpolation, Hold);
    assert_eq!(found[0].transform.pivot, [0.; 3]);

    // A duplicate lands one frame after the selection, leaving the keys it passes by.
    let pair = keys_of(&rig, &[("Perna_E", 0.25), ("Perna_E", 0.5)]);
    let (doubled, selection) = accepted(&rig, &clip, |c| duplicate_keys(c, scene, &owner, &pair));
    let leg = times(&doubled, &rig, "Perna_E");
    assert_eq!(leg.len(), 6);
    assert!(leg.iter().any(|t| (t - (0.5 + FRAME)).abs() < 1e-6));
    assert!(leg.iter().any(|t| (t - (0.75 + FRAME)).abs() < 1e-6));
    assert!(selection.contains(&rig.id("Perna_E"), 0.5 + FRAME));
}

#[test]
fn copying_and_pasting_poses() {
    let rig = rig();
    let scene = &rig.scene;
    let owner = rig.id("Boneco");
    let clip = walk(&rig);
    let pieces: Vec<Id> = ["Braço Esquerdo", "Perna_E", "Perna_D"]
        .iter()
        .map(|n| rig.id(n))
        .collect();
    let pose = pose_at(scene, &clip, &pieces, 1.25);
    // Looping, 1.25 reads as 0.25; a piece without a track is at rest.
    let arm = track(&clip, &rig, "Braço Esquerdo").unwrap();
    let mut expected = sample_track(arm, 0.25).unwrap();
    expected.pivot = rig.rest("Braço Esquerdo").pivot;
    assert_eq!(pose.pieces[0].transform, expected);
    assert_eq!(pose.pieces[2].transform, rig.rest("Perna_D"));
    assert_eq!(pose.pieces[1].name, "Perna_E");

    let (pasted, selection) = accepted(&rig, &clip, |c| {
        paste_pose(c, scene, &owner, &pose, &[], 0.751)
    });
    assert_eq!(selection.key_count(), 3);
    assert!(selection.keys().iter().all(|k| k.time == 0.75));
    // Over the leg's key at 0.75, which keeps its place; the arm's new key takes the flag of
    // the key before it (held), the right leg's new track interpolates.
    assert_eq!(times(&pasted, &rig, "Perna_E").len(), 4);
    let arm = &track(&pasted, &rig, "Braço Esquerdo").unwrap().keyframes;
    assert_eq!(arm[2].time, 0.75);
    assert_eq!(arm[2].interpolation, Hold);
    assert_eq!(
        track(&pasted, &rig, "Perna_D").unwrap().keyframes[0].interpolation,
        Linear
    );

    // Only the pieces asked for.
    let leg = [rig.id("Perna_E")];
    let (only, selection) = accepted(&rig, &clip, |c| {
        paste_pose(c, scene, &owner, &pose, &leg, 0.5)
    });
    assert_eq!(selection.key_count(), 1);
    assert_eq!(
        times(&only, &rig, "Braço Esquerdo"),
        times(&clip, &rig, "Braço Esquerdo")
    );

    // One piece onto one other piece goes there, with that piece's pivot.
    let arm_pose = pose_at(scene, &clip, &[rig.id("Braço Esquerdo")], 0.5);
    let right = [rig.id("Braço Direito")];
    let (moved, _) = accepted(&rig, &clip, |c| {
        paste_pose(c, scene, &owner, &arm_pose, &right, 0.5)
    });
    let written = &track(&moved, &rig, "Braço Direito").unwrap().keyframes[0];
    assert_eq!(written.transform.rotation, [0.8, 0., -0.3]);
    assert_eq!(written.transform.pivot, rig.rest("Braço Direito").pivot);
    assert_eq!(
        times(&moved, &rig, "Braço Esquerdo"),
        times(&clip, &rig, "Braço Esquerdo")
    );
}

#[test]
fn side_names_over_the_usual_markers() {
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
    ];
    for (name, other) in cases {
        assert_eq!(side_name(name).as_deref(), other, "{name}");
    }
}

#[test]
fn pieces_pair_by_name_then_by_place() {
    let rig = rig();
    let scene = &rig.scene;
    let doll = pair_pieces(scene, &rig.id("Boneco"), Axis::X);
    for (a, b) in [
        ("Braço Esquerdo", "Braço Direito"),
        ("LeftHand", "RightHand"),
        ("Perna_E", "Perna_D"),
        ("Pé Esq", "Pé Dir"),
        ("Tronco", "Tronco"),
        ("Cabeça", "Cabeça"),
        ("Boneco", "Boneco"),
    ] {
        assert_eq!(doll.partner(&rig.id(a)), rig.id(b), "{a}");
        assert_eq!(doll.partner(&rig.id(b)), rig.id(a), "{b}");
    }
    assert!(doll.unpaired_off_centre().is_empty());

    let robot = pair_pieces(scene, &rig.id("Robô"), Axis::X);
    assert_eq!(robot.partner(&rig.id("Garra 1")), rig.id("Garra 2"));
    assert_eq!(robot.partner(&rig.id("Antena")), rig.id("Antena"));
    assert_eq!(
        robot.unpaired_off_centre(),
        &[rig.id("Espada"), rig.id("Cauda")]
    );
}

#[test]
fn mirroring_a_pose_twice_gives_it_back() {
    let rig = rig();
    let scene = &rig.scene;
    let owner = rig.id("Boneco");
    let clip = walk(&rig);
    let pairing = pair_pieces(scene, &owner, Axis::X);
    let pieces = scene.descendants(&owner);
    let pose = pose_at(scene, &clip, &pieces, 0.5);
    let mirrored = mirror_pose(scene, &owner, &pose, &pairing, Axis::X).unwrap();
    assert_eq!(mirrored.pieces.len(), pose.pieces.len());

    // Each partner sits where its piece's mirror image is, the head with its pivot off the
    // plane included.
    let s = Mat4::from_scale(Vec3::new(-1., 1., 1.));
    for piece in &mirrored.pieces {
        let source = pairing.partner(&piece.target);
        let name = |id: &str| scene.entity(id).unwrap().name.clone();
        let original = rig.posed_world(&pose, "Boneco", &name(source));
        let image = rig.posed_world(&mirrored, "Boneco", &piece.name);
        assert!(
            image.abs_diff_eq(s * original * s, 1e-4),
            "{} from {}",
            piece.name,
            name(source)
        );
    }
    let arm = mirrored
        .pieces
        .iter()
        .find(|p| p.target == rig.id("Braço Direito"))
        .unwrap();
    assert_eq!(arm.transform.rotation, [0.8, 0., 0.3]);
    let head = mirrored
        .pieces
        .iter()
        .find(|p| p.target == rig.id("Cabeça"))
        .unwrap();
    assert!((head.transform.rotation[1] + 0.4).abs() < 1e-5);
    assert_eq!(head.transform.pivot, rig.rest("Cabeça").pivot);

    let back = mirror_pose(scene, &owner, &mirrored, &pairing, Axis::X).unwrap();
    for piece in &pose.pieces {
        let again = back
            .pieces
            .iter()
            .find(|p| p.target == piece.target)
            .unwrap();
        assert!(close(&again.transform, &piece.transform), "{}", piece.name);
    }

    // Written back with paste_pose, the swapped sides land on the clip.
    let (swapped, _) = accepted(&rig, &clip, |c| {
        paste_pose(c, scene, &owner, &mirrored, &[], 0.5)
    });
    let right = track(&swapped, &rig, "Braço Direito").unwrap();
    assert_eq!(right.keyframes[0].transform.rotation, [0.8, 0., 0.3]);
}

#[test]
fn mirroring_a_clip_twice_gives_it_back() {
    let rig = rig();
    let scene = &rig.scene;
    let owner = rig.id("Boneco");
    let clip = walk(&rig);
    let (once, report) = accepted(&rig, &clip, |c| mirror_clip(c, scene, &owner, Axis::X));
    assert!(report.unpaired.is_empty());
    assert_eq!(report.outside, vec!["Caixa".to_string()]);
    assert!(track(&once, &rig, "Braço Esquerdo").is_none());
    let right = track(&once, &rig, "Braço Direito").unwrap();
    assert_eq!(right.keyframes[1].transform.rotation, [0.8, 0., 0.3]);
    assert_eq!(right.keyframes[1].interpolation, Hold);
    assert!(track(&once, &rig, "Perna_D").is_some() && track(&once, &rig, "Perna_E").is_none());
    assert_eq!(track(&once, &rig, "Caixa"), track(&clip, &rig, "Caixa"));
    assert_eq!(once.events, clip.events);
    let head = &track(&once, &rig, "Cabeça").unwrap().keyframes;
    assert!((head[0].transform.position[0] - 0.2).abs() < 1e-5);
    assert!((head[1].transform.rotation[1] + 0.4).abs() < 1e-5);
    let (twice, _) = accepted(&rig, &once, |c| mirror_clip(c, scene, &owner, Axis::X));
    assert!(same_clip(&twice, &clip));

    // The robot is turned at rest: its own step along its X comes back along its −X, and the
    // pieces with no other side are named.
    let robot = rig.id("Robô");
    let rest = rig.rest("Robô");
    let along = Vec3::new(ROBOT_TURN.cos(), 0., -ROBOT_TURN.sin());
    let mut roll = Clip::new("Rolar");
    roll.insert_key(&robot, key(0., rest.clone(), Linear));
    let stepped = Transform {
        position: (Vec3::from(rest.position) + along).to_array(),
        ..rest.clone()
    };
    roll.insert_key(&robot, key(1., stepped, Linear));
    for name in ["Garra 1", "Espada"] {
        roll.insert_key(
            &rig.id(name),
            key(
                0.5,
                posed(&rig, name, |t| t.rotation = [0.2, 0.3, 0.4]),
                Linear,
            ),
        );
    }
    rig.valid(&roll);
    let (mirrored, report) = accepted(&rig, &roll, |c| mirror_clip(c, scene, &robot, Axis::X));
    assert_eq!(report.unpaired, vec!["Espada".to_string()]);
    assert!(report.outside.is_empty());
    let own = &track(&mirrored, &rig, "Robô").unwrap().keyframes;
    assert!(close(&own[0].transform, &rest));
    let expected = Vec3::from(rest.position) - along;
    assert!(Vec3::from(own[1].transform.position).abs_diff_eq(expected, 1e-5));
    assert!(Vec3::from(own[1].transform.rotation).abs_diff_eq(rest.rotation.into(), 1e-5));
    let claw = &track(&mirrored, &rig, "Garra 2").unwrap().keyframes[0];
    assert_eq!(claw.transform.rotation, [0.2, -0.3, -0.4]);
    let (back, _) = accepted(&rig, &mirrored, |c| mirror_clip(c, scene, &robot, Axis::X));
    assert!(same_clip(&back, &roll));
}

#[test]
fn a_mirror_that_would_shear_is_refused() {
    let mut rig = Rig {
        scene: Scene::new("Cena", SceneKind::ThreeD),
        ids: HashMap::new(),
    };
    rig.add("Modelo", None, None, [0.; 3], [0.; 3]);
    rig.add(
        "Peça",
        Some("Modelo"),
        Some(Primitive::Cube),
        [0.; 3],
        [0.; 3],
    );
    let piece = rig.id("Peça");
    rig.scene.entity_mut(&piece).unwrap().transform.rotation = [0., 0.5, 0.];
    let mut clip = Clip::new("Torta");
    clip.insert_key(
        &piece,
        key(0., posed(&rig, "Peça", |t| t.scale = [2., 1., 1.]), Linear),
    );
    refused(&clip, "A peça Peça ficaria deformada ao espelhar.", |c| {
        mirror_clip(c, &rig.scene, &rig.id("Modelo"), Axis::X)
    });
}

#[test]
fn recording_on_move_replaces_inserts_and_starts_from_rest() {
    let rig = rig();
    let scene = &rig.scene;
    let owner = rig.id("Boneco");
    let mut clip = walk(&rig);
    let head = rig.id("Cabeça");
    // A key a little off the grid, as an agent may store it, and a held first key.
    let track_index = clip.tracks.iter().position(|t| t.target == head).unwrap();
    clip.tracks[track_index].keyframes[1].time = 0.505;
    clip.tracks[track_index].keyframes[0].interpolation = Hold;
    rig.valid(&clip);
    let turned = |y: f32| posed(&rig, "Cabeça", |t| t.rotation[1] = y);
    let change = |after: Transform| PoseChange {
        target: head.clone(),
        before: rig.rest("Cabeça"),
        after,
    };

    let (replaced, selection) = accepted(&rig, &clip, |c| {
        record_change(c, scene, &owner, &[change(turned(1.))], 0.5)
    });
    let keys = &track(&replaced, &rig, "Cabeça").unwrap().keyframes;
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[1].time, 0.505);
    assert_eq!(keys[1].transform.rotation[1], 1.);
    assert!(selection.contains(&head, 0.505));

    let (inserted, _) = accepted(&rig, &clip, |c| {
        record_change(c, scene, &owner, &[change(turned(0.7))], 0.255)
    });
    let keys = &track(&inserted, &rig, "Cabeça").unwrap().keyframes;
    assert_eq!(keys.len(), 3);
    assert!((keys[1].time - 0.25).abs() < 1e-6);
    assert_eq!(keys[1].interpolation, Hold);

    // A new track past the start begins at rest, at 0.
    let leg = rig.id("Perna_D");
    let lifted = PoseChange {
        target: leg.clone(),
        before: rig.rest("Perna_D"),
        after: Transform {
            pivot: [5.; 3],
            ..posed(&rig, "Perna_D", |t| t.rotation[0] = 0.6)
        },
    };
    let outside = PoseChange {
        target: rig.id("Caixa"),
        before: rig.rest("Caixa"),
        after: posed(&rig, "Caixa", |t| t.position[1] = 3.),
    };
    let (created, selection) = accepted(&rig, &clip, |c| {
        record_change(c, scene, &owner, &[lifted.clone(), outside], 0.5)
    });
    let keys = &track(&created, &rig, "Perna_D").unwrap().keyframes;
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0].time, 0.);
    assert_eq!(keys[0].transform, rig.rest("Perna_D"));
    assert_eq!(keys[1].transform.rotation[0], 0.6);
    assert_eq!(keys[1].transform.pivot, [0.; 3]);
    assert_eq!(selection.key_count(), 1);
    assert_eq!(track(&created, &rig, "Caixa"), track(&clip, &rig, "Caixa"));

    let (at_start, _) = accepted(&rig, &clip, |c| {
        record_change(c, scene, &owner, &[lifted], 0.)
    });
    assert_eq!(times(&at_start, &rig, "Perna_D"), vec![0.]);
}

#[test]
fn long_turns_are_found_and_split_without_moving_the_path() {
    let turned = |time: f32, rotation: [f32; 3], position: [f32; 3], scale: [f32; 3]| {
        key(
            time,
            Transform {
                position,
                rotation,
                scale,
                pivot: [0.; 3],
            },
            Linear,
        )
    };
    let same_rotation = Track {
        target: "a".into(),
        keyframes: vec![
            turned(0., [0.; 3], [0.; 3], [1.; 3]),
            turned(1., [PI, PI, PI], [0.; 3], [1.; 3]),
        ],
    };
    assert!(long_turns(&same_rotation).is_empty());

    let rig = rig();
    let wheel = rig.id("Corpo");
    let mut clip = Clip::new("Roda");
    clip.tracks.push(Track {
        target: wheel.clone(),
        keyframes: vec![
            turned(0., [0.; 3], [0.; 3], [1.; 3]),
            turned(1., [0., TAU, 0.], [2., 1., 0.], [3., 1., 1.]),
        ],
    });
    assert_eq!(long_turns(&clip.tracks[0]), vec![(0., 1.)]);
    let before = clip.clone();
    assert_eq!(split_long_turns(&mut clip, &rig.scene, &wheel), Ok(3));
    rig.valid(&clip);
    assert!(long_turns(&clip.tracks[0]).is_empty());
    for step in 0..=100 {
        let t = step as f32 / 100.;
        let a = sample_track(&before.tracks[0], t).unwrap();
        let b = sample_track(&clip.tracks[0], t).unwrap();
        assert!(
            Vec3::from(a.position).abs_diff_eq(b.position.into(), 1e-5),
            "{t}"
        );
        assert!(Vec3::from(a.scale).abs_diff_eq(b.scale.into(), 1e-5), "{t}");
    }
    // Halfway it has now turned half a turn, where before it never turned.
    let half = sample_track(&clip.tracks[0], 0.5).unwrap().quaternion() * Vec3::X;
    assert!(half.abs_diff_eq(-Vec3::X, 1e-4));
    assert_eq!(split_long_turns(&mut clip, &rig.scene, "nenhuma"), Ok(0));
}

#[test]
fn the_sampler_poses_as_the_game_does() {
    let rig = rig();
    for looping in [true, false] {
        let mut clip = walk(&rig);
        clip.looping = looping;
        let sampler = PoseSampler::new(&rig.scene, &clip).unwrap();
        for step in 0..50 {
            let time = -0.7 + step as f32 * 0.061;
            let mut scene = rig.scene.clone();
            sample_clip(&mut scene, &clip, time);
            for entity in &rig.scene.entities {
                let expected = scene.world_matrix(&entity.id).unwrap();
                let found = sampler.world(&entity.id, time).unwrap();
                assert!(
                    found.abs_diff_eq(expected, 1e-5),
                    "{} at {time}",
                    entity.name
                );
            }
        }
        let pieces = vec![rig.id("Perna_E"), "nenhuma".to_string()];
        assert_eq!(sampler.worlds(&pieces, 0.3).len(), 1);
        assert!(sampler.world("nenhuma", 0.).is_none());
    }
}

#[test]
fn ghosts_and_trail() {
    let rig = rig();
    let mut clip = walk(&rig);
    clip.looping = false;
    let settings = GhostSettings::default();
    assert_eq!(
        (
            settings.before,
            settings.after,
            settings.every_frames,
            settings.selected_only
        ),
        (1, 1, 6, true)
    );
    let ghosts = ghost_times(&clip, 0.5, settings);
    assert_eq!(ghosts.len(), 2);
    assert_eq!((ghosts[0].0, ghosts[1].0), (-1, 1));
    assert!((ghosts[0].1 - 0.4).abs() < 1e-5 && (ghosts[1].1 - 0.6).abs() < 1e-5);
    // Before the start nothing; a looping clip wraps.
    let near_start = ghost_times(&clip, 0.05, settings);
    assert_eq!(near_start.len(), 1);
    clip.looping = true;
    let wrapped = ghost_times(&clip, 0.05, settings);
    assert!((wrapped[0].1 - 0.95).abs() < 1e-5);
    // Bounds hold, and a short loop never shows a ghost on the current frame twice.
    let many = GhostSettings {
        before: 9,
        after: 9,
        every_frames: 0,
        selected_only: false,
    };
    assert_eq!(many.clamped().before, 5);
    assert_eq!(many.clamped().every_frames, 1);
    assert_eq!(ghost_times(&clip, 0.5, many).len(), 10);
    let mut short = clip.clone();
    short.duration = 0.1;
    short.tracks.clear();
    short.events.clear();
    assert!(ghost_times(&short, 0.05, settings).is_empty());

    let sampler = PoseSampler::new(&rig.scene, &clip).unwrap();
    let foot = rig.id("Pé Esq");
    let path = trail(&sampler, &foot, 0., 1.);
    assert_eq!(path.len(), 61);
    let pivot = Vec3::from(rig.rest("Pé Esq").pivot);
    let start = sampler.world(&foot, 0.).unwrap().transform_point3(pivot);
    assert!(path[0].abs_diff_eq(start, 1e-6));
    assert_eq!(trail(&sampler, &foot, 0., 100.).len(), MAX_TRAIL_SAMPLES);
    assert!(trail(&sampler, &foot, 1., 0.).is_empty());
    assert!(trail(&sampler, "nenhuma", 0., 1.).is_empty());
    assert_eq!(
        trail_keys(&clip, &rig.id("Perna_E")),
        vec![0., 0.25, 0.5, 0.75]
    );
    assert!(trail_keys(&clip, &foot).is_empty());
}

#[test]
fn two_hundred_keys_move_and_go_in_one_step_each() {
    let rig = rig();
    let scene = &rig.scene;
    let owner = rig.id("Boneco");
    let mut clip = Clip::new("Longa");
    clip.duration = 2.;
    for name in ["Tronco", "Braço Esquerdo", "Perna_E", "Cabeça"] {
        for frame in 0..50 {
            clip.insert_key(
                &rig.id(name),
                key(
                    frame as f32 * FRAME,
                    posed(&rig, name, |t| t.rotation[0] = frame as f32 * 0.01),
                    Linear,
                ),
            );
        }
    }
    rig.valid(&clip);
    let all = select_all(&clip, scene, &owner);
    assert_eq!(all.key_count(), 200);
    let (moved, selection) = accepted(&rig, &clip, |c| {
        move_keys(c, scene, &all, 0., 10. * FRAME, Snap::Frames)
    });
    assert_eq!(selection.key_count(), 200);
    assert!(moved.tracks.iter().all(|t| t.keyframes.len() == 50));
    assert!((moved.tracks[0].keyframes[0].time - 10. * FRAME).abs() < 1e-6);
    let (gone, count) = accepted(&rig, &moved, |c| delete_keys(c, &selection));
    assert_eq!(count, 200);
    assert!(gone.tracks.is_empty());
}

#[test]
fn a_clip_holding_an_empty_track_can_still_be_edited() {
    // The editor's single-key delete used to leave a track with no keys behind.
    let rig = rig();
    let scene = &rig.scene;
    let mut clip = walk(&rig);
    clip.tracks.push(Track {
        target: rig.id("Perna_D"),
        keyframes: Vec::new(),
    });
    rig.valid(&clip);
    let step = keys_of(&rig, &[("Perna_E", 0.25)]);
    let (moved, _) = accepted(&rig, &clip, |c| {
        move_keys(c, scene, &step, 0.25, FRAME, Snap::Frames)
    });
    assert!((times(&moved, &rig, "Perna_E")[1] - (0.25 + FRAME)).abs() < 1e-6);
    let (gone, _) = accepted(&rig, &clip, |c| delete_keys(c, &step));
    assert!(track(&gone, &rig, "Perna_D").is_none());

    // Recording into the empty track starts from rest at 0, as a new track would.
    let owner = rig.id("Boneco");
    let lifted = PoseChange {
        target: rig.id("Perna_D"),
        before: rig.rest("Perna_D"),
        after: posed(&rig, "Perna_D", |t| t.rotation[0] = 0.6),
    };
    let (recorded, _) = accepted(&rig, &clip, |c| {
        record_change(c, scene, &owner, &[lifted], 0.5)
    });
    let keys = &track(&recorded, &rig, "Perna_D").unwrap().keyframes;
    assert_eq!(
        keys.iter().map(|k| k.time).collect::<Vec<_>>(),
        vec![0., 0.5]
    );
    assert_eq!(keys[0].transform, rig.rest("Perna_D"));
}

#[test]
fn a_marker_pasted_onto_itself_stays_one() {
    let rig = rig();
    let scene = &rig.scene;
    let owner = rig.id("Boneco");
    let clip = walk(&rig);
    let step = KeySelection::event(0.25, "Passo");
    let copied = copy_keys(&clip, scene, &step).unwrap();
    let (pasted, selection) = accepted(&rig, &clip, |c| {
        paste_keys(c, scene, &owner, &copied, 0.25, None)
    });
    assert_eq!(pasted.events, clip.events);
    assert_eq!(selection, step);
    // Elsewhere it is a new marker.
    let (moved, _) = accepted(&rig, &clip, |c| {
        paste_keys(c, scene, &owner, &copied, 0.5, None)
    });
    assert_eq!(moved.events.len(), 3);
}

#[test]
fn a_pose_pasted_on_a_key_off_the_grid_replaces_it() {
    let rig = rig();
    let scene = &rig.scene;
    let owner = rig.id("Boneco");
    let head = rig.id("Cabeça");
    let mut clip = walk(&rig);
    // Pausing between frames and adding a key leaves it off the grid, with the cursor on it.
    let index = clip.tracks.iter().position(|t| t.target == head).unwrap();
    clip.tracks[index].keyframes[1].time = 0.505;
    rig.valid(&clip);
    let pose = Pose {
        pieces: vec![PosePiece {
            target: head.clone(),
            name: "Cabeça".into(),
            transform: posed(&rig, "Cabeça", |t| t.rotation[1] = -0.2),
        }],
    };
    for cursor in [0.505, 0.5] {
        let (pasted, selection) = accepted(&rig, &clip, |c| {
            paste_pose(c, scene, &owner, &pose, &[], cursor)
        });
        assert_eq!(times(&pasted, &rig, "Cabeça"), vec![0., 0.505], "{cursor}");
        assert!(selection.contains(&head, 0.505));
        let keys = &track(&pasted, &rig, "Cabeça").unwrap().keyframes;
        assert!((keys[1].transform.rotation[1] + 0.2).abs() < 1e-6);
    }
    // A key under the cursor wins over a nearer one on the grid.
    clip.insert_key(&head, key(0.5, rig.rest("Cabeça"), Linear));
    let (pasted, _) = accepted(&rig, &clip, |c| {
        paste_pose(c, scene, &owner, &pose, &[], 0.505)
    });
    let keys = &track(&pasted, &rig, "Cabeça").unwrap().keyframes;
    assert_eq!(keys[1].transform, rig.rest("Cabeça"));
    assert!((keys[2].transform.rotation[1] + 0.2).abs() < 1e-6);
}

#[test]
fn a_pose_from_the_clip_pastes_without_a_long_turn() {
    let rig = rig();
    let scene = &rig.scene;
    let owner = rig.id("Boneco");
    let head = rig.id("Cabeça");
    let mut clip = Clip::new("Roda");
    let at = |degrees: f32| posed(&rig, "Cabeça", |t| t.rotation[2] = degrees.to_radians());
    clip.insert_key(&head, key(0., at(150.), Linear));
    clip.insert_key(&head, key(1., at(230.), Linear));
    assert!(long_turns(&clip.tracks[0]).is_empty());
    // Halfway it reads -170°, which is 190°.
    let pose = pose_at(scene, &clip, std::slice::from_ref(&head), 0.5);
    assert!((pose.pieces[0].transform.rotation[2].to_degrees() + 170.).abs() < 1e-2);
    let (pasted, _) = accepted(&rig, &clip, |c| {
        paste_pose(c, scene, &owner, &pose, &[], 0.5)
    });
    let keys = &track(&pasted, &rig, "Cabeça").unwrap().keyframes;
    assert!((keys[1].transform.rotation[2].to_degrees() - 190.).abs() < 1e-2);
    assert!(long_turns(track(&pasted, &rig, "Cabeça").unwrap()).is_empty());
    assert_eq!(split_long_turns(&mut pasted.clone(), scene, &head), Ok(0));

    // Recording a nudge of that shown pose keeps the winding too, while a turn typed on
    // purpose stays a turn.
    let shown = pose.pieces[0].transform.clone();
    let nudged = PoseChange {
        target: head.clone(),
        before: shown.clone(),
        after: Transform {
            rotation: [0., 0., shown.rotation[2] + 5_f32.to_radians()],
            ..shown.clone()
        },
    };
    let (recorded, _) = accepted(&rig, &clip, |c| {
        record_change(c, scene, &owner, &[nudged], 0.5)
    });
    let keys = &track(&recorded, &rig, "Cabeça").unwrap().keyframes;
    assert!((keys[1].transform.rotation[2].to_degrees() - 195.).abs() < 1e-2);
    assert!(long_turns(track(&recorded, &rig, "Cabeça").unwrap()).is_empty());
    let spun = PoseChange {
        target: head.clone(),
        before: at(230.),
        after: at(230. + 360.),
    };
    let (spinning, _) = accepted(&rig, &clip, |c| {
        record_change(c, scene, &owner, &[spun], 1.)
    });
    let keys = &track(&spinning, &rig, "Cabeça").unwrap().keyframes;
    assert!((keys[1].transform.rotation[2].to_degrees() - 590.).abs() < 1e-2);
    assert_eq!(
        long_turns(track(&spinning, &rig, "Cabeça").unwrap()),
        vec![(0., 1.)]
    );
}

#[test]
fn a_turn_through_a_flip_is_not_split() {
    let rig = rig();
    let scene = &rig.scene;
    let wheel = rig.id("Corpo");
    let mut clip = Clip::new("Virar");
    clip.insert_key(&wheel, key(0., rig.rest("Corpo"), Linear));
    clip.insert_key(
        &wheel,
        key(
            1.,
            posed(&rig, "Corpo", |t| {
                t.rotation[1] = TAU;
                t.scale[0] = -1.;
            }),
            Linear,
        ),
    );
    rig.valid(&clip);
    refused(
        &clip,
        "A volta de Corpo passa por escala zero; nada foi alterado.",
        |c| split_long_turns(c, scene, &wheel),
    );
}

#[test]
fn a_trail_reaches_the_end_of_a_clip_off_the_grid() {
    let rig = rig();
    let mut clip = walk(&rig);
    clip.looping = false;
    clip.duration = 0.125;
    clip.events.clear();
    for track in &mut clip.tracks {
        track.keyframes.retain(|k| k.time <= 0.125);
    }
    let foot = rig.id("Pé Esq");
    let sampler = PoseSampler::new(&rig.scene, &clip).unwrap();
    let path = trail(&sampler, &foot, 0., 0.125);
    // Seven and a half frames: eight frames and the end.
    assert_eq!(path.len(), 9);
    let pivot = Vec3::from(rig.rest("Pé Esq").pivot);
    let end = sampler.world(&foot, 0.125).unwrap().transform_point3(pivot);
    assert!(path[8].abs_diff_eq(end, 1e-6));
    // A whole number of frames gets no extra point, and one instant gets one point.
    assert_eq!(trail(&sampler, &foot, 0., 0.1).len(), 7);
    assert_eq!(trail(&sampler, &foot, 0.05, 0.05).len(), 1);
}
