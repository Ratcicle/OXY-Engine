mod animation;
mod paint;
mod uv;
mod uv_editor;
use crate::app::{Editor, Tab};
pub use animation::AnimationState;
pub(crate) use paint::{
    AGENT_CHANGED, BANDS, ClipboardKeys, CopiedPixels, FILE_CHANGED, FloatingPiece, KeptOptions,
    THICKNESS, check, press_event,
};
#[cfg(test)]
pub(crate) use uv_editor::UvMode;
pub(crate) use uv_editor::{UNFOLD_ANGLE, UNFOLD_ANGLES, UNFOLD_STEP};

use oxy_core::document::{Entity, Id, Scene};
use oxy_core::painting::StrokeMask;
use oxy_render::CameraState;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StudioTab {
    Model,
    /// The UV editor: the islands of the piece on its texture.
    Uv,
    Paint,
    Animation,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaintTool {
    Brush,
    Eraser,
    /// Carimbo: copies the texture onto itself.
    Stamp,
    Fill,
    Gradient,
    Shapes,
    Sample,
    Select,
    /// Selecionar área: a rectangle of pixels the others are held to.
    Area,
}
pub struct Studio {
    #[cfg(test)]
    pub(crate) header_top: f32,
    #[cfg(test)]
    pub(crate) header_bottom: f32,
    pub tab: StudioTab,
    pub owner: Option<Id>,
    /// Object isolated in the Studio, shown with its children and nothing else.
    pub(crate) focus: Option<Id>,
    /// Camera of the mode not on screen: the scene camera while in the Studio, and the
    /// Studio camera elsewhere. Swapped with `Editor::camera` on mode changes.
    pub(crate) parked_camera: Option<CameraState>,
    /// Focus the Studio camera was last framed on.
    framed: Option<Id>,
    /// Each loose piece Desenhar curva opened, and the piece open before it, oldest first: an
    /// undo that takes the open loose piece away goes back to that one, and a redo that brings
    /// it back while that one is open opens it again.
    pub(crate) loose_opens: Vec<(Id, Id)>,
    pub playing: bool,
    pub animation: AnimationState,
    animation_warning: Option<String>,
    color: [u8; 4],
    /// The colour kept beside the brush's: X swaps the two.
    second: [u8; 4],
    /// The brush, the fill and the lock to the selected faces.
    options: paint::PaintOptions,
    tool: PaintTool,
    /// Draws the UV islands over the texture pixels.
    show_uv: bool,
    /// Zoom and pan of the texture panel, the same in the Pintura and the UV tabs.
    view: paint::TextureView,
    /// The UV tab: what a click selects, its two boxes, its points and its gesture.
    uv: uv_editor::UvState,
    /// The button still held paints nothing more: its press closed a menu or marked the origin of
    /// the Carimbo, or what it was doing was given up or undone. Each press starts over.
    pub(crate) stroke_blocked: bool,
    pub shared_edit: Option<Id>,
    pub hover_uv: Option<[f32; 2]>,
    last_pixel: Option<[f32; 2]>,
    /// Where on the piece the current stroke last was, when it runs over the 3D view, and the
    /// width and height on the image of the triangle there.
    last_hit: Option<(glam::Vec3, [f32; 2])>,
    /// What the current stroke already painted, and on which texture.
    stroke_mask: Option<(Id, StrokeMask)>,
    /// What the keys held at the press ask of the gesture in progress.
    gesture: paint::Gesture,
    /// The shape, the gradient or the area being dragged over the texture.
    drag: Option<paint::PaintDrag>,
    /// Ctrl+Z or Ctrl+Y gave a drag up and is still held: its repeats undo nothing.
    undo_held: bool,
    /// Where the last stroke painted last, which a Shift+click draws a line from.
    line_anchor: Option<paint::LineAnchor>,
    /// Where the Carimbo copies from.
    pub(crate) stamp: paint::Stamp,
    /// The pixels of the selected faces, while painting is locked to them.
    face_lock: paint::FaceLock,
    /// The area of the texture painting is held to, while one is marked.
    area: paint::AreaClip,
    /// The piece of the texture lifted or pasted, while it floats.
    pub(crate) floating: Option<paint::FloatingPiece>,
    /// Tamanho da textura, while it is open.
    resize: Option<paint::ResizeDialog>,
    texture: Option<egui::TextureHandle>,
    pub(crate) texture_key: Option<(Id, usize)>,
    pub(crate) canvas_uploads: u64,
    /// The part of the texture panel the image last had.
    canvas_area: Option<egui::Rect>,
}
impl Default for Studio {
    fn default() -> Self {
        Self {
            #[cfg(test)]
            header_top: 0.,
            #[cfg(test)]
            header_bottom: 0.,
            tab: StudioTab::Model,
            owner: None,
            focus: None,
            parked_camera: None,
            framed: None,
            loose_opens: Vec::new(),
            playing: false,
            animation: AnimationState::default(),
            animation_warning: None,
            color: [198, 82, 63, 255],
            second: [233, 228, 212, 255],
            options: paint::PaintOptions::default(),
            tool: PaintTool::Brush,
            show_uv: true,
            view: paint::TextureView::default(),
            uv: uv_editor::UvState::default(),
            stroke_blocked: false,
            shared_edit: None,
            hover_uv: None,
            last_pixel: None,
            last_hit: None,
            stroke_mask: None,
            gesture: paint::Gesture::default(),
            drag: None,
            undo_held: false,
            line_anchor: None,
            stamp: paint::Stamp::default(),
            face_lock: paint::FaceLock::default(),
            area: paint::AreaClip::default(),
            floating: None,
            resize: None,
            texture: None,
            texture_key: None,
            canvas_uploads: 0,
            canvas_area: None,
        }
    }
}
impl Studio {
    /// The Studio of a project or a scene just opened, with the options of the paint tools the
    /// preferences keep.
    pub(crate) fn with(kept: KeptOptions) -> Self {
        let mut studio = Self::default();
        studio.options.kept = kept;
        studio
    }
    /// The options of the paint tools the preferences keep between sessions.
    pub(crate) fn kept_options(&self) -> KeptOptions {
        self.options.kept
    }
    /// Exchanges the camera on screen with the parked one, on a change between the Studio and
    /// the other modes.
    fn swap_camera(&mut self, camera: &mut CameraState) {
        let parked = self.parked_camera.take().unwrap_or_else(|| {
            let mut other = camera.clone();
            // Nothing is parked after a change of scene. The projection only has controls in
            // the Studio, so the other modes could not turn it off.
            other.orthographic = false;
            other
        });
        self.parked_camera = Some(std::mem::replace(camera, parked));
    }
}
/// Display copy of `scene` with only `focus` and its descendants. Ancestors stay as
/// bare transforms, so world matrices, picking and edits by id match the document.
pub(crate) fn isolate(mut scene: Scene, focus: Option<&str>) -> Scene {
    let Some(focus) = focus.filter(|id| scene.entity(id).is_some()) else {
        scene.entities.clear();
        return scene;
    };
    let keep: HashSet<Id> = oxy_core::scene_view::SceneView::new(&scene)
        .descendants(focus)
        .into_iter()
        .collect();
    let mut ancestors = HashSet::new();
    let mut parent = scene.entity(focus).and_then(|e| e.parent.clone());
    while let Some(id) = parent {
        if !ancestors.insert(id.clone()) {
            break;
        }
        parent = scene.entity(&id).and_then(|e| e.parent.clone());
    }
    scene.entities = std::mem::take(&mut scene.entities)
        .into_iter()
        .filter_map(|e| {
            if keep.contains(&e.id) {
                Some(e)
            } else if ancestors.contains(&e.id) {
                let mut bare = Entity::new(e.name, None);
                bare.id = e.id;
                bare.parent = e.parent;
                bare.transform = e.transform;
                bare.visible = e.visible;
                Some(bare)
            } else {
                None
            }
        })
        .collect();
    scene
}

impl Editor {
    /// Ids shown in the Studio: the focus and its descendants.
    pub(crate) fn studio_subtree(&self) -> Vec<Id> {
        self.studio.focus.as_deref().map_or_else(Vec::new, |focus| {
            oxy_core::scene_view::SceneView::new(self.scene()).descendants(focus)
        })
    }
    /// Keeps the Studio focus valid, adopts a new selection when nothing is focused and
    /// frames the Studio camera whenever the focus changes.
    pub(crate) fn sync_studio_focus(&mut self) {
        if self
            .studio
            .focus
            .as_deref()
            .is_some_and(|id| self.scene().entity(id).is_none())
        {
            let back = self.loose_return(self.studio.focus.clone());
            self.studio.focus = back;
        }
        if self.studio.focus.is_none() {
            self.studio.focus = self.selected.clone();
        }
        if self.studio.focus != self.studio.framed {
            self.studio.framed = self.studio.focus.clone();
            if self.studio.focus.is_some() {
                let ids = self.studio.focus.iter().cloned().collect::<Vec<_>>();
                let scene = self.view_scene();
                crate::app::frame_camera(&mut self.camera, &scene, &ids, self.editor_size);
            }
        }
    }
    /// Where the Studio goes when the loose piece `gone` it showed is undone: the piece open
    /// before it, or, when that one was a loose piece undone too, the one before that.
    fn loose_return(&self, mut gone: Option<Id>) -> Option<Id> {
        for _ in 0..self.studio.loose_opens.len() {
            let id = gone?;
            let (_, before) = self
                .studio
                .loose_opens
                .iter()
                .rev()
                .find(|(new, _)| *new == id)?;
            if self.scene().entity(before).is_some() {
                return Some(before.clone());
            }
            gone = Some(before.clone());
        }
        None
    }
    /// Desenhar curva opened the loose piece `new` in place of `before`.
    pub(crate) fn open_loose_piece(&mut self, new: Id, before: Id) {
        const KEPT: usize = 64;
        self.studio.focus = Some(new.clone());
        self.studio.loose_opens.push((new, before));
        let extra = self.studio.loose_opens.len().saturating_sub(KEPT);
        self.studio.loose_opens.drain(..extra);
    }
    /// The loose pieces missing from the scene before a redo, newest first.
    pub(crate) fn loose_missing(&self) -> Vec<(Id, Id)> {
        self.studio
            .loose_opens
            .iter()
            .rev()
            .filter(|(new, _)| self.scene().entity(new).is_none())
            .cloned()
            .collect()
    }
    /// After a redo: a loose piece of `missing` it brought back, while the Studio shows the
    /// piece open before it, opens again and is selected, as Aplicar left it.
    pub(crate) fn follow_loose_redo(&mut self, missing: &[(Id, Id)]) {
        let back = missing.iter().find(|(new, before)| {
            self.studio.focus.as_ref() == Some(before) && self.scene().entity(new).is_some()
        });
        if let Some((new, _)) = back.cloned() {
            self.studio.focus = Some(new.clone());
            self.select(Some(new));
        }
    }
    /// Entering the Studio isolates the selection unless it already belongs to the
    /// focused object, so editing a part keeps its whole model on screen.
    pub(crate) fn focus_studio_on_selection(&mut self) {
        if let Some(selected) = self.selected.clone()
            && !self.studio_subtree().contains(&selected)
        {
            self.studio.focus = Some(selected);
        }
    }
    /// Changes the work mode. The Studio and the other modes keep separate cameras.
    pub(crate) fn set_tab(&mut self, tab: Tab) {
        if tab == self.tab {
            return;
        }
        // Before its image can leave the memory.
        self.land_paint_piece();
        if (tab == Tab::Studio) != (self.tab == Tab::Studio) {
            self.studio.swap_camera(&mut self.camera);
        }
        self.tab = tab;
        if tab == Tab::Studio {
            self.focus_studio_on_selection();
            self.sync_studio_focus();
        }
    }
    pub fn studio_ui(&mut self, ui: &mut egui::Ui, dt: f32) {
        self.sync_studio_focus();
        #[cfg(test)]
        {
            self.studio.header_top = ui.cursor().top();
        }
        let previous = self.studio.tab;
        // Decide once from the whole Studio area, before its tabs consume horizontal space.
        // The same decision drives the context menu and the animation properties panel.
        let context_row_height = ROW_HEIGHT + ui.spacing().item_spacing.y;
        let compact_animation =
            ui.available_width() < 850. || ui.available_height() - context_row_height < 450.;
        self.studio_context_row(ui, compact_animation);
        if previous != self.studio.tab {
            // The other tabs work on the image itself.
            self.land_paint_piece();
            self.set_spatial_tool(crate::app::Tool::Object);
        }
        if self.studio.tab != StudioTab::Uv {
            // What was held or picked point by point in the UV tab was of that visit.
            self.cancel_uv_gesture();
            self.studio.uv.leave();
        }
        match self.studio.tab {
            StudioTab::Model => self.viewport(ui, false),
            StudioTab::Uv => self.uv_ui(ui),
            StudioTab::Paint => self.paint_ui(ui),
            StudioTab::Animation => self.animation_ui(ui, dt, compact_animation),
        }
    }
    /// First Studio row: the sub-mode, what it works on, and the view options at the right.
    fn studio_context_row(&mut self, ui: &mut egui::Ui, compact_animation: bool) {
        use crate::icons::{self, Icon};
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), ROW_HEIGHT),
            egui::Sense::hover(),
        );
        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        if self.studio.tab == StudioTab::Model
            && icons::small(&mut right, Icon::Help, "Ajuda da modelagem (F1)", 26.).clicked()
        {
            self.open_model_help();
        }
        if self.studio.tab == StudioTab::Paint {
            let help = icons::small(&mut right, Icon::Help, paint::SHORTCUTS_HELP, 26.);
            egui::Popup::menu(&help).show(paint::shortcuts_list);
        }
        if self.studio.tab == StudioTab::Uv {
            let help = icons::small(&mut right, Icon::Help, uv_editor::SHORTCUTS_HELP, 26.);
            egui::Popup::menu(&help).show(uv_editor::shortcuts_list);
        }
        if self.studio.tab == StudioTab::Animation {
            let help = icons::small(&mut right, Icon::Help, animation::SHORTCUTS_HELP, 26.);
            egui::Popup::menu(&help).show(animation::shortcuts_list);
        }
        self.visualization_button(&mut right, false);
        let used = right.min_rect().width();
        let mut left = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.with_max_x(rect.max.x - used - 8.))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        left.add_enabled_ui(!self.mesh_operation_active(), |ui| self.studio_tabs(ui));
        match self.studio.tab {
            StudioTab::Model => {
                crate::widgets::divider(&mut left);
                self.model_context_controls(&mut left);
            }
            StudioTab::Uv => {
                crate::widgets::divider(&mut left);
                self.uv_mode_choice(&mut left);
            }
            StudioTab::Paint => {
                crate::widgets::divider(&mut left);
                self.paint_tool_choice(&mut left);
            }
            StudioTab::Animation => {
                crate::widgets::divider(&mut left);
                self.animation_context_controls(&mut left, compact_animation);
            }
        }
    }
    fn studio_tabs(&mut self, ui: &mut egui::Ui) {
        tabs_row(ui, &mut self.studio.tab);
    }
}

/// The tabs of the Studio, in the order of its first row.
const TABS: [(StudioTab, &str); 4] = [
    (StudioTab::Model, "Modelagem"),
    (StudioTab::Uv, "UV"),
    (StudioTab::Paint, "Pintura"),
    (StudioTab::Animation, "Animação"),
];
/// What the first row keeps after the tabs for the controls of the tab on screen: a line and a
/// menu of one icon at the least.
const TABS_RESERVE: f32 = 60.;

/// How the tabs show in the room the first row has for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabsFit {
    /// Side by side, as wide as their names ask.
    Full,
    /// Side by side with smaller names closer together.
    Compact,
    /// In a menu under the name of the tab on screen.
    Menu,
}

/// How the tabs show in `room` points, when side by side they take `full` points, and
/// `compact` with the smaller names.
fn tabs_fit(room: f32, full: f32, compact: f32) -> TabsFit {
    if room >= full + TABS_RESERVE {
        TabsFit::Full
    } else if room >= compact + TABS_RESERVE {
        TabsFit::Compact
    } else {
        TabsFit::Menu
    }
}

/// The tabs of the Studio on what is left of its first row. A row too short for the four names
/// shows them smaller before it folds them into a menu, so every row that had the tabs side by
/// side before the UV tab came still has them.
fn tabs_row(ui: &mut egui::Ui, current: &mut StudioTab) {
    use crate::widgets::{segmented_named, segmented_named_width};
    let labels = TABS.map(|(_, label)| label);
    let fit = tabs_fit(
        ui.available_width(),
        segmented_named_width(ui, &labels, false),
        segmented_named_width(ui, &labels, true),
    );
    if fit == TabsFit::Menu {
        let label = TABS
            .iter()
            .find(|(tab, _)| *tab == *current)
            .map_or("Modelagem", |(_, label)| label);
        ui.menu_button(label, |ui| {
            for (tab, label) in TABS {
                if ui.selectable_value(current, tab, label).clicked() {
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text("Ferramentas do Estúdio: modelagem, UV, pintura e animação.");
    } else {
        segmented_named(ui, current, &TABS, &[], fit == TabsFit::Compact);
    }
}

/// Height of each Studio toolbar row, in points before interface scale.
pub(crate) const ROW_HEIGHT: f32 = crate::theme::CONTROL_HEIGHT + 6.;

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::document::{Primitive, SceneKind};

    /// The right edge of the tabs drawn in a row `width` points wide, and their texts.
    fn tabs_drawn(width: f32, tab: StudioTab) -> (f32, Vec<String>) {
        use egui::{Pos2, Rect, Shape, vec2};
        fn texts(shape: &Shape, found: &mut Vec<String>) {
            match shape {
                Shape::Text(text) => found.push(text.galley.text().to_owned()),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, found)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut right = 0.;
        let mut output = None;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600., 600.))),
                ..Default::default()
            };
            output = Some(ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let rect = Rect::from_min_size(Pos2::new(10., 10.), vec2(width, 30.));
                        let mut left = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        let mut current = tab;
                        tabs_row(&mut left, &mut current);
                        assert_eq!(current, tab);
                        right = left.min_rect().right() - rect.left();
                    });
            }));
        }
        let mut found = Vec::new();
        for shape in &output.unwrap().shapes {
            texts(&shape.shape, &mut found);
        }
        (right, found)
    }

    /// How wide the three tabs of before the UV tab were side by side, and the four of now as
    /// wide as their names ask and with the smaller names.
    fn tab_widths() -> (f32, f32, f32) {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut widths = (0., 0., 0.);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let labels = TABS.map(|(_, label)| label);
                widths = (
                    crate::widgets::segmented_width(ui, &["Modelagem", "Pintura", "Animação"]),
                    crate::widgets::segmented_named_width(ui, &labels, false),
                    crate::widgets::segmented_named_width(ui, &labels, true),
                );
            });
        });
        widths
    }

    #[test]
    fn the_uv_tab_comes_between_modelagem_and_pintura() {
        assert_eq!(
            TABS.map(|(_, label)| label),
            ["Modelagem", "UV", "Pintura", "Animação"]
        );
        assert_eq!(
            TABS.map(|(tab, _)| tab),
            [
                StudioTab::Model,
                StudioTab::Uv,
                StudioTab::Paint,
                StudioTab::Animation
            ]
        );
    }

    #[test]
    fn the_four_tabs_stay_side_by_side_wherever_the_three_were() {
        let (three, full, compact) = tab_widths();
        assert!(full > three, "one more tab asks for more room");
        // With the smaller names, the four take no more than the three took.
        assert!(compact <= three, "{compact} against {three}");
        assert_eq!(tabs_fit(full + TABS_RESERVE, full, compact), TabsFit::Full);
        assert_eq!(
            tabs_fit(full + TABS_RESERVE - 0.5, full, compact),
            TabsFit::Compact
        );
        assert_eq!(
            tabs_fit(compact + TABS_RESERVE, full, compact),
            TabsFit::Compact
        );
        assert_eq!(
            tabs_fit(compact + TABS_RESERVE - 0.5, full, compact),
            TabsFit::Menu
        );
        // The row of before the UV tab folded its tabs into a menu under the width of the
        // three and the reserve: from there up, the names are still on the row to be clicked.
        for room in (0..=900).map(|room| room as f32) {
            if room >= three + TABS_RESERVE {
                assert_ne!(tabs_fit(room, full, compact), TabsFit::Menu, "{room}");
            }
        }
    }

    #[test]
    fn the_tabs_are_drawn_as_wide_as_they_are_measured() {
        let (three, full, compact) = tab_widths();
        let names = ["Modelagem", "UV", "Pintura", "Animação"];
        for tab in [StudioTab::Model, StudioTab::Uv, StudioTab::Animation] {
            // Wide: the four names, within the width they were measured to take.
            let (right, texts) = tabs_drawn(700., tab);
            assert_eq!(texts, names);
            assert!((right - full).abs() <= 1., "{right} drawn, {full} measured");
            // In the narrowest row that had the three tabs side by side: the four, smaller.
            let room = three + TABS_RESERVE;
            let (right, texts) = tabs_drawn(room, tab);
            assert_eq!(texts, names, "at {room}");
            assert!(
                (right - compact).abs() <= 1.,
                "{right} drawn, {compact} measured"
            );
            assert!(right + TABS_RESERVE <= room + 1.);
            // Narrower still, the name of the tab on screen opens the others.
            let (_, texts) = tabs_drawn(compact + TABS_RESERVE - 2., tab);
            let name = TABS.iter().find(|(other, _)| *other == tab).unwrap().1;
            assert_eq!(texts, [name]);
        }
        // Whatever the room, the tabs side by side keep inside it.
        for room in (0..=700).step_by(5).map(|room| room as f32) {
            let (right, texts) = tabs_drawn(room, StudioTab::Uv);
            if texts.len() == 4 {
                assert!(right <= room + 0.5, "at {room}: drew up to {right}");
            }
        }
    }

    #[test]
    fn with_nothing_parked_the_studio_projection_stays_in_the_studio() {
        let scene = Scene::new("Cena", SceneKind::ThreeD);
        let mut studio = Studio::default();
        let mut camera = CameraState::for_scene(&scene);
        camera.apply_view(oxy_render::CameraView::Top);
        let (yaw, pitch) = (camera.yaw, camera.pitch);
        // The scene changed while in the Studio, then the person goes back to the Scene.
        studio.swap_camera(&mut camera);
        assert!(!camera.orthographic);
        assert_eq!((camera.yaw, camera.pitch), (yaw, pitch), "the pose carries");
        assert!(studio.parked_camera.as_ref().unwrap().orthographic);
        // Coming back finds the camera it left, projection included.
        studio.swap_camera(&mut camera);
        assert!(camera.orthographic);
        assert!(!studio.parked_camera.as_ref().unwrap().orthographic);
    }

    #[test]
    fn isolation_keeps_subtree_and_world_matrices() {
        let mut scene = Scene::new("Cena", SceneKind::ThreeD);
        let mut player = Entity::new("Jogador", Some(Primitive::Cube));
        player.transform.position = [4., 0., -2.];
        player.transform.rotation = [0., 0.7, 0.];
        let mut arm = Entity::new("Braço", Some(Primitive::Cube));
        arm.parent = Some(player.id.clone());
        arm.transform.position = [0.5, 1.2, 0.];
        let mut hand = Entity::new("Mão", Some(Primitive::Sphere));
        hand.parent = Some(arm.id.clone());
        hand.transform.position = [0., -0.6, 0.];
        let floor = Entity::new("Piso", Some(Primitive::Plane));
        let (player_id, arm_id, hand_id, floor_id) = (
            player.id.clone(),
            arm.id.clone(),
            hand.id.clone(),
            floor.id.clone(),
        );
        scene.entities.extend([player, arm, hand, floor]);

        let isolated = isolate(scene.clone(), Some(&arm_id));
        let ids: Vec<_> = isolated.entities.iter().map(|e| e.id.clone()).collect();
        assert!(ids.contains(&arm_id) && ids.contains(&hand_id));
        assert!(!ids.contains(&floor_id), "other objects leave the Studio");
        let parent = isolated
            .entity(&player_id)
            .expect("ancestor kept for its transform");
        assert!(
            !parent.has_geometry(),
            "ancestors are shown without geometry"
        );
        for id in [&arm_id, &hand_id] {
            assert!(
                isolated
                    .world_matrix(id)
                    .unwrap()
                    .abs_diff_eq(scene.world_matrix(id).unwrap(), 1e-6),
                "display positions match the document"
            );
        }
        assert_eq!(
            isolated.entity(&hand_id),
            scene.entity(&hand_id),
            "isolated pieces are unchanged copies"
        );
        assert!(isolate(scene.clone(), None).entities.is_empty());
        assert!(isolate(scene, Some("ausente")).entities.is_empty());
    }
}
