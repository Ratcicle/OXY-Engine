//! edit_keys as agents give it to oxy_apply: each edit of the timeline's menus on the keys an
//! agent names, giving exactly what the core call the editor makes gives, and every refusal
//! leaving the project as it was.
use oxy_core::{
    animation::{
        AnimationEvent, Clip, Interpolation, Keyframe, Snap,
        keys::{self, KeyRef, KeySelection},
        mirror::{self, Axis},
        pose,
    },
    command,
    document::*,
    editing,
    script::ScriptSources,
    studio::keys::{long_turn_targets, mirror_pieces, piece, pose_pieces},
    texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};
use std::f32::consts::TAU;

fn apply(project: &mut Project, commands: Json) -> Result<Json, String> {
    let scene = project.scenes[0].id.clone();
    let parsed = command::parse(&commands)?;
    command::apply_and_report_with_scripts(
        project,
        &mut TextureCache::default(),
        &scene,
        &parsed,
        &ScriptSources::default(),
    )
    .map_err(|error| error.to_string())
}

/// The ids of the doll and its pieces.
struct Doll {
    root: Id,
    left: Id,
    right: Id,
    head: Id,
}

fn key(time: f32, position: [f32; 3], rotation_y: f32) -> Keyframe {
    Keyframe {
        time,
        transform: Transform {
            position,
            rotation: [0., rotation_y, 0.],
            ..Transform::default()
        },
        interpolation: Interpolation::Linear,
    }
}

/// A doll with two arms and a head, and its animation Andar: the left arm and the head keyed at
/// 0, 0.5 and 1, a marker at 0.5.
fn make_doll() -> (Project, Doll) {
    let mut project = editing::blank_project("Quadros", SceneKind::ThreeD).unwrap();
    // Fixed IDs, so each copy of the doll is the same document.
    let mut root = Entity::new("Boneco", None);
    root.id = "boneco".into();
    let mut left = Entity::new("Braço Esq", Some(Primitive::Cube));
    left.id = "braco-esq".into();
    left.parent = Some(root.id.clone());
    left.transform.position = [-1., 1., 0.];
    let mut right = Entity::new("Braço Dir", Some(Primitive::Cube));
    right.id = "braco-dir".into();
    right.parent = Some(root.id.clone());
    right.transform.position = [1., 1., 0.];
    let mut head = Entity::new("Cabeça", Some(Primitive::Sphere));
    head.id = "cabeca".into();
    head.parent = Some(root.id.clone());
    head.transform.position = [0., 2., 0.];
    let doll = Doll {
        root: root.id.clone(),
        left: left.id.clone(),
        right: right.id.clone(),
        head: head.id.clone(),
    };
    let mut clip = Clip::new("Andar");
    clip.id = "andar".into();
    clip.duration = 1.;
    for (i, time) in [0., 0.5, 1.].into_iter().enumerate() {
        let lift = i as f32 * 0.25;
        clip.insert_key(&doll.left, key(time, [-1., 1. + lift, 0.], lift));
        clip.insert_key(&doll.head, key(time, [0., 2., lift], -lift));
    }
    clip.events.push(AnimationEvent {
        time: 0.5,
        name: "Passo".into(),
    });
    root.clips.push(clip);
    let scene = &mut project.scenes[0];
    scene.entities.extend([root, left, right, head]);
    (project, doll)
}

fn clip(project: &Project, doll: &Doll) -> Clip {
    project.scenes[0].entity(&doll.root).unwrap().clips[0].clone()
}

/// What `edit` with `keys` does to the doll's Andar, and the project after it.
fn edit(keys: Option<Json>, edit: Json, snap: bool) -> (Project, Doll, Json) {
    let (mut project, doll) = make_doll();
    let mut command = json!({"op": "edit_keys", "entity": "Boneco", "clip": "andar",
                             "edit": edit, "snap": snap});
    if let Some(keys) = keys {
        command["keys"] = keys;
    }
    let report = apply(&mut project, json!([command])).unwrap();
    (project, doll, report)
}

/// The doll's Andar before any edit, with its scene.
fn before() -> (Clip, Scene, Doll) {
    let (project, doll) = make_doll();
    (clip(&project, &doll), project.scenes[0].clone(), doll)
}

#[test]
fn moving_stretching_deleting_duplicating_and_reversing_are_the_timeline_calls() {
    // Mover: by seconds, off the grid unless snap; keys by name or ID.
    let (project, doll, report) = edit(
        Some(json!([{"target": "braço esq", "time": 0.5}])),
        json!({"type": "move", "by": 0.1234}),
        false,
    );
    let (mut expected, scene, _) = before();
    let chosen = KeySelection::new(
        vec![KeyRef {
            target: doll.left.clone(),
            time: 0.5,
        }],
        Vec::new(),
    );
    keys::move_keys(&mut expected, &scene, &chosen, 0.5, 0.1234, Snap::Free).unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert!((expected.tracks[0].keyframes[1].time - 0.6234).abs() < 1e-6);
    assert!(report.get("notes").is_none(), "{report}");

    // A move past the end is held within the clip, and told.
    let (project, doll, report) = edit(
        Some(json!({"after": 0.5})),
        json!({"type": "move", "by": 0.8}),
        false,
    );
    let (mut expected, scene, _) = before();
    let after = keys::select_after(&expected, &scene, &doll.root, 0.5);
    keys::move_keys(&mut expected, &scene, &after, 0.5, 0.8, Snap::Free).unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert_eq!(
        report["notes"],
        json!({"0": ["Os quadros andaram 0 s em vez de 0,8 s, para ficar dentro da animação"]})
    );

    let (project, doll, _) = edit(
        Some(json!([{"target": "Braço Esq", "time": 0.5}])),
        json!({"type": "move", "by": 0.1234}),
        true,
    );
    let (mut expected, scene, _) = before();
    keys::move_keys(&mut expected, &scene, &chosen, 0.5, 0.1234, Snap::Frames).unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert!((expected.tracks[0].keyframes[1].time - 37. / 60.).abs() < 1e-6);

    // Esticar the head's keys around 0 by a half.
    let (project, doll, _) = edit(
        Some(json!({"targets": ["Cabeça"]})),
        json!({"type": "scale", "factor": 0.5, "pivot": 0}),
        false,
    );
    let (mut expected, scene, _) = before();
    let heads = keys::select_box(
        &expected,
        &scene,
        &doll.root,
        std::slice::from_ref(&doll.head),
        false,
        0.,
        1.,
    );
    keys::scale_keys(&mut expected, &scene, &heads, 0., 0.5, Snap::Free).unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert_eq!(
        expected.tracks[1]
            .keyframes
            .iter()
            .map(|k| k.time)
            .collect::<Vec<_>>(),
        vec![0., 0.25, 0.5]
    );

    // Excluir the column at 0.5, the marker included.
    let (project, doll, _) = edit(
        Some(json!({"column": 0.5})),
        json!({"type": "delete"}),
        false,
    );
    let (mut expected, scene, _) = before();
    let column = keys::select_column(&expected, &scene, &doll.root, 0.5);
    assert_eq!(keys::delete_keys(&mut expected, &column), Ok(3));
    assert_eq!(clip(&project, &doll), expected);
    assert!(expected.events.is_empty());

    // Duplicar: the copy begins a frame after the selection ends.
    let (project, doll, _) = edit(
        Some(json!([{"target": "Braço Esq", "time": 0}])),
        json!({"type": "duplicate"}),
        false,
    );
    let (mut expected, scene, _) = before();
    keys::duplicate_keys(
        &mut expected,
        &scene,
        &doll.root,
        &KeySelection::key(&doll.left, 0.),
    )
    .unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert_eq!(expected.tracks[0].keyframes.len(), 4);

    // Inverter a seleção, and the whole animation.
    let (project, doll, _) = edit(
        Some(json!({"all": true})),
        json!({"type": "reverse"}),
        false,
    );
    let (mut expected, scene, _) = before();
    let all = keys::select_all(&expected, &scene, &doll.root);
    keys::reverse_keys(&mut expected, &scene, &all).unwrap();
    assert_eq!(clip(&project, &doll), expected);

    let (project, doll, _) = edit(None, json!({"type": "reverse_clip"}), false);
    let (mut expected, _, _) = before();
    keys::reverse_clip(&mut expected).unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert_eq!(
        expected.tracks[0].keyframes[0].transform.position,
        [-1., 1.5, 0.]
    );
}

#[test]
fn speed_interpolation_and_split_long_turns_are_the_timeline_calls() {
    // Velocidade of the whole animation: twice as fast, the duration halved and told.
    let (project, doll, report) = edit(None, json!({"type": "speed", "speed": 2}), false);
    let (mut expected, scene, _) = before();
    keys::change_speed(&mut expected, &scene, 2., Snap::Free).unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert_eq!(expected.duration, 0.5);
    assert_eq!(
        report["notes"],
        json!({"0": ["A animação Andar agora dura 0,5 s"]})
    );

    // Of the selection only: stretched by 1/speed from its first key, the clip as long.
    let (project, doll, _) = edit(
        Some(json!({"targets": ["self", "Cabeça"]})),
        json!({"type": "speed", "speed": 4}),
        false,
    );
    let (mut expected, scene, _) = before();
    let heads = keys::select_box(
        &expected,
        &scene,
        &doll.root,
        std::slice::from_ref(&doll.head),
        false,
        0.,
        1.,
    );
    keys::scale_keys(&mut expected, &scene, &heads, 0., 0.25, Snap::Free).unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert_eq!(expected.duration, 1.);

    // Até o próximo.
    let (project, doll, _) = edit(
        Some(json!({"before": 0.5})),
        json!({"type": "interpolation", "value": "smooth"}),
        false,
    );
    let interpolations: Vec<Vec<Interpolation>> = clip(&project, &doll)
        .tracks
        .iter()
        .map(|t| t.keyframes.iter().map(|k| k.interpolation).collect())
        .collect();
    use Interpolation::{Linear, Smooth};
    assert_eq!(
        interpolations,
        vec![vec![Smooth, Smooth, Linear], vec![Smooth, Smooth, Linear]]
    );

    // Dividir voltas longas: a full turn of the head becomes quarters, as the menu splits it.
    let (mut project, doll) = make_doll();
    let owner = project.scenes[0].entity_mut(&doll.root).unwrap();
    owner.clips[0].tracks[1].keyframes[2].transform.rotation[1] = TAU;
    owner.clips[0].tracks[1].keyframes[1].transform.rotation[1] = 0.;
    let mut expected = owner.clips[0].clone();
    let scene = project.scenes[0].clone();
    assert_eq!(
        long_turn_targets(&expected, &scene, &doll.root),
        vec![doll.head.clone()]
    );
    let added = pose::split_long_turns(&mut expected, &scene, &doll.head).unwrap();
    assert_eq!(added, 3);
    let report = apply(
        &mut project,
        json!([{"op": "edit_keys", "entity": doll.root, "clip": "Andar",
                "edit": {"type": "split_long_turns"}}]),
    )
    .unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert_eq!(
        report["notes"],
        json!({"0": ["3 quadros novos dividem as voltas longas."]})
    );
    // Nothing left to split.
    let error = apply(
        &mut project,
        json!([{"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
                "edit": {"type": "split_long_turns"}}]),
    )
    .unwrap_err();
    assert!(error.contains("Nenhuma volta passa de 180°."), "{error}");

    // keys limits it to their pieces: the arm has no long turn, so nothing is split; the
    // head's keys split the head as the menu does.
    let long_turn_doll = || {
        let (mut project, doll) = make_doll();
        let owner = project.scenes[0].entity_mut(&doll.root).unwrap();
        owner.clips[0].tracks[1].keyframes[2].transform.rotation[1] = TAU;
        owner.clips[0].tracks[1].keyframes[1].transform.rotation[1] = 0.;
        (project, doll)
    };
    let (mut project, doll) = long_turn_doll();
    let kept = project.clone();
    let error = apply(
        &mut project,
        json!([{"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
                "keys": {"targets": ["Braço Esq"]}, "edit": {"type": "split_long_turns"}}]),
    )
    .unwrap_err();
    assert!(error.contains("Nenhuma volta passa de 180°."), "{error}");
    assert_eq!(project, kept);
    let mut expected = clip(&project, &doll);
    pose::split_long_turns(&mut expected, &project.scenes[0].clone(), &doll.head).unwrap();
    apply(
        &mut project,
        json!([{"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
                "keys": {"targets": ["Cabeça"]}, "edit": {"type": "split_long_turns"}}]),
    )
    .unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert_eq!(expected.tracks[1].keyframes.len(), 6);
}

#[test]
fn recording_takes_the_pose_shown_for_what_is_left_out() {
    // The head at 0.25: rotation given in degrees, position and scale from the clip there.
    let (project, doll, report) = edit(
        None,
        json!({"type": "record", "target": "Cabeça", "time": 0.25,
               "transform": {"rotation": [0, 90, 0]}}),
        false,
    );
    let (mut expected, scene, _) = before();
    let mut shown = pose::pose_at(&scene, &expected, std::slice::from_ref(&doll.head), 0.25)
        .pieces
        .remove(0)
        .transform;
    assert!((shown.position[2] - 0.125).abs() < 1e-6);
    shown.rotation = [0., 90_f32.to_radians(), 0.];
    pose::record_key(&mut expected, &doll.head, 0.25, shown);
    assert_eq!(clip(&project, &doll), expected);
    assert!(report.get("notes").is_none(), "{report}");

    // A piece the clip did not animate gets a track, and is told it holds that pose from 0.
    let (project, doll, report) = edit(
        None,
        json!({"type": "record", "target": "Braço Dir", "time": 0.3,
               "transform": {"position": [1, 3, 0], "scale": [2, 2, 2]}}),
        true,
    );
    let track = clip(&project, &doll)
        .tracks
        .into_iter()
        .find(|t| t.target == doll.right)
        .unwrap();
    assert_eq!(track.keyframes.len(), 1);
    // snap: on the frame grid.
    assert!((track.keyframes[0].time - 18. / 60.).abs() < 1e-6);
    assert_eq!(track.keyframes[0].transform.position, [1., 3., 0.]);
    assert_eq!(track.keyframes[0].transform.scale, [2., 2., 2.]);
    assert!(
        report["notes"]["0"][0]
            .as_str()
            .unwrap()
            .starts_with("Braço Dir não tinha quadros em Andar"),
        "{report}"
    );

    // A zero scale and a time past the end are refused.
    for (transform, time, message) in [
        (json!({"scale": [1, 0, 1]}), 0.5, "Escala não pode ser zero"),
        (
            json!({}),
            1.5,
            "time 1,5 s fica fora da animação Andar, que dura 1 s",
        ),
        (
            json!({"rotation": [0, 1]}),
            0.5,
            "esperava uma lista de 3 itens",
        ),
    ] {
        let (mut project, _) = make_doll();
        let error = apply(
            &mut project,
            json!([{"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
                    "edit": {"type": "record", "target": "Cabeça", "time": time,
                             "transform": transform}}]),
        )
        .unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}

/// The doll with one more key of the left arm on frame 7 (7/60 s), which oxy_entity reads
/// rounded as 0.1167.
fn doll_with_frame_seven() -> (Project, Doll) {
    let (mut project, doll) = make_doll();
    let owner = project.scenes[0].entity_mut(&doll.root).unwrap();
    owner.clips[0].insert_key(&doll.left, key(7. / 60., [-1., 1.1, 0.], 0.1));
    (project, doll)
}

#[test]
fn a_time_read_rounded_names_its_key() {
    const READ: f64 = 0.1167;
    let seven = 7_f32 / 60.;
    assert!((seven - READ as f32).abs() > 1e-5);
    let run = |keys: Json, edit: Json| {
        let (mut project, doll) = doll_with_frame_seven();
        apply(
            &mut project,
            json!([{"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
                    "keys": keys, "edit": edit}]),
        )
        .unwrap();
        clip(&project, &doll)
    };
    let (project, doll) = doll_with_frame_seven();
    let scene = project.scenes[0].clone();
    let deleted = {
        let mut expected = clip(&project, &doll);
        keys::delete_keys(&mut expected, &KeySelection::key(&doll.left, seven)).unwrap();
        expected
    };
    // Listed and as a column, the key at 7/60 is the one deleted.
    assert_eq!(
        run(
            json!([{"target": "Braço Esq", "time": READ}]),
            json!({"type": "delete"})
        ),
        deleted
    );
    assert_eq!(
        run(json!({"column": READ}), json!({"type": "delete"})),
        deleted
    );
    // From it on, it included.
    let mut expected = clip(&project, &doll);
    let after = keys::select_after(&expected, &scene, &doll.root, seven);
    assert_eq!(after.key_count(), 5);
    keys::delete_keys(&mut expected, &after).unwrap();
    assert_eq!(
        run(json!({"after": READ}), json!({"type": "delete"})),
        expected
    );
    // Up to it, it included.
    let mut expected = clip(&project, &doll);
    let before = keys::select_before(&expected, &scene, &doll.root, seven);
    assert_eq!(before.key_count(), 3);
    keys::delete_keys(&mut expected, &before).unwrap();
    assert_eq!(
        run(json!({"before": READ}), json!({"type": "delete"})),
        expected
    );

    // Recording there writes over that key, at its exact time, instead of a twin 33 µs away.
    let recorded = {
        let (mut project, doll) = doll_with_frame_seven();
        apply(
            &mut project,
            json!([{"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
                    "edit": {"type": "record", "target": "Braço Esq", "time": READ,
                             "transform": {"position": [-1, 4, 0]}}}]),
        )
        .unwrap();
        clip(&project, &doll)
    };
    let track = &recorded.tracks[0];
    assert_eq!(track.target, doll.left);
    assert_eq!(track.keyframes.len(), 4);
    assert_eq!(track.keyframes[1].time, seven);
    assert_eq!(track.keyframes[1].transform.position, [-1., 4., 0.]);
    // What was left out is the pose there: that key's own.
    assert!((track.keyframes[1].transform.rotation[1] - 0.1).abs() < 1e-5);

    // Two keys within 0.0001 s of the time given, neither of them at it, are not guessed at.
    let (mut project, doll) = make_doll();
    let owner = project.scenes[0].entity_mut(&doll.root).unwrap();
    owner.clips[0].insert_key(&doll.left, key(0.30004, [0.; 3], 0.));
    owner.clips[0].insert_key(&doll.left, key(0.29996, [0.; 3], 0.));
    let kept = project.clone();
    let error = apply(
        &mut project,
        json!([{"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
                "keys": [{"target": "Braço Esq", "time": 0.3}], "edit": {"type": "delete"}}]),
    )
    .unwrap_err();
    assert!(
        error.contains("Braço Esq tem 2 quadros a menos de 0,0001 s de 0,3 s na animação Andar"),
        "{error}"
    );
    assert_eq!(project, kept);
}

#[test]
fn poses_paste_and_mirror_as_the_menus_do() {
    // Colar pose: the pose at 0 of the animated pieces, written at 0.75.
    let (project, doll, _) = edit(
        None,
        json!({"type": "paste_pose", "from_time": 0, "at": 0.75}),
        false,
    );
    let (mut expected, scene, _) = before();
    let pieces = pose_pieces(&scene, &expected, &doll.root, &[]);
    assert_eq!(pieces, vec![doll.left.clone(), doll.head.clone()]);
    let copied = pose::pose_at(&scene, &expected, &pieces, 0.);
    pose::paste_pose(&mut expected, &scene, &doll.root, &copied, &[], 0.75).unwrap();
    assert_eq!(clip(&project, &doll), expected);

    // Only the pieces asked for.
    let (project, doll, _) = edit(
        None,
        json!({"type": "paste_pose", "from_time": 1, "at": 0.25, "pieces": ["Cabeça"]}),
        false,
    );
    let (mut expected, scene, _) = before();
    let copied = pose::pose_at(&scene, &expected, std::slice::from_ref(&doll.head), 1.);
    pose::paste_pose(&mut expected, &scene, &doll.root, &copied, &[], 0.25).unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert_eq!(expected.tracks[0].keyframes.len(), 3);

    // Espelhar pose at 0.5: the animated arm and its partner swap, the head flips in place.
    let (project, doll, report) = edit(None, json!({"type": "mirror_pose", "time": 0.5}), false);
    let (mut expected, scene, _) = before();
    let pairing = mirror::pair_pieces(&scene, &doll.root, Axis::X);
    assert_eq!(pairing.partner(&doll.left), doll.right);
    let pieces = vec![doll.left.clone(), doll.head.clone(), doll.right.clone()];
    let shown = pose::pose_at(&scene, &expected, &pieces, 0.5);
    let mirrored = mirror::mirror_pose(&scene, &doll.root, &shown, &pairing, Axis::X).unwrap();
    pose::paste_pose(&mut expected, &scene, &doll.root, &mirrored, &[], 0.5).unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert_eq!(
        report["notes"],
        json!({"0": ["Esq e Dir trocaram de lado."]})
    );

    // Only the pieces asked for, with no partner added: the head flips in place, and the left
    // arm alone takes its mirrored pose.
    for (asked, note) in [
        ("Cabeça", "Espelhada."),
        ("Braço Esq", "Esq e Dir trocaram de lado."),
    ] {
        let (project, doll, report) = edit(
            None,
            json!({"type": "mirror_pose", "time": 0.5, "pieces": [asked]}),
            false,
        );
        let (mut expected, scene, _) = before();
        let id = piece(&scene, &doll.root, asked).unwrap();
        let pieces = mirror_pieces(
            &scene,
            &expected,
            &doll.root,
            std::slice::from_ref(&id),
            &pairing,
        );
        assert_eq!(pieces, vec![id]);
        let shown = pose::pose_at(&scene, &expected, &pieces, 0.5);
        let mirrored = mirror::mirror_pose(&scene, &doll.root, &shown, &pairing, Axis::X).unwrap();
        pose::paste_pose(&mut expected, &scene, &doll.root, &mirrored, &[], 0.5).unwrap();
        assert_eq!(clip(&project, &doll), expected, "{asked}");
        assert_eq!(report["notes"], json!({"0": [note]}), "{asked}");
    }

    // Espelhar animação: the arms' tracks swap sides.
    let (project, doll, report) = edit(None, json!({"type": "mirror_clip", "axis": "x"}), false);
    let (mut expected, scene, _) = before();
    mirror::mirror_clip(&mut expected, &scene, &doll.root, Axis::X).unwrap();
    assert_eq!(clip(&project, &doll), expected);
    assert!(expected.tracks.iter().any(|t| t.target == doll.right));
    assert!(expected.tracks.iter().all(|t| t.target != doll.left));
    assert_eq!(
        report["notes"],
        json!({"0": ["Esq e Dir trocaram de lado."]})
    );
}

#[test]
fn a_clip_made_earlier_in_the_batch_is_edited_by_its_placeholder() {
    let (mut project, doll) = make_doll();
    let report = apply(
        &mut project,
        json!([
            {"op": "set_clip", "entity": "Boneco", "name": "Acenar", "duration": 2,
             "tracks": [{"target": doll.right, "keyframes": [
                 {"time": 0, "rotation": [0, 0, 0]}, {"time": 1, "rotation": [0, 0, 45]}]}]},
            {"op": "edit_keys", "entity": "Boneco", "clip": "$0",
             "keys": [{"target": "Braço Dir", "time": 1}],
             "edit": {"type": "move", "by": 0.5}},
        ]),
    )
    .unwrap();
    let owner = project.scenes[0].entity(&doll.root).unwrap();
    let made = owner.clips.iter().find(|c| c.name == "Acenar").unwrap();
    assert_eq!(report["created"]["0"][0]["id"], json!(made.id));
    assert_eq!(made.tracks[0].keyframes[1].time, 1.5);
}

#[test]
fn every_refusal_names_what_is_wrong_and_leaves_the_project_as_it_was() {
    let cases = [
        (
            json!({"edit": {"type": "move", "by": 0.1}}),
            "edit_keys move precisa de keys",
        ),
        (
            json!({"keys": {"all": true}, "edit": {"type": "reverse_clip"}}),
            "edit_keys reverse_clip não usa keys",
        ),
        (
            json!({"keys": [{"target": "Mesa", "time": 0}], "edit": {"type": "delete"}}),
            "Mesa não é uma peça de Boneco",
        ),
        (
            json!({"keys": [{"target": "Cabeça", "time": 0.3}], "edit": {"type": "delete"}}),
            "Cabeça não tem quadro em 0,3 s na animação Andar",
        ),
        (
            json!({"keys": [{"target": "self", "time": 0}], "edit": {"type": "delete"}}),
            "Boneco não tem quadro em 0 s na animação Andar",
        ),
        (
            json!({"keys": {"after": 2}, "edit": {"type": "delete"}}),
            "keys não pegou nenhum quadro da animação Andar",
        ),
        (
            json!({"edit": {"type": "speed", "speed": 20}}),
            "edit_keys speed vai de 0,1 a 10",
        ),
        (
            json!({"keys": [{"target": "Braço Esq", "time": 0}],
                   "edit": {"type": "scale", "factor": 2}}),
            "Selecione quadros em instantes diferentes para esticar.",
        ),
        (
            json!({"keys": {"column": 0}, "edit": {"type": "interpolation", "value": "fast"}}),
            "valor `fast` desconhecido; os aceitos são `linear`, `hold`, `smooth`",
        ),
        (
            json!({"edit": {"type": "paste_pose", "from_time": 3, "at": 0}}),
            "from_time 3 s fica fora da animação Andar",
        ),
        // The instant written is the instant given: never wrapped, never clamped onto a key.
        (
            json!({"edit": {"type": "paste_pose", "from_time": 0.5, "at": -1}}),
            "at -1 s fica fora da animação Andar, que dura 1 s",
        ),
        (
            json!({"edit": {"type": "mirror_pose", "time": -0.25}}),
            "time -0,25 s fica fora da animação Andar, que dura 1 s",
        ),
        (
            json!({"edit": {"type": "mirror_pose", "time": 1.5}}),
            "time 1,5 s fica fora da animação Andar, que dura 1 s",
        ),
        (
            json!({"edit": {"type": "paste_pose", "from_time": 0, "at": 1.5}}),
            "at 1,5 s fica fora da animação Andar, que dura 1 s",
        ),
    ];
    for (fields, message) in cases {
        let (mut project, _) = make_doll();
        let kept = project.clone();
        let mut command = json!({"op": "edit_keys", "entity": "Boneco", "clip": "Andar"});
        for (key, value) in fields.as_object().unwrap() {
            command[key] = value.clone();
        }
        // A good edit before the refused one is undone with it.
        let error = apply(
            &mut project,
            json!([
                {"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
                 "edit": {"type": "reverse_clip"}},
                command,
            ]),
        )
        .unwrap_err();
        assert!(error.contains(message), "{message}: {error}");
        assert_eq!(project, kept, "{message}");
    }
    let (mut project, _) = make_doll();
    let error = apply(
        &mut project,
        json!([{"op": "edit_keys", "entity": "Boneco", "clip": "Correr",
                "edit": {"type": "reverse_clip"}}]),
    )
    .unwrap_err();
    assert!(
        error.contains("Boneco não tem a animação Correr"),
        "{error}"
    );
    // Landing on a key that is not moved is refused, as on the timeline.
    let (mut project, _) = make_doll();
    let error = apply(
        &mut project,
        json!([{"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
                "keys": [{"target": "Cabeça", "time": 0.5}],
                "edit": {"type": "move", "by": 0.8}}]),
    )
    .unwrap_err();
    assert!(
        error.contains("Já existe um quadro de Cabeça em 1 s"),
        "{error}"
    );
    // The commands read back as written, as the history and the batches keep them.
    for written in [
        json!({"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
               "edit": {"type": "mirror_pose", "time": 0.5, "axis": "z",
                        "pieces": ["Cabeça"]}, "snap": true}),
        json!({"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
               "keys": [{"target": "self", "time": 0.25}],
               "edit": {"type": "scale", "factor": 2.0, "pivot": 0.5}}),
        json!({"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
               "keys": {"targets": ["Cabeça"]}, "edit": {"type": "speed", "speed": 0.5}}),
        json!({"op": "edit_keys", "entity": "Boneco", "clip": "Andar",
               "edit": {"type": "record", "target": "self", "time": 0.0,
                        "transform": {"position": [1.0, 2.0, 3.0]}}}),
    ] {
        let parsed = command::parse(&json!([written.clone()])).unwrap();
        let mut read = written;
        read["scene"] = Json::Null;
        assert_eq!(serde_json::to_value(&parsed[0]).unwrap(), read);
        assert_eq!(parsed[0].label(), "Editar quadros");
        assert!(!command::needs_images(&parsed));
    }
}
