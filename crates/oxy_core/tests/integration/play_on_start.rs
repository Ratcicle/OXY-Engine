//! Tocar ao iniciar: the animation that plays by itself when the scene opens, in the game, in
//! the commands and reads of the agents and in the files.
use oxy_core::{
    animation::{AnimationEvent, Clip, Interpolation, Keyframe},
    command,
    document::*,
    movement_presets::{self, MovementPreset},
    qa,
    runtime::{FIXED_DT, InputFrame, Runtime},
    studio::read,
    texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};

/// A looping clip that takes `target` `metres` up in a second, from the origin.
fn rise(target: &str, name: &str, metres: f32) -> Clip {
    let mut clip = Clip::new(name);
    clip.looping = true;
    for (time, y) in [(0., 0.), (1., metres)] {
        let mut transform = Transform::default();
        transform.position[1] = y;
        clip.insert_key(
            target,
            Keyframe {
                time,
                transform,
                interpolation: Interpolation::Linear,
            },
        );
    }
    clip
}

/// `name`, with the clips Devagar (1 m/s) and Rápido (10 m/s), Devagar marked.
fn lift(name: &str) -> Entity {
    let mut e = Entity::new(name, Some(Primitive::Cube));
    let mut slow = rise(&e.id, "Devagar", 1.);
    slow.play_on_start = true;
    e.clips = vec![slow, rise(&e.id, "Rápido", 10.)];
    e
}

fn project(entities: Vec<Entity>) -> Project {
    let mut p = oxy_core::editing::blank_project("Ao iniciar", SceneKind::ThreeD).unwrap();
    p.scenes[0].entities.extend(entities);
    p
}

fn apply(p: &mut Project, batch: Json) -> Result<Vec<command::Applied>, String> {
    let scene = p.start_scene.clone();
    command::apply(p, &scene, &command::parse(&batch).unwrap()).map_err(|error| error.message)
}

fn half_a_second(rt: &mut Runtime) {
    for _ in 0..30 {
        rt.advance(FIXED_DT, &InputFrame::default());
    }
    let errors: Vec<_> = rt.script_errors().collect();
    assert!(errors.is_empty(), "{errors:?}");
}

fn named<'a>(scene: &'a Scene, name: &str) -> &'a Entity {
    scene.entities.iter().find(|e| e.name == name).unwrap()
}

fn height(rt: &Runtime, name: &str) -> f32 {
    named(rt.scene(), name).transform.position[1]
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn a_marked_clip_plays_from_the_first_step_whenever_its_scene_opens() {
    let mut marked = lift("Elevador");
    // A marker at 0 reaches the scripts, as of a clip that on_start plays.
    marked.clips[0].events.push(AnimationEvent {
        time: 0.,
        name: "Saiu".into(),
    });
    marked.attributes.insert("Saiu".into(), Value::Number(0.));
    qa::on(
        &mut marked,
        "on_marker",
        "if marker == \"Saiu\" then self.attr.Saiu += 1 end",
    );
    let mut still = lift("Parado");
    still.clips[0].play_on_start = false;
    let p = project(vec![marked, still]);
    let mut rt = qa::runtime(&p);
    for _ in 0..2 {
        assert_eq!(height(&rt, "Elevador"), 0.);
        half_a_second(&mut rt);
        assert!(near(height(&rt, "Elevador"), 0.5));
        assert_eq!(height(&rt, "Parado"), 0.);
        let saiu = &named(rt.scene(), "Elevador").attributes["Saiu"];
        assert_eq!(*saiu, Value::Number(1.));
        // The scene opened again, as restarting it does, starts over.
        rt.change_scene(&p.start_scene).unwrap();
    }
}

#[test]
fn an_on_start_sees_the_marked_clip_and_may_play_another_or_stop_it() {
    let mut other = lift("Elevador");
    qa::on(
        &mut other,
        "on_start",
        "assert(self.animation.clip == \"Devagar\" and self.animation.playing)\n\
         self.animation:play(\"Rápido\")",
    );
    let mut stopped = lift("Parado");
    qa::on(&mut stopped, "on_start", "self.animation.playing = false");
    let mut rt = qa::runtime(&project(vec![other, stopped]));
    half_a_second(&mut rt);
    assert!(near(height(&rt, "Elevador"), 5.));
    assert_eq!(height(&rt, "Parado"), 0.);
}

#[test]
fn copies_and_models_put_in_the_game_start_playing_too() {
    let mut p = project(vec![lift("Elevador")]);
    let batch = json!({"op": "save_model", "entity": "Elevador", "name": "Balsa"});
    apply(&mut p, batch).unwrap();
    let mut maker = Entity::new("Fábrica", None);
    maker.attributes.insert("Passos".into(), Value::Number(0.));
    // At 0.25 s, away from the lift's own start. What the script tells a copy to play right
    // away is not undone by its start.
    qa::on(
        &mut maker,
        "on_step",
        "self.attr.Passos += 1\n\
         if self.attr.Passos ~= 15 then return end\n\
         local lift = scene.find(\"Elevador\")\n\
         lift:clone({ offset = vector.create(3, 0, 0) })\n\
         lift:clone({ parent = self }).animation:play(\"Rápido\")\n\
         scene.spawn_model(\"Balsa\", { position = vector.create(6, 7, 0) })",
    );
    let maker_id = maker.id.clone();
    p.scenes[0].entities.push(maker);
    let before: Vec<Id> = p.scenes[0].entities.iter().map(|e| e.id.clone()).collect();
    let mut rt = qa::runtime(&p);
    for _ in 0..15 {
        rt.advance(FIXED_DT, &InputFrame::default());
    }
    half_a_second(&mut rt);
    let copies = rt.scene().entities.iter();
    let copies: Vec<&Entity> = copies.filter(|e| !before.contains(&e.id)).collect();
    assert_eq!(copies.len(), 3);
    // Each plays from its clip's beginning, around where it was put; a step more or less, as
    // the logic of a step may come after its animations.
    let at = |found: &dyn Fn(&Entity) -> bool, y: f32, step: f32| {
        let copy = copies.iter().find(|e| found(e)).unwrap();
        let got = copy.transform.position[1];
        assert!(
            (got - y).abs() < 1.5 * step,
            "{}: {got}, not {y}",
            copy.name
        );
    };
    at(&|e| e.transform.position[0] == 3., 0.5, 1. / 60.);
    at(&|e| e.parent.as_ref() == Some(&maker_id), 5., 10. / 60.);
    at(&|e| e.transform.position[0] == 6., 7.5, 1. / 60.);
}

/// `original` in a scene, and the copy of it that a script makes with `options` in the step
/// number `steps`, right after that step.
fn copied_at(original: &Entity, steps: u32, options: &str) -> (Runtime, Id) {
    let mut maker = Entity::new("Fábrica", None);
    maker.attributes.insert("Passos".into(), Value::Number(0.));
    let name = &original.name;
    qa::on(
        &mut maker,
        "on_step",
        &format!(
            "self.attr.Passos += 1\n\
             if self.attr.Passos == {steps} then scene.find(\"{name}\"):clone({options}) end"
        ),
    );
    let p = project(vec![original.clone(), maker]);
    let before: Vec<Id> = p.scenes[0].entities.iter().map(|e| e.id.clone()).collect();
    let mut rt = qa::runtime(&p);
    for _ in 0..steps {
        rt.advance(FIXED_DT, &InputFrame::default());
    }
    let mut made = rt.scene().entities.iter().map(|e| &e.id);
    let copy = made.find(|id| !before.contains(id)).unwrap().clone();
    (rt, copy)
}

#[test]
fn a_copy_of_a_platform_on_its_way_starts_its_whole_way_at_the_position_asked() {
    // Made early on the original's way, halfway or near its end, the copy is the same.
    for steps in [1, 30, 55] {
        let options = "{ position = vector.create(3, 10, 0) }";
        let (mut rt, copy) = copied_at(&lift("Elevador"), steps, options);
        let at = |rt: &Runtime| rt.scene().entity(&copy).unwrap().transform.position;
        // The animations of a step come after its logic.
        assert!(near(at(&rt)[1], 10. + FIXED_DT), "{steps}: {:?}", at(&rt));
        half_a_second(&mut rt);
        assert!(near(at(&rt)[1], 10.5 + FIXED_DT), "{steps}: {:?}", at(&rt));
        assert_eq!(at(&rt)[0], 3.);
    }
}

#[test]
fn a_copy_of_a_spinning_platform_starts_turned_as_asked() {
    // It goes from 20° to 110° about Y in a second, 2 m from the scene's origin.
    let mut disc = Entity::new("Disco", Some(Primitive::Cube));
    let mut spin = Clip::new("Giro");
    spin.looping = true;
    spin.play_on_start = true;
    for (time, degrees) in [(0., 20f32), (1., 110.)] {
        let mut transform = Transform::default();
        transform.position[0] = 2.;
        transform.rotation[1] = degrees.to_radians();
        spin.insert_key(
            &disc.id,
            Keyframe {
                time,
                transform,
                interpolation: Interpolation::Linear,
            },
        );
    }
    disc.clips = vec![spin];
    for steps in [1, 30, 55] {
        let options = "{ rotation = vector.create(0, 45, 0) }";
        let (mut rt, copy) = copied_at(&disc, steps, options);
        let turned = |rt: &Runtime, degrees: f32| {
            let pose = &rt.scene().entity(&copy).unwrap().transform;
            let expected = glam::Quat::from_rotation_y((degrees + 90. * FIXED_DT).to_radians());
            assert!(
                pose.quaternion().dot(expected).abs() > 0.99999,
                "{steps}: {:?}, not {degrees}",
                pose.rotation
            );
            assert!(near(pose.position[0], 2.), "{steps}: {:?}", pose.position);
        };
        turned(&rt, 45.);
        half_a_second(&mut rt);
        turned(&rt, 90.);
    }
}

#[test]
fn a_moving_platform_goes_by_itself_made_in_the_editor_by_command_or_duplicated() {
    let mut p = project(vec![]);
    let scene = p.start_scene.clone();
    // What + Objeto calls in the editor.
    let at = glam::Vec3::Y;
    let edited = movement_presets::create(&mut p, &scene, MovementPreset::Platform, at).unwrap();
    let batch = json!([
        {"op": "create_entity", "kind": {"type": "preset", "preset": "platform"},
         "position": [0, 1, 9]},
        {"op": "duplicate_entities", "ids": ["$0"], "offset": [0, 0, 9]},
    ]);
    let mut ids = vec![edited];
    for made in apply(&mut p, batch).unwrap() {
        ids.extend(made.created);
    }
    assert_eq!(ids.len(), 3);
    for id in &ids {
        let e = p.scenes[0].entity(id).unwrap();
        assert!(e.graph.nodes.is_empty() && e.scripts.is_empty());
        assert!(e.clips[0].play_on_start);
    }
    let mut rt = qa::runtime(&p);
    half_a_second(&mut rt);
    for id in &ids {
        // 4 m in 2 s.
        let x = rt.scene().entity(id).unwrap().transform.position[0];
        assert!(near(x, 1.), "{x}");
    }
}

#[test]
fn set_clip_marks_one_clip_and_a_replaced_one_keeps_its_mark() {
    let mut p = project(vec![Entity::new("Porta", Some(Primitive::Cube))]);
    let set = |p: &mut Project, name: &str, extra: Json| -> Vec<bool> {
        let mut batch = json!({"op": "set_clip", "entity": "Porta", "name": name, "duration": 1,
                               "tracks": [{"keyframes": [{"time": 0}]}]});
        let extra = extra.as_object().unwrap().clone();
        batch.as_object_mut().unwrap().extend(extra);
        apply(p, batch).unwrap();
        let clips = named(&p.scenes[0], "Porta").clips.iter();
        clips.map(|clip| clip.play_on_start).collect()
    };
    assert_eq!(set(&mut p, "Abrir", json!({})), [false]);
    let marked = json!({"play_on_start": true});
    assert_eq!(set(&mut p, "Balançar", marked), [false, true]);
    // Marking one takes the mark of the other.
    let marked = json!({"clip": "Abrir", "play_on_start": true});
    assert_eq!(set(&mut p, "Abrir", marked), [true, false]);
    // Other keyframes for the marked one, as for a platform's way, leave it playing.
    let replaced = json!({"clip": "Abrir"});
    assert_eq!(set(&mut p, "Abrir", replaced), [true, false]);
    for (clip, on) in [("Abrir", true), ("Balançar", false)] {
        let query = json!({"what": "clip", "entity": "Porta", "clip": clip});
        let answer = read::answer(&p, &TextureCache::default(), &p.start_scene, &query).unwrap();
        assert_eq!(answer["clip"]["play_on_start"], on);
    }
    let unmarked = json!({"clip": "Abrir", "play_on_start": false});
    assert_eq!(set(&mut p, "Abrir", unmarked), [false, false]);

    // update_entity writes the clips whole: two marked are refused, naming them.
    let mut clips = serde_json::to_value(&named(&p.scenes[0], "Porta").clips).unwrap();
    clips[0]["play_on_start"] = json!(true);
    clips[1]["play_on_start"] = json!(true);
    let batch = json!({"op": "update_entity", "entity": "Porta", "patch": {"clips": clips}});
    let before = p.clone();
    let error = apply(&mut p, batch).unwrap_err();
    assert!(
        error.contains("só uma pode tocar ao iniciar") && error.contains("Abrir e Balançar"),
        "{error}"
    );
    assert_eq!(p, before);

    // A file edited by hand may have two marked: a patch of something else goes on.
    for clip in &mut p.scenes[0].entities.last_mut().unwrap().clips {
        clip.play_on_start = true;
    }
    let batch = json!({"op": "update_entity", "entity": "Porta", "patch": {"visible": false}});
    apply(&mut p, batch).unwrap();
    let door = named(&p.scenes[0], "Porta");
    assert!(!door.visible && door.clips.iter().all(|clip| clip.play_on_start));
}

#[test]
fn the_mark_is_in_the_file_only_when_on() {
    let clip = Clip::new("Giro");
    let off = serde_json::to_value(&clip).unwrap();
    assert!(off.get("play_on_start").is_none(), "{off}");
    assert_eq!(serde_json::from_value::<Clip>(off).unwrap(), clip);
    let on = Clip {
        play_on_start: true,
        ..clip
    };
    let written = serde_json::to_value(&on).unwrap();
    assert_eq!(written["play_on_start"], true);
    assert_eq!(serde_json::from_value::<Clip>(written).unwrap(), on);
}
