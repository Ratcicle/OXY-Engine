//! What can be done to the selected keys and to the poses, from the menus, the cards and the
//! keys: each one a step of the undo of its own, refused while a provisional pose waits.
use super::{AnimationState, DRAFTS};
use crate::{app::Editor, theme};
use egui::{RichText, Ui};
use oxy_core::{
    animation::{
        Clip, Interpolation, Snap,
        keys::{
            self, FRAME, KeySelection, copy_keys, delete_keys, duplicate_keys, move_keys,
            paste_keys, reverse_clip, reverse_keys, scale_keys,
        },
        mirror::{self, Axis},
        pose::{self, Pose, PosePiece},
    },
    document::{Id, Scene},
};

/// What the person asked of the keys or the poses.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum KeyOp {
    /// The record button and Q: the selected piece's pose at the cursor, provisional pose
    /// included.
    RecordKey,
    Copy,
    /// The copied keys at the cursor; a copy of one piece's keys goes to the selected piece.
    Paste,
    /// Colar aqui, on an empty lane: at that instant, a copy of one piece going to that lane.
    PasteAt {
        time: f32,
        onto: Option<Id>,
    },
    Duplicate,
    Delete,
    SelectAll,
    SelectColumn,
    SelectBefore,
    SelectAfter,
    /// Até o próximo, for every selected key.
    Interpolation(Interpolation),
    /// The selection back to front.
    Reverse,
    /// The whole animation back to front.
    ReverseClip,
    /// The selected keys this many frames later (earlier when negative).
    Nudge(i32),
    CopyPose,
    PastePose,
    MirrorPose,
    MirrorClip,
    /// Velocidade…, the dialog.
    OpenSpeed,
    /// The dialog's Aplicar: percent of the speed, and whether only the selection changes.
    Speed {
        percent: f32,
        selection_only: bool,
    },
    SplitLongTurns,
    AddEvent,
}

impl KeyOp {
    /// Whether a provisional pose waiting to be recorded refuses it. Only recording takes the
    /// provisional pose; everything else would leave it behind at a time that moved.
    pub(crate) fn blocked_by_drafts(&self) -> bool {
        !matches!(self, Self::RecordKey)
    }
    /// The name of its step of the undo, for those that change the animation.
    pub(crate) fn step(&self) -> &'static str {
        match self {
            Self::RecordKey => "Gravar quadro",
            Self::Paste | Self::PasteAt { .. } => "Colar quadros",
            Self::Duplicate => "Duplicar quadros",
            Self::Delete => "Excluir quadros",
            Self::Interpolation(_) => "Mudar até o próximo",
            Self::Reverse | Self::ReverseClip => "Inverter",
            Self::Nudge(_) => "Mover quadros",
            Self::PastePose => "Colar pose",
            Self::MirrorPose => "Espelhar pose",
            Self::MirrorClip => "Espelhar animação",
            Self::Speed { .. } => "Mudar velocidade",
            Self::SplitLongTurns => "Dividir volta",
            Self::AddEvent => "Adicionar evento",
            Self::Copy
            | Self::SelectAll
            | Self::SelectColumn
            | Self::SelectBefore
            | Self::SelectAfter
            | Self::CopyPose
            | Self::OpenSpeed => "",
        }
    }
}

/// What the menus of the timeline need to know to say what is possible.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct MenuState {
    pub drafts: bool,
    pub keys: usize,
    pub events: usize,
    pub copied: bool,
    /// The interpolation every selected key shares, if they share one.
    pub interpolation: Option<Interpolation>,
}

/// The names of the three ways to go on to the next key, as the cards and menus show them.
pub(crate) const INTERPOLATIONS: [(Interpolation, &str); 3] = [
    (Interpolation::Linear, "Linear"),
    (Interpolation::Hold, "Manter"),
    (Interpolation::Smooth, "Suave"),
];

/// The name of `interpolation`.
pub(crate) fn interpolation_name(interpolation: Interpolation) -> &'static str {
    INTERPOLATIONS
        .iter()
        .find(|(value, _)| *value == interpolation)
        .map_or("Linear", |(_, name)| name)
}

/// A menu entry with its key at the right; off with `why` told on hover.
fn item(ui: &mut Ui, label: &str, shortcut: &str, enabled: bool, why: &str) -> bool {
    let response = ui
        .add_enabled(enabled, egui::Button::new(label).shortcut_text(shortcut))
        .on_disabled_hover_text(why);
    crate::icons::register_qa(ui, label, response.rect);
    let clicked = response.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// The right-click menu of a key or of the selection.
pub(crate) fn key_menu(ui: &mut Ui, state: MenuState) -> Option<KeyOp> {
    ui.set_min_width(230.);
    let free = !state.drafts;
    let any = state.keys + state.events > 0;
    let none = if state.drafts {
        DRAFTS
    } else {
        "Selecione quadros-chave primeiro."
    };
    let mut op = None;
    let mut pick = |chosen: bool, value: KeyOp| {
        if chosen {
            op = Some(value);
        }
    };
    pick(item(ui, "Copiar", "Ctrl+C", free && any, none), KeyOp::Copy);
    pick(
        item(
            ui,
            "Colar no cursor",
            "Ctrl+V",
            free && state.copied,
            if state.drafts {
                DRAFTS
            } else {
                "Nada copiado."
            },
        ),
        KeyOp::Paste,
    );
    pick(
        item(ui, "Duplicar", "Ctrl+D", free && any, none),
        KeyOp::Duplicate,
    );
    let delete = ui
        .add_enabled(
            free && any,
            egui::Button::new(RichText::new("Excluir").color(theme::ERROR)).shortcut_text("Delete"),
        )
        .on_disabled_hover_text(none);
    crate::icons::register_qa(ui, "Excluir", delete.rect);
    if delete.clicked() {
        ui.close();
        op = Some(KeyOp::Delete);
    }
    ui.separator();
    let current = state
        .interpolation
        .map(interpolation_name)
        .unwrap_or("Misto");
    ui.add_enabled_ui(free && state.keys > 0, |ui| {
        let response = ui
            .menu_button(format!("Até o próximo · {current}"), |ui| {
                for (value, name) in INTERPOLATIONS {
                    let response = ui.selectable_label(state.interpolation == Some(value), name);
                    crate::icons::register_qa(ui, name, response.rect);
                    if response.clicked() {
                        op = Some(KeyOp::Interpolation(value));
                        ui.close();
                    }
                }
            })
            .response;
        crate::icons::register_qa(ui, "Até o próximo", response.rect);
    });
    if item(
        ui,
        "Inverter",
        "",
        free && state.keys + state.events >= 2,
        if state.drafts {
            DRAFTS
        } else {
            "Selecione ao menos dois quadros para inverter."
        },
    ) {
        op = Some(KeyOp::Reverse);
    }
    if item(ui, "Velocidade…", "", free, DRAFTS) {
        op = Some(KeyOp::OpenSpeed);
    }
    ui.separator();
    for (label, value) in [
        ("Selecionar coluna", KeyOp::SelectColumn),
        ("Selecionar antes do cursor", KeyOp::SelectBefore),
        ("Selecionar depois do cursor", KeyOp::SelectAfter),
    ] {
        if item(ui, label, "", free, DRAFTS) {
            op = Some(value);
        }
    }
    op
}

/// The right-click menu of an empty lane, at `time` on the lane of `onto` (None: the events).
pub(crate) fn lane_menu(
    ui: &mut Ui,
    state: MenuState,
    time: f32,
    onto: Option<Id>,
) -> Option<KeyOp> {
    ui.set_min_width(200.);
    let free = !state.drafts;
    let mut op = None;
    if item(
        ui,
        "Colar aqui",
        "Ctrl+V",
        free && state.copied,
        if state.drafts {
            DRAFTS
        } else {
            "Nada copiado."
        },
    ) {
        op = Some(KeyOp::PasteAt { time, onto });
    }
    if item(ui, "Selecionar tudo", "Ctrl+A", free, DRAFTS) {
        op = Some(KeyOp::SelectAll);
    }
    op
}

/// Who `pieces` are for the poses: the selected pieces of `owner`, or else every piece of it
/// that the clip animates.
fn pose_pieces(scene: &Scene, clip: &Clip, owner: &str, selected: &[Id]) -> Vec<Id> {
    let scope = scene.descendants(owner);
    let chosen: Vec<Id> = selected
        .iter()
        .filter(|id| scope.contains(id))
        .cloned()
        .collect();
    if !chosen.is_empty() {
        return chosen;
    }
    scope
        .into_iter()
        .filter(|id| clip.tracks.iter().any(|t| &t.target == id))
        .collect()
}

/// The pose of `pieces` as `preview` shows it: drafts and the pose-base view included.
fn shown_pose(preview: &Scene, pieces: &[Id]) -> Pose {
    Pose {
        pieces: pieces
            .iter()
            .filter_map(|id| {
                let entity = preview.entity(id)?;
                Some(PosePiece {
                    target: id.clone(),
                    name: entity.name.clone(),
                    transform: entity.transform.clone(),
                })
            })
            .collect(),
    }
}

/// The words that tell the two sides of `a` and `b` apart ("Esq" and "Dir" for "Braço Esq"
/// and "Braço Dir").
fn side_words(a: &str, b: &str) -> Option<(String, String)> {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..]
        .iter()
        .rev()
        .zip(b[start..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let left: String = a[start..a.len() - end].iter().collect();
    let right: String = b[start..b.len() - end].iter().collect();
    (!left.trim().is_empty() && !right.trim().is_empty())
        .then(|| (left.trim().to_owned(), right.trim().to_owned()))
}

/// What a mirror tells: which sides changed places and which pieces have no partner.
pub(crate) fn mirror_note(pairs: &[(String, String)], unpaired: &[String]) -> String {
    let mut note = match pairs.first().and_then(|(a, b)| side_words(a, b)) {
        Some((a, b)) => format!("{a} e {b} trocaram de lado."),
        None => "Espelhada.".to_owned(),
    };
    if !unpaired.is_empty() {
        note.push_str(&format!(" Sem par: {}.", unpaired.join(", ")));
    }
    note
}

/// The names of the pairs among `pieces` (each pair once) and of the pieces off the plane with
/// no partner.
fn pairs_and_unpaired(
    scene: &Scene,
    pairing: &mirror::Pairing,
    pieces: &[Id],
) -> (Vec<(String, String)>, Vec<String>) {
    let name = |id: &str| scene.entity(id).map(|e| e.name.clone()).unwrap_or_default();
    let mut pairs = Vec::new();
    for id in pieces {
        let partner = pairing.partner(id);
        if partner != id
            && !pairs
                .iter()
                .any(|(a, _): &(String, String)| *a == name(partner))
        {
            pairs.push((name(id), name(partner)));
        }
    }
    let unpaired = pairing
        .unpaired_off_centre()
        .iter()
        .filter(|id| pieces.contains(id))
        .map(|id| name(id))
        .collect();
    (pairs, unpaired)
}

impl Editor {
    /// Edits the chosen animation as one step of the undo named `label`: `edit` gets a copy of
    /// the clip, the scene and the model, and the copy goes back only when it answers Ok.
    fn edit_clip<R>(
        &mut self,
        label: &str,
        edit: impl FnOnce(&mut Clip, &Scene, &str) -> Result<R, String>,
    ) -> Result<R, String> {
        let owner = self.studio.owner.clone().ok_or("Escolha um modelo.")?;
        let mut clip = self
            .chosen_animation()
            .cloned()
            .ok_or("Crie uma animação primeiro.")?;
        self.own_step(label, |editor| {
            let value = edit(&mut clip, editor.scene(), &owner)?;
            editor.store_animation(clip);
            Ok(value)
        })
    }
    /// Runs `op` on the chosen animation. A refusal is told as a notice and changes nothing.
    pub(crate) fn run_key_op(&mut self, op: KeyOp) {
        if op.blocked_by_drafts() && !self.studio.animation.drafts.is_empty() {
            self.studio.animation.message = DRAFTS.into();
            return;
        }
        // Indexes into the events move with any edit: the name being typed starts over.
        self.studio.animation.event_name = None;
        if let Err(why) = self.key_op(op) {
            self.studio.animation.message = why;
        }
    }
    fn key_op(&mut self, op: KeyOp) -> Result<(), String> {
        let state = &self.studio.animation;
        let selection = state.selection.clone();
        let time = state.time;
        let step = op.step();
        let owner = self.studio.owner.clone().unwrap_or_default();
        let selected_piece = self
            .selected
            .clone()
            .filter(|id| !owner.is_empty() && self.scene().descendants(&owner).contains(id));
        match op {
            KeyOp::RecordKey => self.record_key(),
            KeyOp::Copy => {
                let clip = self
                    .chosen_animation()
                    .ok_or("Crie uma animação primeiro.")?;
                let copied = copy_keys(clip, self.scene(), &selection)
                    .ok_or("Selecione quadros-chave para copiar.")?;
                self.studio.animation.copied = Some(copied);
                // A later Ctrl+V reaches the editor only while the clipboard holds a text.
                self.egui_context()
                    .copy_text("Quadros da OXY Engine".to_owned());
                Ok(())
            }
            KeyOp::Paste | KeyOp::PasteAt { .. } => {
                let copied = self
                    .studio
                    .animation
                    .copied
                    .clone()
                    .ok_or("Nada copiado.")?;
                let (at, onto) = match op {
                    KeyOp::PasteAt { time, onto } => (time, onto.or(selected_piece)),
                    _ => (time, selected_piece),
                };
                let pasted = self.edit_clip(step, |clip, scene, owner| {
                    paste_keys(clip, scene, owner, &copied, at, onto.as_deref())
                })?;
                self.studio.animation.selection = pasted;
                self.studio.animation.preview = true;
                Ok(())
            }
            KeyOp::Duplicate => {
                let copy = self.edit_clip(step, |clip, scene, owner| {
                    duplicate_keys(clip, scene, owner, &selection)
                })?;
                self.studio.animation.selection = copy;
                Ok(())
            }
            KeyOp::Delete => {
                self.edit_clip(step, |clip, _, _| delete_keys(clip, &selection))?;
                self.studio.animation.selection = KeySelection::default();
                Ok(())
            }
            KeyOp::SelectAll | KeyOp::SelectColumn | KeyOp::SelectBefore | KeyOp::SelectAfter => {
                let clip = self
                    .chosen_animation()
                    .ok_or("Crie uma animação primeiro.")?;
                let scene = self.scene();
                let column = selection
                    .span(clip)
                    .map_or(time, |(first, _)| first)
                    .max(0.);
                let chosen = match op {
                    KeyOp::SelectAll => keys::select_all(clip, scene, &owner),
                    KeyOp::SelectColumn => keys::select_column(clip, scene, &owner, column),
                    KeyOp::SelectBefore => keys::select_before(clip, scene, &owner, time),
                    _ => keys::select_after(clip, scene, &owner, time),
                };
                self.studio.animation.selection = chosen;
                Ok(())
            }
            KeyOp::Interpolation(interpolation) => self.edit_clip(step, |clip, _, _| {
                let found = selection.resolve(clip);
                if found.is_empty() {
                    return Err("Selecione quadros-chave primeiro.".into());
                }
                for (track, key) in found {
                    clip.tracks[track].keyframes[key].interpolation = interpolation;
                }
                Ok(())
            }),
            KeyOp::Reverse => {
                let turned =
                    self.edit_clip(step, |clip, scene, _| reverse_keys(clip, scene, &selection))?;
                self.studio.animation.selection = turned;
                Ok(())
            }
            KeyOp::ReverseClip => {
                self.edit_clip(step, |clip, _, _| reverse_clip(clip))?;
                if let Some(duration) = self.chosen_animation().map(|clip| clip.duration) {
                    // The cursor stays on the same pose, now at the other end.
                    self.studio.animation.time = (duration - time).clamp(0., duration);
                }
                self.studio.animation.selection = KeySelection::default();
                Ok(())
            }
            KeyOp::Nudge(frames) => {
                let clip = self
                    .chosen_animation()
                    .ok_or("Crie uma animação primeiro.")?;
                let (first, _) = selection
                    .span(clip)
                    .ok_or("Selecione quadros-chave para mover.")?;
                let moved = self.edit_clip(step, |clip, scene, _| {
                    move_keys(
                        clip,
                        scene,
                        &selection,
                        first,
                        frames as f32 * FRAME,
                        Snap::Frames,
                    )
                })?;
                if let Some(clip) = self.chosen_animation() {
                    self.studio.animation.time = moved.span(clip).map_or(time, |(first, _)| first);
                }
                self.studio.animation.selection = moved;
                self.studio.animation.preview = true;
                Ok(())
            }
            KeyOp::CopyPose => {
                let clip = self
                    .chosen_animation()
                    .ok_or("Crie uma animação primeiro.")?;
                let pieces = pose_pieces(self.scene(), clip, &owner, &self.selection.ids);
                if pieces.is_empty() {
                    return Err("Selecione uma peça do modelo para copiar a pose.".into());
                }
                let pose = shown_pose(&self.animation_preview(), &pieces);
                self.studio.animation.copied_pose = Some(pose);
                self.egui_context()
                    .copy_text("Pose da OXY Engine".to_owned());
                Ok(())
            }
            KeyOp::PastePose => {
                let pose = self
                    .studio
                    .animation
                    .copied_pose
                    .clone()
                    .ok_or("Nenhuma pose copiada.")?;
                let onto: Vec<Id> = self
                    .selection
                    .ids
                    .iter()
                    .filter(|id| self.scene().descendants(&owner).contains(id))
                    .cloned()
                    .collect();
                let written = self.edit_clip(step, |clip, scene, owner| {
                    pose::paste_pose(clip, scene, owner, &pose, &onto, time)
                })?;
                self.after_pose(written);
                Ok(())
            }
            KeyOp::MirrorPose => {
                let clip = self
                    .chosen_animation()
                    .ok_or("Crie uma animação primeiro.")?;
                let scene = self.scene();
                let pairing = mirror::pair_pieces(scene, &owner, Axis::X);
                let selected: Vec<Id> = self
                    .selection
                    .ids
                    .iter()
                    .filter(|id| scene.descendants(&owner).contains(id))
                    .cloned()
                    .collect();
                let mut pieces = pose_pieces(scene, clip, &owner, &selected);
                if selected.is_empty() {
                    // The two sides swap: every animated piece and its partner.
                    let partners: Vec<Id> = pieces
                        .iter()
                        .map(|id| pairing.partner(id).to_owned())
                        .collect();
                    for partner in partners {
                        if !pieces.contains(&partner) {
                            pieces.push(partner);
                        }
                    }
                }
                if pieces.is_empty() {
                    return Err("A animação não tem quadros para espelhar.".into());
                }
                let (pairs, unpaired) = pairs_and_unpaired(scene, &pairing, &pieces);
                let shown = shown_pose(&self.animation_preview(), &pieces);
                let mirrored =
                    mirror::mirror_pose(self.scene(), &owner, &shown, &pairing, Axis::X)?;
                let written = self.edit_clip(step, |clip, scene, owner| {
                    pose::paste_pose(clip, scene, owner, &mirrored, &[], time)
                })?;
                self.after_pose(written);
                self.animation_note(mirror_note(&pairs, &unpaired));
                Ok(())
            }
            KeyOp::MirrorClip => {
                let pairing = mirror::pair_pieces(self.scene(), &owner, Axis::X);
                let animated: Vec<Id> = self
                    .chosen_animation()
                    .map(|clip| clip.tracks.iter().map(|t| t.target.clone()).collect())
                    .unwrap_or_default();
                let (pairs, _) = pairs_and_unpaired(self.scene(), &pairing, &animated);
                let report = self.edit_clip(step, |clip, scene, owner| {
                    mirror::mirror_clip(clip, scene, owner, Axis::X)
                })?;
                self.studio.animation.selection = KeySelection::default();
                let mut note = mirror_note(&pairs, &report.unpaired);
                if !report.outside.is_empty() {
                    note.push_str(&format!(
                        " Fora do modelo, ficaram como estavam: {}.",
                        report.outside.join(", ")
                    ));
                }
                self.animation_note(note);
                Ok(())
            }
            KeyOp::OpenSpeed => {
                self.studio.animation.speed = Some(super::speed::SpeedDialog::new(
                    !selection.is_empty() && selection.key_count() + selection.events().len() >= 2,
                ));
                Ok(())
            }
            KeyOp::Speed {
                percent,
                selection_only,
            } => {
                let speed = percent / 100.;
                if selection_only {
                    let clip = self
                        .chosen_animation()
                        .ok_or("Crie uma animação primeiro.")?;
                    let (first, _) = selection
                        .span(clip)
                        .ok_or("Selecione quadros-chave primeiro.")?;
                    let scaled = self.edit_clip(step, |clip, scene, _| {
                        scale_keys(clip, scene, &selection, first, 1. / speed, Snap::Frames)
                    })?;
                    self.studio.animation.selection = scaled;
                } else {
                    self.edit_clip(step, |clip, scene, _| {
                        keys::change_speed(clip, scene, speed, Snap::Frames)
                    })?;
                    if let Some(duration) = self.chosen_animation().map(|clip| clip.duration) {
                        self.studio.animation.time = speed_cursor(time, speed, duration);
                    }
                    self.studio.animation.selection = KeySelection::default();
                    self.studio.animation.view = Default::default();
                }
                Ok(())
            }
            KeyOp::SplitLongTurns => {
                let targets: Vec<Id> = self
                    .chosen_animation()
                    .map(|clip| long_turn_targets(clip, self.scene(), &owner))
                    .unwrap_or_default();
                if targets.is_empty() {
                    return Err("Nenhuma volta passa de 180°.".into());
                }
                let added = self.edit_clip(step, |clip, scene, _| {
                    let mut added = 0;
                    for target in &targets {
                        added += pose::split_long_turns(clip, scene, target)?;
                    }
                    Ok(added)
                })?;
                // The keys around the new ones keep their times: the selection still holds.
                self.animation_note(format!("{added} quadros novos dividem as voltas longas."));
                Ok(())
            }
            KeyOp::AddEvent => {
                let name = self.studio.animation.marker_name.trim().to_owned();
                let name = if name.is_empty() {
                    "Impacto".to_owned()
                } else {
                    name
                };
                let added = name.clone();
                self.edit_clip(step, |clip, _, _| {
                    clip.events
                        .push(oxy_core::animation::AnimationEvent { time, name });
                    Ok(())
                })?;
                self.studio.animation.selection = KeySelection::event(time, &added);
                Ok(())
            }
        }
    }
    /// The record button (+ Quadro-chave) and Q: the selected piece's pose at the cursor, the
    /// provisional pose included, as the button always recorded it.
    fn record_key(&mut self) -> Result<(), String> {
        let owner = self.studio.owner.clone().ok_or("Escolha um modelo.")?;
        let target = self
            .selected
            .clone()
            .filter(|id| self.scene().descendants(&owner).contains(id))
            .ok_or("Selecione uma peça do modelo na hierarquia ou na linha do tempo.")?;
        let transform = self
            .animation_draft_transform(&target)
            .ok_or("Peça não encontrada.")?;
        let time = self.studio.animation.time;
        // A key recorded again keeps its interpolation, and a new one takes the key before's.
        let time = self.edit_clip(KeyOp::RecordKey.step(), |clip, _, _| {
            Ok(pose::record_key(clip, &target, time, transform))
        })?;
        let state = &mut self.studio.animation;
        state.drafts.remove(&target);
        state.selection = KeySelection::key(&target, time);
        state.preview = true;
        state.message.clear();
        Ok(())
    }
    /// After a pose is written: its keys selected and the cursor on them.
    fn after_pose(&mut self, written: KeySelection) {
        let state = &mut self.studio.animation;
        if let Some(key) = written.keys().first() {
            state.time = key.time;
        }
        state.selection = written;
        state.preview = true;
        self.studio.playing = false;
    }
    /// A short word on what an operation did: in the Console, and on the view's status line for
    /// a few seconds.
    pub(crate) fn animation_note(&mut self, note: String) {
        let now = self.egui_context().input(|i| i.time);
        self.log(note.clone());
        self.studio.animation.flash = Some((note, now + 6.));
    }
    /// What the menus need to know about the selection now.
    pub(crate) fn menu_state(&self, clip: &Clip) -> MenuState {
        let state: &AnimationState = &self.studio.animation;
        let found = state.selection.resolve(clip);
        let mut interpolations = found
            .iter()
            .map(|&(t, k)| clip.tracks[t].keyframes[k].interpolation);
        let first = interpolations.next();
        let shared = first.filter(|first| interpolations.all(|i| i == *first));
        MenuState {
            drafts: !state.drafts.is_empty(),
            keys: found.len(),
            events: state.selection.resolve_events(clip).len(),
            copied: state.copied.is_some(),
            interpolation: shared,
        }
    }
}

/// Where the cursor at `time` goes when the whole clip plays `speed` times as fast, now
/// `duration` long: where the keys go (t/speed, on the frame grid), so a cursor on a key stays
/// on it.
fn speed_cursor(time: f32, speed: f32, duration: f32) -> f32 {
    Snap::Frames.apply(time / speed).clamp(0., duration)
}

/// The pieces of `owner` whose tracks have a turn of more than half a turn that plays the
/// short way.
pub(crate) fn long_turn_targets(clip: &Clip, scene: &Scene, owner: &str) -> Vec<Id> {
    let scope = scene.descendants(owner);
    clip.tracks
        .iter()
        .filter(|t| scope.contains(&t.target) && !pose::long_turns(t).is_empty())
        .map(|t| t.target.clone())
        .collect()
}

/// The warning of the status line for the long turns of `piece`, if it has one.
pub(crate) fn long_turn_warning(clip: &Clip, scene: &Scene, piece: &str) -> Option<String> {
    let track = clip.tracks.iter().rev().find(|t| t.target == piece)?;
    let (a, b) = *pose::long_turns(track).first()?;
    let name = scene.entity(piece)?.name.clone();
    Some(format!(
        "A volta de {name} entre {a:.2} s e {b:.2} s passa de 180° e vai pelo caminho mais curto."
    ))
}

/// Whether `time` holds a key of `target`'s track in `clip`.
#[cfg(test)]
pub(crate) fn has_key(clip: &Clip, target: &str, time: f32) -> bool {
    clip.tracks
        .iter()
        .filter(|t| t.target == target)
        .flat_map(|t| &t.keyframes)
        .any(|k| (k.time - time).abs() < oxy_core::animation::SAME_INSTANT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::animation::Keyframe;

    #[test]
    fn with_a_provisional_pose_only_recording_goes_on() {
        let every = [
            KeyOp::RecordKey,
            KeyOp::Copy,
            KeyOp::Paste,
            KeyOp::PasteAt {
                time: 0.5,
                onto: None,
            },
            KeyOp::Duplicate,
            KeyOp::Delete,
            KeyOp::SelectAll,
            KeyOp::SelectColumn,
            KeyOp::SelectBefore,
            KeyOp::SelectAfter,
            KeyOp::Interpolation(Interpolation::Smooth),
            KeyOp::Reverse,
            KeyOp::ReverseClip,
            KeyOp::Nudge(1),
            KeyOp::CopyPose,
            KeyOp::PastePose,
            KeyOp::MirrorPose,
            KeyOp::MirrorClip,
            KeyOp::OpenSpeed,
            KeyOp::Speed {
                percent: 200.,
                selection_only: false,
            },
            KeyOp::SplitLongTurns,
            KeyOp::AddEvent,
        ];
        for op in &every {
            assert_eq!(
                op.blocked_by_drafts(),
                *op != KeyOp::RecordKey,
                "{op:?} with a provisional pose"
            );
        }
        // Every edit of the animation has a name for its step; reading ones need none.
        for op in &every {
            let reads = matches!(
                op,
                KeyOp::Copy
                    | KeyOp::SelectAll
                    | KeyOp::SelectColumn
                    | KeyOp::SelectBefore
                    | KeyOp::SelectAfter
                    | KeyOp::CopyPose
                    | KeyOp::OpenSpeed
            );
            assert_eq!(op.step().is_empty(), reads, "{op:?}");
            // No step name ends as a label the native flows look for.
            assert!(!op.step().ends_with("Quadro-chave"));
        }
    }

    #[test]
    fn after_velocidade_a_cursor_on_a_key_is_still_on_it() {
        use oxy_core::document::{Entity, Primitive, SceneKind, Transform};
        let mut scene = Scene::new("Oficina", SceneKind::ThreeD);
        let hand = Entity::new("Mão", Some(Primitive::Cube));
        let id = hand.id.clone();
        scene.entities = vec![hand];
        for (speed, at) in [(0.7, 0.25), (1.3, 0.25), (2.5, 0.6), (0.4, 1.)] {
            let mut clip = Clip::new("Acenar");
            clip.duration = 1.;
            for time in [0., at, 1.] {
                clip.insert_key(
                    &id,
                    Keyframe {
                        time,
                        transform: Transform::default(),
                        interpolation: Interpolation::Linear,
                    },
                );
            }
            keys::change_speed(&mut clip, &scene, speed, Snap::Frames).unwrap();
            let cursor = speed_cursor(at, speed, clip.duration);
            assert!(has_key(&clip, &id, cursor), "{speed} {at}: {cursor}");
        }
        // 70% of a key at 0.25 s: frame 21, not 0.358 s between two frames.
        assert!((speed_cursor(0.25, 0.7, 1.43) - 21. / 60.).abs() < 1e-6);
        assert_eq!(speed_cursor(1., 0.4, 2.5), 2.5);
    }

    #[test]
    fn the_menus_name_the_three_ways_to_the_next_key() {
        assert_eq!(
            INTERPOLATIONS.map(|(_, name)| name),
            ["Linear", "Manter", "Suave"]
        );
        assert_eq!(interpolation_name(Interpolation::Smooth), "Suave");
        assert_eq!(interpolation_name(Interpolation::Hold), "Manter");
    }

    #[test]
    fn a_mirror_tells_the_sides_and_the_pieces_without_a_partner() {
        let pairs = vec![("Braço Esq".to_owned(), "Braço Dir".to_owned())];
        assert_eq!(
            mirror_note(&pairs, &["Cauda".to_owned()]),
            "Esq e Dir trocaram de lado. Sem par: Cauda."
        );
        assert_eq!(mirror_note(&[], &[]), "Espelhada.");
        assert_eq!(
            side_words("ArmL", "ArmR"),
            Some(("L".to_owned(), "R".to_owned()))
        );
        assert_eq!(side_words("Mão", "Mão"), None);
        assert_eq!(
            mirror_note(&[], &["Cauda".to_owned(), "Espada".to_owned()]),
            "Espelhada. Sem par: Cauda, Espada."
        );
    }

    #[test]
    fn the_poses_are_of_the_selected_pieces_or_of_the_animated_ones() {
        use oxy_core::document::{Entity, Primitive, SceneKind, Transform};
        let mut scene = Scene::new("Oficina", SceneKind::ThreeD);
        let root = Entity::new("Boneco", None);
        let mut arm = Entity::new("Braço", Some(Primitive::Cube));
        arm.parent = Some(root.id.clone());
        arm.transform.position = [1., 0., 0.];
        let mut leg = Entity::new("Perna", Some(Primitive::Cube));
        leg.parent = Some(root.id.clone());
        let outside = Entity::new("Mesa", Some(Primitive::Cube));
        let (root_id, arm_id, leg_id, outside_id) = (
            root.id.clone(),
            arm.id.clone(),
            leg.id.clone(),
            outside.id.clone(),
        );
        scene.entities = vec![root, arm, leg, outside];
        let mut clip = Clip::new("Andar");
        clip.insert_key(
            &leg_id,
            Keyframe {
                time: 0.,
                transform: Transform::default(),
                interpolation: Interpolation::Linear,
            },
        );
        assert_eq!(
            pose_pieces(&scene, &clip, &root_id, &[]),
            std::slice::from_ref(&leg_id)
        );
        assert_eq!(
            pose_pieces(&scene, &clip, &root_id, &[arm_id.clone(), outside_id]),
            std::slice::from_ref(&arm_id)
        );
        let pose = shown_pose(&scene, std::slice::from_ref(&arm_id));
        assert_eq!(pose.pieces[0].transform.position, [1., 0., 0.]);
        assert_eq!(pose.pieces[0].name, "Braço");
        assert!(has_key(&clip, &leg_id, 0.) && !has_key(&clip, &arm_id, 0.));
    }

    #[test]
    fn a_long_turn_is_told_on_the_status_line() {
        use oxy_core::document::{Entity, Primitive, SceneKind, Transform};
        let mut scene = Scene::new("Oficina", SceneKind::ThreeD);
        let root = Entity::new("Boneco", None);
        let mut wheel = Entity::new("Roda", Some(Primitive::Cube));
        wheel.parent = Some(root.id.clone());
        let (root_id, wheel_id) = (root.id.clone(), wheel.id.clone());
        scene.entities = vec![root, wheel];
        let mut clip = Clip::new("Girar");
        for (time, turn) in [(0., 0.), (1., std::f32::consts::TAU)] {
            let mut transform = Transform::default();
            transform.rotation[1] = turn;
            clip.insert_key(
                &wheel_id,
                Keyframe {
                    time,
                    transform,
                    interpolation: Interpolation::Linear,
                },
            );
        }
        assert_eq!(
            long_turn_targets(&clip, &scene, &root_id),
            std::slice::from_ref(&wheel_id)
        );
        let warning = long_turn_warning(&clip, &scene, &wheel_id).unwrap();
        assert!(
            warning.starts_with("A volta de Roda entre 0.00 s e 1.00 s"),
            "{warning}"
        );
        assert!(long_turn_warning(&clip, &scene, &root_id).is_none());
    }
}
