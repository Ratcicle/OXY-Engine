use super::*;
use oxy_core::scene_view::SceneView;

impl Editor {
    /// Components own the entire primary gesture; Ctrl reserves it before any gizmo.
    pub(super) fn mesh_component_interaction(
        &mut self,
        ui: &mut egui::Ui,
        scene: &Scene,
        rect: Rect,
        response: &egui::Response,
    ) -> bool {
        let primary_on_viewport = ui.input(|i| i.pointer.primary_pressed())
            && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| {
                self.viewport_free_at(rect, p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id())
            });
        // A card with Cancelar and Aplicar keeps its preview: only its buttons, Enter and Esc
        // end it, never a click in the scene. So does a refused Arredondar, or one "Usar" left
        // on a width that passes.
        let waiting = self
            .modeling
            .preview
            .as_ref()
            .is_some_and(Preview::holds_card);
        // A same-layer gizmo must not hide the initial Ctrl press from selection.
        // Popups/notices live on other layers and continue to own their pointer.
        if self.components_active()
            && primary_on_viewport
            && !waiting
            && ui.input(|i| i.modifiers.ctrl)
        {
            self.cancel_mesh_operation();
        }
        // Desenhar curva runs in Object mode with nothing selected, before every other tool.
        if self.curve_viewport(ui, scene, rect, response) {
            return true;
        }
        if self.snap_viewport(ui, scene, rect, response) {
            return true;
        }
        if self.knife_viewport(ui, scene, rect, response) {
            return true;
        }
        if self.loop_viewport(ui, scene, rect, response) {
            return true;
        }
        if !self.components_active() {
            self.cancel_box_selection();
            self.modeling.projection_cache.clear();
            self.renderer.clear_mesh_components();
            // A card open in Object mode owns the view: a click must not pick another piece
            // under the preview.
            return waiting;
        }
        if !ui.input(|i| i.focused) || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.cancel_box_selection();
        }
        let mesh = match self.model_source() {
            Ok(mesh) => mesh,
            Err(error) => {
                ui.painter_at(rect).text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    error,
                    egui::FontId::proportional(14.),
                    crate::theme::TEXT,
                );
                return true;
            }
        };
        let id = self.selected.clone().unwrap();
        let view = SceneView::new(scene);
        let Some(entity) = view.entity(&id) else {
            return true;
        };
        if !view.visible(entity) {
            self.modeling.projection_cache.clear();
            return true;
        }
        let Ok(world) = view.world_matrix(&id) else {
            return true;
        };
        let scale = ui.ctx().pixels_per_point();
        let pointer = ui
            .input(|i| i.pointer.interact_pos())
            .filter(|p| self.viewport_free_at(rect, *p));
        let press = primary_on_viewport && pointer.is_some();
        let ctrl_press = press && ui.input(|i| i.modifiers.ctrl);
        let navigating = ui.input(|i| {
            i.pointer.button_down(egui::PointerButton::Middle)
                || i.pointer.button_down(egui::PointerButton::Secondary)
        });
        let hovering = !navigating
            && !self
                .modeling
                .selection_gesture
                .as_ref()
                .is_some_and(|g| g.dragging)
            && (press || !ui.input(|i| i.pointer.primary_down()));
        if hovering && pointer.is_some() || self.modeling.selection_gesture.is_some() {
            self.modeling.projection_cache.prepare(
                &id,
                &mesh,
                world,
                &self.camera,
                rect,
                scale,
                scene,
                &view,
            );
        }
        let mut hovered = None;
        // The edge an Alt+click starts its loop from.
        let mut loop_edge = None;
        if hovering && let Some(p) = pointer {
            let mode = self.modeling.selection.mode;
            let through = self.modeling.selection.through;
            let (hit, edge) = if let Some(cached) = self
                .modeling
                .projection_cache
                .cached_hover(p, mode, through)
            {
                cached
            } else {
                let projected = self.modeling.projection_cache.projected();
                let size = [
                    (rect.width() * scale).max(1.) as u32,
                    (rect.height() * scale).max(1.) as u32,
                ];
                let inverse = self.camera.matrix(size).inverse();
                let ray = |p: Pos2| {
                    let x = (p.x - rect.min.x) / rect.width() * 2. - 1.;
                    let y = 1. - (p.y - rect.min.y) / rect.height() * 2.;
                    if let Some(ray) = self.camera.orthographic_ray(size, x, y) {
                        return ray;
                    }
                    let near = inverse.project_point3(Vec3::new(x, y, 0.));
                    let far = inverse.project_point3(Vec3::new(x, y, 1.));
                    (near, (far - near).normalize_or_zero())
                };
                let picker = (!through).then(|| ScenePicker::from_view(&view));
                let visible = |point: glam::DVec3| {
                    if picker.is_none() {
                        return true;
                    }
                    let (origin, direction) = ray(Pos2::new(point.x as f32, point.y as f32));
                    let distance = self
                        .camera
                        .orthographic_depth(point.z as f32)
                        .unwrap_or_else(|| {
                            let ndc = Vec3::new(
                                (point.x as f32 - rect.min.x) / rect.width() * 2. - 1.,
                                1. - (point.y as f32 - rect.min.y) / rect.height() * 2.,
                                point.z as f32,
                            );
                            (inverse.project_point3(ndc) - origin).dot(direction)
                        });
                    picker
                        .as_ref()
                        .unwrap()
                        .ray(origin, direction)
                        .is_none_or(|hit| {
                            if scene.kind == SceneKind::TwoD {
                                hit.entity == id
                            } else {
                                hit.distance >= distance - self.camera.ray_tolerance(distance)
                            }
                        })
                };
                let orthographic = self.camera.orthographic_3d();
                let mut nearest_edge = Nearest::new(10., orthographic);
                for i in projected.edge_candidates(p, 10.) {
                    let Some([a, b]) = projected.edges[i] else {
                        continue;
                    };
                    let a2 = Pos2::new(a.x as f32, a.y as f32);
                    let b2 = Pos2::new(b.x as f32, b.y as f32);
                    if orthographic && a2.distance(b2) < END_ON {
                        continue;
                    }
                    let distance = segment_distance(p, a2, b2);
                    let delta = b2 - a2;
                    let t = ((p - a2).dot(delta) / delta.length_sq().max(0.000001)).clamp(0., 1.);
                    let point = a.lerp(b, t as f64);
                    let at = Pos2::new(point.x as f32, point.y as f32);
                    if nearest_edge.beats(distance, at, point.z) && visible(point) {
                        nearest_edge.take(distance, at, point.z, mesh.data().edges[i].id);
                    }
                }
                let edge = nearest_edge.into_value();
                let hit = match mode {
                    Mode::Object => None,
                    Mode::Edge => edge,
                    Mode::Vertex => {
                        let mut nearest = Nearest::new(10., orthographic);
                        for i in projected.vertex_candidates(p, 10.) {
                            let Some(v) = projected.vertices[i] else {
                                continue;
                            };
                            let at = Pos2::new(v.x as f32, v.y as f32);
                            let distance = p.distance(at);
                            if nearest.beats(distance, at, v.z) && visible(v) {
                                nearest.take(distance, at, v.z, mesh.data().vertices[i].id);
                            }
                        }
                        nearest.into_value()
                    }
                    Mode::Face => {
                        let (origin, direction) = ray(p);
                        let local = world.inverse();
                        mesh.prepared()
                            .acceleration
                            .hit(
                                local.transform_point3(origin),
                                local.transform_vector3(direction),
                                |i| mesh.triangle_points(&mesh.prepared().triangles[i]),
                            )
                            .filter(|(_, distance, _)| {
                                picker.as_ref().is_none_or(|picker| {
                                    picker.ray(origin, direction).is_none_or(|hit| {
                                        if scene.kind == SceneKind::TwoD {
                                            hit.entity == id
                                        } else {
                                            hit.distance + self.camera.ray_tolerance(*distance)
                                                >= *distance
                                        }
                                    })
                                })
                            })
                            .map(|(i, _, _)| mesh.prepared().triangles[i].face)
                    }
                };
                self.modeling
                    .projection_cache
                    .remember_hover(p, mode, through, hit, edge);
                (hit, edge)
            };
            hovered = hit;
            if self.modeling.preview.is_none() {
                self.modeling.hovered_edge = edge;
            }
            if press {
                loop_edge = match mode {
                    Mode::Edge => hit,
                    Mode::Face => hit.and_then(|face| {
                        selection::nearest_side(self.modeling.projection_cache.projected(), face, p)
                    }),
                    _ => edge,
                };
            }
        }
        // Before the gizmo, which stays on top of the line.
        self.draw_fold_lines(ui, &view, rect, &mesh, world);
        self.draw_bevel_refusal(ui, &view, rect);
        self.draw_proportional(ui, &view, rect, &mesh, world);
        let reserve_box = ctrl_press || self.modeling.selection_gesture.is_some();
        let gizmo_owned = !reserve_box && self.mesh_gizmo(ui, rect, &mesh, world);
        if !gizmo_owned && press && !waiting && self.modeling.selection_gesture.is_none() {
            if self.modeling.preview.is_some() {
                self.cancel_mesh_operation();
            }
            // Alt is the loop and Ctrl+Alt the ring; Shift adds what the gesture takes. On a
            // handle the press never gets here, so Alt goes on suspending the snap of a drag.
            let (alt, shift) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
            let pick = match (alt, ctrl_press) {
                (true, true) => selection::Pick::Ring,
                (true, false) => selection::Pick::Loop,
                _ => selection::Pick::Component,
            };
            self.modeling.selection_gesture = Some(
                selection::BoxGesture::new(
                    pointer.unwrap(),
                    self.modeling.selection.clone(),
                    ctrl_press,
                    hovered,
                )
                .with_pick(pick, shift, loop_edge),
            );
        } else if ui.input(|i| i.pointer.primary_pressed()) {
            // A press on a handle, a menu or a panel comes between two clicks in the scene.
            self.modeling.last_click = None;
        }
        if let Some(mut gesture) = self.modeling.selection_gesture.take() {
            let end = ui
                .input(|i| i.pointer.latest_pos())
                .unwrap_or(gesture.start);
            let bounds = Rect::from_two_pos(gesture.start, end).intersect(rect);
            let recognized =
                gesture.dragging || gesture.start.distance(end) >= selection::BOX_THRESHOLD;
            if recognized {
                let candidates = self.modeling.projection_cache.select(
                    gesture.initial.mode,
                    bounds,
                    gesture.through,
                    &id,
                    scene,
                    &view,
                    &self.camera,
                    rect,
                    scale,
                );
                gesture.update(end, candidates, &mut self.modeling.selection);
            }
            let painter = ui.painter_at(rect);
            painter.rect(
                bounds,
                0.,
                crate::theme::ACCENT_FILL,
                egui::Stroke::new(1., crate::theme::ACCENT_BRIGHT),
                egui::StrokeKind::Inside,
            );
            if gesture.through {
                painter.text(
                    (bounds.min + Vec2::new(6., -6.)).max(rect.min + Vec2::new(4., 16.)),
                    egui::Align2::LEFT_BOTTOM,
                    "Seleção através",
                    egui::FontId::proportional(12.),
                    crate::theme::ACCENT_BRIGHT,
                );
            }
            if ui.input(|i| i.pointer.primary_down()) {
                self.modeling.selection_gesture = Some(gesture);
            } else {
                let double =
                    ui.input(|i| {
                        i.pointer
                            .button_double_clicked(egui::PointerButton::Primary)
                    }) && selection::repeats(self.modeling.last_click, gesture.start, gesture.hit);
                self.modeling.last_click =
                    (!gesture.dragging).then_some((gesture.start, gesture.hit));
                gesture.release(&mut self.modeling.selection, &mesh, double);
            }
        }
        self.renderer.draw_mesh_components(
            &self.render_state,
            &mesh,
            world,
            &self.camera,
            scale,
            &self.modeling.selection,
            self.modeling
                .selection_gesture
                .as_ref()
                .is_some_and(|g| g.through),
        );
        if !gizmo_owned && self.modeling.selection_gesture.is_none() {
            response.context_menu(|ui| {
                self.topology_menu(ui);
                if ui.button("Excluir componentes").clicked() {
                    self.begin_mesh_operation(Operation::Delete);
                    ui.close();
                }
                if ui.button("Triangular faces").clicked() {
                    self.begin_mesh_operation(Operation::Triangulate);
                    ui.close();
                }
                if ui.button("Objeto (1)").clicked() {
                    self.model_mode(Mode::Object);
                    ui.close();
                }
            });
        }
        true
    }
}
