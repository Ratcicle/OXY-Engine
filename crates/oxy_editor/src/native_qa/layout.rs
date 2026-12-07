use super::*;
use oxy_core::{animation::Clip, document::*, painting::PaintImage};

/// The inside of a maximized window, in physical pixels, on a Full HD screen at 100%.
pub(super) const FULL_HD: Vec2 = Vec2::new(1920., 1001.);

impl NativeQa {
    pub(super) fn check_layout(&mut self, label: &str) -> Result<(), String> {
        match label {
            "l7_viewport" => {
                let header = self.editor.studio.header_bottom - self.editor.studio.header_top;
                // Two control rows plus theme item spacing / ComboBox margins and DPI rounding.
                // A third row (at least three control heights) cannot fit this bound.
                let row = crate::theme::CONTROL_HEIGHT;
                if !(2. * row..=2. * row + 22.).contains(&header) {
                    return Err(format!(
                        "Cabeçalho ultrapassa duas linhas ou perdeu ferramentas: {header:.1} pontos"
                    ));
                }
                let r = self
                    .surface
                    .native_viewport
                    .ok_or("Viewport não está acessível")?;
                self.report.lock().unwrap().steps.push(format!(
                    "Viewport {:.1} × {:.1} pontos; escala {:.2}",
                    r.width(),
                    r.height(),
                    self.editor.scale
                ));
                if r.width() * self.editor.scale < 240. || r.height() * self.editor.scale < 120. {
                    return Err(format!("Viewport pequeno demais para manipulação: {r:?}"));
                }
            }
            // Every paint tool in the first row, with the name of the one in use.
            "l7_paint_tools" => {
                let (tools, chosen) = self.editor.qa_paint_tools();
                let view = self
                    .editor
                    .qa_icon_rect("Visualização")
                    .ok_or("Visualização não está na primeira linha")?;
                let buttons: Vec<_> = tools
                    .iter()
                    .filter_map(|name| self.editor.qa_icon_rect(name))
                    .collect();
                if buttons.len() != tools.len()
                    || buttons.iter().any(|rect| rect.right() > view.left())
                {
                    return Err(format!(
                        "As ferramentas deveriam caber antes de {view:?}: {buttons:?}"
                    ));
                }
                if !self.surface.texts.iter().any(|t| t.text == chosen) {
                    return Err(format!("{chosen}, a escolhida, deveria mostrar o nome"));
                }
            }
            "l7_selection" => {
                if self.editor.qa_mesh_info().1 != 1 {
                    return Err(
                        "Clique após redimensionar/alterar escala não selecionou a face".into(),
                    );
                }
            }
            "l7_guide" => {
                if self.find("Fechar guia", false).is_none() {
                    return Err("Guia não oferece saída visível".into());
                }
            }
            "l7_key" => {
                let group = self
                    .editor
                    .scene()
                    .entities
                    .iter()
                    .find(|e| e.name == "Conjunto")
                    .unwrap();
                if group.clips[0].tracks.len() != 1 || group.clips[0].tracks[0].keyframes.len() != 1
                {
                    return Err("Gravar quadro não alterou a trilha".into());
                }
            }
            "l7_tracks" => {
                let dock = self.editor.qa_icon_rect("Régua do tempo");
                let top = dock.ok_or("Linha do tempo ausente")?.bottom();
                for name in ["Conjunto", "Tubo"] {
                    if !self
                        .surface
                        .texts
                        .iter()
                        .any(|t| t.text == name && t.rect.top() >= top)
                    {
                        return Err(format!("A linha do tempo não mostra a trilha {name}"));
                    }
                }
            }
            "l7_track_selected" => {
                if self
                    .editor
                    .selected
                    .as_deref()
                    .and_then(|id| self.editor.scene().entity(id))
                    .is_none_or(|e| e.name != "Tubo")
                {
                    return Err("Clique na trilha filha não selecionou a peça correta".into());
                }
            }
            "l7_refusal" => {
                let base = self.base.as_ref().ok_or("Sem referência")?;
                let problem = if self.editor.qa_console_open() {
                    Some("abriu o Console".to_owned())
                } else if self.editor.state != *base {
                    Some("alterou o documento".to_owned())
                } else if self.ux_viewport != self.surface.native_viewport {
                    Some(format!(
                        "moveu o viewport de {:?} para {:?}",
                        self.ux_viewport, self.surface.native_viewport
                    ))
                } else if self
                    .editor
                    .console
                    .messages
                    .last()
                    .is_none_or(|m| !m.contains("não está disponível neste modo"))
                {
                    Some(format!(
                        "aviso ausente; última mensagem: {:?}",
                        self.editor.console.messages.last()
                    ))
                } else {
                    None
                };
                if let Some(problem) = problem {
                    return Err(format!(
                        "Recusa não preservou documento, viewport ou aviso: {problem}"
                    ));
                }
            }
            "l7_prop_on" => {
                let probe = self.editor.qa_proportional();
                if !probe.on || probe.explicit || probe.radius.is_none() {
                    return Err(format!(
                        "O deveria ligar a edição proporcional com um raio automático: {:?}",
                        probe.radius
                    ));
                }
                self.radius_before = probe.radius;
            }
            "l7_move_card" | "l7_curve_card" => {
                // The move grew the piece, and the automatic radius stays as O worked it out.
                let probe = self.editor.qa_proportional();
                if label == "l7_move_card" && probe.radius != self.radius_before {
                    return Err(format!(
                        "O raio automático da peça deveria continuar {:?} depois de mover, não {:?}",
                        self.radius_before, probe.radius
                    ));
                }
                let shown = |text: &str| self.surface.texts.iter().any(|t| t.text == text);
                // The first rows: the panel may scroll the rest out of sight.
                let (title, rows): (&str, &[&str]) = if label == "l7_move_card" {
                    ("Última operação · Mover componentes", &["Deslocamento"])
                } else {
                    ("Desenhar curva", &["Resultado"])
                };
                // A narrow panel cuts the title short, with "…".
                let titled = self.surface.texts.iter().any(|t| {
                    t.text == title
                        || t.text
                            .strip_suffix('…')
                            .is_some_and(|start| title.starts_with(start))
                });
                if !titled {
                    return Err(format!("O cartão {title} deveria estar aberto"));
                }
                if let Some(row) = rows.iter().find(|row| !shown(row)) {
                    return Err(format!("O cartão {title} deveria mostrar {row}"));
                }
                // Neither card is wider than the panel at any size or scale.
                self.studio_panel_fits()?;
            }
            _ => return Err(format!("Check desconhecido {label}")),
        }
        Ok(())
    }
}
#[test]
#[ignore = "Native Full HD window at 100% and at 125% with tool names: two-row Studio, painting, animation and guide"]
#[cfg(target_os = "windows")]
fn native_layout_matrix_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("v0.2.1/m7");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-layout-{}", new_id()));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let path = root.join("project.oxy.json");
    let mut p = oxy_core::editing::blank_project("Matriz de interface", SceneKind::ThreeD).unwrap();
    let mut joint = Entity::new("Conjunto", None);
    joint.clips.push(Clip::new("Parado"));
    let mut tube = Entity::new("Tubo", Some(Primitive::Tube));
    tube.parent = Some(joint.id.clone());
    tube.segments = 8;
    tube.primitive_parameters = Some(Default::default());
    tube.collider = Some(Collider::default());
    let texture = new_id();
    tube.material.texture = Some(texture.clone());
    p.assets.push(Asset {
        id: texture,
        name: "Pintura do tubo".into(),
        path: "assets/tubo.png".into(),
        kind: AssetKind::Texture,
        model: None,
    });
    PaintImage::new(256, 256, [210, 190, 145, 255])
        .unwrap()
        .save(&root.join("assets/tubo.png"))
        .unwrap();
    p.scenes[0].entities.extend([joint, tube]);
    oxy_core::persistence::save_project(&path, &p).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA escala e espaço",
        eframe::NativeOptions {
            persist_window: false,
            renderer: eframe::Renderer::Wgpu,
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1440., 900.])
                .with_resizable(false)
                .with_maximize_button(false)
                .with_active(false),
            event_loop_builder: Some(Box::new(|b| {
                b.with_any_thread(true);
            })),
            ..Default::default()
        },
        Box::new(move |cc| {
            let mut qa = NativeQa::new(cc, path, artifacts, shared);
            qa.actions = VecDeque::from([
                Action::SelectEntity("Tubo"),
                Action::Click("Estúdio"),
                Action::Check("ux_base"),
            ]);
            for (scale, model, moved, curve, paint) in [
                (
                    1.,
                    "1920-100-model.png",
                    "1920-100-proporcional.png",
                    "1920-100-curva.png",
                    "1920-100-paint.png",
                ),
                (
                    1.25,
                    "1920-125-model.png",
                    "1920-125-proporcional.png",
                    "1920-125-curva.png",
                    "1920-125-paint.png",
                ),
            ] {
                if scale != 1. {
                    // The second case has the names of the tools too.
                    qa.actions.extend([
                        Action::Click("Interface: 100%"),
                        Action::Click("125%"),
                        Action::Click("Mostrar nomes das ferramentas"),
                        Action::Click("Aplicar"),
                        Action::Check("ux_scale_125"),
                    ]);
                }
                qa.actions.extend([
                    Action::ResizePhysical(FULL_HD),
                    Action::Click("Modelagem"),
                    Action::Key(Key::Num2, false),
                    Action::Click("Visualização"),
                    Action::Click("Enquadrar seleção"),
                    Action::Screenshot(model),
                    Action::Check("l7_viewport"),
                    Action::ComponentClick([0.1767767, 0.25, 0.4267767], false),
                    Action::Check("l7_selection"),
                    Action::Check("ux_viewport"),
                    Action::Chord(Key::B, Modifiers::SHIFT),
                    Action::Check("l7_refusal"),
                    Action::PanZoom,
                    Action::ComponentClick([0.1767767, 0.25, 0.4267767], false),
                    Action::Check("l7_selection"),
                    // The wider Studio toolbar lit and the Estúdio's cards at each scale: a
                    // proportional move of the face, then Desenhar curva in a ready view. Both
                    // are undone.
                    Action::OptionalClick("Dispensar"),
                    Action::Wait(3),
                    Action::Key(Key::O, false),
                    Action::Wait(3),
                    Action::Check("l7_prop_on"),
                    // Past half the 0,25 m grid step, so the snapped move is never zero.
                    Action::GizmoBy {
                        local: [0.1767767, 0.25, 0.4267767],
                        by: [0.3, 0., 0.],
                        hold: false,
                    },
                    Action::Wait(4),
                    Action::Screenshot(moved),
                    Action::Check("l7_move_card"),
                    Action::Key(Key::Z, true),
                    Action::Wait(3),
                    Action::Key(Key::O, false),
                    Action::Chord(Key::Num1, Modifiers::ALT),
                    Action::Wait(3),
                    Action::Chord(Key::C, Modifiers::SHIFT),
                    Action::Wait(4),
                    Action::Screenshot(curve),
                    Action::Check("l7_curve_card"),
                    Action::Key(Key::Escape, false),
                    Action::Wait(3),
                    Action::Click("Visualização"),
                    Action::Click("Restaurar vista"),
                    Action::Check("ux_unchanged"),
                    Action::OptionalClick("Dispensar"),
                    Action::Click("Pintura"),
                    Action::Wait(3),
                    Action::Check("l7_paint_tools"),
                    Action::Click("Visualização"),
                    Action::Click("Enquadrar seleção"),
                    Action::Screenshot(paint),
                    Action::Check("l7_viewport"),
                    Action::Click("Animação"),
                    Action::Check("l7_viewport"),
                    Action::Key(Key::F1, false),
                    Action::Wait(3),
                    Action::Check("l7_guide"),
                    Action::Click("Fechar guia"),
                    Action::Click("Projeto"),
                    Action::Click("Novo projeto"),
                    Action::Click("Cancelar"),
                    Action::Check("ux_unchanged"),
                ]);
            }
            // Still at 125% with the names, in the Animação.
            qa.actions.extend([
                Action::OptionalClick("Dispensar"),
                Action::Click("+ Quadro-chave"),
                Action::Check("l7_key"),
                Action::Screenshot("1920-125-animation.png"),
                Action::Check("l7_tracks"),
                // The name of a track, past its arrow: the Hierarquia shows the same names.
                Action::ClickAt("Expandir trilha Conjunto", 3.5),
                Action::ClickAt("Expandir trilha Tubo", 3.5),
                Action::Check("l7_track_selected"),
                Action::Key(Key::Z, true),
                Action::Check("ux_unchanged"),
                Action::Click("Modelagem"),
                Action::Click("+ Objeto"),
                Action::Click("Cone"),
                Action::Screenshot("1920-125-primitive.png"),
                Action::Chord(Key::Escape, Modifiers::ALT | Modifiers::SHIFT),
                Action::Check("ux_unchanged"),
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
    std::fs::write(output.join("native-layout-matrix.txt"), &text).unwrap();
    assert!(r.done && r.error.is_none(), "{text}");
}
