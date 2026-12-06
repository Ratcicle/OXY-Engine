use super::*;
use oxy_core::{animation::Clip, document::*, painting::PaintImage};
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
            "l7_paint_chosen" => {
                let (_, chosen) = self.editor.qa_paint_tools();
                if chosen != "Borracha" {
                    return Err(format!(
                        "O menu Pintar deveria escolher a Borracha, não {chosen}"
                    ));
                }
            }
            // The choice of the paint tool in one of its three forms, inside the first row: in
            // the window of 1440 at 100% or less, every tool and the name of the one in use.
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
                let named = self.surface.texts.iter().any(|t| t.text == chosen);
                let form = if let Some(menu) = self.editor.qa_icon_rect("Pintar") {
                    if !buttons.is_empty() || named || menu.right() > view.left() {
                        return Err(format!(
                            "O menu Pintar deveria estar fechado e sozinho: {menu:?}, {buttons:?}"
                        ));
                    }
                    "menu Pintar"
                } else {
                    if buttons.len() != tools.len()
                        || buttons.iter().any(|rect| rect.right() > view.left())
                    {
                        return Err(format!(
                            "As ferramentas deveriam caber antes de {view:?}: {buttons:?}"
                        ));
                    }
                    if named {
                        "ícones e o nome da escolhida"
                    } else {
                        "só ícones"
                    }
                };
                let window = self.surface.screen.ok_or("Janela ausente")?.width();
                if window >= 1439. && !named {
                    return Err(format!(
                        "Em {window:.0} pontos, {chosen} deveria mostrar o nome: {form}"
                    ));
                }
                self.report
                    .lock()
                    .unwrap()
                    .steps
                    .push(format!("Ferramentas em {window:.0} pontos: {form}"));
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
                    return Err("Gravar quadro na tela pequena não alterou a trilha".into());
                }
            }
            "l7_tracks" => {
                if self.find("Tubo", false).is_none() {
                    return Err("Trilha filha não ficou acessível pela rolagem".into());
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
                // The first rows: a short window scrolls the rest of the panel out of sight.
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
#[ignore = "Native twelve-size/scale/names combinations, two-row Studio, painting, animation and guide"]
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
            let mut applied = 1.;
            for names in [false, true] {
                if names {
                    qa.actions.extend([
                        Action::Click("Interface: 160%"),
                        Action::Click("Mostrar nomes das ferramentas"),
                        Action::Click("Aplicar"),
                    ]);
                }
                for (size, scale, model, paint) in [
                    ([1440., 900.], 0.8, "1440-80-model.png", "1440-80-paint.png"),
                    (
                        [1440., 900.],
                        1.,
                        "1440-100-model.png",
                        "1440-100-paint.png",
                    ),
                    (
                        [1440., 900.],
                        1.6,
                        "1440-160-model.png",
                        "1440-160-paint.png",
                    ),
                    ([920., 600.], 0.8, "920-80-model.png", "920-80-paint.png"),
                    ([920., 600.], 1., "920-100-model.png", "920-100-paint.png"),
                    ([920., 600.], 1.6, "920-160-model.png", "920-160-paint.png"),
                ] {
                    let model: &'static str = if names {
                        Box::leak(format!("names-{model}").into_boxed_str())
                    } else {
                        model
                    };
                    let paint: &'static str = if names {
                        Box::leak(format!("names-{paint}").into_boxed_str())
                    } else {
                        paint
                    };
                    let logic: &'static str =
                        Box::leak(paint.replace("-paint", "-logic").into_boxed_str());
                    let moved: &'static str =
                        Box::leak(model.replace("-model", "-proporcional").into_boxed_str());
                    let curve: &'static str =
                        Box::leak(model.replace("-model", "-curva").into_boxed_str());
                    let interface = if applied == 0.8 {
                        "Interface: 80%"
                    } else if applied == 1.6 {
                        "Interface: 160%"
                    } else {
                        "Interface: 100%"
                    };
                    let check = if applied == 0.8 {
                        "ux_scale_80"
                    } else if applied == 1.6 {
                        "ux_scale_160"
                    } else {
                        "ux_scale_100"
                    };
                    let target = if scale == 0.8 {
                        "80%"
                    } else if scale == 1.6 {
                        "160%"
                    } else {
                        "100%"
                    };
                    qa.actions.extend([
                        Action::ResizePhysical(Vec2::from(size)),
                        Action::Click(interface),
                        Action::Click("125%"),
                        Action::Check(check),
                        Action::Click("Cancelar"),
                        Action::Check(check),
                        Action::Click(interface),
                        Action::Click(target),
                        Action::Click("Aplicar"),
                        Action::ResizePhysical(Vec2::from(size)),
                        Action::Click("Estúdio"),
                        Action::Click("Modelagem"),
                        Action::Key(Key::Num2, false),
                        Action::OptionalClick("Ferramentas"),
                        Action::OptionalClick("Pintar"),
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
                        // The wider Studio toolbar lit and the Estúdio's cards at every size
                        // and scale: a proportional move of the face, then Desenhar curva in a
                        // ready view. Both are undone; a narrow window shows Propriedades alone.
                        // The refusal's toast would cover the gizmo in a small window.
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
                        Action::OptionalClick("Painéis"),
                        Action::OptionalClick("Propriedades"),
                        Action::Wait(3),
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
                        Action::OptionalClick("Painéis"),
                        Action::OptionalClick("Hierarquia"),
                        Action::Click("Visualização"),
                        Action::Click("Restaurar vista"),
                        Action::Check("ux_unchanged"),
                        Action::OptionalClick("Dispensar"),
                        Action::Click("Pintura"),
                        Action::Wait(3),
                        Action::Check("l7_paint_tools"),
                        Action::OptionalClick("Ferramentas"),
                        Action::OptionalClick("Pintar"),
                        Action::Click("Visualização"),
                        Action::Click("Enquadrar seleção"),
                        Action::Screenshot(paint),
                        Action::Check("l7_viewport"),
                        Action::Click("Animação"),
                        Action::Check("l7_viewport"),
                        Action::Click("Lógica"),
                        Action::Screenshot(logic),
                        Action::Click("Guia"),
                        Action::Check("l7_guide"),
                        Action::Click("Fechar guia"),
                        Action::Click("Projeto"),
                        Action::Click("Novo projeto"),
                        Action::Click("Cancelar"),
                        Action::Check("ux_unchanged"),
                    ]);
                    applied = scale;
                }
            }
            qa.actions.extend([
                Action::Click("Estúdio"),
                Action::Click("Pintura"),
                // The tools of the narrow window: one per line, with its key.
                Action::ClickControl("Pintar"),
                Action::Wait(3),
                Action::Screenshot("920-160-paint-menu.png"),
                Action::Click("Borracha"),
                Action::Wait(3),
                Action::Check("l7_paint_chosen"),
                Action::Check("l7_paint_tools"),
                Action::Click("Visualização"),
                Action::Screenshot("920-160-view-menu.png"),
                Action::Click("Enquadrar seleção"),
                Action::Click("Animação"),
                Action::OptionalClick("Dispensar"),
                Action::Click("+ Quadro-chave"),
                Action::Check("l7_key"),
                Action::ScrollAt("Tempo (s)", -150.),
                Action::Screenshot("920-160-animation.png"),
                Action::Check("l7_tracks"),
                Action::Click("Tubo"),
                Action::Check("l7_track_selected"),
                Action::Check("l7_viewport"),
                Action::Key(Key::Z, true),
                Action::Check("ux_unchanged"),
                Action::Click("Lógica"),
                Action::Click("Guia"),
                Action::Screenshot("920-160-guide.png"),
                Action::Click("Fechar guia"),
                Action::Click("Estúdio"),
                Action::Click("Modelagem"),
                Action::Click("+ Objeto"),
                Action::Click("Tubo"),
                Action::Screenshot("920-160-primitive.png"),
                Action::Chord(Key::Escape, Modifiers::ALT | Modifiers::SHIFT),
                Action::Check("ux_unchanged"),
                Action::Click("Interface: 160%"),
                Action::Click("80%"),
                Action::Screenshot("920-160-pending-preference.png"),
                Action::Click("Cancelar"),
                Action::Check("ux_scale_160"),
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
