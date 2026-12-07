//! Scripts that move things in the middle of a step: characters, teleports, platforms, the
//! transforms of any object, queries and cameras.
use glam::{Mat4, Vec3};
use oxy_core::{
    animation::{Clip, Interpolation, Keyframe},
    character::*,
    document::*,
    movement_presets::*,
    physics3d::*,
    qa,
    runtime::{
        FIXED_DT, InputFrame, Runtime, SceneQuery, SceneQueryShape, TransformPart, TransformSpace,
    },
};

pub fn fixture() -> (Project, Id) {
    let mut p = Project::new("Scripts de movimento");
    p.scenes[0].kind = SceneKind::ThreeD;
    let scene = p.start_scene.clone();
    let id = create(
        &mut p,
        &scene,
        MovementPreset::FirstPerson,
        Vec3::new(0., 0.02, 0.),
    )
    .unwrap();
    let mut floor = Entity::new("Piso", Some(Primitive::Cube));
    floor.id = "floor".into();
    floor.transform.position = [0., -0.5, 0.];
    floor.physics3d = Some(Collider3d {
        shape: CollisionShape::Box {
            size: [50., 1., 50.],
        },
        ..Default::default()
    });
    p.scenes[0].entities.push(floor);
    (p, id)
}

pub fn ticks(r: &mut Runtime, n: usize) {
    for _ in 0..n {
        r.advance(FIXED_DT, &InputFrame::default());
    }
}

pub fn clean(r: &Runtime) {
    assert!(r.logs.is_empty(), "{:?}", r.logs);
}

#[test]
fn optional_presets_undo_redo_and_model_copy_keep_bindings_and_internal_links() {
    use oxy_core::{history::CommandHistory, texture_cache::TextureCache};
    let mut p = Project::new("Vazio");
    p.scenes[0].kind = SceneKind::ThreeD;
    assert!(p.scenes[0].entities.is_empty());
    p.input_bindings.insert("pular".into(), "J".into());
    let base = p.clone();
    let mut h = CommandHistory::new();
    let mut images = TextureCache::default();
    h.begin("Criar personagem", &p, &images);
    let scene = p.start_scene.clone();
    let id = create(&mut p, &scene, MovementPreset::ThirdPerson, Vec3::ZERO).unwrap();
    h.commit(&p, &mut images).unwrap();
    let after = p.clone();
    assert_eq!(p.input_bindings["pular"], "J");
    h.undo(&mut p, &mut images).unwrap();
    assert_eq!(p, base);
    h.redo(&mut p, &mut images).unwrap();
    assert_eq!(p, after);
    assert_eq!(h.undo_len(), 1);
    let camera = p.scenes[0]
        .entities
        .iter()
        .find(|e| e.camera_rig.is_some())
        .unwrap();
    assert!(camera.parent.is_none());
    assert_eq!(
        camera.camera_rig.as_ref().unwrap().target.as_ref(),
        Some(&id)
    );
    let camera_id = camera.id.clone();
    let asset = p.save_model(&scene, &id, "Personagem").unwrap();
    let copy = p.instantiate_model(&asset, &scene).unwrap();
    let descendants = p.scenes[0].descendants(&copy);
    // Saving a character hierarchy no longer silently saves a camera with it.
    assert!(
        descendants
            .iter()
            .all(|id| p.scenes[0].entity(id).unwrap().camera.is_none())
    );
    assert_eq!(
        p.scenes[0]
            .entity(&camera_id)
            .unwrap()
            .camera_rig
            .as_ref()
            .unwrap()
            .target
            .as_ref(),
        Some(&id)
    );
    // An explicit group containing both objects still serializes/remaps their link.
    let assembly =
        oxy_core::editing::group_selection(&mut p.scenes[0], &[id.clone(), camera_id.clone()])
            .unwrap();
    let asset = p
        .save_model(&scene, &assembly, "Montagem completa")
        .unwrap();
    let copy = p.instantiate_model(&asset, &scene).unwrap();
    let descendants = p.scenes[0].descendants(&copy);
    let rig = descendants
        .iter()
        .find_map(|id| p.scenes[0].entity(id).unwrap().camera_rig.as_ref())
        .unwrap();
    assert!(descendants.contains(rig.target.as_ref().unwrap()));
    assert_ne!(rig.target.as_ref(), Some(&id));
    assert!(rig.hidden.iter().all(|id| descendants.contains(id)));
    validate_project(&p).unwrap();
}

#[test]
fn independent_camera_presets_roundtrip_and_target_motion_is_applied_once() {
    for preset in [MovementPreset::FirstPerson, MovementPreset::ThirdPerson] {
        let mut p = Project::new("Alvo explícito");
        p.scenes[0].kind = SceneKind::ThreeD;
        let scene = p.start_scene.clone();
        let player = create(&mut p, &scene, preset, Vec3::new(4., 0.02, -3.)).unwrap();
        p.scenes[0].entity_mut(&player).unwrap().transform.position[0] += 7.;
        let camera = p.scenes[0]
            .entities
            .iter()
            .find(|e| e.camera.is_some())
            .unwrap();
        let id = camera.id.clone();
        let rig = camera.camera_rig.clone().unwrap();
        assert!(camera.parent.is_none());
        assert!(p.scenes[0].entity(&player).unwrap().camera.is_none());
        let bytes = serde_json::to_vec(&p).unwrap();
        let reopened = oxy_core::migration::read(&bytes).unwrap();
        assert_eq!(p, reopened);
        let mut r = Runtime::new(&reopened, &scene).unwrap();
        ticks(&mut r, 3);
        assert_eq!(r.active_camera(), Some(id.as_str()));
        r.set_camera_mode(&id, CameraMode::FirstPerson, 0.).unwrap();
        ticks(&mut r, 2);
        let pose = r.game_camera_pose().unwrap();
        assert!(
            (pose.position.x - 11.).abs() < 0.0001,
            "camera/parent counted twice: {pose:?}"
        );
        r.advance(
            oxy_core::runtime::FIXED_DT,
            &InputFrame {
                pressed: [rig.mode_action.clone()].into(),
                ..Default::default()
            },
        );
        assert_eq!(r.camera_mode(&id), Some(CameraMode::ThirdPerson));
        ticks(&mut r, 45);
        let before = r.game_camera_pose().unwrap().position;
        r.advance(
            oxy_core::runtime::FIXED_DT,
            &InputFrame {
                pressed: [rig.shoulder_action.clone()].into(),
                ..Default::default()
            },
        );
        ticks(&mut r, 45);
        assert!(
            (r.game_camera_pose().unwrap().position.x - before.x).abs() > 0.1,
            "shoulder did not change"
        );
        let yaw = r.character_state(&player).unwrap().look_yaw;
        r.advance(
            oxy_core::runtime::FIXED_DT,
            &InputFrame {
                look: [120., -20.],
                ..Default::default()
            },
        );
        assert_ne!(r.character_state(&player).unwrap().look_yaw, yaw);
        r.advance(
            oxy_core::runtime::FIXED_DT,
            &InputFrame {
                pressed: [rig.mode_action].into(),
                ..Default::default()
            },
        );
        assert_eq!(r.camera_mode(&id), Some(CameraMode::FirstPerson));
        r.stop();
        assert_eq!(serde_json::to_vec(&p).unwrap(), bytes);
        clean(&r);
    }
}

fn pressing(action: &str) -> InputFrame {
    InputFrame {
        pressed: [action.into()].into(),
        ..Default::default()
    }
}

fn said(r: &Runtime, text: &str) -> bool {
    r.logs.iter().any(|line| line.text.ends_with(text))
}
fn attribute(r: &Runtime, id: &str, name: &str) -> Value {
    r.scene().entity(id).unwrap().attributes[name].clone()
}

#[test]
fn published_projects_have_camera_roots_and_explicit_targets() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut rigs = 0;
    for path in ["parkour", "validacao"] {
        let p = oxy_core::persistence::load_project(&root.join(path)).unwrap();
        for scene in &p.scenes {
            for e in &scene.entities {
                if let Some(rig) = &e.camera_rig {
                    rigs += 1;
                    assert!(
                        e.camera.is_some() && e.character3d.is_none() && e.parent.is_none(),
                        "{path}"
                    );
                    let target = rig.target.as_deref().and_then(|id| scene.entity(id));
                    assert!(target.is_some_and(|e| e.character3d.is_some()), "{path}");
                }
            }
        }
    }
    assert!(rigs > 0);
}

#[test]
fn script_intent_is_renewed_per_step_and_native_velocity_is_equivalent() {
    let (mut p, id) = fixture();
    let e = p.scenes[0].entity_mut(&id).unwrap();
    e.character3d.as_mut().unwrap().automatic_input = false;
    let mut moving = p.clone();
    qa::on(
        moving.scenes[0].entity_mut(&id).unwrap(),
        "on_step",
        "self.character:move(vector.create(1, 0, 0))",
    );
    let mut r = qa::runtime(&moving);
    ticks(&mut r, 20);
    assert!(r.character_state(&id).unwrap().position.x > 0.5);
    r.scene_mut().entity_mut(&id).unwrap().scripts.clear();
    ticks(&mut r, 60);
    assert!(r.character_state(&id).unwrap().velocity.x.abs() < 0.01);
    clean(&r);
    let mut pushed = p.clone();
    qa::on(
        pushed.scenes[0].entity_mut(&id).unwrap(),
        "on_start",
        "self.character:add_velocity(vector.create(3, 7, 1))",
    );
    let mut scripted = qa::runtime(&pushed);
    let mut native = Runtime::new(&p, &p.start_scene).unwrap();
    native
        .add_character_velocity(&id, Vec3::new(3., 7., 1.))
        .unwrap();
    ticks(&mut scripted, 20);
    ticks(&mut native, 20);
    let at = native.character_state(&id).unwrap().position;
    assert!(at.x > 0.5, "{at}");
    assert!(
        scripted
            .character_state(&id)
            .unwrap()
            .position
            .abs_diff_eq(at, 1e-6)
    );
    clean(&scripted);
    clean(&native);
}

#[test]
fn a_landing_passed_to_a_timer_keeps_its_values_and_attribute_reads_remain_live() {
    let (mut p, id) = fixture();
    let e = p.scenes[0].entity_mut(&id).unwrap();
    e.transform.position[1] = 4.;
    for name in ["Impacto", "Cópia"] {
        e.attributes.insert(name.into(), Value::Vector3([0.; 3]));
    }
    qa::luau(
        e,
        r#"local M = {}
function M.on_character(self, event)
    if event.kind == "land" then
        self:after(0.1, M.anotar, event.velocity)
    end
end
function M.anotar(self, velocidade)
    self.attr.Impacto = velocidade
    self.attr["Cópia"] = self.attr.Impacto
end
return M
"#,
    );
    let mut r = qa::runtime(&p);
    let mut landed = false;
    for _ in 0..90 {
        ticks(&mut r, 1);
        if r.movement_records()
            .iter()
            .any(|e| matches!(e.event, MovementEvent::Landed { .. }))
        {
            landed = true;
            break;
        }
    }
    assert!(landed);
    r.request_jump(&id).unwrap();
    ticks(&mut r, 8);
    assert!(attribute(&r, &id, "Impacto").vector3().unwrap().y < -10.);
    assert_eq!(attribute(&r, &id, "Impacto"), attribute(&r, &id, "Cópia"));
    assert!(r.character_state(&id).unwrap().velocity.y > 0.);
    clean(&r);
}

/// A sensor box named `name` at `x` (3 m tall and deep), `width` across X, which runs `source`.
fn area(name: &str, x: f32, width: f32, source: &str) -> Entity {
    let mut area = Entity::new(name, None);
    area.transform.position = [x, 1., 0.];
    area.physics3d = Some(Collider3d {
        shape: CollisionShape::Box {
            size: [width, 3., 3.],
        },
        sensor: true,
        ..Default::default()
    });
    qa::luau(&mut area, source);
    area
}

#[test]
fn a_teleport_cancels_the_old_sensor_exit_but_not_the_call_that_made_it() {
    let (mut p, id) = fixture();
    let source = r#"local M = {}
function M.on_area_enter(self, other)
    other.character:teleport(vector.create(10, 0.02, 0))
    print("teleporte concluído")
end
function M.on_area_exit(self)
    print("trajetória antiga")
end
return M
"#;
    p.scenes[0]
        .entities
        .push(area("Reinício fino", -1., 0.02, source));
    validate_project(&p).unwrap();
    let mut r = qa::runtime(&p);
    r.set_character_velocity(&id, Vec3::new(-120., 0., 0.))
        .unwrap();
    ticks(&mut r, 1);
    assert!(r.character_state(&id).unwrap().position.x > 9.9);
    assert_eq!(r.logs.len(), 1, "{:?}", r.logs);
    assert!(said(&r, "teleporte concluído"), "{:?}", r.logs);
}

/// A trigger that hides a tile, waits and shows it again.
const TILE: &str = r#"local M = {}
function M.on_area_enter(self)
    self:after(0.45, M.esconder)
end
function M.esconder(self)
    print("ladrilho escondido")
    self:after(3, M.mostrar)
end
function M.mostrar(self)
    print("ladrilho de volta")
end
return M
"#;

#[test]
fn a_teleport_lets_the_timers_already_running_go_on() {
    // The character starts in a trigger that hides a tile, waits and shows it again, and its
    // own landing waits too; it is teleported away while both wait.
    let (mut p, id) = fixture();
    p.scenes[0].entities.push(area("Gatilho", 0., 2., TILE));
    let e = p.scenes[0].entity_mut(&id).unwrap();
    e.transform.position[1] = 0.5;
    qa::luau(
        e,
        r#"local M = {}
function M.on_character(self, event)
    if event.kind == "land" then
        self:after(1, M.depois)
    end
end
function M.depois(self)
    print("depois do pouso")
end
return M
"#,
    );
    validate_project(&p).unwrap();
    let mut r = qa::runtime(&p);
    ticks(&mut r, 30);
    assert!(said(&r, "ladrilho escondido"), "{:?}", r.logs);
    assert!(!said(&r, "depois do pouso"), "{:?}", r.logs);
    r.teleport_character(&id, Vec3::new(20., 0.02, 0.), TeleportOptions::default())
        .unwrap();
    // The timer of the landing at the start ends before the one of the landing after the
    // teleport could.
    ticks(&mut r, 54);
    assert!(said(&r, "depois do pouso"), "{:?}", r.logs);
    ticks(&mut r, 180);
    assert!(said(&r, "ladrilho de volta"), "{:?}", r.logs);

    // The same with the teleport made by a script: a fall zone further on, which the character
    // runs into while the trigger waits to show the tile again.
    let (mut p, id) = fixture();
    let zone = r#"local M = {}
function M.on_area_enter(self, other)
    other.character:teleport(vector.create(20, 0.02, 0))
end
return M
"#;
    p.scenes[0].entities.extend([
        area("Gatilho", 0., 2., TILE),
        area("Zona de queda", -1.5, 0.5, zone),
    ]);
    validate_project(&p).unwrap();
    let mut r = qa::runtime(&p);
    ticks(&mut r, 36);
    assert!(said(&r, "ladrilho escondido"), "{:?}", r.logs);
    r.set_character_velocity(&id, Vec3::new(-12., 0., 0.))
        .unwrap();
    ticks(&mut r, 30);
    assert!(
        r.character_state(&id).unwrap().position.x > 19.,
        "teleported"
    );
    ticks(&mut r, 240);
    assert!(said(&r, "ladrilho de volta"), "{:?}", r.logs);
    assert_eq!(r.logs.len(), 2, "{:?}", r.logs);
    // The API says what a teleport does drop.
    let teleport = oxy_core::script::registry::find("Character:teleport").unwrap();
    assert!(
        teleport
            .doc
            .contains("Os eventos do lugar de antes que ainda não rodaram neste passo"),
        "{}",
        teleport.doc
    );
}

#[test]
fn a_teleport_drops_what_the_abandoned_path_crossed_in_the_same_step() {
    // In one step the character crosses a fall zone and, past it, a marker; the zone teleports
    // it and waits. The marker's entry belongs to the path left behind and never runs; the
    // zone's own call goes on, and so does its timer.
    let (mut p, id) = fixture();
    let zone = r#"local M = {}
function M.on_area_enter(self, other)
    other.character:teleport(vector.create(10, 0.02, 0))
    print("teleporte concluído")
    self:after(0.5, M.depois)
end
function M.depois(self)
    print("depois da espera")
end
return M
"#;
    let marker = r#"local M = {}
function M.on_area_enter(self)
    print("trajeto abandonado")
end
return M
"#;
    p.scenes[0].entities.extend([
        area("Zona de queda", -1., 0.02, zone),
        area("Marco", -1.5, 0.3, marker),
    ]);
    validate_project(&p).unwrap();
    let mut r = qa::runtime(&p);
    r.set_character_velocity(&id, Vec3::new(-120., 0., 0.))
        .unwrap();
    ticks(&mut r, 1);
    assert!(r.character_state(&id).unwrap().position.x > 9.9);
    ticks(&mut r, 60);
    assert!(said(&r, "teleporte concluído"), "{:?}", r.logs);
    assert!(said(&r, "depois da espera"), "{:?}", r.logs);
    assert!(!said(&r, "trajeto abandonado"), "{:?}", r.logs);
    assert_eq!(r.logs.len(), 2, "{:?}", r.logs);
}

#[test]
fn an_input_reaches_every_object_even_a_character_without_automatic_actions() {
    // The game has one input in this version: a character that obeys only its scripts hears the
    // action too, as any other object.
    let hears = |entity: &mut Entity, text: &str| {
        let body =
            format!("if action == \"acenar\" and phase == \"pressed\" then print(\"{text}\") end");
        qa::on(entity, "on_input", &body);
    };
    let (mut p, id) = fixture();
    p.input_bindings.insert("acenar".into(), "K".into());
    let e = p.scenes[0].entity_mut(&id).unwrap();
    e.character3d.as_mut().unwrap().automatic_input = false;
    hears(e, "o personagem ouviu");
    let mut sign = Entity::new("Placa", None);
    hears(&mut sign, "a placa ouviu");
    p.scenes[0].entities.push(sign);
    validate_project(&p).unwrap();
    let mut r = qa::runtime(&p);
    let wave = std::collections::BTreeSet::from(["acenar".to_string()]);
    let frame = InputFrame {
        pressed: wave.clone(),
        held: wave,
        ..Default::default()
    };
    r.advance(FIXED_DT, &frame);
    assert!(
        said(&r, "o personagem ouviu") && said(&r, "a placa ouviu"),
        "{:?}",
        r.logs
    );
}

#[test]
fn a_script_ray_matches_the_native_query_and_space_has_real_contact() {
    let (mut p, id) = fixture();
    let e = p.scenes[0].entity_mut(&id).unwrap();
    e.attributes.insert("Ponto".into(), Value::Vector3([0.; 3]));
    qa::on(
        e,
        "on_start",
        "local hit = physics.raycast(vector.create(4, 5, 0), vector.create(0, -1, 0), 10)\n\
         self.attr.Ponto = hit.point + vector.create(0, 0, 0)",
    );
    let mut r = qa::runtime(&p);
    let mut request = SceneQuery {
        shape: SceneQueryShape::Ray,
        origin: Vec3::new(4., 5., 0.),
        direction: -Vec3::Y,
        distance: 10.,
        include_sensors: false,
        exclude: Some(id.clone()),
        category: 1,
        mask: u32::MAX,
    };
    let hit = r.query_scene(&request).unwrap().unwrap();
    assert_eq!(hit.object, "floor");
    assert!(hit.normal.abs_diff_eq(Vec3::Y, 1e-6));
    assert_eq!(attribute(&r, &id, "Ponto").vector3().unwrap(), hit.point);
    request.shape = SceneQueryShape::Space {
        height: 1.8,
        radius: 0.3,
    };
    request.origin = Vec3::new(4., 0.8, 0.);
    let hit = r.query_scene(&request).unwrap().unwrap();
    assert!(hit.point.y.abs() < 1e-5);
    assert!(hit.normal.abs_diff_eq(Vec3::Y, 1e-5));
    assert!(hit.distance < 0.);
    r.scene_mut()
        .entity_mut("floor")
        .unwrap()
        .physics3d
        .as_mut()
        .unwrap()
        .enabled = false;
    assert!(r.query_scene(&request).unwrap().is_none());
    for _ in 0..252 {
        r.query_scene(&request).unwrap();
    }
    assert!(r.query_scene(&request).is_err());
    ticks(&mut r, 1);
    assert!(r.query_scene(&request).is_ok());
    clean(&r);
}

#[test]
fn a_query_right_after_a_script_turns_a_collider_off_does_not_hit_it() {
    let (mut p, id) = fixture();
    p.input_bindings.insert("consultar".into(), "Q".into());
    // In one call: a ray at the floor, the floor off, the ray again, the floor on, the ray once
    // more.
    let e = p.scenes[0].entity_mut(&id).unwrap();
    for attribute in ["Antes", "Desligado", "Religado"] {
        e.attributes.insert(attribute.into(), Value::Bool(false));
    }
    qa::on(
        e,
        "on_input",
        r#"local piso = scene.get("Piso").collider
local function acerta()
    local hit = physics.raycast(vector.create(4, 5, 0), vector.create(0, -1, 0), 10)
    return hit ~= nil
end
self.attr.Antes = acerta()
piso.enabled = false
self.attr.Desligado = acerta()
piso.enabled = true
self.attr.Religado = acerta()"#,
    );
    validate_project(&p).unwrap();
    let mut r = qa::runtime(&p);
    ticks(&mut r, 10);
    assert!(r.physics_world().is_some());
    r.advance(FIXED_DT, &pressing("consultar"));
    assert_eq!(
        ["Antes", "Desligado", "Religado"].map(|name| attribute(&r, &id, name)),
        [Value::Bool(true), Value::Bool(false), Value::Bool(true)]
    );
    assert!(r.character_state(&id).unwrap().grounded);
    clean(&r);
}

/// Peça, under a group with transform `group`, as one write moves it: the group's world matrix
/// and Peça's transform before and after, or why it was refused. What objects have a property
/// for in scripts (all but a turn or a scale in the world), a script also writes, and it ends
/// alike.
fn moved(
    group: &Transform,
    piece: &Transform,
    part: TransformPart,
    add: bool,
    space: TransformSpace,
    value: [f32; 3],
) -> Result<(Mat4, Transform, Transform), String> {
    let mut p = Project::new("Transformações");
    p.scenes[0].kind = SceneKind::ThreeD;
    let mut parent = Entity::new("Grupo", None);
    parent.transform = group.clone();
    let mut child = Entity::new("Peça", Some(Primitive::Cube));
    child.parent = Some(parent.id.clone());
    child.transform = piece.clone();
    let id = child.id.clone();
    p.scenes[0].entities = vec![parent, child];
    validate_project(&p).unwrap();
    let at = |r: &Runtime| r.scene().entity(&id).unwrap().transform.clone();
    let mut r = Runtime::new(&p, &p.start_scene).unwrap();
    let result = r
        .write_transform(&id, part, space, value.into(), add, false)
        .map(|()| at(&r));
    if result.is_err() {
        assert_eq!(at(&r), *piece);
    }
    let property = match (part, space) {
        (TransformPart::Position, TransformSpace::Local) => "position",
        (TransformPart::Position, TransformSpace::World) => "world_position",
        (TransformPart::Rotation, TransformSpace::Local) => "rotation",
        (TransformPart::Scale, TransformSpace::Local) => "scale",
        _ => return result.map(|after| (group.matrix(), piece.clone(), after)),
    };
    // Adding to the world position reads it first, which a piece its group shears refuses.
    if add && space == TransformSpace::World && world_pose(group.matrix() * piece.matrix()).is_err()
    {
        return result.map(|after| (group.matrix(), piece.clone(), after));
    }
    let write = match (add, part) {
        (false, _) => "=",
        (true, TransformPart::Scale) => "*=",
        (true, _) => "+=",
    };
    let [x, y, z] = value;
    qa::on(
        &mut p.scenes[0].entities[0],
        "on_start",
        &format!("self:get_child(\"Peça\").{property} {write} vector.create({x}, {y}, {z})"),
    );
    let r = qa::runtime(&p);
    match &result {
        Ok(after) => {
            clean(&r);
            let written = at(&r);
            let parts = |t: &Transform| [t.position, t.rotation, t.scale, t.pivot].map(Vec3::from);
            assert!(
                parts(&written)
                    .iter()
                    .zip(parts(after))
                    .all(|(a, b)| a.abs_diff_eq(b, 1e-5)),
                "{property} {write}: {written:?} != {after:?}"
            );
        }
        Err(error) => {
            assert_eq!(r.logs.len(), 1, "{:?}", r.logs);
            assert!(r.logs[0].text.contains(error.as_str()), "{:?}", r.logs);
            assert_eq!(at(&r), *piece);
        }
    }
    result.map(|after| (group.matrix(), piece.clone(), after))
}

#[test]
fn transform_write_sets_and_adds_each_part_in_the_world_and_under_the_parent() {
    use TransformPart::{Position, Rotation, Scale};
    use TransformSpace::{Local, World};
    use glam::{EulerRot, Quat};
    let degrees = |v: [f32; 3]| v.map(f32::to_radians);
    let piece = Transform {
        position: [1., 0.5, -1.],
        rotation: degrees([0., 20., 0.]),
        scale: [1., 1.5, 1.],
        pivot: [0., 0.25, 0.],
    };
    let turned = Transform {
        position: [1., 2., 3.],
        rotation: degrees([30., 90., 0.]),
        scale: [2.; 3],
        ..Default::default()
    };
    let stretched = Transform {
        position: [0., 1., 0.],
        scale: [2., 1., 0.5],
        ..Default::default()
    };
    // Where the pivot is in the world, and the world rotation.
    let pivot = |parent: Mat4, t: &Transform| parent.transform_point3(Vec3::from(t.position));
    let rotation = |parent: Mat4, t: &Transform| world_pose(parent * t.matrix()).unwrap().1;
    let near = |a: Quat, b: Quat| a.dot(b).abs() > 1. - 1e-6;
    let turn = Quat::from_euler(
        EulerRot::XYZ,
        10f32.to_radians(),
        30f32.to_radians(),
        -20f32.to_radians(),
    );
    for group in [&Transform::default(), &turned, &stretched] {
        for space in [Local, World] {
            for add in [false, true] {
                let case = format!("{space:?}, add {add}");
                let v = [0.5, -2., 3.];
                let (parent, before, after) =
                    moved(group, &piece, Position, add, space, v).unwrap();
                assert_eq!(
                    (after.rotation, after.scale),
                    (before.rotation, before.scale)
                );
                let expected = match (space, add) {
                    (_, false) => Vec3::from(v),
                    (Local, true) => Vec3::from(before.position) + Vec3::from(v),
                    (World, true) => pivot(parent, &before) + Vec3::from(v),
                };
                let found = if space == Local {
                    Vec3::from(after.position)
                } else {
                    pivot(parent, &after)
                };
                assert!(found.abs_diff_eq(expected, 1e-4), "{case}: {found}");

                let v = [10., 30., -20.];
                let result = moved(group, &piece, Rotation, add, space, v);
                if space == Local {
                    let (_, before, after) = result.unwrap();
                    assert_eq!(
                        (after.position, after.scale),
                        (before.position, before.scale)
                    );
                    let expected: [f32; 3] = if add {
                        std::array::from_fn(|i| before.rotation[i] + degrees(v)[i])
                    } else {
                        degrees(v)
                    };
                    assert_eq!(after.rotation, expected);
                } else if group == &stretched {
                    // Turned under a group scaled unevenly, Peça would shear.
                    let error = result.unwrap_err();
                    assert!(
                        error.contains("Peça não pode girar no espaço Mundo")
                            && error.contains("escala não uniforme"),
                        "{error}"
                    );
                } else {
                    let (parent, before, after) = result.unwrap();
                    assert_eq!(
                        (after.position, after.scale),
                        (before.position, before.scale)
                    );
                    let expected = if add {
                        turn * rotation(parent, &before)
                    } else {
                        turn
                    };
                    assert!(
                        near(rotation(parent, &after), expected),
                        "{case}: {after:?}"
                    );
                }

                let v = [2., 0.5, 3.];
                let result = moved(group, &piece, Scale, add, space, v);
                if space == World {
                    let error = result.unwrap_err();
                    assert!(error.contains("A escala de Peça só muda no espaço Local"));
                    continue;
                }
                let (_, before, after) = result.unwrap();
                assert_eq!(
                    (after.position, after.rotation),
                    (before.position, before.rotation)
                );
                let expected = if add {
                    Vec3::from(before.scale) * Vec3::from(v)
                } else {
                    Vec3::from(v)
                };
                assert_eq!(Vec3::from(after.scale), expected);
            }
        }
    }
    // A turn that keeps the axes on the axes is fine under the stretched group.
    let (parent, _, after) =
        moved(&stretched, &piece, Rotation, false, World, [0., 90., 0.]).unwrap();
    assert!(near(
        rotation(parent, &after),
        Quat::from_rotation_y(90f32.to_radians())
    ));
    let error = moved(&turned, &piece, Scale, true, Local, [1., 0., 1.]).unwrap_err();
    assert!(
        error.contains("A escala de Peça chegaria a zero"),
        "{error}"
    );
}

#[test]
fn a_mirrored_object_or_group_turns_in_the_world_like_any_other() {
    use TransformPart::Rotation;
    use TransformSpace::World;
    use glam::{EulerRot, Mat3, Quat};
    let degrees = |v: [f32; 3]| v.map(f32::to_radians);
    let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
    // The object's axes lie on the rotation's, whichever of them a mirror reverses.
    let aligned = |world: Mat4, rotation: Quat| {
        let axes = Mat3::from_quat(rotation).transpose() * Mat3::from_mat4(world);
        let size = axes.to_cols_array().map(f32::abs);
        let largest = size.iter().copied().fold(0., f32::max);
        [1, 2, 3, 5, 6, 7]
            .iter()
            .all(|&i| size[i] <= 1e-4 * largest)
    };
    let v = [10., 30., -20.];
    let [x, y, z] = degrees(v);
    let wanted = Quat::from_euler(EulerRot::XYZ, x, y, z);
    // A root mirrored on any axis: the mirror stays in the scale and the angles are the ones
    // Local writes.
    for scale in [[1., -1., 1.], [1., 1., -1.], [-1., 1., 1.]] {
        let mut p = Project::new("Espelho");
        p.scenes[0].kind = SceneKind::ThreeD;
        let mut mirror = Entity::new("Espelho", Some(Primitive::Cube));
        mirror.transform.rotation = degrees([0., 20., 0.]);
        mirror.transform.scale = scale;
        let id = mirror.id.clone();
        p.scenes[0].entities.push(mirror);
        let mut r = Runtime::new(&p, &p.start_scene).unwrap();
        for (turn, add) in [(v, false), ([0., 30., 0.], true)] {
            r.write_transform(&id, Rotation, World, turn.into(), add, false)
                .unwrap();
        }
        clean(&r);
        let after = r.scene().entity(&id).unwrap().transform.clone();
        let expected = Quat::from_rotation_y(30f32.to_radians()) * wanted;
        assert!(
            after.quaternion().dot(expected).abs() > 1. - 1e-6,
            "{after:?}"
        );
        assert!(aligned(after.matrix(), expected), "{scale:?}");
        assert_eq!(after.scale, scale);
        let piece = Transform {
            rotation: degrees([0., 20., 0.]),
            scale,
            ..Default::default()
        };
        let root = Transform::default();
        let (_, _, after) = moved(&root, &piece, Rotation, false, World, v).unwrap();
        assert!(close(after.rotation, degrees(v)), "{scale:?}: {after:?}");
        let (_, _, after) = moved(&root, &piece, Rotation, true, World, [0., 30., 0.]).unwrap();
        assert!(
            close(after.rotation, degrees([0., 50., 0.])),
            "{scale:?}: {after:?}"
        );
    }
    // Under a mirrored group, it reaches the rotation the world reads back.
    let piece = Transform {
        position: [1., 0.5, -1.],
        rotation: degrees([0., 20., 0.]),
        scale: [1., 1.5, 1.],
        pivot: [0., 0.25, 0.],
    };
    for scale in [[1., -1., 1.], [2., 2., -2.]] {
        let group = Transform {
            position: [1., 2., 3.],
            rotation: degrees([30., 40., 10.]),
            scale,
            ..Default::default()
        };
        for add in [false, true] {
            let (parent, before, after) = moved(&group, &piece, Rotation, add, World, v)
                .unwrap_or_else(|error| panic!("{scale:?} add {add}: {error}"));
            let read = |t: &Transform| world_pose(parent * t.matrix()).unwrap().1;
            let expected = if add { wanted * read(&before) } else { wanted };
            assert!(
                aligned(parent * after.matrix(), expected),
                "{scale:?} add {add}"
            );
            assert!(
                read(&after).dot(expected).abs() > 1. - 1e-5,
                "{scale:?} add {add}: {after:?}"
            );
            assert_eq!(
                (after.position, after.scale),
                (before.position, before.scale)
            );
        }
    }
}

#[test]
fn an_object_with_a_pivot_reads_and_writes_the_same_world_position() {
    let mut p = Project::new("Porta");
    p.scenes[0].kind = SceneKind::ThreeD;
    let mut group = Entity::new("Grupo", None);
    group.transform = Transform {
        position: [1., 2., 3.],
        rotation: [0.3, 0.5, 0.],
        scale: [2.; 3],
        ..Default::default()
    };
    let mut door = Entity::new("Porta", Some(Primitive::Cube));
    door.transform = Transform {
        position: [5., 0., 0.],
        rotation: [0., 0.4, 0.2],
        scale: [1., 2., 1.],
        pivot: [0., 1., 0.],
    };
    let mut hatch = door.clone();
    hatch.id = "alcapao".into();
    hatch.name = "Alçapão".into();
    hatch.parent = Some(group.id.clone());
    // Each one keeps where it reads itself in both spaces, then goes where it read.
    for e in [&mut door, &mut hatch] {
        for space in ["Mundo", "Local"] {
            e.attributes.insert(space.into(), Value::Vector3([0.; 3]));
        }
        qa::on(
            e,
            "on_start",
            "self.attr.Mundo = self.world_position\n\
             self.attr.Local = self.position\n\
             self.world_position = self.world_position",
        );
    }
    let parent = group.transform.matrix();
    let (door_id, hatch_id) = (door.id.clone(), hatch.id.clone());
    p.scenes[0].entities = vec![group, door, hatch];
    validate_project(&p).unwrap();
    let r = qa::runtime(&p);
    clean(&r);
    let read = |id: &str, space: &str| attribute(&r, id, space).vector3().unwrap();
    // At the root, the world's axes and the parent's are the same.
    assert!(read(&door_id, "Mundo").abs_diff_eq(Vec3::new(5., 0., 0.), 1e-5));
    assert!(read(&door_id, "Local").abs_diff_eq(Vec3::new(5., 0., 0.), 1e-5));
    let pivot = parent.transform_point3(Vec3::new(5., 0., 0.));
    assert!(
        read(&hatch_id, "Mundo").abs_diff_eq(pivot, 1e-4),
        "{}",
        read(&hatch_id, "Mundo")
    );
    for id in [&door_id, &hatch_id] {
        let position = Vec3::from(r.scene().entity(id).unwrap().transform.position);
        assert!(
            position.abs_diff_eq(Vec3::new(5., 0., 0.), 1e-4),
            "{position}"
        );
    }
}

#[test]
fn a_turn_every_step_stays_on_its_axis_and_the_engines_own_wraps_past_a_full_turn() {
    let mut p = Project::new("Hélice");
    p.scenes[0].kind = SceneKind::ThreeD;
    let mut fan = Entity::new("Hélice", Some(Primitive::Cube));
    let id = fan.id.clone();
    qa::on(
        &mut fan,
        "on_step",
        "self.rotation += vector.create(0, 7, 0)",
    );
    p.scenes[0].entities.push(fan);
    let turned = |r: &Runtime| {
        let [x, y, z] = r.scene().entity(&id).unwrap().transform.rotation;
        assert_eq!([x, z], [0., 0.]);
        y
    };
    // A script sets the angle it added up.
    let mut r = qa::runtime(&p);
    ticks(&mut r, 60);
    let y = turned(&r);
    assert!((y - 420f32.to_radians()).abs() < 1e-4, "{}", y.to_degrees());
    clean(&r);
    // Added by the engine, 420° comes back as 60°.
    p.scenes[0].entities[0].scripts.clear();
    let mut r = Runtime::new(&p, &p.start_scene).unwrap();
    let (part, space) = (TransformPart::Rotation, TransformSpace::Local);
    for _ in 0..60 {
        r.write_transform(&id, part, space, Vec3::Y * 7., true, false)
            .unwrap();
        ticks(&mut r, 1);
    }
    let y = turned(&r);
    assert!((y - 60f32.to_radians()).abs() < 1e-4, "{}", y.to_degrees());
    clean(&r);
}

/// `clip`, played from the scene start, takes `entity` to each height `y` at its `time`.
fn lifted_by(entity: &mut Entity, clip: Clip, heights: &[(f32, f32)]) {
    let mut clip = Clip {
        play_on_start: true,
        ..clip
    };
    for &(time, y) in heights {
        let mut transform = entity.transform.clone();
        transform.position[1] = y;
        clip.insert_key(
            &entity.id,
            Keyframe {
                time,
                transform,
                interpolation: Interpolation::Linear,
            },
        );
    }
    entity.clips.push(clip);
}

#[test]
fn a_write_refuses_a_character_and_what_a_playing_clip_poses() {
    let (mut p, player) = fixture();
    p.input_bindings.insert("mexer".into(), "M".into());
    p.input_bindings.insert("parar".into(), "P".into());
    let mut fan = Entity::new("Hélice", Some(Primitive::Cube));
    fan.transform.position = [5., 3., 0.];
    let clip = Clip {
        duration: 1.,
        looping: true,
        ..Clip::new("Sobe e desce")
    };
    lifted_by(&mut fan, clip, &[(0., 3.), (0.5, 4.), (1., 3.)]);
    let fan_id = fan.id.clone();
    let controller = |name: &str, action: &str, body: &str| {
        let mut e = Entity::new(name, None);
        let body = format!("if action == \"{action}\" then\n{body}\nend");
        qa::on(&mut e, "on_input", &body);
        e
    };
    p.scenes[0].entities.extend([
        fan,
        controller(
            "Empurra jogador",
            "mexer",
            "scene.get(\"Jogador\").world_position += vector.create(1, 0, 0)",
        ),
        controller(
            "Empurra hélice",
            "mexer",
            "scene.get(\"Hélice\").world_position += vector.create(1, 0, 0)",
        ),
        controller(
            "Para e move hélice",
            "parar",
            "local helice = scene.get(\"Hélice\")\n\
             helice.animation.playing = false\n\
             helice.world_position = vector.create(5, 6, 0)",
        ),
    ]);
    validate_project(&p).unwrap();
    let mut r = qa::runtime(&p);
    ticks(&mut r, 10);
    let player_at = r.character_state(&player).unwrap().position;
    r.advance(FIXED_DT, &pressing("mexer"));
    assert_eq!(r.logs.len(), 2, "{:?}", r.logs);
    assert!(
        r.logs[0].text.contains(
            "Jogador é um personagem 3D: mova-o com Teleportar com segurança e gire-o com \
             Definir giro horizontal do personagem"
        ),
        "{:?}",
        r.logs
    );
    assert!(
        r.logs[1].text.contains(
            "Hélice é movido pela animação Sobe e desce, que está tocando: pause-a com Ativar / \
             desativar componente (Reprodução da animação) ou mova um grupo acima dele"
        ),
        "{:?}",
        r.logs
    );
    assert!(
        r.character_state(&player)
            .unwrap()
            .position
            .abs_diff_eq(player_at, 1e-3)
    );
    // Paused, the clip leaves the place a script gives it.
    r.advance(FIXED_DT, &pressing("parar"));
    ticks(&mut r, 30);
    assert_eq!(
        r.scene().entity(&fan_id).unwrap().transform.position,
        [5., 6., 0.]
    );
    assert_eq!(r.logs.len(), 2, "{:?}", r.logs);
}

#[test]
fn a_finished_clip_no_longer_undoes_a_later_write() {
    let mut p = Project::new("Porta");
    p.scenes[0].kind = SceneKind::ThreeD;
    p.input_bindings.insert("mexer".into(), "M".into());
    let mut door = Entity::new("Porta", Some(Primitive::Cube));
    let clip = Clip {
        duration: 0.25,
        ..Clip::new("Abrir")
    };
    lifted_by(&mut door, clip, &[(0., 0.), (0.25, 2.)]);
    qa::on(
        &mut door,
        "on_input",
        "self.position = vector.create(0, 5, 0)",
    );
    let id = door.id.clone();
    p.scenes[0].entities.push(door);
    let mut r = qa::runtime(&p);
    ticks(&mut r, 30);
    let at = |r: &Runtime| r.scene().entity(&id).unwrap().transform.position;
    assert_eq!(at(&r), [0., 2., 0.]);
    r.advance(FIXED_DT, &pressing("mexer"));
    ticks(&mut r, 30);
    assert_eq!(at(&r), [0., 5., 0.]);
    clean(&r);
}

/// A 3D character standing on a platform that follows its animation, which has none: only
/// its script moves it. The project, the platform and the character.
fn rider() -> (Project, Id, Id) {
    use oxy_core::surface::{PlatformMode, TranslationPlatform};
    let mut p = Project::new("Plataforma movida por script");
    p.scenes[0].kind = SceneKind::ThreeD;
    let solid = |name: &str, size: [f32; 3], position: [f32; 3]| {
        let mut e = Entity::new(name, Some(Primitive::Cube));
        e.dimensions = size;
        e.transform.position = position;
        e.physics3d = Some(Collider3d {
            shape: CollisionShape::Box { size },
            ..Default::default()
        });
        e
    };
    let mut lift = solid("Plataforma", [6., 0.5, 6.], [0., 1.75, 0.]);
    lift.platform = Some(TranslationPlatform {
        mode: PlatformMode::Animation,
        ..Default::default()
    });
    let mut body = Entity::new("Passageiro", None);
    body.transform.position = [0., 2.02, 0.];
    body.character3d = Some(CharacterConfig::default());
    let ids = (lift.id.clone(), body.id.clone());
    p.scenes[0].entities = vec![solid("Chão", [100., 1., 100.], [0., -0.5, 0.]), lift, body];
    (p, ids.0, ids.1)
}

#[test]
fn a_platform_a_script_moves_every_step_carries_its_rider() {
    let (mut p, lift, body) = rider();
    p.input_bindings.insert("empurrar".into(), "E".into());
    // 2 m/s along X.
    qa::on(
        p.scenes[0].entity_mut(&lift).unwrap(),
        "on_step",
        "if input.held(\"empurrar\") then self.world_position += vector.create(2 * dt, 0, 0) end",
    );
    validate_project(&p).unwrap();
    let mut r = qa::runtime(&p);
    ticks(&mut r, 30);
    let at = |r: &Runtime| {
        (
            r.scene().entity(&lift).unwrap().transform.position[0],
            r.character_state(&body).unwrap().position.x,
        )
    };
    let before = at(&r);
    let pushing = InputFrame {
        held: ["empurrar".into()].into(),
        ..Default::default()
    };
    for _ in 0..60 {
        r.advance(FIXED_DT, &pushing);
        let state = r.character_state(&body).unwrap();
        assert!(state.grounded, "{state:?}");
        assert_eq!(state.support.as_ref().unwrap().object, lift);
    }
    let after = at(&r);
    let moved = (after.0 - before.0, after.1 - before.1);
    assert!((moved.0 - 2.).abs() < 1e-3, "{moved:?}");
    assert!((moved.1 - moved.0).abs() < 1e-3, "{moved:?}");
    clean(&r);
}

#[test]
fn a_platform_a_script_turns_every_step_carries_and_turns_its_rider() {
    let (mut p, lift, body) = rider();
    p.input_bindings.insert("girar".into(), "G".into());
    // 2 m from the centre of a platform that turns 90° a second while G is held.
    p.scenes[0].entity_mut(&body).unwrap().transform.position = [2., 2.02, 0.];
    qa::on(
        p.scenes[0].entity_mut(&lift).unwrap(),
        "on_step",
        "if input.held(\"girar\") then self.rotation += vector.create(0, 90 * dt, 0) end",
    );
    validate_project(&p).unwrap();
    let mut r = qa::runtime(&p);
    ticks(&mut r, 30);
    let before = r.character_state(&body).unwrap().clone();
    let turning = InputFrame {
        held: ["girar".into()].into(),
        ..Default::default()
    };
    for _ in 0..60 {
        r.advance(FIXED_DT, &turning);
        let state = r.character_state(&body).unwrap();
        assert!(state.grounded, "{state:?}");
        assert_eq!(state.support.as_ref().unwrap().object, lift);
    }
    let quarter = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let state = r.character_state(&body).unwrap();
    let expected = quarter * before.position.with_y(0.);
    assert!(
        state.position.with_y(0.).distance(expected) < 0.02,
        "{:?} != {expected:?}",
        state.position
    );
    assert!(
        glam::Quat::from_rotation_y(state.yaw)
            .angle_between(quarter * glam::Quat::from_rotation_y(before.yaw))
            < 1e-3,
        "{} -> {}",
        before.yaw,
        state.yaw
    );
    clean(&r);
}

#[test]
fn jump_to_drops_the_riders_without_launching_them() {
    let (mut p, lift, body) = rider();
    for (action, key) in [("empurrar", "E"), ("saltar", "S")] {
        p.input_bindings.insert(action.into(), key.into());
    }
    qa::on(
        p.scenes[0].entity_mut(&lift).unwrap(),
        "on_input",
        r#"local destino = self.world_position + vector.create(0.5, 0, 0)
if action == "empurrar" then
    self.world_position = destino
elseif action == "saltar" then
    self:jump_to(destino)
end"#,
    );
    validate_project(&p).unwrap();
    let mut r = qa::runtime(&p);
    ticks(&mut r, 30);
    let x = |r: &Runtime| r.character_state(&body).unwrap().position.x;
    let lift_x = |r: &Runtime| r.scene().entity(&lift).unwrap().transform.position[0];
    // Within the platform's Salto máximo, half a metre in one step carries the rider.
    let before = x(&r);
    r.advance(FIXED_DT, &pressing("empurrar"));
    assert!((x(&r) - before - 0.5).abs() < 1e-3, "{}", x(&r) - before);
    ticks(&mut r, 30);
    clean(&r);
    // As a jump, the same move leaves the rider where it was, without speed.
    let before = x(&r);
    r.advance(FIXED_DT, &pressing("saltar"));
    assert!((lift_x(&r) - 1.).abs() < 1e-5, "{}", lift_x(&r));
    let state = r.character_state(&body).unwrap();
    assert!(
        !state.grounded && state.velocity.x.abs() < 0.001 && (x(&r) - before).abs() < 0.01,
        "{state:?}"
    );
    assert_eq!(r.logs.len(), 1, "{:?}", r.logs);
    assert!(
        r.logs[0]
            .text
            .contains("Apoio em Plataforma liberado sem herdar velocidade"),
        "{:?}",
        r.logs
    );
    // It lands on the platform again.
    ticks(&mut r, 30);
    let state = r.character_state(&body).unwrap();
    assert!(state.grounded, "{state:?}");
    assert_eq!(state.support.as_ref().unwrap().object, lift);
}

#[test]
fn fixing_the_camera_from_a_script_keeps_the_view_whatever_the_order_of_the_calls() {
    let point = [3., 4., 6.];
    let place = "olho.world_position = vector.create(3, 4, 6)";
    let fixed = "camera.set_mode(olho, \"fixed\", 0)";
    let fixed_object = "camera.set_mode(olho, \"fixed_object\", 0)";
    // Each order and where the view ends: at the eyes (None) or at the point.
    let cases = [
        ([fixed, place], Some(point)),
        ([place, fixed], None),
        ([place, fixed_object], Some(point)),
    ];
    for (calls, expected) in cases {
        let (mut p, player) = fixture();
        p.input_bindings.insert("fixar".into(), "F".into());
        let found = p.scenes[0].entities.iter().find(|e| e.camera.is_some());
        let (camera, name) = found.map(|e| (e.id.clone(), e.name.clone())).unwrap();
        qa::on(
            p.scenes[0].entity_mut(&player).unwrap(),
            "on_input",
            &format!("local olho = scene.get(\"{name}\")\n{}", calls.join("\n")),
        );
        validate_project(&p).unwrap();
        let mut r = qa::runtime(&p);
        r.set_viewport_aspect(16. / 9.);
        ticks(&mut r, 30);
        let eyes = r.game_camera_pose().unwrap();
        r.advance(FIXED_DT, &pressing("fixar"));
        ticks(&mut r, 3);
        assert_eq!(r.camera_mode(&camera), Some(CameraMode::Fixed), "{calls:?}");
        assert!(!r.wants_relative_mouse());
        let shown = r.game_camera_pose().unwrap();
        let at = expected.map_or(eyes.position, Vec3::from);
        assert!(
            shown.position.abs_diff_eq(at, 1e-3),
            "{calls:?}: {:?} / {at:?}",
            shown.position
        );
        // Fixed at the eyes, the body stays hidden; at the point, it shows.
        assert!(!eyes.hidden.is_empty());
        let hidden = if expected.is_none() {
            eyes.hidden.clone()
        } else {
            Vec::new()
        };
        assert_eq!(shown.hidden, hidden, "{calls:?}");
        clean(&r);
    }
}
