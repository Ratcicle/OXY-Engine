use super::*;
use oxy_core::document::{Layout, Value};

const DOOR: &str = "scripts/porta.luau";
const BROKEN: &str = "scripts/quebrado.luau";
const COUNT: &str = "Pista/contagem.luau";
/// A script at the project's root, and the file of the same name outside it.
const LIFE: &str = "vida.luau";
const LIFE_INSIDE: &str = "-- dentro\nlocal M = {}\nM.attributes = { Vida = 3 }\nreturn M\n";
const LIFE_OUTSIDE: &str = "-- fora\nreturn {}\n";
/// A script outside the project, which a drop copies into it.
const SPIN: &str = "local M = {}\nM.attributes = { Velocidade = 90 }\nreturn M\n";
/// The door of the code tab's flow: it prints at line 3 and fails at line 6 every step.
const VIEWED: &str = "local Porta = {}\nfunction Porta.on_start(self)\n    print(\"Porta pronta\")\nend\n\
                      function Porta.on_step(self)\n    self.attr.Nada = 1\nend\nreturn Porta\n";
/// The door of the card's flow, as written at first, and after an agent added Tranca to it.
const DOOR_TEXT: &str = "local Porta = {}\nPorta.attributes = { Aberta = false }\nfunction \
                         Porta.on_start(self)\n    self.attr.Aberta = false\nend\nreturn Porta\n";
const DOOR_LOCKED: &str = "local Porta = {}\nPorta.attributes = { Aberta = false, Tranca = true \
                           }\nfunction Porta.on_start(self)\n    self.attr.Aberta = false\nend\n\
                           return Porta\n";
/// The same door after an agent fixed it.
const FIXED: &str = "local Porta = {}\n-- Consertado pelo agente.\nfunction Porta.on_start(self)\n    \
                     print(\"Porta consertada\")\nend\nreturn Porta\n";

impl NativeQa {
    pub(super) fn check_scripts(&mut self, label: &str) -> Result<(), String> {
        if label.starts_with("sc7_view") {
            return self.check_code_view(label);
        }
        let object = |name: &str| {
            self.editor
                .scene()
                .entities
                .iter()
                .find(|e| e.name == name)
                .cloned()
                .ok_or_else(|| format!("{name} sumiu"))
        };
        let (door, floor) = (object("Porta")?, object("Chão")?);
        let paths: Vec<&str> = door.scripts.iter().map(|s| s.path.as_str()).collect();
        let floor_paths: Vec<&str> = floor.scripts.iter().map(|s| s.path.as_str()).collect();
        let visible = |text: &str| self.surface.texts.iter().any(|t| t.text == text);
        let starts = |text: &str| self.surface.texts.iter().any(|t| t.text.starts_with(text));
        let told = |line: &str| self.editor.console.messages.iter().any(|m| m == line);
        // The note of a script without attributes, told whole on its line, before the switch.
        let whole_note = |script: &str| {
            let switch = self.editor.qa_icon_rect(&format!("{script} ligado"));
            let note = self.surface.texts.iter().find(|t| {
                t.text == "sem atributos"
                    && switch.is_some_and(|s| (t.rect.center().y - s.center().y).abs() < 6.)
            });
            match (note, switch) {
                (Some(note), Some(switch))
                    if !note.elided && note.rect.right() <= switch.left() =>
                {
                    Ok(())
                }
                _ => Err(format!(
                    "A nota sem atributos de {script} não aparece inteira"
                )),
            }
        };
        let has = |e: &oxy_core::document::Entity, name: &str| e.attributes.contains_key(name);
        let root = self
            .editor
            .path
            .as_deref()
            .and_then(Path::parent)
            .ok_or("O projeto não tem pasta")?
            .to_owned();
        let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap_or_default();
        let undo = self.editor.qa_undo_label();
        let undo_is = |expected: &str| {
            if undo == Some(expected) {
                Ok(())
            } else {
                Err(format!("Desfazer nomeia {undo:?}, não {expected}"))
            }
        };
        // What a script dragged now would be attached to when dropped: the object, or the
        // Properties panel (none), and how the labels name it.
        let lands = |object: Option<&Id>, name: &str| {
            let shown = self.editor.qa_drop_shown();
            if shown == Some((object.map(String::as_str), name)) {
                Ok(())
            } else {
                Err(format!("O arrasto cairia em {shown:?}, não em {name}"))
            }
        };
        let shows = |texts: &[&str]| {
            texts.iter().try_for_each(|text| {
                if visible(text) {
                    Ok(())
                } else {
                    Err(format!("A janela não mostra {text}"))
                }
            })
        };
        match label {
            "sc7_empty" => {
                if !door.scripts.is_empty() {
                    return Err("A Porta começa com scripts".into());
                }
                // Not the bare word "Scripts": it is the name of this project, in the title bar.
                for gone in ["+ Anexar script", "Nenhum script."] {
                    if visible(gone) {
                        return Err(format!("As Propriedades ainda mostram {gone}"));
                    }
                }
                if self.surface.texts.iter().any(|t| t.text.starts_with("{ }")) {
                    return Err("A Hierarquia marcou { } num objeto sem scripts".into());
                }
            }
            "sc7_drag_row" => {
                lands(Some(&door.id), "Porta")?;
                shows(&["Arrastando porta.luau"])?;
                if !starts("Soltar anexa") || !visible(" a Porta") {
                    return Err(
                        "O rótulo no ponteiro não diz Soltar anexa porta.luau a Porta".into(),
                    );
                }
            }
            "sc7_cancelled" => {
                if !door.scripts.is_empty() || undo == Some("Anexar script") {
                    return Err("Esc não cancelou o arrasto do script".into());
                }
                if self.editor.qa_drop_shown().is_some() || visible("Arrastando porta.luau") {
                    return Err("O arrasto cancelado continua na tela".into());
                }
            }
            "sc7_attached" => {
                if paths != [DOOR] || !door.scripts[0].enabled {
                    return Err(format!("Soltar na linha da Hierarquia deixou {paths:?}"));
                }
                if door.attributes.get("Aberta") != Some(&Value::Bool(false)) {
                    return Err("Anexar não criou o atributo declarado Aberta".into());
                }
                undo_is("Anexar script")?;
                // The card of the script opens with its attribute.
                shows(&["{ } 1", "Atributos (porta.luau)", "Aberta"])?;
                for gone in ["sem erros", "Usado por 1 objeto · ", "Ligado"] {
                    if visible(gone) {
                        return Err(format!("O cartão do script ainda mostra {gone}"));
                    }
                }
            }
            "sc7_off" => {
                if door.scripts.first().is_none_or(|s| s.enabled) {
                    return Err("O interruptor do cartão não desligou o script".into());
                }
                undo_is("Desligar script")?;
            }
            "sc7_on" => {
                if door.scripts.first().is_none_or(|s| !s.enabled) {
                    return Err("Ctrl+Z não religou o script".into());
                }
            }
            "sc7_drag_panel" => {
                lands(None, "Porta")?;
                shows(&["Arrastando quebrado.luau", "Solte para anexar a Porta"])?;
            }
            "sc7_failing" => {
                if paths != [DOOR, BROKEN] {
                    return Err(format!("O segundo script não foi anexado: {paths:?}"));
                }
                // A script that does not load is a line, with how it fails under its name, and
                // says nothing of attributes it is not known to declare.
                shows(&["{ } 2 !", "quebrado.luau", "1 erro na linha 2"])?;
                if visible("sem atributos") {
                    return Err("O script que não carrega diz sem atributos".into());
                }
            }
            "sc7_drag_already" => {
                if self.editor.qa_drop_shown().is_some() || visible("Solte para anexar a Porta") {
                    return Err("O painel oferece anexar um script que a Porta já tem".into());
                }
            }
            "sc7_already" => {
                if paths != [DOOR, BROKEN] || !told("quebrado.luau já está anexado a Porta.") {
                    return Err(format!("Soltar de novo não avisou: {paths:?}"));
                }
                undo_is("Anexar script")?;
            }
            "sc7_moved" | "sc7_card_down" => {
                if paths != [BROKEN, DOOR] {
                    return Err(format!("Mover deixou {paths:?}"));
                }
                undo_is("Reordenar scripts")?;
            }
            "sc7_order" => {
                if paths != [DOOR, BROKEN] {
                    return Err(format!("Mover de volta deixou {paths:?}"));
                }
                undo_is("Reordenar scripts")?;
            }
            "sc7_code" | "sc7_card_code" => {
                let expected = if label == "sc7_code" {
                    (BROKEN, 2)
                } else {
                    (DOOR, 1)
                };
                if self.editor.qa_code_view() != Some(expected) {
                    return Err(format!(
                        "Ver código abriu {:?}, não {expected:?}",
                        self.editor.qa_code_view()
                    ));
                }
                shows(&["Somente leitura", expected.0])?;
            }
            "sc7_code_closed" => {
                if self.editor.qa_code_view().is_some() || visible("Somente leitura") {
                    return Err("Fechar código não fechou a aba".into());
                }
            }
            "sc7_line_off" => {
                if door.scripts.get(1).is_none_or(|s| s.enabled) {
                    return Err("O interruptor da linha não desligou o script".into());
                }
                undo_is("Desligar script")?;
            }
            "sc7_line_on" => {
                if door.scripts.get(1).is_none_or(|s| !s.enabled) {
                    return Err("Ctrl+Z não religou o script da linha".into());
                }
            }
            "sc7_detached" => {
                if paths != [DOOR] {
                    return Err(format!("Desanexar deixou {paths:?}"));
                }
                undo_is("Remover script")?;
                if !visible("{ } 1") || visible("{ } 1 !") {
                    return Err("A Hierarquia não voltou a { } 1 sem erro".into());
                }
            }
            "sc7_detach_undone" => {
                if paths != [DOOR, BROKEN] {
                    return Err(format!(
                        "Ctrl+Z não devolveu o script desanexado: {paths:?}"
                    ));
                }
            }
            "sc7_card_detached" => {
                if paths != [BROKEN] {
                    return Err(format!("Desanexar pelo cartão deixou {paths:?}"));
                }
                undo_is("Remover script")?;
                // The attribute stays, in the card of those no attached script declares.
                if !door.attributes.contains_key("Aberta") {
                    return Err("Desanexar tirou o atributo declarado".into());
                }
                if !visible("Atributos") || visible("Atributos (porta.luau)") {
                    return Err("O atributo sem script não foi para o cartão Atributos".into());
                }
            }
            "sc7_drag_scene" => {
                lands(Some(&floor.id), "Chão")?;
                shows(&["Arrastando contagem.luau"])?;
                if !starts("Soltar anexa") || !visible(" a Chão") {
                    return Err(
                        "O rótulo no ponteiro não diz Soltar anexa contagem.luau a Chão".into(),
                    );
                }
            }
            "sc7_scene_attached" => {
                if floor_paths != [COUNT] || paths != [DOOR, BROKEN] {
                    return Err(format!(
                        "Soltar na cena deixou {floor_paths:?} no Chão e {paths:?} na Porta"
                    ));
                }
                undo_is("Anexar script")?;
                // The object dropped on is selected, and its line shows.
                if self.editor.selected.as_ref() != Some(&floor.id) {
                    return Err("Soltar no objeto da cena não o selecionou".into());
                }
                shows(&["contagem.luau", "sem atributos"])?;
                whole_note("contagem.luau")?;
            }
            "sc7_outside_hover" => {
                lands(Some(&door.id), "Porta")?;
                shows(&[
                    "Arrastando girar.luau",
                    "Solte para anexar a Porta",
                    "Copiado para a pasta do projeto.",
                ])?;
            }
            "sc7_outside_dropped" => {
                if read("girar.luau") != SPIN {
                    return Err("O arquivo de fora não foi copiado para a pasta do projeto".into());
                }
                if paths != [DOOR, BROKEN, "girar.luau"] {
                    return Err(format!("O arquivo copiado não foi anexado: {paths:?}"));
                }
                if door.attributes.get("Velocidade") != Some(&Value::Number(90.)) {
                    return Err("Anexar o arquivo de fora não criou Velocidade".into());
                }
                undo_is("Anexar script")?;
                if self.editor.selected.as_ref() != Some(&door.id) {
                    return Err("Soltar na linha da Porta não a selecionou".into());
                }
                if !told("girar.luau foi copiado para a pasta do projeto.") {
                    return Err("O Console não registrou a cópia".into());
                }
                shows(&["Atributos (girar.luau)", "Velocidade"])?;
            }
            "sc7_clash" | "sc7_clash_again" => {
                if !self.editor.qa_drop_dialog() {
                    return Err("O nome repetido não abriu o diálogo".into());
                }
                shows(&[
                    "Já existe vida.luau na pasta do projeto",
                    "Anexar o que já existe",
                    "Cancelar",
                ])?;
                // Until the person answers, nothing changes.
                let attached = if label == "sc7_clash" {
                    paths.contains(&LIFE)
                } else {
                    floor_paths.contains(&LIFE)
                };
                if read(LIFE) != LIFE_INSIDE || attached {
                    return Err("O diálogo aberto já mudou o arquivo ou o objeto".into());
                }
            }
            "sc7_clash_attached" => {
                if self.editor.qa_drop_dialog() || paths != [DOOR, BROKEN, "girar.luau", LIFE] {
                    return Err(format!("Anexar o que já existe deixou {paths:?}"));
                }
                if read(LIFE) != LIFE_INSIDE {
                    return Err("O arquivo do projeto foi substituído pelo de fora".into());
                }
                if door.attributes.get("Vida") != Some(&Value::Number(3.)) {
                    return Err("O script que já existia não criou Vida".into());
                }
            }
            "sc7_clash_cancelled" => {
                if self.editor.qa_drop_dialog() || floor_paths != [COUNT] {
                    return Err(format!("Cancelar deixou {floor_paths:?} no Chão"));
                }
                if read(LIFE) != LIFE_INSIDE {
                    return Err("Cancelar mudou o arquivo do projeto".into());
                }
            }
            "sc7_refused" => {
                if !told("Só se importam arquivos .luau, .png e .wav, não notas.txt.") {
                    return Err("O arquivo que não é script não foi recusado com aviso".into());
                }
                if root.join("notas.txt").exists() || floor_paths != [COUNT] {
                    return Err("O arquivo recusado mudou o projeto".into());
                }
            }
            "sc7_library_copy" => {
                if read("extra.luau") != SPIN {
                    return Err("Soltar na Biblioteca não copiou o arquivo".into());
                }
                let attached = self
                    .editor
                    .scene()
                    .entities
                    .iter()
                    .any(|e| e.scripts.iter().any(|s| s.path == "extra.luau"));
                if attached {
                    return Err("Soltar na Biblioteca anexou o script a um objeto".into());
                }
                if self.editor.qa_library_selection() != ["extra.luau"] {
                    return Err(format!(
                        "A Biblioteca selecionou {:?}",
                        self.editor.qa_library_selection()
                    ));
                }
            }
            "sc7_door_on_floor" => {
                if floor_paths != [COUNT, DOOR] || !has(&floor, "Aberta") {
                    return Err(format!("Soltar porta.luau no Chão deixou {floor_paths:?}"));
                }
                std::fs::write(root.join(DOOR), DOOR_LOCKED).map_err(|e| e.to_string())?;
            }
            "sc7_lacking" => {
                if has(&door, "Tranca") || has(&floor, "Tranca") {
                    return Err("Tranca apareceu antes do botão".into());
                }
                shows(&[
                    "Atributos (porta.luau)",
                    "Falta 1 atributo: Tranca",
                    "Criar atributos que faltam",
                    "Criar nos 2 objetos que usam o script",
                ])?;
            }
            "sc7_created" => {
                if door.attributes.get("Tranca") != Some(&Value::Bool(true)) {
                    return Err("Criar atributos que faltam não criou Tranca na Porta".into());
                }
                if has(&floor, "Tranca") {
                    return Err("O botão deste objeto criou Tranca no Chão".into());
                }
                undo_is("Criar atributos que faltam")?;
                if visible("Falta 1 atributo: Tranca") || visible("Criar atributos que faltam") {
                    return Err("O cartão ainda diz que falta Tranca".into());
                }
                shows(&["Tranca"])?;
            }
            "sc7_create_undone" => {
                if has(&door, "Tranca") {
                    return Err("Ctrl+Z não tirou Tranca da Porta".into());
                }
                shows(&[
                    "Falta 1 atributo: Tranca",
                    "Criar nos 2 objetos que usam o script",
                ])?;
            }
            "sc7_created_everywhere" => {
                if !has(&door, "Tranca") || !has(&floor, "Tranca") {
                    return Err("Criar nos 2 objetos não criou Tranca nos dois".into());
                }
                undo_is("Criar atributos que faltam")?;
                if visible("Criar nos 2 objetos que usam o script") {
                    return Err("O atalho para todos continua depois de criar".into());
                }
            }
            "sc7_everywhere_undone" => {
                if has(&door, "Tranca") || has(&floor, "Tranca") {
                    return Err("Um Ctrl+Z não tirou Tranca dos dois objetos".into());
                }
                std::fs::write(root.join(DOOR), DOOR_TEXT).map_err(|e| e.to_string())?;
            }
            _ => return Err(format!("Verificação de scripts desconhecida: {label}")),
        }
        Ok(())
    }

    /// The checks of the code tab's flow: opened from the script's menu and from a Console error, the
    /// line asked for highlighted, a reload while it shows, the file deleted, and the seal of a
    /// graph of nodes.
    fn check_code_view(&mut self, label: &str) -> Result<(), String> {
        let visible = |text: &str| self.surface.texts.iter().any(|t| t.text == text);
        let starts = |text: &str| self.surface.texts.iter().any(|t| t.text.starts_with(text));
        let root = self
            .editor
            .path
            .as_deref()
            .and_then(Path::parent)
            .ok_or("O projeto não tem pasta")?
            .to_owned();
        let state = self.editor.qa_code_state();
        let text = state.and_then(|(text, _, _)| text).unwrap_or_default();
        let shown = state.map_or((0, 0), |(_, shown, _)| shown);
        match label {
            "sc7_view_card" => {
                if self.editor.qa_code_view() != Some((DOOR, 1)) {
                    return Err(format!(
                        "Ver código abriu {:?}, não porta.luau na linha 1",
                        self.editor.qa_code_view()
                    ));
                }
                for text in [DOOR, "Somente leitura", "Usado por Porta", "Copiar caminho"] {
                    if !visible(text) {
                        return Err(format!("O cabeçalho do código não mostra {text}"));
                    }
                }
                if !text.contains("Porta pronta") || shown.0 != 1 {
                    return Err(format!("A aba não mostra o código do início: {shown:?}"));
                }
                if visible("1 erro") {
                    return Err("O código diz que falha antes do teste".into());
                }
            }
            "sc7_view_console" => {
                for text in [
                    "Script",
                    "Porta · Porta pronta",
                    "porta.luau:3",
                    "Erro",
                    "porta.luau:6 →",
                ] {
                    if !visible(text) {
                        return Err(format!("O Console não mostra {text}"));
                    }
                }
                if !visible("Recarga dos scripts") {
                    return Err("As Propriedades não dizem que o teste recarrega os scripts".into());
                }
                if !starts("Porta · o atributo Nada") {
                    return Err("O Console não mostra o erro sem o lugar repetido".into());
                }
                let repeated = self.surface.texts.iter().any(|t| {
                    t.text
                        .strip_prefix('×')
                        .and_then(|n| n.parse::<u64>().ok())
                        .is_some_and(|n| n >= 2)
                });
                if !repeated {
                    return Err("O erro repetido não mostra quantas vezes aconteceu".into());
                }
            }
            "sc7_view_filtered" => {
                if !visible("Mostrar: Erros e avisos") || !visible("porta.luau:6 →") {
                    return Err("Mostrar: Erros e avisos escondeu o erro".into());
                }
                if visible("porta.luau:3") {
                    return Err("Mostrar: Erros e avisos mostrou o print".into());
                }
            }
            "sc7_view_line" => {
                if self.editor.qa_code_view() != Some((DOOR, 6)) {
                    return Err(format!(
                        "O link do erro abriu {:?}, não porta.luau na linha 6",
                        self.editor.qa_code_view()
                    ));
                }
                if !(shown.0..=shown.1).contains(&6) {
                    return Err(format!("A linha 6 não ficou à vista: {shown:?}"));
                }
                if !visible("1 erro") || !starts("Linha 6: ") {
                    return Err("O erro não aparece embaixo da linha 6".into());
                }
            }
            "sc7_view_rewrite" => {
                std::fs::write(root.join(DOOR), FIXED).map_err(|e| e.to_string())?;
            }
            "sc7_view_reloaded" => {
                let reloaded = "Script recarregado: scripts/porta.luau (1 objeto)";
                if !self.editor.console.messages.iter().any(|m| m == reloaded) {
                    return Err("O Console não disse que o script recarregou".into());
                }
                if !text.contains("Porta consertada") {
                    return Err("A aba não releu o arquivo regravado".into());
                }
                if visible("1 erro") || starts("Linha 6: ") {
                    return Err("O erro corrigido continua marcado".into());
                }
            }
            "sc7_view_fixed_error" => {
                if !visible("Erro") || !visible("porta.luau:6 →") {
                    return Err("O Console perdeu o erro que a recarga corrigiu".into());
                }
                if !starts("Porta · o atributo Nada") || starts("Porta · scripts/porta.luau:6") {
                    return Err("O erro corrigido voltou a mostrar o lugar no texto".into());
                }
            }
            "sc7_view_delete" => {
                std::fs::remove_file(root.join(DOOR)).map_err(|e| e.to_string())?;
            }
            "sc7_view_deleted" => {
                if !state.is_some_and(|(_, _, deleted)| deleted) || !visible("Arquivo excluído") {
                    return Err("A aba não disse que o arquivo foi excluído".into());
                }
            }
            "sc7_view_seal" => {
                if !visible("Nós (legado)") {
                    return Err("A Lógica não mostra o selo Nós (legado) no grafo".into());
                }
            }
            "sc7_view_no_seal" => {
                if visible("Nós (legado)") {
                    return Err("O selo Nós (legado) apareceu num objeto sem nós".into());
                }
            }
            _ => return Err(format!("Verificação do código desconhecida: {label}")),
        }
        Ok(())
    }
}

#[test]
#[ignore = "Real native WGPU scripts in the Properties, dropped from the Library and from outside; RawInput only"]
#[cfg(target_os = "windows")]
fn native_scripts_card() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("v0.7/scripts-card");
    std::fs::create_dir_all(&output).unwrap();
    // The project's folder and, beside it, the files another program drags in.
    let base = std::env::temp_dir().join(format!("oxy-scripts-card-{}", new_id()));
    let root = base.join("projeto");
    for (path, text) in [
        (DOOR, DOOR_TEXT),
        (BROKEN, "local M = {\nreturn M\n"),
        (COUNT, "return {}\n"),
        (LIFE, LIFE_INSIDE),
        ("../fora/girar.luau", SPIN),
        ("../fora/extra.luau", SPIN),
        ("../fora/vida.luau", LIFE_OUTSIDE),
        ("../fora/notas.txt", "Não é um script.\n"),
    ] {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let path = root.join("project.oxy.json");
    let mut project = oxy_core::editing::blank_project("Scripts", SceneKind::ThreeD).unwrap();
    // A project in folders: one of the old layout keeps its notice over the end of the dock.
    project.layout = Layout::Tree;
    project.scenes[0].entities.extend([
        oxy_core::document::Entity::new("Porta", None),
        // At the origin, where the flow drops a script on it in the scene view.
        oxy_core::document::Entity::new("Chão", Some(oxy_core::document::Primitive::Cube)),
    ]);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA scripts nas Propriedades",
        eframe::NativeOptions {
            persist_window: false,
            renderer: eframe::Renderer::Wgpu,
            viewport: egui::ViewportBuilder::default()
                .with_title("OXY Engine — QA scripts nas Propriedades")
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
                Action::Wait(6),
                // Every script of the project in one list, tall enough for all of them.
                Action::DockHeight(300.),
                Action::Click("Todos os recursos"),
                Action::SelectEntity("Porta"),
                Action::Wait(4),
                Action::Check("sc7_empty"),
                // Dragged from the Library over a row of the Hierarchy; Esc cancels.
                Action::DragHold("Recurso: porta", "Objeto: Porta"),
                Action::Wait(4),
                Action::Check("sc7_drag_row"),
                Action::Screenshot("scripts-drag-row.png"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
                Action::Release,
                Action::Wait(3),
                Action::Check("sc7_cancelled"),
                // Dropped on the row: attached, and its card opens.
                Action::DragHold("Recurso: porta", "Objeto: Porta"),
                Action::Wait(4),
                Action::Release,
                Action::Wait(4),
                Action::Check("sc7_attached"),
                Action::Screenshot("scripts-card.png"),
                Action::ClickControl("porta.luau ligado"),
                Action::Wait(2),
                Action::Check("sc7_off"),
                Action::Key(Key::Z, true),
                Action::Wait(2),
                Action::Check("sc7_on"),
                // Dropped on the Properties panel: a script without attributes is a line, and
                // this one fails.
                Action::DragHold("Recurso: quebrado", "Painel de Propriedades"),
                Action::Wait(4),
                Action::Check("sc7_drag_panel"),
                Action::Screenshot("scripts-drag-panel.png"),
                Action::Release,
                Action::Wait(6),
                Action::Check("sc7_failing"),
                Action::Screenshot("scripts-error.png"),
                // Dropped again: nothing changes, and the notices say why.
                Action::DragHold("Recurso: quebrado", "Painel de Propriedades"),
                Action::Wait(4),
                Action::Check("sc7_drag_already"),
                Action::Release,
                Action::Wait(4),
                Action::Check("sc7_already"),
                // The menu of the line: each of its actions.
                Action::ClickControl("Mais ações de quebrado.luau"),
                Action::Wait(2),
                Action::Click("Mover para cima"),
                Action::Wait(2),
                Action::Check("sc7_moved"),
                Action::ClickControl("Mais ações de quebrado.luau"),
                Action::Wait(2),
                Action::Click("Ver código"),
                Action::Wait(4),
                Action::Check("sc7_code"),
                Action::Screenshot("scripts-code.png"),
                Action::Click("Fechar código"),
                Action::Wait(2),
                Action::Check("sc7_code_closed"),
                Action::ClickControl("Mais ações de quebrado.luau"),
                Action::Wait(2),
                Action::Click("Mover para baixo"),
                Action::Wait(2),
                Action::Check("sc7_order"),
                Action::ClickControl("quebrado.luau ligado"),
                Action::Wait(2),
                Action::Check("sc7_line_off"),
                Action::Key(Key::Z, true),
                Action::Wait(2),
                Action::Check("sc7_line_on"),
                // The menu of the card: the same actions.
                Action::ClickControl("Mais ações de porta.luau"),
                Action::Wait(2),
                Action::Click("Mover para baixo"),
                Action::Wait(2),
                Action::Check("sc7_card_down"),
                Action::ClickControl("Mais ações de porta.luau"),
                Action::Wait(2),
                Action::Click("Mover para cima"),
                Action::Wait(2),
                Action::Check("sc7_order"),
                Action::ClickControl("Mais ações de porta.luau"),
                Action::Wait(2),
                Action::Click("Ver código"),
                Action::Wait(4),
                Action::Check("sc7_card_code"),
                Action::Click("Fechar código"),
                Action::Wait(2),
                Action::Check("sc7_code_closed"),
                Action::ClickControl("Mais ações de quebrado.luau"),
                Action::Wait(2),
                Action::Click("Desanexar"),
                Action::Wait(4),
                Action::Check("sc7_detached"),
                Action::Key(Key::Z, true),
                Action::Wait(2),
                Action::Check("sc7_detach_undone"),
                Action::ClickControl("Mais ações de porta.luau"),
                Action::Wait(2),
                Action::Click("Desanexar"),
                Action::Wait(4),
                Action::Check("sc7_card_detached"),
                Action::Key(Key::Z, true),
                Action::Wait(2),
                Action::Check("sc7_detach_undone"),
                // Dropped on an object in the scene view: the object is selected.
                Action::DragHoldWorld("Recurso: contagem", [0., 0., 0.]),
                Action::Wait(4),
                Action::Check("sc7_drag_scene"),
                Action::Screenshot("scripts-drag-scene.png"),
                Action::Release,
                Action::Wait(4),
                Action::Check("sc7_scene_attached"),
                // Again from the Library in icons: the same drag, the same label, the same step.
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Click("Ícones"),
                Action::Wait(4),
                Action::DragHoldWorld("Recurso: contagem", [0., 0., 0.]),
                Action::Wait(4),
                Action::Check("sc7_drag_scene"),
                Action::Release,
                Action::Wait(4),
                Action::Check("sc7_scene_attached"),
                Action::Click("Lista"),
                Action::Wait(4),
                // A file dragged in from another program: copied into the project and attached.
                Action::HoverFile("../fora/girar.luau", "Objeto: Porta"),
                Action::Wait(4),
                Action::Check("sc7_outside_hover"),
                Action::Screenshot("scripts-outside.png"),
                Action::DropFile,
                Action::Wait(6),
                Action::Check("sc7_outside_dropped"),
                // The project has a script of that name: nothing is replaced, and a dialog asks.
                Action::HoverFile("../fora/vida.luau", "Painel de Propriedades"),
                Action::Wait(4),
                Action::DropFile,
                Action::Wait(4),
                Action::Check("sc7_clash"),
                Action::Screenshot("scripts-outside-clash.png"),
                Action::Click("Anexar o que já existe"),
                Action::Wait(4),
                Action::Check("sc7_clash_attached"),
                // The same file dropped on the object in the scene view, and Cancelar.
                Action::HoverFileWorld("../fora/vida.luau", [0., 0., 0.]),
                Action::Wait(4),
                Action::DropFile,
                Action::Wait(4),
                Action::Check("sc7_clash_again"),
                Action::Click("Cancelar"),
                Action::Wait(4),
                Action::Check("sc7_clash_cancelled"),
                // What is no script is refused; a script dropped on the Library is only copied.
                Action::HoverFile("../fora/notas.txt", "Painel de Propriedades"),
                Action::Wait(4),
                Action::DropFile,
                Action::Wait(4),
                Action::Check("sc7_refused"),
                Action::HoverFile("../fora/extra.luau", "Painel da Biblioteca"),
                Action::Wait(4),
                Action::DropFile,
                Action::Wait(6),
                Action::Check("sc7_library_copy"),
                // porta.luau on the floor too; then an agent adds Tranca to it: both lack it.
                Action::DragHoldWorld("Recurso: porta", [0., 0., 0.]),
                Action::Wait(4),
                Action::Release,
                Action::Wait(4),
                Action::Check("sc7_door_on_floor"),
                Action::Key(Key::F5, false),
                Action::Wait(6),
                Action::SelectEntity("Porta"),
                Action::Wait(4),
                Action::Check("sc7_lacking"),
                Action::Screenshot("scripts-missing.png"),
                // This object, one undo step; then every object that uses the script, one step.
                Action::ClickControl("Criar atributos que faltam"),
                Action::Wait(4),
                Action::Check("sc7_created"),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Check("sc7_create_undone"),
                Action::ClickControl("Criar nos 2 objetos que usam o script"),
                Action::Wait(4),
                Action::Check("sc7_created_everywhere"),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Check("sc7_everywhere_undone"),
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
    std::fs::write(output.join("native-scripts-card.txt"), &text).unwrap();
    let _ = std::fs::remove_dir_all(&base);
    assert!(report.done && report.error.is_none(), "{text}");
    assert_eq!(report.screenshots.len(), 9, "{text}");
}

#[test]
#[ignore = "Real native WGPU code tab, Console script lines and the Nós (legado) seal; RawInput only"]
#[cfg(target_os = "windows")]
fn native_scripts_viewer() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("v0.7/scripts-viewer");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-scripts-viewer-{}", new_id()));
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    std::fs::write(root.join(DOOR), VIEWED).unwrap();
    let path = root.join("project.oxy.json");
    let mut project = oxy_core::editing::blank_project("Código", SceneKind::ThreeD).unwrap();
    // A 0.7 project, in folders: opening one of the old layout leaves its notice up until it is
    // dismissed, over the right end of the dock, where the Console puts its links.
    project.layout = Layout::Tree;
    let scene = project.start_scene.clone();
    // A tile whose logic is a node that waits for a click, which the test never gives.
    oxy_core::command::apply(
        &mut project,
        &scene,
        &oxy_core::command::parse(&serde_json::json!([
            {"op": "create_entity", "kind": {"type": "group"}, "name": "Ladrilho"},
            {"op": "add_node", "entity": "$0", "operation": "event.click"},
        ]))
        .unwrap(),
    )
    .unwrap();
    let mut door = oxy_core::document::Entity::new("Porta", None);
    door.scripts = vec![oxy_core::script::ScriptRef::new(DOOR)];
    project.scenes[0].entities.push(door);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA visualizador de código",
        eframe::NativeOptions {
            persist_window: false,
            renderer: eframe::Renderer::Wgpu,
            viewport: egui::ViewportBuilder::default()
                .with_title("OXY Engine — QA visualizador de código")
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
                Action::SelectEntity("Porta"),
                Action::Wait(4),
                // Ver código is in the menu of the script's line.
                Action::ClickControl("Mais ações de porta.luau"),
                Action::Wait(2),
                Action::Click("Ver código"),
                Action::Wait(4),
                Action::Check("sc7_view_card"),
                Action::Screenshot("viewer-card.png"),
                Action::Click("Jogar"),
                Action::Wait(30),
                Action::Click("Console"),
                Action::Wait(4),
                Action::Check("sc7_view_console"),
                Action::Screenshot("viewer-console.png"),
                Action::Click("Mostrar: Tudo"),
                Action::Click("Erros e avisos"),
                Action::Wait(4),
                Action::Check("sc7_view_filtered"),
                Action::Click("porta.luau:6 →"),
                Action::Wait(4),
                Action::Check("sc7_view_line"),
                Action::Screenshot("viewer-error-line.png"),
                // An agent fixes the file while the test runs: the test reloads it and the tab
                // reads it again.
                Action::Check("sc7_view_rewrite"),
                // The scripts' watcher looks every 300 ms and reloads at two equal looks.
                Action::WaitSeconds(1.5),
                Action::Click("print(\"Porta consertada\")"),
                Action::Wait(2),
                Action::Check("sc7_view_reloaded"),
                Action::Screenshot("viewer-reloaded.png"),
                // The error the reload fixed stays in the Console as it was, its link included.
                Action::Click("Console"),
                Action::Wait(4),
                Action::Check("sc7_view_fixed_error"),
                Action::Click("porta.luau:6 →"),
                Action::Wait(4),
                Action::Click("Parar"),
                Action::Wait(4),
                Action::Check("sc7_view_delete"),
                Action::Wait(60),
                Action::Click("Arquivo excluído"),
                Action::Check("sc7_view_deleted"),
                Action::Screenshot("viewer-deleted.png"),
                Action::SelectEntity("Ladrilho"),
                Action::Click("Lógica"),
                Action::Wait(4),
                Action::Check("sc7_view_seal"),
                Action::Screenshot("viewer-seal.png"),
                Action::SelectEntity("Porta"),
                Action::Wait(4),
                Action::Check("sc7_view_no_seal"),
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
    std::fs::write(output.join("native-scripts-viewer.txt"), &text).unwrap();
    let _ = std::fs::remove_dir_all(&root);
    assert!(report.done && report.error.is_none(), "{text}");
    assert_eq!(report.screenshots.len(), 6, "{text}");
}
