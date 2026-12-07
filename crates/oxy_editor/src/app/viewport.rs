use super::*;

pub(crate) fn frame_camera(
    camera: &mut CameraState,
    scene: &Scene,
    selection: &[Id],
    size: [u32; 2],
) {
    if selection.is_empty() {
        *camera = CameraState::for_scene(scene);
        return;
    }
    let view = oxy_core::scene_view::SceneView::new(scene);
    let ids: std::collections::HashSet<_> = selection
        .iter()
        .flat_map(|id| view.descendants(id))
        .collect();
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for entity in scene
        .entities
        .iter()
        .filter(|e| ids.contains(&e.id) && e.has_geometry())
    {
        if let Ok(world) = view.world_matrix(&entity.id) {
            if let Some(mesh) = &entity.mesh {
                for vertex in &mesh.data().vertices {
                    let p = world.transform_point3(Vec3::from(vertex.position));
                    min = min.min(p);
                    max = max.max(p);
                }
                continue;
            }
            let half = Vec3::from_array(entity.dimensions) * 0.5;
            for x in [-1., 1.] {
                for y in [-1., 1.] {
                    for z in [-1., 1.] {
                        let point = world.transform_point3(half * Vec3::new(x, y, z));
                        min = min.min(point);
                        max = max.max(point);
                    }
                }
            }
        }
    }
    if !frame_box(camera, min, max, size) {
        camera.focus(editing::selection_center(scene, selection));
    }
}

/// Points the camera at the world box from `min` to `max` and takes all of it in, keeping its
/// direction and projection. Answers false, with the camera untouched, for a box not finite.
pub(crate) fn frame_box(camera: &mut CameraState, min: Vec3, max: Vec3, size: [u32; 2]) -> bool {
    if !min.is_finite() || !max.is_finite() {
        return false;
    }
    camera.focus((min + max) * 0.5);
    let aspect = size[0].max(1) as f32 / size[1].max(1) as f32;
    let radius = ((max - min).length() * 0.5).max(0.25);
    let vertical = camera.fov.to_radians() * 0.5;
    let half_angle = vertical.min((vertical.tan() * aspect).atan());
    camera.distance = (radius / half_angle.sin() * 1.25).clamp(0.1, 1000.);
    camera.orthographic_size =
        ((max.y - min.y).max((max.x - min.x) / aspect) * 0.65).clamp(0.5, 1000.);
    true
}

/// Frames the Studio's selection or, with nothing selected, the piece on its stage. Unlike
/// [`frame_camera`] an empty selection does not restart the camera: an empty stage has nothing
/// to frame, and the view and the projection stay until the person restores them.
fn frame_studio(
    camera: &mut CameraState,
    scene: &Scene,
    selection: &[Id],
    focus: Option<&Id>,
    size: [u32; 2],
) {
    if !selection.is_empty() {
        frame_camera(camera, scene, selection, size);
    } else if let Some(focus) = focus {
        frame_camera(camera, scene, std::slice::from_ref(focus), size);
    }
}

impl Editor {
    /// Scene shown in the viewport: the document, the animation preview, and in the
    /// Studio only the focused object (see `studio::isolate`).
    pub(crate) fn view_scene(&self) -> Scene {
        let scene = if self.tab == Tab::Studio && self.studio.tab == StudioTab::Animation {
            self.animation_preview()
        } else {
            self.scene().clone()
        };
        if self.tab == Tab::Studio {
            let mut scene = crate::studio::isolate(scene, self.studio.focus.as_deref());
            // What Desenhar curva would make, inside the piece it goes into.
            if self.studio.tab == StudioTab::Model
                && let Some(candidate) = self.curve_view_candidate()
            {
                scene.entities.push(candidate);
            }
            scene
        } else {
            scene
        }
    }
    pub(crate) fn frame_selection(&mut self) {
        let scene = self.view_scene();
        if self.tab == Tab::Studio {
            frame_studio(
                &mut self.camera,
                &scene,
                &self.selection.ids,
                self.studio.focus.as_ref(),
                self.editor_size,
            );
        } else {
            frame_camera(
                &mut self.camera,
                &scene,
                &self.selection.ids,
                self.editor_size,
            );
        }
    }

    pub(super) fn focus_object_click(
        &mut self,
        id: Option<Id>,
        double: bool,
        modifiers: egui::Modifiers,
    ) {
        let plain = !modifiers.ctrl && !modifiers.command && !modifiers.shift;
        if plain && double && id.is_some() && id == self.hierarchy_ui.last_object_click {
            self.frame_selection();
        }
        self.hierarchy_ui.last_object_click = if plain { id } else { None };
    }
    pub fn viewport(&mut self, ui: &mut egui::Ui, painting: bool) {
        if !painting {
            self.viewport_tools_row(ui);
        }
        let scene = self.view_scene();
        let (rect, response) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.)),
            Sense::click_and_drag(),
        );
        let size = [rect.width().max(1.) as u32, rect.height().max(1.) as u32];
        self.editor_size = size;
        self.navigate_viewport(ui, rect);
        if self.scene().kind == SceneKind::ThreeD {
            response.clone().on_hover_text(navigation::HELP);
        }
        let blocked = self.modeling.creation.is_some() || self.modeling.help;
        let view_input = self.scene().kind == SceneKind::TwoD
            || (!self.navigation_blocked(ui.ctx()) && ui.input(|i| i.focused));
        if response.hovered()
            && view_input
            && (self.scene().kind == SceneKind::TwoD || !ui.input(|i| i.pointer.secondary_down()))
            && !self.navigation.active
            && !self.spatial_active_drag()
            && !self.camera_dragging()
            && !self.body_dragging()
            && !blocked
        {
            self.camera.zoom(ui.input(|i| i.smooth_scroll_delta.y));
        }
        if response.dragged_by(egui::PointerButton::Middle)
            && view_input
            && !self.spatial_active_drag()
            && !self.camera_dragging()
            && !self.body_dragging()
            && !blocked
        {
            let d = ui.input(|i| i.pointer.delta());
            self.camera.pan([d.x, d.y], size);
        }
        let physical = [
            (rect.width() * ui.ctx().pixels_per_point()).max(1.) as u32,
            (rect.height() * ui.ctx().pixels_per_point()).max(1.) as u32,
        ];
        self.renderer.show_grid = self.grid_shown();
        self.renderer.hide_selection_behind = self.studio_box_is_solid();
        // Only around this render: previews, tests and captures keep the scene's background,
        // draw the pieces as the game does and show no reference picture nor area.
        self.renderer
            .set_background_override(self.studio_backdrop());
        self.renderer.display = self.studio_display();
        self.renderer.reference = self.studio_reference();
        self.renderer.marked_area = self.area_on_piece();
        let animating = self.tab == Tab::Studio && self.studio.tab == StudioTab::Animation;
        if animating {
            self.renderer.ghosts = self.animation_ghosts();
        }
        // The result of a curve over its picture: faint faces and its edges over everything.
        if let Some(ghost) = self.curve_ghost(&scene) {
            self.renderer.see_through.push(ghost.piece.clone());
            self.renderer.ghosts.push(ghost);
        }
        let texture = self.renderer.render(
            &self.render_state,
            &self.state.project,
            &scene,
            &self.root(),
            &self.camera,
            physical,
            self.selected.clone(),
            self.view.debug,
        );
        self.renderer.set_background_override(None);
        self.renderer.hide_selection_behind = false;
        self.renderer.display = Default::default();
        self.renderer.reference = None;
        self.renderer.marked_area = None;
        self.renderer.ghosts.clear();
        self.renderer.see_through.clear();
        ui.painter().image(
            texture,
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
            Color32::WHITE,
        );
        self.navigation_notice(ui, rect);
        let dragged = self
            .dragged_script()
            .map(|script| format!("Arrastando {script}"));
        // The status line is worked out here, from the state the tools start the frame with,
        // and painted after them: it sits over what they draw (a curve's middle line across
        // the view, a ring, a handle), never under it.
        let mut chip: Option<(Color32, String, std::borrow::Cow<'static, str>)> = None;
        if self.tab == Tab::Studio && self.studio.focus.is_none() {
            crate::widgets::empty_state(
                ui,
                rect,
                crate::icons::Icon::Cube,
                "Nenhum objeto no Estúdio",
                "Escolha um objeto na Cena ou crie uma peça em + Objeto.",
                |_| {},
            );
        } else if let Some(title) = dragged {
            // While a script is dragged the status line says where it can be dropped.
            chip = Some((
                crate::theme::ACCENT_BRIGHT,
                title,
                super::script_drop::HINT.into(),
            ));
        } else if self.tab == Tab::Studio {
            if self.studio.tab == StudioTab::Model {
                // The weights the ring, the dots and the status line show, before the line.
                self.proportional_frame(ui.ctx());
            }
            let (dot, title, hint) = match self.studio.tab {
                StudioTab::Model => self.model_status(),
                StudioTab::Uv => self.uv_status(),
                StudioTab::Paint => {
                    let fits = |title: &str, hint: &str| {
                        crate::widgets::viewport_chip_fits(ui, rect, title, hint)
                    };
                    let (dot, title, hint) = self.paint_status(fits);
                    (dot, title, hint.into())
                }
                StudioTab::Animation => {
                    let (dot, title, hint) = self.animation_status();
                    (dot, title, hint.into())
                }
            };
            chip = Some((dot, title, hint));
        }
        if !blocked {
            self.viewport_tools(ui, &scene, rect, size, &response, painting);
            self.viewport_drop(ui, &scene, rect, size);
        }
        if let Some((dot, title, hint)) = chip {
            crate::widgets::viewport_chip(ui, rect, dot, &title, &hint);
        }
        if animating {
            self.note_animation_viewport(rect);
            if !blocked {
                self.draw_animation_trail(ui, rect, size);
            }
        }
        self.orientation_widget(ui, rect, !blocked);
    }
    /// What the tools do over the viewport this frame: picking, handles, painting and selection.
    fn viewport_tools(
        &mut self,
        ui: &mut egui::Ui,
        scene: &Scene,
        rect: Rect,
        size: [u32; 2],
        response: &egui::Response,
        painting: bool,
    ) {
        let point = ui
            .input(|i| i.pointer.interact_pos())
            .filter(|p| self.viewport_free_at(rect, *p) && !self.navigation.active);
        let object_point = point.filter(|_| !self.components_active());
        let pick = object_point.and_then(|p| {
            oxy_render::pick(
                scene,
                &self.camera,
                size,
                [p.x - rect.min.x, p.y - rect.min.y],
            )
        });
        let ui_pick = object_point.and_then(|p| oxy_render::pick_ui(scene, rect, p));
        // In the Studio the box of the selected piece would only cover what is being edited. It
        // shows with its own tool, or with Colisores in Visualização.
        let boxed: &[Id] =
            if self.tab == Tab::Studio && self.spatial.mode != Tool::Collider && !self.view.debug {
                &[]
            } else {
                &self.selection.ids
            };
        let overlays = self.renderer.draw_colliders(
            ui,
            scene,
            &self.camera,
            rect,
            boxed,
            self.view.show_disabled_colliders,
        );
        let contour_pick = point.and_then(|p| overlays.pick(p, &self.selection.ids));
        let body_owned = !painting && self.body_handles(ui, scene, rect);
        let camera_owned = !painting && !body_owned && self.camera_guides(ui, scene, rect);
        let handle_owned =
            body_owned || camera_owned || (!painting && self.spatial_handles(ui, scene, rect));
        if !painting && !handle_owned && self.mesh_viewport(ui, scene, rect, response) {
            return;
        }
        if painting && self.studio.tab == StudioTab::Uv {
            // The UV tab shows the piece beside its texture: a click on a face selects it there.
            if self.uv_lights_faces() {
                self.draw_paint_faces(ui, rect, scene);
            }
            if response.clicked() && !egui::Popup::is_any_open(ui.ctx()) {
                match pick.as_ref() {
                    Some(hit) if self.selected.as_ref() == Some(&hit.entity) => {
                        self.uv_piece_click(hit.face, hit.uv, ui.input(|i| i.modifiers));
                    }
                    Some(hit) => self.select(Some(hit.entity.clone())),
                    None => {}
                }
            }
            self.studio.hover_uv = None;
        } else if painting {
            self.draw_paint_faces(ui, rect, scene);
            // A press that closes an open menu must not paint under it.
            if ui.input(|i| i.pointer.primary_pressed()) && response.hovered() {
                self.studio.stroke_blocked = egui::Popup::is_any_open(ui.ctx());
                // Alt picks a colour and Shift draws a line, for the whole gesture.
                let modifiers = crate::studio::press_modifiers(ui);
                self.studio.begin_gesture(modifiers, false);
                if !self.studio.stroke_blocked && self.studio.marks_origin(modifiers) {
                    // With the Carimbo, Ctrl marks where to copy from. The button still held
                    // does nothing more, on the piece or off it.
                    self.studio.stroke_blocked = true;
                    let at = ui.input(|i| i.pointer.press_origin());
                    let hit = at
                        .filter(|at| !self.components_active() && self.viewport_free_at(rect, *at))
                        .and_then(|at| {
                            let at = [at.x - rect.min.x, at.y - rect.min.y];
                            oxy_render::pick(scene, &self.camera, size, at)
                        })
                        .filter(|hit| self.selected.as_ref() == Some(&hit.entity));
                    if let Some(hit) = hit {
                        self.mark_stamp_on_piece(&hit);
                        // The texture panel is already drawn.
                        ui.ctx().request_repaint();
                    }
                }
            }
            if (response.dragged_by(egui::PointerButton::Primary) || response.clicked())
                && !self.studio.stroke_blocked
            {
                match pick.as_ref() {
                    Some(hit) if self.selected.as_ref() == Some(&hit.entity) => {
                        if self.paint_selecting() {
                            if response.clicked() {
                                self.select_paint_face(
                                    hit.face,
                                    hit.uv,
                                    ui.input(|i| i.modifiers.ctrl),
                                );
                            }
                        } else {
                            self.paint_on_surface(hit);
                        }
                    }
                    Some(hit) if response.clicked() => self.select(Some(hit.entity.clone())),
                    // Off the piece the stroke stops, and starts again where the pointer returns.
                    _ => self.end_stroke_line(),
                }
            }
            self.studio.hover_uv = None;
            if let Some(hit) = &pick
                && self.selected.as_ref() == Some(&hit.entity)
            {
                self.studio.hover_uv = Some(hit.uv);
                if let Some(p) = point {
                    self.draw_brush_on_surface(ui, rect, hit, p);
                }
            }
        } else {
            if response.clicked() && !handle_owned {
                let id = contour_pick.clone().or(ui_pick
                    .clone()
                    .or_else(|| pick.as_ref().map(|h| h.entity.clone())));
                self.select_click(id.clone(), ui.input(|i| i.modifiers), false);
                self.focus_object_click(id, response.double_clicked(), ui.input(|i| i.modifiers));
            }
            if self.scene().kind == SceneKind::TwoD && response.secondary_clicked() {
                self.hierarchy_ui.context_target = contour_pick
                    .or(ui_pick)
                    .or_else(|| pick.as_ref().map(|h| h.entity.clone()));
            }
            if self.scene().kind == SceneKind::TwoD {
                response.context_menu(|ui| {
                    if let Some(id) = self.hierarchy_ui.context_target.clone() {
                        self.object_context(ui, &id);
                    } else {
                        self.creation_menu(ui);
                    }
                });
            }
            self.selection_outlines(ui, scene, rect, size);
            if self.spatial.mode == Tool::Object
                && !handle_owned
                && !self
                    .selected
                    .as_deref()
                    .and_then(|id| scene.entity(id))
                    .and_then(|e| e.camera_rig.as_ref())
                    .is_some_and(|r| r.mode != oxy_core::character::CameraMode::Fixed)
            {
                self.gizmo_ui(ui, rect, size);
            }
            let clicks = self.play.game_ui.draw_authoring(
                ui,
                &self.state.project,
                scene,
                &self.root(),
                rect,
            );
            if let Some(id) = clicks.first() {
                self.select_click(Some(id.clone()), ui.input(|i| i.modifiers), false);
            }
            if let Some(element) = self
                .selected
                .as_deref()
                .and_then(|id| scene.entity(id))
                .and_then(|e| e.ui.as_ref())
            {
                let outline = oxy_render::game_ui::element_rect(element, rect);
                ui.painter().rect_stroke(
                    outline,
                    0.,
                    egui::Stroke::new(1.5, crate::theme::HIGHLIGHT),
                    egui::StrokeKind::Inside,
                );
            }
        }
        for error in overlays.errors {
            if self.console.messages.last() != Some(&error) {
                self.log(error);
            }
        }
    }
    pub(super) fn gizmo_ui(&mut self, ui: &mut egui::Ui, rect: Rect, size: [u32; 2]) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let displayed = self.view_scene();
        let Some(entity) = displayed.entity(&id).cloned() else {
            return;
        };
        if entity.ui.is_some() {
            return;
        }
        let Ok(world) = displayed.world_matrix(&id) else {
            return;
        };
        let multi = self.selection.ids.len() > 1;
        let pivot = if multi {
            editing::selection_center(&displayed, &self.selection.ids)
        } else {
            world.transform_point3(Vec3::from(entity.transform.pivot))
        };
        let Some(origin) = self.camera.world_to_screen(pivot, size) else {
            return;
        };
        let origin = rect.min + Vec2::from(origin);
        for (axis, color) in [
            (0, crate::theme::AXIS_X),
            (1, crate::theme::AXIS_Y),
            (2, crate::theme::AXIS_Z),
            (3, Color32::WHITE),
        ] {
            let uniform = axis == 3;
            if uniform && self.transform_ui.gizmo != Gizmo::Scale {
                continue;
            }
            if self.scene().kind == SceneKind::TwoD
                && axis == 2
                && self.transform_ui.gizmo != Gizmo::Rotate
            {
                continue;
            }
            let vector = if uniform {
                Vec3::ONE
            } else {
                [Vec3::X, Vec3::Y, Vec3::Z][axis]
            };
            let parent = if multi {
                glam::Mat4::IDENTITY
            } else {
                entity
                    .parent
                    .as_deref()
                    .and_then(|p| displayed.world_matrix(p).ok())
                    .unwrap_or(glam::Mat4::IDENTITY)
            };
            let world_axis = parent.transform_vector3(vector);
            let projected = self
                .camera
                .world_to_screen(pivot + world_axis, size)
                .map(|p| rect.min + Vec2::from(p) - origin)
                .unwrap_or(Vec2::ZERO);
            // Along an orthographic view an axis has nowhere to be dragged: it would move the
            // piece unseen. It still turns the piece.
            let along_view = !uniform && self.camera.along_orthographic_view(world_axis);
            if along_view && self.transform_ui.gizmo != Gizmo::Rotate {
                continue;
            }
            let on_screen = self
                .camera
                .orthographic_axis_direction(world_axis)
                .map_or(projected, Vec2::from);
            let direction = if !uniform && !along_view && on_screen.length() > 0.1 {
                on_screen.normalized()
            } else {
                Vec2::new(0.7, -0.7)
            };
            let endpoint = if uniform {
                origin
            } else {
                origin + direction * (70. + axis as f32 * 8.)
            };
            let painter = ui.painter_at(rect);
            painter.line_segment([origin, endpoint], egui::Stroke::new(2., color));
            painter.circle_filled(endpoint, 6., color);
            if !uniform {
                painter.text(
                    endpoint + Vec2::new(8., -8.),
                    egui::Align2::LEFT_BOTTOM,
                    ["X", "Y", "Z"][axis],
                    egui::FontId::proportional(12.),
                    color,
                );
            }
            let _response = ui.interact(
                Rect::from_center_size(endpoint, Vec2::splat(20.)),
                ui.id().with(("gizmo", axis)),
                Sense::drag(),
            );
            let pressed = ui.input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        ..
                    } => Some(*pos),
                    _ => None,
                })
            });
            if let Some(pos) = pressed.filter(|p| {
                Rect::from_center_size(endpoint, Vec2::splat(22.)).contains(*p)
                    && self.viewport_free_at(rect, *p)
            }) {
                if uniform && ui.input(|i| i.modifiers.alt) {
                    self.warn("Alt em Escalar exige escolher a alça X, Y ou Z.");
                    continue;
                }
                self.transform_ui.gizmo_drag = Some(GizmoDrag {
                    entity: id.clone(),
                    base: entity.transform.clone(),
                    axis,
                    origin: pos,
                    direction,
                    pixels_per_unit: projected.length().max(1.),
                    originals: editing::selection_roots(&displayed, &self.selection.ids)
                        .iter()
                        .filter_map(|id| {
                            displayed
                                .entity(id)
                                .map(|e| (e.id.clone(), e.transform.clone()))
                        })
                        .collect(),
                    center: pivot,
                });
            }
            if let Some(pos) = ui.input(|i| i.pointer.latest_pos())
                && let Some(drag) = self.transform_ui.gizmo_drag.clone()
            {
                if drag.entity != id || drag.axis != axis {
                    continue;
                }
                let mut next = drag.base.clone();
                if uniform && ui.input(|i| i.modifiers.alt) {
                    continue;
                }
                let amount = (pos - drag.origin).dot(drag.direction);
                if drag.originals.len() > 1 {
                    let mut working = displayed.clone();
                    let roots: Vec<_> = drag.originals.iter().map(|(id, _)| id.clone()).collect();
                    for (id, transform) in &drag.originals {
                        if let Some(e) = working.entity_mut(id) {
                            e.transform = transform.clone();
                        }
                    }
                    let delta = match self.transform_ui.gizmo {
                        Gizmo::Move => {
                            let mut distance = amount / drag.pixels_per_unit;
                            if self.view.snap_grid && !ui.input(|i| i.modifiers.alt) {
                                distance =
                                    (distance / self.view.grid_size).round() * self.view.grid_size;
                            }
                            glam::Mat4::from_translation(vector * distance)
                        }
                        Gizmo::Rotate => {
                            glam::Mat4::from_translation(drag.center)
                                * glam::Mat4::from_quat(glam::Quat::from_axis_angle(
                                    vector,
                                    amount * 0.012,
                                ))
                                * glam::Mat4::from_translation(-drag.center)
                        }
                        Gizmo::Scale => {
                            let mut factor = Vec3::ONE;
                            if uniform {
                                factor = Vec3::splat((amount * 0.01).exp());
                            } else {
                                factor[axis] = (amount * 0.01).exp();
                            }
                            glam::Mat4::from_translation(drag.center)
                                * glam::Mat4::from_scale(factor)
                                * glam::Mat4::from_translation(-drag.center)
                        }
                    };
                    if let Err(error) = editing::transform_selection(&mut working, &roots, delta) {
                        if self.console.messages.last() != Some(&error) {
                            self.log(error);
                        }
                    } else {
                        for root in roots {
                            if let Some(e) = working.entity(&root) {
                                self.apply_pose(&root, e.transform.clone());
                            }
                        }
                    }
                    continue;
                }
                match self.transform_ui.gizmo {
                    Gizmo::Move => {
                        next.position[axis] += amount / drag.pixels_per_unit;
                        if self.view.snap_grid && !ui.input(|i| i.modifiers.alt) {
                            next.position[axis] = (next.position[axis] / self.view.grid_size)
                                .round()
                                * self.view.grid_size;
                        }
                    }
                    Gizmo::Rotate => {
                        next.rotation[axis] += amount * 0.012;
                    }
                    Gizmo::Scale => {
                        if uniform {
                            if !ui.input(|i| i.modifiers.alt) {
                                next.scale = drag.base.scale.map(|v| v * (amount * 0.01).exp());
                            }
                        } else {
                            next.scale[axis] = drag.base.scale[axis] * (amount * 0.01).exp();
                        }
                    }
                }
                self.apply_pose(&id, next);
            }
        }
        if ui.input(|i| !i.pointer.primary_down()) {
            self.transform_ui.gizmo_drag = None;
        }
    }

    /// A pose from the gizmo: a draft in the Animation (a key at the cursor with Gravar ao
    /// mover on), otherwise the object's transform, its keyframes following when its own
    /// animations move it.
    pub(crate) fn apply_pose(&mut self, id: &str, transform: Transform) {
        if self.tab == Tab::Studio && self.studio.tab == StudioTab::Animation {
            self.pose_animation_piece(id, transform);
        } else {
            editing::set_local_transform(self.scene_mut(), id, transform);
        }
    }

    fn selection_outlines(&self, ui: &egui::Ui, scene: &Scene, rect: Rect, size: [u32; 2]) {
        if self.selection.ids.is_empty() {
            return;
        }
        let view = oxy_core::scene_view::SceneView::new(scene);
        let painter = ui.painter_at(rect);
        let ids: std::collections::HashSet<_> = self
            .selection
            .ids
            .iter()
            .flat_map(|id| view.descendants(id))
            .collect();
        for entity in scene
            .entities
            .iter()
            .filter(|e| ids.contains(&e.id) && e.visible)
        {
            if let Some(element) = &entity.ui {
                painter.rect_stroke(
                    oxy_render::game_ui::element_rect(element, rect),
                    0.,
                    egui::Stroke::new(1.5, crate::theme::HIGHLIGHT),
                    egui::StrokeKind::Inside,
                );
            }
            if !entity.has_geometry() || self.selected.as_ref() == Some(&entity.id) {
                continue;
            }
            let Ok(world) = view.world_matrix(&entity.id) else {
                continue;
            };
            let half = Vec3::from(entity.dimensions) * 0.5;
            let (min, max) = entity
                .mesh
                .as_ref()
                .and_then(|m| m.prepared().bounds)
                .unwrap_or((-half, half));
            let points: Vec<_> = (0..8)
                .map(|i| {
                    let local = Vec3::new(
                        if i & 1 == 0 { min.x } else { max.x },
                        if i & 2 == 0 { min.y } else { max.y },
                        if i & 4 == 0 { min.z } else { max.z },
                    );
                    self.camera
                        .world_to_screen(world.transform_point3(local), size)
                        .map(|p| rect.min + Vec2::from(p))
                })
                .collect();
            for i in 0..8 {
                for axis in [1, 2, 4] {
                    let j = i ^ axis;
                    if i < j
                        && let (Some(a), Some(b)) = (points[i], points[j])
                    {
                        painter
                            .line_segment([a, b], egui::Stroke::new(1., crate::theme::HIGHLIGHT));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framing_with_nothing_selected_in_the_studio_keeps_the_view_and_finds_the_piece() {
        let mut scene = Scene::new("Estúdio", SceneKind::ThreeD);
        let mut piece = Entity::new("Peça", Some(Primitive::Cube));
        piece.transform.position = [7., 3., -2.];
        let focus = piece.id.clone();
        scene.entities.push(piece);
        let mut base = CameraState::for_scene(&scene);
        base.apply_view(oxy_render::CameraView::Top);

        let mut framed = base.clone();
        frame_studio(&mut framed, &scene, &[], Some(&focus), [800, 600]);
        assert!(framed.target.abs_diff_eq(Vec3::new(7., 3., -2.), 1e-5));
        assert!(framed.orthographic);
        assert_eq!((framed.yaw, framed.pitch), (base.yaw, base.pitch));

        // An empty stage has nothing to frame.
        let mut left = base.clone();
        frame_studio(&mut left, &scene, &[], None, [800, 600]);
        assert_eq!(left.target, base.target);
        assert_eq!(left.distance, base.distance);
        assert!(left.orthographic);
        assert_eq!((left.yaw, left.pitch), (base.yaw, base.pitch));

        // The selection comes first.
        let mut other = Entity::new("Outra", Some(Primitive::Cube));
        other.transform.position = [-4., 0., 0.];
        let selected = other.id.clone();
        scene.entities.push(other);
        let mut chosen = base.clone();
        frame_studio(&mut chosen, &scene, &[selected], Some(&focus), [800, 600]);
        assert!(chosen.target.abs_diff_eq(Vec3::new(-4., 0., 0.), 1e-5));
    }
    #[test]
    fn focus_frames_hierarchy_in_portrait_and_landscape_2d_and_3d() {
        for kind in [SceneKind::TwoD, SceneKind::ThreeD] {
            let mut scene = Scene::new("Enquadramento", kind);
            let group = Entity::new("Articulação", None);
            let root = group.id.clone();
            let mut child = Entity::new(
                "Peça",
                Some(if kind == SceneKind::TwoD {
                    Primitive::Rectangle
                } else {
                    Primitive::Cube
                }),
            );
            child.parent = Some(root.clone());
            child.transform.position = [7., 3., 0.];
            child.dimensions = [6., 2., 1.];
            scene.entities.extend([group, child]);
            for size in [[1000, 500], [300, 900]] {
                let mut camera = CameraState::for_scene(&scene);
                frame_camera(&mut camera, &scene, std::slice::from_ref(&root), size);
                assert!(camera.target.abs_diff_eq(Vec3::new(7., 3., 0.), 1e-5));
                for point in [Vec3::new(4., 2., 0.), Vec3::new(10., 4., 0.)] {
                    let screen = camera.world_to_screen(point, size).unwrap();
                    assert!(
                        screen[0] >= 0.
                            && screen[0] <= size[0] as f32
                            && screen[1] >= 0.
                            && screen[1] <= size[1] as f32
                    );
                }
            }
        }
    }
}
