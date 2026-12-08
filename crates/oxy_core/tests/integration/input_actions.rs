use oxy_core::{
    document::*,
    editing, input_actions, qa,
    runtime::{FIXED_DT, InputFrame},
};

fn project() -> Project {
    let mut project = editing::blank_project("Entradas", SceneKind::TwoD).unwrap();
    input_actions::create(&mut project, "Minha ação", "K").unwrap();
    let mut object = Entity::new("Responsável", None);
    qa::on(&mut object, "on_input", "print(phase)");
    qa::on(
        &mut object,
        "on_step",
        "if input.held('Minha ação') then print('held') end",
    );
    project.scenes[0].entities.push(object);
    project
}
#[test]
fn press_release_once_held_once_per_fixed_step_and_pause_cancels_pending() {
    let project = project();
    let action = project.input_bindings.keys().next().unwrap().clone();
    let mut rt = qa::runtime(&project);
    let input = InputFrame {
        pressed: [action.clone()].into(),
        held: [action.clone()].into(),
        ..Default::default()
    };
    rt.advance(FIXED_DT * 0.25, &input);
    assert!(rt.logs.is_empty());
    rt.advance(
        FIXED_DT * 2.75,
        &InputFrame {
            held: input.held.clone(),
            ..Default::default()
        },
    );
    assert_eq!(
        rt.logs
            .iter()
            .filter(|l| l.text.ends_with("pressed"))
            .count(),
        1
    );
    assert_eq!(
        rt.logs.iter().filter(|l| l.text.ends_with("held")).count(),
        3
    );
    rt.advance(
        FIXED_DT * 3.,
        &InputFrame {
            released: [action.clone()].into(),
            ..Default::default()
        },
    );
    assert_eq!(
        rt.logs
            .iter()
            .filter(|l| l.text.ends_with("released"))
            .count(),
        1
    );
    let before = rt.logs.clone();
    rt.advance(FIXED_DT * 0.25, &input);
    rt.set_paused(true);
    rt.advance(1., &input);
    rt.set_paused(false);
    rt.advance(FIXED_DT, &InputFrame::default());
    assert_eq!(rt.logs, before);
    assert_eq!(rt.retained_counts(), [0; 4]);
    assert_eq!(rt.script_errors().count(), 0);
}
#[test]
fn action_identity_rename_references_and_controller_bindings() {
    let mut project = project();
    let id = project.input_bindings.keys().next().unwrap().clone();
    let mut controller = Controller::default();
    controller.actions.left = id.clone();
    project.scenes[0].entities[0].controller = Some(controller);
    let objects = project.scenes[0].entities.clone();
    input_actions::rename(&mut project, &id, "Confirmar").unwrap();
    assert_eq!(project.input_bindings.keys().collect::<Vec<_>>(), [&id]);
    assert_eq!(project.input_labels[&id], "Confirmar");
    assert_eq!(project.scenes[0].entities, objects);
    let before = project.clone();
    assert!(
        input_actions::remove(&mut project, &id)
            .unwrap_err()
            .contains("controlador")
    );
    assert_eq!(project, before);
    project.scenes[0].entities[0].controller = None;
    input_actions::remove(&mut project, &id).unwrap();
    assert!(project.input_bindings.is_empty());
}
