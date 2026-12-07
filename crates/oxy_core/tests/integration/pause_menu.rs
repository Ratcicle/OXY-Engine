//! The game with a pause menu of the native QA (examples/support/pause_menu.rs), played without a
//! window: Disparar, the menu that opens with the pause, Continuar and Sair do jogo.
use oxy_core::{
    document::new_id,
    persistence, qa,
    runtime::{FIXED_DT, InputFrame, Runtime},
    script,
};

#[path = "../../examples/support/pause_menu.rs"]
mod game;

fn step(rt: &mut Runtime, pressed: Option<&str>) {
    let input = InputFrame {
        pressed: pressed.into_iter().map(Into::into).collect(),
        ..Default::default()
    };
    rt.advance(FIXED_DT, &input);
}

#[test]
fn the_menu_opens_with_the_pause_and_its_buttons_resume_and_quit() {
    let project = game::fixture();
    let id = |name: &str| {
        let objects = &project.scenes[0].entities;
        objects.iter().find(|e| e.name == name).unwrap().id.clone()
    };
    let mut rt = qa::runtime(&project);
    let shown = |rt: &Runtime| rt.scene().entity(&id("Menu de pausa")).unwrap().visible;
    let fired = |rt: &Runtime| {
        rt.logs
            .iter()
            .filter(|l| l.text == "Disparo · disparo")
            .count()
    };
    step(&mut rt, None);
    assert!(rt.has_pause_menu() && rt.wants_relative_mouse() && !shown(&rt));
    step(&mut rt, Some("disparar"));
    assert_eq!(fired(&rt), 1, "{:?}", rt.logs);
    rt.toggle_game_pause();
    step(&mut rt, None);
    assert!(rt.game_paused() && shown(&rt));
    rt.click(&id("Botão de continuar"));
    step(&mut rt, None);
    assert!(!rt.game_paused() && !shown(&rt) && rt.wants_relative_mouse());
    rt.toggle_game_pause();
    step(&mut rt, None);
    rt.click(&id("Botão de sair"));
    step(&mut rt, None);
    assert!(rt.quit_requested);
    assert_eq!(rt.logs.len(), 1, "{:?}", rt.logs);
}

#[test]
fn the_saved_game_opens_with_its_scripts() {
    let project = game::fixture();
    let root = std::env::temp_dir().join(format!("oxy-pausa-{}", new_id()));
    game::save(&root, &project);
    let path = root.join(persistence::PROJECT_FILE);
    assert_eq!(persistence::load_project(&path).unwrap(), project);
    let scripts = persistence::load_scripts(&root).unwrap();
    let attached = script::attached_paths(&project);
    assert_eq!(attached.len(), 4);
    assert!(attached.iter().all(|path| scripts.files.contains_key(path)));
    std::fs::remove_dir_all(root).unwrap();
}
