use super::*;

/// The recipe the flow opens as a copy.
const RECIPE: &str = "01-primeira-mensagem";

impl NativeQa {
    pub(super) fn check_input_guide(&mut self, label: &str) -> Result<(), String> {
        match label {
            "m2_recipe" => {
                let (original, _) = oxy_core::guide_recipes::load_script_recipe(RECIPE)?;
                if self.editor.state.project != original {
                    return Err("Receita não abriu os dados originais".into());
                }
                if self
                    .editor
                    .path
                    .as_ref()
                    .is_none_or(|p| !p.starts_with(std::env::temp_dir()))
                {
                    return Err("Receita não foi aberta como cópia".into());
                }
                self.base = Some(self.editor.state.clone());
            }
            "m2_renamed" | "m2_binding" => {
                let before = &self.base.as_ref().ok_or("Sem referência")?.project;
                let project = &self.editor.state.project;
                let id = before.input_bindings.keys().next().unwrap();
                let (name, key) = if label == "m2_renamed" {
                    ("Mensagem local", "K")
                } else {
                    ("Mostrar mensagem", "L")
                };
                if project.input_labels.get(id).map(String::as_str) != Some(name)
                    || project.input_bindings.get(id).map(String::as_str) != Some(key)
                {
                    return Err(format!("A ação não ficou {name}, na tecla {key}"));
                }
                if before.scenes != project.scenes {
                    return Err("Editar a ação alterou a cena".into());
                }
            }
            "m2_delete_asked" => {
                let visible = |text: &str| self.surface.texts.iter().any(|t| t.text == text);
                if self.editor.state.project.input_bindings.len() != 1
                    || !visible("Excluir a ação Mostrar mensagem? Estes scripts a usam:")
                    || !visible("mensagem.luau, linha 7")
                {
                    return Err("A exclusão não listou o script que usa a ação".into());
                }
            }
            "m2_pressed" => {
                let rt = self
                    .editor
                    .play
                    .runtime
                    .as_ref()
                    .ok_or("Jogo não iniciou")?;
                let count = rt
                    .logs
                    .iter()
                    .filter(|l| l.text.contains("Minha primeira ação funciona!"))
                    .count();
                if count != 1 {
                    return Err(format!("{label}: {count} mensagens"));
                }
            }
            _ => return Err(format!("Verificação desconhecida: {label}")),
        }
        Ok(())
    }
}
#[test]
#[ignore = "Real native WGPU guide from the home screen, a recipe and its input action; RawInput only"]
#[cfg(target_os = "windows")]
fn native_input_guide_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("v0.2.1/m2");
    std::fs::create_dir_all(&output).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    let options = eframe::NativeOptions {
        persist_window: false,
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_title("OXY Engine — QA guia e ações de entrada")
            .with_inner_size([1440., 900.])
            .with_active(false),
        event_loop_builder: Some(Box::new(|b| {
            b.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "OXY Engine — QA guia e ações de entrada",
        options,
        Box::new(move |cc| {
            let mut qa = NativeQa::new(
                cc,
                old_project().join("project.oxy.json"),
                artifacts,
                shared,
            );
            qa.editor = Editor::new(cc);
            qa.actions = VecDeque::from([
                Action::Click("Guia"),
                Action::Screenshot("guide-first.png"),
                Action::Idle,
                Action::Click("Primeira mensagem"),
                Action::Wait(4),
                Action::Click("Abrir cópia da receita: primeira mensagem"),
                Action::Wait(30),
                Action::Check("m2_recipe"),
                Action::Click("Projeto"),
                Action::Click("Ações de entrada…"),
                Action::Wait(4),
                // The script asks for the action by its name: renamed, and back.
                Action::Click("Mostrar mensagem"),
                Action::Key(Key::A, true),
                Action::Text("Mensagem local"),
                Action::Key(Key::Enter, false),
                Action::Check("m2_renamed"),
                Action::Click("Mensagem local"),
                Action::Key(Key::A, true),
                Action::Text("Mostrar mensagem"),
                Action::Key(Key::Enter, false),
                Action::Click("K"),
                Action::Click("L"),
                Action::Check("m2_binding"),
                Action::Click("Excluir ação"),
                Action::Wait(4),
                Action::Check("m2_delete_asked"),
                Action::Screenshot("input-actions.png"),
                Action::Click("Cancelar exclusão"),
                Action::Click("Fechar ações de entrada"),
                Action::Click("Jogar"),
                Action::Hold(Key::L, 40),
                Action::Wait(20),
                Action::Check("m2_pressed"),
                Action::Click("Parar"),
            ]);
            Ok(Box::new(qa))
        }),
    )
    .unwrap();
    let report = report.lock().unwrap();
    let text = format!(
        "Concluído: {}\nErro: {:?}\n{}\nCapturas: {:?}",
        report.done,
        report.error,
        report.steps.join("\n"),
        report.screenshots
    );
    std::fs::write(output.join("native-input-guide.txt"), &text).unwrap();
    assert!(report.done && report.error.is_none(), "{text}");
}
