//! Fantasmas and Rastro: the pose at nearby instants as outlines, and the path the selected
//! piece travels. Both are worked out again only when what they show changes, never each frame.
use super::trail::{self, Trail};
use crate::{app::Editor, icons, theme};
use egui::Ui;
use oxy_core::{
    animation::{
        Clip,
        ghosts::{GhostSettings, PoseSampler, ghost_times},
    },
    document::{Id, Scene, Transform},
};
use oxy_render::Ghost;
use std::collections::BTreeMap;

/// The QA names of the toggles and of the popover's opener.
pub(crate) const GHOSTS: &str = "Fantasmas";
pub(crate) const GHOST_OPTIONS: &str = "Opções dos fantasmas";
pub(crate) const TRAIL: &str = "Rastro";

/// Fantasmas and Rastro, with what they last showed.
#[derive(Default)]
pub(crate) struct Onion {
    pub ghosts: bool,
    pub trail: bool,
    pub settings: GhostSettings,
    shown: Option<(OnionKey, Vec<Ghost>)>,
    path: Option<(OnionKey, Option<Trail>)>,
    /// How many times the ghosts were worked out, for the tests.
    pub(crate) computed: usize,
}

/// What the ghosts and the trail depend on: when it is the same, they are too.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OnionKey {
    clip: Clip,
    pieces: Vec<Id>,
    time: u32,
    drafts: BTreeMap<Id, Transform>,
    /// The pieces at rest, which a key-less piece and every parent show.
    rest: Vec<Transform>,
    settings: GhostSettings,
}

impl OnionKey {
    pub(crate) fn new(
        scene: &Scene,
        clip: &Clip,
        pieces: &[Id],
        time: f32,
        drafts: &BTreeMap<Id, Transform>,
        settings: GhostSettings,
    ) -> Self {
        Self {
            clip: clip.clone(),
            pieces: pieces.to_vec(),
            time: time.to_bits(),
            drafts: drafts.clone(),
            rest: scene.entities.iter().map(|e| e.transform.clone()).collect(),
            settings,
        }
    }
    /// The same key without the cursor, for what does not depend on it.
    fn without_time(mut self) -> Self {
        self.time = 0;
        self
    }
}

/// The pieces whose ghosts show: the selected ones and everything under them, or every piece of
/// `owner`; only those with something to draw.
pub(crate) fn ghost_pieces(
    scene: &Scene,
    owner: &str,
    selected: &[Id],
    selected_only: bool,
) -> Vec<Id> {
    let scope = scene.descendants(owner);
    let mut pieces: Vec<Id> = if selected_only {
        selected
            .iter()
            .filter(|id| scope.contains(id))
            .flat_map(|id| scene.descendants(id))
            .collect()
    } else {
        scope
    };
    pieces.retain(|id| {
        scene
            .entity(id)
            .is_some_and(|e| e.has_geometry() && e.ui.is_none())
    });
    let mut seen = std::collections::HashSet::new();
    pieces.retain(|id| seen.insert(id.clone()));
    pieces
}

/// The colour of a ghost `offset` ghosts from the cursor: warm before, blue after, fading from
/// 0.6 next to the cursor to 0.25 at the farthest.
pub(crate) fn ghost_color(offset: i8, settings: GhostSettings) -> [f32; 4] {
    let farthest = settings.before.max(settings.after).max(1);
    let distance = offset.unsigned_abs().max(1);
    let fade = if farthest <= 1 {
        0.
    } else {
        f32::from(distance - 1) / f32::from(farthest - 1)
    };
    let base = if offset < 0 {
        theme::GHOST_BEFORE
    } else {
        theme::GHOST_AFTER
    };
    let [r, g, b, _] = base.to_normalized_gamma_f32();
    [r, g, b, 0.6 - 0.35 * fade.clamp(0., 1.)]
}

/// The ghosts of `pieces` around `time`.
pub(crate) fn compute_ghosts(
    scene: &Scene,
    clip: &Clip,
    pieces: &[Id],
    time: f32,
    settings: GhostSettings,
) -> Vec<Ghost> {
    let Ok(sampler) = PoseSampler::new(scene, clip) else {
        return Vec::new();
    };
    let mut ghosts = Vec::new();
    for (offset, at) in ghost_times(clip, time, settings) {
        let color = ghost_color(offset, settings);
        for (piece, world) in sampler.worlds(pieces, at) {
            ghosts.push(Ghost {
                piece,
                world,
                color,
            });
        }
    }
    ghosts
}

impl Onion {
    /// The ghosts for `key`, worked out again only when it changed.
    pub(crate) fn ghosts_for(
        &mut self,
        key: OnionKey,
        work: impl FnOnce() -> Vec<Ghost>,
    ) -> &[Ghost] {
        if self.shown.as_ref().is_none_or(|(shown, _)| *shown != key) {
            self.computed += 1;
            self.shown = Some((key, work()));
        }
        &self.shown.as_ref().unwrap().1
    }
    /// The trail for `key`, worked out again only when it changed; the cursor counts only for a
    /// clip so long that the trail follows it.
    pub(crate) fn trail_for(
        &mut self,
        key: OnionKey,
        follows_cursor: bool,
        work: impl FnOnce() -> Option<Trail>,
    ) -> Option<&Trail> {
        let key = if follows_cursor {
            key
        } else {
            key.without_time()
        };
        if self.path.as_ref().is_none_or(|(path, _)| *path != key) {
            self.path = Some((key, work()));
        }
        self.path.as_ref().and_then(|(_, trail)| trail.as_ref())
    }
}

impl Editor {
    /// Whether the ghosts and the trail can show: an animation on screen, not the pose-base.
    fn onion_shown(&self) -> bool {
        self.studio.animation.preview
            && !self.spatial.base_pose
            && self.chosen_animation().is_some()
    }
    /// The ghosts the viewport draws this frame.
    pub(crate) fn animation_ghosts(&mut self) -> Vec<Ghost> {
        if !self.studio.animation.onion.ghosts || !self.onion_shown() {
            return Vec::new();
        }
        let (Some(owner), Some(clip)) = (self.studio.owner.clone(), self.chosen_animation()) else {
            return Vec::new();
        };
        let settings = self.studio.animation.onion.settings;
        let pieces = ghost_pieces(
            self.scene(),
            &owner,
            &self.selection.ids,
            settings.selected_only,
        );
        let time = self.studio.animation.time;
        let key = OnionKey::new(
            self.scene(),
            clip,
            &pieces,
            time,
            &self.studio.animation.drafts,
            settings,
        );
        let clip = clip.clone();
        let scene = &self.state.project;
        let scene = scene
            .scene(&self.scene_id)
            .expect("the scene on screen is in the project");
        self.studio
            .animation
            .onion
            .ghosts_for(key, || {
                compute_ghosts(scene, &clip, &pieces, time, settings)
            })
            .to_vec()
    }
    /// The trail the viewport draws this frame, of the first selected piece.
    pub(crate) fn animation_trail(&mut self) -> Option<Trail> {
        if !self.studio.animation.onion.trail || !self.onion_shown() {
            return None;
        }
        let owner = self.studio.owner.clone()?;
        let clip = self.chosen_animation()?;
        let scope = self.scene().descendants(&owner);
        let piece = self
            .selection
            .ids
            .iter()
            .find(|id| scope.contains(id))
            .cloned()?;
        let time = self.studio.animation.time;
        let key = OnionKey::new(
            self.scene(),
            clip,
            std::slice::from_ref(&piece),
            time,
            &self.studio.animation.drafts,
            GhostSettings::default(),
        );
        let follows = trail::follows_cursor(clip.duration);
        let clip = clip.clone();
        let scene = self
            .state
            .project
            .scene(&self.scene_id)
            .expect("the scene on screen is in the project");
        self.studio
            .animation
            .onion
            .trail_for(key, follows, || trail::compute(scene, &clip, &piece, time))
            .cloned()
    }
    /// Fantasmas ▾ and Rastro in the viewport's tools row, left of Pose-base (the row is drawn
    /// from the right). With `names` off they are icons alone.
    pub(crate) fn onion_toggles(&mut self, ui: &mut Ui, names: bool) {
        let available = self.chosen_animation().is_some();
        let why = "Mostra a animação, sem a pose-base, para ver o rastro e os fantasmas.";
        let onion = &mut self.studio.animation.onion;
        let trail = ui
            .add_enabled_ui(available, |ui| {
                icons::button(
                    ui,
                    icons::Icon::Trail,
                    TRAIL,
                    "Rastro: o caminho da primeira peça selecionada, com um ponto por quadro e \
                     os quadros-chave maiores. Clique num ponto grande para ir a ele.",
                    onion.trail,
                    names,
                )
            })
            .inner;
        if trail.on_disabled_hover_text(why).clicked() {
            onion.trail = !onion.trail;
        }
        let options = ui
            .add_enabled_ui(available, |ui| {
                icons::small(ui, icons::Icon::ChevronDown, GHOST_OPTIONS, 18.)
            })
            .inner;
        egui::Popup::menu(&options)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| ghost_options(ui, &mut onion.settings));
        let ghosts = ui
            .add_enabled_ui(available, |ui| {
                icons::button(
                    ui,
                    icons::Icon::Ghost,
                    GHOSTS,
                    "Fantasmas: a pose antes do cursor em vermelho e depois dele em azul, só o \
                     contorno. ▾ escolhe quantos e de quantos em quantos quadros.",
                    onion.ghosts,
                    names,
                )
            })
            .inner;
        // Hidden by Pose-base they need no repaint: the input that shows the animation again
        // repaints on its own.
        if ghosts.on_disabled_hover_text(why).clicked() {
            onion.ghosts = !onion.ghosts;
        }
    }
}

/// The popover of Fantasmas: how many before and after, how many frames apart, and whose.
fn ghost_options(ui: &mut Ui, settings: &mut GhostSettings) {
    ui.set_min_width(220.);
    crate::widgets::menu_label(ui, GHOSTS);
    egui::Grid::new("ghost_options")
        .num_columns(2)
        .spacing([18., 8.])
        .show(ui, |ui| {
            for (label, value, color) in [
                ("Antes", &mut settings.before, theme::GHOST_BEFORE),
                ("Depois", &mut settings.after, theme::GHOST_AFTER),
            ] {
                ui.horizontal(|ui| {
                    let (mark, _) =
                        ui.allocate_exact_size(egui::vec2(10., 10.), egui::Sense::hover());
                    ui.painter().rect_stroke(
                        mark,
                        2.,
                        egui::Stroke::new(1.5, color),
                        egui::StrokeKind::Inside,
                    );
                    ui.label(label);
                });
                let field = number_field(
                    ui,
                    egui::DragValue::new(value).range(0..=GhostSettings::MAX_GHOSTS),
                );
                icons::register_qa(
                    ui,
                    &format!("Fantasmas {}", label.to_lowercase()),
                    field.rect,
                );
                ui.end_row();
            }
            ui.label("A cada");
            let field = number_field(
                ui,
                egui::DragValue::new(&mut settings.every_frames)
                    .range(1..=GhostSettings::MAX_EVERY_FRAMES)
                    .suffix(" quadros"),
            );
            icons::register_qa(ui, "Fantasmas a cada", field.rect);
            ui.end_row();
        });
    let only = ui.checkbox(&mut settings.selected_only, "Só as peças selecionadas");
    icons::register_qa(ui, "Só as peças selecionadas", only.rect);
    *settings = settings.clamped();
}

/// The width of the popover's number fields, "6 quadros" included.
const FIELD_WIDTH: f32 = 76.;

/// A number field of the popover, framed and as tall as the editor's other fields: the menu's
/// style takes the fill off a field and leaves its number as bare text.
fn number_field(ui: &mut Ui, field: egui::DragValue<'_>) -> egui::Response {
    ui.scope(|ui| {
        let editor = ui.ctx().style();
        ui.style_mut().visuals.widgets = editor.visuals.widgets.clone();
        ui.spacing_mut().button_padding = editor.spacing.button_padding;
        ui.add_sized([FIELD_WIDTH, theme::CONTROL_HEIGHT], field)
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::{
        animation::{Interpolation, Keyframe},
        document::{Entity, Primitive, SceneKind},
    };

    fn rig() -> (Scene, Clip, Id, Id, Id) {
        let mut scene = Scene::new("Oficina", SceneKind::ThreeD);
        let root = Entity::new("Boneco", None);
        let mut arm = Entity::new("Braço", Some(Primitive::Cube));
        arm.parent = Some(root.id.clone());
        let mut hand = Entity::new("Mão", Some(Primitive::Cube));
        hand.parent = Some(arm.id.clone());
        let ids = (root.id.clone(), arm.id.clone(), hand.id.clone());
        scene.entities = vec![root, arm, hand];
        let mut clip = Clip::new("Acenar");
        for (time, x) in [(0., 0.), (1., 2.)] {
            let mut transform = Transform::default();
            transform.position[0] = x;
            clip.insert_key(
                &ids.1,
                Keyframe {
                    time,
                    transform,
                    interpolation: Interpolation::Linear,
                },
            );
        }
        (scene, clip, ids.0, ids.1, ids.2)
    }

    #[test]
    fn the_popover_fields_are_framed_like_the_editors_other_fields() {
        use egui::{Rect, Shape, vec2};
        fn fills(shape: &Shape, found: &mut Vec<(Rect, egui::Color32)>) {
            match shape {
                Shape::Rect(rect) => found.push((rect.rect, rect.fill)),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| fills(shape, found)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut field = Rect::NOTHING;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                // Inside the popover, under the style egui gives a menu.
                egui::containers::menu::menu_style(ui.style_mut());
                let mut every = 6;
                field = number_field(ui, egui::DragValue::new(&mut every).suffix(" quadros")).rect;
            });
        });
        assert_eq!(field.size(), vec2(FIELD_WIDTH, theme::CONTROL_HEIGHT));
        let mut found = Vec::new();
        for shape in &output.shapes {
            fills(&shape.shape, &mut found);
        }
        let fill = ctx.style().visuals.widgets.inactive.weak_bg_fill;
        assert_ne!(fill, egui::Color32::TRANSPARENT);
        assert!(
            found
                .iter()
                .any(|(rect, color)| *rect == field && *color == fill),
            "{found:?}"
        );
    }

    #[test]
    fn ghosts_follow_the_selected_pieces_and_what_is_under_them() {
        let (scene, _, root, arm, hand) = rig();
        assert_eq!(
            ghost_pieces(&scene, &root, std::slice::from_ref(&arm), true),
            [arm.clone(), hand.clone()]
        );
        // The root has nothing to draw.
        assert_eq!(ghost_pieces(&scene, &root, &[], false), [arm.clone(), hand]);
        assert!(ghost_pieces(&scene, &root, &[], true).is_empty());
    }

    #[test]
    fn ghosts_are_warm_before_blue_after_and_fade_with_distance() {
        let settings = GhostSettings {
            before: 3,
            after: 3,
            every_frames: 6,
            selected_only: true,
        };
        let near = ghost_color(-1, settings);
        let far = ghost_color(-3, settings);
        assert!((near[3] - 0.6).abs() < 1e-6 && (far[3] - 0.25).abs() < 1e-6);
        assert!(near[0] > near[2], "before is warm");
        let after = ghost_color(1, settings);
        assert!(after[2] > after[0], "after is blue");
        assert!((ghost_color(1, GhostSettings::default())[3] - 0.6).abs() < 1e-6);
    }

    #[test]
    fn ghosts_stand_where_the_clip_poses_the_piece_at_their_instant() {
        let (scene, clip, _, arm, hand) = rig();
        let settings = GhostSettings {
            before: 1,
            after: 1,
            every_frames: 30,
            selected_only: true,
        };
        let ghosts = compute_ghosts(&scene, &clip, &[arm.clone(), hand], 0.5, settings);
        assert_eq!(ghosts.len(), 4);
        // Half a second before the middle: the arm at 0; half after: at 2.
        let before = ghosts
            .iter()
            .find(|g| g.piece == arm && g.color[0] > g.color[2])
            .unwrap();
        assert!(before.world.transform_point3(glam::Vec3::ZERO).x.abs() < 1e-5);
        let after = ghosts
            .iter()
            .find(|g| g.piece == arm && g.color[2] > g.color[0])
            .unwrap();
        assert!((after.world.transform_point3(glam::Vec3::ZERO).x - 2.).abs() < 1e-5);
    }

    #[test]
    fn the_ghosts_are_worked_out_again_only_when_what_they_show_changes() {
        let (scene, clip, _, arm, _) = rig();
        let settings = GhostSettings::default();
        let drafts = BTreeMap::new();
        let mut onion = Onion::default();
        let key = |time: f32, clip: &Clip, drafts: &BTreeMap<Id, Transform>| {
            OnionKey::new(
                &scene,
                clip,
                std::slice::from_ref(&arm),
                time,
                drafts,
                settings,
            )
        };
        for _ in 0..5 {
            onion.ghosts_for(key(0.5, &clip, &drafts), Vec::new);
        }
        assert_eq!(onion.computed, 1, "the same frame five times");
        onion.ghosts_for(key(0.6, &clip, &drafts), Vec::new);
        assert_eq!(onion.computed, 2, "the cursor moved");
        let mut edited = clip.clone();
        edited.tracks[0].keyframes[1].time = 0.9;
        onion.ghosts_for(key(0.6, &edited, &drafts), Vec::new);
        assert_eq!(onion.computed, 3, "the clip changed");
        let mut pending = drafts.clone();
        pending.insert(arm.clone(), Transform::default());
        onion.ghosts_for(key(0.6, &edited, &pending), Vec::new);
        assert_eq!(onion.computed, 4, "a provisional pose");
        // The trail of a short clip does not follow the cursor.
        let mut worked = 0;
        for time in [0.1, 0.2, 0.3] {
            onion.trail_for(key(time, &clip, &drafts), false, || {
                worked += 1;
                None
            });
        }
        assert_eq!(worked, 1);
        onion.trail_for(key(0.3, &clip, &drafts), true, || {
            worked += 1;
            None
        });
        assert_eq!(worked, 2, "a long clip's trail follows the cursor");
    }
}
