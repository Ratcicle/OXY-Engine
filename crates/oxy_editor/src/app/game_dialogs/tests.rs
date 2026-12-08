//! Ações de entrada and Variáveis do jogo opened by the Projeto menu, in the whole editor without
//! a window.
use super::*;
use crate::app::headless::Headless;
use egui::{Event, Key, Modifiers, Pos2};
use oxy_core::{animation::Clip, document::Primitive, guide_recipes};

const INPUTS: &str = "Ações de entrada…";
const VARIABLES: &str = "Variáveis do jogo…";
const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

fn rest(h: &mut Headless) {
    for _ in 0..20 {
        h.frame(Vec::new());
    }
}
/// The middle of each text drawn, in the order of the drawing.
fn drawn(h: &Headless) -> Vec<(String, Pos2)> {
    fn read(shape: &egui::Shape, found: &mut Vec<(String, Pos2)>) {
        match shape {
            egui::Shape::Text(text) => found.push((
                text.galley.text().to_owned(),
                text.visual_bounding_rect().center(),
            )),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| read(shape, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &h.shapes {
        read(&clipped.shape, &mut found);
    }
    found
}
fn click_at(h: &mut Headless, at: Pos2) {
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(vec![h.button(at, true)]);
    h.frame(vec![h.button(at, false)]);
    rest(h);
}
/// Clicks the text drawn last that says this: the one in front.
fn click(h: &mut Headless, text: &str) {
    let texts = drawn(h);
    let found = texts.iter().rev().find(|(drawn, _)| drawn == text);
    let at = found
        .unwrap_or_else(|| panic!("no {text}: {:?}", h.texts))
        .1;
    click_at(h, at);
}
fn click_control(h: &mut Headless, name: &str) {
    let at = h.control(name).unwrap_or_else(|| panic!("no {name}"));
    click_at(h, at.center());
}
/// Clicks Projeto in the top bar, the first drawn: the Properties have a card with the name.
fn open_menu(h: &mut Headless) {
    let texts = drawn(h);
    let menu = texts.iter().find(|(text, _)| text == "Projeto").unwrap().1;
    assert!(menu.y < crate::theme::TOPBAR_HEIGHT);
    click_at(h, menu);
}
fn from_menu(h: &mut Headless, item: &str) {
    open_menu(h);
    click(h, item);
}
/// Whether Ações de entrada and Variáveis do jogo are open.
fn opened(h: &Headless) -> (bool, bool) {
    let dialogs = &h.editor.game_dialogs;
    (dialogs.inputs, dialogs.variables_open())
}

/// The copy of a recipe of the Guia, open from its folder.
fn recipe(key: &str) -> (Headless, PathBuf) {
    let root = std::env::temp_dir().join(format!("oxy-dialogos-{}", new_id()));
    let path = guide_recipes::write_script_recipe(key, &root).unwrap();
    let mut h = Headless::new(Project::new("Vazio"), Default::default(), None);
    h.editor.open(path);
    h.editor.home.visible = false;
    rest(&mut h);
    (h, root)
}

/// A model with an animation, open in the Estúdio's Animação.
fn animated() -> (Headless, Id) {
    let mut project = oxy_core::editing::blank_project("Boneco", SceneKind::ThreeD).unwrap();
    let mut model = Entity::new("Boneco", Some(Primitive::Cube));
    model.clips.push(Clip::new("Andar"));
    let id = model.id.clone();
    project.scenes[0].entities.push(model);
    let mut h = Headless::new(project, Default::default(), None);
    h.editor.select(Some(id.clone()));
    h.editor.studio.focus = Some(id.clone());
    h.editor.set_tab(Tab::Studio);
    h.editor.studio.tab = StudioTab::Animation;
    rest(&mut h);
    (h, id)
}

#[test]
fn the_top_bar_has_cena_and_estudio_and_the_menu_the_approved_items() {
    let (mut h, root) = recipe("01-primeira-mensagem");
    let top: Vec<String> = drawn(&h)
        .into_iter()
        .filter(|(_, at)| at.y < crate::theme::TOPBAR_HEIGHT)
        .map(|(text, _)| text)
        .collect();
    let has = |text: &str| top.iter().any(|drawn| drawn == text);
    assert!(has("Cena") && has("Estúdio") && !has("Lógica"), "{top:?}");
    let before = h.texts.clone();
    open_menu(&mut h);
    let items = [
        "Novo projeto",
        "Abrir projeto…",
        "Salvar   Ctrl+S",
        "Exportar jogo…",
        INPUTS,
        VARIABLES,
        "Importar PNG…",
        "Importar WAV…",
        "Esvaziar lixeira do projeto",
        "Tela inicial",
    ];
    let texts = drawn(&h);
    let rows: Vec<f32> = items
        .iter()
        .map(|item| {
            assert!(!before.iter().any(|text| text == item), "{item}");
            let found = texts.iter().find(|(text, _)| text == item);
            found.unwrap_or_else(|| panic!("no {item}: {texts:?}")).1.y
        })
        .collect();
    assert!(rows.is_sorted(), "{rows:?}");
    // The separators: the gaps after these items are wider than every other one.
    let mut gaps = [Vec::new(), Vec::new()];
    for (item, pair) in items.iter().zip(rows.windows(2)) {
        let ends = ["Exportar jogo…", VARIABLES, "Esvaziar lixeira do projeto"].contains(item);
        gaps[usize::from(ends)].push(pair[1] - pair[0]);
    }
    let widest = gaps[0].iter().copied().fold(0., f32::max);
    assert_eq!(gaps[1].len(), 3);
    assert!(gaps[1].iter().all(|gap| *gap > widest + 2.), "{gaps:?}");
    drop(h);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn from_the_estudio_the_dialogs_stop_the_animation_and_keep_the_provisional_pose() {
    for (item, close) in [
        (INPUTS, "Fechar ações de entrada"),
        (VARIABLES, "Fechar variáveis do jogo"),
    ] {
        let (mut h, id) = animated();
        h.editor.studio.animation.preview = true;
        h.editor.studio.playing = true;
        h.frame(Vec::new());
        assert!(h.editor.studio.playing, "{item}");
        from_menu(&mut h, item);
        assert!(!h.editor.studio.playing, "{item}");
        assert_eq!(opened(&h), (item == INPUTS, item == VARIABLES));
        click_control(&mut h, close);
        assert_eq!(opened(&h), (false, false));

        let mut pose = h.editor.scene().entity(&id).unwrap().transform.clone();
        pose.position[0] += 2.;
        h.editor.set_animation_draft_transform(&id, pose.clone());
        rest(&mut h);
        let (before, at) = (
            h.editor.state.project.clone(),
            h.editor.studio.animation.time,
        );
        from_menu(&mut h, item);
        assert_eq!(opened(&h), (item == INPUTS, item == VARIABLES));
        // An edit of the dialog and its Ctrl+Z are the project's: the pose is none of theirs.
        let (hint, create) = if item == INPUTS {
            ("Nome da nova ação", "Criar ação")
        } else {
            ("Nome da nova variável", "Criar variável")
        };
        click(&mut h, hint);
        h.frame(vec![Event::Text("Pontos".into())]);
        click(&mut h, create);
        click_control(&mut h, close);
        assert_ne!(h.editor.state.project, before, "{item}");
        assert_eq!(h.steps(), (1, false), "{item}");
        let drafts = |h: &Headless| h.editor.studio.animation.drafts.clone();
        assert_eq!(drafts(&h).get(&id), Some(&pose), "{item}");
        h.key(Key::Z, CTRL);
        rest(&mut h);
        assert_eq!(h.editor.state.project, before, "{item}");
        assert_eq!(h.steps(), (0, false), "{item}");
        assert_eq!(drafts(&h).get(&id), Some(&pose), "{item}");
        assert_eq!(h.editor.studio.animation.time, at);
        assert!(h.editor.tab == Tab::Studio && h.editor.studio.tab == StudioTab::Animation);
    }
}

#[test]
fn a_mesh_operation_refuses_the_dialogs_until_it_ends() {
    let (mut h, _) = animated();
    h.editor.studio.tab = StudioTab::Model;
    rest(&mut h);
    h.editor.begin_curve();
    rest(&mut h);
    assert!(h.editor.mesh_operation_active());
    h.editor.open_input_actions();
    h.editor.open_variables();
    rest(&mut h);
    assert_eq!(opened(&h), (false, false));
    assert!(h.editor.mesh_operation_active());
    let why = "Termine o gesto de modelagem ou pressione Esc antes.";
    assert!(h.notices().any(|notice| notice.contains(why)));
    h.key(Key::Escape, Modifiers::NONE);
    rest(&mut h);
    assert!(!h.editor.mesh_operation_active());
    from_menu(&mut h, VARIABLES);
    assert_eq!(opened(&h), (false, true));
}

#[test]
fn the_dialogs_pause_the_test_and_name_the_scripts_that_use_each_item() {
    let (mut h, root) = recipe("01-primeira-mensagem");
    h.editor.start();
    rest(&mut h);
    let paused = |h: &Headless| h.editor.play.runtime.as_ref().map(|rt| rt.paused);
    assert_eq!(paused(&h), Some(false));
    from_menu(&mut h, INPUTS);
    assert_eq!(paused(&h), Some(true));
    assert!(!h.editor.play.capture);
    assert!(h.shows("mensagem.luau"), "{:?}", h.texts);
    click_control(&mut h, "Excluir ação Mostrar mensagem");
    assert!(h.shows("Excluir a ação Mostrar mensagem? Estes scripts a usam:"));
    assert!(h.shows("mensagem.luau, linha 7"), "{:?}", h.texts);
    assert_eq!(h.editor.state.project.input_bindings.len(), 1);
    h.stop_test();
    drop(h);
    std::fs::remove_dir_all(root).unwrap();

    let (mut h, root) = recipe("14-recorde-salvo");
    from_menu(&mut h, VARIABLES);
    assert!(h.shows("chegada.luau") && h.shows("Progresso do teste"));
    click_control(&mut h, "Excluir variável Melhor tempo");
    assert!(h.shows("Excluir a variável Melhor tempo? Estes scripts a usam:"));
    let lines = "chegada.luau, linhas 10, 22 e 24";
    assert!(h.shows(lines), "{:?}", h.texts);
    click_control(&mut h, "Confirmar exclusão da variável");
    assert!(h.editor.state.project.variables.is_empty());
    assert_eq!(h.undo_label(), Some("Excluir variável do jogo"));
    drop(h);
    std::fs::remove_dir_all(root).unwrap();
}

/// A script that does not compile now still uses what it named when last read; one that never
/// compiled may use anything, and the dialogs do not say that no script uses an item.
#[test]
fn a_script_with_an_error_does_not_make_an_item_unused() {
    let (mut h, root) = recipe("14-recorde-salvo");
    let chegada = h.editor.script_status.files.iter();
    let chegada = chegada.clone().find(|path| path.ends_with("chegada.luau"));
    let chegada = h.editor.project_root().unwrap().join(chegada.unwrap());
    let text = std::fs::read_to_string(&chegada).unwrap();
    let broken = format!("local x = {{\n{text}");
    std::fs::write(&chegada, &broken).unwrap();
    h.editor.script_status.look_again();
    from_menu(&mut h, VARIABLES);
    assert!(!h.editor.script_status.all_read());
    click_control(&mut h, "Excluir variável Melhor tempo");
    assert!(h.shows("Excluir a variável Melhor tempo? Estes scripts a usam:"));
    click_control(&mut h, "Fechar variáveis do jogo");

    // Broken since the opening.
    h.editor.script_status = Default::default();
    rest(&mut h);
    let action = input_actions::create(&mut h.editor.state.project, "Voar", "V").unwrap();
    assert!(h.editor.state.project.input_bindings.contains_key(&action));
    from_menu(&mut h, VARIABLES);
    assert!(!h.shows("não usada"), "{:?}", h.texts);
    click_control(&mut h, "Excluir variável Melhor tempo");
    let none = "Nenhum script que a OXY conseguiu ler a usa.";
    let question = format!("Excluir a variável Melhor tempo? {none}");
    assert!(h.shows(&question), "{:?}", h.texts);
    click_control(&mut h, "Fechar variáveis do jogo");
    from_menu(&mut h, INPUTS);
    click_control(&mut h, "Excluir ação Voar");
    let question = format!("Excluir a ação Voar? {none}");
    assert!(h.shows(&question), "{:?}", h.texts);
    drop(h);
    std::fs::remove_dir_all(root).unwrap();
}

/// F2 renames the animation in the Estúdio, not the one behind an open dialog.
#[test]
fn f2_waits_for_the_dialog_to_close() {
    for (item, close) in [
        (INPUTS, "Fechar ações de entrada"),
        (VARIABLES, "Fechar variáveis do jogo"),
    ] {
        let (mut h, _) = animated();
        from_menu(&mut h, item);
        // Read at once: the dialog takes the focus from the name's field, which ends the rename.
        h.key(Key::F2, Modifiers::NONE);
        assert!(!h.editor.qa_renaming_animation(), "{item}");
        click_control(&mut h, close);
        h.key(Key::F2, Modifiers::NONE);
        assert!(h.editor.qa_renaming_animation(), "{item}");
    }
}

#[test]
fn the_actions_of_the_selected_controller_are_in_the_dialog() {
    let (mut h, root) = recipe("02-porta-com-chave");
    const CARD: &str = "Controlador do objeto selecionado";
    h.editor.select(None);
    from_menu(&mut h, INPUTS);
    assert!(!h.shows(CARD));
    click_control(&mut h, "Fechar ações de entrada");
    let mut objects = h.editor.scene().entities.iter();
    let player = objects.find(|e| e.controller.is_some()).unwrap().id.clone();
    h.editor.select(Some(player));
    from_menu(&mut h, INPUTS);
    assert!(h.shows(CARD) && h.shows("Pular"), "{:?}", h.texts);
    drop(h);
    std::fs::remove_dir_all(root).unwrap();
}

/// The shortcuts of the editor wait only while a text is typed: a button that a click left
/// focused holds no key.
#[test]
fn only_a_focused_text_holds_the_shortcuts() {
    let ctx = egui::Context::default();
    let mut text = String::new();
    let mut typing = |typed: bool| {
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let button = ui.button("Botão");
                let field = ui.text_edit_singleline(&mut text);
                if typed { field } else { button }.request_focus();
            });
        });
        oxy_render::input::text_input_active(&ctx)
    };
    for typed in [false, true, false] {
        typing(typed);
        assert_eq!(typing(typed), typed);
    }
}
