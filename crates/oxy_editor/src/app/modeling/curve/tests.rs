use super::tool::{Field, Frame, Kind, Origin};
use super::*;
use glam::{Mat4, Vec2};

/// A project with a piece "Violão" to draw in, of a model when `model` says so.
fn desk(model: bool) -> (Project, String, Id) {
    let mut project = Project::new("Curvas");
    let scene = project.start_scene.clone();
    let mut piece = Entity::new("Violão", None);
    if model {
        piece.model_source = Some("modelo-violao".into());
    }
    let id = piece.id.clone();
    project.scene_mut(&scene).unwrap().entities.push(piece);
    (project, scene, id)
}

fn session(parent: &Id) -> Session {
    Session {
        tool: CurveTool::new(Some(Frame::new(
            CameraView::Front,
            Vec3::ZERO,
            Origin::Camera,
        ))),
        parent: parent.clone(),
        loose: false,
        candidate: oxy_core::document::new_id(),
        selection: Selection::default(),
        selected: Some(parent.clone()),
        components: Components::default(),
        pointer: Default::default(),
        ask_mirror: false,
    }
}

/// The guitar half of the walkthrough, drawn in the open tool.
fn draw_guitar(modeling: &mut ModelState) {
    let tool = &mut modeling.curve.as_mut().unwrap().tool;
    let mut settings = *tool.settings();
    settings.mirror = true;
    tool.set_settings(settings, None);
    for [x, y] in [
        [0., 0.25],
        [0.08, 0.22],
        [0.15, 0.12],
        [0.10, 0.0],
        [0.19, -0.12],
        [0.14, -0.22],
        [0., -0.26],
    ] {
        tool.add_point(Vec2::new(x, y)).unwrap();
    }
}

/// What the end of an idle frame does with the pending step.
fn idle_frame(
    modeling: &ModelState,
    history: &mut CommandHistory,
    project: &Project,
    images: &mut TextureCache,
) {
    if let Some(committed) = close_pending_step(modeling, history, project, images) {
        committed.unwrap();
    }
}

#[test]
fn the_step_of_the_drawing_stays_pending_until_aplicar_or_esc() {
    let (mut project, _, parent) = desk(false);
    let mut images = TextureCache::default();
    let mut history = CommandHistory::default();
    let mut modeling = ModelState::default();
    open(
        &mut modeling,
        &mut history,
        &project,
        &images,
        session(&parent),
    );
    assert!(
        modeling.operation_active(),
        "every guard of a mesh operation holds"
    );
    idle_frame(&modeling, &mut history, &project, &mut images);
    assert!(
        history.is_pending(),
        "an idle frame must not commit the drawing"
    );
    // One point and Esc: nothing reached the undo.
    let tool = &mut modeling.curve.as_mut().unwrap().tool;
    tool.add_point(Vec2::new(0.1, 0.1)).unwrap();
    let closed = cancel(&mut modeling, &mut history, &mut project, &mut images).unwrap();
    assert_eq!(closed.selected, Some(parent), "the selection comes back");
    assert!(!history.is_pending() && history.undo_len() == 0);
    assert!(!modeling.operation_active());
    idle_frame(&modeling, &mut history, &project, &mut images);
    assert_eq!(history.undo_len(), 0);
    // The point is kept for "Reabrir a última curva".
    let memory = modeling.curve_memory.as_ref().unwrap();
    assert_eq!(memory.drawing.points.len(), 1);
}

#[test]
fn aplicar_makes_one_piece_in_one_step_inside_the_open_piece() {
    let (mut project, scene, parent) = desk(true);
    let mut images = TextureCache::default();
    let mut history = CommandHistory::default();
    let mut modeling = ModelState::default();
    open(
        &mut modeling,
        &mut history,
        &project,
        &images,
        session(&parent),
    );
    draw_guitar(&mut modeling);
    let id = apply(&mut modeling, &mut project, &scene).unwrap();
    // The tool is out before the commit, which then goes through.
    assert!(modeling.curve.is_none());
    idle_frame(&modeling, &mut history, &project, &mut images);
    assert_eq!(history.undo_len(), 1);
    assert!(!history.is_pending());
    let piece = project.scene(&scene).unwrap().entity(&id).unwrap().clone();
    assert_eq!(piece.name, "Placa");
    assert_eq!(piece.parent.as_deref(), Some(parent.as_str()));
    assert_eq!(piece.model_source.as_deref(), Some("modelo-violao"));
    assert!(piece.primitive.is_none() && piece.dimensions == [1.; 3]);
    let mesh = piece.mesh.as_ref().unwrap();
    assert_eq!(
        (mesh.data().faces.len(), mesh.data().vertices.len()),
        (38, 72)
    );
    // The pivot is on the middle line, in the middle of the thickness.
    assert!(piece.transform.position[0].abs() < 1e-6);
    assert!(piece.transform.position[2].abs() < 1e-6);
    // One Ctrl+Z takes the piece away and Ctrl+Shift+Z brings it back.
    history.undo(&mut project, &mut images).unwrap();
    assert!(project.scene(&scene).unwrap().entity(&id).is_none());
    history.redo(&mut project, &mut images).unwrap();
    let back = project.scene(&scene).unwrap().entity(&id).unwrap();
    assert_eq!(back.mesh.as_ref().unwrap().revision(), mesh.revision());
    // Applied, the curve can be reopened.
    assert_eq!(
        modeling.curve_memory.as_ref().unwrap().drawing.points.len(),
        7
    );
}

/// A "Violão" inside a group "Mesa", both moved, turned and scaled, with a model of its own
/// on the group when `model` says so.
fn nested_desk(model: bool) -> (Project, String, Id, Id) {
    let mut project = Project::new("Curvas");
    let scene = project.start_scene.clone();
    let mut group = Entity::new("Mesa", None);
    group.transform.position = [1., 2., 3.];
    group.transform.scale = [2., 2., 2.];
    if model {
        group.model_source = Some("modelo-mesa".into());
    }
    let mut piece = Entity::new("Violão", None);
    piece.parent = Some(group.id.clone());
    piece.transform.position = [0.5, 0., 0.];
    piece.transform.rotation = [0., 0.3, 0.];
    piece.model_source = Some("modelo-violao".into());
    let (group_id, id) = (group.id.clone(), piece.id.clone());
    project
        .scene_mut(&scene)
        .unwrap()
        .entities
        .extend([group, piece]);
    (project, scene, group_id, id)
}

/// The world positions of the vertices of `id`, in their order.
fn world_vertices(project: &Project, scene: &str, id: &str) -> Vec<Vec3> {
    let scene = project.scene(scene).unwrap();
    let world = scene.world_matrix(id).unwrap();
    let entity = scene.entity(id).unwrap();
    entity
        .mesh
        .as_ref()
        .unwrap()
        .data()
        .vertices
        .iter()
        .map(|v| world.transform_point3(Vec3::from(v.position)))
        .collect()
}

/// Draws the guitar in a new tool on `parent`, inside it or loose, and applies it.
fn apply_guitar(project: &mut Project, scene: &str, parent: &Id, loose: bool) -> Id {
    let images = TextureCache::default();
    let mut history = CommandHistory::default();
    let mut modeling = ModelState::default();
    let mut drawing = session(parent);
    drawing.loose = loose;
    open(&mut modeling, &mut history, project, &images, drawing);
    draw_guitar(&mut modeling);
    apply(&mut modeling, project, scene).unwrap()
}

#[test]
fn a_loose_piece_goes_beside_the_open_piece_where_it_was_drawn() {
    // Inside a group: beside the open piece, in the group and of the group's model.
    let (mut inside, scene, _, parent) = nested_desk(true);
    let kept = apply_guitar(&mut inside, &scene, &parent, false);
    let (mut beside, scene_b, group, parent_b) = nested_desk(true);
    let loose = apply_guitar(&mut beside, &scene_b, &parent_b, true);
    let piece = beside.scene(&scene_b).unwrap().entity(&loose).unwrap();
    assert_eq!(piece.parent.as_deref(), Some(group.as_str()));
    assert_eq!(piece.model_source.as_deref(), Some("modelo-mesa"));
    // The same piece in the world, wherever it went.
    let a = world_vertices(&inside, &scene, &kept);
    let b = world_vertices(&beside, &scene_b, &loose);
    assert_eq!(a.len(), b.len());
    for (a, b) in a.iter().zip(&b) {
        assert!(a.distance(*b) < 1e-4, "{a} drawn, {b} applied loose");
    }
    // At the root of the scene: an object of its own, of no model.
    let (mut project, scene, parent) = desk(true);
    let id = apply_guitar(&mut project, &scene, &parent, true);
    let piece = project.scene(&scene).unwrap().entity(&id).unwrap();
    assert_eq!(piece.parent, None);
    assert_eq!(piece.model_source, None);
}

#[test]
fn aplicar_with_the_open_piece_gone_keeps_the_tool() {
    let (mut project, scene, parent) = desk(false);
    let images = TextureCache::default();
    let mut history = CommandHistory::default();
    let mut modeling = ModelState::default();
    open(
        &mut modeling,
        &mut history,
        &project,
        &images,
        session(&parent),
    );
    draw_guitar(&mut modeling);
    project.scene_mut(&scene).unwrap().entities.clear();
    assert!(apply(&mut modeling, &mut project, &scene).is_err());
    assert!(modeling.curve.is_some(), "the drawing stays open");
    assert!(project.scene(&scene).unwrap().entities.is_empty());
}

#[test]
fn aplicar_before_the_curve_has_a_result_keeps_the_tool_and_says_why() {
    let (mut project, scene, parent) = desk(false);
    let images = TextureCache::default();
    let mut history = CommandHistory::default();
    let mut modeling = ModelState::default();
    open(
        &mut modeling,
        &mut history,
        &project,
        &images,
        session(&parent),
    );
    let tool = &mut modeling.curve.as_mut().unwrap().tool;
    for at in [Vec2::ZERO, Vec2::X, Vec2::Y] {
        tool.add_point(at).unwrap();
    }
    assert_eq!(
        apply(&mut modeling, &mut project, &scene),
        Err("3 pontos · clique no primeiro ponto para fechar".into())
    );
    assert!(modeling.curve.is_some() && history.is_pending());
    assert_eq!(project.scene(&scene).unwrap().entities.len(), 1);
    // Closed, it applies as a Placa; a Torno is named for what it is.
    let tool = &mut modeling.curve.as_mut().unwrap().tool;
    tool.close();
    let mut settings = *tool.settings();
    settings.kind = Kind::Lathe;
    tool.set_settings(settings, None);
    // Closed and touching the axis, it is no profile: refused, and the tool stays.
    assert!(apply(&mut modeling, &mut project, &scene).is_err());
    let tool = &mut modeling.curve.as_mut().unwrap().tool;
    tool.undo();
    let id = apply(&mut modeling, &mut project, &scene).unwrap();
    assert_eq!(
        project.scene(&scene).unwrap().entity(&id).unwrap().name,
        "Placa"
    );
}

#[test]
fn a_piece_drawn_under_a_turned_and_stretched_parent_lies_where_it_was_drawn() {
    let (mut project, scene, parent) = desk(false);
    {
        let entity = project
            .scene_mut(&scene)
            .unwrap()
            .entity_mut(&parent)
            .unwrap();
        entity.transform.position = [0.3, -0.2, 0.5];
        entity.transform.rotation = [0., 0.5, 0.];
        entity.transform.scale = [1., 2., 1.];
    }
    let mut modeling = ModelState::default();
    let mut history = CommandHistory::default();
    let images = TextureCache::default();
    open(
        &mut modeling,
        &mut history,
        &project,
        &images,
        session(&parent),
    );
    draw_guitar(&mut modeling);
    let tool = &mut modeling.curve.as_mut().unwrap().tool;
    let mut settings = *tool.settings();
    settings.thickness = Some(0.);
    tool.set_settings(settings, Some(Field::Thickness));
    let outline = tool.refresh(Some(Mat4::IDENTITY)).outline.clone();
    let id = apply(&mut modeling, &mut project, &scene).unwrap();
    let scene = project.scene(&scene).unwrap();
    let world = scene.world_matrix(&id).unwrap();
    let mesh = scene.entity(&id).unwrap().mesh.clone().unwrap();
    assert_eq!(mesh.data().vertices.len(), outline.len());
    for vertex in &mesh.data().vertices {
        let at = world.transform_point3(Vec3::from(vertex.position));
        assert!(at.z.abs() < 1e-5, "{at}");
        assert!(
            outline.iter().any(|p| p.distance(at.truncate()) < 1e-5),
            "{at} is not on the outline"
        );
    }
}

#[test]
fn a_shape_made_inside_a_piece_of_a_model_belongs_to_the_model() {
    let (mut project, scene, parent) = desk(true);
    let scene = project.scene_mut(&scene).unwrap();
    // What create_primitive does with the shape it adds under the piece.
    let mut cube = Entity::new("Cubo", Some(Primitive::Cube));
    cube.parent = Some(parent.clone());
    let cube_id = cube.id.clone();
    scene.entities.push(cube);
    adopt_parent_source(scene, &cube_id);
    assert_eq!(
        scene.entity(&cube_id).unwrap().model_source.as_deref(),
        Some("modelo-violao")
    );
    // At the root, or under a piece of no model, it belongs to none.
    let loose = Entity::new("Solto", Some(Primitive::Cube));
    let loose_id = loose.id.clone();
    scene.entities.push(loose);
    adopt_parent_source(scene, &loose_id);
    assert_eq!(scene.entity(&loose_id).unwrap().model_source, None);
}

#[test]
fn the_tool_says_why_it_cannot_start() {
    let ready = Context {
        busy: false,
        dragging: false,
        posing: false,
        modeling_3d: true,
        focus: true,
        inside: true,
        beside: true,
    };
    assert_eq!(refusal(&ready), None);
    assert_eq!(
        refusal(&Context {
            focus: false,
            ..ready
        }),
        Some("Abra uma peça no Estúdio antes de desenhar uma curva.")
    );
    assert_eq!(
        refusal(&Context {
            modeling_3d: false,
            ..ready
        }),
        Some("Desenhar curva funciona no Estúdio, na Modelagem de cenas 3D.")
    );
    assert_eq!(
        refusal(&Context {
            posing: true,
            ..ready
        }),
        Some("Pause e grave ou descarte a pose provisória antes de desenhar uma curva.")
    );
    // A flat open piece still opens when the piece can go beside it, and the other way round.
    for (inside, beside) in [(false, true), (true, false)] {
        assert_eq!(
            refusal(&Context {
                inside,
                beside,
                ..ready
            }),
            None
        );
    }
    assert_eq!(
        refusal(&Context {
            inside: false,
            beside: false,
            ..ready
        }),
        Some("A peça aberta e a de cima dela têm escala zero; desenhe fora delas.")
    );
    // It opens on the Destino that works, keeping the one last chosen when both do.
    for loose in [false, true] {
        assert_eq!(opening_destination(loose, &ready), loose);
        let flat = Context {
            inside: false,
            ..ready
        };
        assert!(opening_destination(loose, &flat));
        let cornered = Context {
            beside: false,
            ..ready
        };
        assert!(!opening_destination(loose, &cornered));
    }
    assert_eq!(
        refusal(&Context {
            busy: true,
            ..ready
        }),
        Some("Termine ou cancele a operação em curso.")
    );
    // Shift+C in the middle of a gizmo drag: that drag would stay held for the whole drawing.
    assert_eq!(
        refusal(&Context {
            dragging: true,
            ..ready
        }),
        Some("Termine ou cancele a operação em curso.")
    );
}

#[test]
fn esc_after_an_undo_of_every_point_keeps_the_drawing_for_reabrir() {
    let (mut project, _, parent) = desk(false);
    let mut images = TextureCache::default();
    let mut history = CommandHistory::default();
    let mut modeling = ModelState::default();
    open(
        &mut modeling,
        &mut history,
        &project,
        &images,
        session(&parent),
    );
    draw_guitar(&mut modeling);
    let tool = &mut modeling.curve.as_mut().unwrap().tool;
    while tool.undo() == tool::Undone::Step {}
    // One Ctrl+Z too many cancels: the drawing is not lost.
    cancel(&mut modeling, &mut history, &mut project, &mut images).unwrap();
    let memory = modeling.curve_memory.as_ref().unwrap();
    assert_eq!(memory.drawing.points.len(), 7);
    let again = CurveTool::from_memory(memory);
    assert!(again.drawing.closed && again.frame().is_some());
}

/// One frame with `key` pressed and `modifiers` held: whether something over the view takes
/// the keys, and what the drawing reads of it, also while a point is held.
fn keys(
    ctx: &egui::Context,
    key: egui::Key,
    modifiers: egui::Modifiers,
) -> (bool, Option<DrawingKey>, Option<DrawingShortcut>, bool) {
    let input = egui::RawInput {
        modifiers,
        events: vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }],
        ..Default::default()
    };
    let mut result = (false, None, None, false);
    let _ = ctx.run(input, |ctx| {
        let taken = keys_taken(ctx);
        let shortcut = ctx.input(|i| drawing_shortcut(i, false));
        let held = ctx.input(|i| drawing_shortcut(i, true)).is_some();
        let key = ctx.input_mut(drawing_key);
        result = (taken, key, shortcut, held);
    });
    result
}

#[test]
fn the_keys_of_the_drawing_are_its_own_and_only_its_own() {
    use egui::{Key, Modifiers};
    let ctx = egui::Context::default();
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    let none = Modifiers::NONE;
    assert_eq!(keys(&ctx, Key::Escape, none).1, Some(DrawingKey::Escape));
    assert_eq!(keys(&ctx, Key::Z, ctrl).1, Some(DrawingKey::Undo));
    assert_eq!(
        keys(&ctx, Key::Z, ctrl | Modifiers::SHIFT).1,
        Some(DrawingKey::Redo)
    );
    assert_eq!(keys(&ctx, Key::Y, ctrl).1, Some(DrawingKey::Redo));
    assert_eq!(keys(&ctx, Key::Enter, none).2, Some(DrawingShortcut::Apply));
    // Backspace and Delete take a point, never a piece.
    for key in [Key::Backspace, Key::Delete] {
        assert_eq!(keys(&ctx, key, none).2, Some(DrawingShortcut::Remove));
    }
    assert_eq!(keys(&ctx, Key::V, none).2, Some(DrawingShortcut::Corner));
    // The modelling's own keys do nothing in the tool, which swallows them all.
    for key in [
        Key::W,
        Key::E,
        Key::R,
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
    ] {
        let (_, drawing, shortcut, _) = keys(&ctx, key, none);
        assert_eq!((drawing, shortcut), (None, None), "{key:?}");
    }
    // While a point or the line is held, no key edits the curve.
    for key in [Key::Enter, Key::Backspace, Key::Delete, Key::V] {
        assert!(!keys(&ctx, key, none).3, "{key:?}");
    }
    // Nothing over the view: the keys are the drawing's.
    assert!(!keys(&ctx, Key::Escape, none).0);
}

#[test]
fn esc_goes_to_an_open_popup_or_modal_before_the_drawing() {
    let ctx = egui::Context::default();
    let none = egui::Modifiers::NONE;
    // An open popup, as the Visualização popover or a menu.
    egui::Popup::open_id(&ctx, egui::Id::new("visualizacao"));
    assert!(keys(&ctx, egui::Key::Escape, none).0);
    egui::Popup::close_all(&ctx);
    // A modal, as the help of the modelling: from the frame it is shown on.
    let ctx = egui::Context::default();
    let input = egui::RawInput::default();
    for _ in 0..2 {
        let _ = ctx.run(input.clone(), |ctx| {
            egui::Modal::new(egui::Id::new("mesh_help")).show(ctx, |ui| ui.label("Ajuda"));
        });
    }
    let mut taken = false;
    let _ = ctx.run(input, |ctx| {
        egui::Modal::new(egui::Id::new("mesh_help")).show(ctx, |ui| ui.label("Ajuda"));
        taken = keys_taken(ctx);
    });
    assert!(taken);
}

#[test]
fn drawing_a_curve_leaves_the_camera_free_and_other_operations_do_not() {
    let (project, _, parent) = desk(false);
    let images = TextureCache::default();
    let mut history = CommandHistory::default();
    let mut modeling = ModelState::default();
    assert!(!operation_blocks_navigation(&modeling));
    open(
        &mut modeling,
        &mut history,
        &project,
        &images,
        session(&parent),
    );
    assert!(modeling.operation_active());
    assert!(
        !operation_blocks_navigation(&modeling),
        "the wheel still zooms"
    );
    let mut other = ModelState::default();
    let cube = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
    let mut preview = Preview::sample(cube, Components::default(), Operation::Extrude);
    preview.started = true;
    other.preview = Some(preview);
    assert!(operation_blocks_navigation(&other));
}

#[test]
fn the_card_says_what_to_do_next_by_what_the_curve_becomes() {
    use card::{error_color, help_paragraph};
    assert!(
        help_paragraph(Kind::Plate, true, false)
            .unwrap()
            .contains("linha do meio")
    );
    assert!(
        help_paragraph(Kind::Plate, false, false)
            .unwrap()
            .contains("primeiro")
    );
    assert!(
        help_paragraph(Kind::Lathe, false, false)
            .unwrap()
            .contains("eixo")
    );
    assert_eq!(help_paragraph(Kind::Plate, true, true), None);
    // Red where the curve is wrong; amber when a Torno silhouette only asks for a half.
    assert_eq!(error_color([false, false]), crate::theme::ERROR);
    assert_eq!(error_color([true, false]), crate::theme::WARNING);
}

#[test]
fn the_status_line_names_the_view_to_go_back_to() {
    assert_eq!(
        back_to_view(CameraView::Front),
        "Volte à vista Frente (Alt+1) para continuar a curva."
    );
    assert_eq!(
        back_to_view(CameraView::Top),
        "Volte à vista Topo (Alt+5) para continuar a curva."
    );
    assert_eq!(piece_name(Kind::Plate), "Placa");
    assert_eq!(piece_name(Kind::Lathe), "Torneado");
}

/// What an agent's create_curve makes and what Aplicar makes of the same points.
mod agents {
    use super::*;
    use oxy_core::document::{Asset, AssetKind};
    use serde_json::json;

    /// The desk's scene in 3D, where the Estúdio draws, and the models its pieces belong to,
    /// for the project to pass validation.
    fn with_models(project: &mut Project) {
        for scene in &mut project.scenes {
            scene.kind = SceneKind::ThreeD;
        }
        for model in ["modelo-violao", "modelo-mesa"] {
            project.assets.push(Asset {
                id: model.into(),
                name: model.into(),
                path: format!("{model}.oxymodel"),
                kind: AssetKind::Model,
                model: Some(Vec::new()),
            });
        }
    }

    /// Draws with `draw` in a new tool on `frame` over `parent` (beside it with `loose`) and
    /// applies it; then sends `command` (create_curve without parent and loose) on the project
    /// as it was before, and checks both made the same piece.
    fn same_piece(
        project: &Project,
        scene: &str,
        parent: &Id,
        loose: bool,
        frame: Frame,
        draw: impl FnOnce(&mut CurveTool),
        mut command: serde_json::Value,
    ) {
        let mut drawn = project.clone();
        let images = TextureCache::default();
        let mut history = CommandHistory::default();
        let mut modeling = ModelState::default();
        let mut opened = session(parent);
        opened.tool = CurveTool::new(Some(frame));
        opened.loose = loose;
        open(&mut modeling, &mut history, &drawn, &images, opened);
        draw(&mut modeling.curve.as_mut().unwrap().tool);
        let id = apply(&mut modeling, &mut drawn, scene).unwrap();
        let tool = drawn.scene(scene).unwrap().entity(&id).unwrap().clone();

        let mut sent = project.clone();
        command["op"] = json!("create_curve");
        command["parent"] = json!(parent);
        command["loose"] = json!(loose);
        let commands = oxy_core::command::parse(&json!([command])).unwrap();
        let applied = oxy_core::command::apply(&mut sent, scene, &commands).unwrap();
        let agent = sent
            .scene(scene)
            .unwrap()
            .entity(&applied[0].created[0])
            .unwrap();
        assert_eq!(agent.name, tool.name);
        assert_eq!(agent.parent, tool.parent);
        assert_eq!(agent.model_source, tool.model_source);
        assert_eq!(agent.transform, tool.transform);
        assert_eq!(
            agent.mesh.as_ref().unwrap().data(),
            tool.mesh.as_ref().unwrap().data()
        );
    }

    #[test]
    fn a_mirrored_plate_inside_or_beside_a_turned_parent() {
        let (mut project, scene, _, parent) = nested_desk(true);
        with_models(&mut project);
        for loose in [false, true] {
            same_piece(
                &project,
                &scene,
                &parent,
                loose,
                Frame::new(CameraView::Front, Vec3::ZERO, Origin::Camera),
                |tool| {
                    let mut settings = *tool.settings();
                    settings.mirror = true;
                    tool.set_settings(settings, None);
                    for [x, y] in [
                        [0., 0.25],
                        [0.08, 0.22],
                        [0.15, 0.12],
                        [0.10, 0.0],
                        [0.19, -0.12],
                        [0.14, -0.22],
                        [0., -0.26],
                    ] {
                        tool.add_point(Vec2::new(x, y)).unwrap();
                    }
                },
                json!({"plane": {"view": "front"},
                       "points": [[0, 0.25], [0.08, 0.22], [0.15, 0.12], [0.1, 0], [0.19, -0.12],
                                  [0.14, -0.22], [0, -0.26]],
                       "mirror": "vertical", "shape": {"type": "plate"}}),
            );
        }
    }

    #[test]
    fn a_lathe_on_the_top_view_around_a_moved_horizontal_axis_with_a_corner_and_a_cap() {
        let (mut project, scene, parent) = desk(true);
        with_models(&mut project);
        same_piece(
            &project,
            &scene,
            &parent,
            false,
            Frame::new(CameraView::Top, Vec3::new(1., 2., 3.), Origin::Piece),
            |tool| {
                let mut settings = *tool.settings();
                settings.kind = Kind::Lathe;
                settings.line = oxy_core::geometry::curve::Line::Horizontal;
                settings.axis_offset = 0.5;
                settings.sides = 12;
                settings.segments = 4;
                settings.cap_low = true;
                settings.smooth = false;
                tool.set_settings(settings, None);
                for [x, y] in [[0.9, 0.8], [0.4, 0.9], [0.1, 0.7]] {
                    tool.add_point(Vec2::new(x, y)).unwrap();
                }
                tool.toggle_corner(1);
                assert!(tool.end());
            },
            json!({"plane": {"view": "top", "origin": [1, 2, 3]},
                   "points": [[0.9, 0.8], {"at": [0.4, 0.9], "corner": true}, [0.1, 0.7]],
                   "segments": 4,
                   "shape": {"type": "lathe", "axis": "horizontal", "axis_offset": 0.5,
                             "sides": 12, "cap_low": true, "smooth": false}}),
        );
    }

    #[test]
    fn a_closed_plate_with_corners_and_rings_on_the_right_view_at_the_root() {
        let (mut project, scene, parent) = desk(false);
        with_models(&mut project);
        same_piece(
            &project,
            &scene,
            &parent,
            true,
            Frame::new(
                CameraView::Right,
                Vec3::new(0.3, 0., -0.2),
                Origin::Reference,
            ),
            |tool| {
                let mut settings = *tool.settings();
                settings.thickness = Some(0.2);
                settings.side = oxy_core::geometry::curve::Side::Back;
                settings.smooth_walls = false;
                settings.fill_rings = true;
                settings.rings = 3;
                tool.set_settings(settings, None);
                for [x, y] in [[0., 0.], [1., 0.], [1.2, 0.6], [0.5, 1.], [-0.2, 0.6]] {
                    tool.add_point(Vec2::new(x, y)).unwrap();
                }
                tool.toggle_corner(0);
                tool.toggle_corner(1);
                assert!(tool.close());
            },
            json!({"plane": {"view": "right", "origin": [0.3, 0, -0.2]},
                   "points": [{"at": [0, 0], "corner": true}, {"at": [1, 0], "corner": true},
                              [1.2, 0.6], [0.5, 1], [-0.2, 0.6]],
                   "closed": true,
                   "shape": {"type": "plate", "thickness": 0.2, "side": "back",
                             "smooth_walls": false, "rings": 3}}),
        );
    }
}
