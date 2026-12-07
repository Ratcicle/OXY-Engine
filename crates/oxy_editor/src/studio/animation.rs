//! Animation authoring. Poses under construction never enter the project document.
//!
//! The timeline lives in [`timeline`] under the zoom of [`view`]; what can be done to the keys
//! and the poses, each one a step of the undo, in [`keys_menu`]; the Properties cards in
//! [`cards`]; Gravar ao mover in [`record`], Espelhar ao vivo in [`mirror_live`]; Fantasmas and
//! Rastro in [`ghosts`] and [`trail`].
mod cards;
mod ghosts;
mod keys_menu;
mod mirror_live;
mod record;
mod selection;
mod shortcuts;
mod speed;
mod timeline;
mod toolbar;
mod trail;
mod view;
pub(super) use shortcuts::{HELP as SHORTCUTS_HELP, list as shortcuts_list};

use crate::{
    app::{DockTab, Editor},
    graph_ui::text_input_active,
    icons::{self, Icon},
    theme, widgets,
};
use egui::{Color32, Rangef, Rect};
use oxy_core::{
    animation::{
        Clip, SAME_INSTANT,
        keys::{CopiedKeys, KeySelection},
        play_only_on_start,
        pose::Pose,
        sample_clip,
    },
    document::*,
    graph::{self, Reference},
};
use std::collections::{BTreeMap, HashSet};

const EPSILON: f32 = SAME_INSTANT;
/// Why an operation on the keys waits: a provisional pose would be left behind.
pub(crate) const DRAFTS: &str = "Grave ou descarte a pose provisória antes.";

fn record_drafts(
    state: &mut AnimationState,
    clip: &mut Clip,
    scope: &[Id],
) -> Result<usize, String> {
    let time = state.draft_time.unwrap_or(state.time);
    if (time - state.time).abs() > EPSILON || time > clip.duration {
        return Err("Retorne ao tempo da pose provisória antes de gravar.".into());
    }
    let targets: Vec<_> = state
        .drafts
        .keys()
        .filter(|id| scope.contains(id))
        .cloned()
        .collect();
    let count = targets.len();
    for target in targets {
        let transform = state.drafts.remove(&target).unwrap();
        // A key recorded again keeps its interpolation, and a new one takes the key before's.
        oxy_core::animation::pose::record_key(clip, &target, time, transform);
    }
    if state.drafts.is_empty() {
        state.draft_time = None;
    }
    state.preview = true;
    Ok(count)
}

#[derive(Clone, Debug)]
struct Rename {
    id: Id,
    text: String,
    focus: bool,
}

pub struct AnimationState {
    pub selected: Option<Id>,
    pub time: f32,
    pub preview: bool,
    pub drafts: BTreeMap<Id, Transform>,
    pub draft_time: Option<f32>,
    manual_model: Option<Id>,
    /// The keys and events selected on the timeline.
    selection: KeySelection,
    expanded: HashSet<Id>,
    rename: Option<Rename>,
    copied: Option<CopiedKeys>,
    copied_pose: Option<Pose>,
    marker_name: String,
    event_name: Option<cards::EventName>,
    message: String,
    references: Vec<String>,
    /// Bottom area of the Animation: `None` shows the timeline, otherwise a dock tab.
    pub bottom: Option<DockTab>,
    /// The part of the clip the lanes show, and the clip it was set for.
    view: view::TimelineView,
    view_clip: Option<Id>,
    /// Where the lanes were last drawn, along the time.
    lanes: Option<Rangef>,
    /// The timeline has the keyboard: the keys of the selection answer, and the Hierarchy's
    /// Ctrl+D, Ctrl+A and Delete do not.
    focus: bool,
    timeline_rect: Option<Rect>,
    viewport_rect: Option<Rect>,
    /// The piece the selection last followed in the hierarchy.
    seen_piece: Option<Option<Id>>,
    gesture: Option<timeline::Gesture>,
    /// What menus, cards and buttons asked this frame, run where no copy of the clip is held.
    queued: Vec<keys_menu::KeyOp>,
    speed: Option<speed::SpeedDialog>,
    onion: ghosts::Onion,
    record: Option<record::RecordGesture>,
    /// The gesture of Espelhar ao vivo, recording or not, and the model's pairing.
    mirror: Option<mirror_live::LiveMirror>,
    pairing: mirror_live::PairingCache,
    /// A word on what an operation did, until this time.
    flash: Option<(String, f64)>,
    /// The vertical scroll of the tracks, and one asked for by a pan.
    scroll_y: (f32, Option<f32>),
    /// The time a lane was last right-clicked at, where its menu's Colar aqui pastes.
    menu_at: Option<f32>,
    /// Why the drag of keys in progress cannot land where the pointer is. Kept apart from
    /// `message`, which warns, so that going back and forth over a refused spot warns once.
    gesture_message: String,
}
impl Default for AnimationState {
    fn default() -> Self {
        Self {
            selected: None,
            time: 0.0,
            preview: false,
            drafts: BTreeMap::new(),
            draft_time: None,
            manual_model: None,
            selection: KeySelection::default(),
            expanded: HashSet::new(),
            rename: None,
            copied: None,
            copied_pose: None,
            marker_name: "Impacto".into(),
            event_name: None,
            message: String::new(),
            references: Vec::new(),
            bottom: None,
            view: view::TimelineView::default(),
            view_clip: None,
            lanes: None,
            focus: false,
            timeline_rect: None,
            viewport_rect: None,
            seen_piece: None,
            gesture: None,
            queued: Vec::new(),
            speed: None,
            onion: ghosts::Onion::default(),
            record: None,
            mirror: None,
            pairing: mirror_live::PairingCache::default(),
            flash: None,
            scroll_y: (0., None),
            menu_at: None,
            gesture_message: String::new(),
        }
    }
}

#[cfg(test)]
impl AnimationState {
    pub(crate) fn qa_selection(&self) -> &KeySelection {
        &self.selection
    }
    pub(crate) fn qa_focus(&self) -> bool {
        self.focus
    }
    /// Points per second while zoomed, None while the whole clip shows.
    pub(crate) fn qa_zoom(&self) -> Option<f32> {
        self.view.px_per_second
    }
    pub(crate) fn qa_copied(&self) -> (bool, bool) {
        (self.copied.is_some(), self.copied_pose.is_some())
    }
    /// Fantasmas and Rastro on, and how many times the ghosts were worked out.
    pub(crate) fn qa_onion(&self) -> (bool, bool, usize) {
        (self.onion.ghosts, self.onion.trail, self.onion.computed)
    }
    pub(crate) fn qa_message(&self) -> &str {
        &self.message
    }
}

/// A selected root/group owns its own animations. Leaves use the nearest animated ancestor.
fn automatic_model(scene: &Scene, selected: Option<&str>) -> Option<Id> {
    let entity = scene.entity(selected?)?;
    if entity.parent.is_none() || !entity.has_geometry() || !entity.clips.is_empty() {
        return Some(entity.id.clone());
    }
    let mut current = entity.parent.as_deref();
    let mut top = entity.id.clone();
    let mut visited = HashSet::new();
    while let Some(id) = current {
        if !visited.insert(id) {
            break;
        }
        let ancestor = scene.entity(id)?;
        top = ancestor.id.clone();
        if !ancestor.clips.is_empty() {
            return Some(top);
        }
        current = ancestor.parent.as_deref();
    }
    Some(top)
}

/// The labels of the logic nodes of `entity` that name the animation `id`.
fn animation_uses<'a>(entity: &'a Entity, id: &'a str) -> impl Iterator<Item = &'static str> + 'a {
    entity
        .graph
        .nodes
        .iter()
        .filter(move |node| {
            graph::node_references(node).any(|(param, reference, _)| {
                reference == Reference::Clip && node.text(param.id) == id
            })
        })
        .filter_map(|node| graph::definition(&node.operation).map(|def| def.label))
}

fn animation_references(project: &Project, animation: &str) -> Vec<String> {
    let mut references = Vec::new();
    for scene in &project.scenes {
        for entity in &scene.entities {
            for label in animation_uses(entity, animation) {
                references.push(format!("Cena {} › {} › {label}", scene.name, entity.name));
            }
        }
    }
    for asset in &project.assets {
        if let Some(model) = &asset.model {
            for entity in model {
                for label in animation_uses(entity, animation) {
                    references.push(format!("Modelo {} › {} › {label}", asset.name, entity.name));
                }
            }
        }
    }
    references
}

fn remove_animation(
    project: &mut Project,
    scene: &str,
    model: &str,
    animation: &str,
) -> Result<(), Vec<String>> {
    let references = animation_references(project, animation);
    if !references.is_empty() {
        return Err(references);
    }
    if let Some(entity) = project
        .scene_mut(scene)
        .and_then(|scene| scene.entity_mut(model))
    {
        entity.clips.retain(|clip| clip.id != animation);
    }
    Ok(())
}

fn preview_scene(scene: &Scene, clip: Option<&Clip>, state: &AnimationState) -> Scene {
    let mut preview = scene.clone();
    if state.preview
        && let Some(clip) = clip
    {
        sample_clip(&mut preview, clip, state.time);
    }
    for (target, transform) in &state.drafts {
        if let Some(entity) = preview.entity_mut(target) {
            entity.transform = transform.clone();
        }
    }
    preview
}

fn unique_name(clips: &[Clip], prefix: &str) -> String {
    if !clips.iter().any(|clip| clip.name == prefix) {
        return prefix.into();
    }
    for number in 2.. {
        let name = format!("{prefix} {number}");
        if !clips.iter().any(|clip| clip.name == name) {
            return name;
        }
    }
    unreachable!()
}

fn duplicate_animation(clips: &[Clip], id: &str) -> Option<Clip> {
    let source = clips.iter().find(|clip| clip.id == id)?;
    let mut copy = source.clone();
    copy.id = new_id();
    copy.name = unique_name(clips, &format!("{} (cópia)", source.name));
    // One animation of the object plays on start, and it stays the original.
    copy.play_on_start = false;
    Some(copy)
}

impl Editor {
    pub(crate) fn finish_animation_rename(&mut self) -> Result<(), String> {
        let Some(rename) = self.studio.animation.rename.take() else {
            return Ok(());
        };
        let name = rename.text.trim();
        if name.is_empty() {
            self.studio.animation.rename = Some(rename);
            return Err(
                "Informe o nome da animação ou pressione Escape para cancelar a renomeação.".into(),
            );
        }
        if let Some(clip) = self
            .scene_mut()
            .entities
            .iter_mut()
            .flat_map(|e| &mut e.clips)
            .find(|c| c.id == rename.id)
        {
            clip.name = name.into();
        }
        Ok(())
    }
    fn chosen_animation(&self) -> Option<&Clip> {
        self.studio
            .owner
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .and_then(|entity| {
                entity
                    .clips
                    .iter()
                    .find(|clip| Some(&clip.id) == self.studio.animation.selected.as_ref())
            })
    }
    pub fn animation_preview(&self) -> Scene {
        if self.spatial.base_pose {
            return self.scene().clone();
        }
        preview_scene(
            self.scene(),
            self.chosen_animation(),
            &self.studio.animation,
        )
    }
    pub fn animation_draft_transform(&self, id: &str) -> Option<Transform> {
        self.animation_preview()
            .entity(id)
            .map(|entity| entity.transform.clone())
    }
    pub fn set_animation_draft_transform(&mut self, id: &str, transform: Transform) {
        if !transform.finite() || self.scene().entity(id).is_none() {
            return;
        }
        if self.studio.animation.drafts.is_empty() {
            self.studio.animation.draft_time = Some(self.studio.animation.time);
        }
        if self
            .studio
            .animation
            .draft_time
            .is_some_and(|time| (time - self.studio.animation.time).abs() > EPSILON)
        {
            self.studio.animation.message =
                "Retorne ao tempo da pose provisória antes de editá-la.".into();
            return;
        }
        self.studio.animation.drafts.insert(id.into(), transform);
        self.studio.animation.selection = KeySelection::default();
        self.studio.animation.preview = true;
        self.studio.playing = false;
    }
    pub fn open_animation_for(&mut self, id: &str) {
        self.studio.animation.manual_model = None;
        if self.studio.animation.drafts.is_empty() {
            self.studio.owner = automatic_model(self.scene(), Some(id));
        }
        self.studio.playing = false;
    }
    /// Lets go of a drag of keys or of a handle still held, putting the keys back where the
    /// drag found them, as Esc and Ctrl+Z do. Answers whether there was one.
    pub(crate) fn cancel_timeline_gesture(&mut self) -> bool {
        let state = &mut self.studio.animation;
        match state.gesture.take() {
            Some(
                timeline::Gesture::Move {
                    start, selection, ..
                }
                | timeline::Gesture::Stretch {
                    start, selection, ..
                },
            ) => {
                state.selection = selection;
                state.message.clear();
                state.gesture_message.clear();
                self.store_animation(start);
                true
            }
            other => {
                state.gesture = other;
                false
            }
        }
    }
    /// Where the viewport of the Animação tab was drawn: a press there takes the keyboard from
    /// the timeline.
    pub(crate) fn note_animation_viewport(&mut self, rect: Rect) {
        self.studio.animation.viewport_rect = Some(rect);
    }
    fn sync_animation_model(&mut self) {
        let keep_model = self.chosen_animation().is_some()
            && self.studio.owner.as_deref().is_some_and(|owner| {
                self.selected
                    .as_ref()
                    .is_some_and(|selected| self.scene().descendants(owner).contains(selected))
            });
        let automatic = if keep_model {
            self.studio.owner.clone()
        } else {
            automatic_model(self.scene(), self.selected.as_deref())
        };
        // A piece chosen in the hierarchy keeps only its own selected keys (a plain click on a
        // key chooses that key's piece, so the key stays).
        let state = &mut self.studio.animation;
        selection::follow_hierarchy(
            &mut state.selection,
            &mut state.seen_piece,
            self.selected.as_ref(),
        );
        let wanted = self
            .studio
            .animation
            .manual_model
            .clone()
            .filter(|id| self.scene().entity(id).is_some())
            .or(automatic);
        if wanted != self.studio.owner && wanted.is_some() {
            if !self.studio.animation.drafts.is_empty() {
                self.studio.animation.message =
                    "Grave ou descarte a pose provisória antes de trocar o modelo.".into();
            } else {
                self.studio.owner = wanted;
                self.studio.animation.selected = None;
                self.studio.animation.selection = KeySelection::default();
                self.studio.animation.time = 0.0;
                self.studio.playing = false;
            }
        }
        let selected = self.studio.animation.selected.clone();
        let choices = self
            .studio
            .owner
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .map(|entity| entity.clips.as_slice())
            .unwrap_or_default();
        if selected
            .as_ref()
            .is_none_or(|id| !choices.iter().any(|clip| &clip.id == id))
        {
            self.studio.animation.selected = choices.first().map(|clip| clip.id.clone());
            self.studio.animation.selection = KeySelection::default();
        }
    }
    /// The selection and the view follow the clip: what it lost (an undo, an agent's edit)
    /// lets go, and another clip starts fitted with nothing selected.
    fn keep_animation_view(&mut self) {
        let Some(clip) = self.chosen_animation() else {
            return;
        };
        let id = clip.id.clone();
        let mut selection = self.studio.animation.selection.clone();
        selection.prune(clip);
        let state = &mut self.studio.animation;
        if state.view_clip.as_ref() != Some(&id) {
            state.view_clip = Some(id);
            state.view = view::TimelineView::default();
            state.gesture = None;
            state.gesture_message.clear();
            state.menu_at = None;
            selection = KeySelection::default();
        }
        state.selection = selection;
    }
    /// A press on the timeline gives it the keyboard; one on the view or the hierarchy takes it
    /// back. A press in a menu or a popup changes nothing.
    fn follow_timeline_focus(&mut self, ctx: &egui::Context) {
        if self.hierarchy_ui.focus {
            self.studio.animation.focus = false;
        }
        let press = ctx.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        let Some(at) = press else {
            return;
        };
        if ctx
            .layer_id_at(at)
            .is_some_and(|layer| layer.order != egui::Order::Background)
        {
            return;
        }
        let state = &mut self.studio.animation;
        if state.timeline_rect.is_some_and(|rect| rect.contains(at)) {
            state.focus = true;
            self.hierarchy_ui.focus = false;
        } else if state.viewport_rect.is_some_and(|rect| rect.contains(at)) {
            state.focus = false;
        }
    }
    /// What was asked this frame, each one a step of the undo of its own.
    fn run_animation_queue(&mut self) {
        for op in std::mem::take(&mut self.studio.animation.queued) {
            self.run_key_op(op);
        }
    }
    fn choose_animation(&mut self, id: &str) {
        self.hierarchy_ui.focus = false;
        if self.studio.animation.selected.as_deref() == Some(id) {
            return;
        }
        if !self.studio.animation.drafts.is_empty() {
            self.studio.animation.message =
                "Grave ou descarte a pose provisória antes de trocar a animação.".into();
            return;
        }
        self.studio.animation.selected = Some(id.into());
        self.studio.animation.time = 0.0;
        self.studio.animation.preview = true;
        self.studio.playing = false;
        self.studio.animation.selection = KeySelection::default();
    }
    /// Creates an animation for the current model and opens its name for editing.
    fn new_animation(&mut self) {
        let Some(model) = self.studio.owner.clone() else {
            return;
        };
        if !self.studio.animation.drafts.is_empty() {
            self.studio.animation.message =
                "Grave ou descarte a pose provisória antes de criar outra animação.".into();
            return;
        }
        let clips = self
            .scene()
            .entity(&model)
            .map(|entity| entity.clips.clone())
            .unwrap_or_default();
        let clip = Clip::new(unique_name(&clips, "Nova animação"));
        let id = clip.id.clone();
        let name = clip.name.clone();
        if let Some(entity) = self.scene_mut().entity_mut(&model) {
            entity.clips.push(clip);
        }
        self.choose_animation(&id);
        self.studio.animation.rename = Some(Rename {
            id,
            text: name,
            focus: true,
        });
    }
    fn duplicate_chosen_animation(&mut self, id: &str) {
        let Some(model) = self.studio.owner.clone() else {
            return;
        };
        let clips = self
            .scene()
            .entity(&model)
            .map(|entity| entity.clips.clone())
            .unwrap_or_default();
        if let Some(copy) = duplicate_animation(&clips, id) {
            let id = copy.id.clone();
            if let Some(entity) = self.scene_mut().entity_mut(&model) {
                entity.clips.push(copy);
            }
            self.choose_animation(&id);
        }
    }
    /// Rename, duplicate and delete, shared by the selector menu and its context menu.
    fn animation_actions(&mut self, ui: &mut egui::Ui, id: &str, name: &str) {
        if widgets::menu_item(ui, "Renomear", "F2").clicked() {
            self.studio.animation.rename = Some(Rename {
                id: id.into(),
                text: name.into(),
                focus: true,
            });
            ui.close();
        }
        if ui
            .add_enabled(
                self.studio.animation.drafts.is_empty(),
                egui::Button::new("Duplicar animação"),
            )
            .on_disabled_hover_text("Grave ou descarte a pose provisória antes de duplicar.")
            .clicked()
        {
            self.duplicate_chosen_animation(id);
            ui.close();
        }
        if ui
            .button(egui::RichText::new("Excluir animação").color(theme::ERROR))
            .clicked()
        {
            self.delete_selected_animation(id);
            ui.close();
        }
    }
    /// Animation being edited: choose another one or create, rename, duplicate or delete.
    fn animation_clip_selector(&mut self, ui: &mut egui::Ui, width: f32) {
        let Some(model) = self.studio.owner.clone() else {
            return;
        };
        let clips = self
            .scene()
            .entity(&model)
            .map(|entity| entity.clips.clone())
            .unwrap_or_default();
        let current = self
            .chosen_animation()
            .map(|clip| (clip.id.clone(), clip.name.clone()));
        let label = current
            .as_ref()
            .map_or("Sem animação", |(_, name)| name.as_str())
            .to_owned();
        let mut chosen = None;
        let mut create = false;
        let response = egui::ComboBox::from_id_salt("animation_clip")
            .width(widgets::combo_inner_width(ui, width))
            // Room for the clips and every action, without a scroll bar in the list.
            .height(480.)
            .selected_text(egui::RichText::new(&label).font(theme::medium(13.)))
            .truncate()
            .show_ui(ui, |ui| {
                widgets::menu_label(ui, "Animações do modelo");
                for clip in &clips {
                    let selected = current.as_ref().is_some_and(|(id, _)| id == &clip.id);
                    let item = egui::Button::selectable(selected, clip.name.as_str())
                        .shortcut_text(format!("{:.2} s", clip.duration));
                    if ui.add(item).clicked() {
                        chosen = Some(clip.id.clone());
                    }
                }
                ui.separator();
                if ui.button("+ Nova animação").clicked() {
                    create = true;
                }
                if let Some((id, name)) = &current {
                    self.animation_actions(ui, id, name);
                }
            })
            .response
            .on_hover_text("Animação em edição: troque, crie, renomeie, duplique ou exclua.");
        icons::register_qa(ui, "Animação em edição", response.rect);
        if let Some((id, name)) = &current {
            // `Response::context_menu` shares the combo's popup id and would close the
            // list on every left click: the right-click menu needs an id of its own.
            egui::Popup::context_menu(&response)
                .id(response.id.with("clip_actions"))
                .show(|ui| self.animation_actions(ui, id, name));
        }
        if let Some(id) = chosen {
            self.choose_animation(&id);
        }
        if icons::small(ui, Icon::Plus, "+ Nova animação", 26.)
            .on_hover_text("Nova animação deste modelo.")
            .clicked()
            || create
        {
            self.new_animation();
        }
        if let Some((id, name)) = current
            && !self.hierarchy_ui.focus
            && !text_input_active(ui.ctx())
            && ui.input(|input| input.key_pressed(egui::Key::F2))
        {
            self.studio.animation.rename = Some(Rename {
                id,
                text: name,
                focus: true,
            });
        }
    }
    /// Shown in the timeline area while the model has no animation yet.
    fn animation_empty(&mut self, ui: &mut egui::Ui) {
        let area = ui.available_rect_before_wrap();
        if self.studio.owner.is_none() {
            widgets::empty_state(
                ui,
                area,
                Icon::Clip,
                "Nenhum modelo escolhido",
                "Selecione uma raiz, grupo ou peça para começar.",
                |_| {},
            );
            return;
        }
        widgets::empty_state(
            ui,
            area,
            Icon::Clip,
            "Este modelo ainda não tem animações",
            "Crie uma animação e grave a primeira pose com + Quadro-chave.",
            |ui| {
                if ui
                    .add_sized(
                        [180., 28.],
                        egui::Button::new(
                            egui::RichText::new("+ Nova animação").color(Color32::WHITE),
                        )
                        .fill(theme::ACCENT),
                    )
                    .clicked()
                {
                    self.new_animation();
                }
            },
        );
    }
    fn delete_selected_animation(&mut self, id: &str) {
        if !self.studio.animation.drafts.is_empty() {
            self.studio.animation.message =
                "Grave ou descarte a pose provisória antes de excluir a animação.".into();
            return;
        }
        let Some(model) = self.studio.owner.clone() else {
            return;
        };
        let scene = self.scene_id.clone();
        match remove_animation(&mut self.state.project, &scene, &model, id) {
            Ok(()) => {
                self.studio.animation.selected = None;
                self.studio.animation.selection = KeySelection::default();
                self.studio.animation.preview = false;
                self.studio.playing = false;
            }
            Err(references) => {
                self.studio.animation.references = references;
            }
        }
    }
    /// State of the animation preview for the viewport status line.
    pub(crate) fn animation_status(&self) -> (egui::Color32, String, String) {
        let Some(clip) = self.chosen_animation() else {
            return (
                theme::TEXT_MUTED,
                "Sem animação".into(),
                "crie uma animação na linha do tempo".into(),
            );
        };
        if !self.studio.animation.preview {
            return (
                theme::TEXT_MUTED,
                "Mostrando a pose-base".into(),
                "a animação fica oculta até desligar Pose-base".into(),
            );
        }
        if !self.studio.animation.drafts.is_empty() {
            let time = self
                .studio
                .animation
                .draft_time
                .map_or_else(String::new, |t| format!(" em {t:.2} s"));
            return (
                theme::HIGHLIGHT,
                format!("Pose provisória{time}"),
                "grave ou descarte na linha do tempo".into(),
            );
        }
        if self.studio.playing {
            return (
                theme::SUCCESS,
                "Reproduzindo".into(),
                "Espaço ou clique na linha do tempo para pausar".into(),
            );
        }
        // A drag of keys refused where the pointer is: the keys wait at their last good place.
        let message = &self.studio.animation.gesture_message;
        match &self.studio.animation.gesture {
            Some(timeline::Gesture::Move { .. }) if !message.is_empty() => {
                return (theme::WARNING, "Movendo quadros".into(), message.clone());
            }
            Some(timeline::Gesture::Stretch { .. }) if !message.is_empty() => {
                return (theme::WARNING, "Esticando quadros".into(), message.clone());
            }
            _ => {}
        }
        let piece = self
            .selected
            .as_deref()
            .and_then(|id| self.scene().entity(id));
        let live = |recording: bool| {
            let entity = piece.filter(|_| self.mirror_live())?;
            let partner = self.live_partner_seen(&entity.id);
            mirror_live::status(recording, &entity.name, partner.as_deref())
        };
        if self.recording() {
            if let Some((title, hint)) = live(true) {
                return (theme::RECORD, title, hint);
            }
            let title = piece.map_or_else(
                || "Gravando ao mover".to_owned(),
                |entity| format!("Gravando ao mover · {}", entity.name),
            );
            return (theme::RECORD, title, "o quadro vai para o cursor".into());
        }
        let ctx = self.egui_context();
        let now = ctx.input(|i| i.time);
        if let Some((note, until)) = &self.studio.animation.flash
            && now < *until
        {
            // The editor repaints on input only: one more frame when the note is due to go.
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
            return (theme::SUCCESS, note.clone(), String::new());
        }
        match piece {
            Some(entity) => {
                let long_turn = keys_menu::long_turn_warning(clip, self.scene(), &entity.id);
                if let Some((title, hint)) = live(false) {
                    return (theme::ACCENT_BRIGHT, title, long_turn.unwrap_or(hint));
                }
                let hint = long_turn
                    .unwrap_or_else(|| "mova ou gire a peça para criar uma pose provisória".into());
                (
                    theme::ACCENT_BRIGHT,
                    format!("Peça {} pronta para posar", entity.name),
                    hint,
                )
            }
            None => (
                theme::TEXT_MUTED,
                "Nenhuma peça selecionada".into(),
                "escolha uma peça na hierarquia ou na linha do tempo".into(),
            ),
        }
    }
    /// Switches the view between the animated pose and the model's original pose.
    pub(crate) fn pose_base_toggle(&mut self, ui: &mut egui::Ui) {
        let available = self.chosen_animation().is_some();
        let showing = available && !self.studio.animation.preview;
        let response = ui
            .add_enabled_ui(available && self.studio.animation.drafts.is_empty(), |ui| {
                crate::icons::button(
                    ui,
                    crate::icons::Icon::Person,
                    "Pose-base",
                    "Mostra a pose original do modelo, sem a animação. Grave ou descarte a pose provisória primeiro.",
                    showing,
                    true,
                )
            })
            .inner;
        if response.clicked() {
            self.studio.animation.preview = showing;
            self.studio.playing = false;
        }
    }
    /// Model context lives in the first Studio row: whose animations are edited.
    pub(super) fn animation_context_controls(&mut self, ui: &mut egui::Ui, _compact: bool) {
        if !self.spatial.base_pose {
            self.sync_animation_model();
        }
        if ui.available_width() >= 160. {
            ui.label(
                egui::RichText::new("Modelo")
                    .size(12.5)
                    .color(theme::TEXT_MUTED),
            );
        }
        let current = self
            .studio
            .owner
            .as_deref()
            .and_then(|id| self.scene().entity(id))
            .map(|entity| entity.name.clone())
            .unwrap_or_else(|| "Selecione uma peça".into());
        // Only the isolated object and its parts can own the animations edited here.
        let candidates: Vec<_> = self
            .studio_subtree()
            .iter()
            .filter_map(|id| self.scene().entity(id))
            .map(|entity| (entity.id.clone(), entity.name.clone()))
            .collect();
        let mut selected = self.studio.animation.manual_model.clone();
        let options = |ui: &mut egui::Ui, selected: &mut Option<Id>| {
            ui.selectable_value(selected, None, "Automático pela seleção");
            ui.separator();
            for (id, name) in &candidates {
                ui.selectable_value(selected, Some(id.clone()), name);
            }
        };
        if ui.available_width() >= 100. {
            let width = (ui.available_width() - 8.).clamp(90., 220.);
            let response = egui::ComboBox::from_id_salt("animation_model")
                .width(widgets::combo_inner_width(ui, width))
                .selected_text(&current)
                .truncate()
                .show_ui(ui, |ui| options(ui, &mut selected))
                .response
                .on_hover_text("Modelo animável: a raiz, grupo ou peça dona das animações.");
            icons::register_qa(ui, "Modelo", response.rect);
        } else {
            icons::menu_button(
                ui,
                Icon::Person,
                "Modelo",
                &format!("Modelo animável: {current}."),
                false,
                |ui| options(ui, &mut selected),
            );
        }
        if selected != self.studio.animation.manual_model {
            if self.studio.animation.drafts.is_empty() {
                self.studio.animation.manual_model = selected;
                self.sync_animation_model();
            } else {
                self.studio.animation.message =
                    "Grave ou descarte a pose provisória antes de trocar o modelo.".into();
            }
        }
    }
    pub(super) fn animation_ui(&mut self, ui: &mut egui::Ui, dt: f32, compact: bool) {
        if self.spatial.base_pose {
            self.viewport(ui, false);
            return;
        }
        let ctx = ui.ctx().clone();
        // What the Properties asked this frame, before the timeline takes its copy of the clip.
        self.run_animation_queue();
        self.follow_timeline_focus(&ctx);
        self.end_record_gesture(&ctx);
        self.refresh_live_pairing();
        if self.studio.animation.drafts.is_empty() {
            self.studio.animation.draft_time = None;
        } else if let Some(time) = self.studio.animation.draft_time {
            self.studio.animation.time = time;
        }
        self.sync_animation_model();
        self.keep_animation_view();
        let warning = self.studio.animation.message.clone();
        if self.studio.animation_warning.as_deref() != Some(warning.as_str()) {
            self.studio.animation_warning = Some(warning.clone());
            if !warning.is_empty() {
                self.warn(warning);
            }
        }
        let mut clip = self.chosen_animation().cloned();
        let old_clip = clip.clone();
        if let Some(clip) = &clip
            && self.studio.playing
            && self.studio.animation.drafts.is_empty()
        {
            self.studio.animation.time += dt.clamp(0.0, 0.1);
            if self.studio.animation.time >= clip.duration {
                if clip.looping {
                    self.studio.animation.time %= clip.duration;
                } else {
                    self.studio.animation.time = clip.duration;
                    self.studio.playing = false;
                }
            }
            if let Some(lanes) = self.studio.animation.lanes {
                let time = self.studio.animation.time;
                self.studio
                    .animation
                    .view
                    .follow(time, lanes, clip.duration);
            }
        }
        // Keep space for the viewport tools and a useful drawing area.
        let timeline_max = if Self::compact_layout(ui.ctx()) {
            (ui.available_height() * 0.5).clamp(120., 200.)
        } else if compact {
            (ui.available_height() * 0.5)
                .max(180.0)
                .min((ui.available_height() - 155.0).max(140.0))
        } else {
            600.0
        };
        let panel = egui::TopBottomPanel::bottom(if compact {
            "animation_timeline_compact"
        } else {
            "animation_timeline"
        })
        .frame(
            egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin {
                left: 8,
                right: 8,
                top: 0,
                bottom: 4,
            }),
        )
        .resizable(true)
        .default_height(if compact { timeline_max } else { 300.0 })
        .height_range(150.0_f32.min(timeline_max)..=timeline_max)
        .show_inside(ui, |ui| {
            // egui keeps the height of the panel's content: fill the panel so a short
            // tab, such as the empty state, never shrinks the timeline for later.
            ui.set_min_height(ui.available_height());
            self.animation_bottom_tabs(ui);
            match (self.studio.animation.bottom, clip.as_mut()) {
                (Some(DockTab::Console), _) => self.console_body(ui),
                (Some(DockTab::Notices), _) => self.notices_body(ui),
                (_, Some(clip)) => {
                    self.animation_toolbar(ui, clip);
                    self.animation_draft_banner(ui, clip);
                    self.animation_timeline(ui, clip);
                }
                (_, None) => self.animation_empty(ui),
            }
        });
        self.studio.animation.timeline_rect = Some(panel.response.rect);
        if let Some(clip) = &mut clip
            && !ui.input(|input| input.pointer.primary_down())
        {
            for track in &mut clip.tracks {
                track.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
            }
        }
        if !self.studio.animation.drafts.is_empty()
            && let Some(time) = self.studio.animation.draft_time
            && (time - self.studio.animation.time).abs() > EPSILON
        {
            self.studio.animation.time = time;
            self.studio.animation.message =
                "Grave ou descarte as poses alteradas antes de mudar o cursor.".into();
        }
        if let Some(clip) = clip
            && Some(&clip) != old_clip.as_ref()
        {
            self.store_animation(clip);
        }
        // What the timeline asked, now that its copy of the clip is back in the document.
        self.run_animation_queue();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| self.viewport(ui, false));
        self.animation_reference_dialog(&ctx);
        self.animation_speed_dialog(&ctx);
    }
    /// Writes an edited copy of the chosen animation back to its model. One that plays on start
    /// turns the model's other animations off, in the same step of the undo.
    fn store_animation(&mut self, clip: Clip) {
        if let Some(owner) = self.studio.owner.clone()
            && let Some(entity) = self.scene_mut().entity_mut(&owner)
            && let Some(index) = entity.clips.iter().position(|old| old.id == clip.id)
        {
            let starts = clip.play_on_start.then(|| clip.id.clone());
            entity.clips[index] = clip;
            if let Some(id) = starts {
                play_only_on_start(&mut entity.clips, &id);
            }
        }
    }
    /// Timeline, Console and notices share the bottom of the Animation; the zoom of the
    /// timeline sits at the right end of its tabs.
    fn animation_bottom_tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.set_height(theme::PANEL_HEADER_HEIGHT);
            let items = [
                (None, "Linha do tempo", None),
                (Some(DockTab::Console), "Console", None),
                (
                    Some(DockTab::Notices),
                    "Avisos",
                    Some(self.unread_notices()),
                ),
            ];
            if let Some(tab) = widgets::tabs(ui, Some(self.studio.animation.bottom), &items) {
                self.studio.animation.bottom = tab;
            }
            let duration = self.chosen_animation().map(|clip| clip.duration);
            if self.studio.animation.bottom.is_none()
                && let (Some(duration), Some(lanes)) = (duration, self.studio.animation.lanes)
            {
                // Beside the tabs, never over them: without room for the three buttons only
                // Ajustar stays (Ctrl+wheel zooms too), and then none.
                let room = ui.available_width();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    let view = &mut self.studio.animation.view;
                    if room < 26. {
                        return;
                    }
                    if icons::small(ui, Icon::FitWidth, "Ajustar", 26.)
                        .on_hover_text("Ajustar: a animação inteira na linha do tempo.")
                        .clicked()
                    {
                        *view = view::TimelineView::default();
                    }
                    if room < 3. * 26. + 2. * 2. {
                        return;
                    }
                    if icons::small(ui, Icon::ZoomIn, "Aproximar", 26.)
                        .on_hover_text("Aproximar (Ctrl+roda sobre a linha do tempo).")
                        .clicked()
                    {
                        view.zoom_middle(view::ZOOM_STEP, lanes, duration);
                    }
                    if icons::small(ui, Icon::ZoomOut, "Afastar", 26.)
                        .on_hover_text("Afastar (Ctrl+roda sobre a linha do tempo).")
                        .clicked()
                    {
                        view.zoom_middle(1. / view::ZOOM_STEP, lanes, duration);
                    }
                });
            }
        });
        ui.painter().hline(
            ui.max_rect().x_range(),
            ui.min_rect().bottom(),
            egui::Stroke::new(1., theme::BORDER),
        );
        ui.add_space(2.);
    }
    fn animation_toolbar(&mut self, ui: &mut egui::Ui, clip: &mut Clip) {
        let owner = self.studio.owner.clone().unwrap_or_default();
        let scope = self.scene().descendants(&owner);
        let state = &self.studio.animation;
        let model = toolbar::Model {
            playing: self.studio.playing,
            drafts: !state.drafts.is_empty(),
            duration: clip.duration,
            piece: self.selected.as_ref().is_some_and(|id| scope.contains(id)),
            record: self.record_on_move(),
            mirror: self.mirror_live(),
            copied_keys: state.copied.as_ref().is_some_and(|c| !c.tracks.is_empty()),
            copied_events: state.copied.as_ref().is_some_and(|c| !c.events.is_empty()),
            copied_pose: state.copied_pose.is_some(),
            long_turns: !oxy_core::studio::keys::long_turn_targets(clip, self.scene(), &owner)
                .is_empty(),
        };
        let mut time = state.time;
        let actions = toolbar::toolbar(ui, &model, &mut time, |ui, width| {
            self.animation_clip_selector(ui, width)
        });
        for action in actions {
            match action {
                toolbar::Action::Op(op) => self.studio.animation.queued.push(op),
                toolbar::Action::Start => {
                    self.studio.playing = false;
                    self.studio.animation.time = 0.0;
                    self.studio.animation.preview = true;
                }
                toolbar::Action::TogglePlay => self.toggle_animation_playback(clip.duration),
                toolbar::Action::Cursor => {
                    self.studio.animation.time = time;
                    self.studio.playing = false;
                    self.studio.animation.preview = true;
                }
                toolbar::Action::ToggleRecord => {
                    if self.studio.animation.drafts.is_empty() {
                        let on = !self.record_on_move();
                        self.set_record_on_move(on);
                    } else {
                        self.studio.animation.message = DRAFTS.into();
                    }
                }
                toolbar::Action::ToggleMirror => {
                    let on = !self.mirror_live();
                    self.set_mirror_live(on);
                }
            }
        }
    }
    fn toggle_animation_playback(&mut self, duration: f32) {
        self.studio.playing = !self.studio.playing;
        self.studio.animation.preview = true;
        if self.studio.animation.time >= duration {
            self.studio.animation.time = 0.0;
        }
    }
    /// Pending poses are visible, with their two ways out.
    fn animation_draft_banner(&mut self, ui: &mut egui::Ui, clip: &mut Clip) {
        if self.studio.animation.drafts.is_empty() {
            return;
        }
        let scope = self
            .studio
            .owner
            .as_deref()
            .map(|id| self.scene().descendants(id))
            .unwrap_or_default();
        let mut pieces: Vec<&Id> = self.studio.animation.drafts.keys().collect();
        // A piece and the partner Espelhar ao vivo gave its pose are named, the piece first.
        let pair = match pieces.as_slice() {
            [a, b] => self
                .studio
                .owner
                .as_deref()
                .filter(|_| self.mirror_live())
                .and_then(|owner| self.studio.animation.pairing.last(owner))
                .is_some_and(|pairing| pairing.partner(a) == b.as_str()),
            _ => false,
        };
        if pair && self.selected.as_ref() == Some(pieces[1]) {
            pieces.swap(0, 1);
        }
        let names: Vec<_> = pieces
            .iter()
            .filter_map(|id| self.scene().entity(id).map(|entity| entity.name.clone()))
            .collect();
        let who = match names.as_slice() {
            [one] => one.clone(),
            [a, b] if pair => format!("{a} e {b}"),
            many => format!("{} peças", many.len()),
        };
        let time = self
            .studio
            .animation
            .draft_time
            .unwrap_or(self.studio.animation.time);
        let text = format!(
            "Pose provisória em {who}, {time:.2} s. Grave para guardar ou descarte para voltar."
        );
        ui.add_space(4.);
        widgets::banner(ui, &text, |ui| {
            if ui
                .add(
                    egui::Button::new(
                        egui::RichText::new("Gravar poses alteradas")
                            .color(Color32::from_rgb(240, 212, 154)),
                    )
                    .fill(Color32::from_rgb(58, 46, 26)),
                )
                .on_hover_text("Grava todas as peças e grupos alterados no tempo da pose provisória, em uma operação de desfazer.")
                .clicked()
                && let Err(e) = record_drafts(&mut self.studio.animation, clip, &scope)
            {
                self.studio.animation.message = e;
            }
            if ui.button("Descartar").clicked() {
                self.studio.animation.drafts.clear();
                self.studio.animation.draft_time = None;
                self.studio.animation.message.clear();
            }
        });
        ui.add_space(2.);
    }
    fn animation_reference_dialog(&mut self, ctx: &egui::Context) {
        if self.studio.animation.references.is_empty() {
            return;
        }
        let mut close = false;
        let response = egui::Modal::new("animation_references".into()).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.).clamp(160., 520.));
            close = widgets::dialog_header(ui, "Animação em uso");
            widgets::hint(
                ui,
                "A exclusão foi bloqueada para preservar os comportamentos abaixo. Escolha \
                 outra animação nesses nós antes de excluir.",
            );
            ui.add_space(4.);
            egui::ScrollArea::vertical()
                .max_height(280.)
                .show(ui, |ui| {
                    for reference in &self.studio.animation.references {
                        // "Cena X › Objeto › Ação", as listed by animation_references.
                        let parts: Vec<_> = reference.split(" › ").collect();
                        let (object, detail) = match parts.as_slice() {
                            [scope, object, action] => (*object, format!("{scope} · {action}")),
                            _ => (reference.as_str(), String::new()),
                        };
                        widgets::reference_row(ui, crate::icons::Icon::Logic, object, &detail);
                    }
                });
            widgets::dialog_footer(ui, |ui| {
                close |= widgets::primary_button(ui, "Entendi", true).clicked();
            });
        });
        if close || response.should_close() {
            self.studio.animation.references.clear();
        }
    }
}

fn hierarchy_depth(scene: &Scene, root: &str, target: &str) -> usize {
    let mut depth = 0;
    let mut current = target;
    while current != root && depth < scene.entities.len() {
        let Some(parent) = scene
            .entity(current)
            .and_then(|entity| entity.parent.as_deref())
        else {
            break;
        };
        current = parent;
        depth += 1;
    }
    depth
}
/// Indent of a track by depth, bounded so the name keeps room in a narrow column.
fn track_indent(depth: usize, width: f32) -> f32 {
    (depth as f32 * 14.0).min((width - 100.0).clamp(14.0, 56.0))
}
/// Whether to toggle playback, the frames to step and the time to jump to, from this frame's keys.
fn timeline_keys(input: &mut egui::InputState, duration: f32) -> (bool, f32, Option<f32>) {
    // Alt with the keypad and NumLock off arrives as these very keys.
    if input.modifiers.alt {
        return (false, 0., None);
    }
    // Held down, Space would repeat and leave playback decided by parity. The arrows may repeat.
    let first_press = widgets::pressed_once(input, egui::Key::Space);
    let mut key = |modifiers, key| input.consume_key(modifiers, key);
    let (none, shift) = (egui::Modifiers::NONE, egui::Modifiers::SHIFT);
    let play = key(none, egui::Key::Space) && first_press;
    // Shift first: egui lets a pattern without it match a press with it.
    let step = if key(shift, egui::Key::ArrowLeft) {
        -10.
    } else if key(shift, egui::Key::ArrowRight) {
        10.
    } else if key(none, egui::Key::ArrowLeft) {
        -1.
    } else if key(none, egui::Key::ArrowRight) {
        1.
    } else {
        0.
    };
    let jump = if key(none, egui::Key::Home) {
        Some(0.0)
    } else if key(none, egui::Key::End) {
        Some(duration)
    } else {
        None
    };
    (play, step, jump)
}
/// Some frames away from `time`, on the same grid of frames as a click on the timeline.
fn stepped_time(time: f32, frames: f32, duration: f32) -> f32 {
    let fps = oxy_core::animation::FRAMES_PER_SECOND;
    (((time * fps).round() + frames) / fps).clamp(0.0, duration)
}

#[cfg(test)]
mod tests {
    fn keys(key: egui::Key, modifiers: egui::Modifiers, held: bool) -> (bool, f32, Option<f32>) {
        let ctx = egui::Context::default();
        let mut result = None;
        // egui itself tells a repeat, by the key being down already.
        for _ in 0..=u32::from(held) {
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
            let _ = ctx.run(input, |ctx| {
                result = Some(ctx.input_mut(|input| super::timeline_keys(input, 1.0)));
            });
        }
        result.unwrap()
    }

    #[test]
    fn the_arrows_step_one_frame_and_ten_with_shift_also_held_down() {
        use egui::{Key, Modifiers};
        assert_eq!(keys(Key::ArrowRight, Modifiers::NONE, false).1, 1.);
        assert_eq!(keys(Key::ArrowLeft, Modifiers::NONE, false).1, -1.);
        assert_eq!(keys(Key::ArrowRight, Modifiers::SHIFT, false).1, 10.);
        assert_eq!(keys(Key::ArrowLeft, Modifiers::SHIFT, false).1, -10.);
        assert_eq!(keys(Key::ArrowRight, Modifiers::SHIFT, true).1, 10.);
    }

    #[test]
    fn space_toggles_once_however_long_it_is_held() {
        use egui::{Key, Modifiers};
        assert!(keys(Key::Space, Modifiers::NONE, false).0);
        assert!(!keys(Key::Space, Modifiers::NONE, true).0);
    }

    #[test]
    fn alt_leaves_the_timeline_keys_to_the_views() {
        use egui::{Key, Modifiers};
        let nothing = (false, 0., None);
        for key in [
            Key::End,
            Key::Home,
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::Space,
        ] {
            assert_eq!(keys(key, Modifiers::ALT, false), nothing, "{key:?}");
        }
        assert_eq!(keys(Key::End, Modifiers::NONE, false).2, Some(1.));
        assert_eq!(keys(Key::Home, Modifiers::NONE, false).2, Some(0.));
    }

    #[test]
    fn ctrl_and_the_arrows_are_left_to_the_keys_of_the_selection() {
        use egui::{Key, Modifiers};
        let ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        };
        assert_eq!(keys(Key::ArrowRight, ctrl, false), (false, 0., None));
        assert_eq!(
            keys(Key::ArrowLeft, ctrl | Modifiers::SHIFT, false),
            (false, 0., None)
        );
    }

    #[test]
    fn frame_steps_land_on_the_timeline_grid_and_stay_inside_the_clip() {
        assert!((stepped_time(0.0, 1.0, 1.0) - 1.0 / 60.0).abs() < 1e-6);
        assert!((stepped_time(1.0 / 60.0, 10.0, 1.0) - 11.0 / 60.0).abs() < 1e-6);
        // A cursor between two frames goes to the frame next to the nearest one.
        assert!((stepped_time(0.1234, 1.0, 1.0) - 8.0 / 60.0).abs() < 1e-6);
        assert_eq!(stepped_time(0.0, -1.0, 1.0), 0.0);
        assert_eq!(stepped_time(1.0, 10.0, 1.0), 1.0);
    }

    #[test]
    fn collective_drafts_are_time_bound_and_one_reversible_delta() {
        use super::*;
        use oxy_core::{edit_history::CommandHistory, texture_cache::TextureCache};
        let mut project = Project::new("Animação segura");
        let root = Entity::new("Grupo", None);
        let mut child = Entity::new("Peça", Some(Primitive::Rectangle));
        child.parent = Some(root.id.clone());
        let ids = vec![root.id.clone(), child.id.clone()];
        project.scenes[0].entities.extend([root, child]);
        let mut clip = Clip::new("Ataque");
        let id = clip.id.clone();
        project.scenes[0].entities[0].clips.push(clip.clone());
        let base = project.clone();
        let mut state = AnimationState {
            time: 0.5,
            draft_time: Some(0.5),
            ..Default::default()
        };
        for target in &ids {
            let mut t = Transform::default();
            t.rotation[2] = 0.75;
            state.drafts.insert(target.clone(), t);
        }
        state.time = 0.8;
        assert!(record_drafts(&mut state, &mut clip, &ids).is_err());
        assert!(clip.tracks.is_empty());
        assert_eq!(state.drafts.len(), 2);
        state.time = 0.5;
        let mut history = CommandHistory::new();
        let mut images = TextureCache::default();
        history.begin("Gravar poses", &project, &images);
        assert_eq!(record_drafts(&mut state, &mut clip, &ids).unwrap(), 2);
        assert!(state.drafts.is_empty());
        assert_eq!(clip.id, id);
        project.scenes[0].entities[0].clips[0] = clip;
        history.commit(&project, &mut images).unwrap();
        let recorded = project.clone();
        assert_eq!(history.undo_len(), 1);
        history.undo(&mut project, &mut images).unwrap();
        assert_eq!(project, base);
        history.redo(&mut project, &mut images).unwrap();
        assert_eq!(project, recorded);
    }
    use super::*;
    use glam::Vec3;
    use oxy_core::animation::{Interpolation, Keyframe};
    use oxy_core::graph::Node;

    #[test]
    fn recording_the_altered_poses_over_a_suave_key_keeps_it_suave() {
        let mut clip = Clip::new("Onda");
        for (time, x) in [(0., 0.), (0.5, 2.), (1., 0.)] {
            let mut transform = Transform::default();
            transform.position[0] = x;
            clip.insert_key(
                "braço",
                Keyframe {
                    time,
                    transform,
                    interpolation: Interpolation::Smooth,
                },
            );
        }
        for time in [0.5, 0.25] {
            let mut state = AnimationState {
                time,
                draft_time: Some(time),
                ..Default::default()
            };
            let mut pose = Transform::default();
            pose.position[0] = 3.;
            state.drafts.insert("braço".into(), pose);
            assert_eq!(
                record_drafts(&mut state, &mut clip, &["braço".to_owned()]),
                Ok(1)
            );
        }
        let keys = &clip.tracks[0].keyframes;
        assert_eq!(keys.len(), 4);
        assert!(
            keys.iter()
                .all(|k| k.interpolation == Interpolation::Smooth),
            "{keys:?}"
        );
        assert_eq!(keys[2].transform.position[0], 3.);
    }

    fn rig() -> (Scene, Id, Id, Id) {
        let mut scene = Scene::new("Oficina", SceneKind::ThreeD);
        let mut root = Entity::new("Modelo", None);
        root.clips.push(Clip::new("Ataque"));
        let mut joint = Entity::new("Articulação", None);
        joint.parent = Some(root.id.clone());
        let mut piece = Entity::new("Lâmina", Some(Primitive::Cube));
        piece.parent = Some(joint.id.clone());
        piece.transform.position = [0.0, 2.0, 0.0];
        let ids = (root.id.clone(), joint.id.clone(), piece.id.clone());
        scene.entities = vec![root, joint, piece];
        (scene, ids.0, ids.1, ids.2)
    }

    #[test]
    fn automatic_model_resolves_roots_groups_and_animated_ancestors_without_names() {
        let (scene, root, joint, piece) = rig();
        assert_eq!(automatic_model(&scene, Some(&root)), Some(root.clone()));
        assert_eq!(automatic_model(&scene, Some(&joint)), Some(joint));
        assert_eq!(automatic_model(&scene, Some(&piece)), Some(root));
        assert_eq!(automatic_model(&scene, Some("missing")), None);
    }

    #[test]
    fn referenced_animation_deletion_lists_scene_and_asset_uses_and_preserves_document() {
        let mut project = Project::new("Proteção de referências");
        let mut owner = Entity::new("Modelo animado", None);
        let clip = Clip::new("Ataque");
        let id = clip.id.clone();
        owner.clips.push(clip);
        let mut node = Node::new("action.animation", [0.0; 2]);
        node.params.insert("clip".into(), Value::Text(id.clone()));
        owner.graph.nodes.push(node);
        let owner_id = owner.id.clone();
        project.scenes[0].entities.push(owner.clone());
        let scene_id = project.scenes[0].id.clone();
        let mut next = Scene::new("Outra cena", SceneKind::TwoD);
        let mut other = Entity::new("Outra referência", None);
        other.graph = owner.graph.clone();
        next.entities.push(other);
        project.scenes.push(next);
        project.assets.push(Asset {
            id: new_id(),
            name: "Modelo guardado".into(),
            path: String::new(),
            kind: AssetKind::Model,
            model: Some(vec![owner]),
        });
        let before = project.clone();
        let errors = remove_animation(&mut project, &scene_id, &owner_id, &id).unwrap_err();
        assert_eq!(errors.len(), 3);
        assert!(errors.iter().any(|error| error.contains("Outra cena")));
        assert!(errors.iter().any(|error| error.contains("Modelo guardado")));
        assert_eq!(project, before);
        for scene in &mut project.scenes {
            for entity in &mut scene.entities {
                entity.graph.nodes.clear();
            }
        }
        project.assets[0].model.as_mut().unwrap()[0]
            .graph
            .nodes
            .clear();
        remove_animation(&mut project, &scene_id, &owner_id, &id).unwrap();
        assert!(
            project.scenes[0]
                .entity(&owner_id)
                .unwrap()
                .clips
                .is_empty()
        );
    }

    #[test]
    fn duplication_and_rename_keep_targets_events_and_original_references_stable() {
        let (mut scene, root, _, piece) = rig();
        let pose = scene.entity(&piece).unwrap().transform.clone();
        let original = &mut scene.entity_mut(&root).unwrap().clips[0];
        original.insert_key(
            &piece,
            Keyframe {
                time: 0.5,
                transform: pose,
                interpolation: Interpolation::Hold,
            },
        );
        original.events.push(oxy_core::animation::AnimationEvent {
            time: 0.5,
            name: "Impacto".into(),
        });
        let original = original.clone();
        let mut duplicate =
            duplicate_animation(std::slice::from_ref(&original), &original.id).unwrap();
        assert_ne!(duplicate.id, original.id);
        assert_eq!(duplicate.tracks, original.tracks);
        assert_eq!(duplicate.events, original.events);
        duplicate.name = "Novo nome legível".into();
        assert_eq!(duplicate.tracks[0].target, piece);
        assert_eq!(scene.entity(&root).unwrap().clips[0], original);
    }

    /// The switch in the Animação card, under Repetir: turning it on in one animation turns it
    /// off in the model's other ones, in one step of the undo.
    #[test]
    fn tocar_ao_iniciar_is_on_in_one_animation_at_a_time_in_one_step() {
        use crate::app::headless::Headless;
        let (scene, root, ..) = rig();
        let mut project = Project::new("Ao iniciar");
        project.start_scene = scene.id.clone();
        project.scenes = vec![scene];
        let model = project.scenes[0].entity_mut(&root).unwrap();
        model.clips.push(Clip::new("Parado"));
        model.clips[1].play_on_start = true;
        let mut app = Headless::new(project, Default::default(), None);
        app.editor.select(Some(root.clone()));
        app.editor.set_tab(crate::app::Tab::Studio);
        app.editor.studio.tab = crate::studio::StudioTab::Animation;
        let rest = |app: &mut Headless| {
            for _ in 0..3 {
                app.frame(Vec::new());
            }
        };
        let marks = |app: &Headless| -> Vec<bool> {
            let model = app.editor.scene().entity(&root).unwrap();
            model.clips.iter().map(|clip| clip.play_on_start).collect()
        };
        rest(&mut app);
        assert_eq!(app.editor.chosen_animation().unwrap().name, "Ataque");
        assert!(app.shows("Começa sozinha quando a cena abre."));
        let switch = app.control("Tocar ao iniciar").expect("the switch");
        assert!(switch.top() > app.control("Repetir").unwrap().bottom());
        let click = |app: &mut Headless| {
            app.frame(vec![egui::Event::PointerMoved(switch.center())]);
            app.frame(vec![app.button(switch.center(), true)]);
            app.frame(vec![app.button(switch.center(), false)]);
            rest(app);
        };
        let (before, _) = app.steps();
        click(&mut app);
        assert_eq!(marks(&app), [true, false]);
        assert_eq!(app.steps(), (before + 1, false));
        // Duplicar animação leaves the original as the one that plays.
        let clips = &app.editor.scene().entity(&root).unwrap().clips;
        let copy = duplicate_animation(clips, &clips[0].id).unwrap();
        assert!(!copy.play_on_start);
        app.key(
            egui::Key::Z,
            egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
        );
        assert_eq!(marks(&app), [false, true]);
        assert_eq!(app.steps(), (before, false));
        // On and off again leaves none.
        click(&mut app);
        click(&mut app);
        assert_eq!(marks(&app), [false, false]);
    }

    #[test]
    fn draft_group_pose_moves_descendants_and_recording_never_overwrites_model_base() {
        let (mut scene, root, joint, piece) = rig();
        let baseline = scene.clone();
        let mut state = AnimationState {
            preview: true,
            time: 0.5,
            ..Default::default()
        };
        let mut transform = scene.entity(&joint).unwrap().transform.clone();
        transform.rotation[2] = std::f32::consts::FRAC_PI_2;
        state.drafts.insert(joint.clone(), transform.clone());
        let mut clip = scene.entity(&root).unwrap().clips[0].clone();
        let preview = preview_scene(&scene, Some(&clip), &state);
        assert!(
            preview
                .world_matrix(&piece)
                .unwrap()
                .transform_point3(Vec3::ZERO)
                .abs_diff_eq(Vec3::new(-2.0, 0.0, 0.0), 1e-5)
        );
        assert_eq!(scene, baseline);
        clip.insert_key(
            &joint,
            Keyframe {
                time: state.time,
                transform: preview.entity(&joint).unwrap().transform.clone(),
                interpolation: Interpolation::Linear,
            },
        );
        state.drafts.clear();
        scene.entity_mut(&root).unwrap().clips[0] = clip.clone();
        let reopened: Scene =
            serde_json::from_str(&serde_json::to_string(&scene).unwrap()).unwrap();
        assert_eq!(
            reopened.entity(&joint).unwrap().transform,
            baseline.entity(&joint).unwrap().transform
        );
        assert_eq!(
            reopened.entity(&piece).unwrap().transform,
            baseline.entity(&piece).unwrap().transform
        );
        let recorded_preview = preview_scene(&reopened, Some(&clip), &state);
        assert!(
            recorded_preview
                .world_matrix(&piece)
                .unwrap()
                .transform_point3(Vec3::ZERO)
                .abs_diff_eq(Vec3::new(-2.0, 0.0, 0.0), 1e-5)
        );
        clip.validate(
            &reopened
                .entities
                .iter()
                .map(|entity| entity.id.as_str())
                .collect(),
        )
        .unwrap();
    }
}
