//! The game with a pause menu that the native QA of the editor and of the player plays, and an
//! integration test without a window too; only they compile this module.
use oxy_core::{
    document::{Entity, Primitive, Project, SceneKind, UiAnchor, UiElement, UiKind},
    movement_presets::{self, MovementPreset},
    persistence,
    physics3d::{Collider3d, CollisionShape},
    qa,
};
use std::path::Path;

/// On Disparo: each press of the action says "disparo".
const SHOT: &str = r#"--!strict
local Disparo = {}

function Disparo.on_input(_self: Object, action: string, phase: string)
    if action == "Disparar" and phase == "pressed" then
        print("disparo")
    end
end

return Disparo
"#;

/// On the menu's group: shown while the game is paused.
const MENU: &str = r#"--!strict
local Menu = {}

function Menu.on_pause(self: Object, paused: boolean)
    self.visible = paused
end

return Menu
"#;

const RESUME: &str = r#"--!strict
local Continuar = {}

function Continuar.on_click(_self: Object)
    game.resume()
end

return Continuar
"#;

const QUIT: &str = r#"--!strict
local Sair = {}

function Sair.on_click(_self: Object)
    game.quit()
end

return Sair
"#;

/// A first-person character on a floor (the camera holds the mouse) with a pause menu: a hidden
/// group that the pause shows and the return hides, holding a dimmed screen, a panel (an image
/// without an image), a title, Continuar and Sair do jogo; and a see-through frame in a
/// corner. Disparar, on the left mouse button, logs "disparo": a click that reaches the game
/// as a mouse action shows in the logs.
pub fn fixture() -> Project {
    let mut project = Project::new("Jogo com pausa");
    project.scenes[0].kind = SceneKind::ThreeD;
    project.scenes[0].name = "Sala".into();
    let start = project.start_scene.clone();
    let preset = MovementPreset::FirstPerson;
    movement_presets::create(&mut project, &start, preset, [0., 0.02, 0.].into()).unwrap();
    project
        .input_bindings
        .insert("disparar".into(), "MouseLeft".into());
    project
        .input_labels
        .insert("disparar".into(), "Disparar".into());
    let mut floor = Entity::new("Piso", Some(Primitive::Cube));
    floor.transform.position = [0., -0.5, 0.];
    floor.dimensions = [16., 1., 18.];
    floor.material.color = [0.22, 0.26, 0.3, 1.];
    floor.physics3d = Some(Collider3d {
        shape: CollisionShape::Box {
            size: floor.dimensions,
        },
        ..Default::default()
    });
    let mut shooter = Entity::new("Disparo", None);
    qa::luau(&mut shooter, SHOT);
    let mut menu = Entity::new("Menu de pausa", None);
    menu.visible = false;
    qa::luau(&mut menu, MENU);
    // Named apart from what they show, so the Hierarquia never repeats a button's text.
    let element =
        |name: &str, shown: &str, kind, size: [f32; 2], y: f32, color: [f32; 4], layer| {
            let mut entity = Entity::new(name, None);
            entity.parent = Some(menu.id.clone());
            entity.layer = layer;
            entity.ui = Some(UiElement {
                kind,
                anchor: UiAnchor::Center,
                position: [0., y],
                size,
                text: shown.into(),
                color,
                ..Default::default()
            });
            entity
        };
    let white = [1.; 4];
    let dim = element(
        "Escurecer",
        "",
        UiKind::Image,
        [4000., 4000.],
        0.,
        [0.03, 0.04, 0.05, 0.55],
        0,
    );
    let panel = element(
        "Fundo do menu",
        "",
        UiKind::Image,
        [360., 260.],
        0.,
        [0.06, 0.08, 0.11, 0.86],
        1,
    );
    let title = element(
        "Título",
        "Pausado",
        UiKind::Text,
        [104., 56.],
        -82.,
        white,
        2,
    );
    let mut resume = element(
        "Botão de continuar",
        "Continuar",
        UiKind::Button,
        [240., 42.],
        -8.,
        white,
        2,
    );
    qa::luau(&mut resume, RESUME);
    let mut quit = element(
        "Botão de sair",
        "Sair do jogo",
        UiKind::Button,
        [240., 42.],
        50.,
        white,
        2,
    );
    qa::luau(&mut quit, QUIT);
    // A see-through frame in the corner, always shown: an image without an image as well.
    let mut frame = Entity::new("Moldura", None);
    // Under the menu's dimmed screen.
    frame.layer = -1;
    frame.ui = Some(UiElement {
        kind: UiKind::Image,
        anchor: UiAnchor::TopRight,
        position: [16., 16.],
        size: [220., 64.],
        color: [0.24, 0.79, 0.65, 0.35],
        ..Default::default()
    });
    project.scenes[0]
        .entities
        .extend([floor, shooter, menu, dim, panel, title, resume, quit, frame]);
    oxy_core::document::validate_project(&project).unwrap();
    project
}

/// Writes `project`, the [`fixture`], and its scripts in the folder `root`.
pub fn save(root: &Path, project: &Project) {
    persistence::save_project(&root.join(persistence::PROJECT_FILE), project).unwrap();
    for (path, script) in &qa::sources(project).files {
        persistence::write_script(root, path, &script.text, false).unwrap();
    }
}
