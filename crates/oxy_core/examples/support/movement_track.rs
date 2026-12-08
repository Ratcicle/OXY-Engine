//! The short first-person track that the native QA of the editor and of the player walks, and an
//! integration test without a window too; only they compile this module.
use oxy_core::{
    character::MovementProfile,
    document::{Entity, Primitive, Project, SceneKind, Value, validate_project},
    movement_presets::{self, MovementPreset},
    persistence,
    physics3d::{Collider3d, CollisionShape},
    qa,
};
use std::path::Path;

/// Where the runner starts, at the feet.
pub const START: [f32; 3] = [0., 0.02, 4.];

/// On the runner and on the thin area under the track: R, or a fall, brings the runner back to
/// the checkpoint, looking as it was there.
const RETURN: &str = r#"--!strict
local Volta = {}

local function voltar(quem: Object)
    local ok, motivo = quem.character:teleport(quem.attr.Destino, {
        search = 0.5,
        look = quem.attr["Olhar salvo"],
    })
    if not ok then
        print("O destino da volta está ocupado:", motivo)
    end
end

function Volta.on_input(self: Object, action: string, phase: string)
    if action == "Voltar ao checkpoint" and phase == "pressed" and self:has_component("character") then
        voltar(self)
    end
end

function Volta.on_area_enter(_self: Object, other: Object)
    voltar(other)
end

return Volta
"#;

/// On the checkpoint's area: who goes through it comes back there.
const CHECKPOINT: &str = r#"--!strict
local Marco = {}

function Marco.on_area_enter(self: Object, other: Object)
    other.attr.Destino = other.character.position
    other.attr["Olhar salvo"] = other.character.look
    other.attr.Checkpoint = self.name
end

return Marco
"#;

fn cube(name: &str, position: [f32; 3], size: [f32; 3], color: [f32; 4]) -> Entity {
    let mut e = Entity::new(name, Some(Primitive::Cube));
    e.transform.position = position;
    e.dimensions = size;
    e.material.color = color;
    e.physics3d = Some(Collider3d {
        shape: CollisionShape::Box { size },
        ..Default::default()
    });
    e
}

fn area(name: &str, position: [f32; 3], size: [f32; 3]) -> Entity {
    let mut e = cube(name, position, size, [1.; 4]);
    e.primitive = None;
    e.physics3d.as_mut().unwrap().sensor = true;
    e
}

/// The track: WASD walks from the start, up a ramp of 20 degrees, to a terrace with a checkpoint;
/// the camera holds the mouse and V changes it between first and third person; R, or a fall,
/// brings back to the checkpoint. A stair beside the ramp and the frame of the checkpoint are
/// there to be seen. The project is of the old layout, so its first save organizes it.
pub fn fixture() -> Project {
    let mut p = Project::new("Pista de teste");
    p.scenes[0].kind = SceneKind::ThreeD;
    p.scenes[0].name = "Pista".into();
    let scene = p.start_scene.clone();
    let preset = MovementPreset::FirstPerson;
    let body = movement_presets::create(&mut p, &scene, preset, START.into()).unwrap();
    p.input_bindings.insert("voltar".into(), "R".into());
    p.input_labels
        .insert("voltar".into(), "Voltar ao checkpoint".into());
    let runner = p.scenes[0].entity_mut(&body).unwrap();
    let character = runner.character3d.as_mut().unwrap();
    character.apply_profile(MovementProfile::Parkour);
    runner.attributes.extend([
        ("Checkpoint".into(), Value::Text("Início".into())),
        ("Destino".into(), Value::Vector3(START)),
        ("Olhar salvo".into(), Value::Vector3([0.; 3])),
    ]);
    qa::luau(runner, RETURN);

    let mut ramp = cube(
        "Rampa · 20 graus",
        [0., 1.6, -14.],
        [5., 0.35, 10.],
        [0.35, 0.42, 0.51, 1.],
    );
    ramp.transform.rotation[0] = 20_f32.to_radians();
    let mut checkpoint = area("Terraço", [0., 4.8, -22.], [8., 2.8, 0.12]);
    qa::luau(&mut checkpoint, CHECKPOINT);
    let mut fall = area("Queda", [0., -5., -20.], [130., 0.02, 160.]);
    qa::luau(&mut fall, RETURN);
    let objects = &mut p.scenes[0].entities;
    objects.extend([
        cube(
            "Piso inicial",
            [0., -0.5, 0.],
            [16., 1., 18.],
            [0.22, 0.26, 0.3, 1.],
        ),
        ramp,
        cube(
            "Piso do terraço",
            [0., 2.95, -25.],
            [12., 0.6, 14.],
            [0.28, 0.36, 0.45, 1.],
        ),
    ]);
    objects.extend((1..=16).map(|step| {
        let n = step as f32;
        cube(
            &format!("Degrau {step}"),
            [-5.5, n * 0.1, -7.9 - n * 0.6],
            [2.5, n * 0.2, 0.6],
            [0.43, 0.5, 0.6, 1.],
        )
    }));
    for (name, position, size) in [
        ("Marco esquerdo", [-4., 0., 0.], [0.12, 2.8, 0.12]),
        ("Marco direito", [4., 0., 0.], [0.12, 2.8, 0.12]),
        ("Travessa do marco", [0., 1.4, 0.], [8., 0.12, 0.12]),
    ] {
        let mut piece = cube(name, position, size, [0.18, 0.65, 0.7, 1.]);
        piece.physics3d = None;
        piece.parent = Some(checkpoint.id.clone());
        objects.push(piece);
    }
    objects.extend([checkpoint, fall]);
    validate_project(&p).unwrap();
    p
}

/// Writes `project`, a [`fixture`], and its scripts in the folder `root`.
pub fn save(root: &Path, project: &Project) {
    persistence::save_project(&root.join(persistence::PROJECT_FILE), project).unwrap();
    for (path, script) in &qa::sources(project).files {
        persistence::write_script(root, path, &script.text, false).unwrap();
    }
}
