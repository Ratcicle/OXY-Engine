use super::*;
use oxy_core::{document::*, painting::PaintImage};
impl NativeQa {
    pub(super) fn check_cuts(&mut self, label: &str) -> Result<(), String> {
        if label.starts_with("m5_inner") || label == "m5_bevel_inner" {
            return self.check_bevel_inner(label);
        }
        let (_, _, pending, history) = self.editor.qa_mesh_info();
        let source = self
            .editor
            .scene()
            .entities
            .iter()
            .find(|e| e.name == "Cubo de cortes")
            .unwrap();
        let faces = source.mesh.as_ref().map_or(0, |m| m.data().faces.len());
        match label {
            "m5_base" => {
                self.base = Some(self.editor.state.clone());
                self.initial_entities = history;
            }
            "m5_cancel" => {
                if pending
                    || self.base.as_ref() != Some(&self.editor.state)
                    || history != self.initial_entities
                {
                    return Err(format!(
                        "Cancelar corte não restaurou o original: faces={faces}, histórico={history}"
                    ));
                }
            }
            "m5_knife_one" => {
                if !pending || faces != 7 {
                    return Err(format!("Primeiro trecho não cortou uma face: {faces}"));
                }
            }
            "m5_knife_two" => {
                if !pending || faces != 8 {
                    return Err(format!("Percurso não cortou duas faces: {faces}"));
                }
            }
            "m5_loop" => {
                if pending || faces != 10 {
                    return Err(format!(
                        "Corte em loop não percorreu os quatro quads: {faces}"
                    ));
                }
            }
            "m5_loop_confirmed" => {
                if pending || faces != 14 || history != self.initial_entities + 1 {
                    return Err(format!(
                        "Quantidade/confirmar do loop incorretos: {faces}, {history}"
                    ));
                }
            }
            "m5_bevel" => {
                if pending || faces != 10 || self.editor.state.project.assets.len() != 2 {
                    return Err(format!("Arredondamento com quatro segmentos: {faces}"));
                }
            }
            "m5_bevel_refused" => {
                let bevel = self
                    .editor
                    .qa_bevel()
                    .ok_or("O cartão Arredondar deveria continuar aberto na recusa")?;
                let shown =
                    |part: &str| self.surface.texts.iter().any(|t| t.text.starts_with(part));
                if !pending
                    || history != self.initial_entities
                    || bevel.width != 1.5
                    || bevel.error.is_none()
                    || !bevel.holds_refusal
                    || !bevel.holds_card
                    || bevel.gesture
                    || bevel.needs_space
                    || !bevel.shows_source
                    || bevel.refusal_logged
                    || bevel.widest.is_none()
                    || bevel.offered != bevel.widest
                    || !shown("Usar ")
                    || !shown("Até ")
                    // What is in red, when the refusal marks an edge of the cube.
                    || bevel.red_hint.is_some_and(|hint| !shown(hint))
                {
                    return Err(format!(
                        "Recusa do Arredondar: largura {}, erro {:?}, segura {}/{}, gesto {}, cópia {}, fonte {}, aviso {}, máximo {:?}, Usar {:?}, histórico {history}",
                        bevel.width,
                        bevel.error,
                        bevel.holds_refusal,
                        bevel.holds_card,
                        bevel.gesture,
                        bevel.needs_space,
                        bevel.shows_source,
                        bevel.refusal_logged,
                        bevel.widest,
                        bevel.offered
                    ));
                }
            }
            "m5_bevel_used" => {
                let bevel = self
                    .editor
                    .qa_bevel()
                    .ok_or("O cartão Arredondar deveria continuar aberto depois de Usar")?;
                // The widest width passes; on this painted cube it may still ask for the copy.
                if !pending
                    || history != self.initial_entities
                    || bevel.widest != Some(bevel.width)
                    || bevel.error.is_some() && !bevel.needs_space
                    || bevel.holds_refusal
                    || !bevel.holds_card
                    || bevel.gesture
                {
                    return Err(format!(
                        "Usar do Arredondar: largura {}, máximo {:?}, erro {:?}, segura {}/{}, gesto {}, histórico {history}",
                        bevel.width,
                        bevel.widest,
                        bevel.error,
                        bevel.holds_refusal,
                        bevel.holds_card,
                        bevel.gesture
                    ));
                }
            }
            "m5_vertex" => {
                if pending || faces <= 10 {
                    return Err(format!(
                        "Arredondamento do canto não subdividiu a superfície: {faces}"
                    ));
                }
            }
            "m5_committed" => {
                if pending || history != self.initial_entities + 1 {
                    return Err("Corte não formou um comando único".into());
                }
                self.after_paint = Some(self.editor.state.clone());
            }
            "m5_redo" => {
                if self.after_paint.as_ref() != Some(&self.editor.state) {
                    return Err("Refazer perdeu a malha ou a pintura".into());
                }
            }
            _ => return Err(format!("Check desconhecido {label}")),
        }
        Ok(())
    }
}
#[test]
#[ignore = "Native WGPU knife/loop/bevel workflow with input confined to egui"]
#[cfg(target_os = "windows")]
fn native_cut_bevel_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("v0.2.1/m5");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-cuts-qa-{}", new_id()));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let path = root.join("project.oxy.json");
    let mut project =
        oxy_core::editing::blank_project("Cortes e arredondamento", SceneKind::ThreeD).unwrap();
    let mut cube = Entity::new("Cubo de cortes", Some(Primitive::Cube));
    cube.collider = Some(Collider::default());
    let id = new_id();
    cube.material.texture = Some(id.clone());
    let mut paint = PaintImage::new(256, 256, [110, 180, 210, 255]).unwrap();
    for y in 0..256 {
        for x in 0..256 {
            if (x / 16 + y / 16) % 2 == 0 {
                paint.set_pixel(x, y, [225, 220, 190, 255]);
            }
        }
    }
    paint.save(&root.join("assets/paint.png")).unwrap();
    project.assets.push(Asset {
        id,
        name: "Pintura anterior".into(),
        kind: AssetKind::Texture,
        path: "assets/paint.png".into(),
        model: None,
    });
    project.scenes[0].entities.push(cube);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    let options = eframe::NativeOptions {
        persist_window: false,
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_title("OXY Engine — QA cortes e arredondamento")
            .with_inner_size([1440., 900.])
            .with_active(false),
        event_loop_builder: Some(Box::new(|b| {
            b.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "OXY Engine — QA cortes",
        options,
        Box::new(move |cc| {
            let mut qa = NativeQa::new(cc, path, artifacts, shared);
            qa.actions = VecDeque::from([
                Action::SelectEntity("Cubo de cortes"),
                Action::Click("Estúdio"),
                Action::OptionalClick("Ferramentas"),
                Action::OptionalClick("Pintar"),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::Check("m5_base"),
                Action::Chord(Key::K, Modifiers::SHIFT),
                Action::WorldClick([-0.5, 0., 0.5]),
                Action::WorldClick([0.5, 0., 0.5]),
                Action::Check("m5_knife_one"),
                Action::WorldClick([0.5, 0., -0.5]),
                Action::Check("m5_knife_two"),
                Action::Screenshot("knife-path.png"),
                Action::Chord(Key::Escape, Modifiers::ALT | Modifiers::SHIFT),
                Action::Check("m5_cancel"),
                Action::Chord(Key::K, Modifiers::SHIFT),
                Action::WorldClick([-0.5, 0., 0.5]),
                Action::WorldClick([0.5, 0., 0.5]),
                Action::WorldClick([0.5, 0., -0.5]),
                Action::Key(Key::Enter, false),
                Action::Check("m5_committed"),
                Action::Key(Key::Z, true),
                Action::Check("m5_cancel"),
                Action::Key(Key::Y, true),
                Action::Check("m5_redo"),
                Action::Key(Key::Z, true),
                Action::Key(Key::Num3, false),
                Action::ComponentClick([0.5, 0., 0.5], false),
                Action::Chord(Key::R, Modifiers::SHIFT),
                Action::WorldClick([0.5, 0., 0.5]),
                Action::Check("m5_loop"),
                Action::Screenshot("loop-preview.png"),
                Action::EditValue("Quantidade de cortes", "2"),
                Action::Check("m5_loop_confirmed"),
                Action::Key(Key::Z, true),
                Action::Check("m5_cancel"),
                Action::Key(Key::Num3, false),
                Action::ComponentClick([0.5, 0., 0.5], false),
                Action::Chord(Key::B, Modifiers::SHIFT),
                Action::EditValue("Segmentos", "4"),
                Action::EditValue("Largura", "0.05"),
                // A width past the room, after a frame that asked for the copy of the texture,
                // keeps the card open on its refusal, with the piece as it was.
                Action::EditValue("Largura", "1.5"),
                Action::Wait(3),
                Action::Check("m5_bevel_refused"),
                Action::Screenshot("bevel-refused.png"),
                // A click in the scene leaves the card as it is.
                Action::WorldClick([-0.5, 0.5, -0.5]),
                Action::Wait(3),
                Action::Check("m5_bevel_refused"),
                // "Usar" puts the widest width in Largura and previews it, without applying;
                // a click in the scene leaves that too.
                Action::ClickControl("Usar a largura"),
                Action::Wait(3),
                Action::Check("m5_bevel_used"),
                Action::WorldClick([-0.5, 0.5, -0.5]),
                Action::Wait(3),
                Action::Check("m5_bevel_used"),
                Action::EditValue("Largura", "0.05"),
                Action::Click("Criar cópia ampliada (2×)"),
                Action::Check("m5_bevel"),
                Action::Screenshot("bevel-edge.png"),
                Action::Key(Key::Enter, false),
                Action::Check("m5_committed"),
                Action::Key(Key::Z, true),
                Action::Check("m5_cancel"),
                Action::Key(Key::Y, true),
                Action::Check("m5_redo"),
                Action::Key(Key::Z, true),
                Action::Key(Key::Num4, false),
                Action::ComponentClick([0.5, 0.5, 0.5], false),
                Action::Chord(Key::B, Modifiers::SHIFT),
                Action::EditValue("Segmentos", "4"),
                Action::EditValue("Largura", "0.05"),
                Action::Click("Criar cópia ampliada (2×)"),
                Action::Check("m5_vertex"),
                Action::Screenshot("bevel-vertex.png"),
                Action::Key(Key::Enter, false),
                Action::Check("m5_committed"),
                Action::Key(Key::S, true),
                Action::Click("Organizar e salvar"),
                Action::ReopenProject,
                Action::Screenshot("reopened-model.png"),
            ]);
            Ok(Box::new(qa))
        }),
    )
    .unwrap();
    let r = report.lock().unwrap();
    let text = format!(
        "Concluído: {}\nErro: {:?}\n{}\nCapturas: {:?}",
        r.done,
        r.error,
        r.steps.join("\n"),
        r.screenshots
    );
    std::fs::write(output.join("native-cuts.txt"), &text).unwrap();
    assert!(r.done && r.error.is_none(), "{text}");
}

/// The smooth C handle the bevel of its inner arm runs on.
const HANDLE: &str = "Asa suave";
/// The note of the five lowest edges of the inner arc at 0,02 with three segments.
const INNER_STEP: &str = "1 ponta termina em degrau: a borda volta para dentro depois dela.";
/// The notice of "Selecionar a curva toda" on them.
const INNER_WHOLE: &str = "Curva toda selecionada: 10 arestas a mais, 15 no total.";

impl NativeQa {
    /// Clicks the five lowest edges of the inner arc of the handle's front cap, the first alone
    /// and the others with Ctrl, at their middles as the window shows them.
    pub(super) fn click_inner_arm(&mut self) -> Result<(), String> {
        let (_, arc) = Editor::qa_smooth_handle();
        let id = self.editor.selected.clone().ok_or("Peça ausente")?;
        let mesh = self
            .editor
            .scene()
            .entity(&id)
            .and_then(|e| e.mesh.clone())
            .ok_or("A asa não tem malha")?;
        for (i, &edge) in arc[..5].iter().enumerate() {
            let [a, b] = mesh
                .edge(edge)
                .ok_or("Aresta do arco de dentro ausente")?
                .vertices
                .map(|v| mesh.position(v).unwrap_or_default());
            let point = self.component_point(((a + b) / 2.).to_array())?;
            let modifiers = if i == 0 {
                Modifiers::NONE
            } else {
                Modifiers::CTRL
            };
            self.click_with(point, PointerButton::Primary, modifiers);
        }
        Ok(())
    }
    /// The bevel of the inner arm of the smooth handle: the step, the whole curve, the count.
    fn check_bevel_inner(&mut self, label: &str) -> Result<(), String> {
        let (mode, _, pending, history) = self.editor.qa_mesh_info();
        let faces = self
            .editor
            .scene()
            .entities
            .iter()
            .find(|e| e.name == HANDLE)
            .and_then(|e| e.mesh.as_ref())
            .map_or(0, |m| m.data().faces.len());
        let shown = |text: &str| self.surface.texts.iter().any(|t| t.text == text);
        match label {
            "m5_inner_base" => {
                self.base = Some(self.editor.state.clone());
                self.initial_entities = history;
            }
            "m5_inner_selected" => {
                let (_, arc) = Editor::qa_smooth_handle();
                let ids = &self.editor.mesh_components().ids;
                if mode != oxy_core::geometry::selection::Mode::Edge
                    || ids.len() != 5
                    || arc[..5].iter().any(|id| !ids.contains(id))
                {
                    return Err(format!(
                        "O braço de dentro deveria ter as 5 arestas de baixo: modo {mode:?}, {ids:?}"
                    ));
                }
            }
            "m5_inner_stepped" => {
                // Applied at the end of the edit: the card of the last operation says where it
                // steps and offers the rest of the curve.
                let bevel = self
                    .editor
                    .qa_bevel()
                    .ok_or("O cartão Arredondar deveria mostrar a última operação")?;
                if pending
                    || bevel.armed
                    || history != self.initial_entities + 1
                    || bevel.error.is_some()
                    || bevel.width != 0.02
                    || bevel.selected != 5
                    || bevel.step_note.as_deref() != Some(INNER_STEP)
                    || !shown(INNER_STEP)
                    || !shown("Selecionar a curva toda")
                    || faces <= bevel.source.1
                {
                    return Err(format!(
                        "Degrau do braço de dentro: pendente {pending}, prévia {}, histórico {history}, erro {:?}, largura {}, arestas {}, nota {:?}, faces {faces}",
                        bevel.armed, bevel.error, bevel.width, bevel.selected, bevel.step_note
                    ));
                }
            }
            "m5_inner_whole" => {
                // The last operation again on the whole inner arc, in preview, with no step.
                let bevel = self
                    .editor
                    .qa_bevel()
                    .ok_or("A curva toda deveria abrir a prévia do ajuste")?;
                let entity = self
                    .editor
                    .scene()
                    .entities
                    .iter()
                    .find(|e| e.name == HANDLE)
                    .and_then(|e| e.mesh.as_ref())
                    .map_or((0, 0), |m| (m.data().vertices.len(), m.data().faces.len()));
                let added = (
                    entity.0.saturating_sub(bevel.source.0),
                    entity.1.saturating_sub(bevel.source.1),
                );
                if !pending
                    || !bevel.armed
                    || bevel.error.is_some()
                    || bevel.selected != 15
                    || bevel.step_note.is_some()
                    || shown(INNER_STEP)
                    || shown("Selecionar a curva toda")
                    || !shown(INNER_WHOLE)
                    || added != (16 * 3, 15 * 3)
                    || bevel.gesture
                    || !bevel.holds_card
                {
                    return Err(format!(
                        "Curva toda do braço de dentro: pendente {pending}, prévia {}, erro {:?}, arestas {}, nota {:?}, aviso {}, acréscimo {added:?}, gesto {}",
                        bevel.armed,
                        bevel.error,
                        bevel.selected,
                        bevel.step_note,
                        shown(INNER_WHOLE),
                        bevel.gesture
                    ));
                }
            }
            "m5_bevel_inner" => {
                // Enter applies the adjustment in the place of the first bevel: one step.
                let bevel = self
                    .editor
                    .qa_bevel()
                    .ok_or("O cartão deveria mostrar a última operação")?;
                if pending
                    || bevel.armed
                    || history != self.initial_entities + 1
                    || bevel.selected != 15
                    || faces != bevel.source.1 + 15 * 3
                    || bevel.step_note.is_some()
                    || bevel.refusal_logged
                {
                    return Err(format!(
                        "Braço de dentro aplicado: pendente {pending}, histórico {history}, arestas {}, faces {faces}/{}, nota {:?}",
                        bevel.selected, bevel.source.1, bevel.step_note
                    ));
                }
            }
            _ => return Err(format!("Check desconhecido {label}")),
        }
        Ok(())
    }
}

#[test]
#[ignore = "Native WGPU window: the bevel of the inner arm of a smooth handle"]
#[cfg(target_os = "windows")]
fn native_bevel_inner_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("v0.2.1/m5");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-bevel-inner-qa-{}", new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("project.oxy.json");
    let mut project =
        oxy_core::editing::blank_project("Arredondar a asa", SceneKind::ThreeD).unwrap();
    let mut handle = Entity::new(HANDLE, None);
    handle.mesh = Some(Editor::qa_smooth_handle().0);
    project.scenes[0].entities.push(handle);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    let options = eframe::NativeOptions {
        persist_window: false,
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_title("OXY Engine — QA arredondar a asa")
            .with_inner_size([1440., 900.])
            .with_active(false),
        event_loop_builder: Some(Box::new(|b| {
            b.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "OXY Engine — QA arredondar a asa",
        options,
        Box::new(move |cc| {
            let mut qa = NativeQa::new(cc, path, artifacts, shared);
            qa.actions = VecDeque::from([
                // The old format's notice stays up and would hide the toast of the whole curve.
                Action::OptionalClick("Dispensar"),
                Action::SelectEntity(HANDLE),
                Action::Click("Estúdio"),
                // Seen from the front, where the front cap faces the camera.
                Action::Chord(Key::Num1, Modifiers::ALT),
                Action::Wait(3),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::Wait(3),
                Action::Check("m5_inner_base"),
                Action::Key(Key::Num3, false),
                Action::Wait(2),
                Action::Direct("bevel_inner_arm"),
                Action::Wait(3),
                Action::Check("m5_inner_selected"),
                Action::Chord(Key::B, Modifiers::SHIFT),
                Action::EditValue("Segmentos", "3"),
                Action::EditValue("Largura", "0.02"),
                Action::Wait(3),
                Action::Check("m5_inner_stepped"),
                Action::Screenshot("bevel-inner-step.png"),
                Action::Click("Selecionar a curva toda"),
                Action::Wait(3),
                Action::Check("m5_inner_whole"),
                Action::Screenshot("bevel-inner.png"),
                Action::Key(Key::Enter, false),
                Action::Wait(3),
                Action::Check("m5_bevel_inner"),
            ]);
            Ok(Box::new(qa))
        }),
    )
    .unwrap();
    let r = report.lock().unwrap();
    let text = format!(
        "Concluído: {}\nErro: {:?}\n{}\nCapturas: {:?}",
        r.done,
        r.error,
        r.steps.join("\n"),
        r.screenshots
    );
    std::fs::write(output.join("native-bevel-inner.txt"), &text).unwrap();
    assert!(r.done && r.error.is_none(), "{text}");
}
