//! The track of the native QA (examples/support/movement_track.rs), walked without a window: up
//! the ramp to the checkpoint on the terrace, V, R and a fall, with its scripts.
use glam::Vec3;
use oxy_core::{
    character::{CameraMode, TeleportOptions},
    conversion::{self, Who},
    document::{Project, Value, new_id, validate_project},
    persistence, qa,
    runtime::{FIXED_DT, InputFrame, Runtime},
};

#[path = "../../examples/support/movement_track.rs"]
mod track;

fn body(project: &Project) -> String {
    let objects = &project.scenes[0].entities;
    let body = objects.iter().find(|e| e.character3d.is_some()).unwrap();
    body.id.clone()
}

fn hold(rt: &mut Runtime, action: &str, steps: usize) {
    let input = InputFrame {
        held: [action.into()].into(),
        ..Default::default()
    };
    for _ in 0..steps {
        rt.advance(FIXED_DT, &input);
    }
}

fn press(rt: &mut Runtime, action: &str) {
    let input = InputFrame {
        pressed: [action.into()].into(),
        ..Default::default()
    };
    rt.advance(FIXED_DT, &input);
}

fn wait(rt: &mut Runtime, steps: usize) {
    for _ in 0..steps {
        rt.advance(FIXED_DT, &InputFrame::default());
    }
}

#[test]
fn the_track_climbs_to_the_checkpoint_and_r_and_a_fall_bring_back_to_it() {
    let project = track::fixture();
    let id = body(&project);
    let mut rt = qa::runtime(&project);
    let feet = |rt: &Runtime| rt.character_state(&id).unwrap().position;
    let saved = |rt: &Runtime, name: &str| rt.scene().entity(&id).unwrap().attributes[name].clone();
    assert!(rt.wants_relative_mouse());

    // As the player's flow does: a walk, the third person, and R before any checkpoint.
    hold(&mut rt, "mover_frente", 60);
    assert!(feet(&rt).distance(track::START.into()) > 2.);
    press(&mut rt, "alternar_camera");
    let camera = rt.active_camera().unwrap().to_owned();
    assert_eq!(rt.camera_mode(&camera), Some(CameraMode::ThirdPerson));
    press(&mut rt, "voltar");
    wait(&mut rt, 11);
    assert!(feet(&rt).distance(track::START.into()) < 0.15);

    // As the editor's flow does: 4.9 s of W reach the terrace; a second more stays on it.
    hold(&mut rt, "mover_frente", 294);
    let at = feet(&rt);
    assert!(at.y > 3.2 && at.z < -22., "{at:?}");
    assert_eq!(saved(&rt, "Checkpoint"), Value::Text("Terraço".into()));
    hold(&mut rt, "mover_frente", 60);
    assert!(feet(&rt).y > 3.2, "{:?}", feet(&rt));
    let checkpoint = saved(&rt, "Destino").vector3().unwrap();
    hold(&mut rt, "mover_direita", 30);
    assert!(feet(&rt).distance(checkpoint) > 1.);
    press(&mut rt, "voltar");
    wait(&mut rt, 8);
    assert!(feet(&rt).distance(checkpoint) < 0.1);

    // The thin area under the track sees a long way down in one step, even with no overlap at
    // the end of it, and its script drops the speed and the way left.
    rt.teleport_character(&id, Vec3::new(35., 2., 0.), TeleportOptions::default())
        .unwrap();
    rt.set_character_velocity(&id, -Vec3::Y * 120.).unwrap();
    wait(&mut rt, 6);
    assert!(feet(&rt).distance(checkpoint) < 0.1);
    assert!(rt.logs.is_empty(), "{:?}", rt.logs);
}

/// What the flows open: the file holds the track as it is, and organized in folders, as the
/// editor's first save leaves it, it has its scripts still.
#[test]
fn the_saved_track_opens_as_it_is_and_keeps_its_scripts_in_folders() {
    let project = track::fixture();
    let root = std::env::temp_dir().join(format!("oxy-pista-{}", new_id()));
    track::save(&root, &project);
    let path = root.join(persistence::PROJECT_FILE);
    assert_eq!(persistence::load_project(&path).unwrap(), project);
    let known = &mut Default::default();
    let organized = conversion::convert(&path, &project, None, known, Who::Person).unwrap();
    let scripts = persistence::load_scripts(&root).unwrap();
    let attached = oxy_core::script::attached_paths(&organized.project);
    assert_eq!(attached.len(), 2);
    assert!(attached.iter().all(|path| scripts.files.contains_key(path)));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn friendly_collision_groups_roundtrip_without_changing_filter_bits() {
    let mut p = track::fixture();
    let filters = |p: &Project| -> Vec<_> {
        let objects = p.scenes[0].entities.iter();
        objects
            .filter_map(|e| e.physics3d.as_ref().map(|c| c.filter.clone()))
            .collect()
    };
    let before = filters(&p);
    p.collision_groups.insert(0, "Mundo e plataformas".into());
    validate_project(&p).unwrap();
    let reopened: Project = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
    assert_eq!(reopened.collision_group_label(0), "Mundo e plataformas");
    assert_eq!(filters(&reopened), before);
    p.collision_groups.insert(32, "Fora do intervalo".into());
    assert!(validate_project(&p).is_err());
}
