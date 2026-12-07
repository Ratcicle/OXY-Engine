//! Package 5, Animação fluida: zoom on the timeline, keys selected by box across two pieces,
//! dragged and stretched together, the right-click menu, Suave, Velocidade, the pose copied,
//! pasted and mirrored, the whole animation mirrored, Gravar ao mover, Espelhar ao vivo (0.7.3),
//! Fantasmas and Rastro, Ctrl+C and Ctrl+V as egui-winit sends them, Delete, and each step
//! undone and redone.
use super::*;
use crate::studio::StudioTab;
use oxy_core::animation::{Interpolation, Keyframe, Track, snap};

/// The model of the flow: a body and two arms, one on each side.
const MODEL: &str = "Boneco";
const LEFT: &str = "Braço Esq";
const RIGHT: &str = "Braço Dir";
/// The QA names of the two arms' lanes.
const LEFT_LANE: &str = "Trilha Braço Esq";
const RIGHT_LANE: &str = "Trilha Braço Dir";
const MORE: &str = "Mais ações da linha do tempo";

impl NativeQa {
    /// The animation of the flow.
    fn anim_clip(&self) -> Result<&Clip, String> {
        let owner = self
            .editor
            .scene()
            .entities
            .iter()
            .find(|e| e.name == MODEL)
            .ok_or("Modelo ausente")?;
        owner.clips.first().ok_or("Animação ausente".into())
    }
    fn anim_id(&self, name: &str) -> Result<Id, String> {
        self.editor
            .scene()
            .entities
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.id.clone())
            .ok_or_else(|| format!("Peça ausente: {name}"))
    }
    fn anim_track(&self, name: &str) -> Result<Option<&Track>, String> {
        let id = self.anim_id(name)?;
        Ok(self.anim_clip()?.tracks.iter().find(|t| t.target == id))
    }
    /// The times of the keys of `name`.
    fn anim_times(&self, name: &str) -> Result<Vec<f32>, String> {
        Ok(self
            .anim_track(name)?
            .map(|t| t.keyframes.iter().map(|k| k.time).collect())
            .unwrap_or_default())
    }
    fn anim_key(&self, name: &str, time: f32) -> Result<Keyframe, String> {
        self.anim_track(name)?
            .and_then(|t| t.keyframes.iter().find(|k| (k.time - time).abs() < 1e-4))
            .cloned()
            .ok_or_else(|| format!("{name} não tem quadro em {time} s"))
    }
    /// The keys of `name` are at `times`.
    fn anim_expect(&self, name: &str, times: &[f32]) -> Result<(), String> {
        let found = self.anim_times(name)?;
        ensure(
            found.len() == times.len()
                && found.iter().zip(times).all(|(a, b)| (a - b).abs() < 1e-4),
            &format!("{name}: quadros em {found:?}, esperados em {times:?}"),
        )
    }
    /// The selection holds `count` keys, those of `name` at `times` among them.
    fn anim_selected(&self, count: usize, name: &str, times: &[f32]) -> Result<(), String> {
        let selection = self.editor.studio.animation.qa_selection();
        let id = self.anim_id(name)?;
        ensure(
            selection.key_count() == count,
            &format!(
                "Esperados {count} quadros selecionados, há {}: {selection:?}",
                selection.key_count()
            ),
        )?;
        for time in times {
            ensure(
                selection.contains(&id, *time),
                &format!("{name} em {time} s deveria estar selecionado"),
            )?;
        }
        Ok(())
    }
    /// One step of the undo since `est_anim_mark`, and the project as it is now kept to come
    /// back to after an undo.
    fn anim_one_step(&mut self) -> Result<(), String> {
        let undo = self.editor.qa_mesh_info().3;
        ensure(
            undo == self.undo_mark + 1,
            &format!(
                "Esperado um passo de desfazer desde a marca {}: há {undo}",
                self.undo_mark
            ),
        )?;
        ensure(
            self.before_paint.as_ref() != Some(&self.editor.state),
            "A operação não mudou o projeto",
        )?;
        self.after_paint = Some(self.editor.state.clone());
        Ok(())
    }
    fn anim_time(&self, expected: f32) -> Result<(), String> {
        studio_time(self, expected)
    }
    pub(super) fn check_studio_animation(&mut self, label: &str) -> Result<(), String> {
        let state = &self.editor.studio.animation;
        let undo = self.editor.qa_mesh_info().3;
        match label {
            "est_anim_mark" => {
                self.undo_mark = undo;
                self.before_paint = Some(self.editor.state.clone());
                Ok(())
            }
            "est_anim_undone" => ensure(
                self.before_paint.as_ref() == Some(&self.editor.state) && undo == self.undo_mark,
                "Ctrl+Z deveria devolver o projeto de antes da operação",
            ),
            "est_anim_redone" => ensure(
                self.after_paint.as_ref() == Some(&self.editor.state) && undo == self.undo_mark + 1,
                "Ctrl+Y deveria refazer a operação",
            ),
            "est_anim_start" => {
                ensure(
                    self.editor.studio.tab == StudioTab::Animation,
                    "A aba Animação deveria estar aberta",
                )?;
                ensure(
                    self.anim_clip()?.name == "Andar",
                    "A animação Andar deveria estar em edição",
                )?;
                ensure(
                    state.qa_zoom().is_none() && state.qa_selection().is_empty(),
                    "A linha do tempo começa ajustada e sem seleção",
                )?;
                ensure(
                    !self.editor.record_on_move(),
                    "Gravar ao mover começa desligado",
                )?;
                ensure(
                    !self.editor.mirror_live(),
                    "Espelhar ao vivo começa desligado",
                )?;
                for text in [
                    "Linha do tempo",
                    "+ Quadro-chave",
                    "Cursor",
                    "Gravar ao mover",
                    "Pose",
                    "Fantasmas",
                    "Rastro",
                    "Pose-base",
                    "Tempo (s)",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("A aba Animação deveria mostrar: {text}"),
                    )?;
                }
                for control in [
                    "Afastar",
                    "Aproximar",
                    "Ajustar",
                    "Pose ▾",
                    "Gravar ao mover",
                    "Fantasmas",
                    "Opções dos fantasmas",
                    "Rastro",
                    "Atalhos da animação",
                    "Régua do tempo",
                    LEFT_LANE,
                    RIGHT_LANE,
                    "Quadro Braço Esq 0.50",
                    "Quadro Braço Dir 1.00",
                ] {
                    ensure(
                        self.editor.qa_icon_rect(control).is_some(),
                        &format!("A aba Animação deveria registrar: {control}"),
                    )?;
                }
                Ok(())
            }
            "est_anim_zoomed" | "est_anim_zoomed_more" => {
                let zoom = state
                    .qa_zoom()
                    .ok_or("A linha do tempo deveria estar aproximada")?;
                if label == "est_anim_zoomed_more" {
                    ensure(
                        self.anim_zoom.is_some_and(|before| zoom > before * 1.05),
                        &format!(
                            "Ctrl+roda deveria aproximar mais: {:?} → {zoom}",
                            self.anim_zoom
                        ),
                    )?;
                }
                ensure(
                    self.editor.qa_icon_rect("Barra do tempo").is_some(),
                    "Aproximada, a linha do tempo mostra a barra de rolagem",
                )?;
                self.anim_zoom = Some(zoom);
                Ok(())
            }
            "est_anim_zoomed_less" => {
                let zoom = state.qa_zoom();
                ensure(
                    zoom.is_none() || self.anim_zoom.is_some_and(|before| zoom.unwrap() < before),
                    "Afastar deveria afastar",
                )
            }
            "est_anim_fitted" => ensure(
                state.qa_zoom().is_none() && self.editor.qa_icon_rect("Barra do tempo").is_none(),
                "Ajustar deveria mostrar a animação inteira",
            ),
            "est_anim_boxed" => {
                self.anim_selected(4, LEFT, &[0.5, 1.])?;
                self.anim_selected(4, RIGHT, &[0.5, 1.])?;
                ensure(state.qa_focus(), "A linha do tempo deveria ter o teclado")
            }
            "est_anim_moved" => {
                self.anim_expect(LEFT, &[0., 0.4, 0.9])?;
                self.anim_expect(RIGHT, &[0., 0.4, 0.9])?;
                self.anim_selected(4, RIGHT, &[0.4, 0.9])?;
                self.anim_time(0.4)?;
                self.anim_one_step()
            }
            "est_anim_boxed_again" => self.anim_selected(4, LEFT, &[0.4, 0.9]),
            "est_anim_stretched" => {
                self.anim_expect(LEFT, &[0., 0.4, 0.65])?;
                self.anim_expect(RIGHT, &[0., 0.4, 0.65])?;
                self.anim_one_step()
            }
            "est_anim_duplicated" => {
                self.anim_expect(LEFT, &[0., 1. / 60., 0.4, 0.65])?;
                self.anim_expect(RIGHT, &[0., 0.4, 0.65])?;
                self.anim_selected(1, LEFT, &[1. / 60.])?;
                self.anim_one_step()
            }
            "est_anim_left_all" => self.anim_selected(4, LEFT, &[0., 1. / 60., 0.4, 0.65]),
            "est_anim_reversed" => {
                self.anim_expect(LEFT, &[0., 0.25, 0.65 - 1. / 60., 0.65])?;
                self.anim_expect(RIGHT, &[0., 0.4, 0.65])?;
                self.anim_one_step()
            }
            "est_anim_smooth" => {
                let track = self.anim_track(LEFT)?.ok_or("Trilha ausente")?;
                ensure(
                    track
                        .keyframes
                        .iter()
                        .all(|k| k.interpolation == Interpolation::Smooth),
                    "Até o próximo › Suave deveria valer para os quadros selecionados",
                )?;
                let right = self.anim_track(RIGHT)?.ok_or("Trilha ausente")?;
                ensure(
                    right
                        .keyframes
                        .iter()
                        .all(|k| k.interpolation == Interpolation::Linear),
                    "Os quadros fora da seleção ficam como estavam",
                )?;
                self.anim_one_step()
            }
            "est_anim_speed_dialog" => {
                for text in [
                    "Velocidade",
                    "Duração: 1.00 s → 0.50 s",
                    "Só os quadros selecionados",
                    "Cancelar",
                    "Aplicar",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("O diálogo Velocidade deveria mostrar: {text}"),
                    )?;
                }
                Ok(())
            }
            "est_anim_speed" => {
                let clip = self.anim_clip()?;
                ensure(
                    (clip.duration - 0.5).abs() < 1e-4,
                    &format!("A 200% a animação dura 0,5 s, não {}", clip.duration),
                )?;
                let before = self.before_paint.as_ref().ok_or("Sem marca")?;
                let was = before
                    .project
                    .scene(&self.editor.scene_id)
                    .and_then(|s| s.entities.iter().find(|e| e.name == MODEL))
                    .map(|e| e.clips[0].clone())
                    .ok_or("Animação de antes ausente")?;
                let id = self.anim_id(LEFT)?;
                let old: Vec<f32> = was
                    .tracks
                    .iter()
                    .find(|t| t.target == id)
                    .map(|t| t.keyframes.iter().map(|k| snap(k.time / 2.)).collect())
                    .unwrap_or_default();
                self.anim_expect(LEFT, &old)?;
                self.anim_one_step()
            }
            "est_anim_pose_copied" => {
                let (_, pose) = state.qa_copied();
                ensure(pose, "Ctrl+Shift+C deveria copiar a pose")
            }
            "est_anim_pose_pasted" => {
                let key = self.anim_key(RIGHT, 0.25)?;
                let copied = self.anim_key(LEFT, 0.)?;
                let (a, b) = (key.transform.quaternion(), copied.transform.quaternion());
                ensure(
                    a.dot(b).abs() > 0.9999,
                    "A pose de Braço Esq deveria ir para Braço Dir no cursor",
                )?;
                self.anim_one_step()
            }
            "est_anim_pose_mirrored" => {
                let source = self.anim_key(RIGHT, 0.25)?.transform;
                let mirrored = self.anim_key(LEFT, 0.25)?.transform;
                let expected = [source.rotation[0], -source.rotation[1], -source.rotation[2]];
                ensure(
                    mirrored
                        .rotation
                        .iter()
                        .zip(expected)
                        .all(|(a, b)| (a - b).abs() < 1e-4)
                        && (mirrored.position[0] + source.position[0]).abs() < 1e-4,
                    &format!(
                        "Espelhar pose: {:?} esperado como {expected:?}",
                        mirrored.rotation
                    ),
                )?;
                ensure(
                    self.editor
                        .console
                        .messages
                        .iter()
                        .any(|m| m.contains("trocaram de lado")),
                    "O Console deveria dizer quais lados trocaram",
                )?;
                self.anim_one_step()
            }
            "est_anim_clip_mirrored" => {
                let before = self.before_paint.as_ref().ok_or("Sem marca")?;
                let was = before
                    .project
                    .scene(&self.editor.scene_id)
                    .and_then(|s| s.entities.iter().find(|e| e.name == MODEL))
                    .map(|e| e.clips[0].clone())
                    .ok_or("Animação de antes ausente")?;
                let times = |clip: &Clip, id: &Id| -> Vec<f32> {
                    clip.tracks
                        .iter()
                        .find(|t| &t.target == id)
                        .map(|t| t.keyframes.iter().map(|k| k.time).collect())
                        .unwrap_or_default()
                };
                let (left, right) = (self.anim_id(LEFT)?, self.anim_id(RIGHT)?);
                let now = self.anim_clip()?.clone();
                ensure(
                    times(&now, &left) == times(&was, &right)
                        && times(&now, &right) == times(&was, &left),
                    "Espelhar animação deveria trocar as trilhas dos dois lados",
                )?;
                self.anim_one_step()
            }
            "est_anim_recording" => ensure(
                self.editor.record_on_move() && self.editor.recording(),
                "Gravar ao mover deveria estar ligado",
            ),
            "est_anim_recorded" => {
                ensure(
                    self.editor.studio.animation.drafts.is_empty(),
                    "Gravando ao mover não há pose provisória",
                )?;
                self.anim_key(LEFT, 0.3)?;
                self.anim_time(0.3)?;
                ensure(
                    self.studio_shown("Gravando ao mover · Braço Esq"),
                    "A linha de status deveria dizer Gravando ao mover · Braço Esq",
                )?;
                self.anim_one_step()
            }
            "est_anim_mirror_on" => {
                ensure(
                    self.editor.mirror_live(),
                    "Espelhar ao vivo deveria estar ligado",
                )?;
                ensure(
                    self.editor.qa_icon_rect("Pose ▾").is_some()
                        && self.editor.qa_icon_rect("Espelhar ao vivo").is_none(),
                    "Espelhar ao vivo fica no menu Pose; a barra continua igual",
                )
            }
            "est_anim_mirror_menu" => {
                // The switch first, then the pose's entries as they were.
                let rect = |name: &str| {
                    self.editor
                        .qa_icon_rect(name)
                        .ok_or_else(|| format!("O menu Pose deveria ter: {name}"))
                };
                let (switch, copy, mirror) = (
                    rect("Espelhar ao vivo")?,
                    rect("Copiar pose")?,
                    rect("Espelhar pose")?,
                );
                ensure(
                    switch.top() < copy.top() && copy.top() < mirror.top(),
                    "Espelhar ao vivo vem antes de Copiar pose, e Espelhar pose depois",
                )
            }
            "est_anim_mirrored_live" => {
                let source = self.anim_key(LEFT, 0.3)?.transform;
                let partner = self.anim_key(RIGHT, 0.3)?.transform;
                let mut expected = partner.clone();
                expected.rotation = [source.rotation[0], -source.rotation[1], -source.rotation[2]];
                ensure(
                    partner.quaternion().dot(expected.quaternion()).abs() > 0.9999
                        && (partner.position[0] + source.position[0]).abs() < 1e-4,
                    &format!(
                        "Braço Dir deveria receber a pose espelhada de Braço Esq: {:?} e {:?}",
                        partner.rotation, source.rotation
                    ),
                )?;
                ensure(
                    source.rotation.iter().any(|r| r.abs() > 1e-3),
                    "O gizmo deveria ter girado Braço Esq",
                )?;
                // Only the key of the arm moved is selected, and its pose stays in sight.
                self.anim_selected(1, LEFT, &[0.3])?;
                ensure(
                    self.studio_shown("Quadro-chave") && self.studio_shown("Rotação"),
                    "Propriedades deveria continuar mostrando a pose de Braço Esq",
                )?;
                ensure(
                    self.studio_shown("Gravando ao mover · Braço Esq e Braço Dir"),
                    "A linha de status deveria dizer Gravando ao mover · Braço Esq e Braço Dir",
                )?;
                self.anim_one_step()
            }
            "est_anim_mirror_off" => ensure(
                !self.editor.mirror_live(),
                "Espelhar ao vivo deveria desligar",
            ),
            "est_anim_record_off" => ensure(
                !self.editor.record_on_move(),
                "Gravar ao mover deveria desligar",
            ),
            "est_anim_onion" => {
                let (ghosts, trail, computed) = state.qa_onion();
                ensure(ghosts && trail, "Fantasmas e Rastro deveriam estar ligados")?;
                ensure(computed > 0, "Os fantasmas deveriam ter sido calculados")?;
                ensure(
                    self.editor.qa_icon_rect("Rastro em 0.30 s").is_some(),
                    "O rastro deveria mostrar o quadro de 0,30 s",
                )?;
                self.anim_ghosts = computed;
                Ok(())
            }
            "est_anim_onion_still" => {
                let (_, _, computed) = state.qa_onion();
                ensure(
                    computed == self.anim_ghosts,
                    &format!(
                        "Os fantasmas não deveriam ser recalculados sem mudança: {} → {computed}",
                        self.anim_ghosts
                    ),
                )
            }
            "est_anim_trail_key" => {
                self.anim_time(0.3)?;
                self.anim_selected(1, LEFT, &[0.3])
            }
            "est_anim_ghost_options" => {
                for text in ["Antes", "Depois", "A cada", "Só as peças selecionadas"] {
                    ensure(
                        self.studio_shown(text),
                        &format!("As opções dos fantasmas deveriam mostrar: {text}"),
                    )?;
                }
                Ok(())
            }
            "est_anim_keys_copied" => {
                let (keys, _) = state.qa_copied();
                ensure(keys, "Ctrl+C deveria copiar o quadro selecionado")?;
                ensure(state.qa_focus(), "A linha do tempo deveria ter o teclado")
            }
            "est_anim_keys_pasted" => {
                let pasted = self.anim_key(LEFT, 0.45)?;
                let source = self.anim_key(LEFT, 0.3)?;
                ensure(
                    pasted.transform == source.transform,
                    "Ctrl+V deveria colar o quadro copiado no cursor",
                )?;
                self.anim_one_step()
            }
            "est_anim_all_selected" => {
                let total: usize = self
                    .anim_clip()?
                    .tracks
                    .iter()
                    .map(|t| t.keyframes.len())
                    .sum();
                let found = state.qa_selection().key_count();
                ensure(
                    found == total,
                    &format!("Ctrl+A deveria selecionar os {total} quadros, há {found}"),
                )
            }
            "est_anim_deleted" => {
                ensure(
                    self.anim_key(LEFT, 0.45).is_err(),
                    "Delete deveria excluir o quadro selecionado",
                )?;
                ensure(
                    self.anim_clip()?
                        .tracks
                        .iter()
                        .all(|t| !t.keyframes.is_empty()),
                    "Nenhuma trilha fica vazia",
                )?;
                self.anim_one_step()
            }
            "est_anim_draft_blocked" => {
                ensure(
                    !self.editor.studio.animation.drafts.is_empty(),
                    "Deveria haver uma pose provisória",
                )?;
                ensure(
                    state.qa_message() == "Grave ou descarte a pose provisória antes.",
                    &format!("A recusa deveria pedir a pose: {:?}", state.qa_message()),
                )?;
                ensure(
                    undo == self.undo_mark,
                    "Com a pose provisória, Ctrl+D não muda o projeto",
                )
            }
            "est_anim_narrow" => {
                for text in ["+ Quadro-chave", "Cursor", "Linha do tempo"] {
                    ensure(
                        self.find(text, false).is_some(),
                        &format!("Em 920 × 600 deveria haver: {text}"),
                    )?;
                }
                ensure(
                    self.editor.qa_icon_rect("Pose ▾").is_none()
                        && !self.studio_shown("Gravar ao mover"),
                    "Em 920 × 600 a pose e Gravar ao mover vão para ⋯",
                )
            }
            "est_anim_narrow_menu" => {
                // Folded, the pose comes first in ⋯, above what was always there.
                for text in [
                    "Gravar ao mover",
                    "Espelhar ao vivo",
                    "Copiar pose",
                    "Colar pose",
                ] {
                    ensure(self.studio_shown(text), &format!("⋯ deveria ter: {text}"))?;
                }
                let rect = |name: &str| {
                    self.editor
                        .qa_icon_rect(name)
                        .ok_or_else(|| format!("⋯ deveria ter: {name}"))
                };
                ensure(
                    rect("Gravar ao mover")?.top() < rect("Espelhar ao vivo")?.top()
                        && rect("Espelhar ao vivo")?.top() < rect("Copiar pose")?.top(),
                    "No ⋯, Espelhar ao vivo vem logo depois de Gravar ao mover",
                )
            }
            _ => Err(format!("Check desconhecido {label}")),
        }
    }
}

/// The step that each operation is checked with: its own check, then Ctrl+Z gives the project
/// of before and Ctrl+Y the project of after.
fn undo_redo(check: &'static str) -> [Action; 7] {
    [
        Action::Wait(4),
        Action::Check(check),
        Action::Key(Key::Z, true),
        Action::Wait(3),
        Action::Check("est_anim_undone"),
        Action::Key(Key::Y, true),
        Action::Check("est_anim_redone"),
    ]
}

#[test]
#[ignore = "Native WGPU window: timeline zoom, box selection, drag, stretch, menus, speed, poses, mirror, record on move, live mirror, ghosts and trail"]
#[cfg(target_os = "windows")]
fn native_estudio_animation_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("estudio/pacote-5");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-estudio-5-{}", new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("project.oxy.json");
    let mut project =
        oxy_core::editing::blank_project("Estúdio: animação", SceneKind::ThreeD).unwrap();
    let model = Entity::new(MODEL, None);
    let mut body = Entity::new("Corpo", Some(Primitive::Cube));
    body.parent = Some(model.id.clone());
    body.transform.position = [0., 1., 0.];
    let mut left = Entity::new(LEFT, Some(Primitive::Cube));
    left.parent = Some(model.id.clone());
    left.transform.position = [-0.8, 1., 0.];
    left.transform.scale = [0.3, 0.9, 0.3];
    let mut right = Entity::new(RIGHT, Some(Primitive::Cube));
    right.parent = Some(model.id.clone());
    right.transform.position = [0.8, 1., 0.];
    right.transform.scale = [0.3, 0.9, 0.3];
    let mut clip = Clip::new("Andar");
    for (piece, swing) in [(&left, 0.6), (&right, -0.3)] {
        for (time, turn) in [(0., 0.), (0.5, swing), (1., 0.)] {
            let mut transform = piece.transform.clone();
            transform.rotation[2] = turn;
            clip.insert_key(
                &piece.id,
                Keyframe {
                    time,
                    transform,
                    interpolation: Interpolation::Linear,
                },
            );
        }
    }
    let mut model = model;
    model.clips.push(clip);
    project.scenes[0]
        .entities
        .extend([model, body, left, right]);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    let ctrl = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    eframe::run_native(
        "OXY Engine — QA Estúdio: animação",
        eframe::NativeOptions {
            persist_window: false,
            renderer: eframe::Renderer::Wgpu,
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1600., 900.])
                .with_active(false),
            event_loop_builder: Some(Box::new(|b| {
                b.with_any_thread(true);
            })),
            ..Default::default()
        },
        Box::new(move |cc| {
            let mut qa = NativeQa::new(cc, path, artifacts, shared);
            let mut actions = vec![
                Action::SelectEntity(MODEL),
                Action::Click("Estúdio"),
                Action::Click("Animação"),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::Wait(4),
                Action::Check("est_anim_start"),
                Action::Screenshot("animacao.png"),
                // Zoom: the buttons, Ctrl+wheel over the ruler, then the whole clip again.
                Action::ClickControl("Aproximar"),
                Action::Wait(3),
                Action::Check("est_anim_zoomed"),
                Action::WheelOver("Régua do tempo", 120., ctrl),
                Action::Wait(10),
                Action::Check("est_anim_zoomed_more"),
                Action::Screenshot("zoom.png"),
                Action::ClickControl("Afastar"),
                Action::Wait(3),
                Action::Check("est_anim_zoomed_less"),
                Action::ClickControl("Ajustar"),
                Action::Wait(3),
                Action::Check("est_anim_fitted"),
                // A box across the two arms, from 0.4 s to the end, then a drag of all four.
                Action::LaneDrag(LEFT_LANE, 0.4, RIGHT_LANE, 1.),
                Action::Wait(3),
                Action::Check("est_anim_boxed"),
                Action::Screenshot("caixa.png"),
                Action::Check("est_anim_mark"),
                Action::DragToLane("Quadro Braço Esq 0.50", LEFT_LANE, 0.4),
            ];
            actions.extend(undo_redo("est_anim_moved"));
            actions.extend([
                // The handle at the end of the span stretches around its start: to half.
                Action::LaneDrag(LEFT_LANE, 0.3, RIGHT_LANE, 1.),
                Action::Wait(3),
                Action::Check("est_anim_boxed_again"),
                Action::Screenshot("alcas.png"),
                Action::Check("est_anim_mark"),
                Action::DragToLane("Esticar pelo fim", LEFT_LANE, 0.65),
            ]);
            actions.extend(undo_redo("est_anim_stretched"));
            actions.extend([
                // Right-click on a key: Duplicar, then Inverter on the whole arm.
                Action::Context("Quadro Braço Esq 0.00"),
                Action::Wait(3),
                Action::Screenshot("menu-quadros.png"),
                Action::Check("est_anim_mark"),
                Action::Click("Duplicar"),
            ]);
            actions.extend(undo_redo("est_anim_duplicated"));
            actions.extend([
                Action::LaneDrag(LEFT_LANE, 0.98, LEFT_LANE, 0.),
                Action::Wait(3),
                Action::Check("est_anim_left_all"),
                Action::Check("est_anim_mark"),
                Action::Context("Quadro Braço Esq 0.40"),
                Action::Wait(3),
                Action::ClickLeftmost("Inverter"),
            ]);
            actions.extend(undo_redo("est_anim_reversed"));
            actions.extend([
                // Até o próximo › Suave, from the menu, for the whole arm.
                Action::LaneDrag(LEFT_LANE, 0.98, LEFT_LANE, 0.),
                Action::Wait(3),
                Action::Check("est_anim_mark"),
                Action::Context("Quadro Braço Esq 0.25"),
                Action::Wait(3),
                Action::ClickControl("Até o próximo"),
                Action::Wait(3),
                Action::ClickLeftmost("Suave"),
            ]);
            actions.extend(undo_redo("est_anim_smooth"));
            actions.extend([
                // Velocidade 200%: the whole clip in half the time.
                Action::Click(MORE),
                Action::Wait(3),
                Action::Click("Velocidade…"),
                Action::Wait(4),
                Action::TypeInto("Porcentagem da velocidade", "200"),
                Action::Wait(3),
                Action::Check("est_anim_speed_dialog"),
                Action::Screenshot("velocidade.png"),
                Action::Check("est_anim_mark"),
                Action::Click("Aplicar"),
            ]);
            actions.extend(undo_redo("est_anim_speed"));
            actions.extend([
                // The pose: copied from the left arm at 0 s, pasted on the right one at 0.25 s.
                Action::Key(Key::Home, false),
                Action::SelectEntity(LEFT),
                Action::Wait(2),
                Action::Clipboard {
                    clip: ClipKey::Copy,
                    shift: true,
                },
                Action::Wait(3),
                Action::Check("est_anim_pose_copied"),
                Action::EditValue("Cursor", "0.25"),
                Action::SelectEntity(RIGHT),
                Action::Wait(2),
                Action::Check("est_anim_mark"),
                Action::Clipboard {
                    clip: ClipKey::Paste,
                    shift: true,
                },
            ]);
            actions.extend(undo_redo("est_anim_pose_pasted"));
            actions.extend([
                Action::ClickControl("Pose ▾"),
                Action::Wait(3),
                Action::Screenshot("menu-pose.png"),
                Action::Check("est_anim_mark"),
                Action::Click("Espelhar pose"),
            ]);
            actions.extend(undo_redo("est_anim_pose_mirrored"));
            actions.extend([
                Action::ClickControl("Pose ▾"),
                Action::Wait(3),
                Action::Check("est_anim_mark"),
                Action::Click("Espelhar animação"),
            ]);
            actions.extend(undo_redo("est_anim_clip_mirrored"));
            actions.extend([
                // Gravar ao mover: a turn by the gizmo is a key at the cursor, in one step.
                Action::ClickControl("Gravar ao mover"),
                Action::Wait(3),
                Action::Check("est_anim_recording"),
                Action::SelectEntity(LEFT),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::EditValue("Cursor", "0.3"),
                Action::Key(Key::E, false),
                Action::Wait(3),
                Action::Check("est_anim_mark"),
                Action::GizmoDelta(40.),
                Action::Wait(4),
                Action::Screenshot("gravar-ao-mover.png"),
            ]);
            actions.extend(undo_redo("est_anim_recorded"));
            actions.extend([
                // Espelhar ao vivo, from Pose ▾: the same turn gives Braço Dir the mirrored pose,
                // in the same step of the undo.
                Action::ClickControl("Pose ▾"),
                Action::Wait(3),
                Action::ClickControl("Espelhar ao vivo"),
                Action::Wait(3),
                Action::Check("est_anim_mirror_on"),
                Action::ClickControl("Pose ▾"),
                Action::Wait(3),
                Action::Check("est_anim_mirror_menu"),
                Action::Screenshot("espelhar-ao-vivo-menu.png"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
                Action::Check("est_anim_mark"),
                Action::GizmoDelta(40.),
                Action::Wait(4),
                Action::Screenshot("espelhar-ao-vivo.png"),
            ]);
            actions.extend(undo_redo("est_anim_mirrored_live"));
            actions.extend([
                Action::ClickControl("Pose ▾"),
                Action::Wait(3),
                Action::ClickControl("Espelhar ao vivo"),
                Action::Wait(3),
                Action::Check("est_anim_mirror_off"),
                Action::Key(Key::W, false),
                Action::ClickControl("Gravar ao mover"),
                Action::Wait(3),
                Action::Check("est_anim_record_off"),
                // Fantasmas and Rastro of the left arm; they are not worked out again idle.
                Action::ClickControl("Fantasmas"),
                Action::ClickControl("Rastro"),
                Action::Wait(4),
                Action::Check("est_anim_onion"),
                Action::Screenshot("fantasmas-rastro.png"),
                Action::Wait(8),
                Action::Check("est_anim_onion_still"),
                Action::EditValue("Cursor", "0.1"),
                Action::ClickControl("Rastro em 0.30 s"),
                Action::Wait(3),
                Action::Check("est_anim_trail_key"),
                Action::ClickControl("Opções dos fantasmas"),
                Action::Wait(4),
                Action::Check("est_anim_ghost_options"),
                Action::Screenshot("fantasmas-opcoes.png"),
                Action::ClickControl("Opções dos fantasmas"),
                Action::ClickControl("Fantasmas"),
                Action::ClickControl("Rastro"),
                // Ctrl+C and Ctrl+V as egui-winit sends them: a copy, then a paste at 0.45 s.
                Action::ClickControl("Quadro Braço Esq 0.30"),
                Action::Wait(2),
                Action::Clipboard {
                    clip: ClipKey::Copy,
                    shift: false,
                },
                Action::Wait(3),
                Action::Check("est_anim_keys_copied"),
                Action::EditValue("Cursor", "0.45"),
                Action::Check("est_anim_mark"),
                Action::Clipboard {
                    clip: ClipKey::Paste,
                    shift: false,
                },
            ]);
            actions.extend(undo_redo("est_anim_keys_pasted"));
            actions.extend([
                Action::ClickControl("Régua do tempo"),
                Action::Chord(Key::A, ctrl),
                Action::Wait(3),
                Action::Check("est_anim_all_selected"),
                Action::ClickControl("Quadro Braço Esq 0.45"),
                Action::Wait(2),
                Action::Check("est_anim_mark"),
                Action::Key(Key::Delete, false),
            ]);
            actions.extend(undo_redo("est_anim_deleted"));
            actions.extend([
                // With a provisional pose every operation on the keys waits for it.
                Action::SelectEntity(LEFT),
                Action::Key(Key::W, false),
                Action::Check("est_anim_mark"),
                Action::GizmoDelta(30.),
                Action::Wait(3),
                Action::ClickControl("Régua do tempo"),
                Action::Chord(Key::D, ctrl),
                Action::Wait(3),
                Action::Check("est_anim_draft_blocked"),
                Action::Click("Descartar"),
                Action::Wait(3),
                // A narrow window keeps + Quadro-chave and the cursor; the pose goes to ⋯.
                Action::Resize(Vec2::new(920., 600.)),
                Action::Wait(6),
                Action::Check("est_anim_narrow"),
                Action::Screenshot("animacao-920.png"),
                Action::Click(MORE),
                Action::Wait(4),
                Action::Check("est_anim_narrow_menu"),
                Action::Screenshot("animacao-920-menu.png"),
                Action::Key(Key::Escape, false),
            ]);
            qa.actions = VecDeque::from(actions);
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
    std::fs::write(output.join("native-estudio-5.txt"), &text).unwrap();
    assert!(r.done && r.error.is_none(), "{text}");
}
