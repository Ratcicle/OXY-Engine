//! Runs repeat themselves. The replay check runs two copies of a game side by side in one
//! process, where every HashMap orders its keys its own way, and compares their states after
//! every step; the state hash compares whole runs, what plays included.
use oxy_core::{
    animation::{AnimationEvent, Clip, Interpolation, Keyframe},
    character::{CameraRig, CharacterConfig},
    document::*,
    headless::{self, EventKind, SimulationReport, SimulationRequest},
    physics3d::{Collider3d, CollisionShape},
    qa,
    runtime::{FIXED_DT, InputFrame, Runtime, StateDifference, StateDigest},
    surface::{PlatformMode, TranslationPlatform},
};
use serde_json::json;

fn text(value: &str) -> Value {
    Value::Text(value.into())
}
fn request(value: serde_json::Value) -> SimulationRequest {
    serde_json::from_value(value).unwrap()
}
/// A cube with a solid 3D box of its size.
fn block(name: &str, size: [f32; 3], position: [f32; 3]) -> Entity {
    let mut block = Entity::new(name, Some(Primitive::Cube));
    block.dimensions = size;
    block.transform.position = position;
    block.physics3d = Some(Collider3d {
        shape: CollisionShape::Box { size },
        ..Default::default()
    });
    block
}
fn character(name: &str, position: [f32; 3]) -> Entity {
    let mut body = Entity::new(name, None);
    body.transform.position = position;
    body.character3d = Some(CharacterConfig::default());
    body
}
/// Luau that writes `name` on the Placar as its Último and adds one to its Contagem.
fn tally(name: &str) -> String {
    format!(
        "local board = scene.get('Placar')
        board.attr['Último'] = '{name}'
        board.attr.Contagem += 1"
    )
}
fn scoreboard() -> Entity {
    let mut board = Entity::new("Placar", None);
    board.attributes.insert("Último".into(), text(""));
    board
        .attributes
        .insert("Contagem".into(), Value::Number(0.));
    board
}

/// Runs `value` with the replay check on, which must find both copies alike at every step.
fn replayed(project: &Project, value: serde_json::Value) -> SimulationReport {
    let mut asked = request(value);
    asked.check_replay = true;
    let report = qa::simulate(project, &asked).unwrap();
    let replay = report.replay.as_ref().unwrap();
    assert!(replay.identical, "{replay:?}");
    assert_eq!(replay.first_difference, None);
    if asked.until.is_none() {
        assert_eq!(replay.steps, (asked.seconds * 60.).round() as usize);
    }
    report
}
/// The state a run of `value` ends in, part by part.
fn digest(project: &Project, value: serde_json::Value) -> StateDigest {
    let scripts = qa::sources(project);
    let (report, runtime) = headless::run_with_scripts(project, scripts, &request(value)).unwrap();
    let errors = &report.script_errors;
    assert!(errors.is_empty(), "a script failed: {errors:?}");
    runtime.state_digest()
}
fn attribute(report: &SimulationReport, watched: usize, name: &str) -> Value {
    report.watched[watched]
        .samples
        .last()
        .unwrap()
        .attributes
        .as_ref()
        .unwrap()[name]
        .clone()
}

/// A 2D runner that crosses the coins a Gerador copies, left or right of its path as a draw
/// says, while another draw runs every step. A coin the runner touches goes away.
fn coins() -> (Project, Id, Id) {
    let mut project = Project::new("Moedas");
    project.input_bindings.insert("gerar".into(), "G".into());
    let mut floor = Entity::new("Chão", Some(Primitive::Rectangle));
    floor.transform.position = [0., -0.5, 0.];
    floor.collider = Some(Collider {
        size: [60., 1., 1.],
        ..Default::default()
    });
    let mut runner = Entity::new("Jogador", Some(Primitive::Rectangle));
    runner.transform.position = [-8., 0.5, 0.];
    runner.controller = Some(Controller::default());
    runner.collider = Some(Collider::default());
    let runner_id = runner.id.clone();
    let mut coin = Entity::new("Moeda", Some(Primitive::Circle));
    coin.transform.position = [0., 4., 0.];
    coin.collider = Some(Collider {
        is_trigger: true,
        ..Default::default()
    });
    qa::on(
        &mut coin,
        "on_area_enter",
        "if other.name == 'Jogador' then self:destroy() end",
    );
    let mut maker = Entity::new("Gerador", None);
    let maker_id = maker.id.clone();
    maker.attributes.insert("Sorteio".into(), Value::Number(0.));
    maker.attributes.insert("Ruído".into(), Value::Number(0.));
    qa::on(
        &mut maker,
        "on_input",
        "if action ~= 'gerar' or phase ~= 'pressed' then return end
        local drawn = random.integer(0, 6)
        self.attr.Sorteio = drawn
        local side = if drawn >= 3 then 4 else -3
        scene.get('Moeda'):clone({ offset = vector.create(side, -3.5, 0) })",
    );
    qa::on(
        &mut maker,
        "on_step",
        "self.attr['Ruído'] = random.number(-1, 1)",
    );
    let scene = &mut project.scenes[0];
    scene.kind = SceneKind::TwoD;
    scene.entities = vec![floor, runner, coin, maker];
    (project, runner_id, maker_id)
}
fn running_and_making_coins(seconds: f64) -> serde_json::Value {
    let mut inputs = vec![json!({"type": "press", "at": 0.2, "action": "mover_direita"})];
    for at in [0.1, 0.5, 0.9, 1.3] {
        inputs.push(json!({"type": "press", "at": at, "action": "gerar"}));
        inputs.push(json!({"type": "release", "at": at + 0.05, "action": "gerar"}));
    }
    json!({"seconds": seconds, "inputs": inputs})
}

#[test]
fn copies_draws_and_area_events_in_2d_replay_alike() {
    let (project, runner, maker) = coins();
    let mut asked = running_and_making_coins(3.);
    asked["watch"] = json!([runner, maker]);
    let report = replayed(&project, asked.clone());
    let taken: Vec<_> = report
        .events
        .iter()
        .filter(|e| e.kind == EventKind::AreaEnter && e.object.id == runner)
        .map(|e| e.other.as_ref().unwrap().name.as_str())
        .collect();
    assert!(!taken.is_empty(), "{:?}", report.events);
    assert!(
        taken.iter().all(|name| *name == "Moeda (cópia)"),
        "{taken:?}"
    );
    assert_ne!(attribute(&report, 1, "Ruído"), Value::Number(0.));
}

const BODY: &str = "00000000-0000-4000-8000-000000000002";

/// A bell that swings and rings at the same moment as any other bell, each ring writing its
/// name on the Placar: the last name depends on the order of the rings.
fn bell(name: &str, x: f32) -> Entity {
    let mut bell = Entity::new(name, Some(Primitive::Sphere));
    bell.transform.position = [x, 3., -6.];
    let mut clip = Clip::new("Balanço");
    clip.play_on_start = true;
    clip.looping = true;
    clip.duration = 0.5;
    clip.events.push(AnimationEvent {
        time: 0.25,
        name: "Toque".into(),
    });
    for (time, height) in [(0., 3.), (0.5, 3.5)] {
        let mut transform = bell.transform.clone();
        transform.position[1] = height;
        clip.insert_key(
            &bell.id,
            Keyframe {
                time,
                transform,
                interpolation: Interpolation::Linear,
            },
        );
    }
    let ring = format!("if marker == 'Toque' then\n{}\nend", tally(name));
    qa::on(&mut bell, "on_marker", &ring);
    bell.clips.push(clip);
    bell
}

/// A 3D course: a runner on a moving platform that carries it through a sensor, a third
/// person camera, two bells that ring in the same steps and a clock on the screen.
fn course() -> (Project, Id) {
    let mut project = Project::new("Pista");
    let floor = block("Chão", [100., 1., 100.], [0., -0.5, 0.]);
    let mut lift = block("Plataforma", [4., 0.5, 4.], [20., 0.75, 0.]);
    lift.platform = Some(TranslationPlatform {
        mode: PlatformMode::Velocity,
        velocity: [1., 0., 0.],
        ..Default::default()
    });
    let mut body = character("Corredor", [20., 1.02, 0.]);
    body.id = BODY.into();
    let mut camera = Entity::new("Olhos", None);
    camera.camera = Some(Camera::default());
    camera.camera_rig = Some(CameraRig {
        target: Some(BODY.into()),
        ..Default::default()
    });
    let mut goal = Entity::new("Meta", None);
    goal.transform.position = [21.5, 2., 0.];
    goal.physics3d = Some(Collider3d {
        shape: CollisionShape::Box { size: [1., 2., 2.] },
        sensor: true,
        ..Default::default()
    });
    let board = scoreboard();
    let board_id = board.id.clone();
    let mut clock = Entity::new("Relógio", None);
    clock.attributes.insert("Tempo".into(), text(""));
    clock.ui = Some(UiElement {
        text: "{value}".into(),
        binding_attribute: "Tempo".into(),
        ..Default::default()
    });
    qa::on(
        &mut clock,
        "on_step",
        "self.attr.Tempo = time.format(time.now(), 'mm:ss.cc')",
    );
    let first = bell("Sino A", -2.);
    let second = bell("Sino B", 2.);
    let scene = &mut project.scenes[0];
    scene.kind = SceneKind::ThreeD;
    scene.entities = vec![floor, lift, body, camera, goal, board, clock, first, second];
    (project, board_id)
}

#[test]
fn a_3d_course_with_a_platform_bells_and_a_clock_replays_alike() {
    let (project, board) = course();
    let report = replayed(
        &project,
        json!({"seconds": 2.0, "watch": [board],
               "inputs": [{"type": "press", "at": 0.5, "action": "pular"},
                          {"type": "release", "at": 0.6, "action": "pular"}]}),
    );
    let kinds: Vec<_> = report.events.iter().map(|e| e.kind).collect();
    for kind in [EventKind::Jump, EventKind::Land, EventKind::AreaEnter] {
        assert!(kinds.contains(&kind), "{kind:?}: {:?}", report.events);
    }
    // Both bells ring at 0.25, 0.75, 1.25 and 1.75 s, in scene order.
    assert_eq!(attribute(&report, 0, "Contagem"), Value::Number(8.));
    assert_eq!(attribute(&report, 0, "Último"), text("Sino B"));
    let clock = report.ui.iter().find(|ui| ui.name == "Relógio").unwrap();
    assert_eq!(clock.text.as_deref(), Some("00:02.00"));
}

/// Two 3D characters on a platform that a script removes at 0.5 s, each writing its name on
/// the Placar as it loses its support.
fn falling_pair() -> (Project, Id) {
    let mut project = Project::new("Queda");
    let board = scoreboard();
    let board_id = board.id.clone();
    let mut bodies = Vec::new();
    for (name, x) in [("Primeiro", -1.5), ("Segundo", 1.5)] {
        let mut body = character(name, [x, 2.02, 0.]);
        let left = format!("if event.kind == 'leave' then\n{}\nend", tally(name));
        qa::on(&mut body, "on_character", &left);
        bodies.push(body);
    }
    let platform = block("Plataforma", [6., 0.5, 6.], [0., 1.75, 0.]);
    let mut trigger = Entity::new("Gatilho", None);
    qa::luau(
        &mut trigger,
        "local M = {}
        function M.on_start(self) self:after(0.5, M.remove) end
        function M.remove(self) scene.get('Plataforma'):destroy() end
        return M",
    );
    let scene = &mut project.scenes[0];
    scene.kind = SceneKind::ThreeD;
    scene.entities = vec![block("Chão", [40., 1., 40.], [0., -0.5, 0.])];
    scene.entities.extend(bodies);
    scene.entities.extend([platform, trigger, board]);
    (project, board_id)
}

#[test]
fn removing_a_platform_under_two_characters_replays_alike() {
    let (project, board) = falling_pair();
    let report = replayed(&project, json!({"seconds": 1.5, "watch": [board]}));
    let left: Vec<_> = report
        .events
        .iter()
        .filter(|e| e.kind == EventKind::Leave)
        .map(|e| (e.object.name.as_str(), e.time))
        .collect();
    assert_eq!(left.len(), 2, "{:?}", report.events);
    assert_eq!(left[0].1, left[1].1, "{left:?}");
    assert_eq!(attribute(&report, 0, "Contagem"), Value::Number(2.));
    assert_eq!(attribute(&report, 0, "Último"), text("Segundo"));
}

/// A lift that its script moves every step, with a runner riding it, and a fan that its script
/// turns every step.
fn scripted_lift() -> Project {
    let mut project = Project::new("Elevador do script");
    let mut lift = block("Elevador", [6., 0.5, 6.], [0., 1.75, 0.]);
    lift.platform = Some(TranslationPlatform {
        mode: PlatformMode::Animation,
        ..Default::default()
    });
    let mut fan = block("Hélice", [2., 0.2, 0.2], [10., 3., 0.]);
    qa::on(
        &mut lift,
        "on_step",
        "self.position += vector.create(0.02, 0, 0.01)",
    );
    qa::on(
        &mut fan,
        "on_step",
        "self.orientation = quat.multiply(quat.from_euler(0, 3, 1), self.orientation)",
    );
    let mut body = character("Corredor", [0., 2.02, 0.]);
    body.id = BODY.into();
    let scene = &mut project.scenes[0];
    scene.kind = SceneKind::ThreeD;
    scene.entities = vec![
        block("Chão", [100., 1., 100.], [0., -0.5, 0.]),
        lift,
        body,
        fan,
    ];
    project
}

#[test]
fn a_lift_and_a_fan_that_scripts_move_replay_alike() {
    let project = scripted_lift();
    let report = replayed(
        &project,
        json!({"seconds": 2.0, "watch": [{"id": BODY, "fields": ["position", "character"]}]}),
    );
    // 1.2 m/s along X from the first steps, with the runner on board.
    let last = report.watched[0].samples.last().unwrap();
    let character = last.character.as_ref().unwrap();
    assert!(character.grounded, "{last:?}");
    assert!(last.position.unwrap()[0] > 2.2, "{last:?}");
    assert!(report.logs.is_empty(), "{:?}", report.logs);
}

/// A first person runner 2 m from the centre of a turntable that a clip turns a quarter turn
/// a second, and a railing on the turntable beside it.
fn turntable() -> Project {
    let mut project = Project::new("Carrossel");
    let mut table = block("Carrossel", [10., 0.5, 10.], [0., 0.25, 0.]);
    table.platform = Some(TranslationPlatform {
        mode: PlatformMode::Animation,
        ..Default::default()
    });
    let mut clip = Clip::new("Giro");
    clip.play_on_start = true;
    clip.looping = true;
    clip.duration = 4.;
    for quarter in 0..=4 {
        let mut transform = table.transform.clone();
        transform.rotation[1] = (90. * quarter as f32).to_radians();
        clip.insert_key(
            &table.id,
            Keyframe {
                time: quarter as f32,
                transform,
                interpolation: Interpolation::Linear,
            },
        );
    }
    table.clips.push(clip);
    let mut railing = block("Grade", [0.2, 1., 3.], [2.5, 0.75, 0.]);
    railing.parent = Some(table.id.clone());
    let mut body = character("Passageiro", [2., 0.52, 0.]);
    body.id = BODY.into();
    let mut camera = Entity::new("Olhos", None);
    camera.camera = Some(Camera::default());
    camera.camera_rig = Some(CameraRig {
        target: Some(BODY.into()),
        ..Default::default()
    });
    let scene = &mut project.scenes[0];
    scene.kind = SceneKind::ThreeD;
    scene.entities = vec![
        block("Chão", [100., 1., 100.], [0., -0.5, 0.]),
        table,
        railing,
        body,
        camera,
    ];
    project
}

#[test]
fn a_turntable_passenger_replays_alike() {
    let project = turntable();
    let report = replayed(
        &project,
        json!({"seconds": 2.0, "samples": 4,
               "watch": [{"id": BODY, "fields": ["character"]}],
               "inputs": [{"type": "press", "at": 1.0, "action": "pular"},
                          {"type": "release", "at": 1.1, "action": "pular"}]}),
    );
    let kinds: Vec<_> = report.events.iter().map(|e| e.kind).collect();
    for kind in [EventKind::Jump, EventKind::Land] {
        assert!(kinds.contains(&kind), "{kind:?}: {:?}", report.events);
    }
    // Turned with the turntable before the jump, and back on it at the end: on its floor or
    // on its railing.
    let samples = &report.watched[0].samples;
    let character = |i: usize| samples[i].character.as_ref().unwrap();
    assert!(
        character(0).grounded && character(0).yaw > 30.,
        "{samples:?}"
    );
    let support = character(3).support.as_ref().map(|s| s.name.as_str());
    assert!(
        matches!(support, Some("Carrossel" | "Grade")),
        "{samples:?}"
    );
    assert!(report.logs.is_empty(), "{:?}", report.logs);
}

/// A menu that opens the level after 0.3 s; the level draws a number, copies a Bloco and
/// restarts itself by the current scene's name every 0.25 s.
fn restarting_level() -> Project {
    let mut project = Project::new("Fases");
    let mut level = Scene::new("Fase", SceneKind::TwoD);
    let mut door = Entity::new("Porta", None);
    qa::luau(
        &mut door,
        "local M = {}
        function M.on_start(self) self:after(0.3, M.open) end
        function M.open(self) scene.change('Fase') end
        return M",
    );
    project.scenes[0].kind = SceneKind::TwoD;
    project.scenes[0].entities.push(door);
    let mut brick = Entity::new("Bloco", Some(Primitive::Rectangle));
    brick.transform.position = [0., 5., 0.];
    brick.collider = Some(Collider::default());
    let mut master = Entity::new("Mestre", None);
    master
        .attributes
        .insert("Sorteio".into(), Value::Number(0.));
    qa::luau(
        &mut master,
        "local M = {}
        function M.on_start(self)
            self.attr.Sorteio = random.number(0, 100)
            scene.get('Bloco'):clone({ offset = vector.create(0, -2, 0) })
            self:after(0.25, M.again)
        end
        function M.again(self) scene.change(scene.current()) end
        return M",
    );
    level.entities = vec![brick, master];
    project.scenes.push(level);
    project
}

#[test]
fn a_scene_change_and_restarts_through_the_current_scene_replay_alike() {
    let project = restarting_level();
    let report = replayed(&project, json!({"seconds": 1.5}));
    let reloads = report.scene_changes.iter().filter(|c| c.reload).count();
    assert_eq!(
        report.scene_changes.len(),
        reloads + 1,
        "{:?}",
        report.scene_changes
    );
    assert!(reloads >= 3, "{:?}", report.scene_changes);
    assert_eq!(report.final_scene, project.scenes[1].id);
}

#[test]
fn the_state_hash_repeats_with_the_request_and_changes_with_the_draws() {
    let (project, _, _) = coins();
    let asked = running_and_making_coins(1.5);
    let hash = |value: serde_json::Value| {
        let report = qa::simulate(&project, &request(value)).unwrap();
        assert!(report.replay.is_none());
        report.state_hash
    };
    let first = hash(asked.clone());
    assert_eq!(first.len(), 16);
    assert!(first.chars().all(|c| c.is_ascii_hexdigit()), "{first}");
    assert_eq!(hash(asked.clone()), first);
    let mut seeded = asked.clone();
    seeded["seed"] = json!(1);
    assert_ne!(hash(seeded.clone()), first);
    // The digests say where: in the draws, which come before the objects they change, and
    // in what the draws wrote. Without draws, only the seed differs.
    let mut dice = Project::new("Dado");
    let mut die = Entity::new("Dado", None);
    die.attributes.insert("Valor".into(), Value::Number(0.));
    qa::on(&mut die, "on_step", "self.attr.Valor = random.number(0, 1)");
    dice.scenes[0].kind = SceneKind::TwoD;
    dice.scenes[0].entities.push(die);
    let state =
        |project: &Project, seed: u64| digest(project, json!({"seconds": 0.5, "seed": seed}));
    let (zero, one) = (state(&dice, 0), state(&dice, 1));
    assert_eq!(
        zero.first_difference(&one),
        Some(StateDifference {
            object: None,
            part: "random".into()
        })
    );
    let value = |digest: &StateDigest| {
        let part = digest.parts.iter().find(|p| p.name == "attributes.Valor");
        part.unwrap().hash
    };
    assert_ne!(value(&zero), value(&one));
    dice.scenes[0].entities[0].scripts.clear();
    let (zero, one) = (state(&dice, 0), state(&dice, 1));
    assert_eq!(zero.parts.len(), one.parts.len());
    let differing: Vec<_> = zero
        .parts
        .iter()
        .zip(&one.parts)
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a.name.as_str())
        .collect();
    assert_eq!(differing, ["random"]);
}

#[test]
fn digests_name_the_object_and_the_part_where_two_runs_part() {
    let (project, runner, maker) = coins();
    let coin = project.scenes[0].entities[2].id.clone();
    let start = || {
        let mut runtime = qa::runtime(&project);
        for _ in 0..5 {
            runtime.advance(FIXED_DT, &InputFrame::default());
        }
        runtime
    };
    let base = start();
    let difference = |other: &Runtime| {
        assert_ne!(base.state_hash(), other.state_hash());
        let found = base.state_digest().first_difference(&other.state_digest());
        found.map(|d| (d.object.unwrap(), d.part))
    };
    assert_eq!(base.state_hash(), start().state_hash());
    let mut moved = start();
    moved
        .scene_mut()
        .entity_mut(&runner)
        .unwrap()
        .transform
        .position[0] += 1.;
    assert_eq!(
        difference(&moved),
        Some((runner.clone(), "transform".into()))
    );
    let mut drawn = start();
    drawn
        .scene_mut()
        .entity_mut(&maker)
        .unwrap()
        .attributes
        .insert("Sorteio".into(), Value::Number(5.));
    assert_eq!(
        difference(&drawn),
        Some((maker, "attributes.Sorteio".into()))
    );
    let mut hidden = start();
    hidden.scene_mut().entity_mut(&runner).unwrap().collider = None;
    assert_eq!(difference(&hidden), Some((runner, "document".into())));
    let mut taken = start();
    taken.remove_object(&coin);
    assert_eq!(difference(&taken), Some((coin, "exists".into())));
}

/// A radio that loops its music and the wind, turns the music down to its Volume (half), stops
/// the wind with a fade after 0.3 s and restarts the scene 0.3 s later.
fn radio() -> Project {
    let mut project = Project::new("Rádio");
    for name in ["Trilha", "Vento"] {
        project.assets.push(Asset {
            id: new_id(),
            name: name.into(),
            path: format!("assets/{name}.wav"),
            kind: AssetKind::Audio,
            model: None,
        });
    }
    let mut radio = Entity::new("Rádio", None);
    radio.attributes.insert("Volume".into(), Value::Number(0.5));
    qa::luau(
        &mut radio,
        "local M = {}
        function M.on_start(self)
            audio.loop('Trilha', { fade = 1 })
            audio.loop('Vento', { channel = 'effects' })
            audio.set_volume('music', self.attr.Volume)
            self:after(0.3, M.calm)
        end
        function M.calm(self)
            audio.stop({ channel = 'effects', fade = 0.2 })
            self:after(0.3, M.again)
        end
        function M.again(self) scene.restart() end
        return M",
    );
    project.scenes[0].kind = SceneKind::TwoD;
    project.scenes[0].entities.push(radio);
    project
}

#[test]
fn music_loops_and_volumes_replay_alike_and_are_part_of_the_state() {
    let project = radio();
    let report = replayed(&project, json!({"seconds": 2.0}));
    let reloads = report.scene_changes.iter().filter(|c| c.reload).count();
    assert!(reloads >= 2, "{:?}", report.scene_changes);
    // The music started once; the wind starts with each scene and stops within it.
    let kinds: Vec<_> = report
        .sounds
        .iter()
        .map(|s| (s.text.as_str(), s.kind.map(|k| format!("{k:?}"))))
        .collect();
    assert_eq!(
        kinds.iter().filter(|(text, _)| *text == "Trilha").count(),
        1,
        "{kinds:?}"
    );
    assert!(
        kinds.iter().filter(|(text, _)| *text == "Vento").count() > 2,
        "{kinds:?}"
    );
    // Runs apart only in a volume differ first in the audio, before any object.
    let state = |project: &Project| digest(project, json!({"seconds": 0.1}));
    let mut quieter = project.clone();
    quieter.scenes[0].entities[0]
        .attributes
        .insert("Volume".into(), Value::Number(0.25));
    let (half, quarter) = (state(&project), state(&quieter));
    assert_eq!(
        half.first_difference(&quarter),
        Some(StateDifference {
            object: None,
            part: "audio".into()
        })
    );
}
