use super::*;
use oxy_core::document::Value;
impl NativeQa {
    pub(super) fn check_variables(&mut self, label: &str) -> Result<(), String> {
        let project = &self.editor.state.project;
        let variable = project.variables.iter().find(|v| v.name == "Melhor tempo");
        let visible = |text: &str| self.surface.texts.iter().any(|t| t.text == text);
        let undo = self.editor.qa_undo_label();
        match label {
            "var_created" => {
                let variable = variable.ok_or("Criar variável não criou Melhor tempo")?;
                if project.variables.len() != 1
                    || variable.value != Value::Number(0.)
                    || variable.persistent
                {
                    return Err("Variável criada com tipo, valor ou persistência errados".into());
                }
                if undo != Some("Criar variável do jogo") {
                    return Err(format!(
                        "Desfazer nomeia {undo:?}, não Criar variável do jogo"
                    ));
                }
                // The script of Placar names it since before it was there.
                if !visible("placar.luau") {
                    return Err("Usada por não mostra o script que usa a variável".into());
                }
            }
            "var_persistent" => {
                if !variable.is_some_and(|v| v.persistent) {
                    return Err("O interruptor não marcou Salva entre partidas".into());
                }
                if undo != Some("Editar variável do jogo") {
                    return Err(format!(
                        "Desfazer nomeia {undo:?}, não Editar variável do jogo"
                    ));
                }
                if !visible("Sim") {
                    return Err("Salva entre partidas não mostra Sim".into());
                }
            }
            "var_delete_asked" => {
                if variable.is_none() {
                    return Err("A variável em uso foi excluída sem perguntar".into());
                }
                if !visible("Excluir a variável Melhor tempo? Estes scripts a usam:")
                    || !visible("placar.luau, linha 5")
                {
                    return Err("A exclusão não listou o script que usa a variável".into());
                }
            }
            "var_second" => {
                if project.variables.len() != 2
                    || !project.variables.iter().any(|v| v.name == "Mortes")
                {
                    return Err("Enter no nome não criou a segunda variável".into());
                }
                if !visible("não usada") {
                    return Err("Usada por não diz que a variável nova não é usada".into());
                }
                if undo != Some("Criar variável do jogo") {
                    return Err(format!(
                        "Desfazer nomeia {undo:?}, não Criar variável do jogo"
                    ));
                }
            }
            "var_renamed" => {
                let names: Vec<_> = project.variables.iter().map(|v| v.name.as_str()).collect();
                if names != ["Melhor tempo", "Quedas"] {
                    return Err(format!("Renomear na tabela deixou {names:?}"));
                }
                if undo != Some("Editar variável do jogo") {
                    return Err(format!(
                        "Desfazer nomeia {undo:?}, não Editar variável do jogo"
                    ));
                }
            }
            "var_unused" => {
                if !visible("Excluir a variável Quedas? Nenhum script a usa.") {
                    return Err("A exclusão de uma variável sem uso não pediu confirmação".into());
                }
            }
            "var_deleted" => {
                if project.variables.len() != 1 || variable.is_none() {
                    return Err("Excluir variável não excluiu só Quedas".into());
                }
                if undo != Some("Excluir variável do jogo") {
                    return Err(format!(
                        "Desfazer nomeia {undo:?}, não Excluir variável do jogo"
                    ));
                }
            }
            "var_kept" => {
                if variable.is_none() {
                    return Err("Cancelar a exclusão excluiu a variável".into());
                }
                if self.surface.modal.is_some() {
                    return Err("Fechar não fechou Variáveis do jogo".into());
                }
            }
            "var_test_progress" => {
                let variable = variable.ok_or("Variável sumiu")?;
                let saved = &self.editor.play.test_save;
                let expected = [((variable.id.clone(), String::new()), Value::Number(0.))];
                if !saved.exists || saved.values != std::collections::BTreeMap::from(expected) {
                    return Err(format!(
                        "Parar e Jogar não guardaram o progresso do teste: {saved:?}"
                    ));
                }
                let lines = self
                    .editor
                    .console
                    .messages
                    .iter()
                    .filter(|m| m.starts_with("Teste: progresso salvo"))
                    .count();
                // Both tests write the initial value again: a write that changes nothing has
                // no line (L13; `test_progress`'s tests cover the lines a change gets).
                if lines != 0 {
                    return Err(format!(
                        "O Console tem {lines} linhas de progresso salvo; gravar o valor que já \
                         estava não tem linha"
                    ));
                }
                if visible(
                    "Nenhum progresso gravado no teste. O próximo Jogar começa com os valores \
                     iniciais.",
                ) {
                    return Err("Progresso do teste não lista os valores gravados".into());
                }
            }
            "var_test_cleared" => {
                if self.editor.play.test_save.exists {
                    return Err("Apagar progresso do teste não apagou o progresso".into());
                }
                if !visible(
                    "Nenhum progresso gravado no teste. O próximo Jogar começa com os valores \
                     iniciais.",
                ) {
                    return Err("Progresso do teste não diz que está vazio".into());
                }
            }
            _ => return Err(format!("Verificação desconhecida: {label}")),
        }
        Ok(())
    }
}
/// On Placar: saves Melhor tempo at its initial value as the scene starts.
const SCORE: &str = r#"--!strict
local Placar = {}

function Placar.on_start(_self: Object)
    vars.set("Melhor tempo", 0)
    save.write()
end

return Placar
"#;

#[test]
#[ignore = "Real native WGPU game variables dialog; RawInput only"]
#[cfg(target_os = "windows")]
fn native_game_variables_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("v0.6/variables");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-variables-{}", new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("project.oxy.json");
    let mut project = oxy_core::editing::blank_project("Variáveis", SceneKind::TwoD).unwrap();
    project.scenes[0].name = "Variáveis".into();
    project.layout = oxy_core::document::Layout::Tree;
    std::fs::write(root.join("placar.luau"), SCORE).unwrap();
    let mut score = oxy_core::document::Entity::new("Placar", None);
    score.scripts = vec![oxy_core::script::ScriptRef::new("placar.luau")];
    project.scenes[0].entities.push(score);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA variáveis do jogo",
        eframe::NativeOptions {
            persist_window: false,
            renderer: eframe::Renderer::Wgpu,
            viewport: egui::ViewportBuilder::default()
                .with_title("OXY Engine — QA variáveis do jogo")
                .with_inner_size([1440., 900.])
                .with_active(false),
            event_loop_builder: Some(Box::new(|b| {
                b.with_any_thread(true);
            })),
            ..Default::default()
        },
        Box::new(move |cc| {
            let mut qa = NativeQa::new(cc, path, artifacts, shared);
            qa.actions = VecDeque::from([
                Action::Click("Projeto"),
                Action::Click("Variáveis do jogo…"),
                Action::Wait(4),
                Action::Screenshot("variables-empty.png"),
                Action::Click("Nome da nova variável"),
                Action::Text("Melhor tempo"),
                Action::Click("Criar variável"),
                Action::Check("var_created"),
                Action::Click("Salva entre partidas: Melhor tempo"),
                Action::Check("var_persistent"),
                Action::Screenshot("variables.png"),
                Action::Click("Excluir variável Melhor tempo"),
                Action::Wait(4),
                Action::Check("var_delete_asked"),
                Action::Screenshot("variable-delete-used.png"),
                Action::Click("Cancelar"),
                Action::Click("Nome da nova variável"),
                Action::Text("Mortes"),
                Action::Key(Key::Enter, false),
                Action::Check("var_second"),
                Action::Click("Mortes"),
                Action::Key(Key::A, true),
                Action::Text("Quedas"),
                Action::Key(Key::Enter, false),
                Action::Check("var_renamed"),
                Action::Click("Excluir variável Quedas"),
                Action::Wait(4),
                Action::Check("var_unused"),
                Action::Screenshot("variable-delete-unused.png"),
                Action::Click("Confirmar exclusão da variável"),
                Action::Check("var_deleted"),
                Action::Click("Fechar variáveis do jogo"),
                Action::Wait(4),
                Action::Check("var_kept"),
                // Each test saves Melhor tempo at its initial value; Parar and Jogar keep the
                // test progress.
                Action::Click("Jogar"),
                Action::Wait(10),
                Action::Click("Parar"),
                Action::Click("Jogar"),
                Action::Wait(10),
                Action::Click("Parar"),
                Action::Click("Projeto"),
                Action::Click("Variáveis do jogo…"),
                Action::Wait(4),
                Action::Check("var_test_progress"),
                Action::Click("Apagar progresso do teste"),
                Action::Wait(4),
                Action::Check("var_test_cleared"),
                Action::Click("Fechar variáveis do jogo"),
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
    std::fs::write(output.join("native-variables.txt"), &text).unwrap();
    assert!(report.done && report.error.is_none(), "{text}");
    assert_eq!(report.screenshots.len(), 4, "{text}");
}
