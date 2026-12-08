//! Additional CPU operations: editing, and scripts that copy, wait, hit and switch an area.
#[allow(dead_code)]
#[path = "performance.rs"]
mod standard;
use oxy_core::{animation::*, document::*, qa};
use oxy_render::{CameraState, collider_debug};
use std::{hint::black_box, time::Duration};
fn history_phases(project: &Project) -> serde_json::Value {
    let mut p = project.clone();
    let mut images = oxy_core::texture_cache::TextureCache::default();
    let mut history = oxy_core::edit_history::CommandHistory::new();
    let mut times: [Vec<u64>; 4] = Default::default();
    let started = std::time::Instant::now();
    for iteration in 0..104 {
        if started.elapsed() > Duration::from_secs(12) {
            break;
        }
        let mut one = [0; 4];
        let start = std::time::Instant::now();
        history.begin("Mover", &p, &images);
        one[0] = start.elapsed().as_nanos() as u64;
        p.scenes[0].entities[0].transform.position[0] += 1.;
        let start = std::time::Instant::now();
        history.commit(&p, &mut images).unwrap();
        one[1] = start.elapsed().as_nanos() as u64;
        let start = std::time::Instant::now();
        history.undo(&mut p, &mut images).unwrap();
        one[2] = start.elapsed().as_nanos() as u64;
        let start = std::time::Instant::now();
        history.redo(&mut p, &mut images).unwrap();
        one[3] = start.elapsed().as_nanos() as u64;
        black_box(&p);
        if iteration >= 3 {
            for (samples, time) in times.iter_mut().zip(one) {
                samples.push(time);
            }
        }
    }
    let mut result = serde_json::json!({"retained_estimated_bytes":history.estimated_bytes(),"limit_seconds":12});
    for (name, mut values) in ["begin", "commit", "undo", "redo"].into_iter().zip(times) {
        values.sort_unstable();
        let n = values.len();
        result[name] = serde_json::json!({"samples":n,"median_ns":values.get(n/2),"p95_ns":if n>=100 {values.get(((n-1) as f32*0.95).ceil() as usize)}else{None},"p99_ns":if n>=100 {values.get(((n-1) as f32*0.99).ceil() as usize)}else{None},"limit_exceeded":n<101});
    }
    result
}
/// On each press: two writes, a copy of Peça 1 and an attack; 0.025 s later the copy
/// goes. The other two actions turn the area of Peça 2 on and off.
const CYCLE: &str = r#"local M = {}
function M.on_input(self, action, phase)
    if phase ~= "pressed" then
        return
    end
    if action == "Atacar" then
        self.attr.Contador += 1
        self.attr.Contador += 1
        local copy = scene.get("Peça 1"):clone()
        self.attr.Vida -= 10
        self:after(0.025, M.finish, copy)
    elseif action == "ligar" then
        scene.get("Peça 2").collider.enabled = true
    elseif action == "desligar" then
        scene.get("Peça 2").collider.enabled = false
    end
end
function M.finish(self, copy)
    copy:destroy()
end
return M
"#;
/// The area hits Peça 3 once per activation, asked on the entry and again 0.1 s later.
const AREA: &str = r#"local M = {}
function M.on_area_enter(self, other)
    M.hit(self)
    self:after(0.1, M.hit)
end
function M.hit(self)
    local target = scene.get("Peça 3")
    if self:first_hit(target) then
        target.attr.Vida -= 10
    end
end
return M
"#;
fn cycle_project(n: usize) -> Project {
    let mut p = standard::fixture(n, "static");
    for action in ["ligar", "desligar"] {
        p.input_bindings.insert(action.into(), String::new());
    }
    let owner = &mut p.scenes[0].entities[0];
    owner
        .attributes
        .insert("Contador".into(), Value::Number(0.));
    owner.attributes.insert("Vida".into(), Value::Number(1e9));
    qa::luau(owner, CYCLE);
    p
}
fn main() {
    let sizes: Vec<usize> = std::env::args()
        .nth(1)
        .unwrap_or("100,200,400,800,1600".into())
        .split(',')
        .map(|v| v.parse().unwrap())
        .collect();
    let mut rows = Vec::new();
    for n in sizes {
        let mut project = standard::fixture(n, "hierarchy");
        let scene = &mut project.scenes[0];
        for e in &mut scene.entities {
            e.collider = Some(Collider::default());
        }
        let camera = CameraState::for_scene(scene);
        let limit = Duration::from_secs(3);
        let pick = standard::samples(
            || {
                black_box(oxy_render::pick(scene, &camera, [1280, 720], [640., 360.])).is_some()
                    as usize
            },
            limit,
        );
        let ctx = egui::Context::default();
        let overlay = standard::samples(
            || {
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        black_box(collider_debug::draw(
                            ui,
                            scene,
                            &camera,
                            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 720.)),
                            true,
                            &[],
                            true,
                        ));
                    });
                });
                black_box(output.shapes).len()
            },
            limit,
        );
        let mut clip = Clip::new("Prévia");
        clip.id = "00000000-0000-4000-9000-000000000001".into();
        for e in &scene.entities {
            let mut end = e.transform.clone();
            end.rotation[2] += 0.5;
            clip.tracks.push(Track {
                target: e.id.clone(),
                keyframes: vec![
                    Keyframe {
                        time: 0.,
                        transform: e.transform.clone(),
                        interpolation: Interpolation::Linear,
                    },
                    Keyframe {
                        time: 1.,
                        transform: end,
                        interpolation: Interpolation::Linear,
                    },
                ],
            });
        }
        let preview = standard::samples(
            || {
                let mut preview = scene.clone();
                sample_clip(&mut preview, &clip, 0.37);
                black_box(oxy_render::prepare_scene(&preview, &camera)).len()
            },
            limit,
        );
        let mut structural = scene.clone();
        for e in &mut structural.entities {
            e.transform.scale = [1.; 3];
        }
        let scene = &mut structural;
        let id = scene.entities[15].id.clone();
        let old_parent = scene.entities[15].parent.clone();
        let reparent = standard::samples(
            || {
                scene.reparent(&id, None, true).unwrap();
                scene.reparent(&id, old_parent.clone(), true).unwrap();
                black_box(scene.world_matrix(&id)).unwrap().to_cols_array()[12].to_bits() as usize
            },
            limit,
        );
        let history = history_phases(&project);
        rows.push(serde_json::json!({"entities":n,"pick":pick,"overlay":overlay,"preview_clone_sample_prepare":preview,"reparent_roundtrip":reparent,"history_phases":history}));
    }
    let mut cycles = Vec::new();
    for n in [100, 400] {
        let p = cycle_project(n);
        let mut runtime = qa::runtime(&p);
        let input = oxy_core::runtime::InputFrame {
            released: Default::default(),
            pressed: ["atacar".into()].into(),
            ..Default::default()
        };
        let timing = standard::samples(
            || {
                runtime.advance(oxy_core::runtime::FIXED_DT, &input);
                black_box(runtime.scene()).entities.len()
            },
            Duration::from_secs(3),
        );
        for _ in 0..8 {
            runtime.advance(oxy_core::runtime::FIXED_DT, &Default::default());
        }
        assert_eq!(runtime.scene().entities.len(), n);
        assert!(runtime.logs.is_empty(), "{:?}", runtime.logs);
        cycles.push(serde_json::json!({"entities":n,"sampled_step":timing,"after_drain":runtime.retained_counts(),"attributes":runtime.scene().entities[0].attributes}));
    }
    let mut soak_project = cycle_project(100);
    let target = &mut soak_project.scenes[0].entities[3];
    target.collider = Some(Collider::default());
    target.transform.position = [0.; 3];
    target.attributes.insert("Vida".into(), Value::Number(1e9));
    let area = &mut soak_project.scenes[0].entities[2];
    area.collider = Some(Collider {
        is_trigger: true,
        ..Default::default()
    });
    area.transform.position = [0.; 3];
    qa::luau(area, AREA);
    let mut rt = qa::runtime(&soak_project);
    let mut soak = Vec::new();
    let start = std::time::Instant::now();
    for step in 0..2000 {
        let mut pressed = std::collections::BTreeSet::from(["atacar".into()]);
        if step % 64 == 0 {
            pressed.insert("desligar".into());
        }
        if step % 64 == 1 {
            pressed.insert("ligar".into());
        }
        rt.advance(
            oxy_core::runtime::FIXED_DT,
            &oxy_core::runtime::InputFrame {
                released: Default::default(),
                pressed,
                ..Default::default()
            },
        );
        if step % 200 == 0 {
            soak.push(serde_json::json!({"step":step,"objects":rt.scene().entities.len(),"retained":rt.retained_counts()}));
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "Soak exceeded 30 seconds"
        );
    }
    rt.advance(
        oxy_core::runtime::FIXED_DT,
        &oxy_core::runtime::InputFrame {
            released: Default::default(),
            pressed: ["desligar".into()].into(),
            ..Default::default()
        },
    );
    for _ in 0..10 {
        rt.advance(oxy_core::runtime::FIXED_DT, &Default::default());
    }
    assert_eq!(rt.scene().entities.len(), 100);
    assert!(rt.logs.is_empty(), "{:?}", rt.logs);
    assert_eq!(
        rt.scene().entities[0].attributes["Contador"],
        Value::Number(4000.)
    );
    // One hit for each of the 32 times the area was turned on.
    assert_eq!(
        rt.scene().entities[3].attributes["Vida"],
        Value::Number(1e9 - 320.)
    );
    soak.push(serde_json::json!({"phase":"drained","retained":rt.retained_counts(),"objects":rt.scene().entities.len(),"owner_attributes":rt.scene().entities[0].attributes,"target_attributes":rt.scene().entities[3].attributes,"duration_ns":start.elapsed().as_nanos()}));
    rt.stop();
    soak.push(serde_json::json!({"phase":"stop","retained":rt.retained_counts()}));
    let mut equivalence = Vec::new();
    for mode in ["move", "area_sparse", "area_dense"] {
        let p = standard::fixture(200, mode);
        let mut runtime = oxy_core::runtime::Runtime::new(&p, &p.start_scene).unwrap();
        for _ in 0..60 {
            runtime.advance(
                oxy_core::runtime::FIXED_DT,
                &oxy_core::runtime::InputFrame {
                    released: Default::default(),
                    held: ["mover_direita".into()].into(),
                    ..Default::default()
                },
            );
        }
        equivalence.push(serde_json::json!({"scenario":mode,"entities":runtime.scene().entities.iter().map(|e|(&e.id,&e.parent,&e.transform,&e.attributes)).collect::<Vec<_>>(),"logs":runtime.logs.iter().map(|l|&l.text).collect::<Vec<_>>()}));
    }
    println!("{}",serde_json::to_string_pretty(&serde_json::json!({"method":"CPU only; seed 0; 16-piece chains; all pieces collidable and animated; 3 warmups, up to 101 samples, 3s soft cap; picking and overlays at 1280x720 logical points; preview includes scene clone and actual sampling/preparation; no GPU timing","rows":rows,"cycles":cycles,"soak":soak,"equivalence":equivalence})).unwrap());
}
