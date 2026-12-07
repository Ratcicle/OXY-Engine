use glam::{Mat4, Quat, Vec3};
use oxy_core::{
    character::*,
    document::*,
    physics3d::*,
    runtime::{FIXED_DT, InputFrame, LogLevel, ObjectComponent, Runtime},
    scene_view::SceneView,
};
use std::{collections::HashMap, sync::Arc};

const BODY: &str = "00000000-0000-4000-8000-000000000011";
const CAMERA: &str = "00000000-0000-4000-8000-000000000012";
fn cube(name: &str, position: [f32; 3], size: [f32; 3]) -> Entity {
    let mut e = Entity::new(name, Some(Primitive::Cube));
    e.transform.position = position;
    e.dimensions = size;
    e.physics3d = Some(Collider3d {
        shape: CollisionShape::Box { size },
        ..Default::default()
    });
    e
}
fn fixture(mode: CameraMode) -> Project {
    let mut p = Project::new("Câmeras verificáveis");
    let scene = &mut p.scenes[0];
    scene.kind = SceneKind::ThreeD;
    let mut body = Entity::new("Personagem", None);
    body.id = BODY.into();
    body.transform.position = [0., 0.02, 0.];
    body.character3d = Some(CharacterConfig::default());
    let mut camera = Entity::new("Câmera", None);
    camera.id = CAMERA.into();
    camera.camera = Some(Camera::default());
    camera.camera_rig = Some(CameraRig {
        mode,
        target: Some(BODY.into()),
        shoulder: 0.,
        position_smoothing: 0.,
        obstruction_return: 0.15,
        transition_seconds: 0.,
        ..Default::default()
    });
    scene.entities = vec![cube("Chão", [0., -0.5, 0.], [100., 1., 100.]), body, camera];
    p
}
fn runtime(p: &Project) -> Runtime {
    let mut r = Runtime::new(p, &p.start_scene).unwrap();
    r.set_viewport_aspect(16. / 9.);
    tick(&mut r, 3);
    r
}
fn tick(r: &mut Runtime, n: usize) {
    for _ in 0..n {
        r.advance(FIXED_DT, &InputFrame::default());
    }
}
fn pose(r: &Runtime) -> GameCameraPose {
    r.game_camera_pose().unwrap()
}
fn forward(r: &Runtime) -> Vec3 {
    pose(r).rotation * -Vec3::Z
}

#[test]
fn orbit_is_independent_of_idle_body_and_movement_uses_horizontal_look() {
    let p = fixture(CameraMode::ThirdPerson);
    let mut r = runtime(&p);
    let body = r.character_state(BODY).unwrap().clone();
    r.advance(
        FIXED_DT,
        &InputFrame {
            look: [-750., -200.],
            ..Default::default()
        },
    );
    assert!((r.character_state(BODY).unwrap().yaw - body.yaw).abs() < 1e-5);
    assert!(forward(&r).x < -0.8);
    r.advance(
        FIXED_DT,
        &InputFrame {
            movement: [0., 1.],
            ..Default::default()
        },
    );
    let state = r.character_state(BODY).unwrap();
    assert!(state.velocity.x < -0.1 && state.velocity.z.abs() < 1e-4);
    assert!(
        state.velocity.y.abs() < 0.01,
        "Pitch must not add vertical movement"
    );
    assert!(r.logs.is_empty(), "{:?}", r.logs);
}
#[test]
fn look_facing_has_bounded_rotation_and_does_not_rotate_capsule_off_vertical() {
    let mut p = fixture(CameraMode::ThirdPerson);
    let c = p.scenes[0]
        .entity_mut(BODY)
        .unwrap()
        .character3d
        .as_mut()
        .unwrap();
    c.facing = BodyFacing::Look;
    c.angular_speed = 90.;
    let mut r = runtime(&p);
    r.advance(
        FIXED_DT,
        &InputFrame {
            look: [-750., 0.],
            ..Default::default()
        },
    );
    assert!((r.character_state(BODY).unwrap().yaw - 90f32.to_radians() * FIXED_DT).abs() < 1e-5);
    let world = r.scene().world_matrix(BODY).unwrap();
    assert!(world.transform_vector3(Vec3::Y).abs_diff_eq(Vec3::Y, 1e-5));
}
#[test]
fn wall_retracts_immediately_and_return_uses_seconds_not_frame_count() {
    let mut p = fixture(CameraMode::ThirdPerson);
    let wall = cube("Parede", [0., 2., 2.], [5., 4., 0.2]);
    let id = wall.id.clone();
    p.scenes[0].entities.push(wall);
    let mut r = runtime(&p);
    assert!(
        pose(&r).position.z < 1.74 && pose(&r).position.z > 1.6,
        "{:?}",
        pose(&r).position
    );
    r.remove_object(&id);
    r.advance(FIXED_DT, &InputFrame::default());
    let returned = pose(&r).position.z;
    assert!(returned > 1.74 && returned < 3.);
    tick(&mut r, 90);
    assert!(pose(&r).position.z > 3.99);
    assert!(r.logs.is_empty(), "{:?}", r.logs);
}
#[test]
fn near_plane_corners_are_protected_on_ultrawide_high_fov() {
    let mut p = fixture(CameraMode::ThirdPerson);
    p.scenes[0]
        .entity_mut(CAMERA)
        .unwrap()
        .camera
        .as_mut()
        .unwrap()
        .fov = 150.;
    p.scenes[0]
        .entities
        .push(cube("Parede", [0., 2., 2.], [20., 4., 0.2]));
    let mut r = runtime(&p);
    r.set_viewport_aspect(4.);
    let radius = CAMERA_NEAR * (1. + 75f32.to_radians().tan().powi(2) * 17.).sqrt() + 0.02;
    assert!(
        pose(&r).position.z + radius < 1.901,
        "{:?} radius {radius}",
        pose(&r).position
    );
    assert!(pose(&r).position.z > 1.);
    assert!(r.logs.is_empty(), "{:?}", r.logs);
}
#[test]
fn first_person_eye_cannot_lerp_into_crouch_ceiling() {
    let mut p = fixture(CameraMode::FirstPerson);
    p.scenes[0]
        .entities
        .push(cube("Teto", [0., 2.25, 0.], [5., 0.5, 5.]));
    let mut r = runtime(&p);
    r.request_crouch(BODY, true).unwrap();
    tick(&mut r, 1);
    // Bring a ceiling down after posture changed, while eye smoothing is high.
    let ceiling = r.scene().entities.last().unwrap().id.clone();
    r.scene_mut()
        .entity_mut(&ceiling)
        .unwrap()
        .transform
        .position[1] = 1.35;
    tick(&mut r, 1);
    assert!(
        pose(&r).position.y + 0.17 <= 1.101,
        "{:?}, {:?}",
        pose(&r).position,
        r.logs
    );
    assert_eq!(r.character_state(BODY).unwrap().posture, Posture::Crouched);
}
#[test]
fn shoulder_change_and_initial_overlap_do_not_put_camera_inside_geometry() {
    let mut p = fixture(CameraMode::ThirdPerson);
    p.scenes[0]
        .entity_mut(CAMERA)
        .unwrap()
        .camera_rig
        .as_mut()
        .unwrap()
        .shoulder = 0.7;
    p.scenes[0]
        .entities
        .push(cube("Lado", [-0.7, 1.4, 3.], [0.3, 3., 2.]));
    let mut r = runtime(&p);
    r.advance(
        FIXED_DT,
        &InputFrame {
            pressed: ["trocar_ombro".into()].into(),
            ..Default::default()
        },
    );
    let options = QueryOptions {
        camera: true,
        exclude: [BODY.into()].into(),
        ..Default::default()
    };
    assert!(
        r.physics_world()
            .unwrap()
            .penetrating(
                &CollisionShape::Sphere { radius: 0.17 },
                pose(&r).position,
                &options
            )
            .unwrap()
            .is_empty()
    );
    let mut world = PhysicsWorld::new();
    world
        .upsert(
            "wall",
            &Collider3d {
                shape: CollisionShape::Box { size: [1., 4., 4.] },
                ..Default::default()
            },
            Vec3::ZERO,
            Quat::IDENTITY,
            Vec3::ONE,
        )
        .unwrap();
    world.flush();
    let recovered = world
        .recover_sphere(Vec3::new(0.55, 0., 0.), 0.2, 0.5, &QueryOptions::default())
        .unwrap();
    assert!(recovered.x >= 0.7, "{recovered:?}");
    assert!(
        world
            .recover_sphere(Vec3::ZERO, 0.2, 0.1, &QueryOptions::default())
            .is_err()
    );
}
#[test]
fn mode_transitions_preserve_physics_and_zero_duration_has_no_residual_blend() {
    let mut p = fixture(CameraMode::FirstPerson);
    let mut fixed = Entity::new("Fixa", None);
    fixed.id = "fixed".into();
    fixed.camera = Some(Camera {
        active: false,
        ..Default::default()
    });
    fixed.transform.position = [5., 4., 5.];
    p.scenes[0].entities.push(fixed);
    let original = serde_json::to_value(&p).unwrap();
    let mut r = runtime(&p);
    r.add_character_velocity(BODY, Vec3::new(2., 5., 0.))
        .unwrap();
    let before = r.character_state(BODY).unwrap().clone();
    let collider = r.scene().entity(BODY).unwrap().physics3d.clone();
    r.set_camera_mode(CAMERA, CameraMode::ThirdPerson, 0.4)
        .unwrap();
    assert_eq!(before.velocity, r.character_state(BODY).unwrap().velocity);
    assert_eq!(before.position, r.character_state(BODY).unwrap().position);
    assert_eq!(collider, r.scene().entity(BODY).unwrap().physics3d);
    r.set_camera_mode(CAMERA, CameraMode::FirstPerson, 0.)
        .unwrap();
    assert!(pose(&r).position.z.abs() < 0.01);
    r.activate_camera("fixed", 0.).unwrap();
    assert!(!r.wants_relative_mouse());
    assert!(pose(&r).position.abs_diff_eq(Vec3::new(5., 4., 5.), 1e-4));
    assert_eq!(before.velocity, r.character_state(BODY).unwrap().velocity);
    assert_eq!(original, serde_json::to_value(&p).unwrap());
    assert!(r.activate_camera("missing", 0.).is_err());
    assert_eq!(r.active_camera(), Some("fixed"));
}
#[test]
fn hidden_groups_include_descendants_and_removed_target_keeps_safe_view_once() {
    let mut p = fixture(CameraMode::FirstPerson);
    let mut group = Entity::new("Cabeça", None);
    group.id = "head".into();
    group.parent = Some(BODY.into());
    let mut child = Entity::new("Olho", Some(Primitive::Sphere));
    child.id = "eye".into();
    child.parent = Some(group.id.clone());
    p.scenes[0].entities.extend([group, child]);
    p.scenes[0]
        .entity_mut(CAMERA)
        .unwrap()
        .camera_rig
        .as_mut()
        .unwrap()
        .hidden
        .push("head".into());
    let mut r = runtime(&p);
    assert_eq!(pose(&r).hidden, vec!["head", "eye"]);
    r.set_camera_mode(CAMERA, CameraMode::ThirdPerson, 0.)
        .unwrap();
    assert!(pose(&r).hidden.is_empty());
    let last = pose(&r);
    r.remove_object(BODY);
    tick(&mut r, 100);
    assert_eq!(last.position, pose(&r).position);
    assert_eq!(r.logs.len(), 1, "{:?}", r.logs);
    // The warning comes from the camera, named, as a plain line.
    let line = &r.logs[0];
    assert!(line.text.starts_with("Câmera "), "{}", line.text);
    assert_eq!(line.level, LogLevel::Log);
    let object = line.object.as_ref().expect("the line names the camera");
    assert_eq!(
        (object.id.as_str(), object.name.as_str()),
        (CAMERA, "Câmera")
    );
}
#[test]
fn presentation_bvh_reuses_shapes_and_matches_interpolated_child_without_mutating_physics() {
    let mut p = fixture(CameraMode::ThirdPerson);
    let scene = &mut p.scenes[0];
    let mut group = Entity::new("Plataforma", None);
    group.id = "platform".into();
    group.transform.position = [4., 0., 0.];
    let mut child = cube("Parede filha", [0., 1., 0.], [1., 2., 2.]);
    child.id = "child".into();
    child.parent = Some(group.id.clone());
    scene.entities.extend([group, child]);
    let mut source = PhysicsWorld::new();
    source.sync_scene(scene, false).unwrap();
    let counters = source.counters();
    let overrides = Arc::new(HashMap::from([(
        "platform".into(),
        Mat4::from_translation(Vec3::new(2., 0., 0.)),
    )]));
    let shown = SceneView::with_worlds(scene, overrides.clone());
    assert_eq!(shown.world_matrix("child").unwrap().w_axis.x, 2.);
    let mut camera = PhysicsWorld::new();
    camera
        .sync_presentation(&source, scene, overrides.clone())
        .unwrap();
    camera.sync_presentation(&source, scene, overrides).unwrap();
    assert_eq!(camera.counters().shapes_prepared, 0);
    assert!(camera.counters().shapes_shared >= 2);
    let opts = QueryOptions {
        camera: true,
        exclude: [BODY.into()].into(),
        ..Default::default()
    };
    let a = camera
        .ray(Vec3::new(0., 1., 0.), Vec3::X, 10., &opts)
        .unwrap()
        .unwrap();
    let b = source
        .ray(Vec3::new(0., 1., 0.), Vec3::X, 10., &opts)
        .unwrap()
        .unwrap();
    assert!((a.distance - 1.5).abs() < 1e-4 && (b.distance - 3.5).abs() < 1e-4);
    assert_eq!(source.counters().shapes_prepared, counters.shapes_prepared);
}
#[test]
fn raw_look_is_visible_before_tick_and_blocked_samples_do_not_replay() {
    let p = fixture(CameraMode::FirstPerson);
    let mut r = runtime(&p);
    r.advance(
        FIXED_DT * 0.2,
        &InputFrame {
            look: [100., 0.],
            ..Default::default()
        },
    );
    let shown = forward(&r);
    assert!(shown.x > 0.1);
    r.advance(FIXED_DT * 0.8, &InputFrame::default());
    assert!(shown.abs_diff_eq(forward(&r), 1e-5));
    r.block_character_input(BODY, true, "menu", true).unwrap();
    r.advance(
        FIXED_DT * 0.2,
        &InputFrame {
            look: [100., 0.],
            ..Default::default()
        },
    );
    r.block_character_input(BODY, true, "menu", false).unwrap();
    r.advance(FIXED_DT * 0.8, &InputFrame::default());
    assert!(shown.abs_diff_eq(forward(&r), 1e-5));
}

#[test]
fn assisted_look_uses_safe_origin_overrides_mouse_and_releases_without_jump() {
    let mut p = fixture(CameraMode::ThirdPerson);
    p.scenes[0]
        .entities
        .push(cube("Parede", [0., 2., 2.], [5., 4., 0.2]));
    let mut r = runtime(&p);
    let point = Vec3::new(3., 1., -4.);
    r.set_camera_look_at(CAMERA, Some(CameraLookAt::Point(point)))
        .unwrap();
    r.advance(
        FIXED_DT,
        &InputFrame {
            look: [900., 500.],
            ..Default::default()
        },
    );
    assert!(forward(&r).abs_diff_eq((point - pose(&r).position).normalize(), 1e-5));
    let before = forward(&r);
    r.set_camera_look_at(CAMERA, None).unwrap();
    assert!(before.abs_diff_eq(forward(&r), 1e-5));
    assert!(
        r.set_camera_look_at(CAMERA, Some(CameraLookAt::Point(Vec3::NAN)))
            .is_err()
    );
}
#[test]
fn animated_obstacle_queries_use_the_same_interpolation_as_rendering() {
    use oxy_core::surface::*;
    let mut p = fixture(CameraMode::ThirdPerson);
    let mut wall = cube("Parede móvel", [0., 1.5, 2.], [4., 3., 0.2]);
    let id = wall.id.clone();
    wall.platform = Some(TranslationPlatform {
        mode: PlatformMode::Velocity,
        velocity: [0., 0., -6.],
        ..Default::default()
    });
    p.scenes[0].entities.push(wall);
    let mut r = runtime(&p);
    r.advance(FIXED_DT * 0.5, &InputFrame::default());
    let scene = r.scene();
    let shown = SceneView::with_worlds(scene, r.presentation_worlds().unwrap());
    let rendered = shown.world_matrix(&id).unwrap().w_axis.z;
    let actual = scene.world_matrix(&id).unwrap().w_axis.z;
    assert!((rendered - actual - 0.05).abs() < 1e-5);
    assert!(
        (pose(&r).position.z - (rendered - 0.1 - 0.17 - 0.001)).abs() < 0.003,
        "camera {:?}, shown {rendered}, actual {actual}, {:?}",
        pose(&r).position,
        r.logs
    );
}
#[test]
fn a_turning_platform_turns_the_first_person_view_and_not_the_third_person_one() {
    use oxy_core::surface::*;
    let step = 1.5_f32.to_radians();
    for mode in [CameraMode::FirstPerson, CameraMode::ThirdPerson] {
        // The character stands 2 m from the centre of a turntable that turns 90° a second.
        let mut p = fixture(mode);
        let mut table = cube("Carrossel", [2., 0.2, 0.], [6., 0.4, 6.]);
        table.platform = Some(TranslationPlatform::default());
        let id = table.id.clone();
        p.scenes[0].entities.push(table);
        p.scenes[0].entity_mut(BODY).unwrap().transform.position[1] = 0.42;
        let mut r = runtime(&p);
        let view = r.camera_orientation().unwrap();
        let body = r.character_state(BODY).unwrap().yaw;
        let turn = |r: &mut Runtime, elapsed: f32| {
            r.scene_mut().entity_mut(&id).unwrap().transform.rotation[1] += step;
            r.advance(elapsed, &InputFrame::default());
        };
        for _ in 0..60 {
            turn(&mut r, FIXED_DT);
        }
        let quarter = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let state = r.character_state(BODY).unwrap();
        assert!(state.grounded, "{mode:?}: {state:?}");
        assert_eq!(state.support.as_ref().unwrap().object, id);
        assert!(
            Quat::from_rotation_y(state.yaw).angle_between(quarter * Quat::from_rotation_y(body))
                < 1e-3,
            "{mode:?}: {state:?}"
        );
        let first = mode == CameraMode::FirstPerson;
        let expected = if first { quarter * view } else { view };
        assert!(
            r.camera_orientation().unwrap().angle_between(expected) < 1e-3,
            "{mode:?}"
        );
        // Half a step on, the turntable and the view are shown half the step's turn round.
        turn(&mut r, FIXED_DT * 1.5);
        let half = Quat::from_rotation_y(step * 60.5);
        let shown = r.presentation_worlds().unwrap()[&id];
        let (_, rotation, _) = world_pose(shown).unwrap();
        assert!(rotation.angle_between(half) < 1e-4, "{mode:?}");
        let expected = if first {
            half * Quat::from_rotation_y(body)
        } else {
            view
        };
        assert!(pose(&r).rotation.angle_between(expected) < 1e-3, "{mode:?}");
        assert!(r.logs.is_empty(), "{mode:?}: {:?}", r.logs);
    }
}
#[test]
fn a_view_cleared_set_or_paused_on_a_turning_platform_keeps_the_platform_turn() {
    use oxy_core::surface::*;
    let step = 1.5_f32.to_radians();
    let mut p = fixture(CameraMode::FirstPerson);
    let mut table = cube("Carrossel", [2., 0.2, 0.], [6., 0.4, 6.]);
    table.platform = Some(TranslationPlatform::default());
    let id = table.id.clone();
    p.scenes[0].entities.push(table);
    p.scenes[0].entity_mut(BODY).unwrap().transform.position[1] = 0.42;
    let mut r = runtime(&p);
    let turn = |r: &mut Runtime| {
        r.scene_mut().entity_mut(&id).unwrap().transform.rotation[1] += step;
        r.advance(FIXED_DT, &InputFrame::default());
    };
    for _ in 0..10 {
        turn(&mut r);
    }
    // Logic that clears the look-at keeps the view, with the turn of the step.
    let view = r.camera_orientation().unwrap();
    r.set_camera_look_at(CAMERA, None).unwrap();
    assert!(r.camera_orientation().unwrap().angle_between(view) < 1e-3);
    assert!(pose(&r).rotation.angle_between(view) < 1e-3);
    // A view set by logic is shown as set, not a turn behind.
    turn(&mut r);
    r.set_camera_orientation(CAMERA, 1., 0.).unwrap();
    assert!(pose(&r).rotation.angle_between(Quat::from_rotation_y(1.)) < 1e-3);
    // Paused, the turntable, the body and the view are shown where the step left them.
    turn(&mut r);
    r.set_paused(true);
    let shown = r.presentation_worlds().unwrap();
    let (_, rotation, _) = world_pose(shown[&id]).unwrap();
    assert!(rotation.angle_between(Quat::from_rotation_y(step * 12.)) < 1e-3);
    let state = r.character_state(BODY).unwrap();
    let (_, rotation, _) = world_pose(shown[BODY]).unwrap();
    assert!(rotation.angle_between(Quat::from_rotation_y(state.yaw)) < 1e-3);
    assert!(
        pose(&r)
            .rotation
            .angle_between(r.camera_orientation().unwrap())
            < 1e-3
    );
    assert!(r.logs.is_empty(), "{:?}", r.logs);
}
#[test]
fn transition_runs_in_seconds_and_competing_active_cameras_warn_once() {
    let mut p = fixture(CameraMode::FirstPerson);
    let mut fixed = Entity::new("Outra ativa", None);
    fixed.camera = Some(Camera::default());
    fixed.transform.position = [5., 4., 5.];
    p.scenes[0].entities.push(fixed);
    let mut r = runtime(&p);
    assert_eq!(r.active_camera(), Some(CAMERA));
    tick(&mut r, 120);
    assert_eq!(r.logs.len(), 1);
    r.set_camera_mode(CAMERA, CameraMode::ThirdPerson, 0.4)
        .unwrap();
    tick(&mut r, 6);
    assert!(
        pose(&r).position.z > 0.5 && pose(&r).position.z < 1.5,
        "{:?}",
        pose(&r).position
    );
    tick(&mut r, 24);
    assert!((pose(&r).position.z - 4.).abs() < 0.01);
}
#[test]
fn high_mouse_values_and_camera_settings_fail_safely_without_nonfinite_pose() {
    let p = fixture(CameraMode::FirstPerson);
    let mut r = runtime(&p);
    r.advance(
        FIXED_DT * 0.1,
        &InputFrame {
            look: [f32::MAX, f32::MAX],
            ..Default::default()
        },
    );
    r.advance(
        FIXED_DT * 0.1,
        &InputFrame {
            look: [f32::MAX, f32::MAX],
            ..Default::default()
        },
    );
    assert!(pose(&r).rotation.is_finite());
    let before = r
        .scene()
        .entity(CAMERA)
        .unwrap()
        .camera_rig
        .clone()
        .unwrap();
    let bad = CameraRig {
        min_distance: 10.,
        distance: 1.,
        ..before.clone()
    };
    assert!(r.configure_camera(CAMERA, bad).is_err());
    assert_eq!(
        r.scene().entity(CAMERA).unwrap().camera_rig.as_ref(),
        Some(&before)
    );
}
/// Whether two rotations turn the same way, whatever the sign of the quaternions.
fn same_turn(a: Quat, b: Quat) -> bool {
    a.angle_between(b) < 1e-3
}
#[test]
fn fixed_keeps_the_view_shown_and_what_the_first_person_hid() {
    let mut p = fixture(CameraMode::FirstPerson);
    let mut head = Entity::new("Cabeça", Some(Primitive::Sphere));
    head.id = "head".into();
    head.parent = Some(BODY.into());
    head.transform.position = [0., 1.6, 0.];
    // The camera object hangs from a turned group, far from the eyes.
    let mut mount = Entity::new("Suporte", None);
    mount.id = "mount".into();
    mount.transform.position = [2., 1., -3.];
    mount.transform.rotation = [0., 90f32.to_radians(), 0.];
    p.scenes[0].entities.extend([head, mount]);
    let camera = p.scenes[0].entity_mut(CAMERA).unwrap();
    camera.parent = Some("mount".into());
    camera.transform.position = [5., 4., 5.];
    camera
        .camera_rig
        .as_mut()
        .unwrap()
        .hidden
        .push("head".into());
    let original = serde_json::to_value(&p).unwrap();
    let mut r = runtime(&p);
    let turning = InputFrame {
        look: [-300., 120.],
        ..Default::default()
    };
    r.advance(FIXED_DT, &turning);
    let eyes = pose(&r);
    assert_eq!(eyes.hidden, ["head"]);
    r.set_camera_mode(CAMERA, CameraMode::Fixed, 0.4).unwrap();
    assert_eq!(r.camera_mode(CAMERA), Some(CameraMode::Fixed));
    assert!(!r.wants_relative_mouse());
    for _ in 0..40 {
        r.advance(FIXED_DT, &turning);
        let shown = pose(&r);
        assert!(
            shown.position.abs_diff_eq(eyes.position, 1e-4),
            "{:?} / {:?}",
            shown.position,
            eyes.position
        );
        assert!(same_turn(shown.rotation, eyes.rotation));
        assert_eq!(shown.hidden, ["head"], "the head would cover the view");
    }
    // Inside the body, the camera passes through it: no warning.
    assert!(r.logs.is_empty(), "{:?}", r.logs);
    // The camera object stands where the view is, under its group, and moving it moves the view.
    let (at, turn, _) = world_pose(r.scene().world_matrix(CAMERA).unwrap()).unwrap();
    assert!(at.abs_diff_eq(eyes.position, 1e-4) && same_turn(turn, eyes.rotation));
    assert!(same_turn(r.camera_orientation().unwrap(), eyes.rotation));
    r.scene_mut().entity_mut(CAMERA).unwrap().transform.position[1] += 1.;
    tick(&mut r, 1);
    let moved = eyes.position + Vec3::Y;
    assert!(pose(&r).position.abs_diff_eq(moved, 1e-3));
    // Away from the eyes, the body shows.
    assert!(pose(&r).hidden.is_empty());
    // Fixing a fixed camera, or fixing it on its object, leaves the object where it is.
    r.set_camera_mode(CAMERA, CameraMode::Fixed, 0.).unwrap();
    tick(&mut r, 1);
    assert!(pose(&r).position.abs_diff_eq(moved, 1e-3));
    r.set_camera_mode(CAMERA, CameraMode::FirstPerson, 0.)
        .unwrap();
    tick(&mut r, 1);
    assert!(pose(&r).position.abs_diff_eq(eyes.position, 1e-3));
    assert!(same_turn(pose(&r).rotation, eyes.rotation));
    r.fix_camera_on_object(CAMERA, 0.).unwrap();
    tick(&mut r, 1);
    assert!(pose(&r).position.abs_diff_eq(moved, 1e-3));
    assert!(pose(&r).hidden.is_empty());
    // Fixed from the third person, the view shows what the third person shows.
    r.set_camera_mode(CAMERA, CameraMode::ThirdPerson, 0.)
        .unwrap();
    tick(&mut r, 30);
    let behind = pose(&r);
    assert!(behind.hidden.is_empty());
    r.set_camera_mode(CAMERA, CameraMode::Fixed, 0.).unwrap();
    tick(&mut r, 5);
    assert!(pose(&r).position.abs_diff_eq(behind.position, 1e-4));
    assert!(pose(&r).hidden.is_empty());
    assert!(r.logs.is_empty(), "{:?}", r.logs);
    r.stop();
    assert_eq!(original, serde_json::to_value(&p).unwrap());
}
/// Puts the character at `at`, turned `yaw` degrees; the camera starts behind it.
fn place(p: &mut Project, at: [f32; 3], yaw: f32) {
    let body = p.scenes[0].entity_mut(BODY).unwrap();
    body.transform.position = at;
    body.transform.rotation = [0., yaw.to_radians(), 0.];
}
fn rig(p: &mut Project) -> &mut CameraRig {
    p.scenes[0]
        .entity_mut(CAMERA)
        .unwrap()
        .camera_rig
        .as_mut()
        .unwrap()
}
/// Plays `seconds`, with the movement `input` gives for the runtime and the time.
fn play(r: &mut Runtime, seconds: f32, mut input: impl FnMut(&Runtime, f32) -> [f32; 2]) {
    for i in 0..(seconds / FIXED_DT).round() as usize {
        let movement = input(r, i as f32 * FIXED_DT);
        r.advance(
            FIXED_DT,
            &InputFrame {
                movement,
                ..Default::default()
            },
        );
    }
}
/// Where a camera with no history shows the character now: the sweep from the pivot to the
/// desired point, `shoulder` metres to the side.
fn fresh_view(r: &Runtime, shoulder: f32) -> Vec3 {
    let camera = r.scene().entity(CAMERA).unwrap();
    let rig = camera.camera_rig.as_ref().unwrap();
    let fov = camera.camera.as_ref().unwrap().fov;
    let feet = r.scene().world_matrix(BODY).unwrap().w_axis.truncate();
    let pivot = feet + Vec3::Y * rig.follow_height;
    let rotation = r.camera_orientation().unwrap();
    let (yaw, _, _) = rotation.to_euler(glam::EulerRot::YXZ);
    let desired =
        pivot + rotation * Vec3::Z * rig.distance + Quat::from_rotation_y(yaw) * Vec3::X * shoulder;
    let aspect = 16_f32 / 9.;
    let radius = rig.collision_radius.max(
        CAMERA_NEAR * (1. + (fov.to_radians() * 0.5).tan().powi(2) * (1. + aspect * aspect)).sqrt(),
    ) + rig.collision_margin;
    let options = QueryOptions {
        camera: true,
        exclude: [BODY.into()].into(),
        ..Default::default()
    };
    let delta = desired - pivot;
    let hit = r
        .physics_world()
        .unwrap()
        .cast(&CollisionShape::Sphere { radius }, pivot, delta, &options)
        .unwrap();
    pivot + delta * hit.map_or(1., |h| (h.fraction - 0.001 / delta.length()).max(0.))
}
/// The character has landed and the camera shows it as a camera placed now would.
fn assert_settled(r: &Runtime, case: &str) {
    assert!(r.character_state(BODY).unwrap().grounded, "{case}");
    let feet = r.scene().world_matrix(BODY).unwrap().w_axis.truncate();
    let expected = fresh_view(r, 0.);
    let shown = pose(r).position;
    assert!(
        shown.distance(expected) < 0.05,
        "{case}: the camera stays at {shown:?}, {:.2} m from the feet at {feet:?}; the sweep \
         from the pivot puts it at {expected:?}",
        shown.distance(feet)
    );
    assert!(r.logs.is_empty(), "{case}: {:?}", r.logs);
}
/// Holds forward from `start` until the character leaves the ground, then lets go.
fn walk_off(start: f32) -> impl FnMut(&Runtime, f32) -> [f32; 2] {
    let mut airborne = false;
    move |r, t| {
        airborne |= t > start && !r.character_state(BODY).unwrap().grounded;
        if t >= start && !airborne {
            [0., 1.]
        } else {
            [0.; 2]
        }
    }
}
#[test]
fn the_third_person_view_does_not_stay_on_the_corner_of_a_pillar_the_character_fell_past() {
    // L42: the character walks off a 14 m pillar and lands beside it.
    let mut p = fixture(CameraMode::ThirdPerson);
    p.scenes[0]
        .entities
        .push(cube("Pilar", [10., 7., 27.], [2., 14., 2.]));
    place(&mut p, [10., 14.01, 27.], -90.);
    let mut r = runtime(&p);
    play(&mut r, 2.5, |_, t| {
        if (0.5..0.8).contains(&t) {
            [0., 1.]
        } else {
            [0.; 2]
        }
    });
    assert!(r.character_state(BODY).unwrap().position.x > 13.);
    assert_settled(&r, "pilar");
}
#[test]
fn the_third_person_view_follows_a_character_that_walks_off_a_platform() {
    let mut p = fixture(CameraMode::ThirdPerson);
    p.scenes[0]
        .entities
        .push(cube("Plataforma", [0., 10., -20.], [6., 1., 6.]));
    place(&mut p, [0., 10.51, -20.], -90.);
    let mut r = runtime(&p);
    play(&mut r, 3., walk_off(0.3));
    assert!(r.character_state(BODY).unwrap().position.y < 0.5);
    assert_settled(&r, "plataforma");
}
#[test]
fn the_third_person_view_does_not_catch_on_a_low_block_the_character_walked_past() {
    // The character strafes past a block beside the camera's line and stops at a few places
    // past it: the camera, pulled in by the block, goes back out past its corner.
    for stop in [3.0_f32, 3.2, 3.4, 3.6, 3.8, 4.0, 4.2] {
        let mut p = fixture(CameraMode::ThirdPerson);
        p.scenes[0]
            .entities
            .push(cube("Bloco", [3., 0.75, 2.5], [1., 1.5, 1.]));
        let mut r = runtime(&p);
        let mut stopped = false;
        play(&mut r, 3., |r, _| {
            stopped |= r.character_state(BODY).unwrap().position.x >= stop;
            if stopped { [0.; 2] } else { [1., 0.] }
        });
        assert_settled(&r, &format!("parada em x = {stop}"));
    }
}
/// The settings of a game that met L42.
fn game_rig(p: &mut Project) {
    let rig = rig(p);
    rig.distance = 6.5;
    rig.follow_height = 1.5;
    rig.position_smoothing = 0.;
    rig.max_distance = 14.;
}
#[test]
fn a_game_camera_follows_a_drop_off_a_turned_box() {
    // The settings of a game that met L42, dropping 3 to 5 m off boxes turned on the ground.
    for (height, turn) in [(3_f32, 25_f32), (4., 40.), (5., 15.), (4., 60.)] {
        let mut p = fixture(CameraMode::ThirdPerson);
        game_rig(&mut p);
        let mut block = cube("Caixa", [-8., height * 0.5, 6.], [3., height, 3.]);
        block.transform.rotation = [0., turn.to_radians(), 0.];
        p.scenes[0].entities.push(block);
        place(&mut p, [-8., height + 0.01, 6.], -90.);
        let mut r = runtime(&p);
        play(&mut r, 3., walk_off(0.3));
        assert!(r.character_state(BODY).unwrap().position.y < 0.5);
        assert_settled(&r, &format!("caixa de {height} m virada {turn}°"));
    }
}
#[test]
fn a_shoulder_change_past_a_pole_comes_in_front_of_it_and_goes_back_out() {
    let mut p = fixture(CameraMode::ThirdPerson);
    rig(&mut p).shoulder = 0.7;
    // A thin pole right behind the character, between the two shoulders.
    p.scenes[0]
        .entities
        .push(cube("Poste", [0., 1.5, 4.], [0.1, 3., 0.1]));
    let mut r = runtime(&p);
    tick(&mut r, 30);
    let right = pose(&r).position;
    assert!(right.distance(fresh_view(&r, 0.7)) < 0.01, "{right:?}");
    r.advance(
        FIXED_DT,
        &InputFrame {
            pressed: ["trocar_ombro".into()].into(),
            ..Default::default()
        },
    );
    // The view does not jump through the pole: it comes in front of it.
    let feet = r.scene().world_matrix(BODY).unwrap().w_axis.truncate();
    let pivot = feet + Vec3::Y * 1.4;
    let swapped = pose(&r).position;
    assert!(swapped.x < 0. && swapped.z < 3.85, "{swapped:?}");
    assert!(swapped.distance(pivot) < 3.85, "{swapped:?}");
    // And it goes back out on the other shoulder, rather than staying at the pole.
    tick(&mut r, 60);
    let left = pose(&r).position;
    assert!(left.distance(fresh_view(&r, -0.7)) < 0.01, "{left:?}");
    assert!(r.logs.is_empty(), "{:?}", r.logs);
}
#[test]
fn a_shoulder_change_past_a_pole_anywhere_between_the_shoulders_comes_in_front_of_it() {
    // The pole stands between yesterday's line of sight and today's, off the camera's own
    // path and on either side of where the camera's sphere first touches it: the line sweeps
    // across it all the same.
    for z in [3.8_f32, 3.85] {
        for x in [-0.4_f32, -0.3, -0.2, -0.1, 0., 0.1, 0.2, 0.4] {
            let mut p = fixture(CameraMode::ThirdPerson);
            rig(&mut p).shoulder = 0.7;
            p.scenes[0]
                .entities
                .push(cube("Poste", [x, 1.5, z], [0.1, 3., 0.1]));
            let mut r = runtime(&p);
            tick(&mut r, 30);
            let right = pose(&r).position;
            assert!(right.distance(fresh_view(&r, 0.7)) < 0.01, "{right:?}");
            r.advance(
                FIXED_DT,
                &InputFrame {
                    pressed: ["trocar_ombro".into()].into(),
                    ..Default::default()
                },
            );
            let feet = r.scene().world_matrix(BODY).unwrap().w_axis.truncate();
            let pivot = feet + Vec3::Y * 1.4;
            let swapped = pose(&r).position;
            let case = format!("poste em x = {x}, z = {z}: a câmera em {swapped:?}");
            assert!(swapped.x < 0. && swapped.z < z - 0.05 - 0.1, "{case}");
            assert!(swapped.distance(pivot) < z - 0.05, "{case}");
            tick(&mut r, 60);
            let left = pose(&r).position;
            assert!(
                left.distance(fresh_view(&r, -0.7)) < 0.01,
                "{case}: {left:?}"
            );
            assert!(r.logs.is_empty(), "{case}: {:?}", r.logs);
        }
    }
}
/// The camera's distance from its anchor this frame, and the free length a camera with no
/// history gets along the same line.
fn shown_and_fresh(r: &Runtime) -> (f32, f32) {
    let debug = r.camera_debug().unwrap();
    let options = QueryOptions {
        camera: true,
        exclude: [BODY.into()].into(),
        ..Default::default()
    };
    let delta = debug.desired - debug.anchor;
    let hit = r
        .physics_world()
        .unwrap()
        .cast(
            &CollisionShape::Sphere {
                radius: debug.radius,
            },
            debug.anchor,
            delta,
            &options,
        )
        .unwrap();
    let fresh = hit.map_or(delta.length(), |h| (h.distance - 0.001).max(0.));
    (debug.pose.position.distance(debug.anchor), fresh)
}
/// Plays `frames` with the look and movement `input` gives for each frame. With nothing
/// for the line to swing across, the camera only comes in as far as today's line needs
/// (`fresh`) and never closer than it was, so that every frame
/// `shown >= min(fresh, shown before) - tolerance`.
fn assert_no_extra_pull_in(
    r: &mut Runtime,
    frames: usize,
    tolerance: f32,
    case: &str,
    mut input: impl FnMut(usize) -> ([f32; 2], [f32; 2]),
) {
    let (mut before, _) = shown_and_fresh(r);
    for frame in 0..frames {
        let (look, movement) = input(frame);
        r.advance(
            FIXED_DT,
            &InputFrame {
                look,
                movement,
                ..Default::default()
            },
        );
        let (shown, fresh) = shown_and_fresh(r);
        assert!(
            shown >= fresh.min(before) - tolerance,
            "{case}, quadro {frame}: a câmera ficou a {shown:.3} m, antes {before:.3} m, e a \
             linha de hoje está livre até {fresh:.3} m"
        );
        assert!(
            r.logs.is_empty(),
            "{case}, quadro {frame}: {:?}; a câmera a {shown:.3} m, antes {before:.3} m, livre \
             até {fresh:.3} m, em {:?} com contato {:?}",
            r.logs,
            r.camera_debug().unwrap().pose.position,
            r.camera_debug().unwrap().contact
        );
        before = shown;
    }
}
fn solid(name: &str, position: [f32; 3], shape: CollisionShape) -> Entity {
    let mut e = Entity::new(name, None);
    e.transform.position = position;
    e.physics3d = Some(Collider3d {
        shape,
        ..Default::default()
    });
    e
}
#[test]
fn an_orbit_reaching_the_end_of_a_wall_beside_the_character_comes_in_only_as_far_as_the_wall() {
    // The wall runs along the character's side, `gap` metres from it, and ends 2.5 m behind.
    for (gap, rate) in [
        (0.45_f32, 5_f32),
        (0.32, 5.),
        (0.32, 2.),
        (0.45, -5.),
        (0.32, -2.),
    ] {
        let mut p = fixture(CameraMode::ThirdPerson);
        p.scenes[0]
            .entities
            .push(cube("Parede", [-gap - 0.2, 1.5, -3.75], [0.4, 3., 12.5]));
        let mut r = runtime(&p);
        let case = format!("parede a {gap} m, giro {rate}");
        assert_no_extra_pull_in(&mut r, 200, 0.01, &case, |_| ([rate, 0.], [0.; 2]));
    }
}
#[test]
fn an_orbit_into_a_round_object_comes_in_only_as_far_as_the_object() {
    for rate in [4_f32, -4.] {
        let mut p = fixture(CameraMode::ThirdPerson);
        p.scenes[0].entities.push(solid(
            "Bola",
            [0.9, 1.4, 2.8],
            CollisionShape::Sphere { radius: 1.3 },
        ));
        let mut r = runtime(&p);
        let case = format!("bola, giro {rate}");
        assert_no_extra_pull_in(&mut r, 300, 0.01, &case, |_| ([rate, 0.], [0.; 2]));
        let mut p = fixture(CameraMode::ThirdPerson);
        game_rig(&mut p);
        p.scenes[0].entities.push(solid(
            "Tambor",
            [1.2, 1., 3.5],
            CollisionShape::Capsule {
                height: 2.,
                radius: 0.7,
            },
        ));
        let mut r = runtime(&p);
        let case = format!("tambor, giro {rate}");
        assert_no_extra_pull_in(&mut r, 300, 0.01, &case, |_| ([rate, 0.], [0.; 2]));
    }
}
#[test]
fn a_camera_leaving_an_obstruction_starts_easing_out_on_the_first_clear_frame() {
    // Looking down from under a low ceiling, the character backs out from under it.
    for game in [false, true] {
        let mut p = fixture(CameraMode::ThirdPerson);
        if game {
            game_rig(&mut p);
        }
        p.scenes[0]
            .entities
            .push(cube("Teto", [0., 2.6, 0.], [6., 0.2, 6.]));
        let mut r = runtime(&p);
        r.advance(
            FIXED_DT,
            &InputFrame {
                look: [0., 450.],
                ..Default::default()
            },
        );
        tick(&mut r, 10);
        let (held, fresh) = shown_and_fresh(&r);
        assert!(held < 1.5 && (held - fresh).abs() < 0.01, "{held} {fresh}");
        let case = format!("teto, jogo {game}");
        assert_no_extra_pull_in(&mut r, 150, 0.002, &case, |_| ([0.; 2], [0., -1.]));
        let (shown, fresh) = shown_and_fresh(&r);
        assert!(
            shown > 3.9 && (shown - fresh).abs() < 0.01,
            "{case}: {shown} {fresh}"
        );
    }
    // An orbit past a tall box beside the line, at two speeds.
    for rate in [5_f32, 12., 25., -5., -12., -25.] {
        let mut p = fixture(CameraMode::ThirdPerson);
        game_rig(&mut p);
        p.scenes[0]
            .entities
            .push(cube("Caixa", [0.6, 1.5, 2.5], [1., 3., 1.]));
        let mut r = runtime(&p);
        let case = format!("caixa, giro {rate}");
        assert_no_extra_pull_in(&mut r, 400, 0.002, &case, |_| ([rate, 0.], [0.; 2]));
    }
}
#[test]
fn an_idle_camera_held_by_an_edge_stays_still() {
    // The character stands still, the camera looks down at it and a box edge stops the
    // camera's line. The pivot moves by a fraction of a millimetre on its own while idle.
    let look = InputFrame {
        look: [0., 450.],
        ..Default::default()
    };
    let p = fixture(CameraMode::ThirdPerson);
    let mut r = runtime(&p);
    r.advance(FIXED_DT, &look);
    tick(&mut r, 60);
    let debug = r.camera_debug().unwrap().clone();
    let line = (debug.desired - debug.anchor).normalize();
    // Height of the top edge of a face at z = 0.8 that the camera sphere just grazes.
    let face = 0.8_f32;
    assert!(
        line.y > 0.5 && line.z > 0.3 && line.x.abs() < 1e-4,
        "{line:?}"
    );
    let graze = debug.anchor.y + ((face - debug.anchor.z) * line.y - debug.radius) / line.z;
    for overlap in [0.00002_f32, 0.00005, 0.0001, 0.001] {
        let top = graze + overlap;
        let mut p = fixture(CameraMode::ThirdPerson);
        p.scenes[0]
            .entities
            .push(cube("Caixa", [0., top * 0.5, face + 1.5], [4., top, 3.]));
        let mut r = runtime(&p);
        r.advance(FIXED_DT, &look);
        tick(&mut r, 60);
        let (start, _) = shown_and_fresh(&r);
        let case = format!("borda {overlap} m acima do toque");
        assert!(
            start < 2.,
            "{case}: a borda não segura a câmera ({start} m)"
        );
        let mut lowest = f32::MAX;
        let mut highest = 0_f32;
        for frame in 0..600 {
            r.advance(FIXED_DT, &InputFrame::default());
            let (shown, fresh) = shown_and_fresh(&r);
            assert!(
                (shown - fresh).abs() < 0.01,
                "{case}, quadro {frame}: a câmera está a {shown:.4} m, a linha livre até \
                 {fresh:.4} m (começou a {start:.4} m)"
            );
            lowest = lowest.min(shown);
            highest = highest.max(shown);
        }
        assert!(highest - lowest < 0.01, "{case}: {lowest} a {highest}");
        assert!(r.logs.is_empty(), "{case}: {:?}", r.logs);
    }
}
/// Loose turned boxes of many sizes, a walk and orbit that change every half second, then the
/// person lets go: the camera ends where a camera placed now would be, and stays.
fn assert_settles_after_cluttered_courses(courses: usize) {
    let mut seed = 0x2545_f491_u32;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    for course in 0..courses {
        let mut p = fixture(CameraMode::ThirdPerson);
        if course % 2 == 1 {
            game_rig(&mut p);
        }
        for i in 0..14 {
            let (angle, reach) = (random() * std::f32::consts::TAU, 1.5 + random() * 6.);
            let size = [
                0.3 + random() * 2.5,
                0.3 + random() * 3.,
                0.3 + random() * 2.5,
            ];
            let mut block = cube(
                &format!("Caixa {i}"),
                [angle.cos() * reach, size[1] * 0.5, angle.sin() * reach],
                size,
            );
            block.transform.rotation = [0., random() * std::f32::consts::TAU, 0.];
            p.scenes[0].entities.push(block);
        }
        let mut r = runtime(&p);
        let mut input = ([0.; 2], [0.; 2]);
        for frame in 0..360 {
            if frame % 30 == 0 {
                input = (
                    [(random() - 0.5) * 40., (random() - 0.5) * 20.],
                    [random() * 2. - 1., random() * 2. - 1.],
                );
            }
            r.advance(
                FIXED_DT,
                &InputFrame {
                    look: input.0,
                    movement: input.1,
                    ..Default::default()
                },
            );
        }
        tick(&mut r, 120);
        let case = format!("percurso {course}");
        for frame in 0..60 {
            r.advance(FIXED_DT, &InputFrame::default());
            let (shown, fresh) = shown_and_fresh(&r);
            assert!(
                (shown - fresh).abs() < 0.01,
                "{case}, quadro {frame}: a câmera parada está a {shown:.3} m, a linha livre até \
                 {fresh:.3} m"
            );
        }
        // The character may report its own trouble among the boxes; the camera reports none.
        assert!(
            r.logs.iter().all(|l| !l.text.contains(CAMERA)),
            "{case}: {:?}",
            r.logs
        );
    }
}
/// Twenty-four courses, not fewer: a camera stuck where its path met an object (L42) goes
/// through the first thirteen unseen, and shows in the fourteenth and the twenty-third.
#[test]
fn after_running_through_a_cluttered_course_the_idle_camera_settles_on_the_fresh_view() {
    assert_settles_after_cluttered_courses(24);
}
#[test]
#[ignore = "heavy: the portable workflow runs it in release"]
fn heavy_after_forty_cluttered_courses_the_idle_camera_settles_on_the_fresh_view() {
    assert_settles_after_cluttered_courses(40);
}
#[test]
fn an_inactive_camera_fixes_on_its_object_and_a_rig_hiding_in_every_mode_hides_when_fixed() {
    let mut p = fixture(CameraMode::FirstPerson);
    let mut head = Entity::new("Cabeça", Some(Primitive::Sphere));
    head.id = "head".into();
    head.parent = Some(BODY.into());
    p.scenes[0].entities.push(head);
    let rig = p.scenes[0]
        .entity_mut(CAMERA)
        .unwrap()
        .camera_rig
        .as_mut()
        .unwrap();
    rig.hidden.push("head".into());
    rig.hide_first_person_only = false;
    let mut other = Entity::new("Outra", None);
    other.id = "other".into();
    other.camera = Some(Camera {
        active: false,
        ..Default::default()
    });
    other.camera_rig = Some(CameraRig {
        target: Some(BODY.into()),
        ..Default::default()
    });
    other.transform.position = [5., 4., 5.];
    p.scenes[0].entities.push(other);
    let mut r = runtime(&p);
    r.set_camera_mode("other", CameraMode::Fixed, 0.).unwrap();
    assert_eq!(
        r.scene().entity("other").unwrap().transform.position,
        [5., 4., 5.]
    );
    r.activate_camera("other", 0.).unwrap();
    tick(&mut r, 1);
    assert!(pose(&r).position.abs_diff_eq(Vec3::new(5., 4., 5.), 1e-4));
    // Hiding in every mode hides in the fixed view too, wherever it is.
    r.activate_camera(CAMERA, 0.).unwrap();
    r.set_camera_mode(CAMERA, CameraMode::ThirdPerson, 0.)
        .unwrap();
    tick(&mut r, 1);
    assert_eq!(pose(&r).hidden, ["head"]);
    r.set_camera_mode(CAMERA, CameraMode::Fixed, 0.).unwrap();
    tick(&mut r, 1);
    assert_eq!(pose(&r).hidden, ["head"]);
    assert!(r.logs.is_empty(), "{:?}", r.logs);
}
/// A head the first person hides, a child of the character as a game's model is, with its
/// centre just above the third person pivot.
fn with_head(p: &mut Project) {
    let mut head = Entity::new("Cabeça", Some(Primitive::Sphere));
    head.id = "head".into();
    head.parent = Some(BODY.into());
    head.transform.position = [0., 1.56, 0.];
    head.transform.scale = [0.3; 3];
    p.scenes[0].entities.push(head);
    rig(p).hidden.push("head".into());
}
#[test]
fn a_third_person_view_brought_up_to_the_character_hides_what_the_first_person_hides() {
    // E1: the character stands with its back `gap` metres from a wall and the camera comes in
    // to the wall: from 0.18 m, inside the head, to 0.5 m, the back of the head filling the
    // view, the model is hidden; from a metre away it shows.
    for (gap, close) in [(0.05_f32, true), (0.37, true), (1., false), (3., false)] {
        let mut p = fixture(CameraMode::ThirdPerson);
        game_rig(&mut p);
        with_head(&mut p);
        p.scenes[0]
            .entities
            .push(cube("Parede", [0., 2., 0.3 + gap + 0.25], [4., 4., 0.5]));
        let mut r = runtime(&p);
        tick(&mut r, 30);
        let (shown, fresh) = shown_and_fresh(&r);
        assert!(
            (shown - fresh).abs() < 0.01,
            "parede a {gap} m: {shown} {fresh}"
        );
        let hidden = pose(&r).hidden;
        let expected: &[&str] = if close { &["head"] } else { &[] };
        assert_eq!(
            hidden, expected,
            "parede a {gap} m: a câmera a {shown:.2} m do pivô"
        );
        assert!(r.logs.is_empty(), "{:?}", r.logs);
        // The first person hides the head wherever the third person stood.
        r.set_camera_mode(CAMERA, CameraMode::FirstPerson, 0.)
            .unwrap();
        tick(&mut r, 1);
        assert_eq!(pose(&r).hidden, ["head"], "parede a {gap} m");
    }
    // A rig hiding in every mode hides the head far from it too.
    let mut p = fixture(CameraMode::ThirdPerson);
    with_head(&mut p);
    rig(&mut p).hide_first_person_only = false;
    let mut r = runtime(&p);
    tick(&mut r, 5);
    assert!(shown_and_fresh(&r).0 > 3.9);
    assert_eq!(pose(&r).hidden, ["head"]);
}
#[test]
fn a_third_person_view_hovering_at_the_closeness_limit_does_not_flicker() {
    let mut p = fixture(CameraMode::ThirdPerson);
    with_head(&mut p);
    let rig = rig(&mut p);
    rig.min_distance = 0.05;
    // The zoom comes in and goes out at once.
    rig.obstruction_return = 0.;
    let mut r = runtime(&p);
    // Puts the camera `distance` metres away for a frame: whether it hides the head.
    let at = |r: &mut Runtime, distance: f32| {
        r.set_camera_setting(CAMERA, "distance", distance, 0.)
            .unwrap();
        r.advance(FIXED_DT, &InputFrame::default());
        let (shown, _) = shown_and_fresh(r);
        assert!((shown - distance).abs() < 0.01, "{shown} {distance}");
        assert!(r.logs.is_empty(), "{:?}", r.logs);
        !pose(r).hidden.is_empty()
    };
    // Moved away, the view shows the model again within a fraction of a second.
    let away = |r: &mut Runtime, distance: f32| {
        let frames: Vec<bool> = (0..15).map(|_| at(r, distance)).collect();
        frames[12..].iter().all(|hidden| !hidden)
    };
    assert!(at(&mut r, 0.2), "dentro da cabeça");
    assert!(away(&mut r, 1.5), "longe");
    // Hovering 2 cm either side of every distance between, coming in and going back out: the
    // model hides or shows at most once at each.
    let centres: Vec<f32> = (0..=14).map(|i| 0.3 + i as f32 * 0.05).collect();
    for centre in centres.iter().rev().chain(&centres) {
        let mut changes = 0;
        let mut last = None;
        for frame in 0..30 {
            let hidden = at(&mut r, centre + if frame % 2 == 0 { 0.02 } else { -0.02 });
            changes += usize::from(last.is_some_and(|l| l != hidden));
            last = Some(hidden);
        }
        assert!(
            changes <= 1,
            "perto de {centre:.2} m o modelo trocou {changes} vezes"
        );
    }
    assert!(away(&mut r, 2.), "afastada de novo");
    assert!(at(&mut r, 0.3), "perto de novo");
}
#[test]
fn a_larger_camera_protection_does_not_keep_the_model_hidden_once_the_camera_is_clear() {
    // E1: the protection radius keeps the camera off walls and says nothing about the model.
    // A camera that came up to the character at a wall shows the model again at the rig's
    // own distance once the wall is gone, as a camera placed there now does, and a zoom to
    // under a metre shows it too.
    for (radius, distance) in [(0.15_f32, 1.2_f32), (0.5, 1.2), (0.5, 0.9), (1., 2.)] {
        let start = |wall: bool| {
            let mut p = fixture(CameraMode::ThirdPerson);
            with_head(&mut p);
            let rig = rig(&mut p);
            rig.collision_radius = radius;
            rig.distance = distance;
            rig.min_distance = 0.4;
            rig.shoulder = 0.45;
            if wall {
                // 0.1 m behind the character's back.
                p.scenes[0].entities.push(cube(
                    "Parede",
                    [0., 2., 0.3 + 0.1 + 0.25],
                    [4., 4., 0.5],
                ));
            }
            let mut r = runtime(&p);
            tick(&mut r, 30);
            r
        };
        let case = format!("proteção de {radius} m, distância {distance} m");
        let mut fresh = start(false);
        let (open, free) = shown_and_fresh(&fresh);
        assert!((open - free).abs() < 0.01, "{case}: {open} {free}");
        assert!(pose(&fresh).hidden.is_empty(), "{case}: a {open:.2} m");
        let mut r = start(true);
        if radius < 1. {
            // The camera comes up into the head.
            assert_eq!(pose(&r).hidden, ["head"], "{case}, com a parede");
        }
        let wall = r
            .scene()
            .entities
            .iter()
            .find(|e| e.name == "Parede")
            .unwrap()
            .id
            .clone();
        r.set_component_enabled(&wall, ObjectComponent::Collider, false)
            .unwrap();
        tick(&mut r, 180);
        tick(&mut fresh, 180);
        let (shown, free) = shown_and_fresh(&r);
        assert!((shown - free).abs() < 0.01, "{case}: {shown} {free}");
        assert!((shown - open).abs() < 0.01, "{case}: {shown} {open}");
        assert!(
            pose(&r).hidden.is_empty(),
            "{case}: sem a parede, a câmera a {shown:.2} m ainda esconde o modelo"
        );
        assert!(pose(&fresh).hidden.is_empty(), "{case}");
        assert!(r.logs.is_empty(), "{case}: {:?}", r.logs);
    }
}
#[test]
fn a_fast_fall_past_rungs_right_behind_the_character_does_not_flicker_the_model() {
    // E1: the character falls fast past a ladder of thin rungs just behind its back. Each
    // rung cuts the view in to it for a frame, close enough to hide the model, and the next
    // frame eases it back out: the model hides once for the ladder and shows once after it,
    // rather than blinking at every rung.
    for (behind, every) in [(0.75_f32, 1_f32), (0.75, 2.), (0.7, 1.)] {
        let mut p = fixture(CameraMode::ThirdPerson);
        game_rig(&mut p);
        with_head(&mut p);
        place(&mut p, [0., 80., 0.], 0.);
        let mut y = 50.;
        while y < 75. {
            p.scenes[0]
                .entities
                .push(cube("Degrau", [0., y, behind], [3., 0.06, 0.06]));
            y += every;
        }
        let mut r = runtime(&p);
        r.add_character_velocity(BODY, Vec3::new(0., -25., 0.))
            .unwrap();
        let mut frames = String::new();
        let (mut changes, mut hid, mut last) = (0, false, false);
        for _ in 0..(2.5 / FIXED_DT) as usize {
            r.advance(FIXED_DT, &InputFrame::default());
            let hidden = !pose(&r).hidden.is_empty();
            changes += usize::from(hidden != last);
            hid |= hidden;
            last = hidden;
            let (shown, _) = shown_and_fresh(&r);
            frames += &format!(" {shown:.2}{}", if hidden { "H" } else { "" });
            assert!(r.logs.is_empty(), "{:?}", r.logs);
        }
        let case = format!("degraus a {behind} m, a cada {every} m:{frames}");
        assert!(r.character_state(BODY).unwrap().position.y < 45., "{case}");
        assert!(hid, "{case}");
        assert!(changes <= 2, "{case}: o modelo trocou {changes} vezes");
        assert!(!last, "{case}");
    }
}
#[test]
fn a_fast_fall_past_a_thin_bar_beyond_the_camera_keeps_the_camera_at_its_distance() {
    // E2: the character falls at over 30 m/s, and between two steps the camera's sphere
    // crosses a thin bar just beyond it, never between it and the character.
    let fall = |bar: Option<f32>| {
        let mut p = fixture(CameraMode::ThirdPerson);
        place(&mut p, [0., 40., 0.], 0.);
        if let Some(y) = bar {
            p.scenes[0]
                .entities
                .push(cube("Barra", [0., y, 4.07], [4., 0.06, 0.1]));
        }
        let mut r = runtime(&p);
        r.add_character_velocity(BODY, Vec3::new(0., -30., 0.))
            .unwrap();
        let mut frames = Vec::new();
        for _ in 0..40 {
            r.advance(FIXED_DT, &InputFrame::default());
            let speed = -r.character_state(BODY).unwrap().velocity.y;
            frames.push((pose(&r).position, shown_and_fresh(&r).0, speed));
            assert!(r.logs.is_empty(), "{:?}", r.logs);
        }
        frames
    };
    let free = fall(None);
    let (k, step) = free
        .windows(2)
        .enumerate()
        .find(|(_, w)| w[0].2 > 30. && w[0].0.y - w[1].0.y > 0.48)
        .map(|(k, w)| (k, w[0].0.y - w[1].0.y))
        .unwrap();
    assert!(free.iter().all(|f| (f.1 - 4.).abs() < 0.01));
    assert!(free[k].0.z > 3.99 && free[k].0.z < 4.01, "{:?}", free[k].0);
    // The bar, 6 cm thick, midway between the camera's heights at the two steps: 2 cm beyond
    // the eye, within the camera's sphere as it passes, and clear of it at both steps.
    let y = (free[k].0.y + free[k + 1].0.y) * 0.5;
    assert!(step * 0.5 - 0.03 > 0.17 + 0.01, "{step}");
    for (frame, (position, shown, _)) in fall(Some(y)).into_iter().enumerate() {
        assert!(
            shown > 3.99,
            "quadro {frame}: a câmera em {position:?} ficou a {shown:.3} m, com a barra a \
             {y:.2} m de altura além dela"
        );
    }
}
#[test]
fn an_orbit_onto_a_wall_of_two_pieces_comes_in_only_as_far_as_the_wall() {
    // E2: in one frame the view turns 40° onto a wall made of two pieces with one face: today's
    // line stops at the far piece, 4.4 m out, and the camera's path crosses the near one.
    let mut p = fixture(CameraMode::ThirdPerson);
    game_rig(&mut p);
    let turn = 40_f32.to_radians();
    let face = 4.4 * turn.cos() + 0.171;
    p.scenes[0]
        .entities
        .push(cube("Perto", [1.55, 1.5, face + 0.15], [2.1, 3., 0.3]));
    p.scenes[0]
        .entities
        .push(cube("Longe", [3.6, 1.5, face + 0.15], [2., 3., 0.3]));
    let mut r = runtime(&p);
    tick(&mut r, 10);
    let (before, _) = shown_and_fresh(&r);
    assert!((before - 6.5).abs() < 0.01, "{before}");
    r.advance(
        FIXED_DT,
        &InputFrame {
            look: [-40. / 0.12, 0.],
            ..Default::default()
        },
    );
    assert!(pose(&r).position.x > 2.5, "{:?}", pose(&r).position);
    for frame in 0..30 {
        let (shown, fresh) = shown_and_fresh(&r);
        assert!((fresh - 4.4).abs() < 0.02, "quadro {frame}: {fresh}");
        assert!(
            shown > fresh - 0.01,
            "quadro {frame}: a câmera a {shown:.3} m, a parede a {fresh:.3} m"
        );
        assert!(r.logs.is_empty(), "{:?}", r.logs);
        tick(&mut r, 1);
    }
}
