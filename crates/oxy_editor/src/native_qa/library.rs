use super::*;
use crate::app::headless::Headless;
use oxy_core::document::{Asset, AssetKind, Entity, Layout, Primitive, Project};

/// The project of the Library's flow, its name as the root of the PASTAS column.
const NAME: &str = "Pastas QA";

/// A mono 16-bit PCM WAV of `samples` silent samples.
fn wav(samples: u32) -> Vec<u8> {
    let data = samples * 2;
    let mut bytes = Vec::new();
    bytes.extend(b"RIFF");
    bytes.extend((36 + data).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16_u32.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes());
    bytes.extend(8000_u32.to_le_bytes());
    bytes.extend(16000_u32.to_le_bytes());
    bytes.extend(2_u16.to_le_bytes());
    bytes.extend(16_u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(data.to_le_bytes());
    bytes.extend(vec![0_u8; data as usize]);
    bytes
}

impl NativeQa {
    pub(super) fn check_library(&mut self, label: &str) -> Result<(), String> {
        let root = self
            .editor
            .path
            .as_deref()
            .and_then(Path::parent)
            .ok_or("O projeto não tem pasta")?
            .to_owned();
        let thumbnail = label == "lib12_large" && self.editor.qa_library_thumbnail("Pedra");
        let (icons, icon_size) = self.editor.qa_library_icons();
        let control = |name: &str| self.editor.qa_icon_rect(name);
        let visible = |text: &str| self.surface.texts.iter().any(|t| t.text == text);
        let contains = |text: &str| self.surface.texts.iter().any(|t| t.text.contains(text));
        let undo = self.editor.qa_undo_label();
        let undo_is = |expected: &str| {
            if undo == Some(expected) {
                Ok(())
            } else {
                Err(format!("Desfazer nomeia {undo:?}, não {expected}"))
            }
        };
        let place = self.editor.qa_library_place();
        let selection = self.editor.qa_library_selection();
        let sounds = |name: &str| {
            self.editor
                .state
                .project
                .assets
                .iter()
                .filter(|a| a.kind == AssetKind::Audio && a.name == name)
                .cloned()
                .collect::<Vec<Asset>>()
        };
        match label {
            "lib7_move_outside" => {
                move_largada_outside(&root).map_err(|e| format!("Largada não mudou: {e}"))?;
            }
            "lib7_open" => {
                for text in [
                    "PASTAS",
                    "Todos os recursos",
                    NAME,
                    "Imagens",
                    "Menu",
                    "Pista",
                    "Sons",
                    "1 outro arquivo (notas.txt) · ",
                    "Mostrar no Explorer",
                ] {
                    if !visible(text) {
                        return Err(format!("A Biblioteca não mostra {text}"));
                    }
                }
                if place != Some("") || !visible(&format!("Biblioteca: {NAME}")) {
                    return Err(format!("A Biblioteca não abriu na raiz: {place:?}"));
                }
            }
            "lib7_pista" => {
                if place != Some("Pista") {
                    return Err(format!("Clicar em Pista abriu {place:?}"));
                }
                for text in PISTA {
                    if !visible(text) {
                        return Err(format!("Pista não mostra {text}"));
                    }
                }
            }
            "lib7_sounds" => {
                if visible("contagem") || !visible("Bipe") || !visible("Largada") {
                    return Err("A ficha Sons não mostrou só os sons da pasta".into());
                }
            }
            "lib7_search" => {
                if !visible("checkpoint") || !visible(&format!("{NAME} › Pista › Checkpoints"))
                {
                    return Err("A busca não achou checkpoint com a pasta dele".into());
                }
                if visible("Bipe") || !contains("Busca no projeto") {
                    return Err("A busca não listou só o que tem o nome buscado".into());
                }
            }
            "lib7_locate" => {
                for text in LOCATE {
                    if !visible(text) {
                        return Err(format!("Localizar arquivo… não mostra {text}"));
                    }
                }
            }
            "lib7_relinked" => {
                let largada = sounds("Largada");
                if largada.len() != 1 || largada[0].path != "Sons/Largada.wav" {
                    return Err(format!("Religar deixou {largada:?}"));
                }
                undo_is("Religar arquivo")?;
                if visible("Localizar arquivo…") {
                    return Err("A linha ausente continuou na Biblioteca".into());
                }
            }
            "lib7_folder_made" => {
                if !root.join("Pista/Fases").is_dir() {
                    return Err("+ Nova pasta não criou Pista/Fases".into());
                }
                undo_is("Criar pasta Fases")?;
                if selection != ["Pista/Fases"] {
                    return Err(format!("A pasta nova não ficou selecionada: {selection:?}"));
                }
            }
            "lib7_renamed" => {
                if !root.join("Pista/Bip.wav").is_file() || root.join("Pista/Bipe.wav").exists() {
                    return Err("F2 na Biblioteca não renomeou Pista/Bipe.wav".into());
                }
                undo_is("Renomear Bipe")?;
                if sounds("Bip").len() != 1 {
                    return Err("O som não se chama Bip".into());
                }
            }
            "lib7_rule" => {
                if !contains("não aceita em nomes") {
                    return Err("O nome com : não disse a regra do Windows".into());
                }
                if !root.join("Pista/Bip.wav").is_file() {
                    return Err("O nome recusado mexeu no arquivo".into());
                }
            }
            "lib7_delete_focus" => {
                if !self
                    .editor
                    .scene()
                    .entities
                    .iter()
                    .any(|e| e.name == "Porta")
                {
                    return Err("Delete com o foco na Biblioteca apagou o objeto".into());
                }
                if !self.editor.qa_library_dialog() || !visible("Excluir o som “Bip”?") {
                    return Err("Delete com o foco na Biblioteca não pediu para excluir Bip".into());
                }
            }
            "lib7_select_all" => {
                if !self.editor.qa_library_focus() {
                    return Err("A Biblioteca perdeu o foco das teclas".into());
                }
                let mut sorted = selection.clone();
                sorted.sort();
                if sorted != ["Bip", "Pista/contagem.luau"] {
                    return Err(format!("Ctrl+A na Biblioteca selecionou {selection:?}"));
                }
            }
            "lib7_no_duplicate" => {
                if self.editor.scene().entities.len() != self.initial_entities {
                    return Err("Ctrl+D com o foco na Biblioteca duplicou objetos".into());
                }
                if sounds("Bip").len() != 1 {
                    return Err("Ctrl+D com o foco na Biblioteca duplicou o som".into());
                }
            }
            "lib7_move_dialog" => {
                for text in [
                    "Mover 2 itens para…",
                    "Mover",
                    "Cancelar",
                    "Pista (onde estão)",
                ] {
                    if !visible(text) {
                        return Err(format!("Mover para… não mostra {text}"));
                    }
                }
            }
            "lib7_moved" => {
                for path in ["Sons/Bip.wav", "Sons/contagem.luau"] {
                    if !root.join(path).is_file() {
                        return Err(format!("Mover para… não levou {path}"));
                    }
                }
                undo_is("Mover 2 itens para Sons")?;
                if place != Some("Sons") {
                    return Err(format!("A Biblioteca não abriu Sons: {place:?}"));
                }
            }
            "lib7_delete_folder_dialog" => {
                if !visible("Excluir a pasta “Fases”?")
                    || !visible("A pasta está vazia: só ela some.")
                {
                    return Err("Excluir pasta… não explicou o que acontece".into());
                }
            }
            "lib7_folder_deleted" => {
                if root.join("Pista/Fases").exists() {
                    return Err("Excluir pasta não tirou Pista/Fases".into());
                }
                undo_is("Excluir pasta Fases")?;
            }
            "lib7_folder_back" => {
                if !root.join("Pista/Fases").is_dir() {
                    return Err("Ctrl+Z não trouxe a pasta Fases de volta".into());
                }
            }
            "lib7_playing" => {
                if !self.editor.playing() {
                    return Err("O teste não está rodando".into());
                }
                if self.editor.qa_library_dialog() || !root.join("Pista/Fases").is_dir() {
                    return Err("Organizar funcionou durante o teste".into());
                }
                if !visible("Bip") || !visible("contagem") {
                    return Err("A Biblioteca parou de mostrar a pasta durante o teste".into());
                }
            }
            // The Library in icons: the same names, clicks, menus and drags as the list.
            "lib12_icons" => {
                if !icons || icon_size != 72 {
                    return Err(format!("Ícones não ligou a grade: {icons}, {icon_size}"));
                }
                let cell = |name: &str| control(name).ok_or(format!("Sem a célula {name}"));
                let checkpoints = cell("Subpasta: Checkpoints")?;
                let bipe = cell("Recurso: Bipe")?;
                for name in ["Recurso: contagem", "Recurso: Largada"] {
                    cell(name)?;
                }
                if checkpoints.size() != Vec2::new(100., 104.)
                    || (bipe.top() - checkpoints.top()).abs() > 0.5
                    || (bipe.left() - checkpoints.right() - 4.).abs() > 0.5
                {
                    return Err(format!(
                        "As células não ficaram na grade de 100 × 104: {checkpoints:?}, {bipe:?}"
                    ));
                }
                for name in ["Lista", "Ícones", "Tamanho dos ícones"] {
                    if control(name).is_none() {
                        return Err(format!("A linha do caminho não mostra {name}"));
                    }
                }
                // The actions are in the menu and in the double click, never in the cells.
                if visible("Ouvir") || visible("Localizar arquivo…") || visible("Ver código") {
                    return Err("As células mostram ações da linha".into());
                }
                for text in ["Tudo 3", "Sons 2", "1 outro arquivo (pista.psd) · "] {
                    if !visible(text) {
                        return Err(format!("A grade não mostra {text}"));
                    }
                }
                let panel = control("Painel da Biblioteca").ok_or("Sem o painel")?;
                let chrome = self.editor.qa_library_chrome().unwrap_or(f32::MAX);
                if panel.height() - chrome < 104. - 0.5 {
                    return Err(format!(
                        "O painel não guarda uma fileira de células: {} de {}",
                        panel.height(),
                        chrome
                    ));
                }
            }
            "lib12_locate" => {
                if selection != ["Largada"] {
                    return Err(format!("O clique duplo selecionou {selection:?}"));
                }
                for text in LOCATE {
                    if !visible(text) {
                        return Err(format!("O clique duplo em Largada não mostra {text}"));
                    }
                }
            }
            "lib12_list_again" | "lib12_list" => {
                if icons {
                    return Err("Lista não voltou para as linhas".into());
                }
                let row = control("Recurso: Largada")
                    .or_else(|| control("Recurso: Bip"))
                    .ok_or("Sem as linhas da lista")?;
                if row.height() != 24. {
                    return Err(format!("A linha da lista mede {row:?}"));
                }
                if label == "lib12_list_again" && !visible("Localizar arquivo…") {
                    return Err("A linha de Largada perdeu Localizar arquivo…".into());
                }
                if label == "lib12_list" && icon_size != 72 {
                    return Err(format!("A régua não voltou a 72: {icon_size}"));
                }
            }
            "lib12_sons" => {
                if !icons || place != Some("Sons") {
                    return Err(format!("Sons não abriu em ícones: {icons}, {place:?}"));
                }
                for name in ["Recurso: Bip", "Recurso: contagem", "Recurso: Largada"] {
                    if control(name).is_none() {
                        return Err(format!("Sem a célula {name}"));
                    }
                }
            }
            "lib12_renamed" => {
                if !root.join("Sons/Bipe.wav").is_file() || root.join("Sons/Bip.wav").exists() {
                    return Err("F2 numa célula não renomeou Sons/Bip.wav".into());
                }
                undo_is("Renomear Bip")?;
                if control("Recurso: Bipe").is_none() {
                    return Err("A célula não tomou o nome novo".into());
                }
            }
            "lib12_rule" => {
                if !contains("não aceita em nomes") {
                    return Err("O nome com : numa célula não disse a regra do Windows".into());
                }
                if !root.join("Sons/Bipe.wav").is_file() {
                    return Err("O nome recusado mexeu no arquivo".into());
                }
                let bipe = control("Recurso: Bipe").ok_or("Sem a célula Bipe")?;
                let largada = control("Recurso: Largada").ok_or("Sem a célula Largada")?;
                if (bipe.top() - largada.top()).abs() > 0.5 {
                    return Err("O motivo da recusa empurrou a grade".into());
                }
            }
            "lib12_ctrl" => {
                let mut sorted = selection.clone();
                sorted.sort();
                if sorted != ["Bipe", "Sons/contagem.luau"] {
                    return Err(format!("Ctrl+clique nas células selecionou {selection:?}"));
                }
            }
            "lib12_menu" => {
                if selection != ["Largada"] {
                    return Err(format!("O botão direito selecionou {selection:?}"));
                }
                for text in [
                    "Ouvir",
                    "Renomear",
                    "F2",
                    "Mover para…",
                    "Mostrar no Explorer",
                    "Excluir…",
                ] {
                    if !visible(text) {
                        return Err(format!("O menu da célula não mostra {text}"));
                    }
                }
            }
            "lib12_drag_green" => {
                if !visible("Mover para Pista") {
                    return Err("Arrastar a célula até Pista não disse Mover para Pista".into());
                }
            }
            "lib12_dropped" => {
                if !root.join("Pista/Bipe.wav").is_file() || root.join("Sons/Bipe.wav").exists() {
                    return Err("Soltar a célula em Pista não levou Sons/Bipe.wav".into());
                }
                undo_is("Mover Bipe para Pista")?;
            }
            "lib12_pista" => {
                for name in ["Subpasta: Checkpoints", "Subpasta: Fases", "Recurso: Bipe"] {
                    if control(name).is_none() {
                        return Err(format!("Pista em ícones não mostra {name}"));
                    }
                }
            }
            "lib12_cell_target" => {
                if !visible("Mover para Checkpoints") {
                    return Err("A célula de Checkpoints não aceitou o arrasto".into());
                }
            }
            "lib12_in_checkpoints" => {
                if !root.join("Pista/Checkpoints/Bipe.wav").is_file() {
                    return Err("Soltar na célula de Checkpoints não levou Bipe".into());
                }
                undo_is("Mover Bipe para Checkpoints")?;
            }
            "lib12_undone" => {
                if !root.join("Sons/Bip.wav").is_file() || root.join("Pista/Bipe.wav").exists() {
                    return Err("Três Ctrl+Z não devolveram Sons/Bip.wav".into());
                }
            }
            "lib12_large" => {
                if icon_size != 112 {
                    return Err(format!("A régua no fim não deu 112: {icon_size}"));
                }
                let pedra = control("Recurso: Pedra").ok_or("Sem a célula Pedra")?;
                if pedra.size() != Vec2::new(140., 144.) {
                    return Err(format!("A célula grande mede {pedra:?}"));
                }
                if !thumbnail {
                    return Err("A imagem Pedra não ganhou miniatura".into());
                }
            }
            "lib12_small" | "lib12_medium" => {
                let (expected, side) = if label == "lib12_small" {
                    (48, Vec2::new(76., 80.))
                } else {
                    (72, Vec2::new(100., 104.))
                };
                let pedra = control("Recurso: Pedra").ok_or("Sem a célula Pedra")?;
                if icon_size != expected || pedra.size() != side {
                    return Err(format!("A régua deu {icon_size}, célula {pedra:?}"));
                }
            }
            _ => return Err(format!("Verificação da Biblioteca desconhecida: {label}")),
        }
        Ok(())
    }
}

/// The project of the Library's flow in the new folder `root`: its file.
fn library_project(root: &Path) -> PathBuf {
    let png = oxy_core::painting::PaintImage::new(2, 2, [90, 90, 90, 255])
        .unwrap()
        .to_png()
        .unwrap();
    for (path, bytes) in [
        ("Pista/Bipe.wav", wav(4)),
        ("Pista/contagem.luau", b"return {}\n".to_vec()),
        (
            "Pista/Checkpoints/checkpoint.luau",
            b"local M = {}\nfunction M.on_start(self)\n    audio.play(\"Bipe\")\nend\nreturn M\n"
                .to_vec(),
        ),
        ("Pista/pista.psd", b"camadas".to_vec()),
        ("Pista/Largada.wav", wav(6)),
        ("Imagens/Pedra.png", png),
        ("Menu/menu.luau", b"return {}\n".to_vec()),
        ("notas.txt", b"notas".to_vec()),
    ] {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    }
    let path = root.join("project.oxy.json");
    let mut project = oxy_core::editing::blank_project(NAME, SceneKind::ThreeD).unwrap();
    project.layout = Layout::Tree;
    let (largada, pedra) = (new_id(), new_id());
    for (id, name, file, kind) in [
        (&largada, "Largada", "Pista/Largada.wav", AssetKind::Audio),
        (&pedra, "Pedra", "Imagens/Pedra.png", AssetKind::Texture),
    ] {
        project.assets.push(Asset {
            id: id.clone(),
            name: name.into(),
            path: file.into(),
            kind,
            model: None,
        });
    }
    let porta = Entity::new("Porta", None);
    let mut chao = Entity::new("Chão", Some(Primitive::Cube));
    chao.material.texture = Some(pedra);
    project.scenes[0].entities.extend([porta, chao]);
    save(&path, &project);
    path
}

/// Largada moved from Pista to Sons outside OXY, while the project is open: nothing in a project
/// names a sound, so one missing at the opening would leave the Library.
fn move_largada_outside(root: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(root.join("Sons"))?;
    std::fs::write(root.join("Sons/Largada.wav"), wav(6))?;
    std::fs::remove_file(root.join("Pista/Largada.wav"))
}

/// A dock tall enough for the folder's rows, as the prototype shows it.
fn tall_dock(ctx: &egui::Context) {
    let rect = Rect::from_min_size(egui::pos2(0., 520.), Vec2::new(900., 330.));
    let dock = egui::containers::panel::PanelState { rect };
    ctx.data_mut(|data| data.insert_persisted(egui::Id::new("dock"), dock));
}

/// What Pista shows once Largada is gone from it.
const PISTA: [&str; 12] = [
    "Checkpoints",
    "Bipe",
    "contagem",
    "Largada",
    "Localizar arquivo…",
    "ausente: Pista/Largada.wav não está na pasta",
    "tocado por checkpoint.luau",
    "1 outro arquivo (pista.psd) · ",
    "Tudo 3",
    "Sons 2",
    "Scripts 1",
    "Biblioteca: Pista",
];
/// What Localizar arquivo… shows of it.
const LOCATE: [&str; 3] = [
    "Localizar arquivo de “Largada”",
    "Sons/Largada.wav",
    "Religar",
];

/// How the flow below starts, without a window: the sound moved outside OXY stays in the Library,
/// missing, and Localizar arquivo… finds it.
#[test]
fn the_library_flow_starts_with_a_missing_sound() {
    let root = std::env::temp_dir().join(format!("oxy-library-flow-{}", new_id()));
    let path = library_project(&root);
    let mut h = Headless::new(Project::new("Vazio"), Default::default(), None);
    tall_dock(&h.ctx);
    h.editor.open(path);
    let rest = |h: &mut Headless| (0..6).for_each(|_| h.frame(Vec::new()));
    let click = |h: &mut Headless, name: &str, times: usize| {
        let at = h.control(name).unwrap_or_else(|| panic!("no {name}"));
        let at = at.center();
        for _ in 0..times {
            h.frame(vec![Event::PointerMoved(at)]);
            h.frame(vec![h.button(at, true)]);
            h.frame(vec![h.button(at, false)]);
        }
        rest(h);
    };
    rest(&mut h);
    move_largada_outside(&root).unwrap();
    h.key(Key::F5, Modifiers::NONE);
    rest(&mut h);
    click(&mut h, "Pasta: Pista", 1);
    for text in PISTA {
        assert!(h.shows(text), "{text}: {:?}", h.texts);
    }
    click(&mut h, "Ícones", 1);
    // Two clicks this soon after the one on Ícones would be a triple click.
    h.frame_after(0.7, Vec::new());
    click(&mut h, "Recurso: Largada", 2);
    for text in LOCATE {
        assert!(h.shows(text), "{text}: {:?}", h.texts);
    }
    drop(h);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "Real native WGPU Library with the project's folders; RawInput only"]
#[cfg(target_os = "windows")]
fn native_library_tree() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("v0.7/library-tree");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-library-tree-{}", new_id()));
    let path = library_project(&root);
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA Biblioteca com pastas",
        eframe::NativeOptions {
            persist_window: false,
            renderer: eframe::Renderer::Wgpu,
            viewport: egui::ViewportBuilder::default()
                .with_title("OXY Engine — QA Biblioteca com pastas")
                .with_inner_size([1440., 900.])
                .with_active(false),
            event_loop_builder: Some(Box::new(|b| {
                b.with_any_thread(true);
            })),
            ..Default::default()
        },
        Box::new(move |cc| {
            tall_dock(&cc.egui_ctx);
            let mut qa = NativeQa::new(cc, path, artifacts, shared);
            qa.actions = VecDeque::from([
                Action::Wait(6),
                Action::Check("lib7_move_outside"),
                Action::Key(Key::F5, false),
                Action::Wait(6),
                Action::Check("lib7_open"),
                Action::Screenshot("library-root.png"),
                Action::Click("Pasta: Pista"),
                Action::Wait(4),
                Action::Check("lib7_pista"),
                Action::Screenshot("library-pista.png"),
                // The same folder in icons; a double click on the missing file locates it.
                Action::Click("Ícones"),
                Action::Wait(4),
                Action::Check("lib12_icons"),
                Action::Screenshot("library-icons.png"),
                // Two clicks this soon after the one on Ícones would be a triple click.
                Action::WaitSeconds(0.7),
                Action::ClickControlWith("Recurso: Largada", Modifiers::NONE, 2),
                Action::Wait(4),
                Action::Check("lib12_locate"),
                Action::Screenshot("library-icons-locate.png"),
                Action::Click("Pasta: Pista"),
                Action::Wait(2),
                Action::Click("Lista"),
                Action::Wait(4),
                Action::Check("lib12_list_again"),
                Action::Click("Sons 2"),
                Action::Wait(2),
                Action::Check("lib7_sounds"),
                Action::Click("Tudo 3"),
                Action::Wait(2),
                Action::Click("Buscar no projeto…"),
                Action::Text("check"),
                Action::Wait(4),
                Action::Check("lib7_search"),
                Action::Key(Key::A, true),
                Action::Key(Key::Backspace, false),
                Action::Wait(4),
                Action::Click("Localizar arquivo…"),
                Action::Wait(4),
                Action::Check("lib7_locate"),
                Action::Screenshot("library-locate.png"),
                Action::Click("Religar"),
                Action::Wait(4),
                Action::Check("lib7_relinked"),
                Action::Click("Nova pasta"),
                Action::Wait(4),
                Action::Key(Key::A, true),
                Action::Text("Fases"),
                Action::Key(Key::Enter, false),
                Action::Wait(4),
                Action::Check("lib7_folder_made"),
                Action::Click("Recurso: Bipe"),
                Action::Key(Key::F2, false),
                Action::Wait(4),
                Action::Key(Key::A, true),
                Action::Text("Bip"),
                Action::Key(Key::Enter, false),
                Action::Wait(4),
                Action::Check("lib7_renamed"),
                Action::Click("Recurso: Bip"),
                Action::Key(Key::F2, false),
                Action::Wait(4),
                Action::Key(Key::A, true),
                Action::Text("Bi:p"),
                Action::Key(Key::Enter, false),
                Action::Wait(4),
                Action::Check("lib7_rule"),
                Action::Screenshot("library-rename-rule.png"),
                Action::Key(Key::Escape, false),
                Action::Wait(2),
                Action::SelectEntity("Porta"),
                Action::Click("Recurso: Bip"),
                Action::Key(Key::Delete, false),
                Action::Wait(4),
                Action::Check("lib7_delete_focus"),
                Action::Click("Cancelar"),
                Action::Wait(4),
                Action::Key(Key::A, true),
                Action::Wait(2),
                Action::Check("lib7_select_all"),
                Action::Key(Key::D, true),
                Action::Wait(2),
                Action::Check("lib7_no_duplicate"),
                Action::Context("Recurso: contagem"),
                Action::Click("Mover 2 itens para…"),
                Action::Wait(4),
                Action::Check("lib7_move_dialog"),
                Action::Click("Sons"),
                Action::Wait(2),
                Action::Screenshot("library-move.png"),
                Action::Click("Mover"),
                Action::Wait(4),
                Action::Check("lib7_moved"),
                Action::Context("Pasta: Fases"),
                Action::Click("Excluir pasta…"),
                Action::Wait(4),
                Action::Check("lib7_delete_folder_dialog"),
                Action::Screenshot("library-delete-folder.png"),
                Action::Click("Excluir pasta"),
                Action::Wait(4),
                Action::Check("lib7_folder_deleted"),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Check("lib7_folder_back"),
                // Select, rename, the menu and dragging, again in icons.
                Action::Click("Pasta: Sons"),
                Action::Wait(4),
                Action::Click("Ícones"),
                Action::Wait(4),
                Action::Check("lib12_sons"),
                Action::Click("Recurso: Bip"),
                Action::Key(Key::F2, false),
                Action::Wait(4),
                Action::Key(Key::A, true),
                Action::Text("Bipe"),
                Action::Key(Key::Enter, false),
                Action::Wait(4),
                Action::Check("lib12_renamed"),
                Action::Click("Recurso: Bipe"),
                Action::Key(Key::F2, false),
                Action::Wait(4),
                Action::Key(Key::A, true),
                Action::Text("Bi:pe"),
                Action::Key(Key::Enter, false),
                Action::Wait(4),
                Action::Check("lib12_rule"),
                Action::Screenshot("library-icons-rename-rule.png"),
                Action::Key(Key::Escape, false),
                Action::Wait(2),
                Action::ClickControlWith("Recurso: Bipe", Modifiers::NONE, 1),
                Action::Wait(2),
                Action::ClickControlWith("Recurso: contagem", Modifiers::COMMAND, 1),
                Action::Wait(2),
                Action::Check("lib12_ctrl"),
                Action::Context("Recurso: Largada"),
                Action::Wait(4),
                Action::Check("lib12_menu"),
                Action::Screenshot("library-icons-menu.png"),
                Action::Key(Key::Escape, false),
                Action::Wait(2),
                Action::Click("Recurso: Bipe"),
                Action::Wait(2),
                Action::DragHold("Recurso: Bipe", "Pasta: Pista"),
                Action::Wait(4),
                Action::Check("lib12_drag_green"),
                Action::Release,
                Action::Wait(4),
                Action::Check("lib12_dropped"),
                Action::Click("Pasta: Pista"),
                Action::Wait(4),
                Action::Check("lib12_pista"),
                Action::DragHold("Recurso: Bipe", "Subpasta: Checkpoints"),
                Action::Wait(4),
                Action::Check("lib12_cell_target"),
                Action::Screenshot("library-icons-drag.png"),
                Action::Release,
                Action::Wait(4),
                Action::Check("lib12_in_checkpoints"),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Check("lib12_undone"),
                // The slider: the big cells with the image's thumbnail, the small, the medium.
                Action::Click("Pasta: Imagens"),
                Action::Wait(4),
                Action::ClickAt("Tamanho dos ícones", 0.98),
                Action::Wait(6),
                Action::Check("lib12_large"),
                Action::Screenshot("library-icons-large.png"),
                Action::ClickAt("Tamanho dos ícones", 0.02),
                Action::Wait(4),
                Action::Check("lib12_small"),
                Action::ClickAt("Tamanho dos ícones", 0.375),
                Action::Wait(4),
                Action::Check("lib12_medium"),
                Action::Click("Lista"),
                Action::Wait(4),
                Action::Click("Pasta: Sons"),
                Action::Wait(4),
                Action::Check("lib12_list"),
                Action::Click("Jogar"),
                Action::Wait(20),
                Action::Context("Pasta: Fases"),
                Action::Wait(2),
                Action::Click("Excluir pasta…"),
                Action::Wait(4),
                Action::Check("lib7_playing"),
                Action::Screenshot("library-playing.png"),
                Action::Key(Key::Escape, false),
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
    std::fs::write(output.join("native-library-tree.txt"), &text).unwrap();
    let _ = std::fs::remove_dir_all(&root);
    assert!(report.done && report.error.is_none(), "{text}");
    assert_eq!(report.screenshots.len(), 13, "{text}");
}

/// Saves `project` at `path` as the project file of its folder.
fn save(path: &Path, project: &Project) {
    oxy_core::persistence::save_project(path, project).unwrap();
}
